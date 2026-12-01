//! Loader-side configuration schema and values.
//!
//! Spec: `handoff/declarative/31-deepseek-config-signature.md`.
//!
//! This module is the data layer only: it parses `config.json` (the schema shipped
//! by a mod), reads `config.values.json` (the effective values owned by the
//! loader), and turns both into typed values plus a closed set of diagnostics.
//! It deliberately exposes no SDK types; wiring into `RawContext` and the pause
//! menu is a later step (GPT owns the public SDK and the ABI number).
#![allow(dead_code)] // wired into the loader in the next commit

use serde::Deserialize;
use std::collections::BTreeMap;

/// Hard cap on either config file, checked *before* parsing.
pub const MAX_CONFIG_BYTES: usize = 256 * 1024;
pub const MAX_SETTINGS: usize = 200;
pub const MAX_ENUM_OPTIONS: usize = 64;
pub const MAX_LABEL_SCALARS: usize = 128;
pub const MAX_ENUM_KEY_BYTES: usize = 64;
/// Schema version understood by this loader.
pub const SCHEMA_VERSION: u32 = 1;

/// Closed set of diagnostic codes (31 号 §4). Adding one is a format change.
pub mod code {
    pub const DUPLICATE_KEY: &str = "duplicate_key";
    pub const UNKNOWN_TYPE: &str = "unknown_type";
    pub const MISSING_FIELD: &str = "missing_field";
    pub const BAD_DEFAULT: &str = "bad_default";
    pub const OUT_OF_RANGE: &str = "out_of_range";
    pub const OFF_STEP: &str = "off_step";
    pub const TOO_MANY_SETTINGS: &str = "too_many_settings";
    pub const LABEL_TOO_LONG: &str = "label_too_long";
    pub const ENUM_TOO_MANY_OPTIONS: &str = "enum_too_many_options";
    pub const DUPLICATE_OPTION_KEY: &str = "duplicate_option_key";
    pub const UNKNOWN_OPTION_VALUE: &str = "unknown_option_value";
    pub const TYPE_MISMATCH: &str = "type_mismatch";
    pub const UNSUPPORTED_SCHEMA_VERSION: &str = "unsupported_schema_version";
    pub const CONFIG_TOO_LARGE: &str = "config_too_large";
    pub const IO_ERROR: &str = "io_error";
    pub const UNKNOWN_CONTROL: &str = "unknown_control";
}

/// One diagnostic. `key` is `None` for file-level problems.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub key: Option<String>,
    pub code: &'static str,
    pub message: String,
}

impl Diagnostic {
    pub fn file(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            key: None,
            code,
            message: message.into(),
        }
    }

    pub fn item(key: &str, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            key: Some(key.to_owned()),
            code,
            message: message.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SettingDecl {
    pub key: String,
    pub label: String,
    pub kind: Kind,
    /// Widgets the author asked for, in display order. Empty means "use the
    /// defaults for this kind".
    pub controls: Vec<Control>,
    /// Line width in percent of the settings area (20..=100). Rows narrower than
    /// 100% flow next to each other, which gives authors their own layout.
    pub width: i64,
    /// Optional free placement inside the settings area. When present the row is
    /// taken out of the flow and drawn at exactly these percentages.
    pub rect: Option<PercentRect>,
}

/// A rectangle expressed in percent of the settings area, so it scales with the
/// device instead of hard-coding pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PercentRect {
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
}

/// A widget a mod author can request for a setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Checkbox,
    Switch,
    Segmented,
    Stepper,
    Slider,
    Keypad,
    Cycle,
    Dropdown,
}

impl Control {
    fn parse(value: &str) -> Option<Control> {
        Some(match value {
            "checkbox" => Control::Checkbox,
            "switch" => Control::Switch,
            "segmented" => Control::Segmented,
            "stepper" => Control::Stepper,
            "slider" => Control::Slider,
            "keypad" => Control::Keypad,
            "cycle" => Control::Cycle,
            "dropdown" => Control::Dropdown,
            _ => return None,
        })
    }

    fn fits(self, kind: &Kind) -> bool {
        match self {
            Control::Checkbox | Control::Switch | Control::Segmented => {
                matches!(kind, Kind::Bool { .. })
            }
            Control::Stepper | Control::Slider | Control::Keypad => {
                matches!(kind, Kind::Int { .. })
            }
            Control::Cycle | Control::Dropdown => matches!(kind, Kind::Enum { .. }),
        }
    }

    fn default_for(kind: &Kind) -> Vec<Control> {
        match kind {
            Kind::Bool { .. } => vec![Control::Checkbox],
            Kind::Int { .. } => vec![Control::Stepper, Control::Slider],
            Kind::Enum { .. } => vec![Control::Cycle],
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Bool {
        default: bool,
    },
    Int {
        default: i64,
        min: i64,
        max: i64,
        step: i64,
    },
    Enum {
        default: String,
        options: Vec<String>,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Schema {
    decls: Vec<SettingDecl>,
    index: BTreeMap<String, usize>,
}

impl Schema {
    pub fn decls(&self) -> &[SettingDecl] {
        &self.decls
    }

    pub fn get(&self, key: &str) -> Option<&SettingDecl> {
        self.index.get(key).map(|i| &self.decls[*i])
    }

    pub fn len(&self) -> usize {
        self.decls.len()
    }

    pub fn is_empty(&self) -> bool {
        self.decls.is_empty()
    }
}

/// A typed effective value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Bool(bool),
    Int(i64),
    Enum(String),
}

/// Result of applying a values file to a schema.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Resolved {
    pub values: BTreeMap<String, Value>,
    /// Keys that exist in the file but not in the schema; preserved, not an error.
    pub unknown: BTreeMap<String, serde_json::Value>,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Deserialize)]
struct RawSchema {
    #[serde(default)]
    schema_version: u32,
    #[serde(default)]
    settings: Vec<RawSetting>,
}

#[derive(Deserialize)]
struct RawSetting {
    key: Option<String>,
    label: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
    control: Option<serde_json::Value>,
    width: Option<i64>,
    x: Option<i64>,
    y: Option<i64>,
    w: Option<i64>,
    h: Option<i64>,
    default: Option<serde_json::Value>,
    min: Option<i64>,
    max: Option<i64>,
    step: Option<i64>,
    options: Option<Vec<RawOption>>,
}

#[derive(Deserialize, Clone)]
struct RawOption {
    key: Option<String>,
    label: Option<String>,
}

fn label_scalars(s: &str) -> usize {
    s.chars().count()
}

/// Parse and validate a `config.json`.
///
/// Order: size → JSON → schema version → limits → per-setting checks.
pub fn type_name(kind: &Kind) -> &'static str {
    match kind {
        Kind::Bool { .. } => "bool",
        Kind::Int { .. } => "int",
        Kind::Enum { .. } => "enum",
    }
}

pub fn parse_schema(bytes: &[u8]) -> Result<Schema, Vec<Diagnostic>> {
    if bytes.len() > MAX_CONFIG_BYTES {
        return Err(vec![Diagnostic::file(
            code::CONFIG_TOO_LARGE,
            format!(
                "config.json is {} bytes, max {MAX_CONFIG_BYTES}",
                bytes.len()
            ),
        )]);
    }
    let raw: RawSchema = serde_json::from_slice(bytes).map_err(|error| {
        vec![Diagnostic::file(
            code::IO_ERROR,
            format!("cannot parse config.json: {error}"),
        )]
    })?;

    if raw.schema_version > SCHEMA_VERSION {
        return Err(vec![Diagnostic::file(
            code::UNSUPPORTED_SCHEMA_VERSION,
            format!("unsupported schema version {}", raw.schema_version),
        )]);
    }
    if raw.settings.len() > MAX_SETTINGS {
        return Err(vec![Diagnostic::file(
            code::TOO_MANY_SETTINGS,
            format!("too many settings: {} > {MAX_SETTINGS}", raw.settings.len()),
        )]);
    }

    let mut diagnostics = Vec::new();
    let mut decls: Vec<SettingDecl> = Vec::with_capacity(raw.settings.len());
    let mut index: BTreeMap<String, usize> = BTreeMap::new();

    for raw_setting in raw.settings {
        let Some(key) = raw_setting.key.clone().filter(|k| !k.is_empty()) else {
            diagnostics.push(Diagnostic::file(
                code::MISSING_FIELD,
                "setting is missing \"key\"",
            ));
            continue;
        };
        if index.contains_key(&key) {
            diagnostics.push(Diagnostic::item(
                &key,
                code::DUPLICATE_KEY,
                format!("setting \"{key}\" is declared twice"),
            ));
            continue;
        }
        let Some(label) = raw_setting.label.clone().filter(|l| !l.is_empty()) else {
            diagnostics.push(Diagnostic::item(
                &key,
                code::MISSING_FIELD,
                format!("setting \"{key}\" is missing \"label\""),
            ));
            continue;
        };
        if label_scalars(&label) > MAX_LABEL_SCALARS {
            diagnostics.push(Diagnostic::item(
                &key,
                code::LABEL_TOO_LONG,
                format!("label of \"{key}\" is too long"),
            ));
            continue;
        }
        let Some(kind_name) = raw_setting.kind.as_deref() else {
            diagnostics.push(Diagnostic::item(
                &key,
                code::MISSING_FIELD,
                format!("setting \"{key}\" is missing \"type\""),
            ));
            continue;
        };
        let Some(default) = raw_setting.default.clone() else {
            diagnostics.push(Diagnostic::item(
                &key,
                code::MISSING_FIELD,
                format!("setting \"{key}\" is missing \"default\""),
            ));
            continue;
        };

        let kind = match kind_name {
            "bool" => match default.as_bool() {
                Some(value) => Kind::Bool { default: value },
                None => {
                    diagnostics.push(Diagnostic::item(
                        &key,
                        code::BAD_DEFAULT,
                        format!("setting \"{key}\" default is not valid"),
                    ));
                    continue;
                }
            },
            "int" => {
                let Some(value) = default.as_i64() else {
                    diagnostics.push(Diagnostic::item(
                        &key,
                        code::BAD_DEFAULT,
                        format!("setting \"{key}\" default is not valid"),
                    ));
                    continue;
                };
                let min = raw_setting.min.unwrap_or(i64::MIN);
                let max = raw_setting.max.unwrap_or(i64::MAX);
                let step = raw_setting.step.unwrap_or(1);
                if min > max || step <= 0 || value < min || value > max || (value - min) % step != 0
                {
                    diagnostics.push(Diagnostic::item(
                        &key,
                        code::BAD_DEFAULT,
                        format!("setting \"{key}\" default is not valid"),
                    ));
                    continue;
                }
                Kind::Int {
                    default: value,
                    min,
                    max,
                    step,
                }
            }
            "enum" => {
                let Some(default) = default.as_str().map(str::to_owned) else {
                    diagnostics.push(Diagnostic::item(
                        &key,
                        code::BAD_DEFAULT,
                        format!("setting \"{key}\" default is not valid"),
                    ));
                    continue;
                };
                let raw_options = raw_setting.options.clone().unwrap_or_default();
                if raw_options.len() > MAX_ENUM_OPTIONS {
                    diagnostics.push(Diagnostic::item(
                        &key,
                        code::ENUM_TOO_MANY_OPTIONS,
                        format!(
                            "enum \"{key}\" has {} options, max {MAX_ENUM_OPTIONS}",
                            raw_options.len()
                        ),
                    ));
                    continue;
                }
                let mut options: Vec<String> = Vec::with_capacity(raw_options.len());
                let mut problem = None;
                for option in raw_options {
                    let Some(option_key) = option.key.clone().filter(|k| !k.is_empty()) else {
                        problem = Some(Diagnostic::item(
                            &key,
                            code::MISSING_FIELD,
                            format!("enum \"{key}\" has an option without \"key\""),
                        ));
                        break;
                    };
                    if option_key.len() > MAX_ENUM_KEY_BYTES {
                        problem = Some(Diagnostic::item(
                            &key,
                            code::LABEL_TOO_LONG,
                            format!("option key of \"{key}\" is too long"),
                        ));
                        break;
                    }
                    if option.label.as_deref().is_none_or(str::is_empty) {
                        problem = Some(Diagnostic::item(
                            &key,
                            code::MISSING_FIELD,
                            format!("option \"{option_key}\" of \"{key}\" is missing \"label\""),
                        ));
                        break;
                    }
                    if options.contains(&option_key) {
                        problem = Some(Diagnostic::item(
                            &key,
                            code::DUPLICATE_OPTION_KEY,
                            format!("enum \"{key}\" repeats option \"{option_key}\""),
                        ));
                        break;
                    }
                    options.push(option_key);
                }
                if let Some(diagnostic) = problem {
                    diagnostics.push(diagnostic);
                    continue;
                }
                if !options.contains(&default) {
                    diagnostics.push(Diagnostic::item(
                        &key,
                        code::BAD_DEFAULT,
                        format!("setting \"{key}\" default is not valid"),
                    ));
                    continue;
                }
                Kind::Enum { default, options }
            }
            other => {
                diagnostics.push(Diagnostic::item(
                    &key,
                    code::UNKNOWN_TYPE,
                    format!("setting \"{key}\" has unknown type \"{other}\""),
                ));
                continue;
            }
        };

        index.insert(key.clone(), decls.len());
        let controls = match raw_setting.control.as_ref() {
            None => Control::default_for(&kind),
            Some(serde_json::Value::String(name)) => match Control::parse(name.as_str()) {
                Some(control) if control.fits(&kind) => vec![control],
                Some(control) => {
                    diagnostics.push(Diagnostic::item(
                        &key,
                        code::TYPE_MISMATCH,
                        format!(
                            "control `{name}` does not fit a {} setting",
                            type_name(&kind)
                        ),
                    ));
                    let _ = control;
                    Control::default_for(&kind)
                }
                None => {
                    diagnostics.push(Diagnostic::item(
                        &key,
                        code::UNKNOWN_CONTROL,
                        format!("unknown control `{name}`"),
                    ));
                    Control::default_for(&kind)
                }
            },
            Some(serde_json::Value::Array(items)) => {
                let mut controls = Vec::new();
                let mut ok = true;
                for item in items {
                    let Some(name) = item.as_str() else {
                        diagnostics.push(Diagnostic::item(
                            &key,
                            code::TYPE_MISMATCH,
                            "control entries must be strings".to_owned(),
                        ));
                        ok = false;
                        break;
                    };
                    match Control::parse(name) {
                        Some(control) if control.fits(&kind) => controls.push(control),
                        Some(_) => {
                            diagnostics.push(Diagnostic::item(
                                &key,
                                code::TYPE_MISMATCH,
                                format!(
                                    "control `{name}` does not fit a {} setting",
                                    type_name(&kind)
                                ),
                            ));
                            ok = false;
                            break;
                        }
                        None => {
                            diagnostics.push(Diagnostic::item(
                                &key,
                                code::UNKNOWN_CONTROL,
                                format!("unknown control `{name}`"),
                            ));
                            ok = false;
                            break;
                        }
                    }
                }
                if ok && controls.is_empty() {
                    Control::default_for(&kind)
                } else if ok {
                    controls
                } else {
                    Control::default_for(&kind)
                }
            }
            Some(_) => {
                diagnostics.push(Diagnostic::item(
                    &key,
                    code::TYPE_MISMATCH,
                    "control must be a string or an array of strings".to_owned(),
                ));
                Control::default_for(&kind)
            }
        };
        let width = match raw_setting.width {
            Some(width) if (20..=100).contains(&width) => width,
            Some(width) => {
                diagnostics.push(Diagnostic::item(
                    &key,
                    code::OUT_OF_RANGE,
                    format!("width must be 20..=100 percent, got {width}"),
                ));
                100
            }
            None => 100,
        };
        let rect = match (raw_setting.x, raw_setting.y, raw_setting.w, raw_setting.h) {
            (None, None, None, None) => None,
            (x, y, w, h) => {
                let rect = PercentRect {
                    x: x.unwrap_or(0).clamp(0, 100),
                    y: y.unwrap_or(0).clamp(0, 100),
                    w: w.unwrap_or(100).clamp(5, 100),
                    h: h.unwrap_or(12).clamp(4, 100),
                };
                if rect.x + rect.w > 100 || rect.y + rect.h > 100 {
                    diagnostics.push(Diagnostic::item(
                        &key,
                        code::OUT_OF_RANGE,
                        "x + w and y + h must stay within 100 percent".to_owned(),
                    ));
                }
                Some(rect)
            }
        };
        decls.push(SettingDecl {
            key,
            label,
            kind,
            controls,
            width,
            rect,
        });
    }

    if diagnostics.is_empty() {
        Ok(Schema { decls, index })
    } else {
        Err(diagnostics)
    }
}

/// Parse a `config.values.json`. Only the `values` object is read.
pub fn parse_values(bytes: &[u8]) -> Result<BTreeMap<String, serde_json::Value>, Vec<Diagnostic>> {
    if bytes.len() > MAX_CONFIG_BYTES {
        return Err(vec![Diagnostic::file(
            code::CONFIG_TOO_LARGE,
            format!(
                "config.values.json is {} bytes, max {MAX_CONFIG_BYTES}",
                bytes.len()
            ),
        )]);
    }
    let root: serde_json::Value = serde_json::from_slice(bytes).map_err(|error| {
        vec![Diagnostic::file(
            code::IO_ERROR,
            format!("cannot parse config.values.json: {error}"),
        )]
    })?;
    if let Some(version) = root
        .get("schema_version")
        .and_then(serde_json::Value::as_u64)
    {
        if version > u64::from(SCHEMA_VERSION) {
            return Err(vec![Diagnostic::file(
                code::UNSUPPORTED_SCHEMA_VERSION,
                format!("unsupported schema version {version}"),
            )]);
        }
    }
    match root.get("values").and_then(serde_json::Value::as_object) {
        Some(map) => Ok(map.iter().map(|(k, v)| (k.clone(), v.clone())).collect()),
        None => Ok(BTreeMap::new()),
    }
}

/// Apply file values to a schema. Bad entries fall back to the declared default
/// one key at a time; unknown keys are preserved.
pub fn resolve(schema: &Schema, file_values: &BTreeMap<String, serde_json::Value>) -> Resolved {
    let mut resolved = Resolved::default();
    for decl in schema.decls() {
        let raw = file_values.get(&decl.key);
        let value = match (&decl.kind, raw) {
            (Kind::Bool { default }, Some(raw)) => match raw.as_bool() {
                Some(value) => Value::Bool(value),
                None => {
                    resolved.diagnostics.push(Diagnostic::item(
                        &decl.key,
                        code::TYPE_MISMATCH,
                        format!(
                            "setting \"{}\" expects bool, file has {}",
                            decl.key,
                            json_kind(raw)
                        ),
                    ));
                    Value::Bool(*default)
                }
            },
            (Kind::Bool { default }, None) => Value::Bool(*default),
            (
                Kind::Int {
                    default,
                    min,
                    max,
                    step,
                },
                Some(raw),
            ) => match raw.as_i64() {
                Some(value) if value < *min || value > *max => {
                    resolved.diagnostics.push(Diagnostic::item(
                        &decl.key,
                        code::OUT_OF_RANGE,
                        format!("setting \"{}\" must be between {min} and {max}", decl.key),
                    ));
                    Value::Int(*default)
                }
                Some(value) if (value - min) % step != 0 => {
                    resolved.diagnostics.push(Diagnostic::item(
                        &decl.key,
                        code::OFF_STEP,
                        format!("setting \"{}\" must step by {step} from {min}", decl.key),
                    ));
                    Value::Int(*default)
                }
                Some(value) => Value::Int(value),
                None => {
                    resolved.diagnostics.push(Diagnostic::item(
                        &decl.key,
                        code::TYPE_MISMATCH,
                        format!(
                            "setting \"{}\" expects int, file has {}",
                            decl.key,
                            json_kind(raw)
                        ),
                    ));
                    Value::Int(*default)
                }
            },
            (Kind::Int { default, .. }, None) => Value::Int(*default),
            (Kind::Enum { default, options }, Some(raw)) => match raw.as_str() {
                Some(text) if options.iter().any(|option| option == text) => {
                    Value::Enum(text.to_owned())
                }
                Some(text) => {
                    resolved.diagnostics.push(Diagnostic::item(
                        &decl.key,
                        code::UNKNOWN_OPTION_VALUE,
                        format!("setting \"{}\" holds unknown option \"{text}\"", decl.key),
                    ));
                    Value::Enum(default.clone())
                }
                None => {
                    resolved.diagnostics.push(Diagnostic::item(
                        &decl.key,
                        code::TYPE_MISMATCH,
                        format!(
                            "setting \"{}\" expects enum, file has {}",
                            decl.key,
                            json_kind(raw)
                        ),
                    ));
                    Value::Enum(default.clone())
                }
            },
            (Kind::Enum { default, .. }, None) => Value::Enum(default.clone()),
        };
        resolved.values.insert(decl.key.clone(), value);
    }
    for (key, value) in file_values {
        if schema.get(key).is_none() {
            resolved.unknown.insert(key.clone(), value.clone());
        }
    }
    resolved
}

fn json_kind(value: &serde_json::Value) -> &'static str {
    match value {
        serde_json::Value::Null => "null",
        serde_json::Value::Bool(_) => "bool",
        serde_json::Value::Number(_) => "number",
        serde_json::Value::String(_) => "string",
        serde_json::Value::Array(_) => "array",
        serde_json::Value::Object(_) => "object",
    }
}

/// Helper for callers that read a file: `io_error` with a stable message shape.
pub fn io_diagnostic(path: &str, action: &str, reason: &str) -> Diagnostic {
    Diagnostic::file(
        code::IO_ERROR,
        format!("cannot {action} \"{path}\": {reason}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID: &str = r#"{
        "schema_version": 1,
        "settings": [
            {"key": "enable", "label": "enable", "type": "bool", "default": true},
            {"key": "speed", "label": "speed", "type": "int", "default": 5, "min": 1, "max": 10, "step": 1},
            {"key": "mode", "label": "mode", "type": "enum", "default": "fast",
             "options": [{"key": "slow", "label": "slow"}, {"key": "fast", "label": "fast"}]}
        ]
    }"#;

    fn codes(diagnostics: &[Diagnostic]) -> Vec<&'static str> {
        diagnostics.iter().map(|d| d.code).collect()
    }

    #[test]
    fn valid_schema() {
        let schema = parse_schema(VALID.as_bytes()).expect("valid");
        assert_eq!(schema.len(), 3);
        assert!(schema.get("speed").is_some());
    }

    #[test]
    fn duplicate_key() {
        let text = VALID.replace(
            r#"{"key": "enable", "label": "enable", "type": "bool", "default": true},"#,
            r#"{"key": "speed", "label": "enable", "type": "bool", "default": true},"#,
        );
        let diagnostics = parse_schema(text.as_bytes()).unwrap_err();
        assert_eq!(codes(&diagnostics), vec![code::DUPLICATE_KEY]);
        assert_eq!(diagnostics[0].key.as_deref(), Some("speed"));
    }

    #[test]
    fn unknown_type() {
        let text = VALID.replace(r#""type": "bool""#, r#""type": "float""#);
        let diagnostics = parse_schema(text.as_bytes()).unwrap_err();
        assert!(codes(&diagnostics).contains(&code::UNKNOWN_TYPE));
    }

    #[test]
    fn missing_label() {
        let text = VALID.replace(r#""label": "enable", "#, "");
        let diagnostics = parse_schema(text.as_bytes()).unwrap_err();
        assert!(codes(&diagnostics).contains(&code::MISSING_FIELD));
    }

    #[test]
    fn missing_default() {
        let text = VALID.replace(r#", "default": true"#, "");
        let diagnostics = parse_schema(text.as_bytes()).unwrap_err();
        assert!(codes(&diagnostics).contains(&code::MISSING_FIELD));
    }

    #[test]
    fn default_out_of_range() {
        let text = VALID.replace(r#""default": 5"#, r#""default": 50"#);
        let diagnostics = parse_schema(text.as_bytes()).unwrap_err();
        assert_eq!(codes(&diagnostics), vec![code::BAD_DEFAULT]);
    }

    #[test]
    fn default_off_step() {
        // min=1, step=3: default 5 lands off the grid (5-1 = 4).
        let text = VALID.replace(r#""step": 1"#, r#""step": 3"#);
        let diagnostics = parse_schema(text.as_bytes()).unwrap_err();
        assert_eq!(codes(&diagnostics), vec![code::BAD_DEFAULT]);
    }

    #[test]
    fn too_many_settings() {
        let mut settings = Vec::new();
        for i in 0..(MAX_SETTINGS + 1) {
            settings.push(format!(
                r#"{{"key": "k{i}", "label": "l", "type": "bool", "default": true}}"#
            ));
        }
        let text = format!(
            r#"{{"schema_version": 1, "settings": [{}]}}"#,
            settings.join(",")
        );
        let diagnostics = parse_schema(text.as_bytes()).unwrap_err();
        assert_eq!(codes(&diagnostics), vec![code::TOO_MANY_SETTINGS]);
    }

    #[test]
    fn label_too_long() {
        let label = "x".repeat(MAX_LABEL_SCALARS + 1);
        let text = VALID.replace(r#""label": "enable""#, &format!(r#""label": "{label}""#));
        let diagnostics = parse_schema(text.as_bytes()).unwrap_err();
        assert_eq!(codes(&diagnostics), vec![code::LABEL_TOO_LONG]);
    }

    #[test]
    fn enum_too_many_options() {
        let mut options = Vec::new();
        for i in 0..(MAX_ENUM_OPTIONS + 1) {
            options.push(format!(r#"{{"key": "o{i}", "label": "l"}}"#));
        }
        let text = VALID.replace(
            r#"[{"key": "slow", "label": "slow"}, {"key": "fast", "label": "fast"}]"#,
            &format!("[{}]", options.join(",")),
        );
        let diagnostics = parse_schema(text.as_bytes()).unwrap_err();
        assert_eq!(codes(&diagnostics), vec![code::ENUM_TOO_MANY_OPTIONS]);
    }

    #[test]
    fn duplicate_option_key() {
        let text = VALID.replace(
            r#"{"key": "fast", "label": "fast"}"#,
            r#"{"key": "slow", "label": "fast"}"#,
        );
        let diagnostics = parse_schema(text.as_bytes()).unwrap_err();
        assert_eq!(codes(&diagnostics), vec![code::DUPLICATE_OPTION_KEY]);
    }

    #[test]
    fn config_too_large_checked_before_parsing() {
        let bytes = vec![b'{'; MAX_CONFIG_BYTES + 1];
        let diagnostics = parse_schema(&bytes).unwrap_err();
        assert_eq!(codes(&diagnostics), vec![code::CONFIG_TOO_LARGE]);
    }

    #[test]
    fn unsupported_schema_version() {
        let text = VALID.replace(r#""schema_version": 1"#, r#""schema_version": 9"#);
        let diagnostics = parse_schema(text.as_bytes()).unwrap_err();
        assert_eq!(codes(&diagnostics), vec![code::UNSUPPORTED_SCHEMA_VERSION]);
    }

    #[test]
    fn resolve_defaults_when_file_missing() {
        let schema = parse_schema(VALID.as_bytes()).unwrap();
        let resolved = resolve(&schema, &BTreeMap::new());
        assert!(resolved.diagnostics.is_empty());
        assert_eq!(resolved.values["enable"], Value::Bool(true));
        assert_eq!(resolved.values["speed"], Value::Int(5));
        assert_eq!(resolved.values["mode"], Value::Enum("fast".to_owned()));
    }

    #[test]
    fn resolve_reports_unknown_option_and_keeps_unknown_keys() {
        let schema = parse_schema(VALID.as_bytes()).unwrap();
        let mut file = BTreeMap::new();
        file.insert("mode".to_owned(), serde_json::json!("turbo"));
        file.insert("legacy".to_owned(), serde_json::json!(7));
        let resolved = resolve(&schema, &file);
        assert_eq!(
            codes(&resolved.diagnostics),
            vec![code::UNKNOWN_OPTION_VALUE]
        );
        assert_eq!(resolved.values["mode"], Value::Enum("fast".to_owned()));
        assert!(resolved.unknown.contains_key("legacy"));
    }

    #[test]
    fn resolve_reports_type_mismatch() {
        let schema = parse_schema(VALID.as_bytes()).unwrap();
        let mut file = BTreeMap::new();
        file.insert("speed".to_owned(), serde_json::json!("fast"));
        let resolved = resolve(&schema, &file);
        assert_eq!(codes(&resolved.diagnostics), vec![code::TYPE_MISMATCH]);
        assert_eq!(resolved.values["speed"], Value::Int(5));
    }

    #[test]
    fn resolve_reports_out_of_range() {
        let schema = parse_schema(VALID.as_bytes()).unwrap();
        let mut file = BTreeMap::new();
        file.insert("speed".to_owned(), serde_json::json!(99));
        let resolved = resolve(&schema, &file);
        assert_eq!(codes(&resolved.diagnostics), vec![code::OUT_OF_RANGE]);
        assert_eq!(resolved.values["speed"], Value::Int(5));
    }

    #[test]
    fn control_defaults_follow_the_type() {
        let schema = parse_schema(
            br#"{"schema_version":1,"settings":[
                {"key":"a","label":"A","type":"bool","default":true},
                {"key":"b","label":"B","type":"int","default":2,"min":1,"max":5,"step":1},
                {"key":"c","label":"C","type":"enum","default":"x","options":[{"key":"x","label":"X"}]}
            ]}"#,
        )
        .unwrap();
        assert_eq!(schema.decls[0].controls, vec![Control::Checkbox]);
        assert_eq!(
            schema.decls[1].controls,
            vec![Control::Stepper, Control::Slider]
        );
        assert_eq!(schema.decls[2].controls, vec![Control::Cycle]);
    }

    #[test]
    fn control_array_is_honoured_in_order() {
        let schema = parse_schema(
            br#"{"schema_version":1,"settings":[
                {"key":"b","label":"B","type":"int","default":2,"min":1,"max":5,"step":1,
                 "control":["keypad","stepper"]}
            ]}"#,
        )
        .unwrap();
        assert_eq!(
            schema.decls[0].controls,
            vec![Control::Keypad, Control::Stepper]
        );
    }

    #[test]
    fn unknown_control_is_rejected() {
        let error = parse_schema(
            br#"{"schema_version":1,"settings":[
                {"key":"a","label":"A","type":"bool","default":true,"control":"joystick"}
            ]}"#,
        )
        .unwrap_err();
        assert_eq!(error[0].code, code::UNKNOWN_CONTROL);
    }

    #[test]
    fn control_must_fit_the_type() {
        let error = parse_schema(
            br#"{"schema_version":1,"settings":[
                {"key":"a","label":"A","type":"bool","default":true,"control":"slider"}
            ]}"#,
        )
        .unwrap_err();
        assert_eq!(error[0].code, code::TYPE_MISMATCH);
    }
}
