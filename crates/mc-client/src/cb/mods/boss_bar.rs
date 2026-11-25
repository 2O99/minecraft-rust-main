//! `ModuleBossBar` ("Boss bar"): `GuiIngame.renderBossHealth` as a mod
//! that can be moved, resized and recoloured.

use crate::cb::anchor::GuiAnchor;
use crate::cb::hud::Hud;
use crate::cb::module::{ModImpl, Module};
use crate::cb::setting::{Level, Setting, Settings};

pub const TEXTURE: &str = "Boss Bar Texture";
pub const SHOW_NAME: &str = "Show Boss Name";
pub const WIDTH: &str = "Boss Bar Width";
pub const HEIGHT: &str = "Boss Bar Height";
pub const NAME_COLOR: &str = "Boss Bar Color";
pub const TOP_COLOR: &str = "Top Boss Bar Color";
pub const BOTTOM_COLOR: &str = "Bottom Boss Bar Color";
pub const OUTLINE_COLOR: &str = "Outline Boss Bar Color";

const ICONS: &str = "minecraft/textures/gui/icons.png";

/// The bar's size in the mod's units: `(width, height)` and the height of
/// the whole mod (the name over the bar).
pub fn size(s: &Settings) -> (f32, f32, f32) {
    let w = s.int(WIDTH).clamp(50, 400) as f32;
    let h = s.int(HEIGHT).clamp(2, 20) as f32;
    let name = if s.bool(SHOW_NAME) { 10.0 } else { 0.0 };
    (w, h, name + h)
}

/// `(int)(healthScale * (width + 1))`: the filled part of the bar.
pub fn filled(scale: f32, width: f32) -> f32 {
    (scale.clamp(0.0, 1.0) * (width + 1.0)).floor().min(width)
}

/// The mod's behaviour (its state is all in the settings).
pub struct BossBar;

impl BossBar {
    fn render(m: &mut Module, hud: &mut Hud<'_, '_, '_>, name: &str, scale: f32) {
        let s = &m.settings;
        let (w, h, total) = size(s);
        let show_name = s.bool(SHOW_NAME);
        let texture = s.bool(TEXTURE);
        let (name_color, top, bottom, outline) = (
            s.color(NAME_COLOR) as u32,
            s.color(TOP_COLOR) as u32,
            s.color(BOTTOM_COLOR) as u32,
            s.color(OUTLINE_COLOR) as u32,
        );
        let master = hud.master_scale(m);
        hud.list.push();
        hud.list.set_color(1.0, 1.0, 1.0, 1.0);
        m.scale_and_translate(hud.list, hud.sw, hud.sh, master, w, total);
        let mut y = 0.0;
        if show_name {
            let font = &hud.ctx.fonts.vanilla;
            let x = w / 2.0 - (font.string_width(name) / 2) as f32;
            font.draw_with_shadow(hud.list, name, x, 0.0, name_color & 0xFF_FFFF);
            y = 10.0;
        }
        let len = filled(scale, w);
        if texture {
            let tex = hud.ctx.texture(ICONS);
            hud.list.bind(tex);
            hud.list.set_color(1.0, 1.0, 1.0, 1.0);
            // drawTexturedModalRect(x, y, 0, 74, 182, 5) twice, then the
            // filled part from v 79, stretched to the chosen size.
            let k = 1.0 / 256.0;
            let (u2, uf) = (182.0 * k, len / w * 182.0 * k);
            hud.list.textured(0.0, y, w, h, 0.0, 74.0 * k, u2, 79.0 * k);
            hud.list.textured(0.0, y, w, h, 0.0, 74.0 * k, u2, 79.0 * k);
            if len > 0.0 {
                hud.list
                    .textured(0.0, y, len, h, 0.0, 79.0 * k, uf, 84.0 * k);
            }
        } else {
            hud.list.rect(-1.0, y - 1.0, w + 1.0, y + h + 1.0, outline);
            hud.list.rect(0.0, y, w, y + h, bottom);
            if len > 0.0 {
                hud.list.rect(0.0, y, len, y + h, top);
            }
        }
        hud.list.set_color(1.0, 1.0, 1.0, 1.0);
        hud.list.pop();
        m.width = w;
        m.height = total;
    }
}

impl ModImpl for BossBar {
    /// The bar in the HUD editor: a full Wither bar where no boss shows.
    fn preview(&mut self, m: &mut Module, hud: &mut Hud<'_, '_, '_>) {
        if m.render_hud && hud.info.boss.is_none() {
            BossBar::render(m, hud, "Wither", 1.0);
        }
    }

    fn draw(&mut self, m: &mut Module, hud: &mut Hud<'_, '_, '_>) {
        if !m.render_hud || (m.hidden_from_hud && !hud.info.layout_editor_open) {
            return;
        }
        if let Some((name, scale)) = hud.info.boss.clone() {
            BossBar::render(m, hud, &name, scale);
        }
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// `new ModuleBossBar()`: on, at the top middle (where vanilla's is).
pub fn module() -> Module {
    let mut m = Module::new(super::BOSS_BAR);
    m.description = "Displays the current boss and health.";
    m.set_default_anchor(GuiAnchor::MiddleTop);
    m.set_default_translations(0.0, 2.0);
    m.set_default_state(true);
    m.not_render_hud = false;
    m.set_preview_icon("minecraft/client/icons/mods/bossbar.png", 32.0, 32.0);
    m.push(Setting::label("General Options").level(Level::Simple));
    m.push(
        Setting::new(SHOW_NAME, true)
            .desc("Show the boss's name over the bar.")
            .level(Level::Simple),
    );
    m.push(
        Setting::new(TEXTURE, true)
            .desc("Draw the bar with the resource pack's texture.")
            .level(Level::Simple),
    );
    m.push(
        Setting::new(WIDTH, 182)
            .range(50, 400)
            .desc("The width of the bar.")
            .level(Level::Medium),
    );
    m.push(
        Setting::new(HEIGHT, 5)
            .range(2, 20)
            .desc("The height of the bar.")
            .level(Level::Medium),
    );
    m.push(Setting::label("Color Options").level(Level::Medium));
    m.push(Setting::color(NAME_COLOR, -1).level(Level::Medium));
    m.push(
        Setting::color(TOP_COLOR, 0xFFDB_0CE3u32 as i32)
            .level(Level::Medium)
            .cond(|c| !c.own.bool(TEXTURE)),
    );
    m.push(
        Setting::color(BOTTOM_COLOR, 0xFF3E_0A43u32 as i32)
            .level(Level::Medium)
            .cond(|c| !c.own.bool(TEXTURE)),
    );
    m.push(
        Setting::color(OUTLINE_COLOR, 0xFF00_0000u32 as i32)
            .level(Level::Medium)
            .cond(|c| !c.own.bool(TEXTURE)),
    );
    m.imp = Some(Box::new(BossBar));
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_fills_like_vanilla() {
        assert_eq!(filled(1.0, 182.0), 182.0);
        assert_eq!(filled(0.5, 182.0), 91.0);
        assert_eq!(filled(0.0, 182.0), 0.0);
        let m = module();
        assert_eq!(size(&m.settings), (182.0, 5.0, 15.0));
        assert!(m.enabled);
    }
}
