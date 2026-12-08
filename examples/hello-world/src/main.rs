//! hello-world — graphical application created by RustyIDE.
//!
//! Form FMain is defined in `forms/FMain.form.json`.
//! Double-click a control in the designer to add its event handler here.

fn main() {
    println!("Hello from hello-world!");
    println!("Form FMain: Button1 says Hello.");
}

/// Button1 clicked — the HelloWorld event (FMain.Button1).
fn button1_click() {
    println!("Hello!");
}
