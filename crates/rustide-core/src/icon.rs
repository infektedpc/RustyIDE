//! Icon editor model (backlog round 9): a square RGBA pixel
//! canvas with drawing tools, PNG open/save, the standard-size
//! export set the package builder picks up, and the AI image
//! generation hookup Joel asked for ("can we hook it to an
//! ai").
//!
//! The AI leg is an OpenAI-compatible images endpoint
//! (`POST {base_url}/images/generations`) with Joel's own API
//! key from the IDE settings file. A local image model is not
//! possible on his 2014 Haswell box, so generation is API-only
//! and the UI says so. No key configured = a plain refusal
//! naming what is missing, never a fake Generate button.
//!
//! Raster only: SVG editing is not this round.

use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

use crate::settings::{settings_path, Settings};

/// One pixel, red/green/blue/alpha.
pub type Rgba = [u8; 4];

/// Fully transparent — the eraser colour and the canvas
/// background a new icon starts from.
pub const TRANSPARENT: Rgba = [0, 0, 0, 0];

/// The standard icon sizes the export set writes, smallest
/// first. 256 is the size the package builder installs into
/// `hicolor/256x256/apps/`.
pub const ICON_SIZES: [u32; 6] = [16, 32, 48, 64, 128, 256];

/// Largest master canvas the editor will hold. Opening a
/// bigger PNG scales it down to this; AI results (usually
/// 1024x1024) are resized to the master size by the caller.
pub const MAX_ICON_SIZE: u32 = 1024;

/// A square RGBA image: the icon canvas. Coordinates are
/// pixels, origin top-left. Every mutator is bounds-checked —
/// drawing partly off-canvas clips, never panics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IconImage {
    size: u32,
    pixels: Vec<Rgba>,
}

impl IconImage {
    /// A fully transparent `size`x`size` canvas. `size` is
    /// clamped to 1..=[`MAX_ICON_SIZE`].
    pub fn new(size: u32) -> Self {
        let size = size.clamp(1, MAX_ICON_SIZE);
        Self {
            size,
            pixels: vec![TRANSPARENT; (size * size) as usize],
        }
    }

    pub fn size(&self) -> u32 {
        self.size
    }

    pub fn pixels(&self) -> &[Rgba] {
        &self.pixels
    }

    /// Pixel at (x, y), or `None` off-canvas.
    pub fn get(&self, x: i32, y: i32) -> Option<Rgba> {
        if x < 0 || y < 0 || x >= self.size as i32 || y >= self.size as i32 {
            return None;
        }
        Some(self.pixels[(y as u32 * self.size + x as u32) as usize])
    }

    /// Set one pixel; off-canvas writes are ignored.
    pub fn set(&mut self, x: i32, y: i32, colour: Rgba) {
        if x < 0 || y < 0 || x >= self.size as i32 || y >= self.size as i32 {
            return;
        }
        let idx = (y as u32 * self.size + x as u32) as usize;
        self.pixels[idx] = colour;
    }

    /// Bresenham line, inclusive of both ends.
    pub fn draw_line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, colour: Rgba) {
        let dx = (x1 - x0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let dy = -(y1 - y0).abs();
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        let (mut x, mut y) = (x0, y0);
        loop {
            self.set(x, y, colour);
            if x == x1 && y == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
        }
    }

    /// Rectangle between two corners (either order), outline
    /// or filled.
    pub fn draw_rect(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, colour: Rgba, filled: bool) {
        let (xa, xb) = (x0.min(x1), x0.max(x1));
        let (ya, yb) = (y0.min(y1), y0.max(y1));
        for y in ya..=yb {
            for x in xa..=xb {
                if filled || x == xa || x == xb || y == ya || y == yb {
                    self.set(x, y, colour);
                }
            }
        }
    }

    /// Ellipse inscribed in the box between two corners
    /// (either order), outline or filled. The outline is the
    /// edge of the filled shape, so it never has gaps.
    pub fn draw_ellipse(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, colour: Rgba, filled: bool) {
        let (xa, xb) = (x0.min(x1), x0.max(x1));
        let (ya, yb) = (y0.min(y1), y0.max(y1));
        // Pixel-centre geometry: the box covers [xa, xb+1), so
        // an even-sized box still touches its top/bottom rows.
        let cx = (xa + xb + 1) as f64 / 2.0;
        let cy = (ya + yb + 1) as f64 / 2.0;
        let rx = ((xb - xa + 1) as f64 / 2.0).max(0.5);
        let ry = ((yb - ya + 1) as f64 / 2.0).max(0.5);
        let inside = |x: i32, y: i32| {
            let nx = (x as f64 + 0.5 - cx) / rx;
            let ny = (y as f64 + 0.5 - cy) / ry;
            nx * nx + ny * ny <= 1.0
        };
        for y in ya..=yb {
            for x in xa..=xb {
                if !inside(x, y) {
                    continue;
                }
                if filled
                    || !inside(x - 1, y)
                    || !inside(x + 1, y)
                    || !inside(x, y - 1)
                    || !inside(x, y + 1)
                {
                    self.set(x, y, colour);
                }
            }
        }
    }

    /// Flood fill the exact-colour region containing (x, y).
    /// Filling a region with its own colour is a no-op.
    pub fn flood_fill(&mut self, x: i32, y: i32, colour: Rgba) {
        let Some(target) = self.get(x, y) else {
            return;
        };
        if target == colour {
            return;
        }
        let mut stack = vec![(x, y)];
        while let Some((px, py)) = stack.pop() {
            if self.get(px, py) != Some(target) {
                continue;
            }
            self.set(px, py, colour);
            stack.push((px - 1, py));
            stack.push((px + 1, py));
            stack.push((px, py - 1));
            stack.push((px, py + 1));
        }
    }

    /// Resize to `size`x`size`. Shrinking is an area-weighted
    /// box average over premultiplied alpha (so a half-opaque
    /// edge does not bleed black); growing is nearest
    /// neighbour (pixel art stays crisp).
    pub fn resized(&self, size: u32) -> IconImage {
        let size = size.clamp(1, MAX_ICON_SIZE);
        if size == self.size {
            return self.clone();
        }
        let mut out = IconImage::new(size);
        if size > self.size {
            for y in 0..size as i32 {
                for x in 0..size as i32 {
                    let sx = x * self.size as i32 / size as i32;
                    let sy = y * self.size as i32 / size as i32;
                    if let Some(c) = self.get(sx, sy) {
                        out.set(x, y, c);
                    }
                }
            }
            return out;
        }
        let scale = self.size as f64 / size as f64;
        for oy in 0..size {
            for ox in 0..size {
                let x_start = ox as f64 * scale;
                let x_end = x_start + scale;
                let y_start = oy as f64 * scale;
                let y_end = y_start + scale;
                let (mut r, mut g, mut b, mut a, mut total) = (0.0, 0.0, 0.0, 0.0, 0.0);
                let mut sy = y_start.floor() as i32;
                while (sy as f64) < y_end {
                    let wy = ((sy as f64 + 1.0).min(y_end) - (sy as f64).max(y_start)).max(0.0);
                    let mut sx = x_start.floor() as i32;
                    while (sx as f64) < x_end {
                        let wx = ((sx as f64 + 1.0).min(x_end) - (sx as f64).max(x_start)).max(0.0);
                        if let Some(c) = self.get(sx, sy) {
                            let w = wx * wy;
                            let alpha = c[3] as f64 / 255.0;
                            r += c[0] as f64 * alpha * w;
                            g += c[1] as f64 * alpha * w;
                            b += c[2] as f64 * alpha * w;
                            a += c[3] as f64 * w;
                            total += w;
                        }
                        sx += 1;
                    }
                    sy += 1;
                }
                if total > 0.0 && a > 0.0 {
                    let alpha = a / total;
                    let un = |v: f64| ((v / total) / (alpha / 255.0)).round().clamp(0.0, 255.0);
                    out.set(
                        ox as i32,
                        oy as i32,
                        [un(r) as u8, un(g) as u8, un(b) as u8, alpha.round() as u8],
                    );
                }
            }
        }
        out
    }

    /// Encode as PNG bytes.
    pub fn to_png_bytes(&self) -> Result<Vec<u8>, String> {
        let mut raw = Vec::with_capacity(self.pixels.len() * 4);
        for p in &self.pixels {
            raw.extend_from_slice(p);
        }
        let buffer = image::RgbaImage::from_raw(self.size, self.size, raw)
            .ok_or_else(|| "icon buffer size mismatch".to_string())?;
        let mut bytes = Cursor::new(Vec::new());
        buffer
            .write_to(&mut bytes, image::ImageFormat::Png)
            .map_err(|e| format!("PNG encode failed: {e}"))?;
        Ok(bytes.into_inner())
    }

    /// Decode PNG bytes. A square image keeps its size (capped
    /// at [`MAX_ICON_SIZE`]); a non-square image is resized to
    /// 256x256 — an icon is square, and stretching beats
    /// refusing. Anything that is not a PNG is refused plainly.
    pub fn from_png_bytes(bytes: &[u8]) -> Result<IconImage, String> {
        let decoded = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
            .map_err(|e| format!("not a readable PNG: {e}"))?;
        let rgba = decoded.to_rgba8();
        let (w, h) = (rgba.width(), rgba.height());
        let mut pixels = Vec::with_capacity((w * h) as usize);
        for p in rgba.pixels() {
            pixels.push(p.0);
        }
        if w == h {
            let image = IconImage { size: w, pixels };
            if w > MAX_ICON_SIZE {
                return Ok(image.resized(MAX_ICON_SIZE));
            }
            return Ok(image);
        }
        // Non-square: build a rectangular holder via resize on
        // a square canvas is wrong, so scale through the image
        // crate to 256x256 first.
        let scaled =
            image::imageops::resize(&rgba, 256, 256, image::imageops::FilterType::Triangle);
        let mut pixels = Vec::with_capacity(256 * 256);
        for p in scaled.pixels() {
            pixels.push(p.0);
        }
        Ok(IconImage { size: 256, pixels })
    }

    /// Save as a PNG file, creating parent directories.
    pub fn save_png(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
            }
        }
        let bytes = self.to_png_bytes()?;
        fs::write(path, bytes).map_err(|e| format!("cannot write {}: {e}", path.display()))
    }

    /// Load a PNG file (see [`Self::from_png_bytes`] for the
    /// square/size rules).
    pub fn load_png(path: &Path) -> Result<IconImage, String> {
        let bytes = fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        Self::from_png_bytes(&bytes).map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// Write the standard icon set into a project: `assets/icon.png`
/// at 256 (exactly where the package builder's `find_icon`
/// looks first among the `icon` stems, so Package installs it
/// into `hicolor/256x256/apps/`), plus `assets/icons/icon-{n}.png`
/// for every size in [`ICON_SIZES`]. Returns the written paths
/// in write order.
pub fn export_icon_set(image: &IconImage, project_dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut written = Vec::new();
    let main = project_dir.join("assets").join("icon.png");
    image.resized(256).save_png(&main)?;
    written.push(main);
    for size in ICON_SIZES {
        let path = project_dir
            .join("assets")
            .join("icons")
            .join(format!("icon-{size}.png"));
        image.resized(size).save_png(&path)?;
        written.push(path);
    }
    Ok(written)
}

// --- AI generation request/response ----------------------------------

/// One generation request, ready to send: URL, the
/// `Authorization` header value, and the JSON body. Split out
/// from the transport so the shape is unit-testable without a
/// network or a key.
pub struct GenerationRequest {
    pub url: String,
    pub authorization: String,
    pub body: String,
}

/// Build the OpenAI-compatible images request. Refuses plainly
/// when unconfigured or the prompt is empty — the caller shows
/// the refusal instead of sending anything. No
/// `response_format` is sent: `gpt-image-1` rejects it and
/// always returns base64, while other models/providers return
/// a URL — [`parse_generation_response`] handles both.
pub fn generation_request(settings: &Settings, prompt: &str) -> Result<GenerationRequest, String> {
    if let Some(missing) = settings.missing() {
        return Err(format!(
            "AI generation is not set up: {missing}. Add it in Settings (the gear \
             button, bottom of the icon rail; stored in {}, never in the project).",
            settings_path().display()
        ));
    }
    let prompt = prompt.trim();
    if prompt.is_empty() {
        return Err("Type a prompt first — what should the icon look like?".to_string());
    }
    let base = settings.base_url.trim().trim_end_matches('/');
    let body = serde_json::json!({
        "model": settings.model.trim(),
        "prompt": prompt,
        "n": 1,
        "size": "1024x1024",
    })
    .to_string();
    Ok(GenerationRequest {
        url: format!("{base}/images/generations"),
        authorization: format!("Bearer {}", settings.api_key.trim()),
        body,
    })
}

/// What a generation response carried: PNG bytes directly
/// (base64 `b64_json`), or a URL to download them from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GeneratedImage {
    Png(Vec<u8>),
    Url(String),
}

/// Parse an OpenAI-compatible images response. Provider errors
/// (`{"error": {"message": …}}`) surface the provider's own
/// message; anything unrecognisable is refused plainly.
pub fn parse_generation_response(body: &str) -> Result<GeneratedImage, String> {
    let value: serde_json::Value = serde_json::from_str(body)
        .map_err(|_| "the provider replied with something that is not JSON".to_string())?;
    if let Some(error) = value.get("error") {
        let message = error
            .get("message")
            .and_then(|m| m.as_str())
            .unwrap_or("unknown provider error");
        return Err(format!("the provider refused: {message}"));
    }
    let first = value
        .get("data")
        .and_then(|d| d.as_array())
        .and_then(|d| d.first())
        .ok_or_else(|| "the provider reply has no image in it (no data[0])".to_string())?;
    if let Some(b64) = first.get("b64_json").and_then(|v| v.as_str()) {
        use base64::Engine;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .map_err(|_| "the provider's base64 image does not decode".to_string())?;
        return Ok(GeneratedImage::Png(bytes));
    }
    if let Some(url) = first.get("url").and_then(|v| v.as_str()) {
        return Ok(GeneratedImage::Url(url.to_string()));
    }
    Err("the provider reply has neither b64_json nor url in data[0]".to_string())
}

/// Generate an icon image via the configured provider and
/// resize it to `master_size` for the canvas. Blocking — the
/// app runs this on a worker thread. The API key travels only
/// in the `Authorization` header to the configured base URL;
/// the image download (URL form) deliberately sends no key to
/// what may be a different host.
pub fn generate_icon(
    settings: &Settings,
    prompt: &str,
    master_size: u32,
) -> Result<IconImage, String> {
    let request = generation_request(settings, prompt)?;
    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(180))
        .build();
    let response = agent
        .post(&request.url)
        .set("Authorization", &request.authorization)
        .set("Content-Type", "application/json")
        .send_string(&request.body);
    let body = match response {
        Ok(resp) => resp
            .into_string()
            .map_err(|e| format!("cannot read the provider reply: {e}"))?,
        Err(ureq::Error::Status(code, resp)) => {
            let text = resp.into_string().unwrap_or_default();
            // Prefer the provider's own error message when the
            // body carries one.
            return Err(match parse_generation_response(&text) {
                Err(msg) => format!("{msg} (HTTP {code})"),
                Ok(_) => format!("the provider answered HTTP {code}"),
            });
        }
        Err(ureq::Error::Transport(t)) => {
            return Err(format!(
                "cannot reach {} ({t}) — check the base URL and the network",
                request.url
            ));
        }
    };
    let png = match parse_generation_response(&body)? {
        GeneratedImage::Png(bytes) => bytes,
        GeneratedImage::Url(url) => {
            let resp = agent
                .get(&url)
                .call()
                .map_err(|e| format!("cannot download the generated image: {e}"))?;
            let mut bytes = Vec::new();
            resp.into_reader()
                .take(32 * 1024 * 1024)
                .read_to_end(&mut bytes)
                .map_err(|e| format!("cannot download the generated image: {e}"))?;
            bytes
        }
    };
    let image = IconImage::from_png_bytes(&png)
        .map_err(|e| format!("the provider's image is unusable: {e}"))?;
    Ok(image.resized(master_size))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Rgba = [255, 0, 0, 255];
    const BLUE: Rgba = [0, 0, 255, 255];

    #[test]
    fn pencil_set_get_and_bounds() {
        let mut img = IconImage::new(8);
        img.set(3, 4, RED);
        assert_eq!(img.get(3, 4), Some(RED));
        assert_eq!(img.get(0, 0), Some(TRANSPARENT));
        // Off-canvas: ignored, never panics.
        img.set(-1, 0, RED);
        img.set(8, 8, RED);
        assert_eq!(img.get(-1, 0), None);
        assert_eq!(img.get(8, 0), None);
        // Eraser is just transparent paint.
        img.set(3, 4, TRANSPARENT);
        assert_eq!(img.get(3, 4), Some(TRANSPARENT));
    }

    #[test]
    fn line_rect_ellipse_shapes() {
        let mut img = IconImage::new(16);
        img.draw_line(0, 0, 15, 0, RED);
        assert_eq!(img.get(7, 0), Some(RED));
        assert_eq!(img.get(7, 1), Some(TRANSPARENT));
        img.draw_line(0, 15, 15, 15, BLUE);
        assert_eq!(img.get(15, 15), Some(BLUE));

        let mut img = IconImage::new(16);
        img.draw_rect(2, 2, 5, 4, RED, false);
        assert_eq!(img.get(2, 2), Some(RED));
        assert_eq!(img.get(5, 4), Some(RED));
        assert_eq!(img.get(3, 3), Some(TRANSPARENT), "outline hollow");
        img.draw_rect(8, 8, 10, 10, BLUE, true);
        assert_eq!(img.get(9, 9), Some(BLUE), "filled centre");

        let mut img = IconImage::new(16);
        img.draw_ellipse(0, 0, 15, 15, RED, false);
        assert_eq!(img.get(0, 0), Some(TRANSPARENT), "corner outside");
        assert_eq!(img.get(8, 0), Some(RED), "top edge");
        assert_eq!(img.get(8, 8), Some(TRANSPARENT), "outline hollow");
        img.draw_ellipse(0, 0, 15, 15, BLUE, true);
        assert_eq!(img.get(8, 8), Some(BLUE), "filled centre");
        assert_eq!(img.get(0, 0), Some(TRANSPARENT));
    }

    #[test]
    fn flood_fill_region_and_noop() {
        let mut img = IconImage::new(8);
        img.draw_rect(1, 1, 6, 6, RED, false);
        img.flood_fill(3, 3, BLUE);
        assert_eq!(img.get(3, 3), Some(BLUE), "inside filled");
        assert_eq!(img.get(0, 0), Some(TRANSPARENT), "outside untouched");
        assert_eq!(img.get(1, 1), Some(RED), "border untouched");
        // Same-colour fill is a no-op, off-canvas is ignored.
        img.flood_fill(3, 3, BLUE);
        img.flood_fill(-5, -5, RED);
        assert_eq!(img.get(3, 3), Some(BLUE));
    }

    #[test]
    fn resize_down_box_average_and_up_nearest() {
        // Half opaque black, half transparent -> alpha 128,
        // colour stays black (premultiplied, no grey bleed).
        let mut img = IconImage::new(2);
        img.set(0, 0, [0, 0, 0, 255]);
        img.set(0, 1, [0, 0, 0, 255]);
        let small = img.resized(1);
        assert_eq!(small.get(0, 0), Some([0, 0, 0, 128]));
        // Solid colour survives shrinking exactly.
        let mut img = IconImage::new(256);
        img.flood_fill(0, 0, RED);
        assert_eq!(img.resized(16).get(8, 8), Some(RED));
        // Growing is nearest: quadrants stay sharp.
        let mut img = IconImage::new(2);
        img.set(0, 0, RED);
        img.set(1, 1, BLUE);
        let big = img.resized(4);
        assert_eq!(big.get(0, 0), Some(RED));
        assert_eq!(big.get(1, 1), Some(RED));
        assert_eq!(big.get(3, 3), Some(BLUE));
    }

    #[test]
    fn png_round_trip() {
        let mut img = IconImage::new(32);
        img.draw_ellipse(2, 2, 29, 29, RED, true);
        img.set(0, 0, [1, 2, 3, 4]);
        let bytes = img.to_png_bytes().unwrap();
        assert_eq!(&bytes[1..4], b"PNG");
        let back = IconImage::from_png_bytes(&bytes).unwrap();
        assert_eq!(back, img);
        // Not a PNG: plain refusal.
        assert!(IconImage::from_png_bytes(b"hello").is_err());
        assert!(IconImage::from_png_bytes(&[]).is_err());
    }

    #[test]
    fn export_set_paths_and_sizes() {
        let base = std::env::temp_dir().join(format!("rustide-icon-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let mut img = IconImage::new(128);
        img.flood_fill(0, 0, BLUE);
        let written = export_icon_set(&img, &base).unwrap();
        assert_eq!(written.len(), 1 + ICON_SIZES.len());
        assert_eq!(written[0], base.join("assets").join("icon.png"));
        // The package builder finds exactly this file.
        let found = crate::package::find_icon(&base, "my-app", "my-app").unwrap();
        assert_eq!(found, written[0]);
        for (path, size) in written[1..].iter().zip(ICON_SIZES) {
            let loaded = IconImage::load_png(path).unwrap();
            assert_eq!(loaded.size(), size, "{}", path.display());
            assert_eq!(loaded.get(0, 0), Some(BLUE));
        }
        assert_eq!(IconImage::load_png(&written[0]).unwrap().size(), 256);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn ai_request_construction_and_refusals() {
        // No key: plain refusal naming what is missing.
        let settings = Settings::default();
        assert!(!settings.is_configured());
        let err = match generation_request(&settings, "a blue planet") {
            Ok(_) => panic!("unconfigured settings must refuse"),
            Err(e) => e,
        };
        assert!(err.contains("no API key"), "{err}");

        let settings = Settings {
            base_url: "https://example.test/v1/".to_string(),
            model: "img-model".to_string(),
            api_key: "sk-test-1234567890".to_string(),
            ..Settings::default()
        };
        assert!(settings.is_configured());
        // Empty prompt refused before anything is sent.
        assert!(generation_request(&settings, "  ").is_err());
        let req = generation_request(&settings, "a blue planet with a heart").unwrap();
        assert_eq!(req.url, "https://example.test/v1/images/generations");
        assert_eq!(req.authorization, "Bearer sk-test-1234567890");
        let body: serde_json::Value = serde_json::from_str(&req.body).unwrap();
        assert_eq!(body["model"], "img-model");
        assert_eq!(body["prompt"], "a blue planet with a heart");
        assert_eq!(body["n"], 1);
        assert_eq!(body["size"], "1024x1024");
        // The key itself is not in the body.
        assert!(!req.body.contains("sk-test"));
    }

    #[test]
    fn ai_response_parsing_shapes() {
        use base64::Engine;
        // b64_json form.
        let mut img = IconImage::new(16);
        img.flood_fill(0, 0, RED);
        let png = img.to_png_bytes().unwrap();
        let b64 = base64::engine::general_purpose::STANDARD.encode(&png);
        let body = format!(r#"{{"data":[{{"b64_json":"{b64}"}}]}}"#);
        assert_eq!(
            parse_generation_response(&body).unwrap(),
            GeneratedImage::Png(png)
        );
        // URL form.
        let body = r#"{"data":[{"url":"https://example.test/i.png"}]}"#;
        assert_eq!(
            parse_generation_response(body).unwrap(),
            GeneratedImage::Url("https://example.test/i.png".to_string())
        );
        // Provider error surfaces its own message.
        let body = r#"{"error":{"message":"invalid api key","type":"auth"}}"#;
        let err = parse_generation_response(body).unwrap_err();
        assert!(err.contains("invalid api key"), "{err}");
        // Malformed shapes refuse plainly.
        assert!(parse_generation_response("not json").is_err());
        assert!(parse_generation_response(r#"{"data":[]}"#).is_err());
        assert!(parse_generation_response(r#"{"data":[{}]}"#).is_err());
        assert!(parse_generation_response(r#"{"data":[{"b64_json":"!!!"}]}"#).is_err());
    }

    /// Live proof, run explicitly: draw a known pattern,
    /// export the set into a throwaway project under the
    /// workspace `target/` (/tmp is a 512 MB tmpfs), and
    /// verify the package builder's icon detection finds it —
    /// the "draw icon -> Package -> installed app has the
    /// icon" leg, minus the .deb assembly the package round
    /// already proved.
    #[test]
    #[ignore]
    fn live_icon_export_found_by_package_builder() {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/icon-live-probe");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        fs::write(
            base.join("Cargo.toml"),
            "[package]\nname = \"icon-probe\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        )
        .unwrap();

        // A Pluto-blue disc with a purple heart-ish square.
        let mut img = IconImage::new(256);
        img.draw_ellipse(8, 8, 247, 247, [0x3E, 0x88, 0xFF, 255], true);
        img.draw_rect(96, 96, 159, 159, [0xCF, 0x7D, 0xFF, 255], true);
        let written = export_icon_set(&img, &base).unwrap();
        assert_eq!(written.len(), 7);

        let found = crate::package::find_icon(&base, "icon-probe", "icon-probe")
            .expect("package builder finds the exported icon");
        assert_eq!(found, base.join("assets").join("icon.png"));
        let loaded = IconImage::load_png(&found).unwrap();
        assert_eq!(loaded.size(), 256);
        assert_eq!(loaded.get(128, 128), Some([0xCF, 0x7D, 0xFF, 255]));
        for size in ICON_SIZES {
            let path = base
                .join("assets")
                .join("icons")
                .join(format!("icon-{size}.png"));
            assert_eq!(IconImage::load_png(&path).unwrap().size(), size);
        }
        let _ = fs::remove_dir_all(&base);
    }
}
