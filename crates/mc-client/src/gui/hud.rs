//! `GuiIngame.renderGameOverlay`: the hotbar, crosshair, armor, health,
//! food, air and experience bars, the held item's name, and after the
//! chat the player list.
//!
//! CheatBreaker's `hotbarScale` setting defaults to "Default" with a 1×
//! multiplier, which leaves vanilla's layout unchanged; the scale is kept as
//! a parameter so the setting can drive it once it is ported.

use super::Ctx;
use super::chat::{ChatOptions, GuiNewChat};
use super::items::{display_name, render_item, render_overlay};
use crate::cb::hud::HudInfo;
use crate::cb::mods::{self, CHAT, DrawOp, PLAYER_LIST, chat as cb_chat, player_list};
use crate::player::PlayerState;
use crate::scoreboard::Scoreboard;
use mc_core::JavaRandom;
use mc_item::ItemStack;
use mc_item::potion;
use mc_render::{Blend, DrawList, VanillaFont};

const WIDGETS: &str = "minecraft/textures/gui/widgets.png";
const ICONS: &str = "minecraft/textures/gui/icons.png";
const VIGNETTE: &str = "minecraft/textures/misc/vignette.png";
const PUMPKIN_BLUR: &str = "minecraft/textures/misc/pumpkinblur.png";

/// What the overlay needs from the world besides the player.
#[derive(Debug, Clone, Copy, Default)]
pub struct HudWorld {
    pub hardcore: bool,
    /// `isInsideOfMaterial(Material.water)` at the eyes.
    pub eyes_in_water: bool,
    /// The client player's `hurtResistantTime`: the hearts flash while it
    /// is 10 or more.
    pub hurt_resistant_time: i32,
    /// `GuiNewChat.getChatOpen`: a `GuiChat` is the current screen.
    pub chat_open: bool,
    /// `Minecraft.isFancyGraphicsEnabled()`: the vignette is drawn.
    pub fancy_graphics: bool,
    /// `thePlayer.getBrightness(partial)`: the world's light brightness
    /// at the player, 0 to 1.
    pub brightness: f32,
    /// `GameSettings.thirdPersonView == 0`: a pumpkin worn shows its
    /// blur.
    pub first_person: bool,
}

/// `GuiIngame`'s state.
#[derive(Debug, Clone)]
pub struct GuiIngame {
    /// `updateCounter`
    pub update_counter: i32,
    /// `remainingHighlightTicks`
    pub highlight_ticks: i32,
    highlighting: Option<ItemStack>,
    rand: JavaRandom,
    /// The hotbar scale (`hotbarScaleModifier`).
    pub scale: f32,
    /// `persistantChatGUI`
    pub chat: GuiNewChat,
    /// `prevVignetteBrightness`: how dark the vignette is, easing 1% of
    /// the way to its target each frame.
    pub prev_vignette_brightness: f32,
}

impl Default for GuiIngame {
    fn default() -> Self {
        GuiIngame {
            update_counter: 0,
            highlight_ticks: 0,
            highlighting: None,
            rand: JavaRandom::new(0),
            scale: 1.0,
            chat: GuiNewChat::default(),
            prev_vignette_brightness: 1.0,
        }
    }
}

impl GuiIngame {
    /// `updateTick`
    pub fn tick(&mut self, player: &PlayerState) {
        self.update_counter += 1;
        let current = player.inventory.current_item();
        match current {
            None => self.highlight_ticks = 0,
            Some(c) => {
                let same = self.highlighting.as_ref().is_some_and(|h| {
                    c.item.id == h.item.id
                        && c.tags_equal(h)
                        && (c.item.is_damageable() || c.damage == h.damage)
                });
                if same {
                    if self.highlight_ticks > 0 {
                        self.highlight_ticks -= 1;
                    }
                } else {
                    self.highlight_ticks = 40;
                }
            }
        }
        self.highlighting = current.cloned();
    }

    /// `renderGameOverlay` for the parts this port draws. `partial` is
    /// the tick fraction (`renderPartialTicks`).
    pub fn draw(
        &mut self,
        l: &mut DrawList,
        ctx: &mut Ctx,
        player: &PlayerState,
        world: HudWorld,
        partial: f32,
    ) {
        let res = ctx.resolution();
        let (w, h) = (res.width as f32, res.height as f32);
        let s = self.scale;
        // CheatBreaker: Pack Tweaks' static vignette shows with fast
        // graphics too.
        let pt = ctx.cb.pack_tweaks();
        // The Vignette mod (600 Client's V17VignetteHooks): its own, at a
        // fixed strength, whatever the graphics.
        let forced = crate::cb::mods::vignette::forced(ctx.cb.module(crate::cb::mods::VIGNETTE));
        if let Some(intensity) = forced {
            if intensity > 0.0 {
                l.set_blend(Blend::Darken);
                l.set_color(intensity, intensity, intensity, 1.0);
                l.bind(ctx.texture(VIGNETTE));
                l.textured(0.0, 0.0, w, h, 0.0, 0.0, 1.0, 1.0);
                l.set_color(1.0, 1.0, 1.0, 1.0);
                l.set_blend(Blend::Alpha);
            }
        } else if pt.draws_vignette(world.fancy_graphics) {
            let darkness = pt.vignette_darkness(world.brightness);
            self.render_vignette(l, ctx, darkness, w, h);
        }
        l.set_color(1.0, 1.0, 1.0, 1.0);
        l.set_blend(Blend::Alpha);
        // renderPumpkinBlur: a pumpkin worn on the head, seen from inside.
        let pumpkin = player.inventory.armor[3]
            .as_ref()
            .is_some_and(|s| s.item.name == "pumpkin");
        // Pack Tweaks hides it or sets its opacity.
        if let Some(alpha) = pt.pumpkin_blur().filter(|_| world.first_person && pumpkin) {
            l.set_alpha_test(false);
            l.set_color(1.0, 1.0, 1.0, alpha);
            l.bind(ctx.texture(PUMPKIN_BLUR));
            l.textured(0.0, 0.0, w, h, 0.0, 0.0, 1.0, 1.0);
            l.set_color(1.0, 1.0, 1.0, 1.0);
            l.set_alpha_test(true);
        }

        // Hotbar and selection.
        let widgets = ctx.texture(WIDGETS);
        l.bind(widgets);
        l.push();
        l.scale(s, s, s);
        l.textured_modal(w / 2.0 / s - 91.0, h / s - 22.0, 0.0, 0.0, 182.0, 22.0);
        l.textured_modal(
            w / 2.0 / s - 91.0 - 1.0 + player.inventory.current as f32 * 20.0,
            h / s - 22.0 - 1.0,
            0.0,
            22.0,
            24.0,
            22.0,
        );
        l.pop();

        // Crosshair: CheatBreaker's Crosshair mod's, or vanilla's, which
        // inverts what is behind it.
        let icons = ctx.texture(ICONS);
        let custom = ctx.cb.module(mods::CROSSHAIR).filter(|m| m.enabled);
        if let Some(m) = custom {
            crate::cb::crosshair::draw(
                l,
                m,
                &ctx.cb.global,
                res.scale_factor as f32,
                icons,
                ((res.width / 2) as f32, (res.height / 2) as f32),
            );
            l.bind(icons);
        } else {
            l.bind(icons);
            l.set_blend(Blend::Crosshair);
            l.textured_modal(
                (res.width / 2) as f32 - 7.0,
                (res.height / 2) as f32 - 7.0,
                0.0,
                0.0,
                16.0,
                16.0,
            );
            l.set_blend(Blend::Alpha);
        }

        // shouldDrawHUD: survival and adventure.
        let survival = player.game_type.is_survival_like();
        if survival {
            l.push();
            self.draw_status(l, player, world, res.width as i32, res.height as i32, s);
            l.pop();
        }

        // Hotbar items.
        l.push();
        l.scale(s, s, s);
        for i in 0..9 {
            let x = (w / 2.0 / s) as i32 - 90 + i as i32 * 20 + 2;
            let y = (h / s) as i32 - 16 - 3;
            if let Some(stack) = &player.inventory.main[i] {
                self.render_slot(l, ctx, stack, x as f32, y as f32, partial);
            }
        }
        l.pop();

        // Experience bar and level.
        let left = (w / 2.0 / s) as i32 - 91;
        l.push();
        l.scale(s, s, s);
        if survival {
            l.bind(icons);
            l.set_color(1.0, 1.0, 1.0, 1.0);
            if player.xp_bar_cap() > 0 {
                let filled = (player.xp_progress * 183.0) as i32;
                let y = (h / s) as i32 - 32 + 3;
                l.textured_modal(left as f32, y as f32, 0.0, 64.0, 182.0, 5.0);
                if filled > 0 {
                    l.textured_modal(left as f32, y as f32, 0.0, 69.0, filled as f32, 5.0);
                }
            }
            if player.xp_level > 0 {
                let font = &ctx.fonts.vanilla;
                let text = player.xp_level.to_string();
                let x = (((w / s) as i32 - font.string_width(&text)) / 2) as f32;
                let y = ((h / s) as i32 - 31 - 4) as f32;
                for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                    font.draw(l, &text, x + dx, y + dy, 0);
                }
                font.draw(l, &text, x, y, 0x80FF20);
            }
        }
        l.pop();

        // The held item's name, fading out (`heldItemTooltips`).
        if ctx.settings.held_item_tooltips
            && self.highlight_ticks > 0
            && let Some(stack) = &self.highlighting
        {
            let name = display_name(ctx, stack);
            let font = &ctx.fonts.vanilla;
            l.push();
            l.scale(s, s, s);
            let x = ((w / s) as i32 - font.string_width(&name)) / 2;
            let mut y = (h / s) as i32 - 59;
            if !survival {
                y += 14;
            }
            let alpha = ((self.highlight_ticks as f32 * 256.0 / 10.0) as i32).min(255);
            if alpha > 0 {
                let color = 0xFFFFFFu32.wrapping_add((alpha as u32) << 24);
                font.draw_with_shadow(l, &name, x as f32, y as f32, color);
            }
            l.pop();
        }

        // CheatBreaker: the chat hidden from the HUD ("Temp Toggle HUD
        // Keybind") says so while it is open.
        if world.chat_open && ctx.cb.module(CHAT).is_some_and(|m| m.hidden_from_hud) {
            let y = (res.height as i32 - 24) as f32;
            ctx.fonts
                .vanilla
                .draw_with_shadow(l, "Chat is hidden", 4.0, y, 0xFF77_7777);
        }
    }

    /// `renderVignette`: `vignette.png` over the screen darkens what is
    /// under it (`GL_ZERO, GL_ONE_MINUS_SRC_COLOR`) by `darkness` (vanilla's
    /// `1 − brightness`, or Pack Tweaks'), eased 1% of the way each frame
    /// from the last frame's. One textured quad: no cost beyond vanilla's.
    fn render_vignette(&mut self, l: &mut DrawList, ctx: &mut Ctx, darkness: f32, w: f32, h: f32) {
        self.prev_vignette_brightness = ease_vignette(self.prev_vignette_brightness, darkness);
        let v = self.prev_vignette_brightness;
        l.set_blend(Blend::Darken);
        l.set_color(v, v, v, 1.0);
        l.bind(ctx.texture(VIGNETTE));
        l.textured(0.0, 0.0, w, h, 0.0, 0.0, 1.0, 1.0);
        l.set_color(1.0, 1.0, 1.0, 1.0);
        l.set_blend(Blend::Alpha);
    }

    /// The rest of `renderGameOverlay`, after CheatBreaker's
    /// `GuiDrawEvent`: the chat, its bottom line 48 units above the bottom
    /// edge. While the Chat mod is on it draws the chat
    /// (`drawCustomChat`), on the HUD itself (`onGuiDraw`), else here.
    pub fn draw_chat(&mut self, l: &mut DrawList, ctx: &mut Ctx, world: HudWorld) {
        let res = ctx.resolution();
        let o = ChatOptions::new(&*ctx.settings, &*ctx.cb);
        let chat_mod = o.chat_mod.filter(|m| m.enabled);
        if chat_mod.is_some_and(|m| m.render_hud) {
            return;
        }
        l.set_color(1.0, 1.0, 1.0, 1.0);
        l.set_blend(Blend::Alpha);
        l.push();
        l.translate(0.0, (res.height as i32 - 48) as f32, 0.0);
        let font = &ctx.fonts.vanilla;
        match chat_mod {
            Some(m) => self.chat.draw_custom(
                l,
                font,
                &o,
                self.update_counter,
                m.settings.bool(cb_chat::SMOOTH_CHAT),
                world.chat_open,
                // Off the HUD, the editor shows it as anywhere else.
                false,
                ctx.now,
                &ctx.session.username,
            ),
            None => self
                .chat
                .draw(l, font, &o, self.update_counter, world.chat_open),
        }
        l.pop();
        l.set_color(1.0, 1.0, 1.0, 1.0);
    }

    /// The end of `renderGameOverlay`, after the chat: the player list
    /// while the "List Players" key is held on a server, or with another
    /// player or a list objective. While CheatBreaker's Player List mod
    /// is on and drawn, the mod draws it instead; while it is on but
    /// hidden ("Toggle HUD Keybind"), it draws here in the vanilla spot
    /// (`playerListMod.render(x − 1, 9)`).
    pub fn draw_player_list(
        &mut self,
        l: &mut DrawList,
        ctx: &mut Ctx,
        info: &HudInfo,
        scoreboard: &mut Scoreboard,
    ) {
        let list_objective = scoreboard.display_slot(0);
        let (enabled, render_hud) = ctx
            .cb
            .module(PLAYER_LIST)
            .map_or((false, false), |m| (m.enabled, m.render_hud));
        if (!render_hud || !enabled) && info.shows_player_list(list_objective.is_some()) {
            let width = ctx.resolution().width as i32;
            let layout = TabLayout::of(info.max_players);
            let left = (width - layout.columns * layout.column_width) / 2;
            let fonts = ctx.fonts;
            let ops = match ctx.cb.module_mut(PLAYER_LIST).filter(|_| enabled) {
                Some(m) => {
                    let username = &ctx.session.username;
                    let (ops, (w, h)) = player_list::render_ops(
                        &m.settings,
                        &fonts.vanilla,
                        info,
                        username,
                        scoreboard,
                        left - 1,
                        9,
                    );
                    m.set_dimensions(w, h);
                    ops
                }
                None => player_list_ops(&fonts.vanilla, info, scoreboard, width),
            };
            l.set_color(1.0, 1.0, 1.0, 1.0);
            l.set_blend(Blend::Alpha);
            // Left off for the chat (`glDisable(GL_ALPHA_TEST)` before it):
            // the box, and the first slot's row, are not alpha-tested.
            l.set_alpha_test(false);
            mods::play(&ops, l, ctx);
        }
        l.set_color(1.0, 1.0, 1.0, 1.0);
    }

    /// `renderInventorySlot`: the pick-up bob, the item and its overlay.
    fn render_slot(
        &self,
        l: &mut DrawList,
        ctx: &mut Ctx,
        stack: &ItemStack,
        x: f32,
        y: f32,
        partial: f32,
    ) {
        let bob = stack.animations_to_go as f32 - partial;
        if bob > 0.0 {
            l.push();
            let k = 1.0 + bob / 5.0;
            l.translate(x + 8.0, y + 12.0, 0.0);
            l.scale(1.0 / k, (k + 1.0) / 2.0, 1.0);
            l.translate(-(x + 8.0), -(y + 12.0), 0.0);
        }
        render_item(l, ctx, stack, x, y);
        if bob > 0.0 {
            l.pop();
        }
        render_overlay(l, ctx, stack, x, y);
    }

    /// `func_110327_a`: armor, health, food and air, with the poison,
    /// wither, hunger and regeneration looks. Mounts are not simulated yet.
    ///
    /// While the client player's `hurtResistantTime` is 10 or more, the
    /// heart outlines flash every three ticks. The "lost hearts" vanilla
    /// draws over them come from `prevHealth`, which only
    /// `EntityLivingBase.attackEntityFrom` sets — a method the client's
    /// `EntityClientPlayerMP` overrides to do nothing — so they never show.
    fn draw_status(
        &mut self,
        l: &mut DrawList,
        p: &PlayerState,
        world: HudWorld,
        sw: i32,
        sh: i32,
        scale: f32,
    ) {
        l.scale(scale, scale, scale);
        let t = |l: &mut DrawList, x: i32, y: i32, u: i32, v: i32| {
            l.textured_modal(x as f32, y as f32, u as f32, v as f32, 9.0, 9.0);
        };
        let health = p.health.ceil() as i32;
        self.rand = JavaRandom::new(self.update_counter as i64 * 312871);
        let food = p.food.level;
        let left = (sw as f32 / 2.0 / scale) as i32 - 91;
        let right = (sw as f32 / 2.0 / scale) as i32 + 91;
        let top = (sh as f32 / scale) as i32 - 39;
        let max = p.max_health();
        let absorption = p.absorption;
        let rows = ((max + absorption) / 2.0 / 10.0).ceil() as i32;
        let row_step = (10 - (rows - 2)).max(3);
        let armor_y = top - (rows - 1) * row_step - 10;
        let armor = p.inventory.total_armor_value();
        // The heart that regeneration lifts by two pixels this tick.
        let regen_heart = if p.is_potion_active(potion::REGENERATION) {
            self.update_counter % (max + 5.0).ceil() as i32
        } else {
            -1
        };

        for i in 0..10 {
            if armor > 0 {
                let x = left + i * 8;
                if i * 2 + 1 < armor {
                    t(l, x, armor_y, 34, 9);
                }
                if i * 2 + 1 == armor {
                    t(l, x, armor_y, 25, 9);
                }
                if i * 2 + 1 > armor {
                    t(l, x, armor_y, 16, 9);
                }
            }
        }

        let hardcore = if world.hardcore { 5 } else { 0 };
        let hurt = world.hurt_resistant_time;
        let flash = hurt >= 10 && hurt / 3 % 2 == 1;
        let mut absorb = absorption;
        let mut i = ((max + absorption) / 2.0).ceil() as i32 - 1;
        while i >= 0 {
            let u = if p.is_potion_active(potion::POISON) {
                16 + 36
            } else if p.is_potion_active(potion::WITHER) {
                16 + 72
            } else {
                16
            };
            let row = ((i + 1) as f32 / 10.0).ceil() as i32 - 1;
            let x = left + i % 10 * 8;
            let mut y = top - row * row_step;
            if health <= 4 {
                y += self.rand.next_int_bounded(2);
            }
            if i == regen_heart {
                y -= 2;
            }
            t(l, x, y, 16 + if flash { 9 } else { 0 }, 9 * hardcore);
            if absorb > 0.0 {
                if absorb == absorption && absorption % 2.0 == 1.0 {
                    t(l, x, y, u + 153, 9 * hardcore);
                } else {
                    t(l, x, y, u + 144, 9 * hardcore);
                }
                absorb -= 2.0;
            } else {
                if i * 2 + 1 < health {
                    t(l, x, y, u + 36, 9 * hardcore);
                }
                if i * 2 + 1 == health {
                    t(l, x, y, u + 45, 9 * hardcore);
                }
            }
            i -= 1;
        }

        let hunger = p.is_potion_active(potion::HUNGER);
        for i in 0..10 {
            let mut y = top;
            let (u, background) = if hunger { (16 + 36, 13) } else { (16, 0) };
            if p.food.saturation <= 0.0 && self.update_counter % (food * 3 + 1) == 0 {
                y = top + (self.rand.next_int_bounded(3) - 1);
            }
            let x = right - i * 8 - 9;
            t(l, x, y, 16 + background * 9, 27);
            if i * 2 + 1 < food {
                t(l, x, y, u + 36, 27);
            }
            if i * 2 + 1 == food {
                t(l, x, y, u + 45, 27);
            }
        }

        if world.eyes_in_water {
            let air = p.air as f64;
            let full = ((air - 2.0) * 10.0 / 300.0).ceil() as i32;
            let popping = (air * 10.0 / 300.0).ceil() as i32 - full;
            for i in 0..full + popping {
                let u = if i < full { 16 } else { 25 };
                t(l, right - i * 8 - 9, armor_y, u, 18);
            }
        }
    }
}

/// `renderVignette`'s darkness for this frame: 1% of the way from the last
/// frame's to `target` (already kept to its range,
/// [`PackTweaks::vignette_darkness`](crate::cb::pack_tweaks::PackTweaks::vignette_darkness)).
pub fn ease_vignette(prev: f32, target: f32) -> f32 {
    (prev as f64 + (target - prev) as f64 * 0.01) as f32
}

/// How the player list lays out `currentServerMaxPlayers` slots: rows
/// of 20 at most, as many columns as that takes, each 300 / columns
/// wide but no wider than 150.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabLayout {
    pub columns: i32,
    pub rows: i32,
    pub column_width: i32,
}

impl TabLayout {
    /// `for (cols = 1; rows > 20; rows = (max + cols − 1) / cols) ++cols;`
    pub fn of(max_players: i32) -> Self {
        let mut columns = 1;
        let mut rows = max_players;
        while rows > 20 {
            columns += 1;
            rows = (max_players + columns - 1) / columns;
        }
        TabLayout {
            columns,
            rows,
            column_width: (300 / columns).min(150),
        }
    }
}

/// Vanilla's player list, centred on a screen `screen_width` wide from
/// y = 10: a translucent black box and a faint row per slot, each
/// player's name in their team's colours, their list-objective score
/// (yellow, when it fits) and their ping bars. Like `func_96529_a`, the
/// score lookup gives each listed player a list-objective score (0) if
/// they had none. The Nick Hider is not ported: no name is replaced.
pub fn player_list_ops(
    font: &VanillaFont,
    info: &HudInfo,
    board: &mut Scoreboard,
    screen_width: i32,
) -> Vec<DrawOp> {
    let list_objective = board.display_slot(0);
    let max = info.max_players;
    let TabLayout {
        columns,
        rows,
        column_width,
    } = TabLayout::of(max);
    let left = (screen_width - columns * column_width) / 2;
    let top = 10;
    let mut ops = vec![DrawOp::rect(
        (left - 1) as f32,
        (top - 1) as f32,
        (left + column_width * columns) as f32,
        (top + 9 * rows) as f32,
        i32::MIN,
    )];
    for i in 0..max {
        let x = left + i % columns * column_width;
        let y = top + i / columns * 9;
        ops.push(DrawOp::rect(
            x as f32,
            y as f32,
            (x + column_width - 1) as f32,
            (y + 8) as f32,
            553648127,
        ));
        ops.push(DrawOp::AlphaTest(true));
        let Some((name, rt)) = info.player_info.get(i as usize) else {
            continue;
        };
        let shown = board.format_player_name(name);
        ops.push(DrawOp::text(
            shown.clone(),
            x as f32,
            y as f32,
            0xFFFFFF,
            true,
        ));
        if let Some(objective) = list_objective {
            let start = x + font.string_width(&shown) + 5;
            let end = x + column_width - 12 - 5;
            if end - start > 5 {
                let points = *board.score_mut(name, Some(objective));
                let text = format!("§e{points}");
                let tx = (end - font.string_width(&text)) as f32;
                ops.push(DrawOp::text(text, tx, y as f32, 0xFFFFFF, true));
            }
        }
        let rt = i32::from(*rt);
        let bars = match rt {
            rt if rt < 0 => 5,
            rt if rt < 150 => 0,
            rt if rt < 300 => 1,
            rt if rt < 600 => 2,
            rt if rt < 1000 => 3,
            _ => 4,
        };
        if rt != -1 && rt != 0 {
            ops.push(DrawOp::Icon {
                x: (x + column_width - 12) as f32,
                y: y as f32,
                u: 0.0,
                v: (176 + bars * 8) as f32,
                w: 10.0,
                h: 8.0,
            });
        }
    }
    ops
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::GameType;
    use mc_item::item_by_name;

    #[test]
    fn the_vignette_eases_towards_the_dark() {
        // In full light (no darkness) it fades from vanilla's starting 1,
        // 1% a frame.
        assert!((ease_vignette(1.0, 0.0) - 0.99).abs() < 1e-6);
        // In the dark it deepens towards 1 over a few hundred frames.
        let mut v = 0.0;
        for _ in 0..100 {
            v = ease_vignette(v, 1.0);
        }
        assert!((v - (1.0 - 0.99f32.powi(100))).abs() < 1e-3);
        for _ in 0..900 {
            v = ease_vignette(v, 1.0);
        }
        assert!(v > 0.99);
    }

    #[test]
    fn the_highlight_restarts_when_the_held_item_changes() {
        let mut p = PlayerState::new(GameType::Survival);
        let mut g = GuiIngame::default();
        g.tick(&p);
        assert_eq!(g.highlight_ticks, 0);
        p.inventory.main[0] = Some(ItemStack::new(item_by_name("stone").unwrap(), 3, 0));
        g.tick(&p);
        assert_eq!(g.highlight_ticks, 40);
        g.tick(&p);
        assert_eq!(g.highlight_ticks, 39, "same item counts down");
        p.inventory.main[0].as_mut().unwrap().size = 9;
        g.tick(&p);
        assert_eq!(g.highlight_ticks, 38, "the stack size doesn't matter");
        p.inventory.current = 1;
        g.tick(&p);
        assert_eq!(g.highlight_ticks, 0);
    }

    #[test]
    fn the_player_list_grid_follows_the_max_players() {
        // (max players) → (columns, rows, column width), as GuiIngame's
        // loop and 300 / columns capped at 150 give them.
        let cases = [
            (0, (1, 0, 150)),
            (1, (1, 1, 150)),
            (8, (1, 8, 150)),
            (20, (1, 20, 150)),
            (21, (2, 11, 150)),
            (40, (2, 20, 150)),
            (41, (3, 14, 100)),
            (60, (3, 20, 100)),
            (61, (4, 16, 75)),
            (80, (4, 20, 75)),
            (81, (5, 17, 60)),
            (100, (5, 20, 60)),
            (101, (6, 17, 50)),
            (255, (13, 20, 23)),
        ];
        for (max, (columns, rows, column_width)) in cases {
            assert_eq!(
                TabLayout::of(max),
                TabLayout {
                    columns,
                    rows,
                    column_width
                },
                "{max}"
            );
        }
    }

    fn tab(players: &[(&str, i16)], max_players: i32) -> HudInfo {
        HudInfo {
            player_info: players.iter().map(|&(n, p)| (n.to_string(), p)).collect(),
            max_players,
            ..Default::default()
        }
    }

    #[test]
    fn the_vanilla_player_list() {
        let Some(font) = crate::cb::mods::test_font() else {
            return;
        };
        let mut board = Scoreboard::default();
        board
            .handle_team("red", 0, "Red", "§c", "", 3, &["Notch".into()])
            .unwrap();
        // 25 slots on a 427-wide screen: two columns of 13, centred.
        let info = tab(&[("Notch", 120), ("jeb_", 450), ("Steve", -3)], 25);
        let ops = player_list_ops(&font, &info, &mut board, 427);
        let left = (427 - 300) / 2;
        assert_eq!(left, 63);
        assert_eq!(
            ops[0],
            DrawOp::rect(62.0, 9.0, 363.0, 127.0, 0x80000000u32 as i32)
        );
        // Slot 0 at the top left, slot 1 to its right, slot 2 below; the
        // alpha test turned on after each slot's rect.
        assert_eq!(ops[1], DrawOp::rect(63.0, 10.0, 212.0, 18.0, 0x20FFFFFF));
        assert_eq!(ops[2], DrawOp::AlphaTest(true));
        assert_eq!(ops[3], DrawOp::text("§cNotch", 63.0, 10.0, 0xFFFFFF, true));
        assert_eq!(
            ops[4],
            DrawOp::Icon {
                x: 201.0,
                y: 10.0,
                u: 0.0,
                v: 176.0,
                w: 10.0,
                h: 8.0
            }
        );
        assert_eq!(ops[5], DrawOp::rect(213.0, 10.0, 362.0, 18.0, 0x20FFFFFF));
        assert_eq!(ops[7], DrawOp::text("jeb_", 213.0, 10.0, 0xFFFFFF, true));
        assert!(matches!(
            ops[8],
            DrawOp::Icon {
                x: 351.0,
                v: 192.0,
                ..
            }
        ));
        assert_eq!(ops[9], DrawOp::rect(63.0, 19.0, 212.0, 27.0, 0x20FFFFFF));
        // A negative ping shows the cross.
        assert!(matches!(
            ops[12],
            DrawOp::Icon {
                y: 19.0,
                v: 216.0,
                ..
            }
        ));
        // The other 22 slots are empty rows.
        assert_eq!(ops.len(), 1 + 25 * 2 + 3 + 3);
        assert!(matches!(
            ops[ops.len() - 2],
            DrawOp::Rect { x1, y1, .. } if x1 == 63.0 && y1 == 118.0
        ));
        assert_eq!(ops.last(), Some(&DrawOp::AlphaTest(true)));
    }

    #[test]
    fn vanilla_ping_bars() {
        let Some(font) = crate::cb::mods::test_font() else {
            return;
        };
        let mut board = Scoreboard::default();
        let pings = [-2, -1, 0, 1, 149, 150, 300, 600, 999, 1000, 32767];
        let names: Vec<String> = (0..pings.len()).map(|i| format!("P{i}")).collect();
        let players: Vec<(&str, i16)> = names
            .iter()
            .zip(pings)
            .map(|(n, p)| (n.as_str(), p))
            .collect();
        let ops = player_list_ops(&font, &tab(&players, 20), &mut board, 427);
        let v: Vec<f32> = ops
            .iter()
            .filter_map(|o| match o {
                DrawOp::Icon { v, .. } => Some(*v),
                _ => None,
            })
            .collect();
        // Below 0 the cross (vanilla's threshold, where the mod's is −1);
        // −1 and 0 draw nothing.
        assert_eq!(
            v,
            [
                216.0, 176.0, 176.0, 184.0, 192.0, 200.0, 200.0, 208.0, 208.0
            ]
        );
    }

    #[test]
    fn vanilla_list_objective_scores() {
        let Some(font) = crate::cb::mods::test_font() else {
            return;
        };
        let mut board = Scoreboard::default();
        board.handle_objective("hp", "Health", 0).unwrap();
        board.handle_display(0, "hp").unwrap();
        board.handle_score("Notch", 0, "hp", 20);
        let info = tab(&[("Notch", 1), ("jeb_", 1)], 20);
        let ops = player_list_ops(&font, &info, &mut board, 427);
        let end = 138 + 150 - 17;
        let score = |t: &str, y: f32| {
            DrawOp::text(t, (end - font.string_width(t)) as f32, y, 0xFFFFFF, true)
        };
        assert!(ops.contains(&score("§e20", 10.0)));
        assert!(ops.contains(&score("§e0", 19.0)));
        // Looking it up gave jeb_ a score of 0, which the sidebar would
        // now list too.
        let hp = board.get_objective("hp").unwrap();
        assert_eq!(
            board.sorted_scores(hp),
            [("jeb_".to_string(), 0), ("Notch".to_string(), 20)]
        );
        // Five columns 60 wide: the score needs more than 5 units between
        // the name + 5 and the ping's 17. "Dinnerbone" leaves none, so it
        // gets no score, not even a 0 one; "jeb_" leaves room.
        let info = tab(&[("Dinnerbone", 1), ("jeb_", 1)], 100);
        assert!(60 - 17 - (font.string_width("Dinnerbone") + 5) <= 5);
        assert!(60 - 17 - (font.string_width("jeb_") + 5) > 5);
        let ops = player_list_ops(&font, &info, &mut board, 427);
        let scores: Vec<&str> = ops
            .iter()
            .filter_map(|o| match o {
                DrawOp::Text { text, .. } if text.starts_with("§e") => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(scores, ["§e0"]);
        assert_eq!(board.score("Dinnerbone", hp), None);
    }
}
