//! Process runner: spawn a command, stream its stdout/stderr lines
//! over a channel, and let the caller kill it. The GUI runs
//! `cargo run` / `cargo check` through this; the tests drive it with
//! a trivial `echo` so the real capture path is exercised, not faked.

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::codegen::{
    form_program_file_name, form_ui_module_file_name, snake_ident, GENERATED_PROGRAM_MARKER,
};
use crate::form::Form;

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

/// What Run must regenerate from the open form before launching,
/// so the window shows the form as designed — never a stale copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunRegeneration {
    /// `src/<form>_ui.rs`, the module a graphical project's
    /// user-owned `src/main.rs` declares.
    UiModule,
    /// `src/bin/<form>.rs`, the standalone generated program.
    FormBin,
    /// `qml/main.qml`, the generated Qt Quick window a KDE
    /// project's cxx-qt main loads (GTK/Qt Stage 1).
    QmlMain,
    /// `fmain.tui`, the generated tok-ui component, plus
    /// missing handler stubs in `fmain.js` (Tok/tok-ui
    /// target, 2026-12-16).
    TokUiComponent,
}

/// The Run rule, decided in one place so the UI, the README and
/// the tests all describe the same thing:
///
/// * No form open: plain `cargo run` — the project's main binary.
/// * A form is open and `src/main.rs` declares its generated UI
///   module (`mod f_main_ui;`, the Graphical scaffold shape):
///   regenerate the module from the current form, insert any
///   missing handler stubs into `main.rs`, then `cargo run`.
/// * A form is open in any other project: regenerate the
///   standalone program at `src/bin/<form>.rs` and run it with
///   `cargo run --bin <form>` — the project's own `main.rs` is
///   never touched.
/// * A generated file that exists without the RustyIDE marker is
///   hand-written: it is run as-is, never overwritten, and the
///   explanation says form changes are not included.
///
/// Either form path also ensures the libcosmic dependency the
/// generated code needs (added to Cargo.toml, and logged, only
/// when absent). The explanation is shown in the console before
/// the exact cargo command, so nothing about Run is silent magic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunPlan {
    /// Program to spawn: `"cargo"` for Rust projects, the
    /// found `tokui`/`tokc` (or `sh` chain) for Tok ones.
    /// Empty = tool not found; explanation says where it
    /// looked and Run must not spawn anything.
    pub program: String,
    /// Arguments, e.g. `["run"]` or `["run", "--bin", "f_main"]`.
    pub args: Vec<String>,
    /// Short label for the running process.
    pub label: String,
    /// Plain-language reason, logged before launching.
    pub explanation: String,
    /// Generated file to rewrite from the open form first.
    pub regenerate: Option<RunRegeneration>,
    /// Add the libcosmic dependency to Cargo.toml if absent.
    pub ensure_libcosmic: bool,
    /// Add the webkit6 dependency to Cargo.toml if absent
    /// (GTK form with a visible WebView being regenerated).
    pub ensure_webkit6: bool,
    /// Insert missing handler stubs into `src/main.rs` first
    /// (UI-module path only; the standalone program carries its
    /// own handlers).
    pub insert_handler_stubs: bool,
}

/// Decide what Run launches for `project_path` with `form` open
/// in the designer (see [`RunPlan`] for the rule).
pub fn plan_run(project_path: &Path, form: Option<&Form>) -> RunPlan {
    // Tok / tok-ui project (tokui.toml marker): no cargo.
    // With a form open, regenerate fmain.tui (+ handler
    // stubs) and compile it with the tokui compiler to
    // HTML + PPM preview — the interactive runtime host
    // needs rust-services, so compile-preview is the honest
    // standalone Run, and the explanation says so. Without
    // a form, compile + run main.tok with tokc.
    if project_path.join("tokui.toml").is_file() {
        return plan_run_tok_ui(project_path, form);
    }
    let Some(form) = form else {
        return RunPlan {
            program: "cargo".to_string(),
            args: vec!["run".to_string()],
            label: "cargo run".to_string(),
            explanation: "Run: no form open — running the project's main binary.".to_string(),
            regenerate: None,
            ensure_libcosmic: false,
            ensure_webkit6: false,
            insert_handler_stubs: false,
        };
    };
    // KDE/Qt: cxx-qt in Cargo.toml means the form generates
    // qml/main.qml (the file main.rs loads); hand-written QML
    // without the marker is run as-is, never overwritten.
    let cargo = std::fs::read_to_string(project_path.join("Cargo.toml")).unwrap_or_default();
    if cargo.contains("cxx-qt") {
        let qml_existing = std::fs::read_to_string(project_path.join("qml/main.qml")).ok();
        let qml_generated = qml_existing
            .as_deref()
            .is_some_and(|c| c.contains(GENERATED_PROGRAM_MARKER));
        let regenerate = if qml_existing.is_none() || qml_generated {
            Some(RunRegeneration::QmlMain)
        } else {
            None
        };
        let explanation = if regenerate.is_some() {
            format!(
                "Run: form {} is open in a KDE/Qt project — regenerating \
                 qml/main.qml from the current form, then cargo run.",
                form.name
            )
        } else {
            "Run: qml/main.qml exists and was not generated by RustyIDE — \
             running the project as-is; designer changes are not included."
                .to_string()
        };
        return RunPlan {
            program: "cargo".to_string(),
            args: vec!["run".to_string()],
            label: "cargo run".to_string(),
            explanation,
            regenerate,
            ensure_libcosmic: false,
            ensure_webkit6: false,
            insert_handler_stubs: false,
        };
    }
    let is_gtk = cargo.contains("gtk4");
    let module_file = form_ui_module_file_name(form);
    let module_stem = module_file.trim_end_matches(".rs");
    let main_rs = std::fs::read_to_string(project_path.join("src/main.rs")).unwrap_or_default();
    let declares_module = main_rs.contains(&format!("mod {module_stem};"));
    let module_path = project_path.join("src").join(&module_file);
    let module_existing = std::fs::read_to_string(&module_path).ok();
    let module_generated = module_existing
        .as_deref()
        .is_some_and(|c| c.contains(GENERATED_PROGRAM_MARKER));
    if declares_module || module_generated {
        let regenerate = if module_existing.is_none() || module_generated {
            Some(RunRegeneration::UiModule)
        } else {
            None
        };
        let explanation = if regenerate.is_some() {
            format!(
                "Run: form {} is open and src/main.rs runs its generated UI module — \
                 regenerating src/{module_file} from the current form, then cargo run.",
                form.name
            )
        } else {
            format!(
                "Run: src/{module_file} exists and was not generated by RustyIDE — \
                 running the project as-is; designer changes are not included."
            )
        };
        return RunPlan {
            program: "cargo".to_string(),
            args: vec!["run".to_string()],
            label: "cargo run".to_string(),
            explanation,
            regenerate,
            ensure_libcosmic: !is_gtk,
            ensure_webkit6: is_gtk
                && regenerate.is_some()
                && crate::toolkit::form_needs_webkit6(form),
            insert_handler_stubs: regenerate.is_some(),
        };
    }
    let bin_file = form_program_file_name(form);
    let bin_stem = snake_ident(&form.name);
    let bin_existing = std::fs::read_to_string(project_path.join("src/bin").join(&bin_file)).ok();
    let bin_generated = bin_existing
        .as_deref()
        .is_some_and(|c| c.contains(GENERATED_PROGRAM_MARKER));
    let regenerate = if bin_existing.is_none() || bin_generated {
        Some(RunRegeneration::FormBin)
    } else {
        None
    };
    let explanation = if regenerate.is_some() {
        format!(
            "Run: form {} is open — regenerating src/bin/{bin_file} from the current \
             form and running it (the project's own src/main.rs is not touched).",
            form.name
        )
    } else {
        format!(
            "Run: src/bin/{bin_file} exists and was not generated by RustyIDE — \
             running it as-is; designer changes are not included."
        )
    };
    RunPlan {
        program: "cargo".to_string(),
        args: vec!["run".to_string(), "--bin".to_string(), bin_stem.clone()],
        label: format!("cargo run --bin {bin_stem}"),
        explanation,
        regenerate,
        ensure_libcosmic: !is_gtk,
        ensure_webkit6: is_gtk && regenerate.is_some() && crate::toolkit::form_needs_webkit6(form),
        insert_handler_stubs: false,
    }
}

fn plan_run_tok_ui(project_path: &Path, form: Option<&Form>) -> RunPlan {
    match form {
        Some(form) => {
            let tui_existing = std::fs::read_to_string(project_path.join("fmain.tui")).ok();
            let tui_generated = tui_existing
                .as_deref()
                .is_some_and(|c| c.contains(GENERATED_PROGRAM_MARKER));
            let regenerate = if tui_existing.is_none() || tui_generated {
                Some(RunRegeneration::TokUiComponent)
            } else {
                None
            };
            match crate::tok::find_tokui(project_path) {
                Some(tool) => {
                    let mut args = tool.prefix_args.clone();
                    args.extend([
                        "fmain.tui".to_string(),
                        "--html".to_string(),
                        "fmain.html".to_string(),
                        "--ppm".to_string(),
                        "fmain.ppm".to_string(),
                        "--w".to_string(),
                        form.width.to_string(),
                        "--h".to_string(),
                        form.height.to_string(),
                    ]);
                    RunPlan {
                        program: tool.program.clone(),
                        args,
                        label: "tokui compile fmain.tui".to_string(),
                        explanation: format!(
                            "Run: form {} is open in a Tok/tok-ui project — {} fmain.tui, then compiling with tokui (found at {}) to fmain.html + fmain.ppm preview. The interactive tok-ui runtime host needs rust-services; this compile is the standalone check.",
                            form.name,
                            if regenerate.is_some() {
                                "regenerating"
                            } else {
                                "keeping hand-written"
                            },
                            tool.found_at
                        ),
                        regenerate,
                        ensure_libcosmic: false,
            ensure_webkit6: false,
                        insert_handler_stubs: regenerate.is_some(),
                    }
                }
                None => RunPlan {
                    program: String::new(),
                    args: Vec::new(),
                    label: "tokui (not found)".to_string(),
                    explanation: format!(
                        "Run: tokui compiler not found — looked in {}. Build it in the tok-ui checkout (`./build.sh`) or set TOKUI=/path/to/tokui. The form was still regenerated to fmain.tui.",
                        crate::tok::tokui_search_description(project_path)
                    ),
                    regenerate,
                    ensure_libcosmic: false,
            ensure_webkit6: false,
                    insert_handler_stubs: regenerate.is_some(),
                },
            }
        }
        None => match crate::tok::find_tokc(project_path) {
            Some(tool) => {
                let compile = tool.display_command(&[
                    "main.tok".to_string(),
                    "--target".to_string(),
                    "x86_64".to_string(),
                    "--exe".to_string(),
                    "-o".to_string(),
                    "main".to_string(),
                ]);
                RunPlan {
                    program: "sh".to_string(),
                    args: vec!["-c".to_string(), format!("{compile} && ./main.elf")],
                    label: "tokc main.tok + run".to_string(),
                    explanation: format!(
                        "Run: no form open in a Tok/tok-ui project — compiling main.tok with tokc (found at {}) and running it.",
                        tool.found_at
                    ),
                    regenerate: None,
                    ensure_libcosmic: false,
            ensure_webkit6: false,
                    insert_handler_stubs: false,
                }
            }
            None => RunPlan {
                program: String::new(),
                args: Vec::new(),
                label: "tokc (not found)".to_string(),
                explanation: format!(
                    "Run: tokc not found — looked in {}. Install Tok or set TOKC=/path/to/tokc.",
                    crate::tok::tokc_search_description(project_path)
                ),
                regenerate: None,
                ensure_libcosmic: false,
                ensure_webkit6: false,
                insert_handler_stubs: false,
            },
        },
    }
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
    /// The waiter thread. It also owns the stdout/stderr pump
    /// threads: on child exit it joins them (bounded — see
    /// `spawn_env`) before reporting `Exited`, so the exit line
    /// is really last and no output line is lost.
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
        // lost) and report the exit code last. The pumps own the
        // channel sends, so the waiter must own the pump threads:
        // a fixed 50 ms sleep was not enough under load — the
        // waiter could send `Exited` before a pump thread was
        // even scheduled, and a reader that stops at `Exited`
        // then lost the last stdout/stderr lines (flaky
        // `echo_stdout_is_captured` under a parallel test run).
        // The join is bounded (500 ms): a grandchild holding a
        // pipe open must not stall the exit report forever.
        let waiter_child = Arc::clone(&shared);
        let tx_wait = tx.clone();
        let waiter_thread = thread::spawn(move || {
            let mut stdout_thread = Some(stdout_thread);
            let mut stderr_thread = Some(stderr_thread);
            loop {
                let status = {
                    let mut guard = waiter_child.lock().unwrap();
                    guard.try_wait().ok().flatten()
                };
                match status {
                    Some(status) => {
                        let deadline = std::time::Instant::now() + Duration::from_millis(500);
                        while !stdout_thread.as_ref().is_some_and(|t| t.is_finished())
                            || !stderr_thread.as_ref().is_some_and(|t| t.is_finished())
                        {
                            if std::time::Instant::now() >= deadline {
                                break;
                            }
                            thread::sleep(Duration::from_millis(5));
                        }
                        if let Some(t) = stdout_thread.take() {
                            let _ = t.join();
                        }
                        if let Some(t) = stderr_thread.take() {
                            let _ = t.join();
                        }
                        let _ = tx_wait.send(OutputLine::Exited(status.code()));
                        break;
                    }
                    None => thread::sleep(Duration::from_millis(10)),
                }
            }
        });

        Ok((
            Self {
                child: shared,
                pid,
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

    /// Kill the whole process tree and join the waiter thread
    /// (which itself joins the stdout/stderr pumps, bounded).
    /// On Unix this SIGTERMs the child's process group first
    /// (`killpg`) — cargo's grandchildren (rustc, the user's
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

    fn plan_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("rustide-plan-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        dir
    }

    #[test]
    fn plan_run_no_form_is_plain_cargo_run() {
        let dir = plan_dir("noform");
        let plan = plan_run(&dir, None);
        assert_eq!(plan.args, vec!["run"]);
        assert_eq!(plan.regenerate, None);
        assert!(!plan.ensure_libcosmic);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn plan_run_graphical_entry_regenerates_ui_module() {
        let dir = plan_dir("graphical");
        std::fs::write(
            dir.join("src/main.rs"),
            "mod f_main_ui;\nfn main() -> cosmic::iced::Result { f_main_ui::run() }\n",
        )
        .unwrap();
        let form = crate::project::hello_world_form();
        let plan = plan_run(&dir, Some(&form));
        assert_eq!(plan.args, vec!["run"]);
        assert_eq!(plan.regenerate, Some(RunRegeneration::UiModule));
        assert!(plan.ensure_libcosmic);
        assert!(plan.insert_handler_stubs);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn plan_run_form_in_console_project_runs_generated_bin() {
        let dir = plan_dir("consoleform");
        std::fs::write(
            dir.join("src/main.rs"),
            "fn main() { println!(\"cli\"); }\n",
        )
        .unwrap();
        let form = crate::project::hello_world_form();
        let plan = plan_run(&dir, Some(&form));
        assert_eq!(plan.args, vec!["run", "--bin", "f_main"]);
        assert_eq!(plan.regenerate, Some(RunRegeneration::FormBin));
        assert!(plan.ensure_libcosmic);
        assert!(!plan.insert_handler_stubs);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn plan_run_never_overwrites_hand_written_generated_files() {
        let form = crate::project::hello_world_form();
        // Hand-written src/bin/f_main.rs: run as-is.
        let dir = plan_dir("handbin");
        std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
        std::fs::create_dir_all(dir.join("src/bin")).unwrap();
        std::fs::write(dir.join("src/bin/f_main.rs"), "fn main() {}\n").unwrap();
        let plan = plan_run(&dir, Some(&form));
        assert_eq!(plan.args, vec!["run", "--bin", "f_main"]);
        assert_eq!(plan.regenerate, None);
        assert!(plan.explanation.contains("not generated by RustyIDE"));
        let _ = std::fs::remove_dir_all(&dir);
        // Hand-written UI module behind a graphical main: run main as-is.
        let dir = plan_dir("handmodule");
        std::fs::write(dir.join("src/main.rs"), "mod f_main_ui;\nfn main() {}\n").unwrap();
        std::fs::write(dir.join("src/f_main_ui.rs"), "pub fn run() {}\n").unwrap();
        let plan = plan_run(&dir, Some(&form));
        assert_eq!(plan.args, vec!["run"]);
        assert_eq!(plan.regenerate, None);
        assert!(!plan.insert_handler_stubs);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn plan_run_kde_regenerates_qml_and_gnome_skips_libcosmic() {
        let form = crate::project::hello_world_form();
        // KDE: cxx-qt Cargo -> qml/main.qml regeneration.
        let dir = plan_dir("kdeform");
        std::fs::write(dir.join("Cargo.toml"), "[dependencies]\ncxx-qt = \"0.7\"\n").unwrap();
        std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
        let plan = plan_run(&dir, Some(&form));
        assert_eq!(plan.args, vec!["run"]);
        assert_eq!(plan.regenerate, Some(RunRegeneration::QmlMain));
        assert!(!plan.ensure_libcosmic);
        let _ = std::fs::remove_dir_all(&dir);
        // GNOME: gtk4 Cargo + ui module -> regenerate, no libcosmic.
        let dir = plan_dir("gnomeform");
        std::fs::write(dir.join("Cargo.toml"), "[dependencies]\ngtk4 = \"0.9\"\n").unwrap();
        std::fs::write(dir.join("src/main.rs"), "mod f_main_ui;\nfn main() {}\n").unwrap();
        let plan = plan_run(&dir, Some(&form));
        assert_eq!(plan.regenerate, Some(RunRegeneration::UiModule));
        assert!(
            !plan.ensure_libcosmic,
            "GTK project must not gain libcosmic"
        );
        assert!(plan.insert_handler_stubs);
        assert!(!plan.ensure_webkit6, "no WebView, no webkit6");
        // Same GNOME project, form gains a WebView: Run
        // must ensure the webkit6 dependency it generates.
        let mut web_form = form.clone();
        web_form.add_control(crate::form::ControlKind::WebView, 10, 200);
        let plan = plan_run(&dir, Some(&web_form));
        assert!(plan.ensure_webkit6);
        assert!(!plan.ensure_libcosmic);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn plan_run_tok_ui_regenerates_component() {
        let dir = plan_dir("tokuiform");
        std::fs::write(dir.join("tokui.toml"), "toolkit = \"tok-ui\"\n").unwrap();
        let form = crate::project::hello_world_form();
        let plan = plan_run(&dir, Some(&form));
        assert_eq!(plan.regenerate, Some(RunRegeneration::TokUiComponent));
        assert!(!plan.ensure_libcosmic);
        assert!(plan.insert_handler_stubs);
        if plan.program.is_empty() {
            // No tokui anywhere reachable: honest not-found.
            assert!(
                plan.explanation.contains("tokui compiler not found"),
                "{}",
                plan.explanation
            );
        } else {
            assert!(
                plan.args.iter().any(|a| a == "fmain.tui"),
                "{:?}",
                plan.args
            );
            assert!(
                plan.explanation.contains("fmain.html"),
                "{}",
                plan.explanation
            );
        }
        // Hand-written fmain.tui is kept, not overwritten.
        std::fs::write(dir.join("fmain.tui"), "window \"Mine\" { label \"hi\" }\n").unwrap();
        let plan = plan_run(&dir, Some(&form));
        assert_eq!(plan.regenerate, None);
        let _ = std::fs::remove_dir_all(&dir);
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
