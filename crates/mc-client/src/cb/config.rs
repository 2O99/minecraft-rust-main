//! `config.ConfigManager` and the profile half of `CheatBreaker`: the
//! files under `<gameDir>/config/minionclient-1.7.10/`, in CheatBreaker's
//! own format so either client reads what the other wrote.
//!
//! ```text
//! global.cfg          GlobalSettings, CheatBreaker key bindings, profiles
//! mutes.cfg           muted voice-chat players (kept, unused)
//! default.cfg         created empty, never written
//! profiles/<name>.cfg the mods of one profile
//! ```
//!
//! Sections and lines for things the port lacks (unported mods, staff
//! mods, radio stations, X-ray blocks, voice mutes) are kept as read and
//! written back, so a CheatBreaker profile survives the port.

use super::anchor::GuiAnchor;
use super::mods::JAVA_ORDER;
use super::setting::{
    SettingType, Value, parse_java_bool, parse_java_double, parse_java_float, parse_java_int,
};
use super::{Cb, Owner, Profile};
use std::path::PathBuf;

/// A page of the HUD editor (`modulesElement`, `settingsElement`,
/// `profilesElement`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Modules,
    Settings,
    Profiles,
}

/// What the files hold that the port does not use.
#[derive(Debug, Clone, Default)]
pub(crate) struct Kept {
    /// `FavoriteStations=` (the Dash radio).
    pub favorite_stations: Option<String>,
    /// `XrayBlocks=` (a staff mod's).
    pub xray_blocks: Vec<i32>,
    /// mutes.cfg's lines.
    pub mutes: Vec<String>,
    /// The active profile's sections of mods the port has not built, by
    /// their name in [`JAVA_ORDER`].
    pub sections: Vec<(&'static str, Vec<String>)>,
}

const NL: &str = if cfg!(windows) { "\r\n" } else { "\n" };

/// `BufferedReader.readLine` over a `FileReader`: the file in the
/// platform's charset ([`crate::charset`]), as the files are also written.
fn read_lines(path: &std::path::Path) -> Option<Vec<String>> {
    let text = crate::charset::read(path).ok()?;
    let mut lines: Vec<String> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l).to_string())
        .collect();
    if text.ends_with('\n') {
        lines.pop();
    }
    Some(lines)
}

/// `split("=", 2)`.
fn split2(s: &str) -> Option<(&str, &str)> {
    s.split_once('=')
}

/// `StringUtils.substringAfter`.
fn substring_after<'a>(s: &'a str, sep: &str) -> &'a str {
    s.find(sep).map_or("", |i| &s[i + sep.len()..])
}

/// The `&` colour codes of a profile string as `§` codes
/// (`replaceAll("&([abcdefghijklmrABCDEFGHIJKLMNR0-9])|(&$)", "§$1")`).
pub fn decode_colors(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '&' {
            if let Some(&n) = chars.get(i + 1) {
                if "abcdefghijklmrABCDEFGHIJKLMNR0123456789".contains(n) {
                    out.push('§');
                    out.push(n);
                    i += 2;
                    continue;
                }
            } else {
                out.push('§');
                i += 1;
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

impl Cb {
    pub fn global_cfg(&self) -> PathBuf {
        self.dir.join("global.cfg")
    }

    pub fn profiles_dir(&self) -> PathBuf {
        self.dir.join("profiles")
    }

    pub fn profile_path(&self, name: &str) -> PathBuf {
        self.profiles_dir().join(format!("{name}.cfg"))
    }

    /// `CheatBreaker.loadProfiles`: "default", then every `.cfg` in the
    /// profiles folder.
    pub fn load_profiles(&mut self) {
        self.profiles = vec![Profile::new("default", true)];
        if let Ok(rd) = std::fs::read_dir(self.profiles_dir()) {
            let mut names: Vec<String> = rd
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.ends_with(".cfg"))
                .collect();
            // `File.listFiles` lists in the file system's order; NTFS
            // sorts by name.
            names.sort_by_key(|n| n.to_lowercase());
            for n in names {
                self.profiles
                    .push(Profile::new(&n.replace(".cfg", ""), false));
            }
        }
    }

    /// `createRequiredFiles`.
    fn create_required_files(&self) -> bool {
        if std::fs::create_dir_all(&self.dir).is_err() {
            return false;
        }
        for f in ["default.cfg", "global.cfg"] {
            let p = self.dir.join(f);
            if !p.exists() && std::fs::write(&p, b"").is_err() {
                return false;
            }
        }
        true
    }

    /// `ConfigManager.write`.
    pub fn write_config(&mut self) {
        if self.create_required_files() {
            self.write_global();
            self.write_mutes();
            if let Some(name) = self.active_profile().map(|p| p.name.clone()) {
                self.write_profile(&name);
            }
        }
    }

    /// `ConfigManager.read`.
    pub fn read_config(&mut self) {
        if self.create_required_files() {
            self.read_global();
            self.read_mutes();
            match self.active_profile().map(|p| p.name.clone()) {
                None => self.active = Some(0),
                Some(name) => self.read_profile(&name),
            }
        }
    }

    fn read_mutes(&mut self) {
        let path = self.dir.join("mutes.cfg");
        match read_lines(&path) {
            None => self.write_mutes(),
            Some(lines) => {
                for l in lines {
                    if is_uuid(&l) && !self.kept.mutes.contains(&l) {
                        self.kept.mutes.push(l);
                    }
                }
            }
        }
    }

    fn write_mutes(&self) {
        let mut out = String::new();
        for m in &self.kept.mutes {
            out.push_str(m);
            out.push_str(NL);
        }
        let _ = crate::charset::write(&self.dir.join("mutes.cfg"), &out);
    }

    /// `ConfigManager.readProfile`: "default" resets every mod; a missing
    /// file is written; otherwise the file is read and written back.
    pub fn read_profile(&mut self, name: &str) {
        if name.eq_ignore_ascii_case("default") {
            self.active = Some(0);
            self.kept.sections.clear();
            for i in 0..self.modules.len() {
                let state = self.modules[i].default_state;
                self.set_state(i, state);
                let m = &mut self.modules[i];
                m.was_render_hud = m.default_was_render_hud;
                let anchor = m.default_anchor;
                self.set_anchor(i, anchor);
                let m = &mut self.modules[i];
                m.set_translations(m.default_x_translation, m.default_y_translation);
                let render = m.default_render_hud;
                self.set_render_hud(i, render);
                for si in 0..self.modules[i].settings.len() {
                    let d = self.modules[i].settings.0[si].default.clone();
                    self.set_value_quiet(Owner::Module(i), si, d);
                }
            }
            return;
        }
        let path = self.profile_path(name);
        let _ = std::fs::create_dir_all(self.profiles_dir());
        let Some(lines) = read_lines(&path) else {
            self.write_profile(name);
            return;
        };
        self.kept.sections.clear();
        /// The section the lines go to.
        #[derive(Clone, Copy)]
        enum Current {
            None,
            Module(usize),
            Kept(usize),
        }
        let mut current = Current::None;
        'lines: for line in &lines {
            if line.starts_with('#') || line.is_empty() {
                continue;
            }
            if line.starts_with('[') {
                if let Some(i) = self
                    .modules
                    .iter()
                    .position(|m| format!("[{}]", m.name).eq_ignore_ascii_case(line))
                {
                    current = Current::Module(i);
                } else if let Some(n) = JAVA_ORDER
                    .iter()
                    .find(|n| format!("[{n}]").eq_ignore_ascii_case(line))
                {
                    // A mod named twice gets the lines of both, as in Java.
                    let k = match self.kept.sections.iter().position(|(s, _)| s == n) {
                        Some(k) => k,
                        None => {
                            self.kept.sections.push((n, Vec::new()));
                            self.kept.sections.len() - 1
                        }
                    };
                    current = Current::Kept(k);
                }
                // An unknown section leaves the lines going where they went.
                continue;
            }
            let mi = match current {
                Current::None => continue,
                Current::Kept(k) => {
                    self.kept.sections[k].1.push(line.clone());
                    continue;
                }
                Current::Module(i) => i,
            };
            if let Some(rest) = line.strip_prefix('-') {
                let Some((key, value)) = split2(rest) else {
                    continue;
                };
                match key {
                    "State" => self.set_state(mi, parse_java_bool(value)),
                    "WasRenderHUD" => self.modules[mi].was_render_hud = parse_java_bool(value),
                    "RenderHUD" => self.set_render_hud(mi, parse_java_bool(value)),
                    "Position" => {
                        if self.modules[mi].anchor.is_some()
                            && let Some(a) = GuiAnchor::from_label(value)
                        {
                            self.set_anchor(mi, Some(a));
                        }
                    }
                    "xTranslation" => {
                        if let Some(f) = parse_java_float(value) {
                            self.modules[mi].x_translation = f;
                        }
                    }
                    "yTranslation" => {
                        if let Some(f) = parse_java_float(value) {
                            self.modules[mi].y_translation = f;
                        }
                    }
                    _ => {}
                }
                continue;
            }
            let Some((key, value)) = split2(line) else {
                continue;
            };
            for si in 0..self.modules[mi].settings.len() {
                let s = &self.modules[mi].settings.0[si];
                if s.is_label() || !s.name.eq_ignore_ascii_case(key) {
                    continue;
                }
                let owner = Owner::Module(mi);
                if value.contains("keycode:") {
                    // AutoText's "text;keycode:N;mouse:B".
                    let mut val = "";
                    if value.contains("mouse:") {
                        val = substring_after(value, ";mouse:");
                        self.modules[mi].settings.0[si].has_mouse_bind = true;
                    }
                    let key_s =
                        substring_after(value, ";keycode:").replace(&format!(";mouse:{val}"), "");
                    let text = value.split(';').next().unwrap_or("").to_string();
                    let Some(code) = parse_java_int(&key_s) else {
                        continue 'lines;
                    };
                    if code == 0 && parse_java_bool(val) {
                        self.modules[mi].settings.0[si].has_mouse_bind = false;
                    }
                    self.set_value(owner, si, Value::Str(text));
                    let s = &mut self.modules[mi].settings.0[si];
                    s.key_code = code;
                    s.has_keycode = true;
                    break;
                }
                if s.name.ends_with("Keybind") && value.contains("mouse:") {
                    let mouse = parse_java_bool(substring_after(value, ";mouse:"));
                    let Some(n) = parse_java_int(value.split(';').next().unwrap_or("")) else {
                        continue 'lines;
                    };
                    self.set_value(owner, si, Value::Int(n));
                    self.modules[mi].settings.0[si].has_mouse_bind = mouse;
                    break;
                }
                if self.read_value(owner, si, value, true) {
                    continue 'lines;
                }
            }
        }
        self.write_profile(name);
    }

    /// The typed half of a setting line, for a profile (`in_profile`) or
    /// global.cfg. False when the value failed to parse (Java's exception,
    /// which moves on to the next setting of that name).
    fn read_value(&mut self, owner: Owner, si: usize, value: &str, in_profile: bool) -> bool {
        let s = &self.settings(owner).0[si];
        let Some(ty) = s.java_type() else {
            return false;
        };
        let in_bounds = |n: f64| match (s.min_f(), s.max_f()) {
            (Some(lo), Some(hi)) => Some(n <= hi && n >= lo),
            _ => None,
        };
        match ty {
            SettingType::Boolean => self.set_value(owner, si, Value::Bool(parse_java_bool(value))),
            SettingType::Integer => {
                if value.contains("rainbow") {
                    let Some(n) = parse_java_int(value.split(';').next().unwrap_or("")) else {
                        return false;
                    };
                    self.settings_mut(owner).0[si].rainbow = true;
                    let s = &self.settings(owner).0[si];
                    match (s.min_f(), s.max_f()) {
                        (Some(lo), Some(hi)) if (n as f64) <= hi && (n as f64) >= lo => {}
                        (Some(_), Some(_)) => return true,
                        _ => return false,
                    }
                    self.set_value(owner, si, Value::Int(n));
                } else if in_profile && s.name.ends_with("Keybind") {
                    let Some(n) = parse_java_int(value) else {
                        return false;
                    };
                    self.set_value(owner, si, Value::Int(n));
                } else {
                    let Some(n) = parse_java_int(value) else {
                        return false;
                    };
                    self.settings_mut(owner).0[si].rainbow = false;
                    let s = &self.settings(owner).0[si];
                    match (s.min_f(), s.max_f()) {
                        (Some(lo), Some(hi)) if (n as f64) <= hi && (n as f64) >= lo => {}
                        (Some(_), Some(_)) => return true,
                        _ => return false,
                    }
                    self.set_value(owner, si, Value::Int(n));
                }
            }
            SettingType::Float => {
                let Some(f) = parse_java_float(value) else {
                    return false;
                };
                match in_bounds(f as f64) {
                    None => return false,
                    Some(false) => {}
                    Some(true) => self.set_value(owner, si, Value::Float(f)),
                }
            }
            SettingType::Double => {
                let Some(d) = parse_java_double(value) else {
                    return false;
                };
                match in_bounds(d) {
                    None => return false,
                    Some(false) => {}
                    Some(true) => self.set_value(owner, si, Value::Double(d)),
                }
            }
            SettingType::ArrayList => {
                let cleaned = if in_profile {
                    value.replace(['[', ']', ' '], "")
                } else {
                    value.to_string()
                };
                let mut list = Vec::new();
                for part in cleaned.split(',') {
                    let Some(n) = parse_java_int(part) else {
                        return false;
                    };
                    list.push(n);
                }
                self.set_value(owner, si, Value::List(list));
            }
            SettingType::StringArray => {
                if s.accepted.iter().any(|a| a.eq_ignore_ascii_case(value)) {
                    self.set_value(owner, si, Value::Str(value.to_string()));
                }
            }
            SettingType::String => {
                if !in_profile || s.is_label() {
                    return true;
                }
                let value = match owner {
                    Owner::Module(i) => {
                        super::mods::fix_read_string(self.modules[i].name, &s.name, value)
                    }
                    Owner::Global => value.to_string(),
                };
                self.set_value(owner, si, Value::Str(decode_colors(&value)));
            }
        }
        true
    }

    /// `ConfigManager.writeProfile` (never for "default").
    pub fn write_profile(&self, name: &str) {
        if name.eq_ignore_ascii_case("default") {
            return;
        }
        let _ = std::fs::create_dir_all(self.profiles_dir());
        let _ = crate::charset::write(&self.profile_path(name), &self.profile_text());
    }

    /// The text of a profile file for the mods as they are now.
    pub fn profile_text(&self) -> String {
        let mut w = String::new();
        let mut line = |s: &str| {
            w.push_str(s);
            w.push_str(NL);
        };
        line("################################");
        line("# MC_Client: MODULE SETTINGS");
        line("################################");
        line("");
        for name in JAVA_ORDER {
            if let Some(m) = self.modules.iter().find(|m| m.name == name) {
                line(&format!("[{}]", m.name));
                line(&format!("-State={}", m.enabled));
                line(&format!("-WasRenderHUD={}", m.was_render_hud));
                if let Some(a) = m.anchor {
                    line(&format!("-Position={}", a.label()));
                }
                line(&format!(
                    "-xTranslation={}",
                    super::setting::java_float(m.x_translation)
                ));
                line(&format!(
                    "-yTranslation={}",
                    super::setting::java_float(m.y_translation)
                ));
                line(&format!("-RenderHUD={}", m.render_hud));
                for s in m.settings.iter() {
                    if let Some(comments) = super::mods::comments_before(m.name, &s.name) {
                        for c in comments {
                            line(c);
                        }
                    }
                    if s.is_label() {
                        continue;
                    }
                    let v = s.value.java_string();
                    let ty = s.java_type();
                    if ty == Some(SettingType::String) {
                        let mut text = v;
                        if s.has_keycode {
                            text.push_str(&format!(";keycode:{}", s.key_code));
                        }
                        if s.has_mouse_bind {
                            text.push_str(";mouse:true");
                        }
                        line(&format!("{}={}", s.name, text.replace('§', "&")));
                    } else if ty == Some(SettingType::Integer)
                        && s.name.ends_with("Keybind")
                        && s.name.contains("Toggle")
                    {
                        let mouse = if s.has_mouse_bind { ";mouse:true" } else { "" };
                        line(&format!("{}={v}{mouse}", s.name));
                    } else if s.rainbow {
                        line(&format!("{}={v};rainbow", s.name));
                    } else {
                        line(&format!("{}={v}", s.name));
                    }
                }
                line("");
            } else if let Some((n, lines)) = self.kept.sections.iter().find(|(n, _)| *n == name) {
                line(&format!("[{n}]"));
                for l in lines {
                    line(l);
                }
                line("");
            }
        }
        w
    }

    /// The value `readProfile` gives `setting` of a mod the port has not
    /// built, from the active profile: that of the last line of that name
    /// (ignoring case) in the mod's kept section whose value `accepts`
    /// takes (a choice setting takes only its `acceptedStringValues`).
    /// `None` when no line does: the setting keeps its default. The mod's
    /// own lines (`-State=`, ...) are not settings.
    pub fn kept_value(
        &self,
        module: &str,
        setting: &str,
        accepts: impl Fn(&str) -> bool,
    ) -> Option<&str> {
        let (_, lines) = self.kept.sections.iter().find(|(n, _)| *n == module)?;
        lines
            .iter()
            .rev()
            .filter(|l| !l.starts_with('-'))
            .filter_map(|l| split2(l))
            .find(|&(k, v)| k.eq_ignore_ascii_case(setting) && accepts(v))
            .map(|(_, v)| v)
    }

    /// The `State` of a mod the port has not built, from the active
    /// profile: its last `-State=` line (`Boolean.parseBoolean`, the key's
    /// case kept as `readProfile`'s `switch` wants it). `None` when the
    /// section has none: the mod keeps its default state.
    pub fn kept_state(&self, module: &str) -> Option<bool> {
        let (_, lines) = self.kept.sections.iter().find(|(n, _)| *n == module)?;
        lines
            .iter()
            .rev()
            .filter_map(|l| l.strip_prefix('-'))
            .filter_map(split2)
            .find(|&(k, _)| k == "State")
            .map(|(_, v)| parse_java_bool(v))
    }

    /// `Setting.setValue` on a setting of a mod the port has not built: on
    /// the default profile the change starts a new profile first
    /// (`updateSettingValue`); then the mod's kept section holds the line
    /// `writeProfile` writes for it, where the first line read for it was
    /// (or at the end), and the section is added if the profile had none.
    pub fn set_kept_value(&mut self, module: &'static str, setting: &str, value: &str) {
        debug_assert!(
            JAVA_ORDER.contains(&module) && self.module(module).is_none(),
            "{module} is not a mod the port only keeps"
        );
        if self.active_profile().is_some_and(|p| p.name == "default") {
            self.create_new_profile();
        }
        let k = match self.kept.sections.iter().position(|(n, _)| *n == module) {
            Some(k) => k,
            None => {
                self.kept.sections.push((module, Vec::new()));
                self.kept.sections.len() - 1
            }
        };
        let lines = &mut self.kept.sections[k].1;
        let is_setting = |l: &String| {
            !l.starts_with('-') && split2(l).is_some_and(|(n, _)| n.eq_ignore_ascii_case(setting))
        };
        let at = lines.iter().position(is_setting);
        lines.retain(|l| !is_setting(l));
        lines.insert(at.unwrap_or(lines.len()), format!("{setting}={value}"));
    }

    /// `ConfigManager.redGlobalConfig`.
    pub fn read_global(&mut self) {
        let path = self.global_cfg();
        let Some(lines) = read_lines(&path) else {
            self.write_global();
            return;
        };
        'lines: for l in &lines {
            if l.starts_with('#') || l.is_empty() {
                continue;
            }
            let Some((key, value)) = split2(l) else {
                continue;
            };
            if key.eq_ignore_ascii_case("FavoriteColors") {
                for c in value.split(',') {
                    if let Some(n) = parse_java_int(c) {
                        self.favourite_colors.push(n);
                    }
                }
                continue;
            }
            if key.eq_ignore_ascii_case("FavoriteStations") {
                self.kept.favorite_stations = Some(value.to_string());
                continue;
            }
            if key.eq_ignore_ascii_case("XrayBlocks") {
                self.kept.xray_blocks.clear();
                for c in value.split(',') {
                    if let Some(n) = parse_java_int(c) {
                        self.kept.xray_blocks.push(n);
                    }
                }
                continue;
            }
            if key.starts_with("key_") {
                if let Some(n) = parse_java_int(value) {
                    for (desc, code) in &mut self.key_codes {
                        if key.eq_ignore_ascii_case(&format!("key_{desc}")) {
                            *code = n;
                        }
                    }
                }
                continue;
            }
            if key.eq_ignore_ascii_case("ProfileIndexes") {
                for part in value.split("][") {
                    let part = part.replacen('[', "", 1);
                    let Some((pname, idx)) = part.split_once(',') else {
                        continue;
                    };
                    if let Some(n) = parse_java_int(idx) {
                        for p in &mut self.profiles {
                            if n != 0 && p.name.eq_ignore_ascii_case(pname) {
                                p.index = n;
                            }
                        }
                    }
                }
                continue;
            }
            if key.eq_ignore_ascii_case("ActiveProfile") {
                let _ = std::fs::create_dir_all(self.profiles_dir());
                if !self.profile_path(value).exists() {
                    continue;
                }
                let found = self
                    .profiles
                    .iter()
                    .rposition(|p| value.eq_ignore_ascii_case(&p.name));
                if let Some(i) = found
                    && !self.profiles[i].name.eq_ignore_ascii_case("default")
                {
                    self.active = Some(i);
                }
                continue;
            }
            for si in 0..self.global.len() {
                let s = &self.global.0[si];
                if s.is_label() || !s.name.eq_ignore_ascii_case(key) {
                    continue;
                }
                if self.read_value(Owner::Global, si, value, false) {
                    continue 'lines;
                }
            }
        }
        self.write_global();
    }

    /// `ConfigManager.writeGlobalConfig`.
    pub fn write_global(&self) {
        let _ = crate::charset::write(&self.global_cfg(), &self.global_text());
    }

    /// The text of global.cfg.
    pub fn global_text(&self) -> String {
        let mut w = String::new();
        let mut line = |s: &str| {
            w.push_str(s);
            w.push_str(NL);
        };
        line("################################");
        line("# MC_Client: GLOBAL SETTINGS");
        line("################################");
        line("");
        if let Some(p) = self.active_profile()
            && p.name != "default"
        {
            line(&format!("ActiveProfile={}", p.name));
        }
        for s in self.global.iter() {
            if s.is_label() {
                continue;
            }
            if s.rainbow {
                line(&format!("{}={};rainbow", s.name, s.value.java_string()));
            } else {
                line(&format!("{}={}", s.name, s.value.java_string()));
            }
        }
        for (desc, code) in &self.key_codes {
            line(&format!("key_{desc}={code}"));
        }
        if !self.favourite_colors.is_empty() {
            let c: Vec<String> = self
                .favourite_colors
                .iter()
                .map(|c| c.to_string())
                .collect();
            line(&format!("FavoriteColors={}", c.join(",")));
        }
        if let Some(s) = &self.kept.favorite_stations
            && !s.is_empty()
        {
            line(&format!("FavoriteStations={s}"));
        }
        let x: Vec<String> = self
            .kept
            .xray_blocks
            .iter()
            .map(|c| c.to_string())
            .collect();
        line(&format!("XrayBlocks={}", x.join(",")));
        let mut p = String::from("ProfileIndexes=");
        for pr in &self.profiles {
            p.push_str(&format!("[{},{}]", pr.name, pr.index));
        }
        line(&p);
        w
    }
}

fn is_uuid(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    parts.len() == 5
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 16 && p.chars().all(|c| c.is_ascii_hexdigit()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cb::mods::{PACK_TWEAKS, PARTICLES};
    use mc_render::ClearGlass;

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "mc-client-cb-{name}-{}-{}",
            std::process::id(),
            crate::cb::setting::nano_time()
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn colour_codes_decode_like_the_regex() {
        assert_eq!(decode_colors("&aHi &zx &"), "§aHi &zx §");
        assert_eq!(decode_colors("a&&b"), "a&§b");
        assert_eq!(decode_colors("&R&9"), "§R§9");
    }

    #[test]
    fn a_fresh_game_dir_gets_the_files_and_the_default_profile() {
        let dir = temp_dir("fresh");
        let mut cb = Cb::new(&dir);
        cb.load();
        let cfg = dir.join("config").join("minionclient-1.7.10");
        assert!(cfg.join("default.cfg").exists());
        assert!(cfg.join("mutes.cfg").exists());
        assert_eq!(cb.active, Some(0));
        assert_eq!(cb.profiles, vec![Profile::new("default", true)]);
        let text = std::fs::read_to_string(cfg.join("global.cfg")).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "################################");
        assert_eq!(lines[1], "# MC_Client: GLOBAL SETTINGS");
        assert_eq!(lines[3], "");
        assert_eq!(lines[4], "Show Debug Output=false");
        assert!(lines.contains(&"Radio Volume=85"));
        assert!(lines.contains(&"Slow chunk loading=70.0"));
        assert!(lines.contains(&"List Background color=-2147483648"));
        assert!(lines.contains(&"Emote Radial color=-2144128179"));
        assert!(lines.contains(&"key_Open Menu=54"));
        assert!(lines.contains(&"key_Emote=48"));
        assert!(lines.contains(&"XrayBlocks="));
        assert_eq!(*lines.last().unwrap(), "ProfileIndexes=[default,0]");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn changing_a_setting_on_default_starts_profile_1() {
        let dir = temp_dir("newprofile");
        let mut cb = Cb::new(&dir);
        cb.load();
        let i = cb.module_index(PARTICLES).unwrap();
        cb.set_state(i, true);
        assert_eq!(cb.active_profile().unwrap().name, "Profile 1");
        assert!(cb.profiles_changed);
        let profile = cb.profile_path("Profile 1");
        // Written before the change, as createNewProfile runs first.
        let text = std::fs::read_to_string(&profile).unwrap();
        assert!(
            text.contains("[Particles]\r\n-State=false")
                || text.contains("[Particles]\n-State=false")
        );
        cb.write_config();
        let text = std::fs::read_to_string(&profile).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        let at = lines.iter().position(|l| *l == "[Particles]").unwrap();
        assert_eq!(
            &lines[at..at + 14],
            &[
                "[Particles]",
                "-State=true",
                "-WasRenderHUD=false",
                "-xTranslation=0.0",
                "-yTranslation=0.0",
                "-RenderHUD=true",
                "Scale=1.0",
                "GUI Scale=Global",
                "Toggle Mod Keybind=0",
                "Toggle HUD Keybind=0",
                "Temp Toggle HUD Keybind=0",
                "Show Sprinting Particles=true",
                "Show Block Breaking Particles=true",
                "Show When Damaged=Override",
            ]
        );
        let global = std::fs::read_to_string(cb.global_cfg()).unwrap();
        assert!(global.contains("ActiveProfile=Profile 1"));
        assert!(global.contains("ProfileIndexes=[default,0][Profile 1,0]"));
        // A second new profile would be "Profile 11".
        assert_eq!(cb.new_profile_name("Profile 1"), "Profile 11");

        // Read back in a new client.
        let mut cb2 = Cb::new(&dir);
        cb2.load();
        assert_eq!(cb2.active_profile().unwrap().name, "Profile 1");
        assert!(cb2.module(PARTICLES).unwrap().enabled);
        // The mods on by default registered in their constructors
        // (setDefaultState), Particles when the profile turned it on.
        let mut order: Vec<usize> = (0..cb2.modules.len())
            .filter(|&j| cb2.modules[j].default_state)
            .collect();
        order.push(i);
        assert_eq!(cb2.event_order, order);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn profile_lines_are_read_with_java_rules() {
        let dir = temp_dir("read");
        let mut cb = Cb::new(&dir);
        cb.load();
        let pdir = cb.profiles_dir();
        std::fs::create_dir_all(&pdir).unwrap();
        // A mod the port lacks (a staff mod, now every player mod is in).
        let unported = *JAVA_ORDER.iter().find(|n| cb.module(n).is_none()).unwrap();
        let before_particles = JAVA_ORDER.iter().position(|n| *n == unported)
            < JAVA_ORDER.iter().position(|n| *n == PARTICLES);
        std::fs::write(
            pdir.join("PvP.cfg"),
            format!(
                "# comment\n\
                 [particles]\n\
                 -State=TRUE\n\
                 -Position=LEFT_TOP\n\
                 -xTranslation=3.5\n\
                 Scale=2.0\n\
                 gui scale=large\n\
                 Sharpness Multiplier=0.5\n\
                 Crit Multiplier=abc\n\
                 Toggle Mod Keybind=3;mouse:true\n\
                 Instant Splash Opacity=0.001\n\
                 [{unported}]\n\
                 -State=true\n\
                 Box Size=18.0\n\
                 [Unknown Thing]\n\
                 Weird=1\n"
            ),
        )
        .unwrap();
        std::fs::write(
            cb.global_cfg(),
            "ActiveProfile=PvP\n\
             Dark Mode=true\n\
             Main Menu FPS=1000\n\
             Mod Scale=small\n\
             Snapping Strength=4\n\
             Default color=-16711936;rainbow\n\
             key_Open Menu=157\n\
             FavoriteColors=1,x,-2\n\
             FavoriteStations=Hits,Chill\n\
             XrayBlocks=14,56\n\
             ProfileIndexes=[PvP,3][default,0]\n",
        )
        .unwrap();
        let mut cb = Cb::new(&dir);
        cb.load();
        assert_eq!(cb.active_profile().unwrap().name, "PvP");
        // Only entries before the last parse: the last keeps its "]" and
        // fails, as in Java.
        assert_eq!(cb.profiles[1].index, 3);
        let g = &cb.global;
        assert!(g.bool("Dark Mode"));
        assert_eq!(g.int("Main Menu FPS"), 90, "out of range keeps the default");
        assert_eq!(g.str("Mod Scale"), "small", "the file's spelling is kept");
        assert_eq!(g.float("Snapping Strength"), 4.0);
        assert_eq!(g.int("Default color"), -16711936);
        assert!(g.get("Default color").rainbow);
        assert_eq!(cb.key_codes[0], ("Open Menu".to_string(), 157));
        assert_eq!(cb.favourite_colors, vec![1, -2]);
        let m = cb.module(PARTICLES).unwrap();
        assert!(m.enabled);
        assert_eq!(m.anchor, None, "a mod without an anchor ignores -Position");
        assert_eq!(m.x_translation, 3.5);
        assert_eq!(m.settings.float("Scale"), 1.0, "2.0 is above the maximum");
        assert_eq!(m.settings.str("GUI Scale"), "large");
        assert_eq!(m.settings.float("Sharpness Multiplier"), 0.5);
        assert_eq!(m.settings.float("Crit Multiplier"), 1.0);
        assert_eq!(m.settings.int("Toggle Mod Keybind"), 3);
        assert!(m.settings.get("Toggle Mod Keybind").has_mouse_bind);
        assert_eq!(m.settings.float("Instant Splash Opacity"), 100.0);

        // Written back: the unported mod's section survives, in Java's
        // place; the unknown section's line went to that mod, as in Java.
        let text = std::fs::read_to_string(cb.profile_path("PvP")).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        let section = format!("[{unported}]");
        let ks = lines.iter().position(|l| *l == section).unwrap();
        let pa = lines.iter().position(|l| *l == "[Particles]").unwrap();
        assert_eq!(ks < pa, before_particles);
        assert_eq!(
            &lines[ks..ks + 5],
            &[
                section.as_str(),
                "-State=true",
                "Box Size=18.0",
                "Weird=1",
                ""
            ]
        );
        assert!(lines.contains(&"Toggle Mod Keybind=3;mouse:true"));
        assert!(lines.contains(&"GUI Scale=large"));
        let global = std::fs::read_to_string(cb.global_cfg()).unwrap();
        assert!(global.contains("Default color=-16711936;rainbow"));
        assert!(global.contains("FavoriteStations=Hits,Chill"));
        assert!(global.contains("XrayBlocks=14,56"));
        assert!(global.contains("FavoriteColors=1,-2"));
        assert!(global.contains("key_Open Menu=157"));

        // Switching to "default" resets the mods without a new profile.
        cb.read_profile("default");
        assert_eq!(cb.active, Some(0));
        let m = cb.module(PARTICLES).unwrap();
        assert!(!m.enabled && m.x_translation == 0.0);
        assert_eq!(m.settings.str("GUI Scale"), "Global");
        assert_eq!(cb.profiles.len(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A string setting beyond ASCII, as the Java client writes it
    /// (`FileWriter`: the platform's charset), is read and written back the
    /// same way.
    #[test]
    fn profiles_are_read_and_written_in_javas_charset() {
        use crate::cb::mods::{TOGGLE_SPRINT, toggle_sprint::SNEAKING_STRING};
        let dir = temp_dir("charset");
        let mut cb = Cb::new(&dir);
        cb.load();
        std::fs::create_dir_all(cb.profiles_dir()).unwrap();
        let platform = crate::charset::Charset::platform();
        std::fs::write(
            cb.profile_path("PvP"),
            platform.encode("[ToggleSprint]\nSneaking String=&cAgachado (ação)\n"),
        )
        .unwrap();
        std::fs::write(cb.global_cfg(), "ActiveProfile=PvP\n").unwrap();
        let mut cb = Cb::new(&dir);
        cb.load();
        assert_eq!(cb.active_profile().unwrap().name, "PvP");
        let m = cb.module(TOGGLE_SPRINT).unwrap();
        assert_eq!(m.settings.str(SNEAKING_STRING), "§cAgachado (ação)");
        let written = std::fs::read(cb.profile_path("PvP")).unwrap();
        let line = platform.encode("Sneaking String=&cAgachado (ação)");
        assert!(written.windows(line.len()).any(|w| w == line.as_slice()));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The `[Pack Tweaks]` section of a profile.
    fn pack_tweaks_section(text: &str) -> Vec<&str> {
        let lines: Vec<&str> = text.lines().collect();
        let at = lines.iter().position(|l| *l == "[Pack Tweaks]").unwrap();
        lines[at + 1..]
            .iter()
            .take_while(|l| !l.starts_with('['))
            .copied()
            .collect()
    }

    #[test]
    fn pack_tweaks_are_read_and_written_as_a_mod() {
        let dir = temp_dir("packtweaks");
        let mut cb = Cb::new(&dir);
        cb.load();
        std::fs::create_dir_all(cb.profiles_dir()).unwrap();
        std::fs::write(
            cb.profile_path("PvP"),
            "[Pack Tweaks]\n\
             -State=false\n\
             Scale=1.0\n\
             Clear Glass=REGULAR\n\
             Colored String=true\n\
             Colored String Color=-65536\n\
             Vignette Type=Static\n\
             Vignette Opacity=40.0\n",
        )
        .unwrap();
        std::fs::write(cb.global_cfg(), "ActiveProfile=PvP\n").unwrap();
        let mut cb = Cb::new(&dir);
        cb.load();
        assert_eq!(cb.active_profile().unwrap().name, "PvP");
        assert_eq!(cb.clear_glass(), "REGULAR");
        assert_eq!(
            ClearGlass::from_setting(cb.clear_glass()),
            ClearGlass::Regular
        );
        assert!(cb.colored_string());
        let pt = cb.pack_tweaks();
        assert!(!pt.enabled);
        assert_eq!(pt.vignette, crate::cb::pack_tweaks::VignetteType::Static);
        assert_eq!(pt.vignette_opacity, 0.4);

        // The resource-pack buttons. Not on the default profile, so no
        // new one.
        cb.cycle_clear_glass();
        cb.toggle_colored_string();
        assert_eq!(cb.clear_glass(), "ALL");
        assert!(!cb.colored_string());
        assert_eq!(cb.profiles.len(), 2);
        cb.write_config();
        let text = std::fs::read_to_string(cb.profile_path("PvP")).unwrap();
        let sections = text.lines().filter(|l| *l == "[Pack Tweaks]");
        assert_eq!(sections.count(), 1);
        let section = pack_tweaks_section(&text);
        for line in [
            "-State=false",
            "Clear Glass=ALL",
            "Colored String=false",
            "Colored String Color=-65536",
            "Vignette Type=Static",
            "Vignette Opacity=40.0",
            "Show Inventory Tooltips=true",
        ] {
            assert!(section.contains(&line), "{line} in {section:?}");
        }

        // Read back in a new client; "default" has the defaults.
        let mut cb = Cb::new(&dir);
        cb.load();
        assert_eq!(ClearGlass::from_setting(cb.clear_glass()), ClearGlass::All);
        assert!(!cb.colored_string());
        cb.read_profile("default");
        assert_eq!((cb.clear_glass(), cb.colored_string()), ("OFF", false));
        assert_eq!(
            cb.pack_tweaks(),
            crate::cb::pack_tweaks::PackTweaks::default()
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn fire_on_entities_follows_pack_tweaks_and_its_setting() {
        let dir = temp_dir("packtweaks-fire");
        let mut cb = Cb::new(&dir);
        cb.load();
        // The default profile: the mod on (setDefaultState(true)) and the
        // setting on.
        assert!(cb.module(PACK_TWEAKS).unwrap().enabled);
        assert!(cb.fire_on_entities());
        std::fs::create_dir_all(cb.profiles_dir()).unwrap();
        for (lines, fire) in [
            ("-State=true\nFire on Entities=false\n", false),
            // The mod off: always drawn.
            ("-State=false\nFire on Entities=false\n", true),
            // No setting line keeps the default, on.
            ("-State=true\nScale=1.0\n", true),
        ] {
            cb.read_profile("default");
            std::fs::write(cb.profile_path("PvP"), format!("[Pack Tweaks]\n{lines}")).unwrap();
            cb.read_profile("PvP");
            assert_eq!(cb.fire_on_entities(), fire, "{lines:?}");
        }
        cb.read_profile("default");
        assert!(cb.fire_on_entities());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_pack_tweak_on_the_default_profile_starts_profile_1() {
        let dir = temp_dir("packtweaks-default");
        let mut cb = Cb::new(&dir);
        cb.load();
        assert_eq!((cb.clear_glass(), cb.colored_string()), ("OFF", false));
        cb.cycle_clear_glass();
        assert_eq!(cb.active_profile().unwrap().name, "Profile 1");
        assert!(cb.profiles_changed);
        // Written before the change, as createNewProfile runs first.
        let text = std::fs::read_to_string(cb.profile_path("Profile 1")).unwrap();
        assert!(pack_tweaks_section(&text).contains(&"Clear Glass=OFF"));
        assert_eq!(cb.clear_glass(), "REGULAR");
        cb.cycle_clear_glass();
        cb.cycle_clear_glass();
        assert_eq!(cb.clear_glass(), "OFF", "the first after the last");
        cb.cycle_clear_glass();
        cb.toggle_colored_string();
        assert_eq!(cb.profiles.len(), 2);
        cb.write_config();

        // The section in Java's place among the mods.
        let text = std::fs::read_to_string(cb.profile_path("Profile 1")).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        let at = lines.iter().position(|l| *l == "[Pack Tweaks]").unwrap();
        let particles = lines.iter().position(|l| *l == "[Particles]").unwrap();
        let perspective = lines.iter().position(|l| *l == "[Perspective]").unwrap();
        assert!(particles < at && at < perspective);
        let section = pack_tweaks_section(&text);
        assert!(section.contains(&"Clear Glass=REGULAR"));
        assert!(section.contains(&"Colored String=true"));
        let mut cb = Cb::new(&dir);
        cb.load();
        assert_eq!(cb.active_profile().unwrap().name, "Profile 1");
        assert_eq!(
            ClearGlass::from_setting(cb.clear_glass()),
            ClearGlass::Regular
        );
        assert!(cb.colored_string());
        let _ = std::fs::remove_dir_all(dir);
    }
}
