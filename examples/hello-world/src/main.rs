//! hello-world — graphical application created by RustyIDE.
//!
//! Form FMain is defined in `forms/FMain.form.json` and drawn by
//! the generated `src/f_main_ui.rs` module (Run regenerates it
//! from the designer, so do not edit that file). Event handlers
//! live here: double-click a control in the designer to add its
//! handler stub to this file.

mod f_main_ui;

fn main() -> cosmic::iced::Result {
    f_main_ui::run()
}

/// Button1 clicked — the HelloWorld event (FMain.Button1).
fn button1_click() {
    println!("Hello!");
}
