//! Form model: a Gambas-style form (`.form.json`) holding the controls
//! placed on the design canvas. Serialises to JSON so a form file is
//! plain text a user can read, diff and hand-edit.

use serde::{Deserialize, Serialize};

/// Kinds of control the toolbox can place on a form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ControlKind {
    Button,
    Label,
    TextBox,
    CheckBox,
    Slider,
    Panel,
}

impl ControlKind {
    /// Default size a fresh control of this kind is placed with.
    pub fn default_size(self) -> (u32, u32) {
        match self {
            ControlKind::Button => (120, 36),
            ControlKind::Label => (120, 24),
            ControlKind::TextBox => (180, 32),
            ControlKind::CheckBox => (140, 28),
            ControlKind::Slider => (180, 28),
            ControlKind::Panel => (200, 150),
        }
    }

    /// Default caption text for a fresh control of this kind.
    pub fn default_text(self) -> &'static str {
        match self {
            ControlKind::Button => "Button",
            ControlKind::Label => "Label",
            ControlKind::TextBox => "",
            ControlKind::CheckBox => "CheckBox",
            ControlKind::Slider => "",
            ControlKind::Panel => "",
        }
    }

    /// Short label used in the toolbox and the tree.
    pub fn label(self) -> &'static str {
        match self {
            ControlKind::Button => "Button",
            ControlKind::Label => "Label",
            ControlKind::TextBox => "TextBox",
            ControlKind::CheckBox => "CheckBox",
            ControlKind::Slider => "Slider",
            ControlKind::Panel => "Panel",
        }
    }
}

/// One control placed on a form.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Control {
    /// Stable id, unique within the form (e.g. `c1`, `c2`).
    pub id: String,
    pub kind: ControlKind,
    /// Unique name used in generated code, e.g. `Button1`.
    pub name: String,
    pub text: String,
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub visible: bool,
    pub enabled: bool,
    /// Background colour as `#RRGGBB`.
    pub bg: String,
    /// Foreground (text) colour as `#RRGGBB`.
    pub fg: String,
}

impl Control {
    pub fn new(
        id: impl Into<String>,
        kind: ControlKind,
        name: impl Into<String>,
        x: i32,
        y: i32,
    ) -> Self {
        let (w, h) = kind.default_size();
        Self {
            id: id.into(),
            kind,
            name: name.into(),
            text: kind.default_text().to_string(),
            x,
            y,
            w,
            h,
            visible: true,
            enabled: true,
            bg: default_bg(kind),
            fg: "#FFFFFF".to_string(),
        }
    }

    /// The event handler name Gambas would generate for this control's
    /// default event (a click), e.g. `Button1_Click`.
    pub fn default_event_name(&self) -> String {
        format!("{}_Click", self.name)
    }
}

/// Default background per control kind (Joel's Pluto palette).
pub fn default_bg(kind: ControlKind) -> String {
    match kind {
        ControlKind::Button => "#3E88FF".to_string(),
        ControlKind::Panel => "#2E2E2E".to_string(),
        ControlKind::Slider => "#A1C0EB".to_string(),
        _ => "#4A4A4A".to_string(),
    }
}

/// A form: the design surface plus its controls.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Form {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub controls: Vec<Control>,
    /// Next control number, so names stay unique even after deletes.
    #[serde(default)]
    pub next_id: u32,
}

impl Form {
    pub fn new(name: impl Into<String>, width: u32, height: u32) -> Self {
        Self {
            name: name.into(),
            width,
            height,
            controls: Vec::new(),
            next_id: 1,
        }
    }

    /// Add a control of `kind` at (x, y). The name is auto-generated
    /// (`Button1`, `Button2`, ...) and guaranteed unique.
    pub fn add_control(&mut self, kind: ControlKind, x: i32, y: i32) -> &Control {
        let n = self.next_id;
        self.next_id += 1;
        let name = format!("{}{}", kind.label(), self.next_number(kind));
        let id = format!("c{n}");
        let mut control = Control::new(id, kind, name, x, y);
        // Clamp the WHOLE control inside the form, not just its
        // top-left corner: the old clamp (x <= width-8) let a wide
        // control placed near the edge stick out past the form, and
        // the canvas then painted it over the neighbouring panels
        // (2026-12-08 resize bug: a Slider placed at x=600 painted
        // 140px past the 640px form as a giant bar).
        let max_x = self.width.saturating_sub(control.w) as i32;
        let max_y = self.height.saturating_sub(control.h) as i32;
        control.x = control.x.clamp(0, max_x.max(0));
        control.y = control.y.clamp(0, max_y.max(0));
        self.controls.push(control);
        self.controls.last().unwrap()
    }

    fn next_number(&self, kind: ControlKind) -> u32 {
        let prefix = kind.label();
        let mut max = 0;
        for c in &self.controls {
            if c.kind == kind {
                if let Some(n) = c
                    .name
                    .strip_prefix(prefix)
                    .and_then(|s| s.parse::<u32>().ok())
                {
                    max = max.max(n);
                }
            }
        }
        max + 1
    }

    pub fn control(&self, id: &str) -> Option<&Control> {
        self.controls.iter().find(|c| c.id == id)
    }

    pub fn control_mut(&mut self, id: &str) -> Option<&mut Control> {
        self.controls.iter_mut().find(|c| c.id == id)
    }

    pub fn remove_control(&mut self, id: &str) -> bool {
        let before = self.controls.len();
        self.controls.retain(|c| c.id != id);
        self.controls.len() != before
    }

    /// Move a control, clamped so it stays on the form.
    pub fn move_control(&mut self, id: &str, x: i32, y: i32) -> bool {
        let (width, height) = (self.width, self.height);
        if let Some(c) = self.control_mut(id) {
            let (w, h) = (c.w, c.h);
            c.x = x.clamp(0, width.saturating_sub(w.min(width)) as i32);
            c.y = y.clamp(0, height.saturating_sub(h.min(height)) as i32);
            true
        } else {
            false
        }
    }

    /// Rename a control; fails when the name is taken or empty.
    pub fn rename_control(&mut self, id: &str, new_name: &str) -> Result<(), String> {
        let new_name = new_name.trim();
        if new_name.is_empty() {
            return Err("name must not be empty".to_string());
        }
        if self
            .controls
            .iter()
            .any(|c| c.id != id && c.name == new_name)
        {
            return Err(format!("a control named '{new_name}' already exists"));
        }
        match self.control_mut(id) {
            Some(c) => {
                c.name = new_name.to_string();
                Ok(())
            }
            None => Err(format!("no control '{id}'")),
        }
    }

    /// Validate the whole form: unique names, controls in bounds.
    pub fn validate(&self) -> Result<(), Vec<String>> {
        let mut errors = Vec::new();
        let mut names = std::collections::HashSet::new();
        for c in &self.controls {
            if !names.insert(c.name.clone()) {
                errors.push(format!("duplicate control name '{}'", c.name));
            }
            if c.x < 0 || c.y < 0 || c.x as u32 + c.w > self.width || c.y as u32 + c.h > self.height
            {
                errors.push(format!(
                    "control '{}' is outside the form ({}+{} > {})",
                    c.name, c.x, c.w, self.width
                ));
            }
            if c.w == 0 || c.h == 0 {
                errors.push(format!("control '{}' has zero size", c.name));
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_controls_get_unique_names() {
        let mut f = Form::new("FMain", 640, 480);
        let b1 = f.add_control(ControlKind::Button, 10, 10).name.clone();
        let b2 = f.add_control(ControlKind::Button, 10, 60).name.clone();
        let l1 = f.add_control(ControlKind::Label, 10, 110).name.clone();
        assert_eq!(b1, "Button1");
        assert_eq!(b2, "Button2");
        assert_eq!(l1, "Label1");
    }

    #[test]
    fn add_control_clamps_to_form() {
        let mut f = Form::new("FMain", 100, 100);
        let c = f.add_control(ControlKind::Button, 500, 500);
        assert!(c.x < 100 && c.y < 100);
    }

    #[test]
    fn add_control_keeps_the_whole_control_inside_the_form() {
        // Regression for the 2026-12-08 resize bug: a wide control
        // clicked near the form edge used to stick out past it and
        // paint over the neighbouring panels.
        let mut f = Form::new("FMain", 640, 480);
        let c = f.add_control(ControlKind::Slider, 600, 460);
        assert!(c.x + c.w as i32 <= 640, "right edge {}", c.x + c.w as i32);
        assert!(c.y + c.h as i32 <= 480, "bottom edge {}", c.y + c.h as i32);
        let c2 = f.add_control(ControlKind::Panel, 600, 400);
        assert!(c2.x + c2.w as i32 <= 640);
        assert!(c2.y + c2.h as i32 <= 480);
        assert!(f.validate().is_ok());
    }

    #[test]
    fn remove_control() {
        let mut f = Form::new("FMain", 640, 480);
        let id = f.add_control(ControlKind::Button, 0, 0).id.clone();
        assert!(f.remove_control(&id));
        assert!(!f.remove_control(&id));
        assert!(f.controls.is_empty());
    }

    #[test]
    fn move_control_clamps() {
        let mut f = Form::new("FMain", 640, 480);
        let id = f.add_control(ControlKind::Button, 10, 10).id.clone();
        assert!(f.move_control(&id, 9999, -5));
        let c = f.control(&id).unwrap();
        assert!(c.x + c.w as i32 <= 640);
        assert_eq!(c.y, 0);
    }

    #[test]
    fn move_missing_control_fails() {
        let mut f = Form::new("FMain", 640, 480);
        assert!(!f.move_control("nope", 0, 0));
    }

    #[test]
    fn rename_rejects_duplicates_and_empty() {
        let mut f = Form::new("FMain", 640, 480);
        let a = f.add_control(ControlKind::Button, 0, 0).id.clone();
        let b = f.add_control(ControlKind::Button, 0, 40).id.clone();
        assert!(f.rename_control(&b, "Button1").is_err());
        assert!(f.rename_control(&b, "  ").is_err());
        assert!(f.rename_control(&b, "OkButton").is_ok());
        assert_eq!(f.control(&a).unwrap().name, "Button1");
        assert_eq!(f.control(&b).unwrap().name, "OkButton");
    }

    #[test]
    fn validate_ok_and_out_of_bounds() {
        let mut f = Form::new("FMain", 640, 480);
        f.add_control(ControlKind::Button, 10, 10);
        assert!(f.validate().is_ok());
        // Hand-place a control outside the form.
        let mut bad = f.clone();
        bad.controls[0].x = 700;
        assert!(bad.validate().is_err());
    }

    #[test]
    fn validate_duplicate_names() {
        let mut f = Form::new("FMain", 640, 480);
        f.add_control(ControlKind::Button, 0, 0);
        let mut dup = f.clone();
        dup.controls
            .push(Control::new("c99", ControlKind::Label, "Button1", 0, 50));
        assert!(dup.validate().is_err());
    }

    #[test]
    fn json_round_trip() {
        let mut f = Form::new("FMain", 640, 480);
        f.add_control(ControlKind::Button, 20, 20);
        f.add_control(ControlKind::TextBox, 20, 70);
        let json = f.to_json().unwrap();
        let back = Form::from_json(&json).unwrap();
        assert_eq!(f, back);
    }

    #[test]
    fn json_bad_input_errors() {
        assert!(Form::from_json("{not json").is_err());
    }

    #[test]
    fn default_event_name() {
        let c = Control::new("c1", ControlKind::Button, "Button1", 0, 0);
        assert_eq!(c.default_event_name(), "Button1_Click");
    }

    #[test]
    fn default_sizes_are_positive() {
        for kind in [
            ControlKind::Button,
            ControlKind::Label,
            ControlKind::TextBox,
            ControlKind::CheckBox,
            ControlKind::Slider,
            ControlKind::Panel,
        ] {
            let (w, h) = kind.default_size();
            assert!(w > 0 && h > 0, "{kind:?}");
        }
    }
}
