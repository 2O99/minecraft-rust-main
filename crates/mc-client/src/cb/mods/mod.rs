//! `module.ModuleManager`: the mods, in `playerMods` order.
//!
//! Only the ported mods are built; the names of the others are kept so a
//! profile written by CheatBreaker keeps their sections when the port
//! rewrites it.

use super::module::Module;

pub mod armor_status;
pub mod auto_text;
pub mod block_overlay;
pub mod boss_bar;
pub mod chat;
pub mod clock;
pub mod color_saturation;
pub mod combat;
pub mod combo_counter;
pub mod container_blur;
pub mod cooldowns;
pub mod coordinates;
pub mod cps;
pub mod direction_hud;
pub mod environment_changer;
pub mod fps;
pub mod hit_fix;
pub mod hitbox;
pub mod key_strokes;
pub mod keymod;
pub mod memory_usage;
pub mod minifeast;
pub mod minimap;
pub mod nametag;
pub mod nick_hider;
pub mod notifications;
pub mod pack_display;
pub mod ping;
pub mod player_list;
pub mod potion_counter;
pub mod potion_effects;
pub mod reach_display;
pub mod saturation;
pub mod scoreboard;
pub mod server_address;
pub mod simple;
pub mod sprint_reset_counter;
pub mod time_changer;
pub mod toggle_sprint;
pub mod vignette;

pub const COORDINATES: &str = "Coordinates";
pub const MINIMAP: &str = "Zans Minimap";
pub const TOGGLE_SPRINT: &str = "ToggleSprint";
pub const POTION_EFFECTS: &str = "Potion Effects";
pub const ARMOR_STATUS: &str = "Armor Status";
pub const KEY_STROKES: &str = "Key Strokes";
pub const SCOREBOARD: &str = "Scoreboard";
pub const PLAYER_LIST: &str = "Player List";
pub const CHAT: &str = "Chat";
pub const BOSS_BAR: &str = "Boss bar";
pub const COOLDOWNS: &str = "Cooldowns";
pub const NOTIFICATIONS: &str = "Notifications";
pub const DIRECTION_HUD: &str = "Direction HUD";
pub const ENVIRONMENT_CHANGER: &str = "Environment Changer";
pub const ENCHANTMENT_GLINT: &str = "Enchantment Glint";
pub const CROSSHAIR: &str = "Crosshair";
pub const HIT_COLOR: &str = "Hit Color";
pub const PARTICLES: &str = "Particles";
pub const NAMETAG: &str = "Nametag";
pub const NICK_HIDER: &str = "Nick Hider";
pub const AUTO_TEXT: &str = "Auto Text";
pub const BLOCK_OVERLAY: &str = "Block Overlay";
pub const PACK_TWEAKS: &str = "Pack Tweaks";
pub const PERSPECTIVE: &str = "Perspective";
pub const CPS: &str = "CPS";
pub const FPS: &str = "FPS";
pub const MEMORY_USAGE: &str = "Memory Usage";
pub const POTION_COUNTER: &str = "Potion Counter";
pub const COMBO_COUNTER: &str = "Combo Counter";
pub const SPRINT_RESET_COUNTER: &str = "Sprint Reset Counter";
pub const REACH_DISPLAY: &str = "Reach Display";
pub const SERVER_ADDRESS: &str = "Server Address";
pub const PING: &str = "Ping";
pub const CLOCK: &str = "Clock";
pub const SATURATION: &str = "Saturation";
pub const PACK_DISPLAY: &str = "Pack Display";
pub const MOTION_BLUR: &str = "Motion Blur";
/// Not in CheatBreaker: kept after its mods so its profiles stay in order.
pub const KEYMOD: &str = "Keymod";
/// From the 600 Client.
pub const HIT_FIX: &str = "Hit Fix";
pub const VIGNETTE: &str = "Vignette";
pub const TIME_CHANGER: &str = "Time Changer";
pub const MINIFEAST: &str = "MiniFeast";
/// From the Taller client.
pub const HITBOX: &str = "Hitbox";
pub const COLOR_SATURATION: &str = "Color Saturation";
pub const CONTAINER_BLUR: &str = "Container Blur";

/// `ModuleManager.playerMods` followed by `staffMods`, by name: the order
/// `ConfigManager.writeProfile` writes their sections in.
pub const JAVA_ORDER: [&str; 55] = [
    COORDINATES,
    MINIMAP,
    TOGGLE_SPRINT,
    POTION_EFFECTS,
    ARMOR_STATUS,
    KEY_STROKES,
    SCOREBOARD,
    PLAYER_LIST,
    CHAT,
    BOSS_BAR,
    COOLDOWNS,
    NOTIFICATIONS,
    DIRECTION_HUD,
    ENVIRONMENT_CHANGER,
    ENCHANTMENT_GLINT,
    CROSSHAIR,
    HIT_COLOR,
    PARTICLES,
    NAMETAG,
    NICK_HIDER,
    AUTO_TEXT,
    BLOCK_OVERLAY,
    PACK_TWEAKS,
    PERSPECTIVE,
    CPS,
    FPS,
    MEMORY_USAGE,
    POTION_COUNTER,
    COMBO_COUNTER,
    SPRINT_RESET_COUNTER,
    REACH_DISPLAY,
    SERVER_ADDRESS,
    PING,
    CLOCK,
    SATURATION,
    PACK_DISPLAY,
    MOTION_BLUR,
    KEYMOD,
    HIT_FIX,
    VIGNETTE,
    TIME_CHANGER,
    MINIFEAST,
    HITBOX,
    COLOR_SATURATION,
    CONTAINER_BLUR,
    // staffMods: never ported, their sections only kept.
    "xray",
    "nametags",
    "noclip",
    "bunnyhop",
    "FPS Spoofer",
    "FastPlace",
    "AutoClicker",
    "Reach",
    "TriggerBot",
    "Projectile Modifiers",
];

/// The comment `ConfigManager.writeProfile` puts above Coordinates'
/// "Custom Line".
const CUSTOM_LINE_HELP: [&str; 12] = [
    "# Customize your HUD info display string.",
    "# (& color formatting is allowed)",
    "# Optional uses:",
    "# %FPS% - Display current FPS.",
    "# %DIR% - Display current look direction.",
    "# %CPS% - Display CPS.",
    "# %COORDS% - Display coordinates.",
    "# %IP% - Current server IP.",
    "# %X% - Your X location.",
    "# %Y% - Your (foot) Y location.",
    "# %Z% - Your Z location.",
    "# %NL% - Break into a new line.",
];

/// Comment lines a profile has above a setting.
pub fn comments_before(module: &str, setting: &str) -> Option<&'static [&'static str]> {
    (module == COORDINATES && setting == "Custom Line").then_some(&CUSTOM_LINE_HELP[..])
}

/// How a profile line read for `setting` changes before it is stored
/// (`ConfigManager.readProfile`'s fix for ToggleSprint's old placeholder).
pub fn fix_read_string(module: &str, setting: &str, value: &str) -> String {
    if module == TOGGLE_SPRINT && setting == "Fly Boost String" {
        value.replace("%FPS%", "%BOOST%")
    } else {
        value.to_string()
    }
}

/// `HudUtil.getColorCode(String)`: the text without its `§` codes
/// (`(?i)§[0-9a-fklmnor]`), as wide as it draws.
pub fn strip_codes(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '§'
            && let Some(&n) = chars.peek()
            && "0123456789abcdefklmnor".contains(n.to_ascii_lowercase())
        {
            chars.next();
            continue;
        }
        out.push(c);
    }
    out
}

/// `Gui.drawOutline`: a frame `thickness` wide inside the corners, its
/// sides first.
pub fn draw_outline(
    l: &mut mc_render::DrawList,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    thickness: f32,
    color: u32,
) {
    l.rect(x1, y1 + thickness, x1 + thickness, y2 - thickness, color);
    l.rect(x2 - thickness, y1 + thickness, x2, y2 - thickness, color);
    l.rect(x1, y1, x2, y1 + thickness, color);
    l.rect(x1, y2 - thickness, x2, y2, color);
}

/// The Scoreboard and Player List mods' `stripColor`
/// (`(?i)§[0-689A-E]` → `§r`): every colour code but gray and white
/// becomes a reset, so the text takes the colour it is drawn in.
pub fn strip_color(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '§'
            && let Some(&n) = chars.peek()
            && "012345689abcde".contains(n.to_ascii_lowercase())
        {
            chars.next();
            out.push_str("§r");
            continue;
        }
        out.push(c);
    }
    out
}

/// `textures/gui/icons.png`: the ping bars.
pub const ICONS: &str = "minecraft/textures/gui/icons.png";

/// One `Gui`, `FontRenderer` or GL state call of the tab list and the
/// scoreboard, recorded so their layout can be checked without a GPU;
/// [`play`] draws them.
#[derive(Debug, Clone, PartialEq)]
pub enum DrawOp {
    /// `GL11.glEnable(GL_BLEND)` (true) or `glDisable(GL_BLEND)` (false).
    Blend(bool),
    /// `GL11.glEnable(GL_ALPHA_TEST)` (true) or `glDisable` (false).
    AlphaTest(bool),
    /// `Gui.drawRect`, which blends while it draws and leaves blending off.
    Rect {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        color: u32,
    },
    /// `FontRenderer.drawString(text, x, y, color, shadow)`, and
    /// `drawStringWithShadow` (with `shadow`).
    Text {
        text: String,
        x: f32,
        y: f32,
        color: u32,
        shadow: bool,
    },
    /// `drawTexturedModalRect` of `icons.png`, in white.
    Icon {
        x: f32,
        y: f32,
        u: f32,
        v: f32,
        w: f32,
        h: f32,
    },
    /// `RenderUtil.renderIcon(texture, x, y, w, h)`, in white; it too
    /// blends while it draws and leaves blending off.
    Image {
        texture: &'static str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    },
    /// `Gui.drawOutline`: four `drawRect`s.
    Outline {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        thickness: f32,
        color: u32,
    },
}

impl DrawOp {
    /// `Gui.drawRect` with Java's `int` colour.
    pub fn rect(x1: f32, y1: f32, x2: f32, y2: f32, color: i32) -> Self {
        DrawOp::Rect {
            x1,
            y1,
            x2,
            y2,
            color: color as u32,
        }
    }

    /// `drawString` with Java's `int` colour.
    pub fn text(text: impl Into<String>, x: f32, y: f32, color: i32, shadow: bool) -> Self {
        DrawOp::Text {
            text: text.into(),
            x,
            y,
            color: color as u32,
            shadow,
        }
    }

    /// Whether this call draws blended while blending is `on`:
    /// `drawRect`, `drawOutline` and `renderIcon` turn it on themselves.
    pub fn blends(&self, on: bool) -> bool {
        match self {
            DrawOp::Rect { .. } | DrawOp::Outline { .. } | DrawOp::Image { .. } => true,
            DrawOp::Blend(_) | DrawOp::AlphaTest(_) | DrawOp::Text { .. } | DrawOp::Icon { .. } => {
                on
            }
        }
    }

    /// Whether blending is on after this call, if it was `on` before:
    /// `drawRect`, `drawOutline` and `renderIcon` end with
    /// `glDisable(GL_BLEND)`.
    pub fn blend_after(&self, on: bool) -> bool {
        match self {
            &DrawOp::Blend(to) => to,
            DrawOp::Rect { .. } | DrawOp::Outline { .. } | DrawOp::Image { .. } => false,
            DrawOp::AlphaTest(_) | DrawOp::Text { .. } | DrawOp::Icon { .. } => on,
        }
    }
}

/// Draw `ops` in order with the vanilla font, blending where Java's GL
/// state does ([`DrawOp::blends`]), from blending on and the alpha test as
/// the caller left it. Both are left on after, as the rest of the port's
/// GUI expects.
pub fn play(ops: &[DrawOp], l: &mut mc_render::DrawList, ctx: &mut crate::gui::Ctx) {
    use mc_render::Blend;
    let fonts = ctx.fonts;
    let mut on = true;
    for op in ops {
        l.set_blend(if op.blends(on) {
            Blend::Alpha
        } else {
            Blend::Replace
        });
        match op {
            DrawOp::Blend(_) => {}
            &DrawOp::AlphaTest(on) => l.set_alpha_test(on),
            &DrawOp::Rect {
                x1,
                y1,
                x2,
                y2,
                color,
            } => l.rect(x1, y1, x2, y2, color),
            DrawOp::Text {
                text,
                x,
                y,
                color,
                shadow,
            } => {
                fonts.vanilla.draw_to(l, text, *x, *y, *color, *shadow);
            }
            &DrawOp::Icon { x, y, u, v, w, h } => {
                l.set_color(1.0, 1.0, 1.0, 1.0);
                l.bind(ctx.texture(ICONS));
                l.textured_modal(x, y, u, v, w, h);
            }
            &DrawOp::Image {
                texture,
                x,
                y,
                w,
                h,
            } => {
                l.set_color(1.0, 1.0, 1.0, 1.0);
                let tex = ctx.texture(texture);
                crate::gui::render_util::render_icon_rect(l, tex, x, y, w, h);
            }
            &DrawOp::Outline {
                x1,
                y1,
                x2,
                y2,
                thickness,
                color,
            } => draw_outline(l, x1, y1, x2, y2, thickness, color),
        }
        on = op.blend_after(on);
    }
    l.set_blend(Blend::Alpha);
    l.set_alpha_test(true);
}

/// The ported mods, built in `playerMods` order.
pub fn build() -> Vec<Module> {
    vec![
        coordinates::module(),
        minimap::module(),
        toggle_sprint::module(),
        potion_effects::module(),
        armor_status::module(),
        key_strokes::module(),
        scoreboard::module(),
        player_list::module(),
        chat::module(),
        boss_bar::module(),
        cooldowns::module(),
        notifications::module(),
        direction_hud::module(),
        environment_changer::module(),
        super::glint::module(),
        super::crosshair::module(),
        super::hit_color::module(),
        super::particles::module(),
        nametag::module(),
        nick_hider::module(),
        auto_text::module(),
        block_overlay::module(),
        super::pack_tweaks::module(),
        super::perspective::module(),
        cps::module(),
        fps::module(),
        memory_usage::module(),
        potion_counter::module(),
        combo_counter::module(),
        sprint_reset_counter::module(),
        reach_display::module(),
        server_address::module(),
        ping::module(),
        clock::module(),
        saturation::module(),
        pack_display::module(),
        super::motion_blur::module(),
        keymod::module(),
        hit_fix::module(),
        vignette::module(),
        time_changer::module(),
        minifeast::module(),
        hitbox::module(),
        color_saturation::module(),
        container_blur::module(),
    ]
}

thread_local! {
    /// `System.currentTimeMillis` as the last `TickEvent` read it, for the
    /// game code the mods hook into.
    static NOW_MS: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
}

/// Set the clock [`clock_ms`] answers with (each `TickEvent`).
pub fn set_clock(ms: i64) {
    NOW_MS.with(|c| c.set(ms));
}

/// `System.currentTimeMillis` for the hooks in the game code (the attack
/// and entity status handlers, ToggleSprint's key timing).
pub fn clock_ms() -> i64 {
    NOW_MS.with(|c| c.get())
}

/// The vanilla font from CheatBreaker's resources, for tests that measure
/// text (`None` when the Java tree is not next to the port).
#[cfg(test)]
pub(crate) fn test_font() -> Option<mc_render::VanillaFont> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../Tellinq-CB-1.7.10/src/main/resources/assets/minecraft");
    let img = image::open(root.join("textures/font/ascii.png"))
        .ok()?
        .to_rgba8();
    let sizes = std::fs::read(root.join("font/glyph_sizes.bin")).ok()?;
    Some(mc_render::VanillaFont::new(
        img.as_raw(),
        img.width(),
        img.height(),
        &sizes,
        false,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mods_are_built_in_java_order() {
        let names: Vec<&str> = build().iter().map(|m| m.name).collect();
        let order: Vec<&str> = JAVA_ORDER
            .iter()
            .copied()
            .filter(|n| names.contains(n))
            .collect();
        assert_eq!(names, order);
    }
}
