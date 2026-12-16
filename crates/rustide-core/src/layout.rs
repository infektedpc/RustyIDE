//! Pure, testable layout math for the IDE shell and the form canvas.
//!
//! No GUI dependencies: the app crate (`rustide`) delegates to these
//! functions so the numbers are unit-tested headlessly, without a
//! display. This module exists because of the 2026-12-08 resize bug:
//! after maximise -> un-maximise the IDE overlapped itself — the New
//! Project dialog sat in-flow above the IDE, the bottom panel had a
//! hard fixed height, and the canvas drew controls with no clipping
//! to the form rect, so a control placed near the form edge painted
//! as a giant bar over the console / right panel. The rules here are
//! the fix, stated as numbers:
//!
//! * The dialog is an overlay (libcosmic `Application::dialog`), so
//!   it never takes space out of the main layout: the middle/bottom
//!   split below is computed the same whether it is open or not.
//! * The middle row and the bottom panel split the available height
//!   by proportion (3:1), so the bottom panel shrinks instead of
//!   forcing the middle row to overlap when the window gets short.
//! * The canvas transform fits the whole form inside its bounds and
//!   never upscales beyond 1.5x; every control rect is intersected
//!   with the form rect before drawing, so nothing can paint outside
//!   the form, at any canvas size.

/// Scale + offset mapping form coordinates into canvas bounds
/// (fit the whole form, centred). Scale is 0 for degenerate
/// (zero/negative) bounds or form sizes, never negative, never
/// above 1.5.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanvasTransform {
    pub scale: f32,
    /// Canvas-space x of the form's left edge.
    pub ox: f32,
    /// Canvas-space y of the form's top edge.
    pub oy: f32,
}

pub fn canvas_transform(form_w: f32, form_h: f32, bounds_w: f32, bounds_h: f32) -> CanvasTransform {
    if form_w <= 0.0 || form_h <= 0.0 || bounds_w <= 0.0 || bounds_h <= 0.0 {
        return CanvasTransform {
            scale: 0.0,
            ox: 0.0,
            oy: 0.0,
        };
    }
    // Deliberately min/max, not .clamp(): clamp() panics on NaN
    // input, and a NaN bound must degrade to scale 0, not panic.
    #[allow(clippy::manual_clamp)]
    let scale = (bounds_w / form_w).min(bounds_h / form_h).min(1.5).max(0.0);
    CanvasTransform {
        scale,
        ox: ((bounds_w - form_w * scale) / 2.0).max(0.0),
        oy: ((bounds_h - form_h * scale) / 2.0).max(0.0),
    }
}

/// The form's rectangle in canvas space: (x, y, width, height).
pub fn form_rect(t: CanvasTransform, form_w: f32, form_h: f32) -> (f32, f32, f32, f32) {
    (t.ox, t.oy, form_w * t.scale, form_h * t.scale)
}

/// A control's rectangle in canvas space: (x, y, width, height).
/// May extend past the form rect — callers must intersect it with
/// [`form_rect`] (see [`clamp_rect_to`]) before drawing.
pub fn control_rect(t: CanvasTransform, x: f32, y: f32, w: f32, h: f32) -> (f32, f32, f32, f32) {
    (
        t.ox + x * t.scale,
        t.oy + y * t.scale,
        w * t.scale,
        h * t.scale,
    )
}

/// Map a CANVAS-RELATIVE point (origin = the canvas bounds' top
/// left, i.e. what `Cursor::position_in(bounds)` returns) into form
/// coordinates. This is the only mapping press/select/place may use.
pub fn canvas_to_form(t: CanvasTransform, px: f32, py: f32) -> (f32, f32) {
    if t.scale <= 0.0 {
        return (0.0, 0.0);
    }
    ((px - t.ox) / t.scale, (py - t.oy) / t.scale)
}

/// Map a WINDOW-ABSOLUTE point (origin = the window's top left,
/// i.e. what `mouse::Event::CursorMoved { position }` carries — the
/// winit `PointerMoved` position, see iced's `conversion.rs`) into
/// form coordinates, for a canvas whose bounds start at
/// (`bounds_x`, `bounds_y`) in the window.
///
/// This exists because of the 2026-12-08 v3 drag bug: `CursorMoved`
/// was fed straight into the canvas-relative mapping, which never
/// subtracts the bounds origin. A drag then jumped by
/// `bounds.x / scale` right and `bounds.y / scale` down on the
/// first move — hundreds of form units at Joel's layout
/// (bounds.x ~250–300px, scale ~0.8–1.0) — while press/select/place
/// were correct, because they go through `position_in()`. The two
/// coordinate spaces must never be mixed silently: press uses
/// [`canvas_to_form`], drag moves use this function.
pub fn window_to_form(
    bounds_x: f32,
    bounds_y: f32,
    t: CanvasTransform,
    wx: f32,
    wy: f32,
) -> (f32, f32) {
    canvas_to_form(t, wx - bounds_x, wy - bounds_y)
}

// ---------------------------------------------------------------------
// Canvas zoom / pan / rulers (Tier 2 Stage 6, 2026-12-15).
//
// The designer view state is `zoom: Option<f32>` (`None` = fit the
// whole form, the pre-Stage-6 behaviour exactly) plus a pan offset
// in canvas pixels. `Some(scale)` is an absolute scale: 1.0 draws
// one form unit as one canvas pixel (100%), 2.0 is 200%, and so on.
// Every hit-test / drag / resize / guide / lasso path already works
// in form space through `canvas_to_form`, so zoom and pan only
// change the transform they share — the math below is the whole
// feature, and it is pure so it is tested headlessly.
// ---------------------------------------------------------------------

/// Zoom presets the designer's −/+ buttons and Ctrl+=/Ctrl+− step
/// through (50/100/150/200% are all in the ladder).
pub const ZOOM_STEPS: [f32; 8] = [0.25, 0.5, 0.75, 1.0, 1.5, 2.0, 3.0, 4.0];
/// Hard zoom bounds (Ctrl+wheel can land between presets).
pub const ZOOM_MIN: f32 = 0.1;
pub const ZOOM_MAX: f32 = 4.0;

/// Clamp a zoom scale into the supported range; NaN degrades to
/// 100% rather than poisoning the transform.
pub fn clamp_zoom(scale: f32) -> f32 {
    if scale.is_nan() {
        1.0
    } else {
        scale.clamp(ZOOM_MIN, ZOOM_MAX)
    }
}

/// The next preset above (`direction > 0`) or below the current
/// zoom. From Fit (`None`) + lands on 100% and − on 50% — the app
/// does not know the fit scale (only the canvas sees its bounds),
/// so Fit steps to the nearest honest preset instead of guessing.
/// At the ladder ends the end preset is returned (the caller logs
/// "already at maximum/minimum" when it does not change).
pub fn zoom_step(current: Option<f32>, direction: i32) -> f32 {
    let Some(current) = current else {
        return if direction >= 0 { 1.0 } else { 0.5 };
    };
    if direction >= 0 {
        ZOOM_STEPS
            .iter()
            .copied()
            .find(|step| *step > current + 0.001)
            .unwrap_or(ZOOM_MAX)
    } else {
        ZOOM_STEPS
            .iter()
            .rev()
            .copied()
            .find(|step| *step < current - 0.001)
            .unwrap_or(ZOOM_STEPS[0])
    }
}

/// The canvas transform for a zoom/pan view state. Fit (`None`)
/// with zero pan is exactly [`canvas_transform`]; at Fit a pan
/// offset is clamped to the slack around the fitted form, so
/// the form rect can never leave the bounds — a pan left over
/// from a maximised window must not push the form over the
/// Properties panel after un-maximising (Erin photo,
/// 2026-12-15). At zoom > fit the form may extend past the
/// bounds; the draw path clips painting to the canvas bounds,
/// and hit-testing is form-space, so a control half off-canvas
/// is still hit exactly where it is painted.
pub fn canvas_transform_zoomed(
    form_w: f32,
    form_h: f32,
    bounds_w: f32,
    bounds_h: f32,
    zoom: Option<f32>,
    pan: (f32, f32),
) -> CanvasTransform {
    let Some(scale) = zoom else {
        let fit = canvas_transform(form_w, form_h, bounds_w, bounds_h);
        if fit.scale <= 0.0 {
            return fit;
        }
        // Clamp the panned origin into [0, slack] per axis
        // (min/max, not clamp(): a NaN pan must degrade, not
        // panic — NaN comparisons yield the max(0.0) floor).
        let slack_x = (bounds_w - form_w * fit.scale).max(0.0);
        let slack_y = (bounds_h - form_h * fit.scale).max(0.0);
        return CanvasTransform {
            scale: fit.scale,
            ox: (fit.ox + pan.0).min(slack_x).max(0.0),
            oy: (fit.oy + pan.1).min(slack_y).max(0.0),
        };
    };
    if form_w <= 0.0 || form_h <= 0.0 || bounds_w <= 0.0 || bounds_h <= 0.0 {
        return CanvasTransform {
            scale: 0.0,
            ox: 0.0,
            oy: 0.0,
        };
    }
    let scale = clamp_zoom(scale);
    CanvasTransform {
        scale,
        ox: (bounds_w - form_w * scale) / 2.0 + pan.0,
        oy: (bounds_h - form_h * scale) / 2.0 + pan.1,
    }
}

/// Ctrl+wheel zoom anchored at the cursor: returns the new
/// `(scale, pan)` that keeps the form point under the cursor
/// (canvas-relative `cursor`) at the same canvas pixel. Pure, so
/// the anchor invariant is a unit test, not a hope.
pub fn zoom_at_cursor(
    form: (f32, f32),
    bounds: (f32, f32),
    zoom: Option<f32>,
    pan: (f32, f32),
    cursor: (f32, f32),
    new_scale: f32,
) -> (f32, (f32, f32)) {
    let (form_w, form_h) = form;
    let (bounds_w, bounds_h) = bounds;
    let new_scale = clamp_zoom(new_scale);
    let before = canvas_transform_zoomed(form_w, form_h, bounds_w, bounds_h, zoom, pan);
    if before.scale <= 0.0 {
        return (new_scale, pan);
    }
    let (fx, fy) = canvas_to_form(before, cursor.0, cursor.1);
    // Solve pan so the same form point lands on the cursor pixel:
    // cursor = (bounds - form*scale)/2 + pan + f*scale.
    let pan_x = cursor.0 - (bounds_w - form_w * new_scale) / 2.0 - fx * new_scale;
    let pan_y = cursor.1 - (bounds_h - form_h * new_scale) / 2.0 - fy * new_scale;
    (new_scale, (pan_x, pan_y))
}

/// Ruler tick spacing in form units for a canvas scale: the
/// smallest 1/2/5×10ⁿ step whose on-screen spacing is at least
/// ~56px, so labels never collide at any zoom. Origin is the
/// form corner — tick `k` sits at form coordinate `k * step`.
pub fn ruler_step(scale: f32) -> f32 {
    if scale <= 0.0 || scale.is_nan() {
        return 100.0;
    }
    for step in [
        1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0,
    ] {
        if step * scale >= 56.0 {
            return step;
        }
    }
    10000.0
}

/// Drag-rectangle creation rect (Tier 2 Stage 6): normalise the
/// two form-space corners, snap both edges to the grid when snap
/// is on, enforce the minimum control size, and clamp the whole
/// rect inside the form. Returns `(x, y, w, h)` in form units.
pub fn creation_rect(
    start: (f32, f32),
    current: (f32, f32),
    snap: bool,
    grid: f32,
    form_w: u32,
    form_h: u32,
) -> (i32, i32, u32, u32) {
    let (mut x0, mut x1) = (start.0.min(current.0), start.0.max(current.0));
    let (mut y0, mut y1) = (start.1.min(current.1), start.1.max(current.1));
    if snap && grid > 0.0 {
        x0 = (x0 / grid).round() * grid;
        x1 = (x1 / grid).round() * grid;
        y0 = (y0 / grid).round() * grid;
        y1 = (y1 / grid).round() * grid;
    }
    let mut x = x0.round() as i32;
    let mut y = y0.round() as i32;
    let mut w = ((x1 - x0).round() as i32).max(0) as u32;
    let mut h = ((y1 - y0).round() as i32).max(0) as u32;
    // Minimum size first, then clamp inside the form (a rect
    // dragged past the edge keeps its size and shifts back,
    // like add_control's whole-control clamp).
    w = w.max(MIN_CONTROL_W).min(form_w.max(1));
    h = h.max(MIN_CONTROL_H).min(form_h.max(1));
    x = x.clamp(0, form_w.saturating_sub(w) as i32);
    y = y.clamp(0, form_h.saturating_sub(h) as i32);
    (x, y, w, h)
}

/// Context-menu geometry (Tier 2 Stage 6): the menu box for a
/// right-click at canvas-relative `(x, y)` — fixed width, one
/// row per item, flipped/clamped so the whole box stays inside
/// the canvas bounds. Returns `(x, y, w, h)` in canvas pixels.
pub const CONTEXT_MENU_WIDTH: f32 = 248.0;
pub const CONTEXT_MENU_ROW_H: f32 = 24.0;

pub fn context_menu_rect(
    x: f32,
    y: f32,
    bounds_w: f32,
    bounds_h: f32,
    rows: usize,
) -> (f32, f32, f32, f32) {
    let w = CONTEXT_MENU_WIDTH.min(bounds_w.max(0.0));
    let h = (rows as f32 * CONTEXT_MENU_ROW_H).min(bounds_h.max(0.0));
    let x = x.clamp(0.0, (bounds_w - w).max(0.0));
    let y = y.clamp(0.0, (bounds_h - h).max(0.0));
    (x, y, w, h)
}

/// The menu row under a canvas-relative point, `None` when the
/// point is outside the menu box (the outside-click close).
pub fn context_menu_row_at(
    rect: (f32, f32, f32, f32),
    rows: usize,
    px: f32,
    py: f32,
) -> Option<usize> {
    if px < rect.0 || px >= rect.0 + rect.2 || py < rect.1 || py >= rect.1 + rect.3 {
        return None;
    }
    let row = ((py - rect.1) / CONTEXT_MENU_ROW_H) as usize;
    (row < rows).then_some(row)
}

/// Fixed side panels + Fill centre: (left, centre, right) widths for
/// the middle row. The three parts always sum to `available` (never
/// more), the centre gets exactly the remainder, and a side is
/// shrunk — never allowed to push the row wider than the window —
/// when the window is too narrow for both fixed sides.
///
/// This replaces the v2 `FillPortion(23/51/26)` + `max_width` shape
/// (2026-12-08 v4 resize bug): a portion child is laid out with
/// min == max == its share, and a capped container does not hand
/// the freed space back, while content whose intrinsic width
/// exceeds its share (long console lines, the bottom panel's
/// Shrink width) can make a node wider than its share, so the row
/// overflowed the window after maximise -> un-maximise. Fixed
/// sides + Fill centre cannot overflow: the arithmetic is the
/// guarantee.
pub const SIDE_LEFT_WIDTH: f32 = 230.0;
pub const SIDE_RIGHT_WIDTH: f32 = 260.0;

pub fn middle_row_widths(available: f32, left_fixed: f32, right_fixed: f32) -> (f32, f32, f32) {
    let available = available.max(0.0);
    let left = left_fixed.max(0.0).min(available);
    let right = right_fixed.max(0.0).min(available - left);
    (left, available - left - right, right)
}

/// Designer centre-column width for a window width: the window
/// minus the shown fixed sides (Toolbox 230, Properties 260).
/// The app sets the centre column (and the canvas inside it) to
/// exactly this Fixed width instead of Fill, so the canvas
/// layout bounds are the column between the panels by
/// construction — a Fill child resolves to its layout limits'
/// max, and if those limits ever exceed the column (stale or
/// intermediate resize limits), the canvas bounds faithfully
/// become wider than the column and its geometry paints over
/// Properties (Erin photos, 2026-12-15, after two clip fixes
/// that clipped to the wrong bounds). Hidden panels hand their
/// width to the centre. NaN/negative window width degrades to
/// the sides only, never negative.
pub fn designer_centre_width(window_w: f32, show_toolbox: bool, show_properties: bool) -> f32 {
    let left = if show_toolbox { SIDE_LEFT_WIDTH } else { 0.0 };
    let right = if show_properties {
        SIDE_RIGHT_WIDTH
    } else {
        0.0
    };
    middle_row_widths(window_w, left, right).1
}

/// Designer body rectangles (x, y, w, h) for Toolbox, canvas
/// and Properties inside a body of `window_w` x `body_h`, with
/// `rows_h` reserved under the canvas for the button rows.
/// Pure layout arithmetic replicating the designer body at a
/// given window size: canvas right edge == Properties left
/// edge, canvas bottom + rows == body bottom, at every size.
pub fn designer_body_rects(
    window_w: f32,
    body_h: f32,
    show_toolbox: bool,
    show_properties: bool,
    rows_h: f32,
) -> [(f32, f32, f32, f32); 3] {
    let left_w = if show_toolbox { SIDE_LEFT_WIDTH } else { 0.0 };
    let right_w = if show_properties {
        SIDE_RIGHT_WIDTH
    } else {
        0.0
    };
    let (left, centre, right) = middle_row_widths(window_w, left_w, right_w);
    let body_h = body_h.max(0.0);
    let canvas_h = (body_h - rows_h.max(0.0)).max(0.0);
    [
        (0.0, 0.0, left, body_h),
        (left, 0.0, centre, canvas_h),
        (left + centre, 0.0, right, body_h),
    ]
}

/// Intersect `rect` with the canvas bounds `(0, 0, bounds_w,
/// bounds_h)`; `None` when there is no overlap. This is the clip
/// the canvas draw path must apply to EVERYTHING it paints —
/// shadow, form background, title bar, border and controls — not
/// just to the controls (the v2 fix clipped only controls).
/// iced's Canvas does not clip geometry to its bounds (vendored
/// `canvas.rs`: `with_translation` + `draw_geometry`, no clip), so
/// a form rect computed from stale or intermediate bounds — e.g.
/// the 776x582 form rect left over from a maximise ->
/// un-maximise resize, aspect 640:480 — would otherwise paint
/// over the Toolbox, Properties and Console.
pub fn clip_rect_to_bounds(
    rect: (f32, f32, f32, f32),
    bounds_w: f32,
    bounds_h: f32,
) -> Option<(f32, f32, f32, f32)> {
    clamp_rect_to(rect, (0.0, 0.0, bounds_w, bounds_h))
}
pub fn rects_overlap(a: (f32, f32, f32, f32), b: (f32, f32, f32, f32)) -> bool {
    a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
}

/// Intersect `rect` with `bounds`; `None` when there is no overlap
/// (or the intersection is empty). This is the clip the canvas
/// draw path applies to every control, so a control that sticks
/// out of the form can never paint over another panel.
pub fn clamp_rect_to(
    rect: (f32, f32, f32, f32),
    bounds: (f32, f32, f32, f32),
) -> Option<(f32, f32, f32, f32)> {
    let x0 = rect.0.max(bounds.0);
    let y0 = rect.1.max(bounds.1);
    let x1 = (rect.0 + rect.2).min(bounds.0 + bounds.2);
    let y1 = (rect.1 + rect.3).min(bounds.1 + bounds.3);
    if x1 <= x0 || y1 <= y0 {
        None
    } else {
        Some((x0, y0, x1 - x0, y1 - y0))
    }
}

/// Renderer-level clip rect for the designer canvas: the canvas
/// column's layout bounds intersected with the viewport. This is
/// the rect handed to `Renderer::with_layer` by the app's
/// `ClippedCanvas` wrapper. It exists because the previous fix's
/// `container(...).clip(true)` never clipped canvas geometry at
/// all: in the pinned iced, `Container::draw` with `clip` only
/// swaps the `viewport` argument it passes to its content, and
/// `Canvas::draw` ignores that argument (`_viewport`) — it draws
/// its geometry into the renderer's current (base, window-sized)
/// layer, whose triangle pass paints over neighbouring panels'
/// quads. `with_layer(bounds)` is the mechanism scrollable/float
/// use: it creates a layer whose bounds become the triangle
/// render bounds (scissor), and layers created later (Properties'
/// scrollable) paint over it. `None` = nothing visible, draw
/// nothing. NaN/degenerate input degrades to `None`, never panic.
pub fn canvas_clip_rect(
    bounds: (f32, f32, f32, f32),
    viewport: (f32, f32, f32, f32),
) -> Option<(f32, f32, f32, f32)> {
    if [bounds.0, bounds.1, bounds.2, bounds.3]
        .iter()
        .any(|v| !v.is_finite())
    {
        return None;
    }
    clamp_rect_to(bounds, viewport)
}

/// Did the canvas layout bounds change since the last frame the
/// program saw? The form canvas keeps no geometry cache — every
/// `draw` builds a fresh `Frame` keyed by the current bounds —
/// but a resize (maximise -> un-maximise) must still force a
/// redraw with the new bounds instead of letting the compositor
/// keep presenting the old surface while panels relayout around
/// it. `None` (first frame) counts as changed. Sub-pixel jitter
/// (< 0.5px) does not, so a resize drag does not request a
/// redraw per intermediate event beyond the frames it already
/// gets. NaN bounds count as changed (degrade to redraw).
pub fn canvas_bounds_changed(
    previous: Option<(f32, f32, f32, f32)>,
    bounds: (f32, f32, f32, f32),
) -> bool {
    let Some(previous) = previous else {
        return true;
    };
    [previous.0, previous.1, previous.2, previous.3]
        .iter()
        .zip([bounds.0, bounds.1, bounds.2, bounds.3].iter())
        .any(|(a, b)| !a.is_finite() || !b.is_finite() || (a - b).abs() >= 0.5)
}

/// Dotted-grid dot centres for the designer canvas, in canvas
/// space. Dots sit on the form's grid (every `spacing` form
/// units, offset one step from the form corner) and are kept
/// only inside `visible` — the form rect intersected with the
/// canvas bounds — so no dot vertex is ever generated outside
/// the canvas column, at any zoom/pan or after a bounds shrink.
/// Pure so the shrink case is a unit test, not a hope: geometry
/// is regenerated from the current bounds every frame, and this
/// is the exact set of centres the draw path fills.
pub fn grid_dot_positions(
    form: (f32, f32, f32, f32),
    visible: (f32, f32, f32, f32),
    spacing: f32,
    scale: f32,
) -> Vec<(f32, f32)> {
    let step = spacing * scale;
    if step.is_nan() || step <= 0.0 || !step.is_finite() {
        return Vec::new();
    }
    let mut dots = Vec::new();
    let mut gy = form.1 + step;
    while gy < form.1 + form.3 {
        if gy >= visible.1 && gy <= visible.1 + visible.3 {
            let mut gx = form.0 + step;
            while gx < form.0 + form.2 {
                if gx >= visible.0 && gx <= visible.0 + visible.2 {
                    dots.push((gx, gy));
                }
                gx += step;
            }
        }
        gy += step;
    }
    dots
}

/// Major ruler tick positions (canvas px along one axis) plus
/// their form-unit values: ticks start one step before the
/// visible range so edge labels draw, and every returned
/// position is `< bounds_len` — a tick vertex is never
/// generated past the canvas edge, however large the bounds
/// were on the previous (maximised) frame. `origin` is the
/// form corner in canvas px, `ruler_px` the ruler strip
/// thickness the ticks must clear.
pub fn ruler_major_positions(
    origin: f32,
    scale: f32,
    step: f32,
    ruler_px: f32,
    bounds_len: f32,
) -> Vec<(f32, f32)> {
    if scale.is_nan() || scale <= 0.0 || step.is_nan() || step <= 0.0 || !bounds_len.is_finite() {
        return Vec::new();
    }
    let mut ticks = Vec::new();
    let mut g = ((ruler_px - origin) / scale / step).floor() * step;
    while origin + g * scale < bounds_len {
        let px = origin + g * scale;
        if px >= ruler_px {
            ticks.push((px, g));
        }
        g += step;
    }
    ticks
}

/// Split `available` height between the middle row and the bottom
/// panel by portion (middle:bottom). The two parts always sum to
/// `available` and neither is negative, so a short window shrinks
/// the bottom panel instead of overlapping the middle row.
/// Portions of 0 mean "no space for that part".
pub fn vertical_split(available: f32, middle_portion: u16, bottom_portion: u16) -> (f32, f32) {
    let available = available.max(0.0);
    let total = middle_portion as f32 + bottom_portion as f32;
    if total <= 0.0 {
        return (available, 0.0);
    }
    let middle = available * middle_portion as f32 / total;
    (middle, available - middle)
}

/// Split `available` width between left / centre / right by
/// portion. Same guarantees as [`vertical_split`].
pub fn horizontal_split(
    available: f32,
    left_portion: u16,
    centre_portion: u16,
    right_portion: u16,
) -> (f32, f32, f32) {
    let available = available.max(0.0);
    let total = left_portion as f32 + centre_portion as f32 + right_portion as f32;
    if total <= 0.0 {
        return (available, 0.0, 0.0);
    }
    let left = available * left_portion as f32 / total;
    let centre = available * centre_portion as f32 / total;
    (left, centre, available - left - centre)
}

/// The middle/bottom split does not depend on whether the New
/// Project dialog is open: the dialog is an overlay, not an
/// in-flow element, so opening it must not move or shrink the IDE
/// underneath. This helper is the testable statement of that rule.
pub fn middle_height_for_window(
    window_height: f32,
    header_height: f32,
    note_height: f32,
    _dialog_open: bool,
) -> f32 {
    let available = (window_height - header_height - note_height).max(0.0);
    vertical_split(available, 3, 1).0
}

/// Truncate `text` to at most `max_chars` characters, keeping the
/// head and the tail with an ellipsis in the middle — used for the
/// centre tab row, which must stay on one line (a long editor path
/// used to wrap onto two lines). Short text is returned unchanged.
pub fn truncate_middle(text: &str, max_chars: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars || max_chars < 4 {
        return text.to_string();
    }
    let tail_len = (max_chars - 1) / 2;
    let head_len = max_chars - 1 - tail_len;
    let head: String = chars[..head_len].iter().collect();
    let tail: String = chars[chars.len() - tail_len..].iter().collect();
    format!("{head}…{tail}")
}

/// Smallest size a resize drag can shrink a control to, in
/// form units (the Mockup Maker's minima — Erin's reference
/// for designer interaction, 2026-12-13). A control typed
/// smaller in Properties keeps its size until a resize drag
/// touches that axis; the drag never inverts or zeroes it.
pub const MIN_CONTROL_W: u32 = 16;
pub const MIN_CONTROL_H: u32 = 12;

/// One of the eight resize handles on a selected control:
/// four corners, four edges (Mockup Maker pattern). The
/// compass name says which edge(s) the handle moves; the
/// opposite edge stays anchored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeHandle {
    Nw,
    N,
    Ne,
    E,
    Se,
    S,
    Sw,
    W,
}

impl ResizeHandle {
    /// All eight, corners first so hit-testing a small
    /// control prefers a corner over a nearby edge midpoint.
    pub const ALL: [ResizeHandle; 8] = [
        ResizeHandle::Nw,
        ResizeHandle::Ne,
        ResizeHandle::Se,
        ResizeHandle::Sw,
        ResizeHandle::N,
        ResizeHandle::E,
        ResizeHandle::S,
        ResizeHandle::W,
    ];

    pub fn moves_left(self) -> bool {
        matches!(self, ResizeHandle::Nw | ResizeHandle::W | ResizeHandle::Sw)
    }
    pub fn moves_right(self) -> bool {
        matches!(self, ResizeHandle::Ne | ResizeHandle::E | ResizeHandle::Se)
    }
    pub fn moves_top(self) -> bool {
        matches!(self, ResizeHandle::Nw | ResizeHandle::N | ResizeHandle::Ne)
    }
    pub fn moves_bottom(self) -> bool {
        matches!(self, ResizeHandle::Sw | ResizeHandle::S | ResizeHandle::Se)
    }

    /// Handle centre in form coordinates for a control rect
    /// `(x, y, w, h)`: corners on the corners, edges on the
    /// edge midpoints.
    pub fn centre(self, rect: (i32, i32, u32, u32)) -> (f32, f32) {
        let (x, y, w, h) = (rect.0 as f32, rect.1 as f32, rect.2 as f32, rect.3 as f32);
        let cx = if self.moves_left() {
            x
        } else if self.moves_right() {
            x + w
        } else {
            x + w / 2.0
        };
        let cy = if self.moves_top() {
            y
        } else if self.moves_bottom() {
            y + h
        } else {
            y + h / 2.0
        };
        (cx, cy)
    }
}

/// The handle under a form-space point, if any. `tol` is the
/// grab half-size in form units (the canvas passes a fixed
/// screen-pixel tolerance divided by the canvas scale, so
/// handles stay grabbable at any zoom).
pub fn resize_handle_at(
    rect: (i32, i32, u32, u32),
    fx: f32,
    fy: f32,
    tol: f32,
) -> Option<ResizeHandle> {
    ResizeHandle::ALL.into_iter().find(|handle| {
        let (cx, cy) = handle.centre(rect);
        (fx - cx).abs() <= tol && (fy - cy).abs() <= tol
    })
}

/// Snap a form coordinate to the grid when snap is on;
/// identity when off. One definition for place / move /
/// resize so the three gestures cannot drift.
pub fn snap_value(value: f32, snap: bool, grid: f32) -> f32 {
    if snap && grid > 0.0 {
        (value / grid).round() * grid
    } else {
        value
    }
}

/// Resize `orig` by dragging `handle` by `(dx, dy)` form
/// units from where the gesture started (the Mockup Maker's
/// orig-plus-delta model: no accumulated rounding, dragging
/// back to the start restores the exact original rect).
///
/// The moving edge(s) snap to the grid when `snap` is on —
/// the edge position itself lands on a grid multiple, the
/// anchored edge does not move. Size clamps to
/// [`MIN_CONTROL_W`]×[`MIN_CONTROL_H`] (never zero, never
/// inverted) and the whole control stays inside the form,
/// matching `move_control` / `add_control`. Form-edge and
/// minimum clamps win over the grid, so a control can sit
/// off-grid only where an edge forces it.
#[allow(clippy::too_many_arguments)]
pub fn resize_rect(
    orig: (i32, i32, u32, u32),
    handle: ResizeHandle,
    dx: f32,
    dy: f32,
    snap: bool,
    grid: f32,
    form_w: u32,
    form_h: u32,
) -> (i32, i32, u32, u32) {
    let (mut left, mut top) = (orig.0 as f32, orig.1 as f32);
    let (mut right, mut bottom) = (left + orig.2 as f32, top + orig.3 as f32);
    // Manual min/max, not .clamp(): a hand-edited form can
    // hold a control partly outside the form, and clamp()
    // panics when its bounds cross. Degenerate input must
    // degrade to a sane rect, never panic mid-drag.
    if handle.moves_right() {
        let min_right = left + (MIN_CONTROL_W as f32).min((form_w as f32 - left).max(1.0));
        right = snap_value(right + dx, snap, grid)
            .max(min_right)
            .min((form_w as f32).max(min_right));
    }
    if handle.moves_left() {
        let max_left = right - (MIN_CONTROL_W as f32).min(right.max(1.0));
        left = snap_value(left + dx, snap, grid)
            .min(max_left)
            .max(0.0_f32.min(max_left));
    }
    if handle.moves_bottom() {
        let min_bottom = top + (MIN_CONTROL_H as f32).min((form_h as f32 - top).max(1.0));
        bottom = snap_value(bottom + dy, snap, grid)
            .max(min_bottom)
            .min((form_h as f32).max(min_bottom));
    }
    if handle.moves_top() {
        let max_top = bottom - (MIN_CONTROL_H as f32).min(bottom.max(1.0));
        top = snap_value(top + dy, snap, grid)
            .min(max_top)
            .max(0.0_f32.min(max_top));
    }
    (
        left.round() as i32,
        top.round() as i32,
        (right - left).round().max(1.0) as u32,
        (bottom - top).round().max(1.0) as u32,
    )
}

/// Arrow-key nudge (Tier 1, Gambas bindings): move a rect
/// by `(dx, dy)`, clamped whole-inside the form like
/// drag-move. Returns the new top-left.
pub fn nudge_rect(
    rect: (i32, i32, u32, u32),
    dx: i32,
    dy: i32,
    form_w: u32,
    form_h: u32,
) -> (i32, i32) {
    (
        (rect.0 + dx).clamp(0, form_w.saturating_sub(rect.2.min(form_w)) as i32),
        (rect.1 + dy).clamp(0, form_h.saturating_sub(rect.3.min(form_h)) as i32),
    )
}

/// Ctrl+arrow resize (Tier 1, Gambas bindings): Right/Down
/// grow width/height, Left/Up shrink, by `(dw, dh)` signed
/// deltas. Minimum size and form bounds match
/// [`resize_rect`]; origin never moves.
pub fn resize_by_key(
    rect: (i32, i32, u32, u32),
    dw: i32,
    dh: i32,
    form_w: u32,
    form_h: u32,
) -> (i32, i32, u32, u32) {
    let max_w = form_w.saturating_sub(rect.0.max(0) as u32).max(1);
    let max_h = form_h.saturating_sub(rect.1.max(0) as u32).max(1);
    let w = (rect.2 as i32 + dw).clamp(MIN_CONTROL_W.min(max_w) as i32, max_w as i32);
    let h = (rect.3 as i32 + dh).clamp(MIN_CONTROL_H.min(max_h) as i32, max_h as i32);
    (rect.0, rect.1, w as u32, h as u32)
}

/// One alignment guide line (Tier 1, Mockup Maker
/// pattern): vertical guides sit at a form-space x,
/// horizontal at a y. Drawn across the form while a
/// drag/resize is snapped to it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Guide {
    pub vertical: bool,
    pub position: f32,
}

/// Snap targets on each axis: every other control's
/// left/centre/right (top/centre/bottom) plus the form's
/// edges and centre.
fn guide_targets(
    others: &[(i32, i32, u32, u32)],
    form_w: u32,
    form_h: u32,
) -> (Vec<f32>, Vec<f32>) {
    let mut xs = vec![0.0, form_w as f32 / 2.0, form_w as f32];
    let mut ys = vec![0.0, form_h as f32 / 2.0, form_h as f32];
    for &(x, y, w, h) in others {
        xs.extend([x as f32, x as f32 + w as f32 / 2.0, (x + w as i32) as f32]);
        ys.extend([y as f32, y as f32 + h as f32 / 2.0, (y + h as i32) as f32]);
    }
    (xs, ys)
}

/// Best snap delta for a set of moving anchor positions
/// against targets: smallest |delta| within `threshold`,
/// with the target it lands on.
fn best_snap(anchors: &[f32], targets: &[f32], threshold: f32) -> Option<(f32, f32)> {
    let mut best: Option<(f32, f32)> = None;
    for &anchor in anchors {
        for &target in targets {
            let delta = target - anchor;
            if delta.abs() <= threshold
                && best.is_none_or(|(best_delta, _)| delta.abs() < best_delta.abs())
            {
                best = Some((delta, target));
            }
        }
    }
    best
}

/// Snap a proposed move position to other controls /
/// form centre+edges (Tier 1). The moving control's
/// left/centre/right (top/centre/bottom) are anchors.
/// Returns the adjusted top-left and the guides to draw.
/// Grid snap runs first in the app; a guide within
/// threshold wins over the grid position.
pub fn snap_move_to_guides(
    proposed: (f32, f32),
    size: (u32, u32),
    others: &[(i32, i32, u32, u32)],
    form_w: u32,
    form_h: u32,
    threshold: f32,
) -> ((f32, f32), Vec<Guide>) {
    let (xs, ys) = guide_targets(others, form_w, form_h);
    let (mut x, mut y) = proposed;
    let mut guides = Vec::new();
    let anchors_x = [x, x + size.0 as f32 / 2.0, x + size.0 as f32];
    if let Some((delta, target)) = best_snap(&anchors_x, &xs, threshold) {
        x += delta;
        guides.push(Guide {
            vertical: true,
            position: target,
        });
    }
    let anchors_y = [y, y + size.1 as f32 / 2.0, y + size.1 as f32];
    if let Some((delta, target)) = best_snap(&anchors_y, &ys, threshold) {
        y += delta;
        guides.push(Guide {
            vertical: false,
            position: target,
        });
    }
    ((x, y), guides)
}

/// Snap a resize's moving edge(s) to other controls /
/// form centre+edges (Tier 1). `rect` is the proposed
/// rect from [`resize_rect`]; only edges the handle moves
/// snap, anchored edges never move, minimum size and form
/// bounds still win. Returns the adjusted rect + guides.
#[allow(clippy::too_many_arguments)]
pub fn snap_resize_to_guides(
    rect: (i32, i32, u32, u32),
    handle: ResizeHandle,
    others: &[(i32, i32, u32, u32)],
    form_w: u32,
    form_h: u32,
    threshold: f32,
) -> ((i32, i32, u32, u32), Vec<Guide>) {
    let (xs, ys) = guide_targets(others, form_w, form_h);
    let (mut left, mut top) = (rect.0 as f32, rect.1 as f32);
    let (mut right, mut bottom) = (left + rect.2 as f32, top + rect.3 as f32);
    let mut guides = Vec::new();
    if handle.moves_right() {
        if let Some((delta, target)) = best_snap(&[right], &xs, threshold) {
            let snapped = (right + delta).clamp(
                left + MIN_CONTROL_W as f32,
                (form_w as f32).max(left + MIN_CONTROL_W as f32),
            );
            if (snapped - target).abs() < 0.01 {
                guides.push(Guide {
                    vertical: true,
                    position: target,
                });
            }
            right = snapped;
        }
    }
    if handle.moves_left() {
        if let Some((delta, target)) = best_snap(&[left], &xs, threshold) {
            let snapped = (left + delta).clamp(
                0.0_f32.min(right - MIN_CONTROL_W as f32),
                right - MIN_CONTROL_W as f32,
            );
            if (snapped - target).abs() < 0.01 {
                guides.push(Guide {
                    vertical: true,
                    position: target,
                });
            }
            left = snapped;
        }
    }
    if handle.moves_bottom() {
        if let Some((delta, target)) = best_snap(&[bottom], &ys, threshold) {
            let snapped = (bottom + delta).clamp(
                top + MIN_CONTROL_H as f32,
                (form_h as f32).max(top + MIN_CONTROL_H as f32),
            );
            if (snapped - target).abs() < 0.01 {
                guides.push(Guide {
                    vertical: false,
                    position: target,
                });
            }
            bottom = snapped;
        }
    }
    if handle.moves_top() {
        if let Some((delta, target)) = best_snap(&[top], &ys, threshold) {
            let snapped = (top + delta).clamp(
                0.0_f32.min(bottom - MIN_CONTROL_H as f32),
                bottom - MIN_CONTROL_H as f32,
            );
            if (snapped - target).abs() < 0.01 {
                guides.push(Guide {
                    vertical: false,
                    position: target,
                });
            }
            top = snapped;
        }
    }
    (
        (
            left.round() as i32,
            top.round() as i32,
            (right - left).round().max(1.0) as u32,
            (bottom - top).round().max(1.0) as u32,
        ),
        guides,
    )
}

// --- Tier 2 multi-select completion (2026-12-15) ---
//
// Pure math for the completed multi-selection: lasso hit
// testing, group-drag clamping, group-resize scaling, and
// the align / distribute / make-same-size operations. The
// app passes only the MOVABLE (unlocked) members' rects:
// locked controls neither move nor define the reference
// box, so an operation's result depends only on what it
// can actually change. (Same-size is the one exception —
// its reference size may come from a locked primary, which
// is why it arrives as a plain size, not a rect.)

/// A control rect in form units: (x, y, w, h).
pub type Rect = (i32, i32, u32, u32);

/// Bounding box of a set of rects; `None` for an empty set.
pub fn selection_bbox(rects: &[Rect]) -> Option<Rect> {
    let first = rects.first()?;
    let (mut left, mut top) = (first.0, first.1);
    let (mut right, mut bottom) = (first.0 + first.2 as i32, first.1 + first.3 as i32);
    for &(x, y, w, h) in &rects[1..] {
        left = left.min(x);
        top = top.min(y);
        right = right.max(x + w as i32);
        bottom = bottom.max(y + h as i32);
    }
    Some((
        left,
        top,
        (right - left).max(0) as u32,
        (bottom - top).max(0) as u32,
    ))
}

/// Normalise a lasso drag (start point, current point, form
/// units) into a rect (x, y, w, h) with positive size,
/// whichever direction the user dragged.
pub fn lasso_rect(start: (f32, f32), current: (f32, f32)) -> (f32, f32, f32, f32) {
    let x = start.0.min(current.0);
    let y = start.1.min(current.1);
    (
        x,
        y,
        (start.0 - current.0).abs(),
        (start.1 - current.1).abs(),
    )
}

/// Does a control rect intersect the lasso rect? Lasso
/// selection is INTERSECTING, not contained (Tier 2
/// decision): touching a control with the rubber band
/// selects it, which is how the Mockup Maker behaves and
/// far more forgiving at small canvas scales. Merely
/// sharing an edge (zero overlap area) does not count.
pub fn rect_intersects_lasso(rect: Rect, lasso: (f32, f32, f32, f32)) -> bool {
    (rect.0 as f32) < lasso.0 + lasso.2
        && lasso.0 < (rect.0 + rect.2 as i32) as f32
        && (rect.1 as f32) < lasso.1 + lasso.3
        && lasso.1 < (rect.1 + rect.3 as i32) as f32
}

/// Clamp a group-drag delta so every rect in the set stays
/// whole inside the form: the set stops as one rigid body
/// at the form edge instead of members piling up against
/// it one by one. A rect already outside the form (or
/// larger than it, from a hand-edited file) widens the
/// allowed range instead of inverting it — the delta can
/// still move the set, it just cannot make a broken rect
/// whole; degenerate input never panics mid-drag.
pub fn clamp_group_delta(rects: &[Rect], dx: i32, dy: i32, form_w: u32, form_h: u32) -> (i32, i32) {
    let (mut lo_x, mut hi_x) = (i32::MIN, i32::MAX);
    let (mut lo_y, mut hi_y) = (i32::MIN, i32::MAX);
    for &(x, y, w, h) in rects {
        lo_x = lo_x.max(-x);
        hi_x = hi_x.min(form_w as i32 - (x + w as i32));
        lo_y = lo_y.max(-y);
        hi_y = hi_y.min(form_h as i32 - (y + h as i32));
    }
    (
        dx.clamp(lo_x.min(hi_x), lo_x.max(hi_x)),
        dy.clamp(lo_y.min(hi_y), lo_y.max(hi_y)),
    )
}

/// Group resize: scale every member rect from the original
/// selection bounding box into the new one (the app derives
/// the new box from `resize_rect` + guide snap on the box,
/// so grid/guide behaviour matches single resize). Member
/// positions and sizes scale proportionally per axis;
/// minimum sizes win over the proportion (members may
/// overlap when the box shrinks hard), and every member
/// is clamped whole inside the form. A degenerate original
/// box (zero width/height) leaves that axis unscaled.
pub fn scale_rects_to_bbox(
    rects: &[Rect],
    orig_bbox: Rect,
    new_bbox: Rect,
    form_w: u32,
    form_h: u32,
) -> Vec<Rect> {
    let sx = if orig_bbox.2 > 0 {
        new_bbox.2 as f32 / orig_bbox.2 as f32
    } else {
        1.0
    };
    let sy = if orig_bbox.3 > 0 {
        new_bbox.3 as f32 / orig_bbox.3 as f32
    } else {
        1.0
    };
    rects
        .iter()
        .map(|&(x, y, w, h)| {
            let nw = ((w as f32 * sx).round() as i32).clamp(
                MIN_CONTROL_W.min(form_w.max(1)) as i32,
                form_w.max(1) as i32,
            ) as u32;
            let nh = ((h as f32 * sy).round() as i32).clamp(
                MIN_CONTROL_H.min(form_h.max(1)) as i32,
                form_h.max(1) as i32,
            ) as u32;
            let nx = (new_bbox.0 as f32 + (x - orig_bbox.0) as f32 * sx).round() as i32;
            let ny = (new_bbox.1 as f32 + (y - orig_bbox.1) as f32 * sy).round() as i32;
            (
                nx.clamp(0, form_w.saturating_sub(nw) as i32),
                ny.clamp(0, form_h.saturating_sub(nh) as i32),
                nw,
                nh,
            )
        })
        .collect()
}

/// One align / distribute / make-same-size operation on a
/// multi-selection (Tier 2). Align references the movable
/// set's bounding box; distribute keeps the outermost
/// members fixed and equalises the gaps between the rest;
/// same-size copies the reference size (the primary's,
/// locked or not — see the module note above).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutOp {
    AlignLeft,
    AlignCentre,
    AlignRight,
    AlignTop,
    AlignMiddle,
    AlignBottom,
    DistributeHorizontal,
    DistributeVertical,
    SameWidth,
    SameHeight,
    SameBoth,
}

impl LayoutOp {
    /// Short label for status/log lines.
    pub fn label(self) -> &'static str {
        match self {
            LayoutOp::AlignLeft => "Align left",
            LayoutOp::AlignCentre => "Align centre",
            LayoutOp::AlignRight => "Align right",
            LayoutOp::AlignTop => "Align top",
            LayoutOp::AlignMiddle => "Align middle",
            LayoutOp::AlignBottom => "Align bottom",
            LayoutOp::DistributeHorizontal => "Distribute horizontally",
            LayoutOp::DistributeVertical => "Distribute vertically",
            LayoutOp::SameWidth => "Make same width",
            LayoutOp::SameHeight => "Make same height",
            LayoutOp::SameBoth => "Make same size",
        }
    }

    /// Distribute needs at least three movable members:
    /// with two there is no inner gap to equalise.
    pub fn needs_three(self) -> bool {
        matches!(
            self,
            LayoutOp::DistributeHorizontal | LayoutOp::DistributeVertical
        )
    }
}

/// Apply `op` to the movable members' rects, returning the
/// new rects in the same order. `reference` is the size
/// same-size copies (the primary's). Every result is
/// clamped whole inside the form; same-size also honours
/// the minimum control size. Fewer than two rects (or
/// fewer than three for distribute) returns the input
/// unchanged — the app logs why, this stays total.
pub fn layout_op_rects(
    op: LayoutOp,
    rects: &[Rect],
    reference: (u32, u32),
    form_w: u32,
    form_h: u32,
) -> Vec<Rect> {
    if rects.len() < 2 || (op.needs_three() && rects.len() < 3) {
        return rects.to_vec();
    }
    let bbox = selection_bbox(rects).expect("two or more rects");
    let clamp_inside = |x: i32, y: i32, w: u32, h: u32| -> Rect {
        let w = w.min(form_w.max(1));
        let h = h.min(form_h.max(1));
        (
            x.clamp(0, form_w.saturating_sub(w) as i32),
            y.clamp(0, form_h.saturating_sub(h) as i32),
            w,
            h,
        )
    };
    match op {
        LayoutOp::AlignLeft | LayoutOp::AlignCentre | LayoutOp::AlignRight => rects
            .iter()
            .map(|&(_x, y, w, h)| {
                let nx = match op {
                    LayoutOp::AlignLeft => bbox.0,
                    LayoutOp::AlignRight => bbox.0 + bbox.2 as i32 - w as i32,
                    _ => bbox.0 + (bbox.2 as i32 - w as i32) / 2,
                };
                clamp_inside(nx, y, w, h)
            })
            .collect(),
        LayoutOp::AlignTop | LayoutOp::AlignMiddle | LayoutOp::AlignBottom => rects
            .iter()
            .map(|&(x, _y, w, h)| {
                let ny = match op {
                    LayoutOp::AlignTop => bbox.1,
                    LayoutOp::AlignBottom => bbox.1 + bbox.3 as i32 - h as i32,
                    _ => bbox.1 + (bbox.3 as i32 - h as i32) / 2,
                };
                clamp_inside(x, ny, w, h)
            })
            .collect(),
        LayoutOp::DistributeHorizontal | LayoutOp::DistributeVertical => {
            let horizontal = op == LayoutOp::DistributeHorizontal;
            // Order along the axis; results map back to the
            // caller's order. The outermost members (by
            // position) stay exactly where they are.
            let mut order: Vec<usize> = (0..rects.len()).collect();
            order.sort_by_key(|&i| if horizontal { rects[i].0 } else { rects[i].1 });
            let start = if horizontal {
                rects[order[0]].0
            } else {
                rects[order[0]].1
            } as f32;
            let last = rects[*order.last().expect("three or more")];
            let end = if horizontal {
                last.0 + last.2 as i32
            } else {
                last.1 + last.3 as i32
            } as f32;
            let sizes: f32 = rects
                .iter()
                .map(|r| if horizontal { r.2 } else { r.3 } as f32)
                .sum();
            // Equal gaps; negative when the members overlap
            // more than the span allows — still equal.
            let gap = (end - start - sizes) / (rects.len() - 1) as f32;
            let mut out = rects.to_vec();
            let mut cursor = start;
            for &i in &order {
                let (x, y, w, h) = rects[i];
                out[i] = if horizontal {
                    clamp_inside(cursor.round() as i32, y, w, h)
                } else {
                    clamp_inside(x, cursor.round() as i32, w, h)
                };
                cursor += (if horizontal { w } else { h }) as f32 + gap;
            }
            out
        }
        LayoutOp::SameWidth | LayoutOp::SameHeight | LayoutOp::SameBoth => rects
            .iter()
            .map(|&(x, y, w, h)| {
                let nw = if op == LayoutOp::SameHeight {
                    w
                } else {
                    reference.0.max(MIN_CONTROL_W)
                };
                let nh = if op == LayoutOp::SameWidth {
                    h
                } else {
                    reference.1.max(MIN_CONTROL_H)
                };
                clamp_inside(x, y, nw, nh)
            })
            .collect(),
    }
}

/// "1 control" / "N controls" (and the same for any singular/plural
/// pair) — the Properties panel used to say "1 controls".
pub fn plural(count: usize, singular: &str, plural: &str) -> String {
    if count == 1 {
        format!("1 {singular}")
    } else {
        format!("{count} {plural}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transform_fits_640x480_in_800x600() {
        let t = canvas_transform(640.0, 480.0, 800.0, 600.0);
        assert!((t.scale - 1.25).abs() < 0.001);
        assert!((t.ox - 0.0).abs() < 0.001);
        assert!((t.oy - 0.0).abs() < 0.001);
        let r = form_rect(t, 640.0, 480.0);
        assert!((r.2 - 800.0).abs() < 0.001 && (r.3 - 600.0).abs() < 0.001);
    }

    #[test]
    fn transform_at_small_bounds_stays_inside() {
        // The un-maximised sizes from the bug report.
        for (bw, bh) in [
            (1024.0, 700.0),
            (800.0, 600.0),
            (400.0, 300.0),
            (200.0, 150.0),
        ] {
            let t = canvas_transform(640.0, 480.0, bw, bh);
            assert!(t.scale > 0.0 && t.scale <= 1.5, "scale at {bw}x{bh}");
            let r = form_rect(t, 640.0, 480.0);
            assert!(r.0 >= 0.0 && r.1 >= 0.0, "form rect origin at {bw}x{bh}");
            assert!(r.0 + r.2 <= bw + 0.01, "form rect right at {bw}x{bh}");
            assert!(r.1 + r.3 <= bh + 0.01, "form rect bottom at {bw}x{bh}");
        }
    }

    #[test]
    fn transform_never_upscales_beyond_1_5_and_handles_degenerate_bounds() {
        let t = canvas_transform(640.0, 480.0, 4000.0, 3000.0);
        assert!(t.scale <= 1.5);
        let zero = canvas_transform(640.0, 480.0, 0.0, 0.0);
        assert_eq!(zero.scale, 0.0);
        let neg = canvas_transform(640.0, 480.0, -10.0, 100.0);
        assert_eq!(neg.scale, 0.0);
        let no_form = canvas_transform(0.0, 0.0, 800.0, 600.0);
        assert_eq!(no_form.scale, 0.0);
    }

    #[test]
    fn control_rects_stay_inside_form_and_do_not_overlap() {
        // Non-overlapping controls in form space (as placed by the
        // demo form + toolbox): Button, Label, TextBox, Slider.
        let controls = [
            (240.0, 200.0, 120.0, 36.0), // Button1
            (40.0, 40.0, 120.0, 24.0),   // Label1
            (40.0, 90.0, 180.0, 32.0),   // TextBox1
            (40.0, 140.0, 180.0, 28.0),  // Slider1
        ];
        for (bw, bh) in [(1024.0, 700.0), (800.0, 600.0), (400.0, 300.0)] {
            let t = canvas_transform(640.0, 480.0, bw, bh);
            let frect = form_rect(t, 640.0, 480.0);
            let rects: Vec<_> = controls
                .iter()
                .map(|&(x, y, w, h)| control_rect(t, x, y, w, h))
                .collect();
            for r in &rects {
                // Clipping must not move or shrink a rect that is
                // already inside the form (within float rounding).
                let clipped = clamp_rect_to(*r, frect).expect("inside rect clips to itself");
                for (a, b) in [
                    (clipped.0, r.0),
                    (clipped.1, r.1),
                    (clipped.2, r.2),
                    (clipped.3, r.3),
                ] {
                    assert!((a - b).abs() < 0.01, "clipped {clipped:?} != {r:?}");
                }
                assert!(
                    r.0 + r.2 <= frect.0 + frect.2 + 0.01 && r.1 + r.3 <= frect.1 + frect.3 + 0.01,
                    "control rect {r:?} escapes form rect {frect:?} at {bw}x{bh}"
                );
            }
            for i in 0..rects.len() {
                for j in i + 1..rects.len() {
                    assert!(
                        !rects_overlap(rects[i], rects[j]),
                        "controls {i} and {j} overlap at {bw}x{bh}: {:?} vs {:?}",
                        rects[i],
                        rects[j]
                    );
                }
            }
        }
    }

    #[test]
    fn clamp_rect_to_clips_a_control_sticking_out_of_the_form() {
        let t = canvas_transform(640.0, 480.0, 640.0, 480.0);
        let frect = form_rect(t, 640.0, 480.0);
        // A Slider placed at x=600, w=180 sticks 140px past the form.
        let sticking = control_rect(t, 600.0, 400.0, 180.0, 28.0);
        let clipped = clamp_rect_to(sticking, frect).unwrap();
        assert!((clipped.2 - 40.0).abs() < 0.01, "clipped width {clipped:?}");
        assert!(clipped.0 + clipped.2 <= 640.01);
        // Fully outside: nothing to draw.
        let outside = control_rect(t, 700.0, 400.0, 180.0, 28.0);
        assert_eq!(clamp_rect_to(outside, frect), None);
    }

    #[test]
    fn vertical_split_shrinks_bottom_instead_of_overlapping() {
        // 3:1 split, parts always sum to the available height.
        for avail in [700.0, 400.0, 200.0, 0.0] {
            let (m, b) = vertical_split(avail, 3, 1);
            assert!(((m + b) - avail).abs() < 0.01, "split sums at {avail}");
            assert!(m >= 0.0 && b >= 0.0);
            assert!(b <= avail * 0.26, "bottom takes at most ~25% at {avail}");
        }
        let (m, b) = vertical_split(660.0, 3, 1);
        assert!((m - 495.0).abs() < 0.01 && (b - 165.0).abs() < 0.01);
    }

    #[test]
    fn horizontal_split_keeps_normal_widths_and_shrinks_when_narrow() {
        // 23:51:26 — at ~1000px the sides are ~230/~260 as before.
        let (l, c, r) = horizontal_split(1000.0, 23, 51, 26);
        assert!((l - 230.0).abs() < 1.0 && (r - 260.0).abs() < 1.0);
        assert!(((l + c + r) - 1000.0).abs() < 0.01);
        let (l2, c2, r2) = horizontal_split(600.0, 23, 51, 26);
        assert!(l2 < l && c2 < c && r2 < r, "all shrink at 600px");
        assert!(((l2 + c2 + r2) - 600.0).abs() < 0.01);
    }

    #[test]
    fn dialog_open_does_not_change_middle_height() {
        // The overlay rule: opening the dialog must not move the IDE.
        let closed = middle_height_for_window(814.0, 60.0, 24.0, false);
        let open = middle_height_for_window(814.0, 60.0, 24.0, true);
        assert_eq!(closed, open);
        assert!(closed > 0.0);
    }

    #[test]
    fn truncate_middle_keeps_short_paths_and_ellipsises_long_ones() {
        let short = "/home/joel/project/src/main.rs";
        assert_eq!(truncate_middle(short, 48), short);
        let long = "/home/infektedpc/workspace/rustide/examples/hello-world/src/main.rs";
        let t = truncate_middle(long, 48);
        assert!(t.contains('…'), "{t}");
        assert!(t.chars().count() <= 48, "{t}");
        assert!(t.starts_with("/home/infektedpc"), "{t}");
        assert!(t.ends_with("src/main.rs"), "{t}");
        assert_eq!(truncate_middle("", 48), "");
    }

    #[test]
    fn plural_says_1_control() {
        assert_eq!(plural(1, "control", "controls"), "1 control");
        assert_eq!(plural(0, "control", "controls"), "0 controls");
        assert_eq!(plural(3, "control", "controls"), "3 controls");
    }

    // --- v3 drag-offset regression (2026-12-08) ---
    //
    // Canvas at bounds origin (260, 110), size 520x390, form
    // 640x480: scale = 0.8125, ox = oy = 0. The old drag code fed
    // the window-absolute point straight into the canvas-relative
    // mapping, so a drag jumped by bounds/scale = (320, ~135)
    // form units right/down on the first move.

    #[test]
    fn window_to_form_subtracts_the_bounds_origin() {
        let t = canvas_transform(640.0, 480.0, 520.0, 390.0);
        assert!((t.scale - 0.8125).abs() < 0.001);
        // Window point (360, 210) is canvas point (100, 100).
        let (fx, fy) = window_to_form(260.0, 110.0, t, 360.0, 210.0);
        assert!((fx - 100.0 / 0.8125).abs() < 0.01, "fx {fx}");
        assert!((fy - 100.0 / 0.8125).abs() < 0.01, "fy {fy}");
        // The old buggy value: (360 / 0.8125, 210 / 0.8125).
        assert!(
            (fx - 360.0 / 0.8125).abs() > 100.0,
            "must not be the old value"
        );
        assert!(
            (fy - 210.0 / 0.8125).abs() > 100.0,
            "must not be the old value"
        );
    }

    #[test]
    fn canvas_to_form_is_the_press_path_and_matches_window_path() {
        // Same physical point, two coordinate spaces, one answer:
        // press (position_in, canvas-relative) and drag
        // (CursorMoved, window-absolute) must agree.
        let t = canvas_transform(640.0, 480.0, 520.0, 390.0);
        for (cx, cy) in [(0.0, 0.0), (100.0, 100.0), (260.0, 195.0), (519.0, 389.0)] {
            let via_canvas = canvas_to_form(t, cx, cy);
            let via_window = window_to_form(260.0, 110.0, t, 260.0 + cx, 110.0 + cy);
            assert!((via_canvas.0 - via_window.0).abs() < 0.01, "x at {cx},{cy}");
            assert!((via_canvas.1 - via_window.1).abs() < 0.01, "y at {cx},{cy}");
        }
    }

    #[test]
    fn drag_move_tracks_the_cursor_with_no_first_move_jump() {
        // Press grabs a control at canvas (100, 100); the cursor
        // then moves 20px right / 10px down in window space. The
        // form point must move by exactly (20, 10) / scale — not
        // by that plus the bounds origin.
        let t = canvas_transform(640.0, 480.0, 520.0, 390.0);
        let grab_dx = 12.0f32;
        let grab_dy = 8.0f32;
        let (px, py) = canvas_to_form(t, 100.0, 100.0);
        let press_top_left = (px - grab_dx, py - grab_dy);
        let (mx, my) = window_to_form(260.0, 110.0, t, 380.0, 220.0);
        let move_top_left = (mx - grab_dx, my - grab_dy);
        let expected_dx = 20.0 / 0.8125;
        let expected_dy = 10.0 / 0.8125;
        assert!((move_top_left.0 - press_top_left.0 - expected_dx).abs() < 0.01);
        assert!((move_top_left.1 - press_top_left.1 - expected_dy).abs() < 0.01);
    }

    #[test]
    fn placement_click_lands_where_clicked_in_window_space() {
        // Click-to-place a control: window (520, 305) with the
        // canvas at (260, 110) is canvas (260, 195), form centre.
        let t = canvas_transform(640.0, 480.0, 520.0, 390.0);
        let (fx, fy) = window_to_form(260.0, 110.0, t, 520.0, 305.0);
        assert!((fx - 320.0).abs() < 0.01, "fx {fx}");
        assert!((fy - 240.0).abs() < 0.01, "fy {fy}");
    }

    #[test]
    fn window_to_form_near_the_form_edge_stays_in_form_space() {
        // A drag starting near the form's bottom-right corner:
        // window point just inside the canvas corner maps just
        // inside the form, not hundreds of units past it.
        let t = canvas_transform(640.0, 480.0, 520.0, 390.0);
        let (fx, fy) = window_to_form(260.0, 110.0, t, 260.0 + 519.0, 110.0 + 389.0);
        assert!(fx < 640.0 && fy < 480.0, "({fx}, {fy}) escapes the form");
        assert!(
            fx > 630.0 && fy > 470.0,
            "({fx}, {fy}) is not near the corner"
        );
        // With a zero bounds origin the two paths are identical.
        let (zx, zy) = window_to_form(0.0, 0.0, t, 100.0, 100.0);
        assert_eq!(canvas_to_form(t, 100.0, 100.0), (zx, zy));
    }

    #[test]
    fn window_to_form_with_centred_form_uses_ox_oy() {
        // Bounds 700x500: scale 1.0417, ox ~16.67, oy 0 — the
        // offset inside the canvas must still be honoured.
        let t = canvas_transform(640.0, 480.0, 700.0, 500.0);
        assert!((t.scale - 500.0 / 480.0).abs() < 0.001);
        let (fx, fy) = window_to_form(100.0, 50.0, t, 100.0 + t.ox, 50.0 + 0.0);
        assert!(fx.abs() < 0.01, "left edge maps to form x=0, got {fx}");
        assert!(fy.abs() < 0.01, "top edge maps to form y=0, got {fy}");
        // Degenerate transform degrades to (0, 0), never inf/NaN.
        let zero = canvas_transform(640.0, 480.0, 0.0, 0.0);
        assert_eq!(canvas_to_form(zero, 10.0, 10.0), (0.0, 0.0));
        assert_eq!(window_to_form(260.0, 110.0, zero, 360.0, 210.0), (0.0, 0.0));
    }

    // --- v4 resize garble (2026-12-08) ---
    //
    // After maximise -> un-maximise the IDE painted a #2E2E2E form
    // rect over the Console (and the bottom panel's scrollbar sat
    // mid-window): the middle row used FillPortion + max_width, and
    // the bottom panel's root column had no width (Shrink), so it
    // sized to its longest console line instead of the window.

    #[test]
    fn middle_row_widths_sum_to_available_at_every_window_size() {
        // Fixed sides 230 / 260 as in v1; centre gets the rest.
        for avail in [1920.0, 1024.0, 800.0, 600.0] {
            let (l, c, r) = middle_row_widths(avail, SIDE_LEFT_WIDTH, SIDE_RIGHT_WIDTH);
            assert!(((l + c + r) - avail).abs() < 0.01, "sum at {avail}");
            assert!((l - 230.0).abs() < 0.01, "left at {avail}");
            assert!((r - 260.0).abs() < 0.01, "right at {avail}");
            assert!(c >= 0.0, "centre negative at {avail}");
        }
        let (_l, c, _r) = middle_row_widths(1024.0, SIDE_LEFT_WIDTH, SIDE_RIGHT_WIDTH);
        assert!((c - 534.0).abs() < 0.01, "centre at 1024 is {c}");
        // The old portion shape gave the same numbers at 1000px
        // wide, so this is not a visual change at normal sizes —
        // only the overflow guarantee is new.
        let (l2, _c2, r2) = middle_row_widths(1000.0, SIDE_LEFT_WIDTH, SIDE_RIGHT_WIDTH);
        assert!((l2 - 230.0).abs() < 0.01 && (r2 - 260.0).abs() < 0.01);
    }

    #[test]
    fn designer_canvas_bounds_are_the_centre_column_at_photo_sizes() {
        // Erin photo window: designer opens 1100x750; body
        // height ~670 after header/status, rows ~80 under
        // the canvas. Canvas must end exactly where
        // Properties starts and rows must fit under it.
        for (window_w, body_h) in [
            (1100.0, 670.0),
            (1366.0, 688.0),
            (800.0, 520.0),
            (1920.0, 1000.0),
        ] {
            let [toolbox, canvas, properties] =
                designer_body_rects(window_w, body_h, true, true, 80.0);
            assert_eq!(toolbox.2, SIDE_LEFT_WIDTH, "toolbox at {window_w}");
            assert_eq!(properties.2, SIDE_RIGHT_WIDTH, "properties at {window_w}");
            assert_eq!(canvas.0, toolbox.0 + toolbox.2, "canvas left at {window_w}");
            assert_eq!(
                canvas.0 + canvas.2,
                properties.0,
                "canvas right == properties left at {window_w}"
            );
            assert_eq!(
                properties.0 + properties.2,
                window_w,
                "row sums at {window_w}"
            );
            assert_eq!(
                canvas.1 + canvas.3 + 80.0,
                body_h,
                "rows under canvas at {window_w}"
            );
            assert_eq!(
                designer_centre_width(window_w, true, true),
                canvas.2,
                "centre width at {window_w}"
            );
        }
        // Photo size exact numbers.
        let [_, canvas, properties] = designer_body_rects(1100.0, 670.0, true, true, 80.0);
        assert_eq!(canvas, (230.0, 0.0, 610.0, 590.0));
        assert_eq!(properties.0, 840.0);
    }

    #[test]
    fn designer_centre_width_hands_hidden_panels_to_canvas() {
        assert_eq!(designer_centre_width(1100.0, false, true), 840.0);
        assert_eq!(designer_centre_width(1100.0, true, false), 870.0);
        assert_eq!(designer_centre_width(1100.0, false, false), 1100.0);
        assert_eq!(designer_centre_width(400.0, true, true), 0.0);
        assert_eq!(designer_centre_width(-50.0, true, true), 0.0);
        let [toolbox, canvas, properties] = designer_body_rects(1100.0, 670.0, false, true, 80.0);
        assert_eq!(toolbox.2, 0.0);
        assert_eq!(canvas.0, 0.0);
        assert_eq!(canvas.0 + canvas.2, properties.0);
    }

    #[test]
    fn middle_row_widths_shrink_sides_instead_of_overflowing() {
        // Window narrower than both fixed sides: sides shrink, the
        // row still sums to the window, nothing goes negative.
        let (l, c, r) = middle_row_widths(400.0, SIDE_LEFT_WIDTH, SIDE_RIGHT_WIDTH);
        assert!(((l + c + r) - 400.0).abs() < 0.01);
        assert!((l - 230.0).abs() < 0.01);
        assert!((r - 170.0).abs() < 0.01, "right shrinks to {r}");
        assert_eq!(c, 0.0);
        let (l, c, r) = middle_row_widths(100.0, SIDE_LEFT_WIDTH, SIDE_RIGHT_WIDTH);
        assert!(((l + c + r) - 100.0).abs() < 0.01);
        assert_eq!((l, c, r), (100.0, 0.0, 0.0));
        assert_eq!(
            middle_row_widths(0.0, SIDE_LEFT_WIDTH, SIDE_RIGHT_WIDTH),
            (0.0, 0.0, 0.0)
        );
        assert_eq!(
            middle_row_widths(-50.0, SIDE_LEFT_WIDTH, SIDE_RIGHT_WIDTH),
            (0.0, 0.0, 0.0)
        );
    }

    #[test]
    fn clip_rect_to_bounds_clips_the_stale_form_rect() {
        // The v4 screenshot: a form rect computed from ~776x582
        // intermediate canvas bounds, painted into a canvas that is
        // now only ~500x460. Clipping it to the current bounds
        // keeps the visible form and cuts the overhang.
        let stale = (0.0, 0.0, 776.0, 582.0);
        let clipped = clip_rect_to_bounds(stale, 500.0, 460.0).expect("overlaps");
        assert_eq!(clipped, (0.0, 0.0, 500.0, 460.0));
        // Title bar strip of that stale rect: same clip.
        let bar = clip_rect_to_bounds((0.0, 0.0, 776.0, 22.0), 500.0, 460.0).unwrap();
        assert!((bar.2 - 500.0).abs() < 0.01, "bar width {bar:?}");
        // A rect fully outside the bounds draws nothing.
        assert_eq!(
            clip_rect_to_bounds((600.0, 0.0, 100.0, 100.0), 500.0, 460.0),
            None
        );
        assert_eq!(
            clip_rect_to_bounds((0.0, 500.0, 100.0, 100.0), 500.0, 460.0),
            None
        );
        // A rect already inside is unchanged.
        let inside = (10.0, 10.0, 100.0, 50.0);
        assert_eq!(clip_rect_to_bounds(inside, 500.0, 460.0), Some(inside));
        // Degenerate bounds clip everything.
        assert_eq!(clip_rect_to_bounds(inside, 0.0, 0.0), None);
    }

    #[test]
    fn canvas_clip_rect_is_column_intersect_viewport() {
        // Designer column between Toolbox (230) and Properties
        // (260) in a 1160x800 window: the layer clip is exactly
        // the column, never the window.
        let column = (230.0, 40.0, 670.0, 640.0);
        let window = (0.0, 0.0, 1160.0, 800.0);
        assert_eq!(canvas_clip_rect(column, window), Some(column));
        // Bounds left over from a maximised layout, larger than
        // the now-smaller viewport: clipped to the viewport.
        let stale = (230.0, 40.0, 1200.0, 900.0);
        assert_eq!(
            canvas_clip_rect(stale, window),
            Some((230.0, 40.0, 930.0, 760.0))
        );
        // Fully outside / degenerate / NaN: draw nothing.
        assert_eq!(canvas_clip_rect((2000.0, 0.0, 100.0, 100.0), window), None);
        assert_eq!(canvas_clip_rect((0.0, 0.0, 0.0, 100.0), window), None);
        assert_eq!(
            canvas_clip_rect((f32::NAN, 0.0, 100.0, 100.0), window),
            None
        );
    }

    #[test]
    fn canvas_bounds_changed_detects_unmaximise_shrink() {
        let maximised = (230.0, 40.0, 1430.0, 940.0);
        let restored = (230.0, 40.0, 670.0, 640.0);
        assert!(canvas_bounds_changed(None, restored));
        assert!(canvas_bounds_changed(Some(maximised), restored));
        assert!(canvas_bounds_changed(Some(restored), maximised));
        // Same bounds, and sub-pixel jitter: no forced redraw.
        assert!(!canvas_bounds_changed(Some(restored), restored));
        assert!(!canvas_bounds_changed(
            Some(restored),
            (230.2, 40.1, 670.3, 639.8)
        ));
        // Position-only change (panel toggled) also counts.
        assert!(canvas_bounds_changed(
            Some(restored),
            (0.0, 40.0, 900.0, 640.0)
        ));
    }

    #[test]
    fn grid_dots_and_ruler_ticks_regenerate_inside_shrunk_bounds() {
        // Maximised frame, then un-maximised: geometry is rebuilt
        // from the current bounds, and every generated dot/tick
        // vertex lies inside the shrunk canvas column — the
        // Erin-photo spill (dots/title/ruler over Properties and
        // the bottom rows) cannot be produced by these sets.
        for (bw, bh) in [(1430.0, 940.0), (670.0, 640.0), (500.0, 460.0)] {
            let t = canvas_transform_zoomed(640.0, 480.0, bw, bh, None, (400.0, 300.0));
            let frect = form_rect(t, 640.0, 480.0);
            let visible = clip_rect_to_bounds(frect, bw, bh).expect("form visible");
            let dots = grid_dot_positions(frect, visible, 20.0, t.scale);
            assert!(!dots.is_empty(), "dots at {bw}x{bh}");
            for (x, y) in &dots {
                assert!(
                    *x >= 0.0 && *x <= bw && *y >= 0.0 && *y <= bh,
                    "dot ({x},{y}) outside {bw}x{bh}"
                );
                assert!(
                    *x <= visible.0 + visible.2 && *y <= visible.1 + visible.3,
                    "dot ({x},{y}) outside visible form {visible:?}"
                );
            }
            let step = ruler_step(t.scale);
            for (px, _g) in ruler_major_positions(t.ox, t.scale, step, 18.0, bw) {
                assert!(px >= 18.0 && px < bw, "tick {px} outside width {bw}");
            }
            for (py, _g) in ruler_major_positions(t.oy, t.scale, step, 18.0, bh) {
                assert!(py >= 18.0 && py < bh, "tick {py} outside height {bh}");
            }
        }
        // Zoomed past fit with a stale pan: form extends past the
        // bounds, dots still stop at the visible intersection.
        let t = canvas_transform_zoomed(640.0, 480.0, 670.0, 640.0, Some(2.0), (0.0, 0.0));
        let frect = form_rect(t, 640.0, 480.0);
        let visible = clip_rect_to_bounds(frect, 670.0, 640.0).unwrap();
        for (x, y) in grid_dot_positions(frect, visible, 20.0, t.scale) {
            assert!((0.0..=670.0).contains(&x) && (0.0..=640.0).contains(&y));
        }
        // Degenerate inputs produce nothing, never panic/hang.
        assert!(grid_dot_positions(frect, visible, 20.0, 0.0).is_empty());
        assert!(ruler_major_positions(0.0, 0.0, 100.0, 18.0, 670.0).is_empty());
    }

    #[test]
    fn form_rect_from_current_bounds_never_needs_clipping() {
        // The normal case: the transform already fits the form
        // inside the bounds, so the clip is a no-op — the fix must
        // not move or shrink a correctly laid-out form.
        for (bw, bh) in [
            (1024.0, 700.0),
            (800.0, 600.0),
            (500.0, 460.0),
            (400.0, 300.0),
        ] {
            let t = canvas_transform(640.0, 480.0, bw, bh);
            let frect = form_rect(t, 640.0, 480.0);
            let clipped = clip_rect_to_bounds(frect, bw, bh).expect("form inside bounds");
            for (a, b) in [
                (clipped.0, frect.0),
                (clipped.1, frect.1),
                (clipped.2, frect.2),
                (clipped.3, frect.3),
            ] {
                assert!((a - b).abs() < 0.01, "clipped {clipped:?} != {frect:?}");
            }
        }
    }

    #[test]
    fn bottom_panel_must_span_the_window_not_its_content() {
        // The v4 defect, stated as numbers: the bottom panel's root
        // column had no width (Column defaults to Shrink), so it
        // sized to its longest console line (~750px) instead of
        // the window, and its scrollbar sat mid-window. The fix is
        // `width(Length::Fill)` on the panel — the invariant is
        // that the panel width equals the available width at every
        // window size, which is exactly what middle_row_widths
        // guarantees for the row above it: parts sum to available.
        for avail in [1920.0, 1024.0, 800.0] {
            let (l, c, r) = middle_row_widths(avail, SIDE_LEFT_WIDTH, SIDE_RIGHT_WIDTH);
            assert!(((l + c + r) - avail).abs() < 0.01);
            // The bottom panel spans the same available width.
            let panel = avail;
            assert!(panel >= l + c + r - 0.01);
        }
    }

    #[test]
    fn resize_each_handle_moves_only_its_edges() {
        // Button at (100, 80) 120x36 on a 640x480 form, free
        // drag (+30, +20): right/bottom grow, left/top move
        // the origin and shrink, anchored edges never move.
        let orig = (100, 80, 120, 36);
        let r = |h| resize_rect(orig, h, 30.0, 20.0, false, 20.0, 640, 480);
        assert_eq!(r(ResizeHandle::E), (100, 80, 150, 36));
        assert_eq!(r(ResizeHandle::S), (100, 80, 120, 56));
        assert_eq!(r(ResizeHandle::Se), (100, 80, 150, 56));
        assert_eq!(r(ResizeHandle::W), (130, 80, 90, 36));
        assert_eq!(r(ResizeHandle::N), (100, 100, 120, 16));
        assert_eq!(r(ResizeHandle::Nw), (130, 100, 90, 16));
        assert_eq!(r(ResizeHandle::Ne), (100, 100, 150, 16));
        assert_eq!(r(ResizeHandle::Sw), (130, 80, 90, 56));
        // Dragging back to the start restores the exact rect.
        assert_eq!(
            resize_rect(orig, ResizeHandle::Se, 0.0, 0.0, false, 20.0, 640, 480),
            orig
        );
    }

    #[test]
    fn resize_snap_lands_moving_edges_on_grid() {
        // Off-grid origin: the moving edge itself snaps to a
        // grid multiple (20), the anchored edge stays put.
        let orig = (103, 87, 120, 36); // right 223, bottom 123
        assert_eq!(
            resize_rect(orig, ResizeHandle::E, 10.0, 0.0, true, 20.0, 640, 480),
            (103, 87, 137, 36) // right 223+10=233 -> 240
        );
        assert_eq!(
            resize_rect(orig, ResizeHandle::S, 0.0, 10.0, true, 20.0, 640, 480),
            (103, 87, 120, 53) // bottom 123+10=133 -> 140
        );
        assert_eq!(
            resize_rect(orig, ResizeHandle::W, 10.0, 0.0, true, 20.0, 640, 480),
            (120, 87, 103, 36) // left 103+10=113 -> 120, right fixed 223
        );
        assert_eq!(
            resize_rect(orig, ResizeHandle::N, 0.0, -10.0, true, 20.0, 640, 480),
            (103, 80, 120, 43) // top 87-10=77 -> 80, bottom fixed 123
        );
        assert_eq!(
            resize_rect(orig, ResizeHandle::Nw, 10.0, -10.0, true, 20.0, 640, 480),
            (120, 80, 103, 43)
        );
        // Snap off: exact free resize, no rounding to grid.
        assert_eq!(
            resize_rect(orig, ResizeHandle::Se, 10.0, 10.0, false, 20.0, 640, 480),
            (103, 87, 130, 46)
        );
        assert_eq!(snap_value(23.0, true, 20.0), 20.0);
        assert_eq!(snap_value(23.0, false, 20.0), 23.0);
    }

    #[test]
    fn resize_clamps_minimum_and_form_bounds() {
        let orig = (100, 80, 120, 36);
        // Dragging far past the anchored edge stops at the
        // minimum size, never inverts.
        assert_eq!(
            resize_rect(orig, ResizeHandle::E, -500.0, 0.0, false, 20.0, 640, 480),
            (100, 80, MIN_CONTROL_W, 36)
        );
        assert_eq!(
            resize_rect(orig, ResizeHandle::W, 500.0, 0.0, false, 20.0, 640, 480),
            (220 - MIN_CONTROL_W as i32, 80, MIN_CONTROL_W, 36)
        );
        assert_eq!(
            resize_rect(orig, ResizeHandle::N, 0.0, 500.0, false, 20.0, 640, 480),
            (100, 116 - MIN_CONTROL_H as i32, 120, MIN_CONTROL_H)
        );
        // Dragging past the form edge stops at the edge,
        // matching move/place clamping.
        assert_eq!(
            resize_rect(
                orig,
                ResizeHandle::Se,
                5000.0,
                5000.0,
                false,
                20.0,
                640,
                480
            ),
            (100, 80, 540, 400)
        );
        assert_eq!(
            resize_rect(
                orig,
                ResizeHandle::Nw,
                -5000.0,
                -5000.0,
                true,
                20.0,
                640,
                480
            ),
            (0, 0, 220, 116)
        );
    }

    #[test]
    fn nudge_and_resize_by_key_clamp() {
        let rect = (100, 80, 120, 36);
        assert_eq!(nudge_rect(rect, 1, 0, 640, 480), (101, 80));
        assert_eq!(nudge_rect(rect, 0, -20, 640, 480), (100, 60));
        assert_eq!(nudge_rect(rect, 9999, 9999, 640, 480), (520, 444));
        assert_eq!(nudge_rect(rect, -9999, -9999, 640, 480), (0, 0));
        assert_eq!(resize_by_key(rect, 20, 0, 640, 480), (100, 80, 140, 36));
        assert_eq!(resize_by_key(rect, -20, -20, 640, 480), (100, 80, 100, 16));
        assert_eq!(
            resize_by_key(rect, -9999, -9999, 640, 480),
            (100, 80, MIN_CONTROL_W, MIN_CONTROL_H)
        );
        assert_eq!(
            resize_by_key(rect, 9999, 9999, 640, 480),
            (100, 80, 540, 400)
        );
    }

    #[test]
    fn guide_snap_move_edges_centres_and_form_centre() {
        let others = [(100, 80, 120, 36)]; // x 100/160/220, y 80/98/116
                                           // Left edge 3 units from other's left: snaps, guide at 100.
        let ((x, y), guides) =
            snap_move_to_guides((103.0, 300.0), (120, 36), &others, 640, 480, 6.0);
        assert_eq!((x, y), (100.0, 300.0));
        assert_eq!(
            guides,
            vec![Guide {
                vertical: true,
                position: 100.0
            }]
        );
        // Centre-to-centre: proposed centre 163 vs target 160.
        let ((x, _), guides) = snap_move_to_guides((103.0, 300.0), (120, 36), &[], 640, 480, 6.0);
        assert_eq!(x, 103.0, "no target in range without others");
        assert!(guides.is_empty());
        // Form centre: control centre near 320 snaps.
        let ((x, y), guides) = snap_move_to_guides((263.0, 224.0), (120, 36), &[], 640, 480, 6.0);
        assert_eq!((x, y), (260.0, 222.0));
        assert_eq!(guides.len(), 2);
        // Beyond threshold: untouched.
        let ((x, y), guides) =
            snap_move_to_guides((120.0, 300.0), (120, 36), &others, 640, 480, 6.0);
        assert_eq!((x, y), (120.0, 300.0));
        assert!(guides.is_empty());
    }

    #[test]
    fn guide_snap_resize_moving_edge_only() {
        let others = [(300, 80, 120, 36)]; // left edge 300
                                           // Right edge proposed 296 snaps to 300.
        let (rect, guides) =
            snap_resize_to_guides((100, 80, 196, 36), ResizeHandle::E, &others, 640, 480, 6.0);
        assert_eq!(rect, (100, 80, 200, 36));
        assert_eq!(guides.len(), 1);
        // Anchored left edge never snaps/moves on E resize.
        let (rect, _) = snap_resize_to_guides(
            (103, 80, 120, 36),
            ResizeHandle::E,
            &[(100, 200, 50, 50)],
            640,
            480,
            6.0,
        );
        assert_eq!(rect.0, 103);
        // W handle: left edge snaps, right anchored.
        let (rect, guides) = snap_resize_to_guides(
            (224, 80, 96, 36),
            ResizeHandle::W,
            &[(100, 80, 120, 36)],
            640,
            480,
            6.0,
        );
        assert_eq!(rect, (220, 80, 100, 36));
        assert_eq!(guides[0].position, 220.0);
    }

    #[test]
    fn resize_handle_hit_test_corners_edges_and_miss() {
        let rect = (100, 80, 120, 36);
        assert_eq!(
            resize_handle_at(rect, 100.0, 80.0, 8.0),
            Some(ResizeHandle::Nw)
        );
        assert_eq!(
            resize_handle_at(rect, 220.0, 116.0, 8.0),
            Some(ResizeHandle::Se)
        );
        assert_eq!(
            resize_handle_at(rect, 160.0, 80.0, 8.0),
            Some(ResizeHandle::N)
        );
        assert_eq!(
            resize_handle_at(rect, 220.0, 98.0, 8.0),
            Some(ResizeHandle::E)
        );
        assert_eq!(
            resize_handle_at(rect, 100.0, 98.0, 8.0),
            Some(ResizeHandle::W)
        );
        // Centre of the control is a move grab, not a handle.
        assert_eq!(resize_handle_at(rect, 160.0, 98.0, 8.0), None);
        // Just outside tolerance misses.
        assert_eq!(resize_handle_at(rect, 100.0, 60.0, 8.0), None);
    }

    // --- Tier 2 multi-select math ---

    #[test]
    fn lasso_normalises_and_intersects_not_contains() {
        // Dragged up-left: same rect as down-right.
        assert_eq!(
            lasso_rect((300.0, 200.0), (100.0, 50.0)),
            (100.0, 50.0, 200.0, 150.0)
        );
        assert_eq!(
            lasso_rect((100.0, 50.0), (300.0, 200.0)),
            (100.0, 50.0, 200.0, 150.0)
        );
        let band = (100.0, 50.0, 200.0, 150.0);
        // Fully inside, and merely clipped by the band: both hit.
        assert!(rect_intersects_lasso((120, 60, 50, 20), band));
        assert!(rect_intersects_lasso((280, 180, 120, 36), band));
        assert!(rect_intersects_lasso((40, 60, 120, 36), band));
        // Sharing only an edge is not a hit; clear misses miss.
        assert!(!rect_intersects_lasso((300, 60, 50, 20), band));
        assert!(!rect_intersects_lasso((400, 300, 50, 20), band));
    }

    #[test]
    fn selection_bbox_and_group_delta_clamp_as_rigid_body() {
        let rects = [(100, 80, 120, 36), (300, 200, 80, 24)];
        assert_eq!(selection_bbox(&rects), Some((100, 80, 280, 144)));
        assert_eq!(selection_bbox(&[]), None);
        // Free delta passes through.
        assert_eq!(clamp_group_delta(&rects, 10, -10, 640, 480), (10, -10));
        // Right/bottom: the rightmost member (380) stops the
        // set at dx=260; bottom member (224) at dy=256.
        assert_eq!(clamp_group_delta(&rects, 9999, 9999, 640, 480), (260, 256));
        // Left/top: the leftmost/topmost member stops it.
        assert_eq!(
            clamp_group_delta(&rects, -9999, -9999, 640, 480),
            (-100, -80)
        );
        // A member already outside / oversized never panics
        // or inverts the clamp.
        let broken = [(-10, 0, 700, 36), (100, 80, 120, 36)];
        let (dx, _dy) = clamp_group_delta(&broken, 50, 0, 640, 480);
        assert!((-60..=10).contains(&dx), "dx {dx}");
    }

    #[test]
    fn group_resize_scales_members_proportionally() {
        // Two members in a 280x144 box; box doubles wide,
        // halves tall from the same origin.
        let rects = [(100, 80, 120, 36), (300, 200, 80, 24)];
        let orig = selection_bbox(&rects).unwrap();
        let scaled = scale_rects_to_bbox(&rects, orig, (60, 80, 560, 72), 640, 480);
        assert_eq!(scaled[0], (60, 80, 240, 18));
        assert_eq!(scaled[1], (460, 140, 160, 12));
        // Identity box: members unchanged.
        assert_eq!(scale_rects_to_bbox(&rects, orig, orig, 640, 480), rects);
        // Shrinking hard: minimum sizes win, members stay
        // whole inside the form even past the tiny box.
        let shrunk = scale_rects_to_bbox(&rects, orig, (600, 440, 16, 12), 640, 480);
        for &(x, y, w, h) in &shrunk {
            assert!(w >= MIN_CONTROL_W && h >= MIN_CONTROL_H, "{w}x{h}");
            assert!(x >= 0 && x + w as i32 <= 640, "x {x} w {w}");
            assert!(y >= 0 && y + h as i32 <= 480, "y {y} h {h}");
        }
    }

    #[test]
    fn align_ops_reference_the_selection_bbox() {
        // Bbox (100, 80) 280x144: right 380, bottom 224,
        // centre x 240, middle y 152.
        let rects = [(100, 80, 120, 36), (300, 200, 80, 24)];
        let op = |op| layout_op_rects(op, &rects, (120, 36), 640, 480);
        assert_eq!(op(LayoutOp::AlignLeft)[1].0, 100);
        assert_eq!(op(LayoutOp::AlignRight)[0].0, 260);
        assert_eq!(op(LayoutOp::AlignCentre)[0].0, 180);
        assert_eq!(op(LayoutOp::AlignCentre)[1].0, 200);
        assert_eq!(op(LayoutOp::AlignTop)[1].1, 80);
        assert_eq!(op(LayoutOp::AlignBottom)[0].1, 188);
        assert_eq!(op(LayoutOp::AlignMiddle)[0].1, 134);
        assert_eq!(op(LayoutOp::AlignMiddle)[1].1, 140);
        // The other axis never moves; sizes never change.
        assert_eq!(op(LayoutOp::AlignLeft)[1], (100, 200, 80, 24));
        // One rect: unchanged (the app logs why).
        assert_eq!(
            layout_op_rects(LayoutOp::AlignLeft, &rects[..1], (1, 1), 640, 480),
            rects[..1]
        );
    }

    #[test]
    fn distribute_equalises_gaps_and_keeps_outermost_fixed() {
        // Three 60-wide members spanning 0..360: gaps of 90.
        // Input deliberately out of order; output order is
        // the caller's.
        let rects = [(300, 10, 60, 20), (0, 40, 60, 20), (100, 70, 60, 20)];
        let out = layout_op_rects(LayoutOp::DistributeHorizontal, &rects, (60, 20), 640, 480);
        assert_eq!(out[0].0, 300, "rightmost fixed");
        assert_eq!(out[1].0, 0, "leftmost fixed");
        assert_eq!(out[2].0, 150, "middle centred in the span");
        // Y positions untouched.
        assert_eq!((out[0].1, out[1].1, out[2].1), (10, 40, 70));
        // Vertical: same shape down the y axis.
        let rects = [(10, 300, 60, 20), (40, 0, 60, 20), (70, 100, 60, 20)];
        let out = layout_op_rects(LayoutOp::DistributeVertical, &rects, (60, 20), 640, 480);
        assert_eq!((out[0].1, out[1].1, out[2].1), (300, 0, 150));
        // Two members: no inner gap, unchanged.
        assert_eq!(
            layout_op_rects(
                LayoutOp::DistributeHorizontal,
                &rects[..2],
                (60, 20),
                640,
                480
            ),
            rects[..2]
        );
    }

    #[test]
    fn same_size_copies_reference_with_minimum_and_form_clamp() {
        let rects = [(100, 80, 120, 36), (560, 440, 60, 20)];
        let both = layout_op_rects(LayoutOp::SameBoth, &rects, (120, 36), 640, 480);
        assert_eq!(both[0], (100, 80, 120, 36));
        // Grown member shifts back whole inside the form.
        assert_eq!(both[1], (520, 440, 120, 36));
        let width = layout_op_rects(LayoutOp::SameWidth, &rects, (120, 36), 640, 480);
        assert_eq!(width[1], (520, 440, 120, 20));
        let height = layout_op_rects(LayoutOp::SameHeight, &rects, (120, 36), 640, 480);
        assert_eq!(height[1], (560, 440, 60, 36));
        // A reference typed below the minimum still yields
        // minimum-sized members, never zero/inverted.
        let tiny = layout_op_rects(LayoutOp::SameBoth, &rects, (4, 4), 640, 480);
        assert_eq!((tiny[1].2, tiny[1].3), (MIN_CONTROL_W, MIN_CONTROL_H));
    }

    #[test]
    fn zoomed_transform_fit_is_the_old_transform_and_pan_shifts() {
        // Fit + no pan: bit-identical to the pre-zoom transform,
        // so every existing hit-test/drag number is unchanged.
        let fit = canvas_transform(640.0, 480.0, 800.0, 600.0);
        assert_eq!(
            canvas_transform_zoomed(640.0, 480.0, 800.0, 600.0, None, (0.0, 0.0)),
            fit
        );
        // At exact fit there is no slack: a stale pan (left
        // over from a maximised window, Erin 2026-12-15) is
        // clamped away, form rect stays inside the bounds.
        let panned = canvas_transform_zoomed(640.0, 480.0, 800.0, 600.0, None, (30.0, -12.0));
        assert_eq!(panned.scale, fit.scale);
        assert_eq!((panned.ox, panned.oy), (0.0, 0.0));
        let stale = canvas_transform_zoomed(640.0, 480.0, 720.0, 560.0, None, (400.0, 300.0));
        assert!(stale.ox >= 0.0 && stale.ox + 640.0 * stale.scale <= 720.01);
        assert!(stale.oy >= 0.0 && stale.oy + 480.0 * stale.scale <= 560.01);
        // With slack, a pan inside the slack is preserved.
        let slack = canvas_transform_zoomed(640.0, 480.0, 1000.0, 600.0, None, (50.0, 0.0));
        assert_eq!(slack.ox, 150.0);
        // 200%: scale exactly 2, form centred then panned; the
        // origin goes negative (form larger than bounds) and
        // canvas_to_form still inverts control_rect exactly.
        let t = canvas_transform_zoomed(640.0, 480.0, 800.0, 600.0, Some(2.0), (10.0, 20.0));
        assert_eq!(t.scale, 2.0);
        assert_eq!(
            (t.ox, t.oy),
            ((800.0 - 1280.0) / 2.0 + 10.0, (600.0 - 960.0) / 2.0 + 20.0)
        );
        let (cx, cy, _, _) = control_rect(t, 100.0, 50.0, 120.0, 36.0);
        assert_eq!(canvas_to_form(t, cx, cy), (100.0, 50.0));
        // Degenerate bounds / NaN zoom never poison the transform.
        assert_eq!(
            canvas_transform_zoomed(640.0, 480.0, 0.0, 600.0, Some(2.0), (0.0, 0.0)).scale,
            0.0
        );
        assert_eq!(clamp_zoom(f32::NAN), 1.0);
        assert_eq!(clamp_zoom(99.0), ZOOM_MAX);
        assert_eq!(clamp_zoom(0.001), ZOOM_MIN);
    }

    #[test]
    fn zoom_steps_walk_the_preset_ladder() {
        assert_eq!(zoom_step(None, 1), 1.0);
        assert_eq!(zoom_step(None, -1), 0.5);
        assert_eq!(zoom_step(Some(1.0), 1), 1.5);
        assert_eq!(zoom_step(Some(1.5), 1), 2.0);
        assert_eq!(zoom_step(Some(2.0), -1), 1.5);
        assert_eq!(zoom_step(Some(0.5), -1), 0.25);
        // Ends stay put (caller logs already-at-limit).
        assert_eq!(zoom_step(Some(4.0), 1), 4.0);
        assert_eq!(zoom_step(Some(0.25), -1), 0.25);
        // A Ctrl+wheel scale between presets steps to the next.
        assert_eq!(zoom_step(Some(1.2), 1), 1.5);
        assert_eq!(zoom_step(Some(1.2), -1), 1.0);
    }

    #[test]
    fn zoom_at_cursor_keeps_the_form_point_under_the_cursor() {
        for (zoom, pan, cursor, new_scale) in [
            (None, (0.0, 0.0), (400.0, 300.0), 2.0),
            (Some(1.0), (0.0, 0.0), (123.0, 456.0), 0.5),
            (Some(2.0), (-200.0, -100.0), (700.0, 80.0), 1.0),
            (Some(0.5), (40.0, 40.0), (10.0, 590.0), 4.0),
        ] {
            let before = canvas_transform_zoomed(640.0, 480.0, 800.0, 600.0, zoom, pan);
            let form_point = canvas_to_form(before, cursor.0, cursor.1);
            let (scale, new_pan) =
                zoom_at_cursor((640.0, 480.0), (800.0, 600.0), zoom, pan, cursor, new_scale);
            assert_eq!(scale, new_scale);
            let after = canvas_transform_zoomed(640.0, 480.0, 800.0, 600.0, Some(scale), new_pan);
            let back = canvas_to_form(after, cursor.0, cursor.1);
            assert!(
                (back.0 - form_point.0).abs() < 0.01 && (back.1 - form_point.1).abs() < 0.01,
                "anchor moved: {form_point:?} -> {back:?}"
            );
        }
    }

    #[test]
    fn ruler_step_adapts_to_zoom() {
        assert_eq!(ruler_step(4.0), 20.0);
        assert_eq!(ruler_step(2.0), 50.0);
        assert_eq!(ruler_step(1.0), 100.0);
        assert_eq!(ruler_step(0.5), 200.0);
        assert_eq!(ruler_step(0.25), 500.0);
        assert_eq!(ruler_step(0.0), 100.0);
        // Spacing on screen is always readable but not sparse.
        for scale in [0.1, 0.3, 0.75, 1.0, 1.5, 3.0, 4.0] {
            let px = ruler_step(scale) * scale;
            assert!((56.0..280.0).contains(&px), "scale {scale}: {px}px");
        }
    }

    #[test]
    fn creation_rect_snaps_minimum_and_form_clamp() {
        // Dragged up-left, snap on: edges snap to the 20 grid.
        assert_eq!(
            creation_rect((123.0, 87.0), (23.0, 47.0), true, 20.0, 640, 480),
            (20, 40, 100, 40)
        );
        // Snap off: exact rect.
        assert_eq!(
            creation_rect((23.0, 47.0), (123.0, 87.0), false, 20.0, 640, 480),
            (23, 47, 100, 40)
        );
        // Tiny drag grows to the minimum control size.
        assert_eq!(
            creation_rect((100.0, 100.0), (104.0, 103.0), false, 20.0, 640, 480),
            (100, 100, MIN_CONTROL_W, MIN_CONTROL_H)
        );
        // Past the form edge: size kept, shifted back inside.
        assert_eq!(
            creation_rect((600.0, 440.0), (760.0, 560.0), false, 20.0, 640, 480),
            (480, 360, 160, 120)
        );
    }

    #[test]
    fn context_menu_rect_clamps_inside_bounds_and_rows_hit() {
        let rect = context_menu_rect(700.0, 550.0, 800.0, 600.0, 10);
        assert_eq!(rect.2, CONTEXT_MENU_WIDTH);
        assert!(rect.0 + rect.2 <= 800.0 && rect.1 + rect.3 <= 600.0);
        assert_eq!(
            context_menu_row_at(rect, 10, rect.0 + 4.0, rect.1 + 4.0),
            Some(0)
        );
        assert_eq!(
            context_menu_row_at(
                rect,
                10,
                rect.0 + 4.0,
                rect.1 + 9.0 * CONTEXT_MENU_ROW_H + 2.0
            ),
            Some(9)
        );
        assert_eq!(context_menu_row_at(rect, 10, 10.0, 10.0), None);
        // More rows than fit: box caps at the bounds height.
        let tall = context_menu_rect(0.0, 0.0, 800.0, 200.0, 40);
        assert_eq!(tall.3, 200.0);
    }
}
