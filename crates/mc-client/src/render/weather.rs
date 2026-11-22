//! `EntityRenderer.renderRainSnow`: the sheets of rain and snow falling in
//! the columns around the player.
//!
//! Each column within 5 blocks (10 with fancy rain) where the biome has
//! precipitation gets one vertical quad, turned to face the player, from
//! the precipitation height (or `r` below the player) to `r` above the
//! player. Warm columns draw `rain.png` scrolling down fast; cold ones
//! (`getFloatTemperature < 0.15`) draw `snow.png` drifting slowly. The
//! CheatBreaker Environment Changer module's weather override is not
//! ported; this is the code path with the module off.

use super::{RenderCtx, blended};
use crate::entity::lightning::LightningBolt;
use crate::game::Game;
use glam::{DVec3, Vec3};
use mc_core::{JavaRandom, MathHelper};
use mc_render::tess::{AlphaTest, TessBlend, TessState};
use mc_render::{Tess, TextureId};
use mc_world::biome::biome_or_default;
use std::sync::OnceLock;

/// `EntityRenderer.locationRainPng`
pub const RAIN_TEXTURE: &str = "minecraft/textures/environment/rain.png";
/// `EntityRenderer.locationSnowPng`
pub const SNOW_TEXTURE: &str = "minecraft/textures/environment/snow.png";

/// `rainXCoords` / `rainYCoords`: for each column of the 32×32 grid centred
/// on the player, the unit vector across its sheet, perpendicular to the
/// direction to the player. The centre column divides by zero, as in
/// vanilla, and is never drawn.
fn rain_coords() -> &'static ([f32; 1024], [f32; 1024]) {
    static COORDS: OnceLock<([f32; 1024], [f32; 1024])> = OnceLock::new();
    COORDS.get_or_init(|| {
        let mut xs = [0.0; 1024];
        let mut zs = [0.0; 1024];
        for i in 0..32i32 {
            for j in 0..32i32 {
                let dx = (j - 16) as f32;
                let dz = (i - 16) as f32;
                let len = MathHelper::sqrt_float(dx * dx + dz * dz);
                xs[(i << 5 | j) as usize] = -dz / len;
                zs[(i << 5 | j) as usize] = dx / len;
            }
        }
        (xs, zs)
    })
}

/// The per-column hash the sheet's random seed and rain scroll offset
/// come from, in Java `int` arithmetic: `(x²·3121 + x·45238971,
/// z²·418711 + z·13761)`.
fn column_hash(x: i32, z: i32) -> (i32, i32) {
    (
        x.wrapping_mul(x)
            .wrapping_mul(3121)
            .wrapping_add(x.wrapping_mul(45_238_971)),
        z.wrapping_mul(z)
            .wrapping_mul(418_711)
            .wrapping_add(z.wrapping_mul(13761)),
    )
}

/// `EntityRenderer.renderRainSnow`, drawn after the particles with depth
/// writes off and before the translucent terrain.
pub fn render_rain_snow(
    t: &mut Tess,
    rc: &mut RenderCtx,
    game: &Game,
    origin: DVec3,
    partial: f32,
) {
    let strength = game.weather.rain();
    if strength <= 0.0 || game.rain_settings.off {
        return;
    }
    let (xs, zs) = rain_coords();
    let e = &game.entity.e;
    let bx = MathHelper::floor_double(e.pos_x);
    let by = MathHelper::floor_double(e.pos_y);
    let bz = MathHelper::floor_double(e.pos_z);
    let eye_block = MathHelper::floor_double(origin.y);
    let r: i32 = if game.rain_settings.fancy { 10 } else { 5 };
    let count = game.renderer_update_count;
    let ticks = count as f32 + partial;

    let saved = t.state;
    let lighting = t.lighting();
    let light = t.brightness();
    t.disable_lighting();
    t.state = TessState {
        alpha_test: AlphaTest::Default,
        depth_write: false,
        cull: false,
        ..blended(saved)
    };
    let rain = rc.texture(RAIN_TEXTURE).0;
    let snow = rc.texture(SNOW_TEXTURE).0;
    // EntityRenderer.random, reseeded for every column.
    let mut rand = JavaRandom::new(0);
    let rel = |x: f64, y: f64, z: f64| {
        Vec3::new(
            (x - origin.x) as f32,
            (y - origin.y) as f32,
            (z - origin.z) as f32,
        )
    };

    for z in bz - r..=bz + r {
        for x in bx - r..=bx + r {
            let i = ((z - bz + 16) * 32 + x - bx + 16) as usize;
            let (sx, sz) = (xs[i] * 0.5, zs[i] * 0.5);
            let biome = biome_or_default(game.world.biome_id(x, z));
            let forced = game.weather.forced.is_some() || game.weather.snow;
            if !forced && !biome.can_spawn_lightning_bolt() && !biome.enable_snow {
                continue;
            }
            let h = game.world.precipitation_height(x, z);
            let y0 = (by - r).max(h);
            let y1 = (by + r).max(h);
            if y0 == y1 {
                continue;
            }
            let light_y = h.max(eye_block);
            let (hx, hz) = column_hash(x, z);
            rand.set_seed((hx ^ hz) as i64);
            let dx = (x as f32 + 0.5) as f64 - e.pos_x;
            let dz = (z as f32 + 0.5) as f64 - e.pos_z;
            let d = MathHelper::sqrt_double(dx * dx + dz * dz) / r as f32;
            let (block, sky) = game.world.light_for_render(x, light_y, z);

            let (u, v0, v1, alpha, brightness);
            if !game.weather.snow && biome.temperature_at(x, y0, z) >= 0.15 {
                t.bind(rain);
                let scroll = (count.wrapping_add(hx).wrapping_add(hz) & 31) as f32;
                let off = (scroll + partial) / 32.0 * (3.0 + rand.next_float());
                u = [0.0, 1.0];
                v0 = y0 as f32 / 4.0 + off;
                v1 = y1 as f32 / 4.0 + off;
                alpha = ((1.0 - d * d) * 0.5 + 0.5) * strength;
                brightness = rc.light((block, sky));
            } else {
                t.bind(snow);
                let off = ((count & 511) as f32 + partial) / 512.0;
                let du = rand.next_float() + ticks * 0.01 * rand.next_gaussian() as f32;
                let dv = rand.next_float() + ticks * rand.next_gaussian() as f32 * 0.001;
                u = [du, 1.0 + du];
                v0 = y0 as f32 / 4.0 + off + dv;
                v1 = y1 as f32 / 4.0 + off + dv;
                alpha = ((1.0 - d * d) * 0.3 + 0.5) * strength;
                // (brightness × 3 + 0xF000F0) / 4: three quarters of the
                // way to full light, between lightmap texels.
                brightness = rc.light_lerp(block as f32 * 0.75 + 3.75, sky as f32 * 0.75 + 3.75);
            }
            if !sx.is_finite() || !sz.is_finite() {
                continue;
            }
            t.set_brightness(brightness);
            t.set_color(1.0, 1.0, 1.0, alpha);
            let (ax, az) = ((x as f32 - sx) as f64 + 0.5, (z as f32 - sz) as f64 + 0.5);
            let (bx_, bz_) = ((x as f32 + sx) as f64 + 0.5, (z as f32 + sz) as f64 + 0.5);
            t.quad(
                [
                    rel(ax, y0 as f64, az),
                    rel(bx_, y0 as f64, bz_),
                    rel(bx_, y1 as f64, bz_),
                    rel(ax, y1 as f64, az),
                ],
                [[u[0], v0], [u[1], v0], [u[1], v1], [u[0], v1]],
            );
        }
    }

    t.set_color(1.0, 1.0, 1.0, 1.0);
    t.set_brightness(light);
    t.set_lighting(lighting);
    t.state = saved;
}

/// `RenderLightningBolt.doRender`: a jagged column 128 blocks tall above
/// the strike, plus two shorter branches, each drawn as four nested square
/// tubes that add pale blue light onto the scene. `at` is the bolt
/// relative to the render origin.
pub fn render_lightning_bolt(
    t: &mut Tess,
    rc: &RenderCtx,
    game: &Game,
    bolt: &LightningBolt,
    at: DVec3,
) {
    let saved = t.state;
    let lighting = t.lighting();
    let light = t.brightness();
    t.disable_lighting();
    t.state = TessState {
        blend: TessBlend::Additive,
        ..saved
    };
    t.bind(TextureId::WHITE);
    // RenderManager.renderEntityStatic: the lightmap at the bolt.
    let [bx, by, bz] = bolt.pos;
    let (lx, ly, lz) = (
        MathHelper::floor_double(bx),
        MathHelper::floor_double(by + 1.8 * 0.66),
        MathHelper::floor_double(bz),
    );
    t.set_brightness(rc.light(game.world.light_for_render(lx, ly, lz)));
    t.set_color(0.45, 0.45, 0.5, 0.3);

    // The trunk's offsets, top (7) to bottom (0), each 16 blocks up.
    let mut xs = [0.0f64; 8];
    let mut zs = [0.0f64; 8];
    let (mut ox, mut oz) = (0.0f64, 0.0f64);
    let mut r = JavaRandom::new(bolt.bolt_vertex);
    for i in (0..8).rev() {
        xs[i] = ox;
        zs[i] = oz;
        ox += (r.next_int_bounded(11) - 5) as f64;
        oz += (r.next_int_bounded(11) - 5) as f64;
    }
    for layer in 0..4 {
        let mut r = JavaRandom::new(bolt.bolt_vertex);
        for branch in 0..3usize {
            let (top, bottom) = if branch == 0 {
                (7usize, 0usize)
            } else {
                (7 - branch, 5 - branch)
            };
            let mut dx = xs[top] - ox;
            let mut dz = zs[top] - oz;
            for seg in (bottom..=top).rev() {
                let (px, pz) = (dx, dz);
                let spread = if branch == 0 { 5 } else { 15 };
                dx += (r.next_int_bounded(spread * 2 + 1) - spread) as f64;
                dz += (r.next_int_bounded(spread * 2 + 1) - spread) as f64;
                let base = 0.1 + layer as f64 * 0.2;
                let (w_top, w_bottom) = if branch == 0 {
                    (
                        base * (seg as f64 * 0.1 + 1.0),
                        base * ((seg as f64 - 1.0) * 0.1 + 1.0),
                    )
                } else {
                    (base, base)
                };
                // The strip's corners go round the square: (−,−), (+,−),
                // (+,+), (−,+) and back.
                let corner = |k: usize, w: f64, ox: f64, oz: f64, y: f64| {
                    let mut cx = at.x + 0.5 - w;
                    let mut cz = at.z + 0.5 - w;
                    if k == 1 || k == 2 {
                        cx += w * 2.0;
                    }
                    if k == 2 || k == 3 {
                        cz += w * 2.0;
                    }
                    Vec3::new((cx + ox) as f32, (at.y + y) as f32, (cz + oz) as f32)
                };
                let y0 = (seg * 16) as f64;
                let y1 = ((seg + 1) * 16) as f64;
                for k in 0..4 {
                    t.quad(
                        [
                            corner(k, w_bottom, dx, dz, y0),
                            corner(k, w_top, px, pz, y1),
                            corner(k + 1, w_top, px, pz, y1),
                            corner(k + 1, w_bottom, dx, dz, y0),
                        ],
                        [[0.0, 0.0]; 4],
                    );
                }
            }
        }
    }
    t.set_color(1.0, 1.0, 1.0, 1.0);
    t.set_brightness(light);
    t.set_lighting(lighting);
    t.state = saved;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sheets_turn_to_face_the_player() {
        let (xs, zs) = rain_coords();
        // The column 3 east of the player: its sheet runs north–south.
        let i = 16 << 5 | (16 + 3);
        assert_eq!((xs[i], zs[i]), (-0.0, 1.0));
        // The player's own column is undefined, as in vanilla.
        assert!(xs[16 << 5 | 16].is_nan());
    }

    #[test]
    fn column_hash_wraps_like_java_ints() {
        // 100000² overflows an int.
        let (hx, _) = column_hash(100_000, 0);
        let expect = 100_000i32
            .wrapping_mul(100_000)
            .wrapping_mul(3121)
            .wrapping_add(100_000i32.wrapping_mul(45_238_971));
        assert_eq!(hx, expect);
        assert_eq!(column_hash(1, 1), (3121 + 45_238_971, 418_711 + 13761));
    }
}
