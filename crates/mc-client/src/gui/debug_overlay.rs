//! `GuiIngame.renderGameOverlay`'s debug screen (F3, `showDebugInfo`):
//! the frame rate, the renderers' and entities' counts, memory, position,
//! facing, light and biome, as OptiFine's 1.7.10 shows them.
//!
//! The port's terrain is drawn by chunk column rather than by 16-block
//! `WorldRenderer`, so the "C:" line counts columns; it occludes nothing
//! ("O: 0"). Memory is the process's own, as the Memory Usage mod reads it.

use crate::cb::mods::simple::format_fixed;
use crate::cb::setting::java_float;
use mc_core::MathHelper;
use mc_render::{DrawList, VanillaFont};

/// `RenderGlobal.getDebugInfoRenders`' counts.
#[derive(Debug, Clone, Copy, Default)]
pub struct Renders {
    /// `renderersBeingRendered`: drawn this frame.
    pub rendered: usize,
    /// `renderersLoaded`.
    pub loaded: usize,
    /// `renderersBeingClipped`: outside the frustum.
    pub clipped: usize,
    /// `renderersSkippingRenderPass`: in view with nothing to draw.
    pub skipping: usize,
}

/// `RenderGlobal.getDebugInfoEntities`' counts.
#[derive(Debug, Clone, Copy, Default)]
pub struct Entities {
    /// `countEntitiesRendered`.
    pub rendered: usize,
    /// `countEntitiesTotal`.
    pub total: usize,
}

/// The "lc:" line, for a loaded block (`blockExists`).
#[derive(Debug, Clone, Copy)]
pub struct Column {
    /// `getTopFilledSegment() + 15`.
    pub top: i32,
    pub biome: &'static str,
    /// `getSavedLightValue(Block)`, `(Sky)`, and `getBlockLightValue(.., 0)`.
    pub block_light: i32,
    pub sky_light: i32,
    pub raw_light: i32,
}

/// Everything the debug screen shows.
#[derive(Debug, Clone, Default)]
pub struct DebugInfo {
    /// `Minecraft.debugFPS`.
    pub fps: u32,
    /// `WorldRenderer.chunksUpdated` over the last second.
    pub chunk_updates: u32,
    pub renders: Renders,
    pub entities: Entities,
    /// `EffectRenderer.getStatistics`: the particles of the first three
    /// layers.
    pub particles: usize,
    /// `getDebugLoadedEntities`: `loadedEntityList.size()`.
    pub loaded_entities: usize,
    /// `MultiplayerChunkCache`'s chunk count.
    pub chunks: usize,
    /// Bytes in use, held, and the most the game may use.
    pub memory_used: u64,
    pub memory_allocated: u64,
    pub memory_max: u64,
    /// `posX`, `boundingBox.minY`, `posZ` (the feet) and the eyes' height.
    pub pos: [f64; 3],
    pub eyes_y: f64,
    /// `rotationYaw`.
    pub yaw: f32,
    pub column: Option<Column>,
    /// `capabilities.getWalkSpeed()`, `getFlySpeed()`.
    pub walk_speed: f32,
    pub fly_speed: f32,
    pub on_ground: bool,
    /// `getHeightValue` at the feet.
    pub height: i32,
    /// `getShaderGroup().getShaderGroupName()` while a post shader runs.
    pub shader: Option<&'static str>,
    /// 1.8.9's system lines: the processor (`OpenGlHelper.getCpu`: logical
    /// processors and name), the display size, and the graphics card's
    /// vendor, name and API with its driver (`GL_VENDOR`, `GL_RENDERER`,
    /// `GL_VERSION`).
    pub cpu: String,
    pub display: (u32, u32),
    pub gpu_vendor: String,
    pub gpu: String,
    pub gpu_api: String,
}

/// `Direction.directions`.
const DIRECTIONS: [&str; 4] = ["SOUTH", "WEST", "NORTH", "EAST"];

/// The white lines at the top left (`drawStringWithShadow`, 16777215),
/// from y 2 every 10.
pub fn header(i: &DebugInfo) -> [String; 5] {
    let r = &i.renders;
    let e = &i.entities;
    [
        format!(
            "Minecraft 1.7.10 ({} fps, {} chunk updates)",
            i.fps, i.chunk_updates
        ),
        format!(
            "C: {}/{}. F: {}, O: 0, E: {}",
            r.rendered, r.loaded, r.clipped, r.skipping
        ),
        // countEntitiesHidden is never counted in 1.7.10: "B: 0".
        format!(
            "E: {}/{}. B: 0, I: {}, OptiFine_1.7.10_HD_U_E7",
            e.rendered,
            e.total,
            e.total.saturating_sub(e.rendered)
        ),
        format!("P: {}. T: All: {}", i.particles, i.loaded_entities),
        format!("MultiplayerChunkCache: {}, {}", i.chunks, i.chunks),
    ]
}

/// The memory lines at the top right, from y 2 every 10.
pub fn memory(i: &DebugInfo) -> [String; 2] {
    const MB: u64 = 1024 * 1024;
    let max = i.memory_max.max(1);
    [
        format!(
            "Used memory: {}% ({}MB) of {}MB",
            i.memory_used * 100 / max,
            i.memory_used / MB,
            i.memory_max / MB
        ),
        format!(
            "Allocated memory: {}% ({}MB)",
            i.memory_allocated * 100 / max,
            i.memory_allocated / MB
        ),
    ]
}

/// The grey lines (14737632) from y 64 every 8, with their y.
pub fn details(i: &DebugInfo) -> Vec<(String, i32)> {
    let [x, y, z] = i.pos;
    let (bx, bz) = (x.floor() as i32, z.floor() as i32);
    let mut out = vec![
        (
            format!(
                "x: {} ({bx}) // c: {} ({})",
                format_fixed(x, 5),
                bx >> 4,
                bx & 15
            ),
            64,
        ),
        (
            format!(
                "y: {} (feet pos, {} eyes pos)",
                format_fixed(y, 3),
                format_fixed(i.eyes_y, 3)
            ),
            72,
        ),
        (
            format!(
                "z: {} ({bz}) // c: {} ({})",
                format_fixed(z, 5),
                bz >> 4,
                bz & 15
            ),
            80,
        ),
    ];
    let f = ((i.yaw * 4.0 / 360.0) as f64 + 0.5).floor() as i32 & 3;
    out.push((
        format!(
            "f: {f} ({}) / {}",
            DIRECTIONS[f as usize],
            java_float(MathHelper::wrap_angle_to_180_float(i.yaw))
        ),
        88,
    ));
    if let Some(c) = &i.column {
        out.push((
            format!(
                "lc: {} b: {} bl: {} sl: {} rl: {}",
                c.top, c.biome, c.block_light, c.sky_light, c.raw_light
            ),
            96,
        ));
    }
    out.push((
        format!(
            "ws: {}, fs: {}, g: {}, fl: {}",
            format_fixed(i.walk_speed as f64, 3),
            format_fixed(i.fly_speed as f64, 3),
            i.on_ground,
            i.height
        ),
        104,
    ));
    if let Some(s) = i.shader {
        out.push((format!("shader: {s}"), 112));
    }
    out
}

/// The processor and graphics card under the memory, as 1.8.9 shows them
/// (a blank line before each group); none while unknown.
pub fn system(i: &DebugInfo) -> Vec<String> {
    let mut out = Vec::new();
    if !i.cpu.is_empty() {
        out.push(String::new());
        out.push(format!("CPU: {}", i.cpu));
    }
    if !i.gpu.is_empty() {
        out.push(String::new());
        out.push(format!(
            "Display: {}x{} ({})",
            i.display.0, i.display.1, i.gpu_vendor
        ));
        out.push(i.gpu.clone());
        out.push(i.gpu_api.clone());
    }
    out
}

/// Draw the debug screen on the HUD, `width` scaled units wide.
pub fn draw(l: &mut DrawList, font: &VanillaFont, width: i32, i: &DebugInfo) {
    for (n, line) in header(i).iter().enumerate() {
        font.draw_with_shadow(l, line, 2.0, (2 + n * 10) as f32, 0xFF_FFFF);
    }
    for (n, line) in memory(i).iter().enumerate() {
        let x = width - font.string_width(line) - 2;
        font.draw_with_shadow(l, line, x as f32, (2 + n * 10) as f32, 0xE0_E0E0);
    }
    for (n, line) in system(i).iter().enumerate() {
        let x = width - font.string_width(line) - 2;
        font.draw_with_shadow(l, line, x as f32, (22 + n * 10) as f32, 0xE0_E0E0);
    }
    for (line, y) in details(i) {
        font.draw_with_shadow(l, &line, 2.0, y as f32, 0xE0_E0E0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info() -> DebugInfo {
        DebugInfo {
            fps: 2900,
            chunk_updates: 3,
            renders: Renders {
                rendered: 40,
                loaded: 81,
                clipped: 30,
                skipping: 11,
            },
            entities: Entities {
                rendered: 2,
                total: 3,
            },
            particles: 7,
            loaded_entities: 3,
            chunks: 81,
            memory_used: 300 * 1024 * 1024,
            memory_allocated: 400 * 1024 * 1024,
            memory_max: 4096 * 1024 * 1024,
            pos: [-12.25, 64.0, 7.5],
            eyes_y: 65.62,
            yaw: 450.0,
            column: Some(Column {
                top: 79,
                biome: "Plains",
                block_light: 0,
                sky_light: 15,
                raw_light: 15,
            }),
            walk_speed: 0.1,
            fly_speed: 0.05,
            on_ground: true,
            height: 64,
            shader: None,
            cpu: "16x AMD Ryzen 7 5700X3D 8-Core Processor".into(),
            display: (1920, 1080),
            gpu_vendor: "NVIDIA Corporation".into(),
            gpu: "NVIDIA GeForce RTX 5060".into(),
            gpu_api: "Vulkan NVIDIA 581.57".into(),
        }
    }

    #[test]
    fn the_lines_read_as_optifines() {
        let i = info();
        let h = header(&i);
        assert_eq!(h[0], "Minecraft 1.7.10 (2900 fps, 3 chunk updates)");
        assert_eq!(h[1], "C: 40/81. F: 30, O: 0, E: 11");
        assert_eq!(h[2], "E: 2/3. B: 0, I: 1, OptiFine_1.7.10_HD_U_E7");
        assert_eq!(h[3], "P: 7. T: All: 3");
        assert_eq!(memory(&i)[0], "Used memory: 7% (300MB) of 4096MB");
        assert_eq!(memory(&i)[1], "Allocated memory: 9% (400MB)");
        assert_eq!(
            system(&i),
            [
                "",
                "CPU: 16x AMD Ryzen 7 5700X3D 8-Core Processor",
                "",
                "Display: 1920x1080 (NVIDIA Corporation)",
                "NVIDIA GeForce RTX 5060",
                "Vulkan NVIDIA 581.57",
            ]
        );
        let d = details(&i);
        assert_eq!(d[0].0, "x: -12.25000 (-13) // c: -1 (3)");
        assert_eq!(d[1].0, "y: 64.000 (feet pos, 65.620 eyes pos)");
        assert_eq!(d[3].0, "f: 1 (WEST) / 90.0");
        assert_eq!(d[4].0, "lc: 79 b: Plains bl: 0 sl: 15 rl: 15");
        assert_eq!(d[5].0, "ws: 0.100, fs: 0.050, g: true, fl: 64");
        assert_eq!(d.len(), 6);
    }
}
