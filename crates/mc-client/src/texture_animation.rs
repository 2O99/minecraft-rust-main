//! Animated textures: the `.mcmeta` animation section
//! (`AnimationMetadataSectionSerializer`) that `TextureAtlasSprite`
//! plays, the clock and compass (`TextureClock`, `TextureCompass`),
//! OptiFine's switches for them (`TextureMap.isTerrainAnimationActive`,
//! `isItemAnimationActive`) and its custom animations (`TextureAnimations`,
//! `mcpatcher/anim/*.properties`).
//!
//! The block atlas plays its own animated textures
//! ([`mc_render::atlas::AtlasAnimations`]). Item textures are each their own
//! texture in this port, so an animated one keeps its whole strip and is
//! drawn with the frame it is on ([`ItemSprites`]): the picture uploading
//! that frame over the sprite gives.

use crate::assets::{Assets, ResourceLocation};
use crate::cb::setting::parse_java_int;
use crate::gui::{Gpu, Textures};
use crate::render::custom_sky::{base_path, fix_resource_path, java_trim};
use crate::settings::GameSettings;
use mc_core::JavaRandom;
use mc_render::atlas::{AnimationFrame, AnimationMetadata};
use serde_json::Value;
use std::collections::HashMap;
use std::f64::consts::PI;

/// Where the items atlas's textures are.
const ITEMS: &str = "minecraft/textures/items/";

/// `AnimationMetadataSectionSerializer`: the `animation` section of a
/// `.mcmeta`, `None` when there is none. What Java's parser throws on is an
/// error, after which `TextureMap` leaves the texture out.
///
/// A file that is not JSON at all counts as having no section: Gson reads
/// `.mcmeta` files leniently (comments, trailing commas) and serde_json
/// does not, so such a file keeps its texture, on its first frame.
pub fn animation_metadata(mcmeta: &[u8]) -> Result<Option<AnimationMetadata>, String> {
    let Ok(root) = serde_json::from_slice::<Value>(mcmeta) else {
        return Ok(None);
    };
    // SimpleResource.getMetadata reads the file as a JSON object.
    let root = root.as_object().ok_or("the .mcmeta is not a JSON object")?;
    let Some(section) = root.get("animation") else {
        return Ok(None);
    };
    let section = section
        .as_object()
        .ok_or("Expected metadata section to be a JsonObject")?;
    let frame_time = match section.get("frametime") {
        Some(v) => json_int(v, "frametime")?,
        None => 1,
    };
    if frame_time < 1 {
        return Err("Invalid default frame time".into());
    }
    let mut frames = Vec::new();
    if let Some(list) = section.get("frames") {
        let list = list
            .as_array()
            .ok_or_else(|| format!("Invalid animation->frames: expected array, was {list}"))?;
        for (i, frame) in list.iter().enumerate() {
            match frame {
                // parseAnimationFrame: {"index": i, "time": t}.
                Value::Object(o) => {
                    let time = match o.get("time") {
                        Some(t) => {
                            let t = json_int(t, "time")?;
                            if t < 1 {
                                return Err("Invalid frame time".into());
                            }
                            Some(t as u32)
                        }
                        None => None,
                    };
                    let index = o
                        .get("index")
                        .ok_or("Missing index, expected to find a Int")?;
                    let index = json_int(index, "index")?;
                    if index < 0 {
                        return Err("Invalid frame index".into());
                    }
                    frames.push(AnimationFrame {
                        index: index as u32,
                        time,
                    });
                }
                // Neither a number nor an object: no frame.
                Value::Array(_) | Value::Null => {}
                v => {
                    let index = json_int(v, &format!("frames[{i}]"))?;
                    // TextureAtlasSprite fails on a negative index when it
                    // cuts the strip.
                    if index < 0 {
                        return Err(format!("invalid frameindex {index}"));
                    }
                    frames.push(AnimationFrame {
                        index: index as u32,
                        time: None,
                    });
                }
            }
        }
    }
    for key in ["width", "height"] {
        if let Some(v) = section.get(key) {
            let n = json_int(v, key)?;
            if n != -1 && n < 1 {
                return Err(format!("Invalid {key}"));
            }
        }
    }
    Ok(Some(AnimationMetadata {
        frames,
        frame_time: frame_time as u32,
    }))
}

/// `JsonUtils.getJsonElementIntegerValue`: a JSON number as Gson's
/// `getAsInt` reads it (any fraction cut off), anything else an error.
fn json_int(v: &Value, what: &str) -> Result<i32, String> {
    if let Some(i) = v.as_i64() {
        return Ok(i as i32);
    }
    match v.as_f64() {
        Some(f) => Ok(f.trunc() as i64 as i32),
        None => Err(format!("Expected {what} to be a Int, was {v}")),
    }
}

/// `TextureMap.isTerrainAnimationActive`: OptiFine's switch for each of the
/// block atlas's animated textures.
pub fn terrain_animation_active(name: &str, s: &GameSettings) -> bool {
    match name {
        // Config.isAnimatedWater and isAnimatedLava: anything but OFF (2).
        "water_still" | "water_flow" => s.of_int("ofAnimatedWater") != 2,
        "lava_still" | "lava_flow" => s.of_int("ofAnimatedLava") != 2,
        "fire_layer_0" | "fire_layer_1" => s.of_bool("ofAnimatedFire"),
        "portal" => s.of_bool("ofAnimatedPortal"),
        _ => s.of_bool("ofAnimatedTerrain"),
    }
}

/// What the clock and compass read of `Minecraft.theWorld` and
/// `thePlayer` each tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ItemSpriteWorld {
    /// `getCelestialAngle(1.0F)`
    pub celestial_angle: f32,
    /// `provider.isSurfaceWorld()`
    pub surface: bool,
    /// `getSpawnPoint()`'s x and z.
    pub spawn: (i32, i32),
    /// The player's `posX` and `posZ`.
    pub pos: (f64, f64),
    /// The player's `rotationYaw`.
    pub yaw: f32,
}

/// What moves an item texture from frame to frame.
#[derive(Debug, Clone)]
enum Driver {
    /// `TextureAtlasSprite.updateAnimation` with the `.mcmeta` section.
    Metadata {
        meta: AnimationMetadata,
        frame_counter: usize,
        tick_counter: u32,
    },
    /// `TextureClock`: the hand's angle in turns (`field_94239_h`) and
    /// its speed (`field_94240_i`).
    Clock { angle: f64, speed: f64 },
    /// `TextureCompass`: `currentAngle`, in radians, and `angleDelta`.
    Compass { angle: f64, delta: f64 },
}

/// An animated item texture (one of the items atlas's
/// `listAnimatedSprites`).
#[derive(Debug, Clone)]
struct ItemSprite {
    /// `framesTextureData.size()`
    frames: u32,
    /// The frame of the strip on show: the last one uploaded.
    shown: u32,
    driver: Driver,
}

impl ItemSprite {
    fn tick(&mut self, world: Option<&ItemSpriteWorld>, random: &mut JavaRandom) {
        match &mut self.driver {
            Driver::Metadata {
                meta,
                frame_counter,
                tick_counter,
            } => {
                *tick_counter += 1;
                if *tick_counter < meta.frame_time_single(*frame_counter) {
                    return;
                }
                let prev = meta.frame_index(*frame_counter);
                *frame_counter = (*frame_counter + 1) % meta.frames.len();
                *tick_counter = 0;
                let next = meta.frame_index(*frame_counter);
                if prev != next && next < self.frames {
                    self.shown = next;
                }
            }
            Driver::Clock { angle, speed } => {
                if self.frames == 0 {
                    return;
                }
                // The time of day, or anything at all away from the
                // overworld; noon without a world.
                let target = match world {
                    Some(w) if w.surface => w.celestial_angle as f64,
                    Some(_) => random.next_double(),
                    None => 0.0,
                };
                let mut d = target - *angle;
                while d < -0.5 {
                    d += 1.0;
                }
                while d >= 0.5 {
                    d -= 1.0;
                }
                *speed += d.clamp(-1.0, 1.0) * 0.1;
                *speed *= 0.8;
                *angle += *speed;
                self.shown = frame_of(*angle + 1.0, self.frames);
            }
            Driver::Compass { angle, delta } => {
                if self.frames == 0 {
                    return;
                }
                // updateCompass: the way to the spawn point as the player
                // faces, or anywhere at all away from the overworld.
                let target = match world {
                    Some(w) if w.surface => {
                        let dx = w.spawn.0 as f64 - w.pos.0;
                        let dz = w.spawn.1 as f64 - w.pos.1;
                        let yaw = w.yaw as f64 % 360.0;
                        -((yaw - 90.0) * PI / 180.0 - dz.atan2(dx))
                    }
                    Some(_) => random.next_double() * PI * 2.0,
                    None => 0.0,
                };
                let mut d = target - *angle;
                while d < -PI {
                    d += PI * 2.0;
                }
                while d >= PI {
                    d -= PI * 2.0;
                }
                *delta += d.clamp(-1.0, 1.0) * 0.1;
                *delta *= 0.8;
                *angle += *delta;
                self.shown = frame_of(*angle / (PI * 2.0) + 1.0, self.frames);
            }
        }
    }
}

/// `(int)(turns * n) % n` brought into `0..n`, as the clock and compass
/// pick their frame.
fn frame_of(turns: f64, n: u32) -> u32 {
    let n = n as i32;
    let mut frame = (turns * n as f64) as i32 % n;
    while frame < 0 {
        frame = (frame + n) % n;
    }
    frame as u32
}

/// The item textures that animate, by resource: those with an `.mcmeta`
/// animation, and the clock and compass.
#[derive(Debug, Clone)]
pub struct ItemSprites {
    sprites: HashMap<String, ItemSprite>,
    /// Stands in for `Math.random()`.
    random: JavaRandom,
}

impl Default for ItemSprites {
    fn default() -> Self {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as i64);
        ItemSprites {
            sprites: HashMap::new(),
            random: JavaRandom::new(seed),
        }
    }
}

impl ItemSprites {
    /// A texture loaded, `w`×`h`, with its `.mcmeta`: when it is an item
    /// texture (`resource` under `minecraft/textures/items/`), what
    /// `TextureAtlasSprite.loadSprite` makes of it, kept when it animates
    /// (`TextureMap.listAnimatedSprites`).
    pub fn register(&mut self, resource: &str, w: u32, h: u32, mcmeta: Option<&[u8]>) {
        let Some(name) = resource
            .strip_prefix(ITEMS)
            .and_then(|n| n.strip_suffix(".png"))
        else {
            return;
        };
        let meta = match mcmeta.map(animation_metadata) {
            Some(Ok(meta)) => meta,
            Some(Err(e)) => {
                tracing::error!("Unable to parse metadata from {resource}: {e}");
                None
            }
            None => None,
        };
        let count = h.checked_div(w).unwrap_or(0);
        let (frames, meta) = match meta {
            None => (1, None),
            Some(m) if m.frames.is_empty() => (
                count,
                (count > 0).then(|| AnimationMetadata::every_frame(count, m.frame_time)),
            ),
            Some(m) => match m.frames.iter().find(|f| f.index >= count) {
                Some(bad) => {
                    tracing::error!(
                        "Unable to parse metadata from {resource}: invalid frameindex {}",
                        bad.index
                    );
                    (1, None)
                }
                None => (
                    m.frames.iter().map(|f| f.index + 1).max().unwrap_or(1),
                    Some(m),
                ),
            },
        };
        let driver = match (name, meta) {
            ("clock", _) => Driver::Clock {
                angle: 0.0,
                speed: 0.0,
            },
            ("compass", _) => Driver::Compass {
                angle: 0.0,
                delta: 0.0,
            },
            (_, Some(meta)) => Driver::Metadata {
                meta,
                frame_counter: 0,
                tick_counter: 0,
            },
            _ => {
                self.sprites.remove(resource);
                return;
            }
        };
        self.sprites.insert(
            resource.to_string(),
            ItemSprite {
                frames,
                shown: 0,
                driver,
            },
        );
    }

    /// Forget them (the items atlas loading again).
    pub fn clear(&mut self) {
        self.sprites.clear();
    }

    /// `TextureMap.updateAnimations` for the items: the clock and compass
    /// always, the rest with OptiFine's Animated Items on
    /// (`isItemAnimationActive`).
    pub fn tick(&mut self, animated_items: bool, world: Option<&ItemSpriteWorld>) {
        for s in self.sprites.values_mut() {
            if animated_items || !matches!(s.driver, Driver::Metadata { .. }) {
                s.tick(world, &mut self.random);
            }
        }
    }

    /// The frame of its strip `resource` shows.
    pub fn frame(&self, resource: &str) -> u32 {
        self.sprites.get(resource).map_or(0, |s| s.shown)
    }
}

/// One of a custom animation's frames: the frame of the source image
/// (`tile.N`), how many ticks it shows (`duration.N`) and the ticks so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CustomFrame {
    index: i32,
    duration: i32,
    counter: i32,
}

/// `TextureAnimation`: a block of a texture that plays the frames of
/// another image, from a pack's `mcpatcher/anim/*.properties`.
#[derive(Debug, Clone)]
pub struct CustomAnimation {
    /// The texture drawn into (`dstTex`), as a resource.
    target: String,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    /// `srcData`: the frames' RGBA, `w`×`h` each, one after another.
    data: Vec<u8>,
    frames: Vec<CustomFrame>,
    /// `activeFrame`
    active: usize,
}

impl CustomAnimation {
    /// `TextureAnimations.makeTextureAnimation` for the properties at
    /// `path` (below `assets/minecraft/`): `None`, after a warning, when
    /// they make no animation.
    fn read(
        props: &HashMap<String, String>,
        path: &str,
        assets: &Assets,
        anaglyph: bool,
    ) -> Option<CustomAnimation> {
        let (Some(from), Some(to)) = (props.get("from"), props.get("to")) else {
            tracing::warn!("TextureAnimation: Source or target texture not specified");
            return None;
        };
        let int = |key: &str| config_int(props.get(key), -1);
        let (x, y, w, h) = (int("x"), int("y"), int("w"), int("h"));
        if x < 0 || y < 0 || w < 0 || h < 0 {
            tracing::warn!("TextureAnimation: Invalid coordinates");
            return None;
        }
        let (x, y, w, h) = (x as u32, y as u32, w as u32, h as u32);
        if w == 0 || h == 0 {
            tracing::warn!("TextureAnimation: Invalid coordinates");
            return None;
        }
        let base = base_path(path);
        let from = fix_resource_path(java_trim(from), base);
        let to = fix_resource_path(java_trim(to), base);
        let Some(data) = custom_texture_data(assets, &from, w, anaglyph) else {
            tracing::warn!("TextureAnimation: Source texture not found: {to}");
            return None;
        };
        let frame_pixels = (w * h) as usize;
        let pixels = data.len() / 4;
        if pixels % frame_pixels != 0 {
            tracing::warn!(
                "TextureAnimation: Source texture has invalid number of frames: {from}, frames: {}",
                pixels as f32 / frame_pixels as f32
            );
            return None;
        }
        let target = ResourceLocation::parse(&to).resource();
        let Ok(image) = assets.image(&target) else {
            tracing::warn!("TextureAnimation: Target texture not found: {to}");
            return None;
        };
        if x + w > image.width() || y + h > image.height() {
            tracing::warn!(
                "TextureAnimation: Animation coordinates are outside the target texture: {to}"
            );
            return None;
        }
        Some(CustomAnimation::new(target, (x, y, w, h), data, props))
    }

    /// The `TextureAnimation` constructor: as many frames as the image has,
    /// or as there are `tile.N` keys from `tile.0`, each for its
    /// `duration.N` or the `duration` (1 tick without one).
    fn new(
        target: String,
        (x, y, w, h): (u32, u32, u32, u32),
        data: Vec<u8>,
        props: &HashMap<String, String>,
    ) -> Self {
        let mut count = data.len() / (w * h * 4) as usize;
        if props.contains_key("tile.0") {
            count = (0..)
                .take_while(|i| props.contains_key(&format!("tile.{i}")))
                .count();
        }
        let duration = config_int(props.get("duration"), 1);
        let frames = (0..count)
            .map(|i| CustomFrame {
                index: config_int(props.get(&format!("tile.{i}")), i as i32),
                duration: config_int(props.get(&format!("duration.{i}")), duration),
                counter: 0,
            })
            .collect();
        CustomAnimation {
            target,
            x,
            y,
            w,
            h,
            data,
            frames,
            active: 0,
        }
    }

    /// `nextFrame`: a tick more on the frame; true when the animation
    /// moves on to the next.
    fn next_frame(&mut self) -> bool {
        if self.frames.is_empty() {
            return false;
        }
        if self.active >= self.frames.len() {
            self.active = 0;
        }
        let frame = &mut self.frames[self.active];
        frame.counter += 1;
        if frame.counter < frame.duration {
            return false;
        }
        frame.counter = 0;
        self.active = (self.active + 1) % self.frames.len();
        true
    }

    /// `updateTexture` up to the upload: when the animation moves on, the
    /// pixels of the frame it moves to (none past the image's end).
    fn tick(&mut self) -> Option<&[u8]> {
        if !self.next_frame() {
            return None;
        }
        let len = (self.w * self.h * 4) as usize;
        let start = usize::try_from(self.frames[self.active].index)
            .ok()?
            .checked_mul(len)?;
        self.data.get(start..start.checked_add(len)?)
    }
}

/// `Config.parseInt(value, default)`: the trimmed text as an int, else
/// `default`.
fn config_int(value: Option<&String>, default: i32) -> i32 {
    value
        .and_then(|v| parse_java_int(java_trim(v)))
        .unwrap_or(default)
}

/// `TextureAnimations.getCustomTextureData`: the image at `path`, else
/// under `/anim`, as RGBA bytes `tile_width` wide.
fn custom_texture_data(
    assets: &Assets,
    path: &str,
    tile_width: u32,
    anaglyph: bool,
) -> Option<Vec<u8>> {
    load_image(assets, path, tile_width, anaglyph)
        .or_else(|| load_image(assets, &format!("/anim{path}"), tile_width, anaglyph))
}

/// `TextureAnimations.loadImage`: the image scaled to `target_width` when
/// it is another width (as many whole frames tall as it was), with 3D
/// Anaglyph's colours when that is on.
fn load_image(assets: &Assets, name: &str, target_width: u32, anaglyph: bool) -> Option<Vec<u8>> {
    let resource = ResourceLocation::parse(name).resource();
    let mut image = assets.image(&resource).ok()?;
    if image.width() == 0 {
        return None;
    }
    if target_width > 0 && image.width() != target_width {
        let height = target_width * (image.height() / image.width());
        if height == 0 {
            return None;
        }
        image = scale_bilinear(&image, target_width, height);
    }
    let mut rgba = image.into_raw();
    if anaglyph {
        for p in rgba.as_chunks_mut::<4>().0 {
            let (r, g, b) = (p[0] as u32, p[1] as u32, p[2] as u32);
            p[0] = ((r * 30 + g * 59 + b * 11) / 100) as u8;
            p[1] = ((r * 30 + g * 70) / 100) as u8;
            p[2] = ((r * 30 + b * 70) / 100) as u8;
        }
    }
    Some(rgba)
}

/// `scaleBufferedImage`: Java2D's bilinear `drawImage`, each pixel's centre
/// taken back into the source and the four pixels round it blended.
fn scale_bilinear(image: &image::RgbaImage, w: u32, h: u32) -> image::RgbaImage {
    let (sw, sh) = image.dimensions();
    let at = |d: u32, from: u32, to: u32| {
        let f = ((d as f64 + 0.5) * from as f64 / to as f64 - 0.5).clamp(0.0, (from - 1) as f64);
        let i = f.floor() as u32;
        (i, (i + 1).min(from - 1), f - i as f64)
    };
    image::RgbaImage::from_fn(w, h, |x, y| {
        let (x0, x1, tx) = at(x, sw, w);
        let (y0, y1, ty) = at(y, sh, h);
        let p = |x, y| image.get_pixel(x, y).0;
        let mut out = [0u8; 4];
        for (c, o) in out.iter_mut().enumerate() {
            let top = p(x0, y0)[c] as f64 * (1.0 - tx) + p(x1, y0)[c] as f64 * tx;
            let bottom = p(x0, y1)[c] as f64 * (1.0 - tx) + p(x1, y1)[c] as f64 * tx;
            *o = (top * (1.0 - ty) + bottom * ty).round() as u8;
        }
        image::Rgba(out)
    })
}

/// `TextureAnimations`: the selected packs' custom animations.
#[derive(Debug, Clone, Default)]
pub struct CustomAnimations(Vec<CustomAnimation>);

impl CustomAnimations {
    /// `TextureAnimations.update`: each pack's `mcpatcher/anim/*.properties`
    /// whose target texture comes from that same pack.
    pub fn load(assets: &Assets, anaglyph: bool) -> Self {
        let mut out = Vec::new();
        // Config.getResourcePacks lists the lowest priority first.
        for (i, pack) in assets.packs().iter().enumerate().rev() {
            for path in pack.collect_files("mcpatcher/anim/", ".properties") {
                tracing::debug!("Texture animation: {path}");
                let Some(bytes) = pack.read(&format!("assets/minecraft/{path}")) else {
                    tracing::warn!("File not found: {path}");
                    continue;
                };
                // Properties.load reads ISO 8859-1.
                let text: String = bytes.iter().map(|&b| char::from(b)).collect();
                let props: HashMap<String, String> = crate::shaders::parse_properties(&text)
                    .into_iter()
                    .collect();
                let Some(anim) = CustomAnimation::read(&props, &path, assets, anaglyph) else {
                    continue;
                };
                if assets.defining_pack(&anim.target) != Some(i) {
                    tracing::debug!(
                        "Skipped: {path}, target texture not loaded from same resource pack"
                    );
                    continue;
                }
                out.push(anim);
            }
        }
        CustomAnimations(out)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// `TextureAnimations.updateCustomAnimations` (with OptiFine's Animated
    /// Textures on): each animation's next frame into its texture, which is
    /// loaded first if nothing has yet (`TextureUtils.getTexture`).
    pub fn tick(&mut self, gpu: &mut Gpu, textures: &mut Textures, assets: &Assets) {
        for a in &mut self.0 {
            let texture = textures.get(gpu, assets, &a.target);
            let (x, y, w, h) = (a.x, a.y, a.w, a.h);
            if let Some(frame) = a.tick() {
                gpu.gui
                    .update_texture_region(gpu.queue, texture, x, y, w, h, frame);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(json: &str) -> Result<Option<AnimationMetadata>, String> {
        animation_metadata(json.as_bytes())
    }

    fn frame(index: u32, time: Option<u32>) -> AnimationFrame {
        AnimationFrame { index, time }
    }

    #[test]
    fn mcmeta_animations_read_as_java_reads_them() {
        assert_eq!(meta(r#"{"texture": {"blur": true}}"#), Ok(None));
        assert_eq!(
            meta(r#"{"animation": {}}"#),
            Ok(Some(AnimationMetadata {
                frames: vec![],
                frame_time: 1
            }))
        );
        // FaZe's lava_still and SoupSkidz's diamond.
        assert_eq!(
            meta(r#"{"animation": {"frametime": 2, "frames": [0, 1, 2, 1]}}"#),
            Ok(Some(AnimationMetadata {
                frames: vec![
                    frame(0, None),
                    frame(1, None),
                    frame(2, None),
                    frame(1, None)
                ],
                frame_time: 2
            }))
        );
        assert_eq!(
            meta(r#"{"animation": {"frames": [{"index": 0, "time": 45}, 1, 6.9, null]}}"#),
            Ok(Some(AnimationMetadata {
                frames: vec![frame(0, Some(45)), frame(1, None), frame(6, None)],
                frame_time: 1
            }))
        );
        // 1.8's "interpolate" means nothing to 1.7.10.
        assert!(matches!(
            meta(r#"{"animation": {"frametime": 300, "interpolate": true}}"#),
            Ok(Some(AnimationMetadata {
                frame_time: 300,
                ..
            }))
        ));
    }

    #[test]
    fn bad_animations_are_errors() {
        for bad in [
            r#"{"animation": 3}"#,
            r#"{"animation": {"frametime": 0}}"#,
            r#"{"animation": {"frametime": "2"}}"#,
            r#"{"animation": {"frames": 5}}"#,
            r#"{"animation": {"frames": ["1"]}}"#,
            r#"{"animation": {"frames": [-1]}}"#,
            r#"{"animation": {"frames": [{"time": 2}]}}"#,
            r#"{"animation": {"frames": [{"index": 1, "time": 0}]}}"#,
            r#"{"animation": {"width": 0}}"#,
            r#"[1, 2]"#,
        ] {
            assert!(meta(bad).is_err(), "{bad}");
        }
        // Gson would read these; serde_json does not, so the texture stays.
        assert_eq!(meta(r#"{"animation": {"frametime": 2,}}"#), Ok(None));
        assert_eq!(meta("not json"), Ok(None));
    }

    #[test]
    fn optifine_switches_each_animation() {
        use crate::of_options::OfVal;
        let mut s = GameSettings::default();
        assert!(terrain_animation_active("water_still", &s));
        assert!(terrain_animation_active("fire_layer_0", &s));
        s.set_of("ofAnimatedWater", OfVal::Int(2));
        s.set_of("ofAnimatedFire", OfVal::Bool(false));
        s.set_of("ofAnimatedTerrain", OfVal::Bool(false));
        assert!(!terrain_animation_active("water_flow", &s));
        assert!(!terrain_animation_active("fire_layer_1", &s));
        assert!(terrain_animation_active("lava_still", &s));
        assert!(terrain_animation_active("portal", &s));
        assert!(!terrain_animation_active("prismarine_rough", &s));
    }

    fn sprites_with(resource: &str, w: u32, h: u32, mcmeta: &str) -> ItemSprites {
        let mut s = ItemSprites::default();
        s.register(resource, w, h, Some(mcmeta.as_bytes()));
        s
    }

    #[test]
    fn item_textures_play_their_metadata() {
        let diamond = "minecraft/textures/items/diamond.png";
        let mut s = sprites_with(
            diamond,
            16,
            112,
            r#"{"animation": {"frames": [{"index": 0, "time": 3}, 1, 2, 1]}}"#,
        );
        let mut shown = Vec::new();
        for _ in 0..4 {
            s.tick(true, None);
            shown.push(s.frame(diamond));
        }
        assert_eq!(shown, [0, 0, 1, 2]);
        // Animated Items off: the frame stays.
        s.tick(false, None);
        s.tick(false, None);
        assert_eq!(s.frame(diamond), 2);
        for _ in 0..3 {
            s.tick(true, None);
            shown.push(s.frame(diamond));
        }
        assert_eq!(shown, [0, 0, 1, 2, 1, 0, 0]);
        // Not an item texture, or not animated: nothing kept.
        let mut other = ItemSprites::default();
        other.register("minecraft/textures/blocks/fire_layer_0.png", 16, 512, None);
        other.register(diamond, 16, 16, None);
        other.register("minecraft/textures/items/stick.png", 16, 16, Some(b"{}"));
        assert!(other.sprites.is_empty());
    }

    #[test]
    fn the_clock_follows_the_time_of_day() {
        let clock = "minecraft/textures/items/clock.png";
        let mut s = sprites_with(clock, 16, 1024, r#"{"animation": {}}"#);
        let world = ItemSpriteWorld {
            celestial_angle: 0.26,
            surface: true,
            spawn: (0, 0),
            pos: (0.0, 0.0),
            yaw: 0.0,
        };
        // The hand swings over and settles on the time: 1.26 turns of 64
        // frames is frame 16.
        for _ in 0..200 {
            s.tick(false, Some(&world));
        }
        assert_eq!(s.frame(clock), 16);
        // TextureClock's first step from rest: the speed 0.26 * 0.1 * 0.8
        // (the angle is a float).
        let mut s = sprites_with(clock, 16, 1024, r#"{"animation": {}}"#);
        s.tick(false, Some(&world));
        let Driver::Clock { angle, speed } = s.sprites[clock].driver else {
            unreachable!()
        };
        let first = 0.26f32 as f64 * 0.1 * 0.8;
        assert!((speed - first).abs() < 1e-15 && (angle - first).abs() < 1e-15);
        assert_eq!(s.frame(clock), 1);
        // Without a world it heads back to angle 0.
        for _ in 0..200 {
            s.tick(false, None);
        }
        let Driver::Clock { angle, .. } = s.sprites[clock].driver else {
            unreachable!()
        };
        assert!(angle.abs() < 1e-6, "{angle}");
    }

    #[test]
    fn the_compass_points_at_the_spawn() {
        let compass = "minecraft/textures/items/compass.png";
        let mut s = sprites_with(compass, 16, 512, r#"{"animation": {}}"#);
        // The spawn due east (+x) of a player with yaw 10: updateCompass
        // aims the needle at 80 degrees, 1.222 turns of 32 frames.
        let world = ItemSpriteWorld {
            celestial_angle: 0.0,
            surface: true,
            spawn: (100, 0),
            pos: (0.0, 0.0),
            yaw: 10.0,
        };
        for _ in 0..300 {
            s.tick(false, Some(&world));
        }
        let Driver::Compass { angle, .. } = s.sprites[compass].driver else {
            unreachable!()
        };
        assert!((angle - 80f64.to_radians()).abs() < 1e-9, "{angle}");
        assert_eq!(s.frame(compass), 7);
        // Turned to yaw 100 the needle swings back past north: -10 degrees.
        let turned = ItemSpriteWorld {
            yaw: 100.0,
            ..world
        };
        for _ in 0..300 {
            s.tick(false, Some(&turned));
        }
        assert_eq!(s.frame(compass), 31);
    }

    #[test]
    fn frames_wrap_into_the_strip() {
        assert_eq!(frame_of(1.25, 64), 16);
        assert_eq!(frame_of(0.75, 32), 24);
        assert_eq!(frame_of(-0.6, 32), 13);
        assert_eq!(frame_of(f64::NAN, 32), 0);
    }

    fn custom(props: &[(&str, &str)], frames: usize) -> CustomAnimation {
        let props: HashMap<String, String> = props
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        let mut data = Vec::new();
        for f in 0..frames {
            data.extend(std::iter::repeat_n(f as u8, 2 * 2 * 4));
        }
        CustomAnimation::new("minecraft/x.png".into(), (0, 0, 2, 2), data, &props)
    }

    #[test]
    fn custom_animations_step_as_texture_animation_does() {
        // FaZe's inventory: 14 frames, 2 ticks each.
        let mut a = custom(&[("duration", "2")], 14);
        let shown: Vec<_> = (0..6).map(|_| a.tick().map(|p| p[0])).collect();
        assert_eq!(shown, [None, Some(1), None, Some(2), None, Some(3)]);

        // tile.N picks the frames, duration.N their times.
        let mut a = custom(
            &[
                ("tile.0", "3"),
                ("tile.1", " 0 "),
                ("tile.2", "x"),
                ("duration.0", "3"),
            ],
            4,
        );
        let shown: Vec<_> = (0..6).map(|_| a.tick().map(|p| p[0])).collect();
        assert_eq!(shown, [None, None, Some(0), Some(2), Some(3), None]);

        // A frame past the image's end shows nothing.
        let mut a = custom(&[("tile.0", "0"), ("tile.1", "9")], 2);
        assert_eq!(a.tick(), None);
        assert_eq!(a.tick().map(|p| p[0]), Some(0));
    }

    #[test]
    fn packs_bring_their_custom_animations() {
        use crate::resource_packs::PackSource;
        let dir = std::env::temp_dir().join(format!("mc-anim-load-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mc = dir.join("pack/assets/minecraft");
        std::fs::create_dir_all(mc.join("mcpatcher/anim/sub")).unwrap();
        std::fs::create_dir_all(mc.join("textures/gui/container")).unwrap();
        std::fs::create_dir_all(dir.join("default/minecraft/textures/gui")).unwrap();
        let png = |w: u32, h: u32| {
            let mut out = Vec::new();
            image::RgbaImage::from_pixel(w, h, image::Rgba([1, 2, 3, 255]))
                .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
                .unwrap();
            out
        };
        std::fs::write(mc.join("textures/gui/container/inventory.png"), png(64, 64)).unwrap();
        std::fs::write(
            dir.join("default/minecraft/textures/gui/icons.png"),
            png(64, 64),
        )
        .unwrap();
        std::fs::write(mc.join("mcpatcher/anim/inv.png"), png(32, 96)).unwrap();
        std::fs::write(
            mc.join("mcpatcher/anim/inv.properties"),
            "from=./inv.png\nto=textures/gui/container/inventory.png\nx=0\ny=0\nw=32\nh=32\nduration=2\n",
        )
        .unwrap();
        // Scaled to its width: 16 wide makes three 16x16 frames.
        std::fs::write(
            mc.join("mcpatcher/anim/sub/small.properties"),
            "from=~/anim/inv.png\nto=textures/gui/container/inventory.png\nx=48\ny=48\nw=16\nh=16\n",
        )
        .unwrap();
        // The target comes from the default resources, not this pack.
        std::fs::write(
            mc.join("mcpatcher/anim/icons.properties"),
            "from=./inv.png\nto=textures/gui/icons.png\nx=0\ny=0\nw=32\nh=32\n",
        )
        .unwrap();
        // Outside the target, and a frame size the image does not divide.
        std::fs::write(
            mc.join("mcpatcher/anim/outside.properties"),
            "from=./inv.png\nto=textures/gui/container/inventory.png\nx=40\ny=0\nw=32\nh=32\n",
        )
        .unwrap();
        std::fs::write(
            mc.join("mcpatcher/anim/uneven.properties"),
            "from=./inv.png\nto=textures/gui/container/inventory.png\nx=0\ny=0\nw=32\nh=40\n",
        )
        .unwrap();
        std::fs::write(mc.join("mcpatcher/anim/readme.txt"), "not an animation").unwrap();

        let mut assets = Assets::new(dir.join("default")).unwrap();
        assets.set_packs(vec![PackSource::Folder(dir.join("pack"))]);
        let anims = CustomAnimations::load(&assets, false);
        let mut found: Vec<_> = anims
            .0
            .iter()
            .map(|a| (a.target.as_str(), a.x, a.w, a.frames.len()))
            .collect();
        found.sort();
        assert_eq!(
            found,
            [
                ("minecraft/textures/gui/container/inventory.png", 0, 32, 3),
                ("minecraft/textures/gui/container/inventory.png", 48, 16, 3),
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
