//! RustyIDE binary entry point. Three modes, chosen by argv in
//! `main`: the GUI (default), `--mcp` (headless project server
//! for an outside AI assistant), and `--export-font` (writes
//! the installable Tok Mono TTF). Module map for the GUI:
//! `app` owns the whole window (state, messages, rendering),
//! `flex` is the flex-tree designer canvas widget, `lsp` and
//! `dap` are the rust-analyzer / gdb child-process clients
//! whose events surface in the editor and Debug tab, and
//! `help` holds the offline Help/About content. All
//! GUI-independent logic lives in the `rustide-core` crate so
//! it stays unit-testable without a compositor.

mod app;
mod dap;
mod flex;
mod help;
mod lsp;

use std::path::PathBuf;

/// Process entry: dispatch `--mcp` / `--export-font` /
/// `--help` before any GUI setup, otherwise load settings and
/// the Tok Mono font, restore the remembered window size, and
/// hand control to libcosmic with `app::App` as the
/// application type (its `init`/`update`/`view` drive the UI).
fn main() -> cosmic::iced::Result {
    let args: Vec<String> = std::env::args().collect();
    // MCP server mode: an outside AI hooks into the project
    // over stdio JSON-RPC (the connector shape). No GUI, no
    // Wayland needed — the tools work on the project folder
    // directly. Stdout carries protocol only; errors go to
    // stderr.
    if args.get(1).map(|a| a.as_str()) == Some("--mcp") {
        let root = match args.get(2) {
            Some(path) => PathBuf::from(path),
            None => std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
        };
        match rustide_core::mcp::serve_mcp_stdio(&root, std::io::stdin(), std::io::stdout()) {
            Ok(()) => std::process::exit(0),
            Err(msg) => {
                eprintln!("rustide --mcp: {msg}");
                std::process::exit(1);
            }
        }
    }
    // Installable Tok Mono: generated from the stroke
    // source, never a binary asset in the repo.
    if args.get(1).map(|a| a.as_str()) == Some("--export-font") {
        let path = args
            .get(2)
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("TokMono.ttf"));
        let bytes = rustide_core::tok_ttf::tok_mono_ttf();
        match std::fs::write(&path, &bytes) {
            Ok(()) => {
                println!(
                    "Tok Mono written to {} ({} bytes). Install: copy to ~/.local/share/fonts/ and run fc-cache -f.",
                    path.display(),
                    bytes.len()
                );
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!(
                    "rustide --export-font: cannot write {}: {e}",
                    path.display()
                );
                std::process::exit(1);
            }
        }
    }
    if matches!(args.get(1).map(|a| a.as_str()), Some("--help" | "-h")) {
        println!(
            "RustyIDE — a Gambas-style visual Rust IDE (libcosmic, Wayland + X11, client-side decorations)\n\
             \n\
             Usage:\n\
             \x20 rustide                  open the IDE\n\
             \x20 rustide --export-font [path]  write installable TokMono.ttf\n\
             \x20 rustide --mcp [project]  serve the project to an outside AI over\n\
             \x20                          MCP (stdio JSON-RPC): list/read/write/edit/\n\
             \x20                          search files, diagnostics, build, run tests.\n\
             \x20                          File tools are jailed to the project root;\n\
             \x20                          there is no shell tool."
        );
        std::process::exit(0);
    }
    // Forced client-side decorations on Wayland and X11
    // alike (2026-12-13): our header bar with the
    // title-bar tabs is the decoration, never the WM's.
    // Tok Mono everywhere (2026-12-16): build
    // the TTF from the stroke source and load it into
    // iced's font system before the first frame, then
    // make it the default font unless Settings says
    // System. A load failure is visible on stderr and
    // in the Terminal log, with system fallback.
    let loaded_settings =
        rustide_core::settings::load_settings_from(&rustide_core::settings::settings_path())
            .unwrap_or_default();
    let choice = loaded_settings.font_choice;
    app::set_font_choice(choice);
    let loaded = load_tok_mono();
    if !loaded {
        eprintln!(
            "rustide: Tok Mono failed to load into the font system; falling back to system fonts"
        );
        app::set_font_choice(rustide_core::settings::FontChoice::System);
    }
    // Window state (2026-12-17): initial size from
    // the remembered un-maximized geometry (maximized /
    // position restore happens on the Opened event in
    // app.rs — libcosmic app Settings carries size only).
    let (win_w, win_h) = match (loaded_settings.window.width, loaded_settings.window.height) {
        (Some(w), Some(h)) => (w as f32, h as f32),
        _ => (1280.0, 800.0),
    };
    let mut settings = cosmic::app::Settings::default()
        .client_decorations(true)
        .size(cosmic::iced::Size::new(win_w, win_h));
    if loaded && choice == rustide_core::settings::FontChoice::TokMono {
        settings = settings.default_font(cosmic::iced::Font::with_name("Tok Mono"));
    }
    eprintln!(
        "rustide: renderer configured: wgpu (libcosmic wgpu feature);          if no adapter is found iced falls back to tiny-skia software          rendering silently — check GPU/driver if the UI feels slow"
    );
    cosmic::app::run::<app::App>(settings, ())
}

/// Generate + load Tok Mono; true when the font
/// system can see the family afterwards.
fn load_tok_mono() -> bool {
    use std::borrow::Cow;
    let bytes = rustide_core::tok_ttf::tok_mono_ttf();
    let mut font_system = cosmic::iced::advanced::graphics::text::font_system()
        .write()
        .unwrap();
    font_system.load_font(Cow::Owned(bytes));
    let found = font_system
        .db()
        .faces()
        .any(|face| face.families.iter().any(|(name, _)| name == "Tok Mono"));
    found
}
