//! `module.data.Setting`, `SettingType` and `CustomizationLevel`: one
//! option of a module or of `GlobalSettings`.
//!
//! Java keeps the value as an `Object` and asks its class for the type;
//! here the value is a [`Value`] and [`Setting::java_type`] answers the
//! same way. Labels are settings named `"label"` whose value is the text.

use super::Cb;
use super::module::Module;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// The boxed value of a setting.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Bool(bool),
    Int(i32),
    Float(f32),
    Double(f64),
    Str(String),
    /// An `ArrayList<Integer>` (the excluded potions).
    List(Vec<i32>),
}

impl Value {
    /// `String.valueOf(value)`, as the config files write it.
    pub fn java_string(&self) -> String {
        match self {
            Value::Bool(b) => b.to_string(),
            Value::Int(i) => i.to_string(),
            Value::Float(f) => java_float(*f),
            Value::Double(d) => java_double(*d),
            Value::Str(s) => s.clone(),
            Value::List(l) => {
                let items: Vec<String> = l.iter().map(|i| i.to_string()).collect();
                format!("[{}]", items.join(", "))
            }
        }
    }
}

impl From<bool> for Value {
    fn from(v: bool) -> Self {
        Value::Bool(v)
    }
}
impl From<i32> for Value {
    fn from(v: i32) -> Self {
        Value::Int(v)
    }
}
impl From<f32> for Value {
    fn from(v: f32) -> Self {
        Value::Float(v)
    }
}
impl From<f64> for Value {
    fn from(v: f64) -> Self {
        Value::Double(v)
    }
}
impl From<&str> for Value {
    fn from(v: &str) -> Self {
        Value::Str(v.to_string())
    }
}
impl From<String> for Value {
    fn from(v: String) -> Self {
        Value::Str(v)
    }
}

/// `CustomizationLevel`: which "Customization Level" shows the setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Simple,
    Medium,
    Advanced,
}

/// `SettingType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingType {
    String,
    StringArray,
    Float,
    Integer,
    Double,
    Boolean,
    ArrayList,
}

/// What a setting's `BooleanSupplier` condition can look at: its own
/// list, the module that owns it (none for `GlobalSettings`) and the rest
/// of the client.
pub struct CondCtx<'a> {
    pub own: &'a Settings,
    pub module: Option<&'a Module>,
    pub cb: &'a Cb,
}

/// `Setting.setCondition`.
pub type Cond = fn(&CondCtx<'_>) -> bool;

/// `module.data.Setting`.
#[derive(Debug, Clone)]
pub struct Setting {
    pub name: String,
    pub description: String,
    pub value: Value,
    /// The value set while the module was built
    /// (`AbstractModule.defaultSettingsValues`).
    pub default: Value,
    /// AutoText's key code (`setKeyCode`).
    pub key_code: i32,
    pub has_keycode: bool,
    /// Whether the keybind value is a mouse button.
    pub has_mouse_bind: bool,
    pub min: Option<Value>,
    pub max: Option<Value>,
    pub level: Option<Level>,
    pub condition: Option<Cond>,
    /// `acceptedStringValues`: the choices of a choice setting.
    pub accepted: Vec<String>,
    /// `acceptedValues`: the candidates of an `ArrayList` setting.
    pub accepted_values: Vec<i32>,
    pub rainbow: bool,
    /// `speed`: the faster rainbow.
    pub speed: bool,
    /// `color`: the colour picker's cursor, kept between openings.
    pub picker: Option<[i32; 2]>,
    pub unit: String,
    pub center_label: String,
    pub left_icon: String,
    pub right_icon: String,
    pub show_value: bool,
}

impl Setting {
    /// `new Setting(list, name).setValue(value)`.
    pub fn new(name: &str, value: impl Into<Value>) -> Self {
        let value = value.into();
        Setting {
            name: name.to_string(),
            description: String::new(),
            default: value.clone(),
            value,
            key_code: 0,
            has_keycode: false,
            has_mouse_bind: false,
            min: None,
            max: None,
            level: None,
            condition: None,
            accepted: Vec::new(),
            accepted_values: Vec::new(),
            rainbow: false,
            speed: false,
            picker: None,
            unit: String::new(),
            center_label: String::new(),
            left_icon: String::new(),
            right_icon: String::new(),
            show_value: true,
        }
    }

    /// `new Setting(list, "label").setValue(text)`.
    pub fn label(text: &str) -> Self {
        Setting::new("label", text)
    }

    /// A choice: `setValue(value).acceptedStringValues(choices)`.
    pub fn choice(name: &str, value: &str, choices: &[&str]) -> Self {
        let mut s = Setting::new(name, value);
        s.accepted = choices.iter().map(|c| c.to_string()).collect();
        s
    }

    /// A colour: an integer between `Integer.MIN_VALUE` and `MAX_VALUE`.
    pub fn color(name: &str, argb: i32) -> Self {
        Setting::new(name, argb).range(i32::MIN, i32::MAX)
    }

    /// A key binding: an integer without bounds (`setMouseBind(false)`).
    pub fn keybind(name: &str) -> Self {
        Setting::new(name, 0)
    }

    pub fn desc(mut self, description: &str) -> Self {
        self.description = description.to_string();
        self
    }

    /// `setMinMax`.
    pub fn range(mut self, min: impl Into<Value>, max: impl Into<Value>) -> Self {
        self.min = Some(min.into());
        self.max = Some(max.into());
        self
    }

    /// `setCustomizationLevel`.
    pub fn level(mut self, level: Level) -> Self {
        self.level = Some(level);
        self
    }

    /// `setCondition`.
    pub fn cond(mut self, cond: Cond) -> Self {
        self.condition = Some(cond);
        self
    }

    pub fn unit(mut self, unit: &str) -> Self {
        self.unit = unit.to_string();
        self
    }

    /// `setCenterLabel`.
    pub fn center(mut self, label: &str) -> Self {
        self.center_label = label.to_string();
        self
    }

    /// `setIcons`.
    pub fn icons(mut self, left: &str, right: &str) -> Self {
        self.left_icon = left.to_string();
        self.right_icon = right.to_string();
        self
    }

    /// `setShowValue`.
    pub fn show_value(mut self, show: bool) -> Self {
        self.show_value = show;
        self
    }

    /// `acceptedValues`.
    pub fn accepted_values(mut self, values: &[i32]) -> Self {
        self.accepted_values = values.to_vec();
        self
    }

    pub fn is_label(&self) -> bool {
        self.name.eq_ignore_ascii_case("label")
    }

    /// `getType`.
    pub fn java_type(&self) -> Option<SettingType> {
        Some(match &self.value {
            Value::Bool(_) => SettingType::Boolean,
            Value::List(_) if !self.accepted_values.is_empty() => SettingType::ArrayList,
            Value::List(_) => return None,
            Value::Str(_) if !self.accepted.is_empty() => SettingType::StringArray,
            Value::Str(_) => SettingType::String,
            Value::Float(_) => SettingType::Float,
            Value::Double(_) => SettingType::Double,
            Value::Int(_) => SettingType::Integer,
        })
    }

    /// `getBooleanValue` (false for any other type).
    pub fn bool(&self) -> bool {
        matches!(self.value, Value::Bool(true))
    }

    /// `getIntegerValue`.
    pub fn int(&self) -> i32 {
        match self.value {
            Value::Int(i) => i,
            Value::Float(f) => f as i32,
            Value::Double(d) => d as i32,
            _ => 0,
        }
    }

    /// `getFloatValue`.
    pub fn float(&self) -> f32 {
        match self.value {
            Value::Float(f) => f,
            Value::Int(i) => i as f32,
            Value::Double(d) => d as f32,
            _ => 0.0,
        }
    }

    /// `getDoubleValue`.
    pub fn double(&self) -> f64 {
        match self.value {
            Value::Double(d) => d,
            Value::Float(f) => f as f64,
            Value::Int(i) => i as f64,
            _ => 0.0,
        }
    }

    /// `getStringValue` (empty for any other type).
    pub fn str(&self) -> &str {
        match &self.value {
            Value::Str(s) => s,
            _ => "",
        }
    }

    pub fn list(&self) -> &[i32] {
        match &self.value {
            Value::List(l) => l,
            _ => &[],
        }
    }

    /// The minimum as a float (`(Float) getMinimumValue()`), if any.
    pub fn min_f(&self) -> Option<f64> {
        self.min.as_ref().map(value_f64)
    }

    pub fn max_f(&self) -> Option<f64> {
        self.max.as_ref().map(value_f64)
    }

    /// `getColorValue`: the colour, cycling through the hues when
    /// "rainbow" is on (one turn per ten seconds of `System.nanoTime`,
    /// or per second with `speed`).
    pub fn color_value(&self) -> i32 {
        let v = self.int();
        if !self.rainbow {
            return v;
        }
        let alpha = (v >> 24) & 0xFF;
        let hue = if self.speed {
            (now_millis() % 1000) as f32 / 1000.0
        } else {
            nano_time() as f32 / 1.0e10 % 1.0
        };
        let rgb = mc_world::biome::hsb_to_rgb(hue, 1.0, 1.0) as i32;
        (alpha << 24) | (rgb & 0xFFFFFF)
    }
}

fn value_f64(v: &Value) -> f64 {
    match v {
        Value::Int(i) => *i as f64,
        Value::Float(f) => *f as f64,
        Value::Double(d) => *d,
        _ => 0.0,
    }
}

/// `System.nanoTime`: nanoseconds from an arbitrary origin (here the
/// first call).
pub fn nano_time() -> u64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_nanos() as u64
}

/// `System.currentTimeMillis`.
pub fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// A module's or `GlobalSettings`' `settingsList`.
#[derive(Debug, Clone, Default)]
pub struct Settings(pub Vec<Setting>);

impl Settings {
    pub fn push(&mut self, s: Setting) {
        debug_assert!(
            s.is_label() || self.index(&s.name).is_none(),
            "duplicate setting {}",
            s.name
        );
        self.0.push(s);
    }

    /// The setting called `name` (labels never match).
    pub fn index(&self, name: &str) -> Option<usize> {
        self.0.iter().position(|s| !s.is_label() && s.name == name)
    }

    pub fn find(&self, name: &str) -> Option<&Setting> {
        self.index(name).map(|i| &self.0[i])
    }

    /// The setting called `name`; the names are the port's own constants,
    /// so a missing one is a bug.
    pub fn get(&self, name: &str) -> &Setting {
        self.find(name)
            .unwrap_or_else(|| panic!("no setting {name:?}"))
    }

    pub fn get_mut(&mut self, name: &str) -> &mut Setting {
        let i = self
            .index(name)
            .unwrap_or_else(|| panic!("no setting {name:?}"));
        &mut self.0[i]
    }

    pub fn bool(&self, name: &str) -> bool {
        self.get(name).bool()
    }

    pub fn int(&self, name: &str) -> i32 {
        self.get(name).int()
    }

    pub fn float(&self, name: &str) -> f32 {
        self.get(name).float()
    }

    pub fn str(&self, name: &str) -> &str {
        self.get(name).str()
    }

    /// `getColorValue`.
    pub fn color(&self, name: &str) -> i32 {
        self.get(name).color_value()
    }

    pub fn iter(&self) -> std::slice::Iter<'_, Setting> {
        self.0.iter()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// `Float.toString`: the shortest decimal that reads back as the same
/// float, with at least one fractional digit, in scientific notation
/// (`1.0E7`, `1.0E-4`) outside [10⁻³, 10⁷).
pub fn java_float(f: f32) -> String {
    if f.is_nan() {
        return "NaN".into();
    }
    if f.is_infinite() {
        return if f > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    let a = f.abs();
    if a == 0.0 || (1.0e-3..1.0e7).contains(&a) {
        format!("{f:?}")
    } else {
        java_scientific(&format!("{f:e}"))
    }
}

/// `Double.toString`, by the same rules as [`java_float`].
pub fn java_double(d: f64) -> String {
    if d.is_nan() {
        return "NaN".into();
    }
    if d.is_infinite() {
        return if d > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    let a = d.abs();
    if a == 0.0 || (1.0e-3..1.0e7).contains(&a) {
        format!("{d:?}")
    } else {
        java_scientific(&format!("{d:e}"))
    }
}

/// Rust's `1.5e7` / `1e-4` as Java's `1.5E7` / `1.0E-4`.
fn java_scientific(s: &str) -> String {
    let (mantissa, exp) = s.split_once('e').unwrap_or((s, "0"));
    let mantissa = if mantissa.contains('.') {
        mantissa.to_string()
    } else {
        format!("{mantissa}.0")
    };
    format!("{mantissa}E{exp}")
}

/// `Float.parseFloat`: surrounding whitespace and a trailing `f`/`d` are
/// allowed.
pub fn parse_java_float(s: &str) -> Option<f32> {
    match java_number(s)? {
        "NaN" => Some(f32::NAN),
        "Infinity" | "+Infinity" => Some(f32::INFINITY),
        "-Infinity" => Some(f32::NEG_INFINITY),
        t => t.parse::<f32>().ok(),
    }
}

/// `Double.parseDouble`.
pub fn parse_java_double(s: &str) -> Option<f64> {
    match java_number(s)? {
        "NaN" => Some(f64::NAN),
        "Infinity" | "+Infinity" => Some(f64::INFINITY),
        "-Infinity" => Some(f64::NEG_INFINITY),
        t => t.parse::<f64>().ok(),
    }
}

/// The text Java's float parser reads: trimmed, without a trailing
/// `f`/`d`, and none of the "inf"/"nan" spellings only Rust accepts.
fn java_number(s: &str) -> Option<&str> {
    let t = s.trim_matches(|c: char| c <= ' ');
    let t = t.strip_suffix(['f', 'F', 'd', 'D']).unwrap_or(t);
    if t.ends_with("Infinity") || t == "NaN" {
        return Some(t);
    }
    if t.chars()
        .any(|c| c.is_ascii_alphabetic() && c != 'e' && c != 'E')
    {
        return None;
    }
    Some(t)
}

/// `Integer.parseInt`.
pub fn parse_java_int(s: &str) -> Option<i32> {
    if s.is_empty() || s.starts_with("+-") || s.starts_with("-+") {
        return None;
    }
    s.parse::<i32>().ok()
}

/// `Boolean.parseBoolean`.
pub fn parse_java_bool(s: &str) -> bool {
    s.eq_ignore_ascii_case("true")
}

/// `java.awt.Color.RGBtoHSB`.
pub fn rgb_to_hsb(r: i32, g: i32, b: i32) -> [f32; 3] {
    let cmax = r.max(g).max(b);
    let cmin = r.min(g).min(b);
    let brightness = cmax as f32 / 255.0;
    let saturation = if cmax != 0 {
        (cmax - cmin) as f32 / cmax as f32
    } else {
        0.0
    };
    let hue = if saturation == 0.0 {
        0.0
    } else {
        let d = (cmax - cmin) as f32;
        let redc = (cmax - r) as f32 / d;
        let greenc = (cmax - g) as f32 / d;
        let bluec = (cmax - b) as f32 / d;
        let mut h = if r == cmax {
            bluec - greenc
        } else if g == cmax {
            2.0 + redc - bluec
        } else {
            4.0 + greenc - redc
        } / 6.0;
        if h < 0.0 {
            h += 1.0;
        }
        h
    };
    [hue, saturation, brightness]
}

/// `Color.HSBtoRGB` with the alpha byte Java sets (`0xFF000000 | rgb`).
pub fn hsb_to_argb(hue: f32, saturation: f32, brightness: f32) -> i32 {
    (0xFF00_0000u32 | mc_world::biome::hsb_to_rgb(hue, saturation, brightness)) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_float_strings() {
        assert_eq!(java_float(1.0), "1.0");
        assert_eq!(java_float(0.5), "0.5");
        assert_eq!(java_float(-15.0), "-15.0");
        assert_eq!(java_float(0.0), "0.0");
        assert_eq!(java_float(2.75), "2.75");
        assert_eq!(java_float(0.1), "0.1");
        assert_eq!(java_float(123.456), "123.456");
        assert_eq!(java_float(1.0e7), "1.0E7");
        assert_eq!(java_float(1.5e7), "1.5E7");
        assert_eq!(java_float(1.0e-4), "1.0E-4");
        assert_eq!(java_double(70.0), "70.0");
        assert_eq!(Value::List(vec![1, 2, 3]).java_string(), "[1, 2, 3]");
        assert_eq!(Value::List(vec![]).java_string(), "[]");
        assert_eq!(Value::Int(-2147483648).java_string(), "-2147483648");
    }

    #[test]
    fn java_number_parsing() {
        assert_eq!(parse_java_float("1.0"), Some(1.0));
        assert_eq!(parse_java_float(" 2 "), Some(2.0));
        assert_eq!(parse_java_float("1.5f"), Some(1.5));
        assert_eq!(parse_java_float("1.0E7"), Some(1.0e7));
        assert_eq!(parse_java_float("abc"), None);
        assert_eq!(parse_java_float("inf"), None);
        assert_eq!(parse_java_int("-5"), Some(-5));
        assert_eq!(parse_java_int(" 5"), None);
        assert_eq!(parse_java_int("1.0"), None);
        assert!(parse_java_bool("TRUE"));
        assert!(!parse_java_bool("yes"));
    }

    #[test]
    fn types_follow_the_value_class() {
        assert_eq!(
            Setting::new("a", true).java_type(),
            Some(SettingType::Boolean)
        );
        assert_eq!(Setting::new("a", 1).java_type(), Some(SettingType::Integer));
        assert_eq!(
            Setting::new("a", 1.0f32).java_type(),
            Some(SettingType::Float)
        );
        assert_eq!(
            Setting::new("a", "x").java_type(),
            Some(SettingType::String)
        );
        assert_eq!(
            Setting::choice("a", "x", &["x", "y"]).java_type(),
            Some(SettingType::StringArray)
        );
        assert_eq!(Setting::new("a", Value::List(vec![])).java_type(), None);
        assert_eq!(
            Setting::new("a", Value::List(vec![]))
                .accepted_values(&[1])
                .java_type(),
            Some(SettingType::ArrayList)
        );
    }

    #[test]
    fn hsb_round_trip() {
        let [h, s, b] = rgb_to_hsb(255, 0, 0);
        assert_eq!((h, s, b), (0.0, 1.0, 1.0));
        assert_eq!(hsb_to_argb(h, s, b), 0xFFFF0000u32 as i32);
        let [h, s, b] = rgb_to_hsb(0x2B, 0xA8, 0x36);
        assert_eq!(hsb_to_argb(h, s, b) & 0xFFFFFF, 0x2BA836);
    }
}
