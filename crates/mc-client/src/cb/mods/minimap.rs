//! "Zans Minimap": the land around the player seen from above, with the
//! other players on it, in a square or a circle that can turn with the
//! view.
//!
//! The game draws the map image ([`render_map`]) from the loaded chunks
//! every few frames; the mod uploads it and draws it on the HUD.

use crate::cb::anchor::GuiAnchor;
use crate::cb::hud::Hud;
use crate::cb::module::{ModImpl, Module};
use crate::cb::setting::{Level, Setting, Settings};
use crate::world_view::ClientWorld;
use mc_render::TextureId;
use std::sync::Arc;

pub const SIZE: &str = "Map Size";
pub const ZOOM: &str = "Zoom";
pub const ROUND: &str = "Round Map";
pub const ROTATE: &str = "Rotate Map";
pub const COORDS: &str = "Show Coordinates";
pub const PLAYERS: &str = "Show Players";
pub const NAMES: &str = "Show Player Names";
pub const NORTH: &str = "Show North";
pub const BORDER_COLOR: &str = "Border Color";
pub const ZOOMS: [&str; 4] = ["Close", "Normal", "Far", "Very Far"];

/// How many blocks the map shows from its centre to its edge.
pub fn view_radius(zoom: &str) -> i32 {
    match zoom {
        "Close" => 32,
        "Far" => 96,
        "Very Far" => 128,
        _ => 64,
    }
}

/// The image's half-width: the view radius, or enough for the corners of
/// a turned square (`√2`).
pub fn image_radius(s: &Settings) -> i32 {
    let r = view_radius(s.str(ZOOM));
    if s.bool(ROTATE) { r * 3 / 2 } else { r }
}

/// One drawn map: `size × size` RGBA pixels, one per block, centred on
/// the block `center`.
#[derive(Debug, Clone, PartialEq)]
pub struct MapImage {
    pub center: (i32, i32),
    pub radius: i32,
    pub rgba: Vec<u8>,
    /// Changes with each new image (for the upload).
    pub generation: u64,
}

impl MapImage {
    pub fn size(&self) -> u32 {
        (self.radius * 2 + 1) as u32
    }
}

/// `MapColor` of a material (1.7.10's `Material.materialMapColor`), `None`
/// for those the map sees through.
pub fn material_color(material: &str) -> Option<u32> {
    Some(match material {
        "grass" => 0x7FB238,
        "ground" => 0x976D4D,
        "wood" => 0x8F7748,
        "rock" | "piston" => 0x707070,
        "iron" | "anvil" => 0xA7A7A7,
        "water" => 0x4040FF,
        "lava" | "tnt" => 0xFF0000,
        "leaves" | "plants" | "vine" | "coral" | "field_151570_A" | "field_151572_C"
        | "dragonEgg" => 0x007C00,
        "sponge" | "cloth" | "carpet" | "field_151569_G" => 0xC7C7C7,
        "sand" => 0xF7E9A3,
        "ice" | "field_151598_x" => 0xA0A0FF,
        "field_151597_y" | "craftedSnow" => 0xFFFFFF,
        "field_151571_B" => 0xA4A8B8,
        _ => return None,
    })
}

/// The colour a block shows on the map, `None` to look under it.
fn block_color(id: u16) -> Option<u32> {
    if id == 0 {
        return None;
    }
    let b = mc_world::block::block_by_id(id)?;
    material_color(b.material.name)
}

/// `color` at one of the map's brightness levels (180, 220 or 255 / 255).
fn shade(color: u32, level: u32) -> [u8; 4] {
    let f = [180, 220, 255, 135][level.min(3) as usize];
    let c = |s: u32| (((color >> s) & 255) * f / 255) as u8;
    [c(16), c(8), c(0), 255]
}

/// The map around `(cx, cz)`, `radius` blocks each way: each column's top
/// visible block, lighter where the land rises to the north, darker
/// where it falls; water darker the deeper it is. Unloaded columns are
/// transparent.
pub fn render_map(world: &ClientWorld, cx: i32, cz: i32, radius: i32, generation: u64) -> MapImage {
    let size = (radius * 2 + 1) as usize;
    let mut rgba = vec![0u8; size * size * 4];
    // The height of the column to the north of each in the row above.
    let mut north: Vec<Option<i32>> = vec![None; size];
    for row in 0..=size {
        // Row 0 only finds the heights north of the first drawn row.
        let z = cz - radius + row as i32 - 1;
        for col in 0..size {
            let x = cx - radius + col as i32;
            let top = world.height_value(x, z);
            if top <= 0 {
                north[col] = None;
                continue;
            }
            let mut y = top - 1;
            let mut color = None;
            while y > 0 {
                if let Some(c) = block_color(world.block(x, y, z)) {
                    color = Some(c);
                    break;
                }
                y -= 1;
            }
            let Some(color) = color else {
                north[col] = None;
                continue;
            };
            let level = if color == 0x4040FF {
                // Water: deeper is darker.
                let mut depth = 0;
                let mut d = y - 1;
                while d > 0 && depth < 12 && matches!(world.block(x, d, z), 8 | 9) {
                    depth += 1;
                    d -= 1;
                }
                match depth {
                    0..=2 => 2,
                    3..=6 => 1,
                    _ => 0,
                }
            } else {
                match north[col] {
                    Some(n) if y > n => 2,
                    Some(n) if y < n => 0,
                    _ => 1,
                }
            };
            north[col] = Some(y);
            if row > 0 {
                let i = ((row - 1) * size + col) * 4;
                rgba[i..i + 4].copy_from_slice(&shade(color, level));
            }
        }
    }
    MapImage {
        center: (cx, cz),
        radius,
        rgba,
        generation,
    }
}

/// The mod's state: the texture of the last image uploaded.
#[derive(Default)]
pub struct Minimap {
    uploaded: Option<u64>,
}

const TEXTURE: &str = "cheatbreaker/minimap";

/// A point turned by `angle` radians around the origin.
fn turn(p: [f32; 2], angle: f32) -> [f32; 2] {
    let (s, c) = angle.sin_cos();
    [p[0] * c - p[1] * s, p[0] * s + p[1] * c]
}

impl Minimap {
    fn render(&mut self, m: &mut Module, hud: &mut Hud<'_, '_, '_>, preview: bool) {
        let s = &m.settings;
        let size = s.int(SIZE).clamp(48, 200) as f32;
        let round = s.bool(ROUND);
        let rotate = s.bool(ROTATE);
        let coords = s.bool(COORDS);
        let border = s.color(BORDER_COLOR) as u32;
        let text_h = if coords { 12.0 } else { 0.0 };
        let total_h = size + text_h;
        let view_r = view_radius(s.str(ZOOM)) as f32;
        let info = hud.info;
        let image = info.minimap.clone();
        let tex = match &image {
            Some(img)
                if self.uploaded != Some(img.generation)
                    || hud.ctx.textures.dynamic(TEXTURE).is_none() =>
            {
                hud.ctx.textures.set_dynamic(
                    &mut hud.ctx.gpu,
                    TEXTURE,
                    img.size(),
                    img.size(),
                    &img.rgba,
                );
                self.uploaded = Some(img.generation);
                hud.ctx.textures.dynamic(TEXTURE)
            }
            Some(_) => hud.ctx.textures.dynamic(TEXTURE),
            None => None,
        };
        let master = hud.master_scale(m);
        hud.list.push();
        hud.list.set_color(1.0, 1.0, 1.0, 1.0);
        m.scale_and_translate(hud.list, hud.sw, hud.sh, master, size, total_h);
        let half = size / 2.0;
        let (cx, cy) = (half, half);
        // The view's angle: north up, or the facing direction up.
        let yaw = info.yaw;
        let angle = if rotate {
            -(yaw + 180.0).to_radians()
        } else {
            0.0
        };
        // The outline of the map, as points around its centre.
        let outline: Vec<[f32; 2]> = if round {
            (0..48)
                .map(|i| {
                    let a = i as f32 / 48.0 * std::f32::consts::TAU;
                    [a.cos() * half, a.sin() * half]
                })
                .collect()
        } else {
            vec![[-half, -half], [half, -half], [half, half], [-half, half]]
        };
        let fan = |l: &mut mc_render::DrawList, grow: f32, uv: &dyn Fn([f32; 2]) -> [f32; 2]| {
            let n = outline.len();
            let mut tris = Vec::with_capacity(n * 3);
            for i in 0..n {
                let a = outline[i];
                let b = outline[(i + 1) % n];
                let g = |p: [f32; 2]| {
                    let len = (p[0] * p[0] + p[1] * p[1]).sqrt().max(1e-3);
                    [
                        p[0] + p[0] / len
                            * grow
                            * if round { 1.0 } else { std::f32::consts::SQRT_2 },
                        p[1] + p[1] / len
                            * grow
                            * if round { 1.0 } else { std::f32::consts::SQRT_2 },
                    ]
                };
                let (a, b) = (g(a), g(b));
                tris.push(([cx, cy], uv([0.0, 0.0])));
                tris.push(([cx + a[0], cy + a[1]], uv(a)));
                tris.push(([cx + b[0], cy + b[1]], uv(b)));
            }
            l.triangles(&tris);
        };
        // Border and background.
        hud.list.bind(TextureId::WHITE);
        let c = |v: u32, s: u32| ((v >> s) & 255) as f32 / 255.0;
        hud.list
            .set_color(c(border, 16), c(border, 8), c(border, 0), c(border, 24));
        fan(hud.list, 1.5, &|_| [0.0, 0.0]);
        hud.list.set_color(0.0, 0.0, 0.0, 0.6);
        fan(hud.list, 0.0, &|_| [0.0, 0.0]);
        // The land.
        if let (Some(img), Some(tex)) = (&image, tex) {
            let n = img.size() as f32;
            // Blocks per map unit, and where the player is in the image
            // (the centre block's middle, moved by the position in it).
            let k = view_r / half;
            let px = img.radius as f32 + 0.5 + (info.pos[0] as f32 - img.center.0 as f32 - 0.5);
            let pz = img.radius as f32 + 0.5 + (info.pos[2] as f32 - img.center.1 as f32 - 0.5);
            hud.list.bind(tex);
            hud.list.set_color(1.0, 1.0, 1.0, 1.0);
            fan(hud.list, 0.0, &|p| {
                let w = turn(p, -angle);
                [(px + w[0] * k) / n, (pz + w[1] * k) / n]
            });
        }
        hud.list.bind(TextureId::WHITE);
        // The other players.
        if s.bool(PLAYERS) && !preview {
            let font = &hud.ctx.fonts.vanilla;
            let names = s.bool(NAMES);
            for (name, p) in &info.others {
                let d = [
                    (p[0] - info.pos[0]) as f32 / view_r * half,
                    (p[2] - info.pos[2]) as f32 / view_r * half,
                ];
                let d = turn(d, angle);
                let inside = if round {
                    d[0] * d[0] + d[1] * d[1] <= (half - 2.0) * (half - 2.0)
                } else {
                    d[0].abs() <= half - 2.0 && d[1].abs() <= half - 2.0
                };
                if !inside {
                    continue;
                }
                let (x, y) = (cx + d[0], cy + d[1]);
                hud.list
                    .rect(x - 1.5, y - 1.5, x + 1.5, y + 1.5, 0xFF00_0000);
                hud.list
                    .rect(x - 1.0, y - 1.0, x + 1.0, y + 1.0, 0xFFFF_5555);
                if names {
                    hud.list.push();
                    hud.list.translate(x, y - 6.0, 0.0);
                    hud.list.scale(0.5, 0.5, 1.0);
                    let w = font.string_width(name) as f32;
                    font.draw_with_shadow(hud.list, name, -w / 2.0, 0.0, 0xFF_FFFF);
                    hud.list.pop();
                    hud.list.bind(TextureId::WHITE);
                }
            }
        }
        // The player: an arrow pointing where it looks.
        let facing = if rotate {
            0.0
        } else {
            (yaw + 180.0).to_radians()
        };
        let arrow = [
            [0.0, -4.0],
            [3.0, 3.0],
            [0.0, 1.5],
            [0.0, -4.0],
            [0.0, 1.5],
            [-3.0, 3.0],
        ];
        let pts: Vec<([f32; 2], [f32; 2])> = arrow
            .iter()
            .map(|p| {
                let q = turn(*p, facing);
                ([cx + q[0], cy + q[1]], [0.0, 0.0])
            })
            .collect();
        hud.list.set_color(0.0, 0.0, 0.0, 1.0);
        let outline_pts: Vec<([f32; 2], [f32; 2])> = arrow
            .iter()
            .map(|p| {
                let q = turn([p[0] * 1.4, p[1] * 1.4], facing);
                ([cx + q[0], cy + q[1]], [0.0, 0.0])
            })
            .collect();
        hud.list.triangles(&outline_pts);
        hud.list.set_color(1.0, 1.0, 1.0, 1.0);
        hud.list.triangles(&pts);
        let font = &hud.ctx.fonts.vanilla;
        // North.
        if s.bool(NORTH) {
            let at = turn([0.0, -(half - 5.0)], angle);
            let w = font.string_width("N") as f32;
            font.draw_with_shadow(
                hud.list,
                "N",
                cx + at[0] - w / 2.0 + 0.5,
                cy + at[1] - 3.5,
                0xFF_FFFF,
            );
        }
        if coords {
            let text = format!(
                "{}, {}, {}",
                info.pos[0].floor() as i32,
                info.pos[1].floor() as i32,
                info.pos[2].floor() as i32
            );
            let w = font.string_width(&text) as f32;
            font.draw_with_shadow(hud.list, &text, half - w / 2.0, size + 3.0, 0xFF_FFFF);
        }
        hud.list.set_color(1.0, 1.0, 1.0, 1.0);
        hud.list.pop();
        m.width = size;
        m.height = total_h;
    }
}

impl ModImpl for Minimap {
    fn preview(&mut self, m: &mut Module, hud: &mut Hud<'_, '_, '_>) {
        if m.render_hud && hud.info.minimap.is_none() {
            self.render(m, hud, true);
        }
    }

    fn draw(&mut self, m: &mut Module, hud: &mut Hud<'_, '_, '_>) {
        if !m.render_hud || (m.hidden_from_hud && !hud.info.layout_editor_open) {
            return;
        }
        if hud.info.minimap.is_some() {
            self.render(m, hud, false);
        }
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// The map the game should draw this frame: `(radius)` while the mod is
/// on.
pub fn wanted_radius(m: Option<&Module>) -> Option<i32> {
    let m = m.filter(|m| m.enabled && m.render_hud)?;
    Some(image_radius(&m.settings))
}

/// Shared with the HUD without copying.
pub type SharedMap = Arc<MapImage>;

/// `new ZanMinimap()`: on, at the top right.
pub fn module() -> Module {
    let mut m = Module::new(super::MINIMAP);
    m.description = "Shows a map of the area around you, with the players nearby.";
    m.set_default_anchor(GuiAnchor::RightTop);
    m.set_default_translations(-4.0, 4.0);
    m.set_default_state(false);
    m.not_render_hud = false;
    m.set_preview_icon("minecraft/client/icons/mods/zans.png", 32.0, 32.0);
    m.push(Setting::label("General Options").level(Level::Simple));
    m.push(
        Setting::new(SIZE, 100)
            .range(48, 200)
            .desc("The size of the map on the screen.")
            .level(Level::Simple),
    );
    m.push(
        Setting::choice(ZOOM, "Normal", &ZOOMS)
            .desc("How far the map reaches.")
            .level(Level::Simple),
    );
    m.push(
        Setting::new(ROUND, false)
            .desc("Draw the map as a circle.")
            .level(Level::Simple),
    );
    m.push(
        Setting::new(ROTATE, false)
            .desc("Turn the map with your view instead of keeping north up.")
            .level(Level::Simple),
    );
    m.push(
        Setting::new(COORDS, true)
            .desc("Show your coordinates under the map.")
            .level(Level::Simple),
    );
    m.push(
        Setting::new(NORTH, true)
            .desc("Mark north on the map.")
            .level(Level::Medium),
    );
    m.push(Setting::label("Radar Options").level(Level::Simple));
    m.push(
        Setting::new(PLAYERS, true)
            .desc("Show the other players on the map.")
            .level(Level::Simple),
    );
    m.push(
        Setting::new(NAMES, false)
            .desc("Show the other players' names.")
            .level(Level::Medium)
            .cond(|c| c.own.bool(PLAYERS)),
    );
    m.push(Setting::label("Color Options").level(Level::Medium));
    m.push(Setting::color(BORDER_COLOR, 0xFF20_2020u32 as i32).level(Level::Medium));
    m.imp = Some(Box::new(Minimap::default()));
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn radius_follows_zoom_and_rotation() {
        let mut m = module();
        assert_eq!(image_radius(&m.settings), 64);
        m.settings.get_mut(ROTATE).value = true.into();
        assert_eq!(image_radius(&m.settings), 96);
        m.settings.get_mut(ZOOM).value = "Close".into();
        assert_eq!(image_radius(&m.settings), 48);
        assert_eq!(wanted_radius(Some(&m)), None);
        m.enabled = true;
        assert_eq!(wanted_radius(Some(&m)), Some(48));
    }

    #[test]
    fn map_colours() {
        assert_eq!(material_color("grass"), Some(0x7FB238));
        assert_eq!(material_color("glass"), None);
        assert_eq!(material_color("air"), None);
        assert_eq!(shade(0xFFFFFF, 2), [255, 255, 255, 255]);
        assert_eq!(shade(0xFFFFFF, 0), [180, 180, 180, 255]);
    }

    #[test]
    fn an_empty_world_is_transparent() {
        let w = ClientWorld::default();
        let img = render_map(&w, 0, 0, 4, 1);
        assert_eq!(img.size(), 9);
        assert!(img.rgba.iter().all(|&b| b == 0));
    }
}
