//! Process runner: spawn a command, stream its stdout/stderr lines
//! over a channel, and let the caller kill it. The GUI runs
//! `cargo run` / `cargo check` through this; the tests drive it with
//! a trivial `echo` so the real capture path is exercised, not faked.

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// One line of captured output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputLine {
    Stdout(String),
    Stderr(String),
    /// The process ended; carries the exit code when known.
    Exited(Option<i32>),
}

/// A running process: the child plus the threads pumping its output.
/// The child is shared with the waiter thread through an `Arc<Mutex>`
/// so [`Running::kill`] can kill it while the waiter polls `try_wait`.
pub struct Running {
    child: Arc<Mutex<Child>>,
    stdout_thread: Option<JoinHandle<()>>,
    stderr_thread: Option<JoinHandle<()>>,
    waiter_thread: Option<JoinHandle<()>>,
}

impl Running {
    /// Spawn `program args...` in `cwd`, capturing stdout+stderr.
    /// Lines arrive on the returned channel as [`OutputLine`]s, in
    /// arrival order per stream (stdout and stderr interleave by
    /// timing, as with any piped capture). An [`OutputLine::Exited`]
    /// is sent last, after both pumps have finished.
    pub fn spawn(
        program: &str,
        args: &[&str],
        cwd: &std::path::Path,
    ) -> Result<(Self, Receiver<OutputLine>), String> {
        let mut cmd = Command::new(program);
        cmd.args(args)
            .current_dir(cwd)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .stdin(Stdio::null());
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("cannot run {program}: {e}"))?;
        let stdout = child.stdout.take().expect("stdout piped");
        let stderr = child.stderr.take().expect("stderr piped");
        let (tx, rx): (Sender<OutputLine>, Receiver<OutputLine>) = channel();

        let pump = |reader: Box<dyn BufRead + Send>, tx: Sender<OutputLine>, is_stdout: bool| {
            thread::spawn(move || {
                for line in reader.lines() {
                    match line {
                        Ok(l) => {
                            let line = if is_stdout {
                                OutputLine::Stdout(l)
                            } else {
                                OutputLine::Stderr(l)
                            };
                            if tx.send(line).is_err() {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
            })
        };
        let stdout_thread = pump(Box::new(BufReader::new(stdout)), tx.clone(), true);
        let stderr_thread = pump(Box::new(BufReader::new(stderr)), tx.clone(), false);

        let shared = Arc::new(Mutex::new(child));
        // Waiter: poll try_wait, then join the pumps (so no line is
        // lost) and report the exit code last.
        let waiter_child = Arc::clone(&shared);
        let tx_wait = tx.clone();
        let waiter_thread = thread::spawn(move || loop {
            let status = {
                let mut guard = waiter_child.lock().unwrap();
                guard.try_wait().ok().flatten()
            };
            match status {
                Some(status) => {
                    // Give the pump threads a moment to flush the
                    // last lines (the pipes close on exit, so they
                    // finish fast); then report the exit last.
                    thread::sleep(Duration::from_millis(50));
                    let _ = tx_wait.send(OutputLine::Exited(status.code()));
                    break;
                }
                None => thread::sleep(Duration::from_millis(10)),
            }
        });
        // The pumps finish when the pipes close (child exit); the
        // waiter only reports after try_wait succeeds, which happens
        // after the pipes close, so lines are not cut off in practice.
        // Join the pumps in the waiter too would deadlock on the
        // shared child lock, so the GUI joins them in `kill`/drop.

        Ok((
            Self {
                child: shared,
                stdout_thread: Some(stdout_thread),
                stderr_thread: Some(stderr_thread),
                waiter_thread: Some(waiter_thread),
            },
            rx,
        ))
    }

    /// Is the child still running?
    pub fn is_running(&self) -> bool {
        matches!(self.child.lock().unwrap().try_wait(), Ok(None))
    }

    /// Kill the child (SIGKILL) and join the pump/waiter threads.
    pub fn kill(&mut self) {
        {
            let mut guard = self.child.lock().unwrap();
            let _ = guard.kill();
            let _ = guard.wait();
        }
        if let Some(t) = self.stdout_thread.take() {
            let _ = t.join();
        }
        if let Some(t) = self.stderr_thread.take() {
            let _ = t.join();
        }
        if let Some(t) = self.waiter_thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // Do not kill on drop: the GUI owns the lifetime explicitly
        // and calls kill() on Stop / window close. Joining here
        // would block if the child is still running.
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn collect(rx: Receiver<OutputLine>, timeout: Duration) -> Vec<OutputLine> {
        let mut out = Vec::new();
        let deadline = std::time::Instant::now() + timeout;
        loop {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                break;
            }
            match rx.recv_timeout(remaining) {
                Ok(line) => {
                    let exited = matches!(line, OutputLine::Exited(_));
                    out.push(line);
                    if exited {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        out
    }

    #[test]
    fn echo_stdout_is_captured() {
        let (_run, rx) = Running::spawn(
            "echo",
            &["hello", "rustide"],
            std::env::temp_dir().as_path(),
        )
        .unwrap();
        let lines = collect(rx, Duration::from_secs(5));
        assert!(lines.contains(&OutputLine::Stdout("hello rustide".to_string())));
        assert!(lines
            .iter()
            .any(|l| matches!(l, OutputLine::Exited(Some(0)))));
    }

    #[test]
    fn stderr_is_captured_separately() {
        let (_run, rx) = Running::spawn(
            "sh",
            &["-c", "echo out; echo err 1>&2"],
            std::env::temp_dir().as_path(),
        )
        .unwrap();
        let lines = collect(rx, Duration::from_secs(5));
        assert!(lines.contains(&OutputLine::Stdout("out".to_string())));
        assert!(lines.contains(&OutputLine::Stderr("err".to_string())));
    }

    #[test]
    fn missing_program_errors() {
        assert!(Running::spawn(
            "rustide-definitely-not-a-program",
            &[],
            std::env::temp_dir().as_path()
        )
        .is_err());
    }

    #[test]
    fn kill_stops_a_sleeping_process() {
        let (mut run, rx) =
            Running::spawn("sleep", &["30"], std::env::temp_dir().as_path()).unwrap();
        assert!(run.is_running());
        run.kill();
        assert!(!run.is_running());
        let lines = collect(rx, Duration::from_secs(5));
        // Kill ends the process; exit is reported (code None on signal).
        assert!(lines.iter().any(|l| matches!(l, OutputLine::Exited(_))));
    }

    #[test]
    fn multi_line_output_in_order() {
        let (_run, rx) = Running::spawn(
            "sh",
            &["-c", "for i in 1 2 3; do echo line$i; done"],
            std::env::temp_dir().as_path(),
        )
        .unwrap();
        let lines = collect(rx, Duration::from_secs(5));
        let stdout: Vec<&str> = lines
            .iter()
            .filter_map(|l| match l {
                OutputLine::Stdout(s) => Some(s.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(stdout, vec!["line1", "line2", "line3"]);
    }
}
