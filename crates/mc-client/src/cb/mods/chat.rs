//! `ModuleChat` ("Chat"): the chat moved, resized and restyled.
//!
//! On the HUD the mod draws the chat itself (`onGuiDraw`, through
//! `GuiNewChat.drawCustomChat`) at its own anchor, with its own width,
//! heights and text scale; hidden from the HUD ("Toggle HUD Keybind") it
//! restyles the chat in vanilla's spot, moved by "Chat Height Position".
//! The chat's half of this is in [`crate::gui::chat`]: the sizes
//! (`func_146228_f`, `func_146246_g`, `func_146244_h`), `drawCustomChat`
//! and the mouse lookup (`func_146236_a`). "Unlimited Chat" is read there
//! whether the mod is on or not, as in Java.
//!
//! Java's Nick Hider and branded lines take part in `drawCustomChat`; the
//! port builds neither, so a line is never branded and the own-name
//! highlight always looks for the session's name.

use crate::cb::anchor::GuiAnchor;
use crate::cb::hud::Hud;
use crate::cb::module::{ModImpl, Module};
use crate::cb::setting::{CondCtx, Level, Setting, Value};
use crate::gui::chat::{ChatOptions, GuiNewChat};
use crate::settings::GameSettings;
use mc_protocol::chat::Component;

pub const MASTER_OPACITY: &str = "Master Opacity";
pub const UNLIMITED_CHAT: &str = "Unlimited Chat";
pub const CLEAR_ON_RELOG: &str = "Clear Chat on Relog";
/// `background`: "ON", "While Typing" or "OFF".
pub const SHOW_BACKGROUND: &str = "Show Background";
pub const INPUT_FIELD_BACKGROUND: &str = "Show Input Field Background";
/// `backgroundWidthType`: "Full" or "Compact".
pub const BACKGROUND_WIDTH: &str = "Background Width";
/// `backgroundWidth`: the chat's width in pixels on the HUD.
pub const WIDTH: &str = "Width";
pub const FOCUSED_HEIGHT: &str = "Focused Height";
pub const UNFOCUSED_HEIGHT: &str = "Unfocused Height";
pub const BACKGROUND_COLOR: &str = "Background Color";
pub const TEXT_SHADOW: &str = "Text Shadow";
pub const STRIP_COLORS: &str = "Strip Formatting Colors";
pub const TEXT_COLOR: &str = "Text Color";
pub const TEXT_OPACITY: &str = "Text Opacity";
/// `textSize`: the text scale on the HUD, in percent.
pub const TEXT_SCALE: &str = "Text Scale";
pub const SMOOTH_CHAT: &str = "Smooth Chat";
pub const SMOOTH_CHAT_SPEED: &str = "Smooth Chat Speed";
pub const HIGHLIGHT_OWN_NAME: &str = "Highlight Own Name";
pub const HIGHLIGHT_COLOUR: &str = "Highlight Colour";
pub const PLAY_DING: &str = "Play Ding";
/// `chatHeightFix`: how far vanilla's spot moves up while the mod is off
/// the HUD.
pub const CHAT_HEIGHT_FIX: &str = "Chat Height Position";

/// The settings whose `onChange` wraps the chat's lines again
/// (`func_146245_b`).
pub const REFRESHING: [&str; 5] = [
    WIDTH,
    FOCUSED_HEIGHT,
    UNFOCUSED_HEIGHT,
    TEXT_OPACITY,
    TEXT_SCALE,
];

/// `onPreviewDraw`'s chat: CheatBreaker's welcome message.
pub const PREVIEW_LINES: [&str; 9] = [
    "§7§m-----------------------------------------------------",
    "",
    "Welcome to §cCheatBreaker§f!",
    "",
    "- §cWebsite: §fwww.cheatbreaker.com",
    "- §cDiscord: §fwww.discord.gg/kjgm75FZRC",
    "- §cTwitter: §fwww.twitter.com/CheatBreaker",
    "",
    "§7§m-----------------------------------------------------",
];

/// `isRenderHud`, as a setting's condition.
fn render_hud(c: &CondCtx<'_>) -> bool {
    c.module.is_some_and(|m| m.render_hud)
}

/// `new ModuleChat()`, with the chat options at their defaults; the game
/// sets the sizes from its own with [`read_chat_options`].
pub fn module() -> Module {
    let mut m = Module::new(super::CHAT);
    m.set_default_anchor(GuiAnchor::LeftBottom);
    m.set_default_translations(0.0, -26.0);
    m.not_render_hud = false;
    let background = |c: &CondCtx<'_>| c.own.str(SHOW_BACKGROUND) != "OFF";
    m.push(
        Setting::new(MASTER_OPACITY, 100.0f32)
            .range(0.05f32, 100.0f32)
            .unit("%")
            .level(Level::Simple),
    );
    m.push(Setting::new(UNLIMITED_CHAT, false).level(Level::Medium));
    m.push(Setting::new(CLEAR_ON_RELOG, true).level(Level::Medium));
    m.push(Setting::label("Background Options").level(Level::Simple));
    m.push(
        Setting::choice(SHOW_BACKGROUND, "ON", &["ON", "While Typing", "OFF"])
            .desc("Draw a background behind chat.")
            .level(Level::Simple),
    );
    m.push(
        Setting::new(INPUT_FIELD_BACKGROUND, true)
            .desc("Draw a background behind the chat text input field.")
            .level(Level::Simple),
    );
    m.push(
        Setting::choice(BACKGROUND_WIDTH, "Full", &["Full", "Compact"])
            .level(Level::Simple)
            .cond(background),
    );
    m.push(
        Setting::new(WIDTH, 0)
            .range(40, 320)
            .unit("px")
            .level(Level::Simple)
            .cond(render_hud),
    );
    m.push(
        Setting::new(FOCUSED_HEIGHT, 0)
            .range(20, 180)
            .unit("px")
            .level(Level::Simple)
            .cond(render_hud),
    );
    m.push(
        Setting::new(UNFOCUSED_HEIGHT, 0)
            .range(20, 180)
            .unit("px")
            .level(Level::Simple)
            .cond(render_hud),
    );
    m.push(
        Setting::color(BACKGROUND_COLOR, 0x8000_0000u32 as i32)
            .level(Level::Simple)
            .cond(|c| c.own.str(SHOW_BACKGROUND) != "OFF" || c.own.bool(INPUT_FIELD_BACKGROUND)),
    );
    m.push(Setting::label("Text Options").level(Level::Simple));
    m.push(Setting::new(TEXT_SHADOW, true).level(Level::Simple));
    m.push(Setting::new(STRIP_COLORS, false).level(Level::Medium));
    m.push(
        Setting::color(TEXT_COLOR, -1)
            .level(Level::Medium)
            .cond(|c| c.own.bool(STRIP_COLORS)),
    );
    m.push(
        Setting::new(TEXT_OPACITY, 100.0f32)
            .range(0.0f32, 100.0f32)
            .unit("%")
            .level(Level::Simple),
    );
    m.push(
        Setting::new(TEXT_SCALE, 0.0f32)
            .range(0.0f32, 100.0f32)
            .unit("%")
            .level(Level::Simple)
            .cond(render_hud),
    );
    m.push(Setting::label("Animation Options").level(Level::Medium));
    m.push(Setting::new(SMOOTH_CHAT, false).level(Level::Medium));
    m.push(
        Setting::new(SMOOTH_CHAT_SPEED, 8.0f32)
            .range(0.25f32, 10.0f32)
            .level(Level::Medium)
            .cond(|c| c.own.bool(SMOOTH_CHAT)),
    );
    // This label and the colour have no customization level.
    m.push(Setting::label("Highlighting Options"));
    m.push(Setting::new(HIGHLIGHT_OWN_NAME, false).level(Level::Simple));
    m.push(
        Setting::choice(
            HIGHLIGHT_COLOUR,
            "None",
            &[
                "None", "Purple", "Dark Red", "Gold", "Cyan", "Blue", "Green", "Aqua",
            ],
        )
        .cond(|c| c.own.bool(HIGHLIGHT_OWN_NAME)),
    );
    m.push(
        Setting::new(PLAY_DING, false)
            .level(Level::Simple)
            .cond(|c| c.own.bool(HIGHLIGHT_OWN_NAME)),
    );
    m.push(
        Setting::label("Position Options")
            .level(Level::Medium)
            .cond(|c| !render_hud(c)),
    );
    m.push(
        Setting::new(CHAT_HEIGHT_FIX, 0.0f32)
            .range(-14.0f32, 32.0f32)
            .unit("px")
            .level(Level::Medium)
            .cond(|c| !render_hud(c)),
    );
    read_chat_options(&mut m, &GameSettings::default());
    m.description = "Move and customize the Minecraft chat to your liking.";
    m.creators = vec!["LlamaLad7 (Smooth Chat)"];
    m.imp = Some(Box::new(ChatMod::default()));
    m
}

/// The constructor's reads of `gameSettings`: the width and heights
/// (`func_146233_a`, `func_146243_b`) and the text scale the chat options
/// give, as the values and the defaults (the mods are built after the
/// options file is read).
pub fn read_chat_options(m: &mut Module, s: &GameSettings) {
    let options = [
        (
            WIDTH,
            Value::Int(crate::options::chat_width_px(s.chat_width)),
        ),
        (
            FOCUSED_HEIGHT,
            Value::Int(crate::options::chat_height_px(s.chat_height_focused)),
        ),
        (
            UNFOCUSED_HEIGHT,
            Value::Int(crate::options::chat_height_px(s.chat_height_unfocused)),
        ),
        (TEXT_SCALE, Value::Float(s.chat_scale * 100.0)),
    ];
    for (name, value) in options {
        let setting = m.settings.get_mut(name);
        setting.value = value.clone();
        setting.default = value;
    }
}

/// `getHighlightColor`: the code of the "Highlight Colour" choice. Java's
/// map has "Red" rather than "Dark Red", so "Dark Red" (and "None") has
/// none.
pub fn highlight_code(choice: &str) -> Option<&'static str> {
    Some(match choice {
        "Purple" => "§5",
        "Red" => "§4",
        "Gold" => "§6",
        "Cyan" => "§3",
        "Blue" => "§1",
        "Green" => "§2",
        "Aqua" => "§b",
        _ => return None,
    })
}

/// `drawCustomChat`'s own-name highlight of a drawn line: with "Highlight
/// Own Name" on and a colour other than "None", the name is wrapped in the
/// colour's code and a reset. Java concatenates the colour it looks up, so
/// "Dark Red", which it has none for, puts "null" before the name.
pub fn highlight_name(s: &crate::cb::setting::Settings, text: &str, username: &str) -> String {
    let choice = s.str(HIGHLIGHT_COLOUR);
    if username.is_empty() || !s.bool(HIGHLIGHT_OWN_NAME) || choice.eq_ignore_ascii_case("None") {
        return text.to_string();
    }
    let code = highlight_code(choice).unwrap_or("null");
    text.replace(username, &format!("{code}{username}§r"))
}

/// `getChatHeight`: the height for the chat open or closed.
pub fn chat_height(m: &Module, open: bool) -> i32 {
    m.settings.int(if open {
        FOCUSED_HEIGHT
    } else {
        UNFOCUSED_HEIGHT
    })
}

/// `chatMod.dingCooldown`.
fn cooldown(m: &mut Module) -> Option<&mut Vec<i64>> {
    let imp = m.imp.as_mut()?.as_any_mut().downcast_mut::<ChatMod>()?;
    Some(&mut imp.ding_cooldown)
}

/// `EntityClientPlayerMP.sendChatMessage`: a line sent on (not "/cb chat"
/// or "/cb debug") starts a ding cooldown, whether the mod is on or not.
pub fn sent(cb: &mut crate::cb::Cb, now_ms: i64) {
    if let Some(c) = cb.module_mut(crate::cb::mods::CHAT).and_then(cooldown) {
        c.push(now_ms);
    }
}

/// `NetHandlerPlayClient.handleChat`'s ding: a message whose text holds
/// the player's name dings (`AudioManager.playSound("message")`) while the
/// mod is on with "Highlight Own Name" and "Play Ding", CheatBreaker's
/// sounds are not muted and no cooldown is left. Whether it dings; a ding
/// starts a cooldown.
pub fn ding(cb: &mut crate::cb::Cb, unformatted: &str, username: &str, now_ms: i64) -> bool {
    if !unformatted.contains(username) {
        return false;
    }
    let muted = cb.global.bool(crate::cb::global::MUTE_CB_SOUNDS);
    let Some(m) = cb.module_mut(crate::cb::mods::CHAT) else {
        return false;
    };
    let s = &m.settings;
    if !m.enabled || !s.bool(HIGHLIGHT_OWN_NAME) || !s.bool(PLAY_DING) || muted {
        return false;
    }
    match cooldown(m) {
        Some(c) if c.is_empty() => {
            c.push(now_ms);
            true
        }
        _ => false,
    }
}

/// `ModuleChat`'s own state.
#[derive(Debug, Default)]
pub struct ChatMod {
    /// `dingCooldown`: when a line was sent or a ding played. A message
    /// naming the player dings only while none is left; each `TickEvent`
    /// forgets those over 250 ms old.
    pub ding_cooldown: Vec<i64>,
    /// `activeChatLines`: the lines `onGuiDraw` found still showing.
    active_lines: i32,
}

impl ChatMod {
    /// `scaleAndTranslate`.
    fn place(m: &Module, hud: &mut Hud<'_, '_, '_>) {
        let scale = hud.master_scale(m);
        m.scale_and_translate(hud.list, hud.sw, hud.sh, scale, m.width, m.height);
    }

    /// `Math.min(getChatHeight(), height) * textSize / 100`: the height
    /// the mod takes for `height` units of lines.
    fn height(m: &Module, open: bool, height: i32) -> f32 {
        chat_height(m, open).min(height) as f32 * m.settings.float(TEXT_SCALE) / 100.0
    }
}

impl ModImpl for ChatMod {
    fn tick(&mut self, _m: &mut Module, cx: &mut crate::cb::TickCtx<'_>) {
        let now = cx.now_ms;
        self.ding_cooldown.retain(|&n| n >= now - 250);
    }

    /// `onPreviewDraw`: in the HUD editor, while no line of the chat is
    /// showing, CheatBreaker's welcome message stands in for it.
    fn preview(&mut self, m: &mut Module, hud: &mut Hud<'_, '_, '_>) {
        if !(m.render_hud && self.active_lines == 0 && hud.info.layout_editor_open) {
            return;
        }
        hud.list.push();
        ChatMod::place(m, hud);
        let open = hud.info.chat_open;
        let mut chat = GuiNewChat::default();
        {
            let ctx = &*hud.ctx;
            let o = ChatOptions {
                settings: &*ctx.settings,
                chat_mod: Some(&*m),
            };
            let font = &ctx.fonts.vanilla;
            for line in PREVIEW_LINES {
                chat.print_quietly(
                    &Component::text(line),
                    hud.update_counter,
                    font,
                    &o,
                    &|_| None,
                    open,
                );
            }
            if !hud.info.hides_chat {
                chat.draw_custom(
                    hud.list,
                    font,
                    &o,
                    hud.update_counter,
                    false,
                    open,
                    true,
                    ctx.now,
                    &ctx.session.username,
                );
            }
        }
        let shown = (chat.drawn_lines.len() as i32).saturating_mul(9);
        let height = ChatMod::height(m, open, shown);
        m.set_dimensions(m.settings.int(WIDTH) as f32 + 4.0, height);
        hud.list.pop();
    }

    /// `onGuiDraw`: the chat at the mod's anchor, sized to the lines
    /// showing (all of them while the chat is open). In the HUD editor
    /// without a line showing, the preview stands in for it.
    fn draw(&mut self, m: &mut Module, hud: &mut Hud<'_, '_, '_>) {
        if !m.render_hud {
            return;
        }
        let Some(chat) = hud.chat.as_deref() else {
            return;
        };
        let open = hud.info.chat_open;
        let max = ChatOptions {
            settings: &*hud.ctx.settings,
            chat_mod: Some(&*m),
        }
        .line_count(open);
        let mut active = 0;
        let mut i = 0;
        while i + chat.scroll_pos < chat.drawn_lines.len() as i32 && i < max {
            let line = &chat.drawn_lines[i as usize];
            if hud.update_counter.wrapping_sub(line.updated_counter) < 200 {
                active += 1;
            }
            i += 1;
        }
        self.active_lines = active;
        if active == 0 && hud.info.layout_editor_open {
            return;
        }
        let lines = if open {
            chat.drawn_lines.len() as i32
        } else {
            active
        };
        hud.list.push();
        ChatMod::place(m, hud);
        let smooth = m.settings.bool(SMOOTH_CHAT);
        if let Some(chat) = hud.chat.as_deref_mut() {
            let ctx = &*hud.ctx;
            let o = ChatOptions {
                settings: &*ctx.settings,
                chat_mod: Some(&*m),
            };
            if !hud.info.hides_chat {
                chat.draw_custom(
                    hud.list,
                    &ctx.fonts.vanilla,
                    &o,
                    hud.update_counter,
                    smooth,
                    open,
                    hud.info.layout_editor_open,
                    ctx.now,
                    &ctx.session.username,
                );
            }
        }
        let width = m.settings.int(WIDTH) as f32 + 4.0 * m.settings.float(TEXT_SCALE) / 100.0;
        let height = ChatMod::height(m, open, lines.saturating_mul(9));
        m.set_dimensions(width, height);
        hud.list.pop();
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cb::module::{GUI_SCALE, HIDE_KEYBIND, SCALE, TEMP_HIDE_KEYBIND, TOGGLE_KEYBIND};

    #[test]
    fn settings_match_module_chat() {
        let m = module();
        let names: Vec<&str> = m.settings.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            names,
            [
                SCALE,
                GUI_SCALE,
                TOGGLE_KEYBIND,
                HIDE_KEYBIND,
                TEMP_HIDE_KEYBIND,
                MASTER_OPACITY,
                UNLIMITED_CHAT,
                CLEAR_ON_RELOG,
                "label",
                SHOW_BACKGROUND,
                INPUT_FIELD_BACKGROUND,
                BACKGROUND_WIDTH,
                WIDTH,
                FOCUSED_HEIGHT,
                UNFOCUSED_HEIGHT,
                BACKGROUND_COLOR,
                "label",
                TEXT_SHADOW,
                STRIP_COLORS,
                TEXT_COLOR,
                TEXT_OPACITY,
                TEXT_SCALE,
                "label",
                SMOOTH_CHAT,
                SMOOTH_CHAT_SPEED,
                "label",
                HIGHLIGHT_OWN_NAME,
                HIGHLIGHT_COLOUR,
                PLAY_DING,
                "label",
                CHAT_HEIGHT_FIX,
            ]
        );
        assert_eq!(m.anchor, Some(GuiAnchor::LeftBottom));
        assert_eq!((m.x_translation, m.y_translation), (0.0, -26.0));
        assert!(!m.enabled && m.render_hud && !m.not_render_hud);
        // The options' defaults: 1.0, 1.0, 0.44366196 and 1.0.
        assert_eq!(m.settings.int(WIDTH), 320);
        assert_eq!(m.settings.int(FOCUSED_HEIGHT), 180);
        assert_eq!(m.settings.int(UNFOCUSED_HEIGHT), 90);
        assert_eq!(m.settings.float(TEXT_SCALE), 100.0);
        assert_eq!(m.settings.get(TEXT_SCALE).default, Value::Float(100.0));
        assert_eq!(
            m.settings.color(BACKGROUND_COLOR) as u32,
            0x8000_0000,
            "Integer.MIN_VALUE"
        );
        let colour = m.settings.get(HIGHLIGHT_COLOUR);
        assert_eq!(colour.level, None);
        assert_eq!(colour.accepted.len(), 8);
        assert_eq!(m.settings.get(SMOOTH_CHAT_SPEED).min_f(), Some(0.25));
    }

    #[test]
    fn the_sizes_follow_the_chat_options() {
        let mut m = module();
        let s = GameSettings {
            chat_width: 0.5,
            chat_height_focused: 0.25,
            chat_height_unfocused: 0.0,
            chat_scale: 0.75,
            ..GameSettings::default()
        };
        read_chat_options(&mut m, &s);
        assert_eq!(m.settings.int(WIDTH), 180);
        assert_eq!(m.settings.int(FOCUSED_HEIGHT), 60);
        assert_eq!(m.settings.int(UNFOCUSED_HEIGHT), 20);
        assert_eq!(m.settings.float(TEXT_SCALE), 75.0);
        assert_eq!(m.settings.get(WIDTH).default, Value::Int(180));
    }

    #[test]
    fn the_own_name_is_highlighted_as_java_does_it() {
        let mut m = module();
        let text = "<Steve> hi Steve";
        assert_eq!(highlight_name(&m.settings, text, "Steve"), text, "off");
        m.settings.get_mut(HIGHLIGHT_OWN_NAME).value = true.into();
        assert_eq!(highlight_name(&m.settings, text, "Steve"), text, "None");
        m.settings.get_mut(HIGHLIGHT_COLOUR).value = "Gold".into();
        assert_eq!(
            highlight_name(&m.settings, text, "Steve"),
            "<§6Steve§r> hi §6Steve§r"
        );
        m.settings.get_mut(HIGHLIGHT_COLOUR).value = "Dark Red".into();
        assert_eq!(highlight_name(&m.settings, "Steve", "Steve"), "nullSteve§r");
        assert_eq!(highlight_code("Aqua"), Some("§b"));
        assert_eq!(highlight_code("Red"), Some("§4"));
    }

    #[test]
    fn the_ding_cooldown_forgets_after_250_ms() {
        let mut imp = ChatMod {
            ding_cooldown: vec![1_000, 1_100, 1_200],
            ..ChatMod::default()
        };
        let mut m = module();
        let info = crate::cb::hud::HudInfo::default();
        let settings = GameSettings::default();
        let mut cx = crate::cb::TickCtx {
            now_ms: 1_350,
            server: None,
            info: &info,
            settings: &settings,
            game_dir: std::path::Path::new(""),
        };
        imp.tick(&mut m, &mut cx);
        assert_eq!(imp.ding_cooldown, [1_100, 1_200]);
    }

    #[test]
    fn a_message_naming_the_player_dings_once_per_cooldown() {
        let mut cb = crate::cb::Cb::new(std::path::Path::new(""));
        let i = cb.module_index(crate::cb::mods::CHAT).unwrap();
        // Off, it never dings; sending still starts a cooldown.
        assert!(!ding(&mut cb, "hi Steve", "Steve", 0));
        sent(&mut cb, 0);
        let pending = |cb: &mut crate::cb::Cb| {
            cooldown(cb.module_mut(crate::cb::mods::CHAT).unwrap())
                .unwrap()
                .clone()
        };
        assert_eq!(pending(&mut cb), [0]);
        cb.modules[i].enabled = true;
        // Highlight Own Name and Play Ding are off by default.
        assert!(!ding(&mut cb, "hi Steve", "Steve", 100));
        cb.modules[i].settings.get_mut(HIGHLIGHT_OWN_NAME).value = true.into();
        cb.modules[i].settings.get_mut(PLAY_DING).value = true.into();
        assert!(!ding(&mut cb, "hi Steve", "Steve", 100), "cooling down");
        cooldown(cb.module_mut(crate::cb::mods::CHAT).unwrap())
            .unwrap()
            .clear();
        assert!(!ding(&mut cb, "hi Alex", "Steve", 300));
        assert!(ding(&mut cb, "hi Steve", "Steve", 300));
        assert!(!ding(&mut cb, "hi Steve", "Steve", 301));
        assert_eq!(pending(&mut cb), [300]);
        // CheatBreaker's sounds muted: no ding.
        cooldown(cb.module_mut(crate::cb::mods::CHAT).unwrap())
            .unwrap()
            .clear();
        cb.global.get_mut(crate::cb::global::MUTE_CB_SOUNDS).value = true.into();
        assert!(!ding(&mut cb, "hi Steve", "Steve", 600));
    }
}
