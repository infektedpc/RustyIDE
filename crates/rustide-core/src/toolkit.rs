//! Toolkit code generation (GTK/Qt Stage 1, 2026-12-15):
//! the same flat designer form (`.form.json`) generates a
//! GTK 4 program (gtk4-rs, the GNOME template's binding) or
//! a Qt Quick window (QML, the KDE template's cxx-qt + QML
//! shape), alongside the existing libcosmic generator in
//! [`crate::codegen`]. Controls keep their designed absolute
//! positions (GTK `Fixed`, QML `x`/`y`).
//!
//! Honesty rules, same as the rest of codegen: a control with
//! no Stage 1 mapping is never silently dropped — it becomes
//! a visible placeholder naming the control, and the warning
//! is returned to the caller to log, as well as embedded in
//! the generated source. Container nesting is flattened onto
//! the form surface in Stage 1 (children keep absolute form
//! coordinates) and warned about; form menus are not
//! generated yet and are warned about. Compile proof needs
//! system GTK 4 / Qt 6 libraries the sandbox lacks, so the
//! tests prove syntax (syn parse for Rust) and mapping, and
//! the on-box build is the remaining proof.

use crate::codegen::{snake_ident, GENERATED_PROGRAM_MARKER};
use crate::form::{BorderStyle, Control, ControlKind, Form};
use crate::project::ProjectKind;
use std::collections::HashSet;

/// Which GUI toolkit a generated form program targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toolkit {
    Cosmic,
    Gtk,
    Qt,
}

impl Toolkit {
    pub fn from_project_kind(kind: ProjectKind) -> Toolkit {
        match kind {
            ProjectKind::Kde => Toolkit::Qt,
            ProjectKind::Gnome => Toolkit::Gtk,
            _ => Toolkit::Cosmic,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Toolkit::Cosmic => "COSMIC (libcosmic)",
            Toolkit::Gtk => "GTK 4 (gtk4-rs)",
            Toolkit::Qt => "Qt 6 (cxx-qt + QML)",
        }
    }
}

/// Generated source plus the warnings the caller must surface
/// (unsupported controls, flattened nesting, menus).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedToolkitForm {
    pub code: String,
    pub warnings: Vec<String>,
}

/// The widget a control kind maps to per toolkit, or `None`
/// when Stage 1 has no mapping (placeholder + warning).
/// COSMIC entries name the libcosmic widget the existing
/// generator emits, so the table is the whole mapping in one
/// place.
pub fn control_mapping(kind: ControlKind, toolkit: Toolkit) -> Option<&'static str> {
    use ControlKind::*;
    Some(match (toolkit, kind) {
        // GTK 4 (gtk4-rs).
        (Toolkit::Gtk, Button) => "gtk4::Button",
        (Toolkit::Gtk, Label) => "gtk4::Label",
        (Toolkit::Gtk, TextBox) => "gtk4::Entry",
        (Toolkit::Gtk, SearchBox) => "gtk4::SearchEntry",
        (Toolkit::Gtk, TextArea) => "gtk4::TextView",
        (Toolkit::Gtk, PasswordBox) => "gtk4::PasswordEntry",
        (Toolkit::Gtk, CheckBox) => "gtk4::CheckButton",
        (Toolkit::Gtk, Toggler) => "gtk4::Switch",
        (Toolkit::Gtk, Slider) => "gtk4::Scale",
        (Toolkit::Gtk, SpinBox) => "gtk4::SpinButton",
        (Toolkit::Gtk, ProgressBar) => "gtk4::ProgressBar",
        (Toolkit::Gtk, Spinner) => "gtk4::Spinner",
        (Toolkit::Gtk, Image) => "gtk4::Picture",
        (Toolkit::Gtk, Divider) => "gtk4::Separator",
        (Toolkit::Gtk, Panel) => "gtk4::Frame (unlabelled)",
        (Toolkit::Gtk, Frame) => "gtk4::Frame",
        (Toolkit::Gtk, ScrollArea) => "gtk4::ScrolledWindow",
        (Toolkit::Gtk, Tabs) => "gtk4::Notebook",
        (Toolkit::Gtk, Dropdown) => "gtk4::DropDown",
        (Toolkit::Gtk, ListBox) => "gtk4::ListBox",
        (Toolkit::Gtk, RadioGroup) => "gtk4::CheckButton group in a Box",
        (Toolkit::Gtk, DateBox) => "gtk4::Calendar",
        (Toolkit::Gtk, ColorButton) => "gtk4::ColorDialogButton",
        (Toolkit::Gtk, Toolbar) => "gtk4::Box of Buttons",
        (Toolkit::Gtk, StatusBar) => "gtk4::Label (status text)",
        (Toolkit::Gtk, Timer) => "glib::timeout_add_local",
        // Async FileDialog / popover menu model wiring is
        // Stage 2; placeholder + warning until then.
        (Toolkit::Gtk, FileChooser) | (Toolkit::Gtk, MenuButton) => return None,
        // Qt Quick Controls (QML).
        (Toolkit::Qt, Button) => "Button",
        (Toolkit::Qt, Label) => "Label",
        (Toolkit::Qt, TextBox) => "TextField",
        (Toolkit::Qt, SearchBox) => "TextField (search placeholder)",
        (Toolkit::Qt, TextArea) => "TextArea",
        (Toolkit::Qt, PasswordBox) => "TextField (Password echo)",
        (Toolkit::Qt, CheckBox) => "CheckBox",
        (Toolkit::Qt, Toggler) => "Switch",
        (Toolkit::Qt, Slider) => "Slider",
        (Toolkit::Qt, SpinBox) => "SpinBox",
        (Toolkit::Qt, ProgressBar) => "ProgressBar",
        (Toolkit::Qt, Spinner) => "BusyIndicator",
        (Toolkit::Qt, Image) => "Image",
        (Toolkit::Qt, Divider) => "Rectangle (divider)",
        (Toolkit::Qt, Panel) => "Pane",
        (Toolkit::Qt, Frame) => "Frame",
        (Toolkit::Qt, ScrollArea) => "ScrollView + TextArea",
        (Toolkit::Qt, Tabs) => "TabBar",
        (Toolkit::Qt, Dropdown) => "ComboBox",
        (Toolkit::Qt, ListBox) => "ListView",
        (Toolkit::Qt, RadioGroup) => "Column of RadioButtons",
        (Toolkit::Qt, ColorButton) => "Button + ColorDialog",
        (Toolkit::Qt, FileChooser) => "Button + FileDialog",
        (Toolkit::Qt, MenuButton) => "Button + Menu",
        (Toolkit::Qt, Toolbar) => "Row of Buttons",
        (Toolkit::Qt, StatusBar) => "Label (status text)",
        (Toolkit::Qt, Timer) => "Timer",
        // Qt Quick Controls has no calendar widget in the
        // template's import set; placeholder + warning.
        (Toolkit::Qt, DateBox) => return None,
        // COSMIC (existing generator; table completeness).
        (Toolkit::Cosmic, _) => "libcosmic widget (codegen.rs)",
    })
}

/// QML kinds whose generated element carries a `font`
/// property (Qt Quick Controls base). Composites
/// (Column/Row), Image, Rectangle divider, BusyIndicator
/// and Timer have none — warned, not faked.
fn qml_font_applies(kind: ControlKind) -> bool {
    use ControlKind::*;
    matches!(
        kind,
        Button
            | Label
            | TextBox
            | SearchBox
            | TextArea
            | PasswordBox
            | CheckBox
            | Toggler
            | Slider
            | SpinBox
            | ProgressBar
            | Panel
            | Frame
            | Tabs
            | Dropdown
            | StatusBar
            | ColorButton
            | FileChooser
            | MenuButton
            | DateBox
    )
}

/// Warnings for generating `form` for `toolkit`: unsupported
/// visible controls, flattened container nesting, and form
/// menus (not generated in Stage 1). Empty = clean mapping.
pub fn generation_warnings(form: &Form, toolkit: Toolkit) -> Vec<String> {
    let mut warnings = Vec::new();
    for control in form.controls.iter().filter(|c| c.visible) {
        if control_mapping(control.kind, toolkit).is_none() {
            warnings.push(format!(
                "{} ({}) has no {} mapping in Stage 1 — generated as a visible placeholder, not dropped.",
                control.name,
                control.kind.label(),
                toolkit.label()
            ));
        }
        if control.parent.is_some() {
            warnings.push(format!(
                "{} is nested in a container — {} Stage 1 flattens nesting onto the form surface at its absolute position.",
                control.name,
                toolkit.label()
            ));
        }
    }
    // Gambas uniform properties: core warnings (invalid/
    // duplicate/unfireable shortcut, misplaced
    // arrangement) apply to every toolkit; then the
    // toolkit-specific limits, visible never silent.
    warnings.extend(form.property_warnings());
    for control in form.controls.iter().filter(|c| c.visible) {
        if !control.arrangement.is_none()
            && matches!(control.kind, ControlKind::Panel | ControlKind::Frame)
        {
            warnings.push(format!(
                "{} Arrangement {} is not generated for {} in Stage 1 — children keep absolute positions (COSMIC generates the row/column).",
                control.name,
                control.arrangement.label(),
                toolkit.label()
            ));
        }
        match toolkit {
            Toolkit::Gtk => {
                if control.kind == ControlKind::Button && control.parsed_shortcut().is_some() {
                    warnings.push(format!(
                        "{} Shortcut '{}' is not wired for GTK in Stage 1 — it stays in the .form.json (COSMIC/Qt fire it).",
                        control.name, control.shortcut
                    ));
                }
            }
            Toolkit::Qt => {
                if !control.border.is_none() {
                    warnings.push(format!(
                        "{} Border {} is not generated for Qt in Stage 1 — QML controls style their own background (COSMIC/GTK draw it).",
                        control.name,
                        control.border.label()
                    ));
                }
                if !form.effective_font(control).is_default() && !qml_font_applies(control.kind) {
                    warnings.push(format!(
                        "{} Font is not generated for Qt — {} has no font property in QML.",
                        control.name,
                        control.kind.label()
                    ));
                }
            }
            Toolkit::Cosmic => {}
        }
    }
    if !form.menus.is_empty() {
        warnings.push(format!(
            "Form menus ({} top-level) are not generated for {} in Stage 1 — the menu editor data stays in the .form.json.",
            form.menus.len(),
            toolkit.label()
        ));
    }
    warnings
}

fn unique(base: String, used: &mut HashSet<String>) -> String {
    if used.insert(base.clone()) {
        return base;
    }
    for n in 2.. {
        let candidate = format!("{base}_{n}");
        if used.insert(candidate.clone()) {
            return candidate;
        }
    }
    unreachable!()
}

/// Handler name per visible control, deduped in form order —
/// the same scheme `codegen::form_handler_stubs` uses, so
/// stub insertion into `src/main.rs` matches the calls.
fn handler_names(form: &Form) -> Vec<String> {
    let mut used = HashSet::new();
    form.controls
        .iter()
        .filter(|c| c.visible)
        .map(|c| {
            unique(
                format!(
                    "{}_{}",
                    snake_ident(&c.name),
                    snake_ident(crate::codegen::default_event_name(c.kind))
                ),
                &mut used,
            )
        })
        .collect()
}

fn visible_controls(form: &Form) -> Vec<&Control> {
    form.controls.iter().filter(|c| c.visible).collect()
}

fn form_title(form: &Form) -> &str {
    if form.title.trim().is_empty() {
        &form.name
    } else {
        &form.title
    }
}

fn warning_comments(warnings: &[String], prefix: &str) -> String {
    warnings
        .iter()
        .map(|w| format!("{prefix} WARNING: {w}\n"))
        .collect()
}

// ---------------------------------------------------------------- GTK

/// Standalone GTK 4 program (`src/bin/<form>.rs` shape):
/// `main`, the window, and handler definitions.
pub fn form_to_gtk_program(form: &Form) -> GeneratedToolkitForm {
    gtk_code(form, false)
}

/// GTK UI module (`src/<form>_ui.rs`): `pub fn run()`, calls
/// handlers in the crate root (`crate::button1_click()`), so
/// they live in user-owned `src/main.rs` like COSMIC.
pub fn form_to_gtk_ui_module(form: &Form) -> GeneratedToolkitForm {
    gtk_code(form, true)
}

fn gtk_code(form: &Form, ui_module: bool) -> GeneratedToolkitForm {
    let warnings = generation_warnings(form, Toolkit::Gtk);
    let handlers = handler_names(form);
    let call = |handler: &str| {
        if ui_module {
            format!("crate::{handler}")
        } else {
            handler.to_string()
        }
    };
    let mut body = String::new();
    let mut used = HashSet::new();
    // Gambas Font/Border for GTK ride one CSS provider:
    // a class per styled control (font-family/size/
    // weight/style, border frame). ToolTip is the real
    // gtk_widget_set_tooltip_text.
    let mut css_rules: Vec<String> = Vec::new();
    for (control, handler) in visible_controls(form).iter().zip(&handlers) {
        let var = unique(snake_ident(&control.name), &mut used);
        body.push_str(&gtk_widget(control, &var, &call(handler)));
        if control.kind != ControlKind::Timer {
            body.push_str(&format!(
                "    {var}.set_size_request({}, {});\n    fixed.put(&{var}, {}.0, {}.0);\n",
                control.w, control.h, control.x, control.y
            ));
            if !control.enabled {
                body.push_str(&format!("    {var}.set_sensitive(false);\n"));
            }
            if !control.tooltip.trim().is_empty() {
                body.push_str(&format!(
                    "    {var}.set_tooltip_text(Some({:?}));\n",
                    control.tooltip
                ));
            }
            let font = form.effective_font(control);
            let mut rule = String::new();
            if !font.family.trim().is_empty() {
                rule.push_str(&format!(
                    "font-family: {:?}; ",
                    font.family.trim().replace('"', "")
                ));
            }
            if font.size > 0 {
                rule.push_str(&format!("font-size: {}pt; ", font.size));
            }
            if font.bold {
                rule.push_str("font-weight: bold; ");
            }
            if font.italic {
                rule.push_str("font-style: italic; ");
            }
            match control.border {
                BorderStyle::None => {}
                BorderStyle::Plain => rule.push_str("border: 1px solid #808080; "),
                BorderStyle::Sunken => rule.push_str("border: 2px inset #808080; "),
                BorderStyle::Raised => rule.push_str("border: 2px outset #808080; "),
            }
            if !rule.is_empty() {
                let class = format!("rustide-{var}");
                css_rules.push(format!(".{class} {{ {rule}}}"));
                body.push_str(&format!("    {var}.add_css_class({class:?});\n"));
            }
        }
    }
    if !css_rules.is_empty() {
        let css = css_rules.join("\n");
        body = format!(
            "    // Gambas Font/Border properties as GTK CSS.\n    \
             let provider = gtk4::CssProvider::new();\n    \
             provider.load_from_data({css:?});\n    \
             gtk4::style_context_add_provider_for_display(\n        \
             &gtk4::gdk::Display::default().expect(\"display\"),\n        \
             &provider,\n        \
             gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,\n    \
             );\n{body}"
        );
    }
    // Gambas Tag property as data (same shape as COSMIC).
    let tags: Vec<String> = form
        .controls
        .iter()
        .filter(|c| !c.tag.is_empty())
        .map(|c| format!("({:?}, {:?})", c.name, c.tag))
        .collect();
    let tags_const = if tags.is_empty() {
        String::new()
    } else {
        format!(
            "/// Gambas Tag property per control (Properties > Tag).\n#[allow(dead_code)]\nconst CONTROL_TAGS: &[(&str, &str)] = &[{}];\n\n",
            tags.join(", ")
        )
    };
    let app_id = format!("com.example.{}", snake_ident(&form.name));
    let entry = if ui_module {
        format!(
            "pub fn run() -> gtk4::glib::ExitCode {{\n    let app = Application::builder().application_id({app_id:?}).build();\n    app.connect_activate(build_ui);\n    app.run()\n}}\n"
        )
    } else {
        format!(
            "fn main() -> gtk4::glib::ExitCode {{\n    let app = Application::builder().application_id({app_id:?}).build();\n    app.connect_activate(build_ui);\n    app.run()\n}}\n"
        )
    };
    let stubs = if ui_module {
        String::new()
    } else {
        let mut stubs = String::new();
        for stub in crate::codegen::form_handler_stubs(form) {
            // Menu stubs are not called by Stage 1 GTK code;
            // control stubs only, matched by handler name.
            if handlers.contains(&stub.0) {
                stubs.push_str(&stub.1);
                stubs.push('\n');
            }
        }
        stubs
    };
    let code = format!(
        "//! {marker} {form_name} for GTK 4 — do not edit; the designer regenerates it.\n\
         //! Build needs system GTK 4 dev libraries (`libgtk-4-dev`).\n{warnings}\n\
         use gtk4::prelude::*;\n\
         use gtk4::{{Application, ApplicationWindow, Box as GtkBox, Button, Calendar, CheckButton, ColorDialog, ColorDialogButton, DropDown, Entry, Fixed, Frame, HeaderBar, Label, ListBox, Notebook, Orientation, PasswordEntry, Picture, ProgressBar, Scale, ScrolledWindow, SearchEntry, Separator, SpinButton, Spinner, Switch, TextView}};\n\n\
         {tags_const}{entry}\n\
         fn build_ui(app: &Application) {{\n    let fixed = Fixed::new();\n{body}    let window = ApplicationWindow::builder().application(app).title({title:?}).default_width({w}).default_height({h}).child(&fixed).build();\n    window.set_titlebar(Some(&HeaderBar::new()));\n    window.present();\n}}\n\n{stubs}",
        marker = GENERATED_PROGRAM_MARKER,
        form_name = form.name,
        warnings = warning_comments(&warnings, "//!"),
        title = form_title(form),
        w = form.width,
        h = form.height,
    );
    GeneratedToolkitForm { code, warnings }
}

fn gtk_widget(c: &Control, var: &str, handler: &str) -> String {
    use ControlKind::*;
    let text = &c.text;
    let connect = c.enabled;
    let mut s = String::new();
    match c.kind {
        Button => {
            s += &format!("    let {var} = Button::with_label({text:?});\n");
            if connect {
                s += &format!("    {var}.connect_clicked(|_| {handler}());\n");
            }
        }
        Label | StatusBar => {
            s += &format!(
                "    let {var} = Label::new(Some({text:?}));\n    {var}.set_xalign(0.0);\n"
            );
        }
        TextBox => {
            s += &format!("    let {var} = Entry::new();\n    {var}.set_text({text:?});\n");
            if connect {
                s += &format!("    {var}.connect_changed(|e| {handler}(e.text().as_str()));\n");
            }
        }
        SearchBox => {
            s += &format!(
                "    let {var} = SearchEntry::new();\n    {var}.set_placeholder_text(Some({text:?}));\n"
            );
            if connect {
                s += &format!(
                    "    {var}.connect_search_changed(|e| {handler}(e.text().as_str()));\n"
                );
            }
        }
        TextArea => {
            s += &format!(
                "    let {var} = TextView::new();\n    {var}.buffer().set_text({text:?});\n"
            );
            if connect {
                s += &format!(
                    "    {var}.buffer().connect_changed(|b| {handler}(&b.text(&b.start_iter(), &b.end_iter(), false)));\n"
                );
            }
        }
        PasswordBox => {
            s += &format!(
                "    let {var} = PasswordEntry::builder().show_peek_icon(true).placeholder_text({:?}).build();\n",
                if c.placeholder.is_empty() { "Password" } else { &c.placeholder }
            );
            if connect {
                s += &format!("    {var}.connect_changed(|e| {handler}(e.text().as_str()));\n");
            }
        }
        CheckBox => {
            s += &format!(
                "    let {var} = CheckButton::with_label({text:?});\n    {var}.set_active({});\n",
                c.checked
            );
            if connect {
                s += &format!("    {var}.connect_toggled(|b| {handler}(b.is_active()));\n");
            }
        }
        Toggler => {
            s += &format!(
                "    let {var} = Switch::new();\n    {var}.set_active({});\n",
                c.checked
            );
            if connect {
                s += &format!("    {var}.connect_active_notify(|sw| {handler}(sw.is_active()));\n");
            }
        }
        Slider => {
            s += &format!(
                "    let {var} = Scale::with_range(Orientation::Horizontal, {:?}, {:?}, 1.0);\n    {var}.set_value({:?});\n",
                c.min,
                c.max.max(c.min + 1.0),
                c.clamped_value()
            );
            if connect {
                s += &format!(
                    "    {var}.connect_value_changed(|sc| {handler}(sc.value() as f32));\n"
                );
            }
        }
        SpinBox => {
            s += &format!(
                "    let {var} = SpinButton::with_range({:?}, {:?}, {:?});\n    {var}.set_value({:?});\n",
                c.min,
                c.max.max(c.min + 1.0),
                if c.step > 0.0 { c.step } else { 1.0 },
                c.clamped_value()
            );
            if connect {
                s += &format!("    {var}.connect_value_changed(|sp| {handler}(sp.value()));\n");
            }
        }
        ProgressBar => {
            let fraction = if c.max > c.min {
                ((c.clamped_value() - c.min) / (c.max - c.min)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            s += &format!(
                "    let {var} = ProgressBar::new();\n    {var}.set_fraction({fraction:?});\n"
            );
        }
        Spinner => s += &format!("    let {var} = Spinner::new();\n    {var}.start();\n"),
        Image => {
            if c.path.is_empty() {
                s += &format!("    let {var} = Picture::new();\n");
            } else {
                s += &format!("    let {var} = Picture::for_filename({:?});\n", c.path);
            }
        }
        Divider => s += &format!("    let {var} = Separator::new(Orientation::Horizontal);\n"),
        Panel => s += &format!("    let {var} = Frame::new(None);\n"),
        Frame => s += &format!("    let {var} = Frame::new(Some({text:?}));\n"),
        ScrollArea => {
            s += &format!(
                "    let {var} = ScrolledWindow::new();\n    {var}.set_child(Some(&Label::new(Some({text:?}))));\n"
            );
        }
        Tabs => {
            s += &format!("    let {var} = Notebook::new();\n");
            for (i, item) in c.items.iter().enumerate() {
                let page = c.page_texts.get(i).map(String::as_str).unwrap_or("");
                s += &format!(
                    "    {var}.append_page(&Label::new(Some({page:?})), Some(&Label::new(Some({item:?}))));\n"
                );
            }
            if let Some(sel) = c.selected_index() {
                s += &format!("    {var}.set_current_page(Some({sel}));\n");
            }
            if connect {
                s += &format!(
                    "    {var}.connect_switch_page(|_, _, page| {handler}(page as usize));\n"
                );
            }
        }
        Dropdown => {
            let items: Vec<String> = c.items.iter().map(|i| format!("{i:?}")).collect();
            s += &format!(
                "    let {var} = DropDown::from_strings(&[{}]);\n",
                items.join(", ")
            );
            if let Some(sel) = c.selected_index() {
                s += &format!("    {var}.set_selected({sel});\n");
            }
            if connect {
                s += &format!(
                    "    {var}.connect_selected_notify(|d| {handler}(d.selected() as usize));\n"
                );
            }
        }
        ListBox => {
            s += &format!("    let {var} = ListBox::new();\n");
            for item in &c.items {
                s += &format!("    {var}.append(&Label::new(Some({item:?})));\n");
            }
            if connect {
                s += &format!(
                    "    {var}.connect_row_selected(|_, row| if let Some(row) = row {{ {handler}(row.index() as usize); }});\n"
                );
            }
        }
        RadioGroup => {
            s += &format!("    let {var} = GtkBox::new(Orientation::Vertical, 4);\n");
            for (i, item) in c.items.iter().enumerate() {
                let radio = format!("{var}_radio_{i}");
                s += &format!("    let {radio} = CheckButton::with_label({item:?});\n");
                if i > 0 {
                    s += &format!("    {radio}.set_group(Some(&{var}_radio_0));\n");
                }
                if c.selected_index() == Some(i) {
                    s += &format!("    {radio}.set_active(true);\n");
                }
                if connect {
                    s += &format!(
                        "    {radio}.connect_toggled(|b| if b.is_active() {{ {handler}({i}); }});\n"
                    );
                }
                s += &format!("    {var}.append(&{radio});\n");
            }
        }
        DateBox => {
            s += &format!("    let {var} = Calendar::new();\n");
            if connect {
                s += &format!(
                    "    {var}.connect_day_selected(|cal| {handler}(cal.date().format(\"%Y-%m-%d\").map(|d| d.to_string()).as_deref().unwrap_or(\"\")));\n"
                );
            }
        }
        ColorButton => {
            s += &format!("    let {var} = ColorDialogButton::new(Some(ColorDialog::new()));\n");
            if connect {
                s += &format!(
                    "    {var}.connect_rgba_notify(|b| {{ let rgba = b.rgba(); {handler}(&format!(\"#{{:02X}}{{:02X}}{{:02X}}\", (rgba.red() * 255.0) as u8, (rgba.green() * 255.0) as u8, (rgba.blue() * 255.0) as u8)); }});\n"
                );
            }
        }
        Toolbar => {
            s += &format!("    let {var} = GtkBox::new(Orientation::Horizontal, 4);\n");
            for (i, item) in c.items.iter().enumerate() {
                let btn = format!("{var}_item_{i}");
                s += &format!("    let {btn} = Button::with_label({item:?});\n");
                if connect {
                    s += &format!("    {btn}.connect_clicked(|_| {handler}({i}));\n");
                }
                s += &format!("    {var}.append(&{btn});\n");
            }
        }
        Timer => {
            s += &format!(
                "    gtk4::glib::timeout_add_local(std::time::Duration::from_millis({}), || {{ {handler}(); gtk4::glib::ControlFlow::Continue }});\n",
                c.effective_interval_ms()
            );
        }
        FileChooser | MenuButton => {
            let placeholder = format!(
                "[{}: {} not supported in GTK Stage 1]",
                c.name,
                c.kind.label()
            );
            s += &format!("    let {var} = Label::new(Some({placeholder:?}));\n");
        }
    }
    s
}

// ----------------------------------------------------------------- Qt

fn qml_string(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string())
}

fn camel_ident(name: &str) -> String {
    let snake = snake_ident(name);
    let mut out = String::new();
    let mut upper = false;
    for ch in snake.chars() {
        if ch == '_' {
            upper = true;
        } else if upper {
            out.extend(ch.to_uppercase());
            upper = false;
        } else {
            out.push(ch);
        }
    }
    if out.is_empty() {
        "control".to_string()
    } else {
        out
    }
}

/// Qt Quick window (`qml/main.qml` shape for the cxx-qt
/// template): ApplicationWindow, controls at designed
/// positions, handler functions as QML JS functions the
/// signals call. Rust-side handlers would need a cxx-qt
/// QObject bridge — Stage 2; the JS stubs are the honest
/// Stage 1 home, named like the Rust stubs.
pub fn form_to_qml(form: &Form) -> GeneratedToolkitForm {
    let warnings = generation_warnings(form, Toolkit::Qt);
    let handlers = handler_names(form);
    let mut functions = String::new();
    for (control, handler) in visible_controls(form).iter().zip(&handlers) {
        let params = match control.kind {
            ControlKind::TextBox
            | ControlKind::SearchBox
            | ControlKind::TextArea
            | ControlKind::PasswordBox
            | ControlKind::ColorButton
            | ControlKind::FileChooser => "value",
            ControlKind::CheckBox | ControlKind::Toggler => "checked",
            ControlKind::Slider | ControlKind::SpinBox => "value",
            ControlKind::Dropdown
            | ControlKind::RadioGroup
            | ControlKind::ListBox
            | ControlKind::Tabs
            | ControlKind::MenuButton
            | ControlKind::Toolbar => "selected",
            _ => "",
        };
        functions.push_str(&format!(
            "    function {handler}({params}) {{ console.log({}); }}\n",
            qml_string(&format!(
                "{} {}",
                control.name,
                crate::codegen::default_event_name(control.kind)
            ))
        ));
    }
    let mut body = String::new();
    let mut used = HashSet::new();
    for (control, handler) in visible_controls(form).iter().zip(&handlers) {
        let id = unique(camel_ident(&control.name), &mut used);
        body.push_str(&qml_widget(form, control, &id, handler));
    }
    let code = format!(
        "// {marker} {form_name} for Qt 6 (QML) — do not edit; the designer regenerates it.\n{warnings}\
         import QtQuick\nimport QtQuick.Controls\nimport QtQuick.Layouts\nimport QtQuick.Dialogs\n\n\
         ApplicationWindow {{\n    width: {w}\n    height: {h}\n    visible: true\n    title: {title}\n\n{functions}\n{body}}}\n",
        marker = GENERATED_PROGRAM_MARKER,
        form_name = form.name,
        warnings = warning_comments(&warnings, "//"),
        w = form.width,
        h = form.height,
        title = qml_string(form_title(form)),
    );
    GeneratedToolkitForm { code, warnings }
}

fn qml_widget(form: &Form, c: &Control, id: &str, handler: &str) -> String {
    use ControlKind::*;
    let geo = format!(
        "x: {}; y: {}; width: {}; height: {}; enabled: {}; ",
        c.x, c.y, c.w, c.h, c.enabled
    );
    let text = qml_string(&c.text);
    let line = match c.kind {
        Button => format!("Button {{ id: {id}; {geo}text: {text}; onClicked: {handler}() }}"),
        Label | StatusBar => format!("Label {{ id: {id}; {geo}text: {text} }}"),
        TextBox => format!(
            "TextField {{ id: {id}; {geo}text: {text}; onTextChanged: {handler}(text) }}"
        ),
        SearchBox => format!(
            "TextField {{ id: {id}; {geo}placeholderText: {}; onTextChanged: {handler}(text) }}",
            qml_string(if c.text.is_empty() { "Search" } else { &c.text })
        ),
        PasswordBox => format!(
            "TextField {{ id: {id}; {geo}echoMode: TextInput.Password; placeholderText: {}; onTextChanged: {handler}(text) }}",
            qml_string(if c.placeholder.is_empty() { "Password" } else { &c.placeholder })
        ),
        TextArea => format!(
            "TextArea {{ id: {id}; {geo}text: {text}; onTextChanged: {handler}(text) }}"
        ),
        CheckBox => format!(
            "CheckBox {{ id: {id}; {geo}text: {text}; checked: {}; onToggled: {handler}(checked) }}",
            c.checked
        ),
        Toggler => format!(
            "Switch {{ id: {id}; {geo}text: {text}; checked: {}; onToggled: {handler}(checked) }}",
            c.checked
        ),
        Slider => format!(
            "Slider {{ id: {id}; {geo}from: {:?}; to: {:?}; value: {:?}; onValueChanged: {handler}(value) }}",
            c.min,
            c.max.max(c.min + 1.0),
            c.clamped_value()
        ),
        SpinBox => format!(
            "SpinBox {{ id: {id}; {geo}from: {}; to: {}; value: {}; onValueChanged: {handler}(value) }}",
            c.min as i32,
            c.max.max(c.min + 1.0) as i32,
            c.clamped_value() as i32
        ),
        ProgressBar => {
            let fraction = if c.max > c.min {
                ((c.clamped_value() - c.min) / (c.max - c.min)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            format!("ProgressBar {{ id: {id}; {geo}value: {fraction:?} }}")
        }
        Spinner => format!("BusyIndicator {{ id: {id}; {geo}running: true }}"),
        Image => format!(
            "Image {{ id: {id}; {geo}source: {}; fillMode: Image.PreserveAspectFit }}",
            qml_string(&c.path)
        ),
        Divider => format!("Rectangle {{ id: {id}; {geo}color: \"#808080\" }}"),
        Panel => format!("Pane {{ id: {id}; {geo}}}"),
        Frame => format!("Frame {{ id: {id}; {geo}Label {{ text: {text} }} }}"),
        ScrollArea => format!(
            "ScrollView {{ id: {id}; {geo}TextArea {{ text: {text}; readOnly: true }} }}"
        ),
        Tabs => {
            let tabs: Vec<String> = c
                .items
                .iter()
                .map(|i| format!("TabButton {{ text: {} }}", qml_string(i)))
                .collect();
            format!(
                "TabBar {{ id: {id}; {geo}currentIndex: {}; onCurrentIndexChanged: {handler}(currentIndex); {} }}",
                c.selected_index().unwrap_or(0),
                tabs.join("; ")
            )
        }
        Dropdown => {
            let items: Vec<String> = c.items.iter().map(|i| qml_string(i)).collect();
            format!(
                "ComboBox {{ id: {id}; {geo}model: [{}]; currentIndex: {}; onActivated: {handler}(index) }}",
                items.join(", "),
                c.selected_index().unwrap_or(0)
            )
        }
        ListBox => {
            let items: Vec<String> = c.items.iter().map(|i| qml_string(i)).collect();
            format!(
                "ListView {{ id: {id}; {geo}model: [{}]; delegate: ItemDelegate {{ text: modelData; width: {id}.width; onClicked: {handler}(index) }} }}",
                items.join(", ")
            )
        }
        RadioGroup => {
            let radios: Vec<String> = c
                .items
                .iter()
                .enumerate()
                .map(|(i, item)| {
                    format!(
                        "RadioButton {{ text: {}; checked: {}; onToggled: if (checked) {handler}({i}) }}",
                        qml_string(item),
                        c.selected_index() == Some(i)
                    )
                })
                .collect();
            format!("Column {{ id: {id}; {geo}{} }}", radios.join("; "))
        }
        ColorButton => format!(
            "Button {{ id: {id}; {geo}text: {text}; onClicked: {id}Dialog.open(); ColorDialog {{ id: {id}Dialog; onAccepted: {handler}(selectedColor.toString()) }} }}"
        ),
        FileChooser => format!(
            "Button {{ id: {id}; {geo}text: {text}; onClicked: {id}Dialog.open(); FileDialog {{ id: {id}Dialog; onAccepted: {handler}(selectedFile.toString()) }} }}"
        ),
        MenuButton => {
            let items: Vec<String> = c
                .items
                .iter()
                .enumerate()
                .map(|(i, item)| {
                    format!(
                        "MenuItem {{ text: {}; onTriggered: {handler}({i}) }}",
                        qml_string(item)
                    )
                })
                .collect();
            format!(
                "Button {{ id: {id}; {geo}text: {text}; onClicked: {id}Menu.open(); Menu {{ id: {id}Menu; {} }} }}",
                items.join("; ")
            )
        }
        Toolbar => {
            let buttons: Vec<String> = c
                .items
                .iter()
                .enumerate()
                .map(|(i, item)| {
                    format!("Button {{ text: {}; onClicked: {handler}({i}) }}", qml_string(item))
                })
                .collect();
            format!("Row {{ id: {id}; {geo}{} }}", buttons.join("; "))
        }
        Timer => format!(
            "Timer {{ id: {id}; interval: {}; running: true; repeat: true; onTriggered: {handler}() }}",
            c.effective_interval_ms()
        ),
        DateBox => format!(
            "Label {{ id: {id}; {geo}text: {} }}",
            qml_string(&format!("[{}: DateBox not supported in Qt Stage 1]", c.name))
        ),
    };
    // Gambas uniform properties inside the element:
    // ToolTip (attached property), Font, Tag (a real
    // QML property), Shortcut (Button only, real QML
    // Shortcut element). Border/Arrangement are warned
    // in generation_warnings, not faked here.
    let mut extra = String::new();
    if c.kind != ControlKind::Timer {
        if !c.tooltip.trim().is_empty() {
            extra.push_str(&format!(
                "ToolTip.text: {}; ToolTip.visible: hovered; ",
                qml_string(&c.tooltip)
            ));
        }
        let font = form.effective_font(c);
        if !font.is_default() && qml_font_applies(c.kind) {
            if !font.family.trim().is_empty() {
                extra.push_str(&format!(
                    "font.family: {}; ",
                    qml_string(font.family.trim())
                ));
            }
            if font.size > 0 {
                extra.push_str(&format!("font.pointSize: {}; ", font.size));
            }
            if font.bold {
                extra.push_str("font.bold: true; ");
            }
            if font.italic {
                extra.push_str("font.italic: true; ");
            }
        }
        if !c.tag.is_empty() {
            extra.push_str(&format!("property string tag: {}; ", qml_string(&c.tag)));
        }
        if c.kind == ControlKind::Button {
            if let Some(shortcut) = c.parsed_shortcut() {
                extra.push_str(&format!(
                    "Shortcut {{ sequence: {}; onActivated: {handler}() }} ",
                    qml_string(&shortcut.format())
                ));
            }
        }
    }
    let line = if extra.is_empty() {
        line
    } else if let Some(stripped) = line.strip_suffix('}') {
        format!("{stripped}{extra}}}")
    } else {
        line
    };
    format!("    {line}\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::form::ControlKind;

    fn rich_form() -> Form {
        let mut form = Form::new("FMain", 640, 480);
        form.title = "Rich".to_string();
        for (i, kind) in ControlKind::ALL.iter().enumerate() {
            let control =
                form.add_control(*kind, 10 + (i as i32 % 4) * 150, 10 + (i as i32 / 4) * 60);
            let id = control.id.clone();
            if let Some(c) = form.control_mut(&id) {
                c.name = format!("{}{}", kind.label(), i);
            }
        }
        form
    }

    #[test]
    fn mapping_table_covers_every_kind_per_toolkit() {
        for kind in ControlKind::ALL {
            assert!(control_mapping(kind, Toolkit::Cosmic).is_some(), "{kind:?}");
        }
        let gtk_unsupported: Vec<_> = ControlKind::ALL
            .iter()
            .filter(|k| control_mapping(**k, Toolkit::Gtk).is_none())
            .collect();
        assert_eq!(
            gtk_unsupported.len(),
            2,
            "GTK Stage 1 gaps: FileChooser, MenuButton"
        );
        let qt_unsupported: Vec<_> = ControlKind::ALL
            .iter()
            .filter(|k| control_mapping(**k, Toolkit::Qt).is_none())
            .collect();
        assert_eq!(qt_unsupported.len(), 1, "Qt Stage 1 gap: DateBox");
        assert_eq!(
            control_mapping(ControlKind::Button, Toolkit::Gtk),
            Some("gtk4::Button")
        );
        assert_eq!(
            control_mapping(ControlKind::Button, Toolkit::Qt),
            Some("Button")
        );
    }

    #[test]
    fn gtk_program_parses_and_wires_handlers() {
        let form = rich_form();
        let generated = form_to_gtk_program(&form);
        syn::parse_str::<syn::File>(&generated.code).expect("GTK program parses as Rust");
        assert!(generated.code.contains(GENERATED_PROGRAM_MARKER));
        assert!(generated.code.contains("fn main() -> gtk4::glib::ExitCode"));
        assert!(generated.code.contains("Button::with_label"));
        assert!(generated.code.contains("connect_clicked"));
        assert!(
            generated.code.contains("fn button0_click()"),
            "{}",
            generated.code
        );
        // Unsupported kinds: placeholder + warning, never dropped.
        assert!(generated.code.contains("not supported in GTK Stage 1"));
        assert_eq!(generated.warnings.len(), 2, "{:?}", generated.warnings);
        assert!(generated.code.contains("WARNING:"));
    }

    #[test]
    fn gtk_ui_module_calls_crate_handlers() {
        let form = rich_form();
        let generated = form_to_gtk_ui_module(&form);
        syn::parse_str::<syn::File>(&generated.code).expect("GTK UI module parses");
        assert!(generated
            .code
            .contains("pub fn run() -> gtk4::glib::ExitCode"));
        assert!(generated.code.contains("crate::button0_click()"));
        assert!(!generated.code.contains("fn button0_click()"));
    }

    #[test]
    fn qml_window_maps_controls_and_warns() {
        let form = rich_form();
        let generated = form_to_qml(&form);
        assert!(generated.code.contains(GENERATED_PROGRAM_MARKER));
        assert!(generated.code.contains("ApplicationWindow"));
        assert!(generated.code.contains("title: \"Rich\""));
        assert!(generated.code.contains("function button0_click()"));
        assert!(generated.code.contains("onClicked: button0_click()"));
        assert!(generated.code.contains("ComboBox"));
        assert!(generated.code.contains("not supported in Qt Stage 1"));
        assert_eq!(generated.warnings.len(), 1, "{:?}", generated.warnings);
        // Balanced braces: cheap QML syntax sanity in sandbox.
        assert_eq!(
            generated.code.matches('{').count(),
            generated.code.matches('}').count(),
            "{}",
            generated.code
        );
    }

    #[test]
    fn warnings_cover_nesting_and_menus() {
        let mut form = Form::new("FMain", 640, 480);
        let panel = form.add_control(ControlKind::Panel, 0, 0);
        let panel_id = panel.id.clone();
        let button = form.add_control(ControlKind::Button, 10, 10);
        let button_id = button.id.clone();
        form.control_mut(&button_id).unwrap().parent = Some(panel_id);
        form.menus.push(crate::form::FormMenu::new("File"));
        let warnings = generation_warnings(&form, Toolkit::Gtk);
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(warnings[0].contains("flattens nesting"));
        assert!(warnings[1].contains("menus"));
    }

    #[test]
    fn toolkit_from_project_kind() {
        assert_eq!(Toolkit::from_project_kind(ProjectKind::Kde), Toolkit::Qt);
        assert_eq!(Toolkit::from_project_kind(ProjectKind::Gnome), Toolkit::Gtk);
        assert_eq!(
            Toolkit::from_project_kind(ProjectKind::Graphical),
            Toolkit::Cosmic
        );
    }

    #[test]
    fn gambas_properties_gtk_and_qml() {
        let mut form = Form::new("FMain", 640, 480);
        let id = form.add_control(ControlKind::Button, 10, 10).id.clone();
        {
            let c = form.control_mut(&id).unwrap();
            c.tooltip = "Save it".into();
            c.tag = "row-7".into();
            c.border = BorderStyle::Raised;
            c.shortcut = "Ctrl+S".into();
            c.font_family = "DejaVu Sans".into();
            c.font_size = 14;
            c.font_bold = true;
        }
        let gtk = form_to_gtk_program(&form);
        syn::parse_str::<syn::File>(&gtk.code).expect("GTK parses");
        assert!(
            gtk.code.contains("set_tooltip_text(Some(\"Save it\"))"),
            "{}",
            gtk.code
        );
        assert!(gtk.code.contains("CONTROL_TAGS"), "{}", gtk.code);
        assert!(gtk.code.contains("row-7"), "{}", gtk.code);
        assert!(gtk.code.contains("font-family"), "{}", gtk.code);
        assert!(gtk.code.contains("border: 2px outset"), "{}", gtk.code);
        assert!(
            gtk.warnings
                .iter()
                .any(|w| w.contains("Shortcut") && w.contains("GTK")),
            "{:?}",
            gtk.warnings
        );
        let qml = form_to_qml(&form);
        assert!(
            qml.code.contains("ToolTip.text: \"Save it\""),
            "{}",
            qml.code
        );
        assert!(
            qml.code.contains("property string tag: \"row-7\""),
            "{}",
            qml.code
        );
        assert!(
            qml.code.contains("font.family: \"DejaVu Sans\""),
            "{}",
            qml.code
        );
        assert!(qml.code.contains("font.pointSize: 14"), "{}", qml.code);
        assert!(qml.code.contains("font.bold: true"), "{}", qml.code);
        assert!(
            qml.code.contains("Shortcut { sequence: \"Ctrl+S\""),
            "{}",
            qml.code
        );
        assert!(
            qml.warnings.iter().any(|w| w.contains("Border")),
            "{:?}",
            qml.warnings
        );
    }
}
