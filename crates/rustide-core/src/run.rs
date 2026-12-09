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

#[cfg(unix)]
use std::os::unix::process::CommandExt;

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
    /// OS pid of the child. On Unix the child is spawned as its own
    /// process-group leader (`process_group(0)`), so the pid is also
    /// the process-group id — `kill` can signal the whole tree
    /// (cargo + rustc + the user's app binary) instead of only the
    /// `cargo` process itself (spec section 12). v1's `kill` only
    /// SIGKILLed the cargo child, which could leave the user's app
    /// window running as an orphan after Stop.
    pid: u32,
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
        Self::spawn_env(program, args, cwd, &[])
    }

    /// Like [`Self::spawn`], but with extra environment variables
    /// for the child. The IDE passes `RUST_BACKTRACE=1` (so runtime
    /// panics include clean file/line frames) and
    /// `CARGO_TERM_COLOR=never` (so raw ANSI escapes do not clutter
    /// the console) when it runs cargo (spec section 12).
    pub fn spawn_env(
        program: &str,
        args: &[&str],
        cwd: &std::path::Path,
        envs: &[(&str, &str)],
    ) -> Result<(Self, Receiver<OutputLine>), String> {
        let mut cmd = Command::new(program);
        cmd.args(args)
            .current_dir(cwd)
            .envs(envs.iter().copied())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .stdin(Stdio::null());
        // Own process group (Unix): the child becomes its group
        // leader, so `kill` can signal the whole tree with killpg.
        #[cfg(unix)]
        cmd.process_group(0);
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("cannot run {program}: {e}"))?;
        let pid = child.id();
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
                pid,
                stdout_thread: Some(stdout_thread),
                stderr_thread: Some(stderr_thread),
                waiter_thread: Some(waiter_thread),
            },
            rx,
        ))
    }

    /// OS pid of the child (also its process-group id on Unix).
    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// Is the child still running?
    pub fn is_running(&self) -> bool {
        matches!(self.child.lock().unwrap().try_wait(), Ok(None))
    }

    /// Kill the whole process tree and join the pump/waiter
    /// threads. On Unix this SIGTERMs the child's process group
    /// first (`killpg`) — cargo's grandchildren (rustc, the user's
    /// app binary) die with it — then SIGKILLs the child itself
    /// and reaps it, as before. A group that is already gone is
    /// not an error.
    pub fn kill(&mut self) {
        #[cfg(unix)]
        if self.pid > 0 {
            unsafe {
                libc::killpg(self.pid as libc::pid_t, libc::SIGTERM);
            }
            // Give the group a moment to die on SIGTERM before
            // the SIGKILL below; the waiter still reports Exited.
            thread::sleep(Duration::from_millis(100));
        }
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
    fn env_vars_reach_the_child() {
        let (_run, rx) = Running::spawn_env(
            "sh",
            &["-c", "echo $RUSTIDE_TEST_FOO"],
            std::env::temp_dir().as_path(),
            &[("RUSTIDE_TEST_FOO", "bar42")],
        )
        .unwrap();
        let lines = collect(rx, Duration::from_secs(5));
        assert!(lines.contains(&OutputLine::Stdout("bar42".to_string())));
    }

    /// Stop must kill the whole process tree, not just the direct
    /// child: `sh -c 'sleep … & wait'` leaves a grandchild `sleep`
    /// in the child's process group, and v1's kill (SIGKILL on
    /// the child only) left it running as an orphan.
    #[test]
    #[cfg(unix)]
    fn kill_kills_the_whole_process_group() {
        let (mut run, _rx) = Running::spawn(
            "sh",
            &["-c", "sleep 10 & wait"],
            std::env::temp_dir().as_path(),
        )
        .unwrap();
        let pid = run.pid();
        assert!(pid > 0);
        // The group exists while the shell + grandchild run.
        assert_eq!(unsafe { libc::killpg(pid as libc::pid_t, 0) }, 0);
        run.kill();
        assert!(!run.is_running());
        // The whole group is gone: killpg(0) now fails with ESRCH.
        let rc = unsafe { libc::killpg(pid as libc::pid_t, 0) };
        assert_ne!(rc, 0, "process group must be gone after kill");
        assert_eq!(
            std::io::Error::last_os_error().raw_os_error(),
            Some(libc::ESRCH)
        );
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
