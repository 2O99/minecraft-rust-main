//! The ShadersMod configuration (`shadersmod.client.Shaders`): the
//! `optionsshaders.txt` properties, the `shaderpacks` listing and the
//! rule that decides whether a pack is loaded (`Config.isShaders`).
//!
//! Only the configuration is ported here. The GLSL pipeline that renders
//! with a loaded pack is not (see `docs/COMPATIBILITY.md`), so a selected
//! pack is remembered and reported as loaded but the world is drawn by the
//! normal renderer.

use crate::of_options::java_float;
use std::path::{Path, PathBuf};

/// `Shaders.packNameNone`.
pub const PACK_NONE: &str = "OFF";
/// `Shaders.packNameDefault`.
pub const PACK_DEFAULT: &str = "(internal)";
/// `Shaders.shaderpacksdirname`.
pub const PACKS_DIR: &str = "shaderpacks";
/// `Shaders.optionsfilename`.
pub const OPTIONS_FILE: &str = "optionsshaders.txt";

/// `EnumShaderOption`, in declaration order (the GUI button ids are these
/// ordinals).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShaderOpt {
    Antialiasing,
    NormalMap,
    SpecularMap,
    RenderResMul,
    ShadowResMul,
    HandDepthMul,
    CloudShadow,
    OldHandLight,
    OldLighting,
    ShaderPack,
    TweakBlockDamage,
    ShadowClipFrustrum,
    TexMinFilB,
    TexMinFilN,
    TexMinFilS,
    TexMagFilB,
    TexMagFilN,
    TexMagFilS,
}

impl ShaderOpt {
    pub const ALL: [ShaderOpt; 18] = [
        ShaderOpt::Antialiasing,
        ShaderOpt::NormalMap,
        ShaderOpt::SpecularMap,
        ShaderOpt::RenderResMul,
        ShaderOpt::ShadowResMul,
        ShaderOpt::HandDepthMul,
        ShaderOpt::CloudShadow,
        ShaderOpt::OldHandLight,
        ShaderOpt::OldLighting,
        ShaderOpt::ShaderPack,
        ShaderOpt::TweakBlockDamage,
        ShaderOpt::ShadowClipFrustrum,
        ShaderOpt::TexMinFilB,
        ShaderOpt::TexMinFilN,
        ShaderOpt::TexMinFilS,
        ShaderOpt::TexMagFilB,
        ShaderOpt::TexMagFilN,
        ShaderOpt::TexMagFilS,
    ];

    /// The ordinal, used as the button id.
    pub fn id(self) -> i32 {
        Self::ALL.iter().position(|o| *o == self).unwrap_or(0) as i32
    }

    pub fn from_id(id: i32) -> Option<ShaderOpt> {
        usize::try_from(id)
            .ok()
            .and_then(|i| Self::ALL.get(i).copied())
    }

    /// `getPropertyKey`.
    pub fn property_key(self) -> &'static str {
        use ShaderOpt::*;
        match self {
            Antialiasing => "antialiasingLevel",
            NormalMap => "normalMapEnabled",
            SpecularMap => "specularMapEnabled",
            RenderResMul => "renderResMul",
            ShadowResMul => "shadowResMul",
            HandDepthMul => "handDepthMul",
            CloudShadow => "cloudShadow",
            OldHandLight => "oldHandLight",
            OldLighting => "oldLighting",
            ShaderPack => "shaderPack",
            TweakBlockDamage => "tweakBlockDamage",
            ShadowClipFrustrum => "shadowClipFrustrum",
            TexMinFilB => "TexMinFilB",
            TexMinFilN => "TexMinFilN",
            TexMinFilS => "TexMinFilS",
            TexMagFilB => "TexMagFilB",
            TexMagFilN => "TexMagFilN",
            TexMagFilS => "TexMagFilS",
        }
    }

    /// `getValueDefault`.
    pub fn value_default(self) -> &'static str {
        use ShaderOpt::*;
        match self {
            Antialiasing => "0",
            NormalMap | SpecularMap | CloudShadow | ShadowClipFrustrum => "true",
            RenderResMul | ShadowResMul => "1.0",
            HandDepthMul => "0.125",
            OldHandLight | OldLighting => "default",
            ShaderPack => "",
            TweakBlockDamage => "false",
            TexMinFilB | TexMinFilN | TexMinFilS | TexMagFilB | TexMagFilN | TexMagFilS => "0",
        }
    }

    /// `getResourceKey`: the translation key of the button name and, with
    /// `.tooltip.N`, of its tooltip lines.
    pub fn resource_key(self) -> String {
        format!("of.options.shaders.{}", self.enum_name())
    }

    fn enum_name(self) -> &'static str {
        use ShaderOpt::*;
        match self {
            Antialiasing => "ANTIALIASING",
            NormalMap => "NORMAL_MAP",
            SpecularMap => "SPECULAR_MAP",
            RenderResMul => "RENDER_RES_MUL",
            ShadowResMul => "SHADOW_RES_MUL",
            HandDepthMul => "HAND_DEPTH_MUL",
            CloudShadow => "CLOUD_SHADOW",
            OldHandLight => "OLD_HAND_LIGHT",
            OldLighting => "OLD_LIGHTING",
            ShaderPack => "SHADER_PACK",
            TweakBlockDamage => "TWEAK_BLOCK_DAMAGE",
            ShadowClipFrustrum => "SHADOW_CLIP_FRUSTRUM",
            TexMinFilB => "TEX_MIN_FIL_B",
            TexMinFilN => "TEX_MIN_FIL_N",
            TexMinFilS => "TEX_MIN_FIL_S",
            TexMagFilB => "TEX_MAG_FIL_B",
            TexMagFilN => "TEX_MAG_FIL_N",
            TexMagFilS => "TEX_MAG_FIL_S",
        }
    }
}

/// `PropertyDefaultTrueFalse`: "default", "true" or "false".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DefaultTrueFalse {
    #[default]
    Default,
    True,
    False,
}

impl DefaultTrueFalse {
    const VALUES: [&'static str; 3] = ["default", "true", "false"];

    /// `setPropertyValue`: an unknown value gives the default.
    pub fn parse(s: &str) -> Self {
        match Self::VALUES.iter().position(|v| *v == s) {
            Some(1) => Self::True,
            Some(2) => Self::False,
            _ => Self::Default,
        }
    }

    pub fn property_value(self) -> &'static str {
        Self::VALUES[self as usize]
    }

    /// `nextValue`.
    pub fn next(self) -> Self {
        match self {
            Self::Default => Self::True,
            Self::True => Self::False,
            Self::False => Self::Default,
        }
    }
}

/// `GuiShaders.QUALITY_MULTIPLIERS` / `_NAMES`.
/// (`0.70710677F` and `1.4142135F` in the reference are these constants.)
pub const QUALITY_MULTIPLIERS: [f32; 5] = [
    0.5,
    std::f32::consts::FRAC_1_SQRT_2,
    1.0,
    std::f32::consts::SQRT_2,
    2.0,
];
pub const QUALITY_MULTIPLIER_NAMES: [&str; 5] = ["0.5x", "0.7x", "1x", "1.5x", "2x"];
/// `GuiShaders.HAND_DEPTH_VALUES` / `_NAMES`.
pub const HAND_DEPTH_VALUES: [f32; 3] = [0.0625, 0.125, 0.25];
pub const HAND_DEPTH_NAMES: [&str; 3] = ["0.5x", "1x", "2x"];

/// `GuiShaders.getValueIndex`: the first value not below `val`.
pub fn value_index(val: f32, values: &[f32]) -> usize {
    values
        .iter()
        .position(|v| *v >= val)
        .unwrap_or(values.len() - 1)
}

/// The step `GuiShaders.actionPerformed` takes through a value table:
/// forwards, or backwards with Shift, wrapping.
pub fn step_value(val: f32, values: &[f32], back: bool) -> f32 {
    let i = value_index(val, values);
    let n = values.len();
    values[if back { (i + n - 1) % n } else { (i + 1) % n }]
}

/// The `Shaders.config*` fields.
#[derive(Debug, Clone, PartialEq)]
pub struct ShaderConfig {
    pub antialiasing_level: i32,
    pub normal_map: bool,
    pub specular_map: bool,
    pub render_res_mul: f32,
    pub shadow_res_mul: f32,
    pub hand_depth_mul: f32,
    pub cloud_shadow: bool,
    pub old_hand_light: DefaultTrueFalse,
    pub old_lighting: DefaultTrueFalse,
    /// `currentshadername`.
    pub current_shader_name: String,
    pub tweak_block_damage: bool,
    pub shadow_clip_frustrum: bool,
    pub tex_min_fil_b: i32,
    pub tex_min_fil_n: i32,
    pub tex_min_fil_s: i32,
    pub tex_mag_fil_b: i32,
    /// `shadersConfig`: every property in file order, unknown ones kept.
    props: Vec<(String, String)>,
}

impl Default for ShaderConfig {
    /// The static initialisers of `Shaders`.
    fn default() -> Self {
        ShaderConfig {
            antialiasing_level: 0,
            normal_map: true,
            specular_map: true,
            render_res_mul: 1.0,
            shadow_res_mul: 1.0,
            hand_depth_mul: 0.125,
            cloud_shadow: false,
            old_hand_light: DefaultTrueFalse::Default,
            old_lighting: DefaultTrueFalse::Default,
            current_shader_name: String::new(),
            tweak_block_damage: false,
            shadow_clip_frustrum: true,
            tex_min_fil_b: 0,
            tex_min_fil_n: 0,
            tex_min_fil_s: 0,
            tex_mag_fil_b: 0,
            props: Vec::new(),
        }
    }
}

fn parse_int(s: &str, d: i32) -> i32 {
    s.trim().parse().unwrap_or(d)
}

fn parse_float(s: &str, d: f32) -> f32 {
    s.trim().parse().unwrap_or(d)
}

/// `Config.parseBoolean`: `Boolean.parseBoolean` of the trimmed text.
fn parse_bool(s: &str) -> bool {
    s.trim().eq_ignore_ascii_case("true")
}

impl ShaderConfig {
    /// `Shaders.loadConfig`: create `shaderpacks`, read the properties
    /// (writing the file when it is missing) and apply them. The file is
    /// read and written as `FileReader` / `FileWriter` do, in the
    /// platform's charset ([`crate::charset`]).
    pub fn load(game_dir: &Path) -> Self {
        let packs = packs_dir(game_dir);
        if !packs.exists()
            && let Err(e) = std::fs::create_dir(&packs)
        {
            tracing::error!(
                "Failed to open the shaderpacks directory: {}: {e}",
                packs.display()
            );
        }
        let mut c = ShaderConfig::default();
        c.set_prop(ShaderOpt::ShaderPack.property_key(), "");
        let file = game_dir.join(OPTIONS_FILE);
        match crate::charset::read(&file) {
            Ok(text) => {
                for (k, v) in parse_properties(&text) {
                    c.set_prop(&k, &v);
                }
            }
            Err(_) => c.store(game_dir),
        }
        for o in ShaderOpt::ALL {
            let v = c
                .prop(o.property_key())
                .unwrap_or(o.value_default())
                .to_string();
            c.set(o, &v);
        }
        c
    }

    fn prop(&self, key: &str) -> Option<&str> {
        self.props
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    /// `Properties.setProperty` on a `PropertiesOrdered`: a new key goes
    /// last, an existing one keeps its place.
    fn set_prop(&mut self, key: &str, val: &str) {
        match self.props.iter_mut().find(|(k, _)| k == key) {
            Some(p) => p.1 = val.to_string(),
            None => self.props.push((key.to_string(), val.to_string())),
        }
    }

    /// `setEnumShaderOption`, with its quirks: the three `TexMagFil`
    /// options all land in `configTexMagFilB`.
    pub fn set(&mut self, o: ShaderOpt, s: &str) {
        use ShaderOpt::*;
        match o {
            Antialiasing => self.antialiasing_level = parse_int(s, 0),
            NormalMap => self.normal_map = parse_bool(s),
            SpecularMap => self.specular_map = parse_bool(s),
            RenderResMul => self.render_res_mul = parse_float(s, 1.0),
            ShadowResMul => self.shadow_res_mul = parse_float(s, 1.0),
            HandDepthMul => self.hand_depth_mul = parse_float(s, 0.125),
            CloudShadow => self.cloud_shadow = parse_bool(s),
            OldHandLight => self.old_hand_light = DefaultTrueFalse::parse(s),
            OldLighting => self.old_lighting = DefaultTrueFalse::parse(s),
            ShaderPack => self.current_shader_name = s.to_string(),
            TweakBlockDamage => self.tweak_block_damage = parse_bool(s),
            ShadowClipFrustrum => self.shadow_clip_frustrum = parse_bool(s),
            TexMinFilB => self.tex_min_fil_b = parse_int(s, 0),
            TexMinFilN => self.tex_min_fil_n = parse_int(s, 0),
            TexMinFilS => self.tex_min_fil_s = parse_int(s, 0),
            TexMagFilB | TexMagFilN | TexMagFilS => self.tex_mag_fil_b = parse_int(s, 0),
        }
    }

    /// `getEnumShaderOption`.
    pub fn get(&self, o: ShaderOpt) -> String {
        use ShaderOpt::*;
        match o {
            Antialiasing => self.antialiasing_level.to_string(),
            NormalMap => self.normal_map.to_string(),
            SpecularMap => self.specular_map.to_string(),
            RenderResMul => java_float(self.render_res_mul),
            ShadowResMul => java_float(self.shadow_res_mul),
            HandDepthMul => java_float(self.hand_depth_mul),
            CloudShadow => self.cloud_shadow.to_string(),
            OldHandLight => self.old_hand_light.property_value().into(),
            OldLighting => self.old_lighting.property_value().into(),
            ShaderPack => self.current_shader_name.clone(),
            TweakBlockDamage => self.tweak_block_damage.to_string(),
            ShadowClipFrustrum => self.shadow_clip_frustrum.to_string(),
            TexMinFilB => self.tex_min_fil_b.to_string(),
            TexMinFilN => self.tex_min_fil_n.to_string(),
            TexMinFilS => self.tex_min_fil_s.to_string(),
            TexMagFilB | TexMagFilN | TexMagFilS => self.tex_mag_fil_b.to_string(),
        }
    }

    /// The `optionsshaders.txt` text `storeConfig` writes (`comment` is the
    /// `#` date line `Properties.store` starts with).
    pub fn properties_text(&mut self, comment: &str) -> String {
        for o in ShaderOpt::ALL {
            let v = self.get(o);
            self.set_prop(o.property_key(), &v);
        }
        let mut out = format!("#{comment}\n");
        for (k, v) in &self.props {
            out.push_str(&escape(k, true));
            out.push('=');
            out.push_str(&escape(v, false));
            out.push('\n');
        }
        out
    }

    /// `Shaders.storeConfig`.
    pub fn store(&mut self, game_dir: &Path) {
        let text = self.properties_text(&java_date_now());
        if let Err(e) = crate::charset::write(&game_dir.join(OPTIONS_FILE), &text) {
            tracing::error!("Error saving configuration: {e}");
        }
    }

    /// `Shaders.setShaderPack`.
    pub fn set_shader_pack(&mut self, name: &str) {
        self.current_shader_name = name.to_string();
        self.set_prop(ShaderOpt::ShaderPack.property_key(), name);
    }

    /// `Shaders.nextAntialiasingLevel`: off, FXAA 2x, FXAA 4x.
    pub fn next_antialiasing_level(&mut self) {
        let mut l = (self.antialiasing_level + 2) / 2 * 2;
        if l > 4 {
            l = 0;
        }
        self.antialiasing_level = l.clamp(0, 4);
    }

    /// `Shaders.shaderPackLoaded` after `loadShaderPack` (and so
    /// `Config.isShaders`): a pack is named, exists as a folder or a
    /// `.zip`, and neither antialiasing nor anisotropic filtering is on.
    pub fn pack_loaded(&self, game_dir: &Path, aa_level: i32, anisotropic: u32) -> bool {
        let name = self
            .prop(ShaderOpt::ShaderPack.property_key())
            .unwrap_or(PACK_DEFAULT);
        if name.is_empty() || name == PACK_NONE || aa_level > 0 || anisotropic > 1 {
            return false;
        }
        if name == PACK_DEFAULT {
            return true;
        }
        let f = packs_dir(game_dir).join(name);
        f.is_dir() || (f.is_file() && name.to_lowercase().ends_with(".zip"))
    }
}

/// `Shaders.shaderpacksdir`.
pub fn packs_dir(game_dir: &Path) -> PathBuf {
    game_dir.join(PACKS_DIR)
}

/// `Shaders.listOfShaders`: "OFF", "(internal)", then every folder with a
/// `shaders` sub-folder (except `debug`) and every `.zip`, in directory
/// order.
pub fn list_of_shaders(game_dir: &Path) -> Vec<String> {
    let mut list = vec![PACK_NONE.to_string(), PACK_DEFAULT.to_string()];
    let dir = packs_dir(game_dir);
    if !dir.exists() {
        let _ = std::fs::create_dir(&dir);
    }
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return list;
    };
    let mut entries: Vec<_> = entries.flatten().collect();
    // `File.listFiles` on Windows returns names in the file system's
    // (case-insensitive alphabetical) order.
    entries.sort_by_key(|e| e.file_name().to_string_lossy().to_lowercase());
    for e in entries {
        let name = e.file_name().to_string_lossy().into_owned();
        let path = e.path();
        if path.is_dir() {
            if name != "debug" && path.join("shaders").is_dir() {
                list.push(name);
            }
        } else if path.is_file() && name.to_lowercase().ends_with(".zip") {
            list.push(name);
        }
    }
    list
}

/// `Properties.load`: `key=value`, `key:value` or `key value` lines,
/// `#`/`!` comments, backslash escapes and continuation lines.
pub fn parse_properties(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut lines = text.lines();
    while let Some(first) = lines.next() {
        let mut line = first.trim_start().to_string();
        if line.is_empty() || line.starts_with('#') || line.starts_with('!') {
            continue;
        }
        // An odd number of trailing backslashes continues the line.
        while line.chars().rev().take_while(|c| *c == '\\').count() % 2 == 1 {
            line.pop();
            match lines.next() {
                Some(next) => line.push_str(next.trim_start()),
                None => break,
            }
        }
        let chars: Vec<char> = line.chars().collect();
        let mut i = 0;
        let mut key_end = chars.len();
        while i < chars.len() {
            match chars[i] {
                '\\' => i += 2,
                '=' | ':' | ' ' | '\t' | '\u{c}' => {
                    key_end = i;
                    break;
                }
                _ => i += 1,
            }
        }
        let key_end = key_end.min(chars.len());
        let mut v = key_end;
        while v < chars.len() && matches!(chars[v], ' ' | '\t' | '\u{c}') {
            v += 1;
        }
        if v < chars.len() && matches!(chars[v], '=' | ':') {
            v += 1;
        }
        while v < chars.len() && matches!(chars[v], ' ' | '\t' | '\u{c}') {
            v += 1;
        }
        let key: String = chars[..key_end].iter().collect();
        let value: String = chars[v.min(chars.len())..].iter().collect();
        out.push((unescape(&key), unescape(&value)));
    }
    out
}

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('f') => out.push('\u{c}'),
            Some('u') => {
                let hex: String = it.by_ref().take(4).collect();
                if let Some(ch) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    out.push(ch);
                }
            }
            Some(o) => out.push(o),
            None => {}
        }
    }
    out
}

/// `Properties.saveConvert` for a `Writer` (no `\u` escaping).
fn escape(s: &str, key: bool) -> String {
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        match c {
            ' ' if i == 0 || key => out.push_str("\\ "),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\u{c}' => out.push_str("\\f"),
            '=' | ':' | '#' | '!' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

/// `new Date().toString()` in UTC: `Sun Nov 15 12:34:56 UTC 2026`.
pub fn java_date_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    java_date(secs)
}

fn java_date(secs: i64) -> String {
    const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let days = secs.div_euclid(86_400);
    let tod = secs.rem_euclid(86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{} {} {:02} {:02}:{:02}:{:02} UTC {}",
        DAYS[days.rem_euclid(7) as usize],
        MONTHS[(m - 1) as usize],
        d,
        tod / 3600,
        tod % 3600 / 60,
        tod % 60,
        y
    )
}

static GPU_INFO: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// Record the graphics adapter line the Shaders screen shows (the
/// reference prints `GL_VERSION, GL_VENDOR, GL_RENDERER`).
pub fn set_gpu_info(info: String) {
    let _ = GPU_INFO.set(info);
}

pub fn gpu_info() -> &'static str {
    GPU_INFO.get().map_or("", String::as_str)
}

/// The PCI vendor id as the vendor name drivers report.
pub fn vendor_name(id: u32) -> String {
    match id {
        0x10DE => "NVIDIA Corporation".into(),
        0x1002 | 0x1022 => "ATI Technologies Inc.".into(),
        0x8086 => "Intel".into(),
        0x106B => "Apple".into(),
        0x5143 => "Qualcomm".into(),
        0x13B5 => "ARM".into(),
        0 => "unknown vendor".into(),
        other => format!("vendor 0x{other:04X}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mc-shaders-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn new_file_is_written_in_property_order() {
        let d = temp_dir("new");
        let mut c = ShaderConfig::load(&d);
        assert!(d.join(PACKS_DIR).is_dir());
        assert_eq!(c.current_shader_name, "");
        let text = c.properties_text("Sun Nov 15 00:00:00 UTC 2026");
        let body: Vec<_> = text.lines().skip(1).collect();
        assert_eq!(body[0], "shaderPack=");
        assert_eq!(body[1], "antialiasingLevel=0");
        assert_eq!(body[4], "renderResMul=1.0");
        assert_eq!(body[6], "handDepthMul=0.125");
        assert_eq!(
            body[7], "cloudShadow=false",
            "the static field, not the enum default"
        );
        assert_eq!(body.len(), 18);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn load_keeps_file_order_and_quirks() {
        let d = temp_dir("load");
        std::fs::write(
            d.join(OPTIONS_FILE),
            "#c\nfoo=bar\nshaderPack=Sildurs.zip\nTexMagFilS=1\noldLighting=true\nrenderResMul=2.0\n",
        )
        .unwrap();
        let mut c = ShaderConfig::load(&d);
        assert_eq!(c.current_shader_name, "Sildurs.zip");
        assert_eq!(
            c.tex_mag_fil_b, 1,
            "TexMagFilS is read into configTexMagFilB"
        );
        assert_eq!(c.old_lighting, DefaultTrueFalse::True);
        assert_eq!(c.render_res_mul, 2.0);
        let text = c.properties_text("x");
        let body: Vec<_> = text.lines().skip(1).collect();
        assert_eq!(
            &body[..4],
            [
                "shaderPack=Sildurs.zip",
                "foo=bar",
                "TexMagFilS=1",
                "oldLighting=true"
            ]
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A pack name beyond ASCII, as the Java client writes it (`FileWriter`,
    /// the platform's charset): read, and the file left as it was.
    #[test]
    fn a_file_in_javas_charset_is_read_not_replaced() {
        let d = temp_dir("charset");
        let platform = crate::charset::Charset::platform();
        let bytes = platform.encode("#c\nshaderPack=§bSEUS Café.zip\nrenderResMul=2.0\n");
        std::fs::write(d.join(OPTIONS_FILE), &bytes).unwrap();
        let mut c = ShaderConfig::load(&d);
        assert_eq!(c.current_shader_name, "§bSEUS Café.zip");
        assert_eq!(c.render_res_mul, 2.0);
        assert_eq!(std::fs::read(d.join(OPTIONS_FILE)).unwrap(), bytes);
        c.store(&d);
        let written = std::fs::read(d.join(OPTIONS_FILE)).unwrap();
        let text = c.properties_text("x");
        let body = text.split_once('\n').unwrap().1;
        assert!(written.ends_with(&platform.encode(body)));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn packs_are_listed_and_loaded_like_shaders() {
        let d = temp_dir("list");
        let p = packs_dir(&d);
        std::fs::create_dir_all(p.join("Pack A/shaders")).unwrap();
        std::fs::create_dir_all(p.join("debug/shaders")).unwrap();
        std::fs::create_dir_all(p.join("empty")).unwrap();
        std::fs::write(p.join("b.ZIP"), b"").unwrap();
        std::fs::write(p.join("notes.txt"), b"").unwrap();
        assert_eq!(
            list_of_shaders(&d),
            ["OFF", "(internal)", "b.ZIP", "Pack A"]
        );

        let mut c = ShaderConfig::load(&d);
        assert!(!c.pack_loaded(&d, 0, 1), "empty name");
        c.set_shader_pack("Pack A");
        assert!(c.pack_loaded(&d, 0, 1));
        assert!(!c.pack_loaded(&d, 2, 1), "blocked by antialiasing");
        assert!(!c.pack_loaded(&d, 0, 4), "blocked by anisotropic filtering");
        c.set_shader_pack(PACK_DEFAULT);
        assert!(c.pack_loaded(&d, 0, 1));
        c.set_shader_pack(PACK_NONE);
        assert!(!c.pack_loaded(&d, 0, 1));
        c.set_shader_pack("missing");
        assert!(!c.pack_loaded(&d, 0, 1));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn cycles_match_gui_shaders() {
        let mut c = ShaderConfig::default();
        c.next_antialiasing_level();
        assert_eq!(c.antialiasing_level, 2);
        c.next_antialiasing_level();
        assert_eq!(c.antialiasing_level, 4);
        c.next_antialiasing_level();
        assert_eq!(c.antialiasing_level, 0);
        assert_eq!(
            step_value(1.0, &QUALITY_MULTIPLIERS, false),
            std::f32::consts::SQRT_2
        );
        assert_eq!(step_value(0.5, &QUALITY_MULTIPLIERS, true), 2.0);
        assert_eq!(step_value(0.25, &HAND_DEPTH_VALUES, false), 0.0625);
        assert_eq!(value_index(3.0, &QUALITY_MULTIPLIERS), 4);
        assert_eq!(java_float(std::f32::consts::FRAC_1_SQRT_2), "0.70710677");
        assert_eq!(DefaultTrueFalse::False.next(), DefaultTrueFalse::Default);
    }

    #[test]
    fn properties_round_trip_escapes() {
        let p = parse_properties("# c\n! c\n a\\ b = x\\:y \\\n  z\nk:v\nonly\n");
        assert_eq!(
            p,
            [
                ("a b".into(), "x:y z".into()),
                ("k".into(), "v".into()),
                ("only".into(), String::new())
            ]
        );
        assert_eq!(escape("a b=c", true), "a\\ b\\=c");
        assert_eq!(escape(" x:y", false), "\\ x\\:y");
    }

    #[test]
    fn dates_print_like_java() {
        assert_eq!(java_date(0), "Thu Jan 01 00:00:00 UTC 1970");
        assert_eq!(java_date(1_794_744_000), "Sun Nov 15 12:00:00 UTC 2026");
    }
}
