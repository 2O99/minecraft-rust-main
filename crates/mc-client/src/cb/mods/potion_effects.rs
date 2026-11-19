//! `ModulePotionEffects` ("Potion Effects"): the player's active potion
//! effects as a list of icons, names and times left, with CheatBreaker's
//! sorting, blinking, colouring and exclusion options. Its "Show Potion
//! info in inventory" switch also decides whether the inventory screens
//! list the effects (`InventoryEffectRenderer.initGui`).

use crate::cb::TickCtx;
use crate::cb::anchor::{GuiAnchor, Position};
use crate::cb::hud::Hud;
use crate::cb::module::{EXCLUDE_OPTIONS, ModImpl, Module};
use crate::cb::setting::{Level, Setting, Settings, Value};
use crate::i18n::I18n;
use mc_item::potion::{self, PotionEffect};
use mc_render::{DrawList, TextureId, VanillaFont};

/// `inventoryBackground`.
pub const INVENTORY: &str = "minecraft/textures/gui/container/inventory.png";

const ICON: &str = "Icon";
const EFFECT_NAME: &str = "Effect Name";
const EFFECT_NAME_TEXT: &str = "Effect Name Text";
const AMPLIFIER_TEXT: &str = "Effect Amplifier Text";
const ROMAN: &str = "Show Roman Numerals";
const LEVEL_ONE: &str = "Show Level 1";
const MAX_ROMAN: &str = "Max Roman Numeral";
const DURATION: &str = "Duration";
const COMPACT: &str = "Compact";
const SHOW_WHILE_TYPING: &str = "Show While Typing";
/// `potionInfoInInventory`.
pub const INFO_IN_INVENTORY: &str = "Show Potion info in inventory";
const TEXT_SHADOW: &str = "Text Shadow";
const SPACING: &str = "Effect Spacing";
const SORTING: &str = "Sorting Method";
const REVERSE: &str = "Reverse Sorting";
const BLINK: &str = "Blink";
const NAME_BLINK: &str = "Make Effect Name Text Blink";
const ICON_BLINK: &str = "Make Effect Icon Blink";
const DURATION_BLINK: &str = "Make Duration Text Blink";
const BLINK_DURATION: &str = "Blink Duration";
const BLINK_SPEED: &str = "Blink Speed";
const EXCLUDE_PERMANENT: &str = "Exclude Permanent Effects";
const EXCLUDE_DURATION: &str = "Exclude Set Duration";
const EXCLUDED_DURATION: &str = "Excluded Duration";
const EXCLUDE_AMPLIFIER: &str = "Exclude Set Amplifier";
const EXCLUDED_AMPLIFIER: &str = "Excluded Amplifier";
const EXCLUDE_KIND: &str = "Exclude Helpful/Harmful Effects";
const EXCLUDE_SPECIFIC: &str = "Exclude Specific Effects";
const PACK_COLORS: &str = "Override Name Color With Pack Format";
const NAME_COLOR_MODE: &str = "Color Name Based On";
const DURATION_COLOR_MODE: &str = "Color Duration Based On";
const COLOR_TYPE: &str = "Color Type";
const NAME_COLOR: &str = "Name Color";
const DURATION_COLOR: &str = "Duration Color";

/// An ARGB literal written as Java's hex `int`.
const fn c(argb: u32) -> i32 {
    argb as i32
}

/// `potionColorDefault`, by potion id from 1.
pub const COLORS_DEFAULT: [i32; 23] = [
    -11141121,
    -10851199,
    -2506685,
    -11910633,
    -7134173,
    c(0xFFF82423),
    c(0xFF430A09),
    -1,
    -11199158,
    -3318613,
    c(0xFF53C653),
    -1795526,
    -13741415,
    -8420462,
    -14737629,
    -14737503,
    -10979757,
    -12038840,
    -11627727,
    -13293017,
    c(0xFFDE170A),
    -14331227,
    c(0xFFF8C123),
];

/// `potionColorPotionColors`.
pub const COLORS_POTION: [i32; 23] = [
    c(0xFF7CAFC6),
    -10851199,
    -2506685,
    -11910633,
    -7134173,
    c(0xFFF82423),
    c(0xFF430A09),
    c(0xFF786297),
    -11199158,
    -3318613,
    c(0xFF99453A),
    -1795526,
    -13741415,
    -8420462,
    -14737629,
    -14737503,
    -10979757,
    -12038840,
    -11627727,
    -13293017,
    c(0xFFF87D23),
    -14331227,
    c(0xFFF82423),
];

/// `potionColorColorCodes` (health boost's has no alpha byte in Java
/// either).
pub const COLORS_CODES: [i32; 23] = [
    -11141121,
    c(0xFF555555),
    c(0xFFFFFF55),
    c(0xFF555555),
    c(0xFFAA0000),
    c(0xFFFF5555),
    c(0xFFAA0000),
    -1,
    c(0xFFAA00AA),
    c(0xFFFF55FF),
    c(0xFFAAAAAA),
    c(0xFFFFAA00),
    c(0xFF5555FF),
    c(0xFFAAAAAA),
    c(0xFF000000),
    c(0xFF0000AA),
    c(0xFF00AA00),
    c(0xFF555555),
    c(0xFF55FF55),
    c(0xFF000000),
    0xFF5555,
    c(0xFFFFFF55),
    c(0xFFFFFF55),
];

/// `potionColorsVibrant`.
pub const COLORS_VIBRANT: [i32; 23] = [
    -7405569,
    -10528630,
    -10240,
    -9728589,
    -5177344,
    c(0xFFF15251),
    c(0xFF790907),
    -2097153,
    -1,
    -36483,
    -11511440,
    -24259,
    -7229441,
    -5592406,
    -7975034,
    -14263332,
    -11818424,
    -9474163,
    -14689758,
    -5276243,
    c(0xFFF83023),
    -7866,
    c(0xFFFFFF99),
];

/// The potions "Exclude Specific Effects" offers: speed, slowness, haste,
/// mining fatigue, strength, jump boost, nausea, regeneration, resistance,
/// fire resistance, water breathing, invisibility, blindness, night vision,
/// hunger, weakness, poison, wither and absorption.
pub const EXCLUDABLE: [i32; 19] = [
    1, 2, 3, 4, 5, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 22,
];

/// `new ModulePotionEffects()`.
pub fn module() -> Module {
    let mut m = Module::new(super::POTION_EFFECTS);
    m.set_default_state(false);
    m.set_default_anchor(GuiAnchor::LeftMiddle);

    let name = |c: &crate::cb::setting::CondCtx<'_>| c.own.bool(EFFECT_NAME);
    let name_and_amp =
        |c: &crate::cb::setting::CondCtx<'_>| c.own.bool(EFFECT_NAME) && c.own.bool(AMPLIFIER_TEXT);
    let name_or_duration =
        |c: &crate::cb::setting::CondCtx<'_>| c.own.bool(EFFECT_NAME) || c.own.bool(DURATION);
    let blink = |c: &crate::cb::setting::CondCtx<'_>| c.own.bool(BLINK);

    m.push(Setting::label("Component Options").level(Level::Simple));
    m.push(Setting::new(ICON, true).level(Level::Medium));
    m.push(Setting::new(EFFECT_NAME, true).level(Level::Simple));
    m.push(
        Setting::new(EFFECT_NAME_TEXT, true)
            .level(Level::Medium)
            .cond(name),
    );
    m.push(
        Setting::new(AMPLIFIER_TEXT, true)
            .level(Level::Medium)
            .cond(name),
    );
    m.push(
        Setting::new(ROMAN, true)
            .level(Level::Medium)
            .cond(name_and_amp),
    );
    m.push(
        Setting::new(LEVEL_ONE, false)
            .level(Level::Advanced)
            .cond(name_and_amp),
    );
    m.push(
        Setting::new(MAX_ROMAN, 10)
            .range(1, 255)
            .level(Level::Advanced)
            .cond(|c| c.own.bool(EFFECT_NAME) && c.own.bool(AMPLIFIER_TEXT) && c.own.bool(ROMAN)),
    );
    m.push(Setting::new(DURATION, true).level(Level::Medium));
    m.push(Setting::new(COMPACT, false).level(Level::Medium));

    m.push(Setting::label("General Options").level(Level::Simple));
    m.push(Setting::new(SHOW_WHILE_TYPING, true).level(Level::Advanced));
    m.push(Setting::new(INFO_IN_INVENTORY, false).level(Level::Simple));
    m.push(
        Setting::new(TEXT_SHADOW, true)
            .level(Level::Medium)
            .cond(name_or_duration),
    );
    m.push(
        Setting::new(SPACING, 4.0f32)
            .range(0.0f32, 15.0f32)
            .unit("px")
            .level(Level::Medium),
    );

    m.push(Setting::label("Sorting Options").level(Level::Medium));
    m.push(
        Setting::choice(
            SORTING,
            "Vanilla",
            &["Vanilla", "Alphabetical", "Duration", "Amplifier"],
        )
        .level(Level::Medium),
    );
    m.push(Setting::new(REVERSE, false).level(Level::Medium));

    m.push(Setting::label("Blink Options").level(Level::Simple));
    m.push(Setting::new(BLINK, true).level(Level::Simple));
    m.push(
        Setting::new(NAME_BLINK, false)
            .level(Level::Medium)
            .cond(|c| c.own.bool(BLINK) && c.own.bool(EFFECT_NAME)),
    );
    m.push(
        Setting::new(ICON_BLINK, false)
            .level(Level::Medium)
            .cond(|c| c.own.bool(BLINK) && c.own.bool(ICON)),
    );
    m.push(
        Setting::new(DURATION_BLINK, true)
            .level(Level::Medium)
            .cond(|c| c.own.bool(BLINK) && c.own.bool(DURATION)),
    );
    m.push(
        Setting::new(BLINK_DURATION, 10.0f32)
            .range(2.0f32, 60.0f32)
            .unit("s")
            .level(Level::Simple)
            .cond(blink),
    );
    m.push(
        Setting::new(BLINK_SPEED, 1.0f32)
            .range(0.2f32, 3.5f32)
            .unit("s")
            .level(Level::Medium)
            .cond(blink),
    );

    m.push(Setting::label("Excluding Options").level(Level::Medium));
    m.push(Setting::new(EXCLUDE_PERMANENT, false).level(Level::Medium));
    m.push(
        Setting::choice(EXCLUDE_DURATION, "OFF", &EXCLUDE_OPTIONS)
            .desc("Exclude all active effects above a set duration.")
            .level(Level::Medium),
    );
    m.push(
        Setting::new(EXCLUDED_DURATION, 30.0f32)
            .desc("The duration effects are excluded")
            .range(2.0f32, 90.0f32)
            .unit("s")
            .level(Level::Medium)
            .cond(|c| c.own.str(EXCLUDE_DURATION) != "OFF"),
    );
    m.push(
        Setting::choice(EXCLUDE_AMPLIFIER, "OFF", &EXCLUDE_OPTIONS)
            .desc("Exclude all active effects below a set amplifier.")
            .level(Level::Medium),
    );
    m.push(
        Setting::new(EXCLUDED_AMPLIFIER, 10)
            .desc("The duration effects are excluded")
            .range(0, 20)
            .level(Level::Medium)
            .cond(|c| c.own.str(EXCLUDE_AMPLIFIER) != "OFF"),
    );
    m.push(
        Setting::choice(
            EXCLUDE_KIND,
            "OFF",
            &["OFF", "Only Helpful", "Only Harmful"],
        )
        .level(Level::Medium),
    );
    m.push(
        Setting::new(EXCLUDE_SPECIFIC, Value::List(Vec::new()))
            .accepted_values(&EXCLUDABLE)
            .level(Level::Medium),
    );

    m.push(
        Setting::label("Color Options")
            .level(Level::Simple)
            .cond(name_or_duration),
    );
    m.push(
        Setting::new(PACK_COLORS, true)
            .level(Level::Medium)
            .cond(|c| c.own.bool(EFFECT_NAME) && c.own.bool(EFFECT_NAME_TEXT)),
    );
    let modes = ["Static", "Effect", "Duration"];
    m.push(
        Setting::choice(NAME_COLOR_MODE, "Static", &modes)
            .level(Level::Medium)
            .cond(name),
    );
    m.push(
        Setting::choice(DURATION_COLOR_MODE, "Static", &modes)
            .level(Level::Medium)
            .cond(|c| c.own.bool(DURATION)),
    );
    m.push(
        Setting::choice(
            COLOR_TYPE,
            "Default",
            &[
                "Default",
                "Potion Colors",
                "Color Codes",
                "Good/Bad",
                "Vibrant",
            ],
        )
        .level(Level::Medium)
        .cond(|c| {
            c.own.str(DURATION_COLOR_MODE) == "Effect" || c.own.str(NAME_COLOR_MODE) == "Effect"
        }),
    );
    m.push(
        Setting::color(NAME_COLOR, -1)
            .level(Level::Simple)
            .cond(|c| c.own.bool(EFFECT_NAME) && c.own.str(NAME_COLOR_MODE) == "Static"),
    );
    m.push(
        Setting::color(DURATION_COLOR, -1)
            .level(Level::Simple)
            .cond(|c| c.own.bool(DURATION) && c.own.str(DURATION_COLOR_MODE) == "Static"),
    );
    m.set_preview_icon("minecraft/client/icons/mods/speed_icon.png", 28.0, 28.0);
    m.description = "Displays your active potion effects.";
    m.creators = vec!["bspkrs", "jadedcat"];
    m.imp = Some(Box::new(PotionEffects::default()));
    m
}

/// The mod's own state.
#[derive(Debug, Default)]
pub struct PotionEffects {
    /// `ticks`: counts up each tick and restarts with each blink.
    pub ticks: i32,
}

impl ModImpl for PotionEffects {
    fn tick(&mut self, _m: &mut Module, _cx: &mut TickCtx<'_>) {
        self.ticks = self.ticks.wrapping_add(1);
    }

    /// `onPreviewDraw`: two made-up effects while the player has none.
    fn preview(&mut self, m: &mut Module, hud: &mut Hud<'_, '_, '_>) {
        if !m.render_hud {
            return;
        }
        let mut effects = hud.player.map(|p| p.effects.ordered()).unwrap_or_default();
        if effects.is_empty() {
            hud.list.push();
            let scale = hud.master_scale(m);
            m.scale_and_translate(hud.list, hud.sw, hud.sh, scale, m.width, m.height);
            effects.push(PotionEffect::new(potion::SPEED, 1200, 3));
            effects.push(PotionEffect::new(potion::STRENGTH, 30, 3));
            self.draw_effects(m, hud, effects);
            hud.list.pop();
        }
    }

    /// `onGuiDraw`.
    fn draw(&mut self, m: &mut Module, hud: &mut Hud<'_, '_, '_>) {
        if !m.render_hud || (m.hidden_from_hud && !hud.info.layout_editor_open) {
            return;
        }
        if m.settings.bool(SHOW_WHILE_TYPING) || !hud.info.chat_open {
            hud.list.push();
            let scale = hud.master_scale(m);
            m.scale_and_translate(hud.list, hud.sw, hud.sh, scale, m.width, m.height);
            let effects = hud.player.map(|p| p.effects.ordered()).unwrap_or_default();
            if !effects.is_empty() {
                self.draw_effects(m, hud, effects);
            }
            hud.list.pop();
        }
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

impl PotionEffects {
    fn draw_effects(
        &mut self,
        m: &mut Module,
        hud: &mut Hud<'_, '_, '_>,
        effects: Vec<PotionEffect>,
    ) {
        let inventory = hud.ctx.texture(INVENTORY);
        let fonts = hud.ctx.fonts;
        let i18n = hud.ctx.i18n;
        let editor = hud.info.editor_open;
        self.info(
            m,
            hud.list,
            &fonts.vanilla,
            i18n,
            inventory,
            editor,
            effects,
        );
    }

    /// `info`: draw the effects and size the mod to them. `editor_open`
    /// is `HudLayoutEditorGui`, `ModulePlaceGui` or `ProfileCreatorGui`
    /// being open, which shows the excluded effects too.
    #[allow(clippy::too_many_arguments)]
    pub fn info(
        &mut self,
        m: &mut Module,
        list: &mut DrawList,
        font: &VanillaFont,
        i18n: &I18n,
        inventory: TextureId,
        editor_open: bool,
        mut effects: Vec<PotionEffect>,
    ) {
        let s = &m.settings;
        let position = m.position();
        let last_width = m.width;
        let show_icon = s.bool(ICON);
        let effect_name = s.bool(EFFECT_NAME);
        let name_text = s.bool(EFFECT_NAME_TEXT);
        let amplifier_text = s.bool(AMPLIFIER_TEXT);
        let duration = s.bool(DURATION);
        let compact = s.bool(COMPACT);
        let shadow = s.bool(TEXT_SHADOW);
        let mut height = 0i32;
        let mut width = 0i32;
        let potion_spacing = s.float(SPACING);
        let spacing = potion_spacing
            + if show_icon || effect_name && duration {
                18.0
            } else {
                (font.font_height - 1) as f32
            };
        let icon_pos = if show_icon { 20.0f32 } else { 0.0 };
        let space_width = font.string_width(" ");
        sort_effects(s, i18n, &mut effects);

        for e in &effects {
            let excluded = exclude_potion(s, e);
            if excluded && !editor_open {
                continue;
            }
            let showing = self.showing_during_blink(s, e.duration as f32);
            let pack_override = s.bool(PACK_COLORS);
            let mut effect_width = 0i32;
            let effect_y = if duration && !compact {
                0
            } else if show_icon || compact {
                5
            } else {
                0
            };
            let mut name = String::new();
            if name_text {
                name.push_str(&i18n.tr(e.effect_name()));
            }
            if amplifier_text {
                name.push_str(&amplifier_numerals(s, e.amplifier));
            }
            if effect_name && (showing || !s.bool(NAME_BLINK)) {
                effect_width = font.string_width(&name) + icon_pos as i32;
                let color = potion_color(s, s.color(NAME_COLOR), s.str(NAME_COLOR_MODE), e);
                let text = if pack_override {
                    format!("{name}§r")
                } else {
                    format!("{}§r", strip_color(&name))
                };
                let x = match position {
                    Position::Right => Some(last_width - effect_width as f32),
                    Position::Left => Some(icon_pos),
                    Position::Center => Some(
                        last_width / 2.0 - (effect_width / 2) as f32
                            + if compact {
                                icon_pos / 2.0 - 2.0
                            } else {
                                icon_pos
                            },
                    ),
                    _ => None,
                };
                if let Some(x) = x {
                    let y = height as f32 + effect_y as f32;
                    font.draw_to(list, &text, x, y, color as u32, shadow);
                }
                width = width.max(effect_width);
            }
            let string = potion::duration_string(e);
            let duration_width = if duration {
                font.string_width(&string) + icon_pos as i32
            } else {
                18
            };
            let duration_y = if effect_name && !name.is_empty() && !compact {
                10
            } else if show_icon || compact {
                5
            } else {
                0
            };
            let compact_req =
                compact && effect_name && (name_text || amplifier_text) && !name.is_empty();
            if duration && (showing || !s.bool(DURATION_BLINK)) {
                let color = potion_color(s, s.color(DURATION_COLOR), s.str(DURATION_COLOR_MODE), e);
                let x = match position {
                    Position::Right => Some(
                        last_width
                            - duration_width as f32
                            - if compact_req {
                                effect_width as f32 - icon_pos + space_width as f32
                            } else {
                                0.0
                            },
                    ),
                    Position::Left => Some(if compact_req {
                        (effect_width + space_width) as f32
                    } else {
                        icon_pos
                    }),
                    Position::Center => Some(
                        last_width / 2.0
                            + if compact_req {
                                (effect_width / 2) as f32 + 2.0 - icon_pos / 2.0
                            } else {
                                -((duration_width / 2) as f32) + icon_pos
                            },
                    ),
                    _ => None,
                };
                if let Some(x) = x {
                    let text = format!("{string}§r");
                    let y = (height + duration_y) as f32;
                    font.draw_to(list, &text, x, y, color as u32, shadow);
                }
            }
            if let Some(p) = e.potion()
                && p.has_status_icon()
                && show_icon
                && (showing || !s.bool(ICON_BLINK))
            {
                list.set_color(1.0, 1.0, 1.0, if excluded { 0.5 } else { 1.0 });
                list.bind(inventory);
                let index = p.icon as i32;
                let x = if position == Position::Left || !effect_name && !duration {
                    Some(0.0)
                } else if position == Position::Right {
                    Some(last_width - 20.0)
                } else if position == Position::Center {
                    let w = if effect_name {
                        effect_width
                    } else {
                        duration_width
                    };
                    Some(
                        last_width / 2.0
                            - (w / 2) as f32
                            - if compact_req {
                                icon_pos / 2.0 + 2.0
                            } else {
                                0.0
                            },
                    )
                } else {
                    None
                };
                if let Some(x) = x {
                    list.textured_modal(
                        x,
                        height as f32,
                        (index % 8 * 18) as f32,
                        (198 + index / 8 * 18) as f32,
                        18.0,
                        18.0,
                    );
                }
            }
            width = width.max(duration_width);
            if duration_width / 2 + effect_width + space_width > width && compact {
                width = duration_width / 2 + effect_width + space_width;
            }
            // `height += spacing`: an int plus a float, truncated.
            height = (height as f32 + spacing) as i32;
        }
        m.set_dimensions(width as f32, height as f32 - potion_spacing);
    }

    /// `showEffectDuringBlink`: whether an effect about to run out shows in
    /// this half of the blink (restarting the count once it ends).
    pub fn showing_during_blink(&mut self, s: &Settings, duration: f32) -> bool {
        let blink_speed = s.float(BLINK_SPEED) * 10.0;
        if s.bool(BLINK) && duration <= s.float(BLINK_DURATION) * 20.0 {
            if self.ticks as f32 > blink_speed * 2.0 {
                self.ticks = 0;
            }
            return self.ticks as f32 <= blink_speed;
        }
        true
    }
}

/// `potionColor`: the colour of an effect's name or time by `mode`
/// ("Static", "Effect" or "Duration"), at half the opacity when excluded.
pub fn potion_color(s: &Settings, static_color: i32, mode: &str, e: &PotionEffect) -> i32 {
    let time = e.duration;
    let value = match mode {
        "Effect" => {
            let i = (e.id as usize).wrapping_sub(1);
            let table = match s.str(COLOR_TYPE) {
                "Default" => Some(&COLORS_DEFAULT),
                "Potion Colors" => Some(&COLORS_POTION),
                "Color Codes" => Some(&COLORS_CODES),
                "Vibrant" => Some(&COLORS_VIBRANT),
                _ => None,
            };
            match table {
                Some(t) => t.get(i).copied().unwrap_or(static_color),
                None if e.potion().is_some_and(|p| p.bad) => -7335920,
                None => -15691760,
            }
        }
        "Duration" => {
            if time >= 1200 {
                -16733696
            } else if time >= 600 {
                -11141291
            } else if time >= 200 {
                -171
            } else if time >= 100 {
                -43691
            } else {
                -5636096
            }
        }
        _ => static_color,
    };
    let opacity = value >> 24 & 0xFF;
    let k = if exclude_potion(s, e) { 0.5f32 } else { 1.0 };
    let opacity = (opacity as f32 * k) as i32;
    value & 0xFFFFFF | opacity << 24
}

/// `sortEffects`.
pub fn sort_effects(s: &Settings, i18n: &I18n, effects: &mut [PotionEffect]) {
    match s.str(SORTING) {
        "Alphabetical" => {
            // `String.compareTo`: by UTF-16 code units.
            effects.sort_by_cached_key(|e| {
                i18n.tr(e.effect_name())
                    .encode_utf16()
                    .collect::<Vec<u16>>()
            });
        }
        "Duration" => effects.sort_by_key(|e| e.duration),
        "Amplifier" => {
            effects.sort_by_key(|e| e.amplifier);
            effects.reverse();
        }
        _ => {}
    }
    if s.bool(REVERSE) {
        effects.reverse();
    }
}

/// `excludePotions`: whether the settings hide an effect.
pub fn exclude_potion(s: &Settings, e: &PotionEffect) -> bool {
    let bad = e.potion().is_some_and(|p| p.bad);
    let kind = s.str(EXCLUDE_KIND);
    (Module::exclude_array_options(
        s.str(EXCLUDE_DURATION),
        e.duration,
        s.float(EXCLUDED_DURATION) * 20.0,
    ) && !e.duration_max)
        || (s.bool(EXCLUDE_PERMANENT) && e.duration_max)
        || Module::exclude_array_options(
            s.str(EXCLUDE_AMPLIFIER),
            e.amplifier,
            (s.int(EXCLUDED_AMPLIFIER) - 1) as f32,
        )
        || (kind == "Only Helpful" && !bad)
        || (kind == "Only Harmful" && bad)
        || s.get(EXCLUDE_SPECIFIC).list().contains(&(e.id as i32))
}

/// `amplifierNumerals`: the level after the name, in Roman numerals up to
/// "Max Roman Numeral" (and none for level I unless "Show Level 1").
pub fn amplifier_numerals(s: &Settings, level: i32) -> String {
    let space = if s.bool(EFFECT_NAME_TEXT) { " " } else { "" };
    let mut level = level;
    if level < 0 {
        level = 127 + (128 + level).abs();
    }
    let l = level + 1;
    let min_level = if s.bool(LEVEL_ONE) { 0 } else { 1 };
    if s.bool(ROMAN) && level >= min_level && level <= s.int(MAX_ROMAN) {
        let ones = "I".repeat(l.max(0) as usize);
        let roman = ones
            .replace("IIIII", "V")
            .replace("IIII", "IV")
            .replace("VV", "X")
            .replace("VIV", "IX")
            .replace("XXXXX", "L")
            .replace("XXXX", "XL")
            .replace("LL", "C")
            .replace("LXL", "XC")
            .replace("CCCCC", "D")
            .replace("CCCC", "CD")
            .replace("DD", "M")
            .replace("DCD", "CM");
        format!("{space}{roman}")
    } else if level >= min_level {
        format!("{space}{l}")
    } else {
        String::new()
    }
}

/// `stripColor`: every colour code (`§0`–`§f`, either case) becomes `§r`,
/// so the name takes the mod's colour; formatting codes stay.
pub fn strip_color(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '§'
            && let Some(&n) = chars.peek()
            && n.is_ascii_hexdigit()
        {
            chars.next();
            out.push_str("§r");
            continue;
        }
        out.push(ch);
    }
    out
}

/// `InventoryEffectRenderer.initGui`: whether the inventory screens list
/// the effects. The mod's own switch counts while it is on, the global
/// "Show Potion info in inventory" while it is off.
pub fn inventory_shows_effects(cb: &crate::cb::Cb) -> bool {
    let module = cb.module(super::POTION_EFFECTS);
    let enabled = module.is_some_and(|m| m.enabled);
    let own = enabled && module.is_some_and(|m| m.settings.bool(INFO_IN_INVENTORY));
    let global = !enabled && cb.global.bool(crate::cb::global::SHOW_POTION_INFO);
    own || global
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cb::setting::SettingType;

    fn settings() -> Settings {
        module().settings
    }

    #[test]
    fn settings_match_the_java_constructor() {
        let m = module();
        let names: Vec<(&str, String)> = m
            .settings
            .iter()
            .skip(5)
            .map(|s| {
                let v = if s.is_label() {
                    s.value.java_string()
                } else {
                    String::new()
                };
                (s.name.as_str(), v)
            })
            .collect();
        let expect = [
            ("label", "Component Options"),
            (ICON, ""),
            (EFFECT_NAME, ""),
            (EFFECT_NAME_TEXT, ""),
            (AMPLIFIER_TEXT, ""),
            (ROMAN, ""),
            (LEVEL_ONE, ""),
            (MAX_ROMAN, ""),
            (DURATION, ""),
            (COMPACT, ""),
            ("label", "General Options"),
            (SHOW_WHILE_TYPING, ""),
            (INFO_IN_INVENTORY, ""),
            (TEXT_SHADOW, ""),
            (SPACING, ""),
            ("label", "Sorting Options"),
            (SORTING, ""),
            (REVERSE, ""),
            ("label", "Blink Options"),
            (BLINK, ""),
            (NAME_BLINK, ""),
            (ICON_BLINK, ""),
            (DURATION_BLINK, ""),
            (BLINK_DURATION, ""),
            (BLINK_SPEED, ""),
            ("label", "Excluding Options"),
            (EXCLUDE_PERMANENT, ""),
            (EXCLUDE_DURATION, ""),
            (EXCLUDED_DURATION, ""),
            (EXCLUDE_AMPLIFIER, ""),
            (EXCLUDED_AMPLIFIER, ""),
            (EXCLUDE_KIND, ""),
            (EXCLUDE_SPECIFIC, ""),
            ("label", "Color Options"),
            (PACK_COLORS, ""),
            (NAME_COLOR_MODE, ""),
            (DURATION_COLOR_MODE, ""),
            (COLOR_TYPE, ""),
            (NAME_COLOR, ""),
            (DURATION_COLOR, ""),
        ];
        let expect: Vec<(&str, String)> = expect.iter().map(|(n, v)| (*n, v.to_string())).collect();
        assert_eq!(names, expect);

        let s = &m.settings;
        let defaults: Vec<String> = s
            .iter()
            .skip(5)
            .filter(|s| !s.is_label())
            .map(|s| s.value.java_string())
            .collect();
        assert_eq!(
            defaults,
            [
                "true", "true", "true", "true", "true", "false", "10", "true", "false", "true",
                "false", "true", "4.0", "Vanilla", "false", "true", "false", "false", "true",
                "10.0", "1.0", "false", "OFF", "30.0", "OFF", "10", "OFF", "[]", "true", "Static",
                "Static", "Default", "-1", "-1"
            ]
        );
        let range = |n: &str| (s.get(n).min_f().unwrap(), s.get(n).max_f().unwrap());
        assert_eq!(range(MAX_ROMAN), (1.0, 255.0));
        assert_eq!(range(SPACING), (0.0, 15.0));
        assert_eq!(range(BLINK_DURATION), (2.0, 60.0));
        assert_eq!(range(BLINK_SPEED), (0.2f32 as f64, 3.5));
        assert_eq!(range(EXCLUDED_DURATION), (2.0, 90.0));
        assert_eq!(range(EXCLUDED_AMPLIFIER), (0.0, 20.0));
        assert_eq!(range(NAME_COLOR), (i32::MIN as f64, i32::MAX as f64));
        assert_eq!(s.get(SPACING).unit, "px");
        assert_eq!(s.get(BLINK_SPEED).unit, "s");
        assert_eq!(s.get(MAX_ROMAN).level, Some(Level::Advanced));
        assert_eq!(s.get(INFO_IN_INVENTORY).level, Some(Level::Simple));
        assert_eq!(s.get(EXCLUDE_DURATION).accepted, EXCLUDE_OPTIONS);
        assert_eq!(
            s.get(EXCLUDE_DURATION).description,
            "Exclude all active effects above a set duration."
        );
        assert_eq!(
            s.get(EXCLUDED_AMPLIFIER).description,
            "The duration effects are excluded"
        );
        assert_eq!(
            s.get(EXCLUDE_SPECIFIC).java_type(),
            Some(SettingType::ArrayList)
        );
        assert_eq!(s.get(EXCLUDE_SPECIFIC).accepted_values, EXCLUDABLE);
        assert_eq!(m.default_anchor, Some(GuiAnchor::LeftMiddle));
        assert!(!m.default_state);
        assert_eq!(
            m.preview,
            crate::cb::module::Preview::Icon {
                texture: "minecraft/client/icons/mods/speed_icon.png".into(),
                w: 28.0,
                h: 28.0
            }
        );
        assert_eq!(m.creators, ["bspkrs", "jadedcat"]);
    }

    #[test]
    fn numerals_follow_the_level_settings() {
        let mut s = settings();
        assert_eq!(amplifier_numerals(&s, 0), "", "level I is hidden");
        assert_eq!(amplifier_numerals(&s, 1), " II");
        assert_eq!(amplifier_numerals(&s, 3), " IV");
        assert_eq!(amplifier_numerals(&s, 4), " V");
        assert_eq!(amplifier_numerals(&s, 8), " IX");
        assert_eq!(amplifier_numerals(&s, 9), " X");
        assert_eq!(amplifier_numerals(&s, 10), " XI");
        assert_eq!(amplifier_numerals(&s, 11), " 12", "past Max Roman Numeral");
        // A byte amplifier read as negative: -1 is level 254.
        assert_eq!(amplifier_numerals(&s, -1), " 255");
        s.get_mut(MAX_ROMAN).value = 255.into();
        assert_eq!(amplifier_numerals(&s, 13), " XIV");
        assert_eq!(amplifier_numerals(&s, 18), " XIX");
        assert_eq!(amplifier_numerals(&s, 39), " XL");
        assert_eq!(amplifier_numerals(&s, 89), " XC");
        assert_eq!(amplifier_numerals(&s, 98), " XCIX");
        assert_eq!(amplifier_numerals(&s, 249), " CCL");
        assert_eq!(amplifier_numerals(&s, -1), " CCLV");
        assert_eq!(
            amplifier_numerals(&s, 399),
            " 400",
            "above the slider's maximum"
        );
        s.get_mut(LEVEL_ONE).value = true.into();
        assert_eq!(amplifier_numerals(&s, 0), " I");
        s.get_mut(ROMAN).value = false.into();
        assert_eq!(amplifier_numerals(&s, 0), " 1");
        s.get_mut(EFFECT_NAME_TEXT).value = false.into();
        assert_eq!(amplifier_numerals(&s, 2), "3");
    }

    #[test]
    fn colour_codes_are_reset_but_formatting_stays() {
        assert_eq!(strip_color("§aSpeed §lII"), "§rSpeed §lII");
        assert_eq!(strip_color("§FA§k§9b§"), "§rA§k§rb§");
    }

    #[test]
    fn colours_by_mode() {
        let mut s = settings();
        let speed = PotionEffect::new(potion::SPEED, 1200, 0);
        assert_eq!(potion_color(&s, -1, "Static", &speed), -1);
        assert_eq!(potion_color(&s, -1, "Effect", &speed), -11141121);
        let durations = [
            (1200, -16733696),
            (600, -11141291),
            (200, -171),
            (100, -43691),
            (99, -5636096),
        ];
        for (t, color) in durations {
            let e = PotionEffect::new(potion::SPEED, t, 0);
            assert_eq!(potion_color(&s, -1, "Duration", &e), color, "{t}");
        }
        s.get_mut(COLOR_TYPE).value = "Good/Bad".into();
        let poison = PotionEffect::new(potion::POISON, 100, 0);
        assert_eq!(potion_color(&s, -1, "Effect", &speed), -15691760);
        assert_eq!(potion_color(&s, -1, "Effect", &poison), -7335920);
        s.get_mut(COLOR_TYPE).value = "Color Codes".into();
        let boost = PotionEffect::new(potion::HEALTH_BOOST, 100, 0);
        assert_eq!(potion_color(&s, -1, "Effect", &boost), 0xFF5555);
        s.get_mut(COLOR_TYPE).value = "Vibrant".into();
        assert_eq!(
            potion_color(
                &s,
                -1,
                "Effect",
                &PotionEffect::new(potion::SATURATION, 1, 0)
            ),
            c(0xFFFFFF99)
        );
        // Excluded effects (shown in the editor) are at half opacity.
        s.get_mut(EXCLUDE_KIND).value = "Only Helpful".into();
        assert_eq!(potion_color(&s, -1, "Static", &speed), 0x7FFFFFFF);
        assert_eq!(potion_color(&s, -1, "Static", &poison), -1);
    }

    #[test]
    fn exclusion_rules() {
        let mut s = settings();
        let mut e = PotionEffect::new(potion::SPEED, 700, 2);
        assert!(!exclude_potion(&s, &e));
        s.get_mut(EXCLUDE_DURATION).value = "Above".into();
        assert!(exclude_potion(&s, &e), "35 s is above 30 s");
        e.duration_max = true;
        assert!(
            !exclude_potion(&s, &e),
            "a permanent effect has no duration"
        );
        s.get_mut(EXCLUDE_PERMANENT).value = true.into();
        assert!(exclude_potion(&s, &e));
        let mut s = settings();
        s.get_mut(EXCLUDE_AMPLIFIER).value = "Below".into();
        s.get_mut(EXCLUDED_AMPLIFIER).value = 3.into();
        assert!(exclude_potion(&s, &PotionEffect::new(potion::SPEED, 1, 1)));
        assert!(!exclude_potion(&s, &PotionEffect::new(potion::SPEED, 1, 2)));
        let mut s = settings();
        s.get_mut(EXCLUDE_SPECIFIC).value = Value::List(vec![5, 22]);
        assert!(exclude_potion(
            &s,
            &PotionEffect::new(potion::STRENGTH, 1, 0)
        ));
        assert!(!exclude_potion(&s, &PotionEffect::new(potion::SPEED, 1, 0)));
        s.get_mut(EXCLUDE_KIND).value = "Only Harmful".into();
        assert!(exclude_potion(&s, &PotionEffect::new(potion::WITHER, 1, 0)));
    }

    #[test]
    fn sorting_methods() {
        let mut map = std::collections::HashMap::new();
        map.insert("potion.moveSpeed".to_string(), "Speed".to_string());
        map.insert("potion.damageBoost".to_string(), "Strength".to_string());
        map.insert(
            "potion.regeneration".to_string(),
            "Regeneration".to_string(),
        );
        let i18n = I18n::from_map(map);
        let mut s = settings();
        let effects = vec![
            PotionEffect::new(potion::SPEED, 300, 1),
            PotionEffect::new(potion::STRENGTH, 100, 0),
            PotionEffect::new(potion::REGENERATION, 200, 1),
        ];
        let ids = |v: &[PotionEffect]| v.iter().map(|e| e.id).collect::<Vec<u8>>();
        let mut v = effects.clone();
        sort_effects(&s, &i18n, &mut v);
        assert_eq!(ids(&v), [1, 5, 10]);
        s.get_mut(SORTING).value = "Alphabetical".into();
        sort_effects(&s, &i18n, &mut v);
        assert_eq!(ids(&v), [10, 1, 5]);
        s.get_mut(SORTING).value = "Duration".into();
        sort_effects(&s, &i18n, &mut v);
        assert_eq!(ids(&v), [5, 10, 1]);
        // Ascending, then reversed: the tie keeps its reversed order.
        s.get_mut(SORTING).value = "Amplifier".into();
        let mut v = effects.clone();
        sort_effects(&s, &i18n, &mut v);
        assert_eq!(ids(&v), [10, 1, 5]);
        s.get_mut(REVERSE).value = true.into();
        let mut v = effects;
        sort_effects(&s, &i18n, &mut v);
        assert_eq!(ids(&v), [5, 1, 10]);
    }

    #[test]
    fn blinking_alternates_every_blink_speed_tenths() {
        let s = settings();
        // Above "Blink Duration" (10 s): always shown.
        let mut p = PotionEffects { ticks: 15 };
        assert!(p.showing_during_blink(&s, 201.0));
        let shown: Vec<bool> = (0..25)
            .map(|t| {
                p.ticks = t;
                p.showing_during_blink(&s, 200.0)
            })
            .collect();
        assert!(shown[..=10].iter().all(|b| *b));
        assert!(shown[11..=20].iter().all(|b| !*b));
        // Past twice the speed the count restarts, shown again.
        assert!(shown[21]);
        assert_eq!(p.ticks, 0);
    }

    #[test]
    fn the_preview_effects_size_the_mod() {
        let Some(font) = super::super::test_font() else {
            return;
        };
        let mut map = std::collections::HashMap::new();
        map.insert("potion.moveSpeed".to_string(), "Speed".to_string());
        map.insert("potion.damageBoost".to_string(), "Strength".to_string());
        let i18n = I18n::from_map(map);
        let mut m = module();
        let mut list = DrawList::new(854, 480, 427.0, 240.0);
        let effects = vec![
            PotionEffect::new(potion::SPEED, 1200, 3),
            PotionEffect::new(potion::STRENGTH, 30, 3),
        ];
        let mut p = PotionEffects::default();
        p.info(
            &mut m,
            &mut list,
            &font,
            &i18n,
            TextureId(7),
            true,
            effects.clone(),
        );
        // "Strength IV" is 58 wide, plus the 20 of the icon; two rows of
        // 18 + 4 less the last spacing.
        assert_eq!((m.width, m.height), (78.0, 40.0));
        assert!(list.commands.iter().any(|c| c.texture == TextureId(7)));
        // Compact: name and time on one line.
        m.settings.get_mut(COMPACT).value = true.into();
        p.info(
            &mut m,
            &mut list,
            &font,
            &i18n,
            TextureId(7),
            true,
            effects.clone(),
        );
        // Strength: 78 + 4 + (20 + 20) / 2.
        assert_eq!((m.width, m.height), (102.0, 40.0));
        // Nothing but the time: 9 − 1 + 4 per row.
        let mut m = module();
        for n in [ICON, EFFECT_NAME] {
            m.settings.get_mut(n).value = false.into();
        }
        p.info(&mut m, &mut list, &font, &i18n, TextureId(7), true, effects);
        assert_eq!((m.width, m.height), (20.0, 20.0));
    }

    #[test]
    fn the_inventory_list_follows_the_mod() {
        let dir = std::env::temp_dir().join("cb-potion-effects-test-unused");
        let mut cb = crate::cb::Cb::new(&dir);
        assert!(
            inventory_shows_effects(&cb),
            "the global switch, while the mod is off"
        );
        let i = cb.module_index(super::super::POTION_EFFECTS).unwrap();
        cb.modules[i].enabled = true;
        assert!(!inventory_shows_effects(&cb));
        cb.modules[i].settings.get_mut(INFO_IN_INVENTORY).value = true.into();
        assert!(inventory_shows_effects(&cb));
    }
}
