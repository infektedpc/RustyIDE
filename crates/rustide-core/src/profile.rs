//! Sampling profiler (backlog round 5): run the built program
//! under gdb and interrupt it many times a second, recording
//! every thread's stack each time — the classic "poor man's
//! profiler", done through gdb's machine interface (MI).
//!
//! Why gdb and not `perf`: gdb is already the debugger's
//! dependency (backlog round 2), so the profiler needs no new
//! install on the test machine. `perf` would need the linux-perf
//! package AND a relaxed `kernel.perf_event_paranoid` (the
//! sandbox has neither: no perf binary, paranoid = 4, which
//! forbids unprivileged sampling outright), so a perf backend
//! could neither be proven here nor run out of the box there.
//! gdb sampling works wherever the debugger works, needs no
//! sysctl, and demangles Rust names with file:line from the
//! debug info the profile build adds.
//!
//! The program is launched BY gdb (not attached to), so Yama
//! `ptrace_scope` never blocks it. Its stdout/stderr go to a
//! pty whose master side this module drains, so output streams
//! to the IDE's Terminal while sampling runs. The program's
//! stdin is that same tty and no input is forwarded — a
//! program that reads stdin will wait; that is a stated limit,
//! not a silent hang (Stop ends the session and still shows
//! the samples collected).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Duration;

/// Environment for the profile build: release optimisation with
/// full debug info, set through cargo's profile env vars so the
/// user's `Cargo.toml` is never touched. `STRIP=false` undoes a
/// `strip = true` profile that would throw the symbols away.
pub const PROFILE_BUILD_ENV: &[(&str, &str)] = &[
    ("CARGO_PROFILE_RELEASE_DEBUG", "true"),
    ("CARGO_PROFILE_RELEASE_STRIP", "false"),
];

/// Default pause between samples. The interrupt → stack →
/// continue round trip adds a few ms on top, so the effective
/// rate lands around 30–60 samples/sec per thread — plenty to
/// rank hot spots, cheap enough not to distort the program
/// beyond recognition. It is a sampling profiler: percentages
/// are estimates, and the UI says so.
pub const DEFAULT_SAMPLE_INTERVAL: Duration = Duration::from_millis(10);

/// Hard cap on collected thread-samples. At the default rate
/// this is over half an hour of profiling; hitting it stops
/// the session (with a note) instead of growing without bound.
pub const MAX_SAMPLES: usize = 100_000;

/// Cap on threads sampled per round, so a program with
/// hundreds of threads cannot make one round take seconds.
pub const MAX_THREADS: usize = 32;

/// One stack frame from a sample. `func` is gdb's demangled
/// name (`probe::hot_loop`); `file`/`line` come from the debug
/// info and are absent for frames without it (libc, the loader).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileFrame {
    pub func: String,
    pub file: Option<PathBuf>,
    pub line: Option<u32>,
}

/// One sampled stack, innermost frame first (level 0 first).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileSample {
    pub frames: Vec<ProfileFrame>,
}

/// One row of the hot-spots list: a function ranked by the
/// samples where it was the innermost frame (self), with the
/// samples where it appeared anywhere in the stack (total).
#[derive(Debug, Clone, PartialEq)]
pub struct HotSpot {
    pub func: String,
    pub self_samples: usize,
    pub total_samples: usize,
    /// Self samples as a percentage of all samples.
    pub self_pct: f64,
    /// Total samples as a percentage of all samples.
    pub total_pct: f64,
    /// Where the function was most often caught running
    /// (most frequent file:line among its self samples; falls
    /// back to any occurrence). `None` when no frame carried
    /// debug info.
    pub file: Option<PathBuf>,
    pub line: Option<u32>,
}

/// The finished profile: hot spots plus the honest context
/// (how many samples, how long, how the program ended).
#[derive(Debug, Clone, PartialEq)]
pub struct ProfileReport {
    pub hot_spots: Vec<HotSpot>,
    /// Thread-samples collected (one per thread per round).
    pub total_samples: usize,
    /// Sampling rounds (one interrupt per round).
    pub rounds: usize,
    /// Wall time from program start to finish.
    pub duration: Duration,
    /// Program exit code, when it exited on its own.
    pub exit_code: Option<i32>,
    /// Signal that ended the program, when it died by one
    /// (not our sampling SIGINT, which gdb never delivers).
    pub ended_by_signal: Option<String>,
    /// True when Stop ended the session: the program was
    /// killed and these are the samples collected up to then.
    pub stopped_early: bool,
    /// Anything else the user should know (sample cap hit, a
    /// sampling timeout, …), in plain words.
    pub note: Option<String>,
}

/// What the sampling worker sends the IDE while it runs.
/// Exactly one `Finished` is sent, last.
#[derive(Debug, Clone, PartialEq)]
pub enum ProfileEvent {
    /// One line of the program's stdout/stderr.
    Output(String),
    /// Samples collected so far (for the live status line).
    Progress { samples: usize },
    /// The session is over: the report, or the plain reason
    /// there is none (gdb failed to start the program, …).
    Finished(Result<ProfileReport, String>),
}

// ---------------------------------------------------------------------
// gdb MI parsing (pure, unit-tested against canned records).
// ---------------------------------------------------------------------

/// One parsed MI value. Tuples and result lists both become
/// ordered key/value pairs; a list of results (`stack=[frame=
/// {...}, …]`) becomes a list of one-pair tuples.
#[derive(Debug, Clone, PartialEq)]
enum MiValue {
    Str(String),
    Tuple(Vec<(String, MiValue)>),
    List(Vec<MiValue>),
}

impl MiValue {
    fn get<'a>(&'a self, key: &str) -> Option<&'a MiValue> {
        match self {
            MiValue::Tuple(pairs) => pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            MiValue::Str(s) => Some(s),
            _ => None,
        }
    }
}

/// Recursive-descent parser for one MI record's payload:
/// `result ("," result)*` where a result is `name "=" value`
/// and a value is a C string, a `{…}` tuple, or a `[…]` list
/// of values/results. Malformed input yields `None`, never a
/// panic — gdb output is external data.
struct MiParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> MiParser<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            bytes: text.as_bytes(),
            pos: 0,
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let b = self.peek()?;
        self.pos += 1;
        Some(b)
    }

    fn expect(&mut self, b: u8) -> Option<()> {
        if self.bump() == Some(b) {
            Some(())
        } else {
            None
        }
    }

    /// `name "="` — names are `[A-Za-z0-9_-]+`.
    fn result_name(&mut self) -> Option<String> {
        let start = self.pos;
        while matches!(self.peek(), Some(b) if b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            self.pos += 1;
        }
        if self.pos == start {
            return None;
        }
        let name = std::str::from_utf8(&self.bytes[start..self.pos])
            .ok()?
            .to_string();
        self.expect(b'=')?;
        Some(name)
    }

    /// A C-style quoted string with gdb's escapes (`\"`, `\\`,
    /// `\n`, `\t`, octal `\NNN`, …).
    fn c_string(&mut self) -> Option<String> {
        self.expect(b'"')?;
        let mut out: Vec<u8> = Vec::new();
        loop {
            match self.bump()? {
                b'"' => break,
                b'\\' => match self.bump()? {
                    b'n' => out.push(b'\n'),
                    b't' => out.push(b'\t'),
                    b'r' => out.push(b'\r'),
                    b'\\' => out.push(b'\\'),
                    b'"' => out.push(b'"'),
                    b'\'' => out.push(b'\''),
                    b'a' => out.push(7),
                    b'b' => out.push(8),
                    b'f' => out.push(12),
                    b'v' => out.push(11),
                    d @ b'0'..=b'7' => {
                        // Octal escape, up to 3 digits total.
                        let mut value = u32::from(d - b'0');
                        for _ in 0..2 {
                            match self.peek() {
                                Some(d @ b'0'..=b'7') => {
                                    self.pos += 1;
                                    value = value * 8 + u32::from(d - b'0');
                                }
                                _ => break,
                            }
                        }
                        out.push(value as u8);
                    }
                    other => out.push(other),
                },
                b => out.push(b),
            }
        }
        Some(String::from_utf8_lossy(&out).into_owned())
    }

    fn value(&mut self) -> Option<MiValue> {
        match self.peek()? {
            b'"' => Some(MiValue::Str(self.c_string()?)),
            b'{' => {
                self.pos += 1;
                let pairs = self.results(b'}')?;
                Some(MiValue::Tuple(pairs))
            }
            b'[' => {
                self.pos += 1;
                let mut items = Vec::new();
                if self.peek() == Some(b']') {
                    self.pos += 1;
                    return Some(MiValue::List(items));
                }
                loop {
                    // A list element is a value or a result
                    // (`frame={…}`); tell them apart by looking
                    // for `name=` ahead of any value start.
                    let save = self.pos;
                    if let Some(name) = self.result_name() {
                        let v = self.value()?;
                        items.push(MiValue::Tuple(vec![(name, v)]));
                    } else {
                        self.pos = save;
                        items.push(self.value()?);
                    }
                    match self.bump()? {
                        b',' => continue,
                        b']' => break,
                        _ => return None,
                    }
                }
                Some(MiValue::List(items))
            }
            _ => None,
        }
    }

    /// `result ("," result)*` terminated by `end` (consumed),
    /// or by end-of-input when `end` is 0.
    fn results(&mut self, end: u8) -> Option<Vec<(String, MiValue)>> {
        let mut pairs = Vec::new();
        if end != 0 && self.peek() == Some(end) {
            self.pos += 1;
            return Some(pairs);
        }
        loop {
            let name = self.result_name()?;
            let v = self.value()?;
            pairs.push((name, v));
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b) if b == end => {
                    self.pos += 1;
                    return Some(pairs);
                }
                None if end == 0 => return Some(pairs),
                _ => return None,
            }
        }
    }
}

/// One parsed MI record: its class byte (`^`, `*`, `=`, `+`),
/// the record name (`done`, `stopped`, `running`, …), and the
/// result pairs after the comma.
struct MiRecord {
    class: u8,
    name: String,
    results: Vec<(String, MiValue)>,
}

impl MiRecord {
    fn get(&self, key: &str) -> Option<&MiValue> {
        self.results.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    fn get_str(&self, key: &str) -> Option<&str> {
        self.get(key).and_then(MiValue::as_str)
    }
}

/// Parse one gdb MI output line. Stream records (`~"…"`,
/// `&"…"`, `@"…"`) and the `(gdb)` prompt return `None` —
/// the sampler only acts on result/async records.
fn parse_mi_record(line: &str) -> Option<MiRecord> {
    let line = line.trim_end_matches(['\r', '\n']);
    let mut chars = line.chars();
    let class = chars.next()? as u8;
    if !matches!(class, b'^' | b'*' | b'=' | b'+') {
        return None;
    }
    let rest = chars.as_str();
    let (name, payload) = match rest.split_once(',') {
        Some((name, payload)) => (name, Some(payload)),
        None => (rest, None),
    };
    if name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return None;
    }
    let results = match payload {
        Some(payload) => MiParser::new(payload).results(0)?,
        None => Vec::new(),
    };
    Some(MiRecord {
        class,
        name: name.to_string(),
        results,
    })
}

/// What a `*stopped` record means for the sampler.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoppedKind {
    /// Our sampling interrupt landed; the program is paused
    /// and its stacks can be read.
    Interrupt,
    /// The program exited on its own (code when gdb reports
    /// one; MI reports it in octal, e.g. `"03"`).
    Exited { code: Option<i32> },
    /// The program died by a signal that is not our interrupt.
    Signalled { signal: String },
    /// Anything else (breakpoint, watchpoint, …): not expected
    /// in a profile session, treated as a pause we can sample.
    Other { reason: String },
}

/// Classify a `*stopped` MI line; `None` for any other line.
pub fn classify_stopped(line: &str) -> Option<StoppedKind> {
    let record = parse_mi_record(line)?;
    if record.class != b'*' || record.name != "stopped" {
        return None;
    }
    let reason = record.get_str("reason").unwrap_or("");
    Some(match reason {
        "signal-received" => {
            let signal = record.get_str("signal-name").unwrap_or("").to_string();
            if signal == "SIGINT" {
                StoppedKind::Interrupt
            } else {
                StoppedKind::Signalled { signal }
            }
        }
        "exited-normally" => StoppedKind::Exited { code: Some(0) },
        "exited" => StoppedKind::Exited {
            code: record.get_str("exit-code").and_then(parse_mi_exit_code),
        },
        "exited-signalled" => StoppedKind::Signalled {
            signal: record
                .get_str("signal-name")
                .unwrap_or("unknown signal")
                .to_string(),
        },
        other => StoppedKind::Other {
            reason: other.to_string(),
        },
    })
}

/// MI reports the exit code in octal (`"03"`, `"0177"`).
fn parse_mi_exit_code(text: &str) -> Option<i32> {
    i32::from_str_radix(text.trim(), 8).ok()
}

/// Parse a `-stack-list-frames` reply into frames, innermost
/// first. `None` when the line is not that reply; an empty
/// stack yields an empty vec.
pub fn parse_stack_frames(line: &str) -> Option<Vec<ProfileFrame>> {
    let record = parse_mi_record(line)?;
    if record.class != b'^' || record.name != "done" {
        return None;
    }
    let stack = record.get("stack")?;
    let MiValue::List(items) = stack else {
        return None;
    };
    let mut frames = Vec::new();
    for item in items {
        let Some(frame) = item.get("frame") else {
            continue;
        };
        let func = frame
            .get("func")
            .and_then(MiValue::as_str)
            .unwrap_or("??")
            .to_string();
        let file = frame
            .get("fullname")
            .and_then(MiValue::as_str)
            .filter(|s| !s.is_empty())
            .or_else(|| frame.get("file").and_then(MiValue::as_str))
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        let line_no = frame
            .get("line")
            .and_then(MiValue::as_str)
            .and_then(|s| s.parse::<u32>().ok());
        frames.push(ProfileFrame {
            func,
            file,
            line: line_no,
        });
    }
    Some(frames)
}

/// Parse a `-thread-info` reply into thread ids, in gdb's
/// order. `None` when the line is not that reply.
pub fn parse_thread_ids(line: &str) -> Option<Vec<String>> {
    let record = parse_mi_record(line)?;
    if record.class != b'^' || record.name != "done" {
        return None;
    }
    let MiValue::List(threads) = record.get("threads")? else {
        return None;
    };
    let mut ids = Vec::new();
    for thread in threads {
        if let Some(id) = thread.get("id").and_then(MiValue::as_str) {
            ids.push(id.to_string());
        }
    }
    Some(ids)
}

/// The `^error,msg="…"` message, when the line is one.
pub fn parse_mi_error(line: &str) -> Option<String> {
    let record = parse_mi_record(line)?;
    if record.class == b'^' && record.name == "error" {
        Some(
            record
                .get_str("msg")
                .unwrap_or("gdb reported an error")
                .to_string(),
        )
    } else {
        None
    }
}

/// True for a `*running` record (the program resumed).
pub fn is_running_record(line: &str) -> bool {
    parse_mi_record(line).is_some_and(|r| r.class == b'*' && r.name == "running")
}

// ---------------------------------------------------------------------
// Aggregation (pure).
// ---------------------------------------------------------------------

/// Rank functions by self samples (innermost frame), then
/// total samples (anywhere in the stack, counted once per
/// sample so recursion cannot exceed 100%), then name for a
/// stable order. Percentages are of all samples given.
pub fn aggregate(samples: &[ProfileSample]) -> Vec<HotSpot> {
    let total = samples.len();
    if total == 0 {
        return Vec::new();
    }
    #[derive(Default)]
    struct Acc {
        self_samples: usize,
        total_samples: usize,
        /// (file, line) counts among self samples.
        self_locations: HashMap<(PathBuf, Option<u32>), usize>,
        /// (file, line) counts among all occurrences.
        any_locations: HashMap<(PathBuf, Option<u32>), usize>,
    }
    let mut accs: HashMap<String, Acc> = HashMap::new();
    for sample in samples {
        let mut seen: Vec<&str> = Vec::new();
        for (depth, frame) in sample.frames.iter().enumerate() {
            let acc = accs.entry(frame.func.clone()).or_default();
            if let Some(file) = &frame.file {
                *acc.any_locations
                    .entry((file.clone(), frame.line))
                    .or_insert(0) += 1;
                if depth == 0 {
                    *acc.self_locations
                        .entry((file.clone(), frame.line))
                        .or_insert(0) += 1;
                }
            }
            if depth == 0 {
                acc.self_samples += 1;
            }
            if !seen.contains(&frame.func.as_str()) {
                seen.push(frame.func.as_str());
                acc.total_samples += 1;
            }
        }
    }
    let pct = |n: usize| n as f64 * 100.0 / total as f64;
    let mut spots: Vec<HotSpot> = accs
        .into_iter()
        .map(|(func, acc)| {
            let best = |map: &HashMap<(PathBuf, Option<u32>), usize>| {
                map.iter()
                    .max_by(|a, b| a.1.cmp(b.1).then_with(|| a.0.cmp(b.0)))
                    .map(|(loc, _)| loc.clone())
            };
            let location = best(&acc.self_locations).or_else(|| best(&acc.any_locations));
            HotSpot {
                func,
                self_samples: acc.self_samples,
                total_samples: acc.total_samples,
                self_pct: pct(acc.self_samples),
                total_pct: pct(acc.total_samples),
                file: location.as_ref().map(|(f, _)| f.clone()),
                line: location.and_then(|(_, l)| l),
            }
        })
        .collect();
    spots.sort_by(|a, b| {
        b.self_samples
            .cmp(&a.self_samples)
            .then_with(|| b.total_samples.cmp(&a.total_samples))
            .then_with(|| a.func.cmp(&b.func))
    });
    spots
}

// ---------------------------------------------------------------------
// The sampler itself (Unix: gdb + pty).
// ---------------------------------------------------------------------

/// Run one profile session on the calling thread (the IDE
/// spawns a worker thread for it): launch `program` under
/// `gdb`, sample every thread's stack every `interval` until
/// the program exits or `stop` is set, streaming program
/// output and progress on `tx`, and send exactly one
/// `Finished` last. Setting `stop` kills the program and
/// still reports the samples collected — that is how a
/// long-running GUI app gets profiled.
#[cfg(unix)]
pub fn run_profile(
    gdb: &std::path::Path,
    program: &std::path::Path,
    cwd: &std::path::Path,
    interval: Duration,
    stop: Arc<AtomicBool>,
    tx: Sender<ProfileEvent>,
) {
    let result = sampler::run(gdb, program, cwd, interval, &stop, &tx);
    let _ = tx.send(ProfileEvent::Finished(result));
}

/// Non-Unix stub: the IDE is Wayland/Linux, but the core crate
/// still compiles elsewhere and says so plainly.
#[cfg(not(unix))]
pub fn run_profile(
    _gdb: &std::path::Path,
    _program: &std::path::Path,
    _cwd: &std::path::Path,
    _interval: Duration,
    _stop: Arc<AtomicBool>,
    tx: Sender<ProfileEvent>,
) {
    let _ = tx.send(ProfileEvent::Finished(Err(
        "Profiling needs gdb on Linux — not available on this platform.".to_string(),
    )));
}

#[cfg(unix)]
mod sampler {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::os::unix::io::FromRawFd;
    use std::process::{Child, Command, Stdio};
    use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
    use std::time::Instant;

    /// How long to wait for gdb to answer a command or for the
    /// program to stop/exit before giving up on the session.
    const REPLY_TIMEOUT: Duration = Duration::from_secs(10);
    /// How long to wait for an interrupt to land. A program in
    /// uninterruptible sleep can take longer; then we report
    /// what we have instead of hanging the IDE's worker.
    const STOP_TIMEOUT: Duration = Duration::from_secs(5);

    pub fn run(
        gdb: &std::path::Path,
        program: &std::path::Path,
        cwd: &std::path::Path,
        interval: Duration,
        stop: &AtomicBool,
        tx: &Sender<ProfileEvent>,
    ) -> Result<ProfileReport, String> {
        if !program.exists() {
            return Err(format!(
                "No binary at {} — the build produced nothing to profile. \
                 Is this a library crate?",
                program.display()
            ));
        }
        let (master, slave, slave_name) = open_pty()?;
        let mut child = Command::new(gdb)
            .args(["--interpreter=mi2", "-q"])
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Cannot start gdb ({}): {e}", gdb.display()))?;
        let mut gdb_in = child.stdin.take().expect("piped stdin");
        let gdb_out = child.stdout.take().expect("piped stdout");
        let gdb_err = child.stderr.take().expect("piped stderr");

        // gdb's own output lines, for the MI state machine.
        let (line_tx, line_rx) = channel::<String>();
        std::thread::spawn(move || {
            for line in BufReader::new(gdb_out).lines() {
                match line {
                    Ok(line) => {
                        if line_tx.send(line).is_err() {
                            return;
                        }
                    }
                    Err(_) => return,
                }
            }
        });
        // gdb's stderr is rare (warnings); forward it as output
        // so nothing is silently swallowed.
        let err_tx = tx.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(gdb_err).lines() {
                match line {
                    Ok(line) => {
                        let _ = err_tx.send(ProfileEvent::Output(format!("gdb: {line}")));
                    }
                    Err(_) => return,
                }
            }
        });
        // Program output from the pty master. The slave fd is
        // held by this thread's owner until the session ends;
        // closing it then makes this read fail with EIO and the
        // thread exits (no leak per profile).
        let out_tx = tx.clone();
        std::thread::spawn(move || {
            let mut master = master;
            let mut buf = [0u8; 4096];
            let mut pending: Vec<u8> = Vec::new();
            loop {
                match master.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        pending.extend_from_slice(&buf[..n]);
                        while let Some(pos) = pending.iter().position(|&b| b == b'\n') {
                            let line: Vec<u8> = pending.drain(..=pos).collect();
                            let text = String::from_utf8_lossy(&line)
                                .trim_end_matches(['\r', '\n'])
                                .to_string();
                            let _ = out_tx.send(ProfileEvent::Output(text));
                        }
                    }
                }
            }
            if !pending.is_empty() {
                let text = String::from_utf8_lossy(&pending)
                    .trim_end_matches(['\r', '\n'])
                    .to_string();
                if !text.is_empty() {
                    let _ = out_tx.send(ProfileEvent::Output(text));
                }
            }
        });

        let session = Session {
            gdb_in: &mut gdb_in,
            line_rx: &line_rx,
        };
        let outcome = session.profile(program, cwd, &slave_name, interval, stop, tx);

        // Whatever happened, gdb must not outlive the session:
        // it does not exit on stdin EOF (backlog round 2), so
        // ask, wait briefly, then kill. Dropping the slave fd
        // ends the pty reader thread.
        let _ = writeln!(gdb_in, "-gdb-exit");
        let _ = gdb_in.flush();
        drop(gdb_in);
        wait_or_kill(&mut child, Duration::from_millis(500));
        drop(slave);
        outcome
    }

    fn wait_or_kill(child: &mut Child, grace: Duration) {
        let deadline = Instant::now() + grace;
        loop {
            match child.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return;
                }
            }
        }
    }

    /// A pty pair for the program's terminal: (master, slave,
    /// slave device name for `-inferior-tty-set`).
    fn open_pty() -> Result<(std::fs::File, std::fs::File, String), String> {
        let mut master: libc::c_int = -1;
        let mut slave: libc::c_int = -1;
        // SAFETY: openpty writes two fresh fds on success; the
        // null termios/winsize pointers mean "defaults".
        let rc = unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
            )
        };
        if rc != 0 || master < 0 || slave < 0 {
            return Err(format!(
                "Cannot allocate a terminal for the profiled program: {}",
                std::io::Error::last_os_error()
            ));
        }
        let mut name_buf = [0u8; 128];
        // SAFETY: ptsname_r writes a NUL-terminated name into
        // the buffer for a valid master fd.
        let rc = unsafe {
            libc::ptsname_r(
                master,
                name_buf.as_mut_ptr() as *mut libc::c_char,
                name_buf.len(),
            )
        };
        if rc != 0 {
            // SAFETY: both fds came from openpty above.
            unsafe {
                libc::close(master);
                libc::close(slave);
            }
            return Err("Cannot name the profile terminal.".to_string());
        }
        let name = String::from_utf8_lossy(
            &name_buf[..name_buf.iter().position(|&b| b == 0).unwrap_or(0)],
        )
        .into_owned();
        // SAFETY: both fds are freshly opened and owned here.
        let master = unsafe { std::fs::File::from_raw_fd(master) };
        // SAFETY: as above.
        let slave = unsafe { std::fs::File::from_raw_fd(slave) };
        Ok((master, slave, name))
    }

    struct Session<'a> {
        gdb_in: &'a mut std::process::ChildStdin,
        line_rx: &'a Receiver<String>,
    }

    /// How the sampling loop ended.
    enum End {
        Exited(Option<i32>),
        Signalled(String),
        StoppedEarly,
        Note(String),
    }

    impl Session<'_> {
        fn send(&mut self, command: &str) -> Result<(), String> {
            writeln!(self.gdb_in, "{command}")
                .and_then(|()| self.gdb_in.flush())
                .map_err(|e| format!("Cannot talk to gdb: {e}"))
        }

        /// Read MI lines until `accept` claims one, an `^error`
        /// arrives, gdb's output ends, or the deadline passes.
        /// Async notifications (`=library-loaded`, …) and stream
        /// records are skipped by the caller's predicate.
        fn wait_for<T>(
            &self,
            timeout: Duration,
            mut accept: impl FnMut(&str) -> Option<T>,
        ) -> Result<T, String> {
            let deadline = Instant::now() + timeout;
            loop {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return Err("Timed out waiting for gdb.".to_string());
                }
                match self.line_rx.recv_timeout(remaining) {
                    Ok(line) => {
                        if let Some(value) = accept(&line) {
                            return Ok(value);
                        }
                        if let Some(msg) = parse_mi_error(&line) {
                            return Err(msg);
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {
                        return Err("Timed out waiting for gdb.".to_string());
                    }
                    Err(RecvTimeoutError::Disconnected) => {
                        return Err("gdb exited unexpectedly.".to_string());
                    }
                }
            }
        }

        /// Send a command and wait for its `^done` (or the
        /// `^error`, surfaced as `Err`).
        fn command_done(&mut self, command: &str) -> Result<(), String> {
            self.send(command)?;
            self.wait_for(REPLY_TIMEOUT, |line| {
                parse_mi_record(line)
                    .filter(|r| r.class == b'^' && r.name == "done")
                    .map(|_| ())
            })
        }

        fn profile(
            mut self,
            program: &std::path::Path,
            cwd: &std::path::Path,
            tty: &str,
            interval: Duration,
            stop: &AtomicBool,
            tx: &Sender<ProfileEvent>,
        ) -> Result<ProfileReport, String> {
            self.command_done("-gdb-set mi-async on")?;
            self.command_done("-gdb-set pagination off")?;
            self.command_done("-gdb-set confirm off")?;
            self.command_done(&format!("-inferior-tty-set {tty}"))?;
            self.command_done(&format!("-environment-cd {}", cwd.display()))?;
            self.command_done(&format!("-file-exec-and-symbols {}", program.display()))
                .map_err(|e| format!("gdb cannot load {}: {e}", program.display()))?;

            let started = Instant::now();
            self.send("-exec-run")?;
            // The program may exit before the first sample.
            let mut end: Option<End> = None;
            self.wait_for(REPLY_TIMEOUT, |line| {
                if is_running_record(line) {
                    return Some(());
                }
                match classify_stopped(line) {
                    Some(StoppedKind::Exited { code }) => {
                        end = Some(End::Exited(code));
                        Some(())
                    }
                    Some(StoppedKind::Signalled { signal }) => {
                        end = Some(End::Signalled(signal));
                        Some(())
                    }
                    _ => None,
                }
            })?;

            let mut samples: Vec<ProfileSample> = Vec::new();
            let mut rounds = 0usize;
            while end.is_none() {
                if stop.load(Ordering::Relaxed) {
                    end = Some(self.kill_inferior());
                    break;
                }
                std::thread::sleep(interval);
                if stop.load(Ordering::Relaxed) {
                    end = Some(self.kill_inferior());
                    break;
                }
                // Interrupt and wait for the pause. The program
                // may exit (or crash) instead of pausing.
                if let Err(e) = self.send("-exec-interrupt") {
                    end = Some(End::Note(e));
                    break;
                }
                let stopped = self.wait_for(STOP_TIMEOUT, classify_stopped);
                match stopped {
                    Ok(StoppedKind::Interrupt) | Ok(StoppedKind::Other { .. }) => {}
                    Ok(StoppedKind::Exited { code }) => {
                        end = Some(End::Exited(code));
                        break;
                    }
                    Ok(StoppedKind::Signalled { signal }) => {
                        end = Some(End::Signalled(signal));
                        break;
                    }
                    Err(e) => {
                        end = Some(End::Note(format!(
                            "Sampling stopped: {e} The program was left running under gdb \
                             and has been killed."
                        )));
                        let _ = self.kill_inferior();
                        break;
                    }
                }
                // Paused: read every thread's stack.
                rounds += 1;
                match self.sample_all_threads() {
                    Ok(mut stacks) => samples.append(&mut stacks),
                    Err(e) => {
                        end = Some(End::Note(format!("Sampling stopped: {e}")));
                        let _ = self.kill_inferior();
                        break;
                    }
                }
                if rounds.is_multiple_of(20) {
                    let _ = tx.send(ProfileEvent::Progress {
                        samples: samples.len(),
                    });
                }
                if samples.len() >= MAX_SAMPLES {
                    end = Some(End::Note(format!(
                        "Sample cap reached ({MAX_SAMPLES} thread-samples) — \
                         the program was killed and the profile shown is complete up to then."
                    )));
                    let _ = self.kill_inferior();
                    break;
                }
                // Resume; it may exit immediately.
                if let Err(e) = self.send("-exec-continue") {
                    end = Some(End::Note(e));
                    break;
                }
                let resumed = self.wait_for(REPLY_TIMEOUT, |line| {
                    if is_running_record(line) {
                        return Some(None);
                    }
                    match classify_stopped(line) {
                        Some(StoppedKind::Exited { code }) => Some(Some(End::Exited(code))),
                        Some(StoppedKind::Signalled { signal }) => {
                            Some(Some(End::Signalled(signal)))
                        }
                        _ => None,
                    }
                });
                match resumed {
                    Ok(None) => {}
                    Ok(Some(e)) => end = Some(e),
                    Err(e) => {
                        end = Some(End::Note(format!("Sampling stopped: {e}")));
                        let _ = self.kill_inferior();
                    }
                }
            }

            let (exit_code, ended_by_signal, stopped_early, note) = match end {
                Some(End::Exited(code)) => (code, None, false, None),
                Some(End::Signalled(signal)) => (None, Some(signal), false, None),
                Some(End::StoppedEarly) => (None, None, true, None),
                Some(End::Note(note)) => (None, None, false, Some(note)),
                None => (None, None, false, None),
            };
            Ok(ProfileReport {
                hot_spots: aggregate(&samples),
                total_samples: samples.len(),
                rounds,
                duration: started.elapsed(),
                exit_code,
                ended_by_signal,
                stopped_early,
                note,
            })
        }

        /// Read every thread's stack while paused. A thread
        /// that vanishes mid-round is skipped, not fatal.
        fn sample_all_threads(&mut self) -> Result<Vec<ProfileSample>, String> {
            self.send("-thread-info")?;
            let ids = self.wait_for(REPLY_TIMEOUT, parse_thread_ids)?;
            let mut stacks = Vec::new();
            for id in ids.iter().take(MAX_THREADS) {
                self.send(&format!("-stack-list-frames --thread {id}"))?;
                // ^error for a vanished thread must not kill the
                // session, so accept it as "no stack" here
                // instead of letting wait_for turn it into Err.
                let frames = self.wait_for(REPLY_TIMEOUT, |line| {
                    if let Some(frames) = parse_stack_frames(line) {
                        return Some(Some(frames));
                    }
                    if parse_mi_error(line).is_some() {
                        return Some(None);
                    }
                    None
                })?;
                if let Some(frames) = frames {
                    if !frames.is_empty() {
                        stacks.push(ProfileSample { frames });
                    }
                }
            }
            Ok(stacks)
        }

        /// Stop the program for good: interrupt if needed, then
        /// gdb's `kill` (confirm is off). Best-effort — the
        /// caller kills gdb itself right after, which takes the
        /// inferior with it.
        fn kill_inferior(&mut self) -> End {
            let _ = self.send("-exec-interrupt");
            let _ = self.wait_for(Duration::from_secs(2), classify_stopped);
            let _ = self.send("-interpreter-exec console \"kill\"");
            let _ = self.wait_for(Duration::from_secs(2), |line| {
                classify_stopped(line).map(|_| ()).or_else(|| {
                    parse_mi_record(line)
                        .filter(|r| r.class == b'^')
                        .map(|_| ())
                })
            });
            End::StoppedEarly
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STACK_LINE: &str = "^done,stack=[frame={level=\"0\",addr=\"0x0000555555568a47\",func=\"probe::hot_loop\",file=\"src/main.rs\",fullname=\"/tmp/probe/src/main.rs\",line=\"5\",arch=\"i386:x86-64\"},frame={level=\"1\",addr=\"0x00005555555689df\",func=\"probe::main\",file=\"src/main.rs\",fullname=\"/tmp/probe/src/main.rs\",line=\"13\",arch=\"i386:x86-64\"}]";

    #[test]
    fn parses_stack_frames_with_locations() {
        let frames = parse_stack_frames(STACK_LINE).expect("stack reply");
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].func, "probe::hot_loop");
        assert_eq!(
            frames[0].file.as_deref(),
            Some(std::path::Path::new("/tmp/probe/src/main.rs"))
        );
        assert_eq!(frames[0].line, Some(5));
        assert_eq!(frames[1].func, "probe::main");
        assert_eq!(frames[1].line, Some(13));
    }

    #[test]
    fn parses_frames_without_debug_info() {
        // libc / loader frames: no file, no line, sometimes no
        // func at all.
        let line = "^done,stack=[frame={level=\"0\",addr=\"0x7ffff7e00000\",func=\"__libc_start_main\",arch=\"i386:x86-64\"},frame={level=\"1\",addr=\"0x0\"}]";
        let frames = parse_stack_frames(line).expect("stack reply");
        assert_eq!(frames[0].func, "__libc_start_main");
        assert_eq!(frames[0].file, None);
        assert_eq!(frames[0].line, None);
        assert_eq!(frames[1].func, "??");
    }

    #[test]
    fn empty_stack_and_non_stack_lines() {
        assert_eq!(parse_stack_frames("^done,stack=[]"), Some(Vec::new()));
        assert_eq!(parse_stack_frames("^done"), None);
        assert_eq!(parse_stack_frames("*running,thread-id=\"all\""), None);
        assert_eq!(parse_stack_frames("~\"console text\\n\""), None);
        assert_eq!(parse_stack_frames("(gdb)"), None);
        assert_eq!(parse_stack_frames(""), None);
        // Malformed payloads never panic.
        assert_eq!(parse_stack_frames("^done,stack=[frame={"), None);
        assert_eq!(parse_stack_frames("^done,stack=\"unterminated"), None);
    }

    #[test]
    fn parses_thread_ids() {
        let line = "^done,threads=[{id=\"1\",target-id=\"Thread 0x7ffff7d6d780 (LWP 8276)\",name=\"probe\",frame={level=\"0\",func=\"probe::hot_loop\"},state=\"stopped\",core=\"2\"},{id=\"2\",target-id=\"Thread 0x7ffff6d6d640 (LWP 8277)\",state=\"stopped\"}],current-thread-id=\"1\"";
        assert_eq!(
            parse_thread_ids(line),
            Some(vec!["1".to_string(), "2".to_string()])
        );
        assert_eq!(parse_thread_ids("^done"), None);
    }

    #[test]
    fn classifies_stopped_records() {
        assert_eq!(
            classify_stopped(
                "*stopped,reason=\"signal-received\",signal-name=\"SIGINT\",signal-meaning=\"Interrupt\",thread-id=\"1\",stopped-threads=\"all\""
            ),
            Some(StoppedKind::Interrupt)
        );
        assert_eq!(
            classify_stopped(
                "*stopped,reason=\"signal-received\",signal-name=\"SIGSEGV\",thread-id=\"1\""
            ),
            Some(StoppedKind::Signalled {
                signal: "SIGSEGV".to_string()
            })
        );
        assert_eq!(
            classify_stopped("*stopped,reason=\"exited-normally\""),
            Some(StoppedKind::Exited { code: Some(0) })
        );
        // MI exit codes are octal: "03" is 3, "0177" is 127.
        assert_eq!(
            classify_stopped("*stopped,reason=\"exited\",exit-code=\"03\""),
            Some(StoppedKind::Exited { code: Some(3) })
        );
        assert_eq!(
            classify_stopped("*stopped,reason=\"exited\",exit-code=\"0177\""),
            Some(StoppedKind::Exited { code: Some(127) })
        );
        assert_eq!(classify_stopped("*running,thread-id=\"all\""), None);
        assert!(is_running_record("*running,thread-id=\"all\""));
        assert!(!is_running_record("*stopped,reason=\"exited-normally\""));
    }

    #[test]
    fn parses_mi_errors_with_escapes() {
        assert_eq!(
            parse_mi_error("^error,msg=\"Selected thread is running.\""),
            Some("Selected thread is running.".to_string())
        );
        assert_eq!(
            parse_mi_error("^error,msg=\"No symbol \\\"x\\\" in current context.\""),
            Some("No symbol \"x\" in current context.".to_string())
        );
        assert_eq!(parse_mi_error("^done"), None);
    }

    fn sample(funcs: &[(&str, Option<(&str, u32)>)]) -> ProfileSample {
        ProfileSample {
            frames: funcs
                .iter()
                .map(|(func, loc)| ProfileFrame {
                    func: func.to_string(),
                    file: loc.map(|(f, _)| PathBuf::from(f)),
                    line: loc.map(|(_, l)| l),
                })
                .collect(),
        }
    }

    #[test]
    fn aggregate_ranks_by_self_then_total() {
        let samples = vec![
            sample(&[
                ("hot", Some(("/p/src/main.rs", 5))),
                ("main", Some(("/p/src/main.rs", 13))),
            ]),
            sample(&[
                ("hot", Some(("/p/src/main.rs", 5))),
                ("main", Some(("/p/src/main.rs", 13))),
            ]),
            sample(&[
                ("hot", Some(("/p/src/main.rs", 6))),
                ("main", Some(("/p/src/main.rs", 13))),
            ]),
            sample(&[("cold", Some(("/p/src/main.rs", 9))), ("main", None)]),
        ];
        let spots = aggregate(&samples);
        assert_eq!(spots.len(), 3);
        assert_eq!(spots[0].func, "hot");
        assert_eq!(spots[0].self_samples, 3);
        assert_eq!(spots[0].total_samples, 3);
        assert!((spots[0].self_pct - 75.0).abs() < 0.001);
        // Most frequent self location wins (line 5, twice).
        assert_eq!(spots[0].line, Some(5));
        assert_eq!(spots[1].func, "cold");
        assert_eq!(spots[1].self_samples, 1);
        // main is never innermost but is in every stack.
        assert_eq!(spots[2].func, "main");
        assert_eq!(spots[2].self_samples, 0);
        assert_eq!(spots[2].total_samples, 4);
        assert!((spots[2].total_pct - 100.0).abs() < 0.001);
        assert_eq!(spots[2].line, Some(13));
    }

    #[test]
    fn aggregate_counts_recursion_once_per_sample() {
        let samples = vec![sample(&[("fib", None), ("fib", None), ("fib", None)])];
        let spots = aggregate(&samples);
        assert_eq!(spots.len(), 1);
        assert_eq!(spots[0].self_samples, 1);
        assert_eq!(spots[0].total_samples, 1);
        assert!((spots[0].total_pct - 100.0).abs() < 0.001);
        assert_eq!(spots[0].file, None);
    }

    #[test]
    fn aggregate_of_no_samples_is_empty() {
        assert!(aggregate(&[]).is_empty());
    }

    #[test]
    fn profile_build_env_keeps_debug_info() {
        // The build must not touch the user's Cargo.toml: the
        // debug-info override rides on cargo's profile env vars.
        assert!(PROFILE_BUILD_ENV.contains(&("CARGO_PROFILE_RELEASE_DEBUG", "true")));
        assert!(PROFILE_BUILD_ENV.contains(&("CARGO_PROFILE_RELEASE_STRIP", "false")));
    }

    /// Live end-to-end: profile a throwaway cargo project whose
    /// hot function is known, with real gdb, and assert it tops
    /// the list. Ignored by default (needs gdb + a release
    /// build); run explicitly:
    /// `cargo test -p rustide-core live_profile_round_trip -- --ignored`
    #[cfg(unix)]
    #[test]
    #[ignore = "needs gdb and a cargo release build; run explicitly"]
    fn live_profile_round_trip() {
        use std::sync::mpsc::channel;

        let gdb = ["/usr/bin/gdb", "/usr/local/bin/gdb"]
            .iter()
            .map(PathBuf::from)
            .find(|p| p.exists())
            .expect("gdb installed for the live profile test");
        let dir = std::env::temp_dir().join(format!("rustide-live-profile-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"live-probe\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("src/main.rs"),
            "#[inline(never)]\nfn hot_loop() -> u64 {\n    let mut acc = 0u64;\n    for i in 0..1_200_000_000u64 {\n        acc = acc.wrapping_add(i ^ (acc << 1));\n    }\n    acc\n}\nfn main() {\n    println!(\"starting\");\n    println!(\"done {}\", hot_loop());\n}\n",
        )
        .unwrap();
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
        let build = std::process::Command::new(&cargo)
            .args(["build", "--release"])
            .envs(PROFILE_BUILD_ENV.iter().copied())
            .current_dir(&dir)
            .output()
            .expect("cargo build runs");
        assert!(
            build.status.success(),
            "release build failed: {}",
            String::from_utf8_lossy(&build.stderr)
        );
        let program = dir.join("target/release/live-probe");
        let (tx, rx) = channel::<ProfileEvent>();
        let stop = Arc::new(AtomicBool::new(false));
        run_profile(&gdb, &program, &dir, DEFAULT_SAMPLE_INTERVAL, stop, tx);
        let mut output = Vec::new();
        let mut report = None;
        for event in rx {
            match event {
                ProfileEvent::Output(line) => output.push(line),
                ProfileEvent::Progress { .. } => {}
                ProfileEvent::Finished(result) => report = Some(result),
            }
        }
        let report = report.expect("Finished event").expect("profile succeeds");
        assert!(
            output.iter().any(|l| l.contains("starting")),
            "program output streamed: {output:?}"
        );
        assert_eq!(report.exit_code, Some(0));
        assert!(!report.stopped_early);
        assert!(
            report.total_samples >= 10,
            "enough samples to rank: {}",
            report.total_samples
        );
        let top = &report.hot_spots[0];
        assert!(
            top.func.contains("hot_loop"),
            "hot_loop tops the list, got {} (all: {:?})",
            top.func,
            report
                .hot_spots
                .iter()
                .map(|s| (s.func.as_str(), s.self_samples))
                .collect::<Vec<_>>()
        );
        assert!(top.self_pct > 50.0, "hot_loop dominates: {}%", top.self_pct);
        assert!(
            top.file
                .as_ref()
                .is_some_and(|f| f.ends_with("src/main.rs")),
            "location from debug info: {:?}",
            top.file
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
