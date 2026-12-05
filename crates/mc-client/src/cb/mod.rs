//! CheatBreaker's mod system (`com.cheatbreaker.client.module`,
//! `config` and the parts of `CheatBreaker` that own them).
//!
//! [`Cb`] holds `GlobalSettings`, the mods (`ModuleManager.playerMods`, the
//! ported ones), the profiles and the order the mods' events were
//! registered in (`EventBus`). The game calls into it where CheatBreaker
//! fires its events: [`Cb::tick`] (`TickEvent`), [`Cb::key_pressed`]
//! (`KeyboardEvent`), [`Cb::mouse_pressed`] (`ClickEvent`) and
//! [`hud::draw`] (`PreviewDrawEvent` / `GuiDrawEvent`).

pub mod anchor;
pub mod config;
pub mod cosmetics;
pub mod cosmetics_sync;
pub mod crosshair;
pub mod glint;
pub mod global;
pub mod hit_color;
pub mod hud;
pub mod mods;
pub mod module;
pub mod motion_blur;
pub mod pack_tweaks;
pub mod particles;
pub mod perspective;
pub mod setting;
pub mod whitelist;

use anchor::GuiAnchor;
use module::{HIDE_KEYBIND, Module, TEMP_HIDE_KEYBIND, TOGGLE_KEYBIND};
use setting::{Setting, Settings, Value};
use std::path::{Path, PathBuf};

/// `config.Profile`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub name: String,
    /// The built-in "default" profile.
    pub not_editable: bool,
    /// Its place in the editor's list (`ProfileIndexes`).
    pub index: i32,
}

impl Profile {
    pub fn new(name: &str, not_editable: bool) -> Self {
        Profile {
            name: name.to_string(),
            not_editable,
            index: 0,
        }
    }
}

/// What the settings' conditions read from outside the client.
#[derive(Debug, Clone, Copy, Default)]
pub struct Env {
    /// OptiFine's `Config.isSkyEnabled`.
    pub sky_enabled: bool,
    /// The account is one of `CBDebugOutput.uuids`.
    pub debug_user: bool,
}

/// Whose settings list a setting is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    Global,
    Module(usize),
}

/// What `TickEvent` handlers see.
pub struct TickCtx<'a> {
    /// `System.currentTimeMillis`.
    pub now_ms: i64,
    /// `mc.currentServerData.serverIP`, on a server.
    pub server: Option<&'a str>,
    /// The keys, mouse buttons, screen and player as the HUD mods read
    /// them.
    pub info: &'a hud::HudInfo,
    /// `mc.gameSettings`: the key bindings and the resource packs.
    pub settings: &'a crate::settings::GameSettings,
    /// `.minecraft`, where the resource packs are.
    pub game_dir: &'a Path,
}

/// A line CheatBreaker shows in its notification box
/// (`ModuleNotifications.queueNotification`).
#[derive(Debug, Clone, PartialEq)]
pub struct Notification {
    pub kind: &'static str,
    pub text: String,
    pub duration_ms: i64,
}

/// `CheatBreaker`'s mod-related state.
pub struct Cb {
    /// `GlobalSettings.settingsList`.
    pub global: Settings,
    /// `GlobalSettings.favouriteColors` / `recentColors`.
    pub favourite_colors: Vec<i32>,
    pub recent_colors: Vec<i32>,
    /// `ModuleManager.playerMods` (the ported ones, in Java's order).
    pub modules: Vec<Module>,
    /// The enabled mods in the order their events were registered: the
    /// order they draw and hear events in.
    pub event_order: Vec<usize>,
    pub profiles: Vec<Profile>,
    /// `activeProfile`, an index into `profiles`.
    pub active: Option<usize>,
    /// `<gameDir>/config/minionclient-1.7.10`.
    pub dir: PathBuf,
    /// The CheatBreaker key bindings (`isCheatBreakerKeybind`) and their
    /// codes, as global.cfg stores them.
    pub key_codes: Vec<(String, i32)>,
    pub env: Env,
    /// Messages for the notification box, oldest first.
    pub notifications: Vec<Notification>,
    /// `ModuleManager.lastSettingScrollPos`.
    pub last_setting_scroll: f32,
    /// `ModuleManager.currentModule`: the name of the mod whose settings
    /// the settings panel drew last (`sendBackToModuleList` reopens it).
    pub current_module: Option<String>,
    /// The editor should reopen on a panel (a setting's `onChange`).
    pub reopen_editor: Option<config::Panel>,
    /// The profile list changed under the editor (`createNewProfile`'s
    /// `profilesList.loadProfiles()`).
    pub profiles_changed: bool,
    /// The chat should wrap its lines again
    /// (`ingameGUI.getChatGUI().func_146245_b()`): the Chat mod's sizes
    /// changed, it was turned on or off or moved on or off the HUD, or
    /// another profile was read.
    pub chat_refresh: bool,
    /// What global.cfg and the profiles hold for things the port lacks,
    /// written back unchanged.
    pub(crate) kept: config::Kept,
    /// The capes, wings and emote worn (see [`cosmetics`]).
    pub cosmetics: cosmetics::Cosmetics,
    /// The cosmetics shared with the other players of the port.
    pub cosmetics_sync: cosmetics_sync::CosmeticsSync,
    /// Who may play this client.
    pub whitelist: whitelist::Whitelist,
}

impl Cb {
    /// The mods and settings at their defaults, before any config is read
    /// (`new GlobalSettings()`, `new ModuleManager()`).
    pub fn new(game_dir: &Path) -> Self {
        let modules = mods::build();
        let event_order = (0..modules.len()).filter(|&i| modules[i].enabled).collect();
        let key_codes = crate::keys::KEY_BINDINGS
            .iter()
            .filter(|k| k.category == "CheatBreaker Client")
            .map(|k| (k.description.to_string(), k.default))
            .collect();
        Cb {
            global: global::settings(),
            favourite_colors: Vec::new(),
            recent_colors: Vec::new(),
            modules,
            event_order,
            profiles: Vec::new(),
            active: None,
            dir: game_dir.join("config").join("minionclient-1.7.10"),
            key_codes,
            env: Env::default(),
            notifications: Vec::new(),
            last_setting_scroll: 0.0,
            current_module: None,
            reopen_editor: None,
            profiles_changed: false,
            chat_refresh: false,
            kept: config::Kept::default(),
            cosmetics: cosmetics::Cosmetics::default(),
            cosmetics_sync: cosmetics_sync::CosmeticsSync::off(),
            whitelist: whitelist::Whitelist::open(),
        }
    }

    /// `ModuleChat`'s sizes start at the chat options' (its constructor
    /// reads `mc.gameSettings`, which are loaded before CheatBreaker).
    pub fn read_chat_options(&mut self, s: &crate::settings::GameSettings) {
        if let Some(m) = self.module_mut(mods::CHAT) {
            mods::chat::read_chat_options(m, s);
        }
    }

    /// `CheatBreaker.loadProfiles` and `ConfigManager.read` at start-up.
    pub fn load(&mut self) {
        self.load_profiles();
        self.read_config();
        self.cosmetics = cosmetics::Cosmetics::load(&self.dir);
        self.cosmetics_sync = cosmetics_sync::CosmeticsSync::start(&self.dir);
        self.whitelist = whitelist::Whitelist::start(&self.dir);
    }

    /// `ModuleManager.getModByName` (ignoring case).
    pub fn module(&self, name: &str) -> Option<&Module> {
        self.modules
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case(name))
    }

    pub fn module_mut(&mut self, name: &str) -> Option<&mut Module> {
        self.modules
            .iter_mut()
            .find(|m| m.name.eq_ignore_ascii_case(name))
    }

    pub fn module_index(&self, name: &str) -> Option<usize> {
        self.modules
            .iter()
            .position(|m| m.name.eq_ignore_ascii_case(name))
    }

    pub fn active_profile(&self) -> Option<&Profile> {
        self.active.and_then(|i| self.profiles.get(i))
    }

    /// The settings list `owner` names.
    pub fn settings(&self, owner: Owner) -> &Settings {
        match owner {
            Owner::Global => &self.global,
            Owner::Module(i) => &self.modules[i].settings,
        }
    }

    pub fn settings_mut(&mut self, owner: Owner) -> &mut Settings {
        match owner {
            Owner::Global => &mut self.global,
            Owner::Module(i) => &mut self.modules[i].settings,
        }
    }

    /// Whether a setting's condition hides it (`getCondition().getAsBoolean()`
    /// being false).
    pub fn condition_met(&self, owner: Owner, setting: &Setting) -> bool {
        let Some(cond) = setting.condition else {
            return true;
        };
        let (own, module) = match owner {
            Owner::Global => (&self.global, None),
            Owner::Module(i) => (&self.modules[i].settings, Some(&self.modules[i])),
        };
        cond(&setting::CondCtx {
            own,
            module,
            cb: self,
        })
    }

    /// `CheatBreaker.createNewProfile`: changing anything on the default
    /// profile copies it to a new "Profile 1" (or "Profile 11", ...) and
    /// saves.
    pub fn create_new_profile(&mut self) {
        if self.active != Some(0) || self.profiles.is_empty() {
            return;
        }
        let name = self.new_profile_name("Profile 1");
        self.profiles.push(Profile::new(&name, false));
        self.active = Some(self.profiles.len() - 1);
        self.write_config();
        self.profiles_changed = true;
    }

    /// `getNewProfileName`: `name`, with "1"s added while a profile file
    /// of that name exists.
    pub fn new_profile_name(&self, name: &str) -> String {
        let dir = self.profiles_dir();
        let _ = std::fs::create_dir_all(&dir);
        let mut name = name.to_string();
        while dir.join(format!("{name}.cfg")).exists() {
            name.push('1');
        }
        name
    }

    /// `Setting.setValue` (`updateSettingValue(value, true)`): on the
    /// default profile, the change starts a new one first.
    pub fn set_value(&mut self, owner: Owner, index: usize, value: Value) {
        if self.active_profile().is_some_and(|p| p.name == "default") {
            self.create_new_profile();
        }
        self.settings_mut(owner).0[index].value = value;
        self.changed(owner, index);
    }

    /// `updateSettingValue(value, false)`: no new profile.
    pub fn set_value_quiet(&mut self, owner: Owner, index: usize, value: Value) {
        self.settings_mut(owner).0[index].value = value;
        self.changed(owner, index);
    }

    /// The setting's `onChange`.
    fn changed(&mut self, owner: Owner, index: usize) {
        match owner {
            Owner::Global => {
                if self.global.0[index].name == global::MOD_LIST {
                    self.reopen_editor = Some(config::Panel::Modules);
                }
            }
            Owner::Module(i) => {
                let m = &self.modules[i];
                if m.name == mods::CHAT
                    && mods::chat::REFRESHING.contains(&m.settings.0[index].name.as_str())
                {
                    self.chat_refresh = true;
                }
            }
        }
    }

    /// `AbstractModule.setState`.
    pub fn set_state(&mut self, i: usize, state: bool) {
        if state != self.modules[i].default_state {
            self.create_new_profile();
        }
        let m = &mut self.modules[i];
        if state {
            if !m.enabled {
                m.enabled = true;
                m.with_imp(|imp, m| imp.enabled(m, true));
                self.event_order.push(i);
                // `ModuleChat.addAllEvents`.
                self.chat_refresh |= self.modules[i].name == mods::CHAT;
            }
        } else if m.enabled {
            m.enabled = false;
            m.with_imp(|imp, m| imp.enabled(m, false));
            self.event_order.retain(|&x| x != i);
            // `ModuleChat.removeAllEvents`.
            self.chat_refresh |= self.modules[i].name == mods::CHAT;
        }
    }

    /// `AbstractModule.setAnchor`.
    pub fn set_anchor(&mut self, i: usize, anchor: Option<GuiAnchor>) {
        if anchor != self.modules[i].default_anchor {
            self.create_new_profile();
        }
        self.modules[i].anchor = anchor;
    }

    /// `AbstractModule.setRenderHud`.
    pub fn set_render_hud(&mut self, i: usize, on: bool) {
        if on != self.modules[i].default_render_hud {
            self.create_new_profile();
        }
        self.modules[i].render_hud = on;
        // `ModuleChat.setRenderHud`.
        self.chat_refresh |= self.modules[i].name == mods::CHAT;
    }

    /// `CheatBreaker.getScaleFactor`: what the mods' sizes are divided by.
    /// `gui_scale` is the `guiScale` option, `scale_factor` the
    /// `ScaledResolution`'s.
    pub fn scale_factor(&self, gui_scale: u32, scale_factor: u32) -> f32 {
        if self.global.bool(global::LEGACY_SCALING) {
            match gui_scale {
                0 => 2.0,
                1 => 0.5,
                2 => 1.0,
                3 => 1.5,
                _ => 1.0,
            }
        } else {
            scale_factor as f32 / 2.0
        }
    }

    /// `KeyboardEvent`: a key pressed in game with no screen open. Every
    /// mod's toggle bindings (`AbstractModule.onKeyPress`), then the
    /// enabled mods' own handlers, as registered when the key went down.
    pub fn key_pressed(&mut self, key: i32) {
        let listeners = self.event_order.clone();
        if key != 0 {
            for i in 0..self.modules.len() {
                let m = &self.modules[i];
                let (t, h, th) = (
                    m.settings.get(TOGGLE_KEYBIND),
                    m.settings.get(HIDE_KEYBIND),
                    m.settings.get(TEMP_HIDE_KEYBIND),
                );
                let toggle = key == t.int() && !t.has_mouse_bind;
                let hide = key == h.int() && !h.has_mouse_bind && !m.not_render_hud;
                let temp = key == th.int() && !th.has_mouse_bind;
                if toggle {
                    let on = !self.modules[i].enabled;
                    self.set_state(i, on);
                }
                if hide {
                    let on = !self.modules[i].render_hud;
                    self.set_render_hud(i, on);
                }
                if temp {
                    self.modules[i].hidden_from_hud = !self.modules[i].hidden_from_hud;
                }
            }
        }
        for i in listeners {
            self.modules[i].with_imp(|imp, m| imp.key(m, key));
        }
    }

    /// `ClickEvent`: a mouse button pressed in game. Toggle bindings set
    /// to a mouse button (`AbstractModule.onMousePress`, never button 0),
    /// then the enabled mods' handlers.
    pub fn mouse_pressed(&mut self, button: i32, now_ms: i64) {
        let listeners = self.event_order.clone();
        if button != 0 {
            for i in 0..self.modules.len() {
                let m = &self.modules[i];
                let (t, h, th) = (
                    m.settings.get(TOGGLE_KEYBIND),
                    m.settings.get(HIDE_KEYBIND),
                    m.settings.get(TEMP_HIDE_KEYBIND),
                );
                let toggle = button == t.int() && t.has_mouse_bind;
                let hide = button == h.int() && h.has_mouse_bind && !m.not_render_hud;
                let temp = button == th.int() && th.has_mouse_bind;
                if toggle {
                    let on = !self.modules[i].enabled;
                    self.set_state(i, on);
                }
                if hide {
                    let on = !self.modules[i].render_hud;
                    self.set_render_hud(i, on);
                }
                if temp {
                    self.modules[i].hidden_from_hud = !self.modules[i].hidden_from_hud;
                }
            }
        }
        for i in listeners {
            self.modules[i].with_imp(|imp, m| imp.click(m, button, now_ms));
        }
    }

    /// `TickEvent`, with what the game reads from the mods kept up to
    /// date around it: the clock, the key states the combat counters
    /// compare, the selected packs and the ToggleSprint settings.
    pub fn tick(&mut self, cx: &mut TickCtx<'_>) {
        mods::set_clock(cx.now_ms);
        mods::combat::begin_tick(cx.info);
        // mods::pack_display::refresh(cx.settings, cx.game_dir);
        for i in self.event_order.clone() {
            self.modules[i].with_imp(|imp, m| imp.tick(m, cx));
        }
        mods::toggle_sprint::publish(self.module(mods::TOGGLE_SPRINT));
    }

    /// The Particles mod as the particle code reads it.
    pub fn particles(&self) -> particles::ParticlesMod {
        self.module(mods::PARTICLES)
            .map(particles::ParticlesMod::from_module)
            .unwrap_or_default()
    }

    /// The Perspective mod as the camera, the mouse and the FOV read it.
    pub fn perspective(&self) -> perspective::PerspectiveMod {
        self.module(mods::PERSPECTIVE)
            .map(perspective::PerspectiveMod::from_module)
            .unwrap_or_default()
    }

    /// The Motion Blur mod's blur, `None` while it is off.
    pub fn motion_blur(&self) -> Option<motion_blur::MotionBlur> {
        self.module(mods::MOTION_BLUR)
            .and_then(motion_blur::MotionBlur::from_module)
    }

    /// The Hit Color mod as the entity renderer reads it.
    pub fn hit_color(&self) -> hit_color::HitColorMod {
        self.module(mods::HIT_COLOR)
            .map(hit_color::HitColorMod::from_module)
            .unwrap_or_default()
    }

    /// The Enchantment Glint mod as the item and armor renderers read it.
    pub fn glint(&self) -> glint::GlintMod {
        self.module(mods::ENCHANTMENT_GLINT)
            .map(glint::GlintMod::from_module)
            .unwrap_or_default()
    }

    /// `ModuleManager.isBoundToAnother`: whether `key` is already the
    /// value of a mod's key binding (the binding being set included, as in
    /// CheatBreaker), with the notification it shows.
    pub fn is_bound_to_another(&mut self, setting: (Owner, usize), key: i32) -> bool {
        let mut flag = false;
        for m in &self.modules {
            for s in m.settings.iter() {
                if !matches!(s.value, Value::Int(_)) {
                    continue;
                }
                let lower = s.name.to_lowercase();
                let keybind = lower.starts_with("hotkey") || lower.ends_with("keybind");
                if !keybind {
                    // Only key binding elements are in `keybinds`.
                    continue;
                }
                if (s.has_keycode && key == s.key_code)
                    || (s.has_mouse_bind && key == s.int())
                    || key == s.int()
                {
                    flag = true;
                }
            }
        }
        if flag {
            let name = self.settings(setting.0).0[setting.1].name.clone();
            self.notifications.push(Notification {
                kind: "error",
                text: format!("§c{name} is already bound to another keybind!"),
                duration_ms: 5000,
            });
        }
        flag
    }

    /// Copy the CheatBreaker key bindings from the game's options (before
    /// writing global.cfg).
    pub fn sync_keys_from(&mut self, s: &crate::settings::GameSettings) {
        for (desc, code) in &mut self.key_codes {
            if let Some(k) = crate::keys::KEY_BINDINGS
                .iter()
                .find(|k| k.description == desc.as_str())
            {
                *code = k.code(s);
            }
        }
    }

    /// Give the game's options the key codes global.cfg held.
    pub fn apply_keys_to(&self, s: &mut crate::settings::GameSettings) {
        for (desc, code) in &self.key_codes {
            if let Some(k) = crate::keys::KEY_BINDINGS
                .iter()
                .find(|k| k.description == desc.as_str())
            {
                k.set_code(s, *code);
            }
        }
    }
}
