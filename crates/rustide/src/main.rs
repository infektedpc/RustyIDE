mod app;
mod dap;
mod flex;
mod help;
mod lsp;

use std::path::PathBuf;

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
    if matches!(args.get(1).map(|a| a.as_str()), Some("--help" | "-h")) {
        println!(
            "RustyIDE — a Gambas-style visual Rust IDE (libcosmic, Wayland + X11, client-side decorations)\n\
             \n\
             Usage:\n\
             \x20 rustide                  open the IDE\n\
             \x20 rustide --mcp [project]  serve the project to an outside AI over\n\
             \x20                          MCP (stdio JSON-RPC): list/read/write/edit/\n\
             \x20                          search files, diagnostics, build, run tests.\n\
             \x20                          File tools are jailed to the project root;\n\
             \x20                          there is no shell tool."
        );
        std::process::exit(0);
    }
    // Forced client-side decorations on Wayland and X11
    // alike (Erin, 2026-12-13): our header bar with the
    // title-bar tabs is the decoration, never the WM's.
    cosmic::app::run::<app::App>(
        cosmic::app::Settings::default().client_decorations(true),
        (),
    )
}
