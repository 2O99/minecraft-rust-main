//! `GameSettings`: `options.txt` in the game directory.
//!
//! Lines are `key:value`. Known options are parsed into typed fields; every
//! other line (key bindings, OptiFine options, stream settings) is kept
//! verbatim so saving never loses what another client wrote.

use crate::of_options::{self, OfVal};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The typed subset of `options.txt` the port uses.
#[derive(Debug, Clone, PartialEq)]
pub struct GameSettings {
    pub invert_mouse: bool,
    pub mouse_sensitivity: f32,
    /// Field of view in degrees (stored as `(fov − 70) / 40`).
    pub fov: f32,
    pub gamma: f32,
    pub render_distance: u32,
    /// 0 = auto, 1 small, 2 normal, 3 large.
    pub gui_scale: u32,
    pub particles: u32,
    pub view_bobbing: bool,
    pub max_fps: u32,
    pub difficulty: u32,
    pub fancy_graphics: bool,
    /// 0 off, 1 minimum, 2 maximum.
    pub ambient_occlusion: u32,
    pub clouds: bool,
    pub language: String,
    /// `resourcePacks`: the selected packs' file names, lowest priority
    /// first.
    pub resource_packs: Vec<String>,
    pub last_server: String,
    pub chat_visibility: u32,
    pub chat_colors: bool,
    pub chat_links: bool,
    pub chat_links_prompt: bool,
    pub chat_opacity: f32,
    pub fullscreen: bool,
    pub vsync: bool,
    pub advanced_item_tooltips: bool,
    pub pause_on_lost_focus: bool,
    pub show_cape: bool,
    pub held_item_tooltips: bool,
    pub chat_height_focused: f32,
    pub chat_height_unfocused: f32,
    pub chat_scale: f32,
    pub chat_width: f32,
    pub mipmap_levels: u32,
    pub force_unicode_font: bool,
    pub saturation: f32,
    pub anaglyph: bool,
    pub advanced_opengl: bool,
    pub fbo_enable: bool,
    pub snooper_enabled: bool,
    pub touchscreen: bool,
    pub anisotropic_filtering: u32,
    /// OptiFine options from `optionsof.txt`, keyed by their file key
    /// (see [`of_options::FIELDS`]); always holds every field.
    pub of: BTreeMap<&'static str, OfVal>,
    /// `ofFullscreenMode`: "Default" or a display mode such as "1920x1080".
    pub of_fullscreen_mode: String,
    /// `optionsof.txt` lines the port does not interpret.
    pub of_other: BTreeMap<String, String>,
    /// `soundCategory_<name>` volumes.
    pub sound_levels: BTreeMap<String, f32>,
    /// Lines the port does not interpret, kept in order of first appearance.
    pub other: BTreeMap<String, String>,
}

impl Default for GameSettings {
    fn default() -> Self {
        let mut sound_levels = BTreeMap::new();
        for c in [
            "master", "music", "record", "weather", "block", "hostile", "neutral", "player",
            "ambient",
        ] {
            sound_levels.insert(c.to_string(), 1.0);
        }
        GameSettings {
            invert_mouse: false,
            mouse_sensitivity: 0.5,
            fov: 70.0,
            gamma: 0.0,
            render_distance: 12,
            gui_scale: 0,
            particles: 0,
            view_bobbing: true,
            // Unlimited (`FRAMERATE_MAX`) with VSync off, as OptiFine's
            // "Reset Video Settings" leaves them, rather than vanilla's
            // 120 with VSync: the frame rate is not capped by default.
            max_fps: crate::options::FRAMERATE_MAX as u32,
            difficulty: 2,
            fancy_graphics: true,
            ambient_occlusion: 2,
            clouds: true,
            language: "en_US".into(),
            resource_packs: Vec::new(),
            last_server: String::new(),
            chat_visibility: 0,
            chat_colors: true,
            chat_links: true,
            chat_links_prompt: true,
            chat_opacity: 1.0,
            fullscreen: false,
            vsync: false,
            advanced_item_tooltips: false,
            pause_on_lost_focus: true,
            show_cape: true,
            held_item_tooltips: true,
            chat_height_focused: 1.0,
            chat_height_unfocused: 0.443_662_03,
            chat_scale: 1.0,
            chat_width: 1.0,
            mipmap_levels: 4,
            force_unicode_font: false,
            saturation: 0.0,
            anaglyph: false,
            advanced_opengl: false,
            fbo_enable: true,
            snooper_enabled: true,
            touchscreen: false,
            anisotropic_filtering: 1,
            of: of_options::FIELDS
                .iter()
                .map(|f| (f.key, of_options::default_value(f)))
                .collect(),
            of_fullscreen_mode: "Default".into(),
            of_other: BTreeMap::new(),
            sound_levels,
            other: BTreeMap::new(),
        }
    }
}

fn parse_bool(v: &str) -> Option<bool> {
    match v {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

impl GameSettings {
    pub fn path(game_dir: &Path) -> PathBuf {
        game_dir.join("options.txt")
    }

    /// `loadOptions`; a missing or unreadable file gives the defaults. Both
    /// files are read as `FileReader` reads them, in the platform's charset
    /// ([`crate::charset`]).
    pub fn load(game_dir: &Path) -> Self {
        let mut s = crate::charset::read(&Self::path(game_dir))
            .map(|s| Self::parse(&s))
            .unwrap_or_default();
        if let Ok(text) = crate::charset::read(&Self::of_path(game_dir)) {
            s.parse_of(&text);
        }
        s
    }

    /// OptiFine's `optionsof.txt`.
    pub fn of_path(game_dir: &Path) -> PathBuf {
        game_dir.join("optionsof.txt")
    }

    /// `loadOfOptions`: the OptiFine options, clamped as OptiFine does;
    /// unknown lines are kept verbatim.
    pub fn parse_of(&mut self, text: &str) {
        for line in text.lines() {
            let Some((k, v)) = line.split_once(':') else {
                continue;
            };
            if k == "ofRenderDistanceChunks" {
                if let Ok(x) = v.trim().parse::<i32>() {
                    self.render_distance = x.clamp(2, 32) as u32;
                }
            } else if k == "ofFullscreenMode" {
                self.of_fullscreen_mode = v.to_string();
            } else if let Some(f) = of_options::field(k) {
                if let Some(val) = of_options::parse(f, v) {
                    self.of.insert(f.key, val);
                }
            } else {
                self.of_other.insert(k.to_string(), v.to_string());
            }
        }
    }

    /// `saveOfOptions` text, in the reference client's order.
    pub fn of_text(&self) -> String {
        let mut out = format!("ofRenderDistanceChunks:{}\n", self.render_distance);
        for f in &of_options::FIELDS {
            if f.key == "ofFastMath" {
                out.push_str(&format!("ofFullscreenMode:{}\n", self.of_fullscreen_mode));
            }
            let v = self.of.get(f.key).copied().unwrap_or(f.default);
            out.push_str(&format!("{}:{}\n", f.key, of_options::format(v)));
        }
        for (k, v) in &self.of_other {
            out.push_str(&format!("{k}:{v}\n"));
        }
        out
    }

    fn of_get(&self, key: &str) -> OfVal {
        // Read every frame: the table of fields only for one not set.
        if let Some(&v) = self.of.get(key) {
            return v;
        }
        of_options::field(key)
            .unwrap_or_else(|| panic!("unknown OptiFine option {key}"))
            .default
    }

    /// An integer OptiFine option (`ofClouds`, …).
    pub fn of_int(&self, key: &str) -> i32 {
        match self.of_get(key) {
            OfVal::Int(i) => i,
            OfVal::Float(f) => f as i32,
            OfVal::Bool(b) => b as i32,
        }
    }

    pub fn of_bool(&self, key: &str) -> bool {
        matches!(self.of_get(key), OfVal::Bool(true))
    }

    pub fn of_float(&self, key: &str) -> f32 {
        match self.of_get(key) {
            OfVal::Float(f) => f,
            OfVal::Int(i) => i as f32,
            OfVal::Bool(b) => b as i32 as f32,
        }
    }

    pub fn set_of(&mut self, key: &str, v: OfVal) {
        let f = of_options::field(key).unwrap_or_else(|| panic!("unknown OptiFine option {key}"));
        self.of.insert(f.key, v);
    }

    /// `resetSettings` ("Reset Video Settings" on the Other page). Shader
    /// state lives in `optionsshaders.txt` and is reset by its owner.
    pub fn reset_settings(&mut self) {
        let d = GameSettings::default();
        self.render_distance = 8;
        self.view_bobbing = true;
        self.anaglyph = false;
        self.advanced_opengl = false;
        self.max_fps = crate::options::FRAMERATE_MAX as u32;
        self.vsync = false;
        self.mipmap_levels = 4;
        self.anisotropic_filtering = 1;
        self.fancy_graphics = true;
        self.ambient_occlusion = 2;
        self.clouds = true;
        self.fov = 70.0;
        self.gamma = 0.0;
        self.gui_scale = 0;
        self.particles = 0;
        self.held_item_tooltips = true;
        self.of = d.of;
        self.of_fullscreen_mode = d.of_fullscreen_mode;
    }

    /// `getSoundLevel` (the stored level, without the master volume).
    pub fn sound_level(&self, category: &str) -> f32 {
        self.sound_levels.get(category).copied().unwrap_or(1.0)
    }

    pub fn set_sound_level(&mut self, category: &str, v: f32) {
        self.sound_levels.insert(category.to_string(), v);
    }

    pub fn parse(text: &str) -> Self {
        let mut s = GameSettings::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once(':') else {
                continue;
            };
            if !s.apply(k, v) {
                s.other.insert(k.to_string(), v.to_string());
            }
        }
        s
    }

    /// Apply one option; false when the key is not one of the typed ones
    /// (or its value does not parse, which vanilla also ignores).
    fn apply(&mut self, k: &str, v: &str) -> bool {
        let f = || v.parse::<f32>().ok();
        let u = || v.parse::<u32>().ok();
        let b = || parse_bool(v);
        macro_rules! set {
            ($field:expr, $val:expr) => {
                match $val {
                    Some(x) => {
                        $field = x;
                        true
                    }
                    None => false,
                }
            };
        }
        if let Some(cat) = k.strip_prefix("soundCategory_") {
            return match f() {
                Some(x) => {
                    self.sound_levels.insert(cat.to_string(), x);
                    true
                }
                None => false,
            };
        }
        match k {
            "invertYMouse" => set!(self.invert_mouse, b()),
            "mouseSensitivity" => set!(self.mouse_sensitivity, f()),
            "fov" => set!(self.fov, f().map(|x| x * 40.0 + 70.0)),
            "gamma" => set!(self.gamma, f()),
            "renderDistance" => set!(self.render_distance, u()),
            "guiScale" => set!(self.gui_scale, u()),
            "particles" => set!(self.particles, u()),
            "bobView" => set!(self.view_bobbing, b()),
            "maxFps" => set!(self.max_fps, u()),
            "difficulty" => set!(self.difficulty, u()),
            "fancyGraphics" => set!(self.fancy_graphics, b()),
            "ao" => set!(
                self.ambient_occlusion,
                match v {
                    "true" => Some(2),
                    "false" => Some(0),
                    _ => u(),
                }
            ),
            "clouds" => set!(self.clouds, b()),
            "lang" => set!(self.language, Some(v.to_string())),
            "resourcePacks" => set!(
                self.resource_packs,
                serde_json::from_str::<Vec<String>>(v).ok()
            ),
            "lastServer" => set!(self.last_server, Some(v.to_string())),
            "chatVisibility" => set!(self.chat_visibility, u()),
            "chatColors" => set!(self.chat_colors, b()),
            "chatLinks" => set!(self.chat_links, b()),
            "chatLinksPrompt" => set!(self.chat_links_prompt, b()),
            "chatOpacity" => set!(self.chat_opacity, f()),
            "fullscreen" => set!(self.fullscreen, b()),
            "enableVsync" => set!(self.vsync, b()),
            "advancedItemTooltips" => set!(self.advanced_item_tooltips, b()),
            "pauseOnLostFocus" => set!(self.pause_on_lost_focus, b()),
            "showCape" => set!(self.show_cape, b()),
            "heldItemTooltips" => set!(self.held_item_tooltips, b()),
            "chatHeightFocused" => set!(self.chat_height_focused, f()),
            "chatHeightUnfocused" => set!(self.chat_height_unfocused, f()),
            "chatScale" => set!(self.chat_scale, f()),
            "chatWidth" => set!(self.chat_width, f()),
            "mipmapLevels" => set!(self.mipmap_levels, u()),
            "forceUnicodeFont" => set!(self.force_unicode_font, b()),
            "saturation" => set!(self.saturation, f()),
            "anaglyph3d" => set!(self.anaglyph, b()),
            "advancedOpengl" => set!(self.advanced_opengl, b()),
            "fboEnable" => set!(self.fbo_enable, b()),
            "snooperEnabled" => set!(self.snooper_enabled, b()),
            "touchscreen" => set!(self.touchscreen, b()),
            "anisotropicFiltering" => set!(self.anisotropic_filtering, u()),
            _ => false,
        }
    }

    /// `saveOptions` text.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        let mut line = |k: &str, v: String| {
            out.push_str(k);
            out.push(':');
            out.push_str(&v);
            out.push('\n');
        };
        line("invertYMouse", self.invert_mouse.to_string());
        line("mouseSensitivity", self.mouse_sensitivity.to_string());
        line("fov", ((self.fov - 70.0) / 40.0).to_string());
        line("gamma", self.gamma.to_string());
        line(
            "renderDistance",
            self.render_distance.clamp(2, 16).to_string(),
        );
        line("guiScale", self.gui_scale.to_string());
        line("particles", self.particles.to_string());
        line("bobView", self.view_bobbing.to_string());
        line("maxFps", self.max_fps.to_string());
        line("difficulty", self.difficulty.to_string());
        line("fancyGraphics", self.fancy_graphics.to_string());
        line("ao", self.ambient_occlusion.to_string());
        line("clouds", self.clouds.to_string());
        line(
            "resourcePacks",
            serde_json::to_string(&self.resource_packs).unwrap_or_else(|_| "[]".into()),
        );
        line("lastServer", self.last_server.clone());
        line("lang", self.language.clone());
        line("chatVisibility", self.chat_visibility.to_string());
        line("chatColors", self.chat_colors.to_string());
        line("chatLinks", self.chat_links.to_string());
        line("chatLinksPrompt", self.chat_links_prompt.to_string());
        line("chatOpacity", self.chat_opacity.to_string());
        line("fullscreen", self.fullscreen.to_string());
        line("enableVsync", self.vsync.to_string());
        line(
            "advancedItemTooltips",
            self.advanced_item_tooltips.to_string(),
        );
        line("pauseOnLostFocus", self.pause_on_lost_focus.to_string());
        line("showCape", self.show_cape.to_string());
        line("heldItemTooltips", self.held_item_tooltips.to_string());
        line("chatHeightFocused", self.chat_height_focused.to_string());
        line(
            "chatHeightUnfocused",
            self.chat_height_unfocused.to_string(),
        );
        line("chatScale", self.chat_scale.to_string());
        line("chatWidth", self.chat_width.to_string());
        line("mipmapLevels", self.mipmap_levels.to_string());
        line("forceUnicodeFont", self.force_unicode_font.to_string());
        line("saturation", self.saturation.to_string());
        line("anaglyph3d", self.anaglyph.to_string());
        line("advancedOpengl", self.advanced_opengl.to_string());
        line("fboEnable", self.fbo_enable.to_string());
        line("snooperEnabled", self.snooper_enabled.to_string());
        line("touchscreen", self.touchscreen.to_string());
        line(
            "anisotropicFiltering",
            self.anisotropic_filtering.to_string(),
        );
        for (k, v) in &self.other {
            line(k, v.clone());
        }
        for (k, v) in &self.sound_levels {
            line(&format!("soundCategory_{k}"), v.to_string());
        }
        out
    }

    /// `saveOptions` and `saveOfOptions`, written as `FileWriter` writes
    /// them, in the platform's charset.
    pub fn save(&self, game_dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(game_dir)?;
        crate::charset::write(&Self::path(game_dir), &self.to_text())?;
        self.save_of(game_dir)
    }

    /// `saveOfOptions`: `optionsof.txt` alone.
    pub fn save_of(&self, game_dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(game_dir)?;
        crate::charset::write(&Self::of_path(game_dir), &self.of_text())
    }

    /// `getSoundLevel`, including the master volume.
    pub fn volume(&self, category: &str) -> f32 {
        let master = self.sound_levels.get("master").copied().unwrap_or(1.0);
        let c = if category == "master" {
            1.0
        } else {
            self.sound_levels.get(category).copied().unwrap_or(1.0)
        };
        master * c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_typed_and_keeps_unknown_options() {
        let s = GameSettings::parse(
            "fov:0.25\nguiScale:2\nlang:pt_BR\nkey_key.jump:57\nsoundCategory_music:0.5\nbad line\nfancyGraphics:false\n",
        );
        assert_eq!(s.fov, 80.0);
        assert_eq!(s.gui_scale, 2);
        assert_eq!(s.language, "pt_BR");
        assert!(!s.fancy_graphics);
        assert_eq!(s.other.get("key_key.jump").map(String::as_str), Some("57"));
        assert_eq!(s.volume("music"), 0.5);
    }

    #[test]
    fn round_trips_through_text() {
        let mut s = GameSettings {
            render_distance: 8,
            last_server: "mc.example.net:25565".into(),
            ..Default::default()
        };
        s.other.insert("key_key.attack".into(), "-100".into());
        let back = GameSettings::parse(&s.to_text());
        assert_eq!(back, s);
    }

    #[test]
    fn optifine_options_round_trip() {
        let mut s = GameSettings::default();
        s.parse_of(
            "ofAoLevel:3.0
ofDynamicLights:2
ofFogType:1
",
        );
        assert_eq!(s.of_float("ofAoLevel"), 1.0, "clamped");
        assert_eq!(s.of_int("ofDynamicLights"), 2);
        assert!(
            s.of_text()
                .starts_with("ofRenderDistanceChunks:12\nofFogType:1\nofFogStart:0.8\n")
        );
        assert!(
            s.of_text()
                .contains("ofFullscreenMode:Default\nofFastMath:false\n")
        );
        let mut back = GameSettings::default();
        back.parse_of(&s.of_text());
        assert_eq!(back, s);
    }

    #[test]
    fn missing_file_gives_defaults() {
        let s = GameSettings::load(Path::new("definitely/not/a/dir"));
        assert_eq!(s, GameSettings::default());
    }

    /// A file the Java client wrote (`FileWriter`: the platform's charset)
    /// and one the port wrote in UTF-8 before read the same; saving writes
    /// the platform's charset again.
    #[test]
    fn options_are_read_and_written_in_javas_charset() {
        let dir =
            std::env::temp_dir().join(format!("mc-client-options-charset-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let text = "renderDistance:4\nresourcePacks:[\"! #§cFaZe.zip\"]\nkey_key.attack:-100\n";
        let platform = crate::charset::Charset::platform();
        for bytes in [platform.encode(text), text.as_bytes().to_vec()] {
            std::fs::write(GameSettings::path(&dir), bytes).unwrap();
            let s = GameSettings::load(&dir);
            assert_eq!(s.resource_packs, vec!["! #§cFaZe.zip".to_string()]);
            assert_eq!(s.render_distance, 4);
            assert_eq!(
                s.other.get("key_key.attack").map(String::as_str),
                Some("-100")
            );
        }
        let s = GameSettings::load(&dir);
        s.save(&dir).unwrap();
        assert_eq!(
            std::fs::read(GameSettings::path(&dir)).unwrap(),
            platform.encode(&s.to_text())
        );
        assert_eq!(GameSettings::load(&dir), s);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
