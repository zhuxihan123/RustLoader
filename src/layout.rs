//! Author-provided layout files (`layout.json`), as exported by
//! `tools/layout-editor.html`.
//!
//! Coordinates are percentages of the settings panel. The loader draws the
//! element list verbatim, so what the author sees in the editor is what the
//! game shows. Elements that carry a `key` are wired to the matching setting.

use serde::Deserialize;
use std::path::Path;

/// Upper bound for a layout file; the panel is tiny, anything larger is junk.
const MAX_BYTES: u64 = 64 * 1024;

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Layout {
    #[serde(default)]
    pub elements: Vec<El>,
}

#[derive(Deserialize, Clone, Debug)]
#[allow(dead_code)] // `name`/`radius`/`thick`/`thumb_h` are editor-exported schema fields, wired as rendering grows
pub struct El {
    #[serde(default)]
    pub kind: String,
    // `name` is the element id in the editor; kept for the schema even though
    // rendering currently matches elements by `key`/`kind` only.
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub text: String,
    /// Setting key this element drives; empty for decoration.
    #[serde(default)]
    pub key: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    #[serde(default)]
    pub size: f32,
    // Reserved styling fields exported by the editor; wired as rendering grows
    // (rounded corners / stroke thickness / slider thumb size).
    #[serde(default)]
    pub radius: f32,
    #[serde(default)]
    pub thick: f32,
    #[serde(default)]
    pub fill: String,
    #[serde(default)]
    pub stroke: String,
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub align: String,
    #[serde(rename = "thumbW", default)]
    pub thumb_w: f32,
    #[serde(rename = "thumbH", default)]
    pub thumb_h: f32,
}

impl El {
    /// Parses `#rrggbb` (or `#rrggbbaa`); falls back to the given default.
    #[allow(dead_code)] // used by tests; the loader will call it as styling is wired
    pub fn rgba(&self, field: &str, fallback: (u8, u8, u8, u8)) -> (u8, u8, u8, u8) {
        let raw = match field {
            "fill" => &self.fill,
            "stroke" => &self.stroke,
            _ => &self.color,
        };
        parse_color(raw).unwrap_or(fallback)
    }

    #[allow(dead_code)] // convenience matcher, kept for parity with the editor's kinds
    pub fn is(&self, kind: &str) -> bool {
        self.kind == kind
    }
}

#[allow(dead_code)] // used by `El::rgba` and tests
pub fn parse_color(raw: &str) -> Option<(u8, u8, u8, u8)> {
    let hex = raw.strip_prefix('#')?;
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    match hex.len() {
        6 => Some((byte(0)?, byte(2)?, byte(4)?, 255)),
        8 => Some((byte(0)?, byte(2)?, byte(4)?, byte(6)?)),
        _ => None,
    }
}

/// Reads `<mod dir>/layout.json`. Missing or malformed files return `None`,
/// which keeps the built-in row rendering in place.
pub fn load(dir: &Path) -> Option<Layout> {
    let path = dir.join("layout.json");
    let meta = std::fs::metadata(&path).ok()?;
    if meta.len() > MAX_BYTES {
        return None;
    }
    let bytes = std::fs::read(&path).ok()?;
    let text = std::str::from_utf8(&bytes).ok()?;
    serde_json::from_str(text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_editor_output() {
        let json = r##"{
          "version": 2,
          "elements": [
            {"id":"el1","kind":"rowbg","name":"row","text":"","x":15.0,"y":24.0,"w":70.0,"h":8.0,
             "size":2.0,"radius":2.0,"thick":0.35,"fill":"#1a2740","stroke":"#4a5f8a",
             "color":"#ffffff","align":"center","locked":false},
            {"id":"el2","kind":"slider","name":"power","key":"power","text":"","x":32.0,"y":24.0,
             "w":30.0,"h":8.0,"thick":1.6,"fill":"#2d333f","stroke":"#090d16",
             "thumbW":4.0,"thumbH":5.0}
          ]
        }"##;
        let layout: Layout = serde_json::from_str(json).expect("valid layout");
        assert_eq!(layout.elements.len(), 2);
        assert_eq!(layout.elements[1].key, "power");
        assert_eq!(layout.elements[1].thumb_w, 4.0);
        assert_eq!(
            layout.elements[0].rgba("fill", (0, 0, 0, 0)),
            (26, 39, 64, 255)
        );
    }

    #[test]
    fn color_fallbacks() {
        assert_eq!(parse_color("#102030"), Some((16, 32, 48, 255)));
        assert_eq!(parse_color("nope"), None);
        let el: El =
            serde_json::from_str(r##"{"x":0,"y":0,"w":1,"h":1,"fill":"#zzzzzz"}"##).unwrap();
        assert_eq!(el.rgba("fill", (1, 2, 3, 4)), (1, 2, 3, 4));
    }
}
