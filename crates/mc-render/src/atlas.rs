//! Texture atlas — port of `net.minecraft.client.renderer.texture.TextureMap`.
//!
//! Vanilla stitches every block texture into a single atlas at runtime using
//! `Stitcher`, which packs icons into the smallest power-of-two atlas that
//! fits. Individual texture files are 16×16.
//!
//! This port stitches at startup too, rather than relying on a pre-baked atlas,
//! because 1.7.10 supports resource packs: the atlas must be rebuilt when the
//! set of textures changes.
//!
//! # Differences from vanilla, and why
//!
//! - Every texture gets a cell of the same size (see [`TextureAtlas::build`])
//!   rather than `Stitcher` packing. Mip levels are made as
//!   `TextureAtlasSprite.generateMipmaps` makes them, each 2×2 block of a
//!   cell blended with OptiFine's `Mipmaps.alphaBlend`; a texture drawn at
//!   twice its size gets one extra level, which is the texture itself, so
//!   the levels the GPU picks show what vanilla's would
//!   ([`TextureAtlas::mip_levels`]).
//! - Vanilla stitches with a strict 1px border to avoid bleeding. The same
//!   border is used here.
//! - An animated texture's frames are scaled to the cell like the rest;
//!   [`AtlasAnimations`] plays them (`TextureMap.updateAnimations`), apart
//!   from the atlas the chunk meshers share.

use image::GenericImageView;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Errors produced while building a texture atlas.
#[derive(Debug, thiserror::Error)]
pub enum AtlasError {
    #[error("failed to load texture `{path}`: {source}")]
    Load {
        path: PathBuf,
        source: image::ImageError,
    },
    #[error("texture `{path}` is {w}x{h}, expected a square power-of-two size")]
    BadSize { path: PathBuf, w: u32, h: u32 },
    #[error("too many textures to fit in a {max}x{max} atlas (needed {needed})")]
    TooManyTextures { needed: usize, max: u32 },
    #[error("texture `{name}` was not found in the atlas")]
    MissingTexture { name: String },
}

/// Largest cell size in the atlas grid; see [`TextureAtlas::build`].
pub const MAX_TILE_SIZE: u32 = 32;

/// A frame of an animation's `frames` list (`AnimationFrame`): the frame
/// of the strip it shows, and its own time in ticks if it has one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnimationFrame {
    pub index: u32,
    pub time: Option<u32>,
}

/// The `animation` section of a texture's `.mcmeta`
/// (`AnimationMetadataSection`): the frames in the order they play, and
/// the time of those without their own (`frametime`, 1 by default).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnimationMetadata {
    pub frames: Vec<AnimationFrame>,
    pub frame_time: u32,
}

impl AnimationMetadata {
    /// `getFrameTimeSingle`
    pub fn frame_time_single(&self, i: usize) -> u32 {
        self.frames[i].time.unwrap_or(self.frame_time)
    }

    /// `getFrameIndex`
    pub fn frame_index(&self, i: usize) -> u32 {
        self.frames[i].index
    }

    /// What `TextureAtlasSprite.loadSprite` makes of a section that lists
    /// no frames: the `count` frames of the strip in order, each for the
    /// section's time.
    pub fn every_frame(count: u32, frame_time: u32) -> Self {
        AnimationMetadata {
            frames: (0..count)
                .map(|index| AnimationFrame { index, time: None })
                .collect(),
            frame_time,
        }
    }
}

/// A texture for [`TextureAtlas::build_from`]: its file (for messages),
/// its PNG and the `animation` section of its `.mcmeta`.
pub struct AtlasSource {
    pub path: PathBuf,
    pub png: Vec<u8>,
    /// `Ok(None)` without an animation; `Err` (why) when the metadata does
    /// not read, which makes `TextureMap` leave the texture out.
    pub animation: Result<Option<AnimationMetadata>, String>,
}

/// An animated texture of the atlas: its frames scaled to the cell
/// (`framesTextureData`, `None` for those its metadata does not list) and
/// where it is in its animation.
#[derive(Debug, Clone)]
struct SpriteAnimation {
    name: String,
    tile: u32,
    frames: Vec<Option<Vec<u8>>>,
    meta: AnimationMetadata,
    /// `frameCounter`: the place in the metadata's frames.
    frame_counter: usize,
    /// `tickCounter`
    tick_counter: u32,
    /// The frame in the cell, once it is no longer the strip's first.
    shown: Option<usize>,
}

impl SpriteAnimation {
    /// `TextureAtlasSprite.updateAnimation`: a tick more on the frame and,
    /// once its time is up, the next one. True when the cell is to show
    /// another frame.
    fn tick(&mut self) -> bool {
        self.tick_counter += 1;
        if self.tick_counter < self.meta.frame_time_single(self.frame_counter) {
            return false;
        }
        let prev = self.meta.frame_index(self.frame_counter) as usize;
        self.frame_counter = (self.frame_counter + 1) % self.meta.frames.len();
        self.tick_counter = 0;
        let next = self.meta.frame_index(self.frame_counter) as usize;
        if prev != next && self.frames.get(next).is_some_and(Option::is_some) {
            self.shown = Some(next);
            return true;
        }
        false
    }
}

/// A cell of the atlas to upload: where it is, in pixels, its size and
/// its RGBA pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AtlasCell<'a> {
    pub x: u32,
    pub y: u32,
    pub size: u32,
    pub pixels: &'a [u8],
}

/// The atlas's animated textures (`TextureMap.listAnimatedSprites`), kept
/// apart from the [`TextureAtlas`] the chunk meshers share.
#[derive(Debug, Clone, Default)]
pub struct AtlasAnimations {
    tile_size: u32,
    cols: u32,
    sprites: Vec<SpriteAnimation>,
}

impl AtlasAnimations {
    pub fn len(&self) -> usize {
        self.sprites.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sprites.is_empty()
    }

    /// The animated textures' names.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.sprites.iter().map(|s| s.name.as_str())
    }

    /// `TextureMap.updateAnimations`: a tick for each animated texture
    /// `active` lets play (OptiFine's animation options), giving the cells
    /// whose frame changed.
    pub fn tick(&mut self, mut active: impl FnMut(&str) -> bool) -> Vec<AtlasCell<'_>> {
        let changed: Vec<usize> = self
            .sprites
            .iter_mut()
            .enumerate()
            .filter_map(|(i, s)| (active(&s.name) && s.tick()).then_some(i))
            .collect();
        let this: &Self = self;
        changed
            .into_iter()
            .filter_map(|i| this.cell(&this.sprites[i]))
            .collect()
    }

    /// The cells that show another frame than the strip's first, to put
    /// back after the whole atlas is uploaded again.
    pub fn shown(&self) -> impl Iterator<Item = AtlasCell<'_>> {
        self.sprites.iter().filter_map(|s| self.cell(s))
    }

    fn cell<'a>(&'a self, s: &'a SpriteAnimation) -> Option<AtlasCell<'a>> {
        let pixels = s.frames.get(s.shown?)?.as_deref()?;
        Some(AtlasCell {
            x: (s.tile % self.cols) * self.tile_size,
            y: (s.tile / self.cols) * self.tile_size,
            size: self.tile_size,
            pixels,
        })
    }
}

/// An animated texture while the atlas is built: its strip cut into
/// frames, and the metadata that plays them.
struct Strip {
    frames: Vec<Option<image::RgbaImage>>,
    meta: AnimationMetadata,
}

impl Strip {
    /// `TextureAtlasSprite.loadSprite` with an animation: the strip's
    /// square frames that the metadata lists, or all of them, each for the
    /// section's time. A listed frame past the strip's end is an error.
    fn cut(img: &image::DynamicImage, meta: AnimationMetadata) -> Result<Strip, String> {
        let (w, h) = img.dimensions();
        let count = h / w;
        let frame = |i: u32| img.crop_imm(0, i * w, w, w).to_rgba8();
        if meta.frames.is_empty() {
            if count == 0 {
                return Err(format!("a {w}x{h} image has no frames"));
            }
            return Ok(Strip {
                frames: (0..count).map(|i| Some(frame(i))).collect(),
                meta: AnimationMetadata::every_frame(count, meta.frame_time),
            });
        }
        let mut frames: Vec<Option<image::RgbaImage>> = Vec::new();
        for f in &meta.frames {
            if f.index >= count {
                return Err(format!("invalid frameindex {}", f.index));
            }
            let i = f.index as usize;
            if frames.len() <= i {
                frames.resize(i + 1, None);
            }
            if frames[i].is_none() {
                frames[i] = Some(frame(f.index));
            }
        }
        Ok(Strip { frames, meta })
    }
}

/// `img` resampled to a `size`-square cell, as RGBA bytes: each texture
/// is drawn into the grid's fixed cell size.
fn scale_to_cell(img: &image::RgbaImage, size: u32) -> Vec<u8> {
    let (iw, ih) = img.dimensions();
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        let sy = (y * ih / size).min(ih - 1);
        for x in 0..size {
            let sx = (x * iw / size).min(iw - 1);
            out.extend_from_slice(&img.get_pixel(sx, sy).0);
        }
    }
    out
}

/// Copy a `size`-square cell into an atlas `width` pixels wide at
/// `(ox, oy)`.
fn put_cell(pixels: &mut [u8], width: u32, ox: u32, oy: u32, size: u32, cell: &[u8]) {
    let row = (size * 4) as usize;
    for y in 0..size {
        let dst = (((oy + y) * width + ox) * 4) as usize;
        let src = y as usize * row;
        pixels[dst..dst + row].copy_from_slice(&cell[src..src + row]);
    }
}

/// The stitched RGBA pixel data plus the mapping from texture name to tile.
#[derive(Debug)]
pub struct TextureAtlas {
    /// RGBA8 pixels, `tile_size * cols` wide.
    pub pixels: Vec<u8>,
    pub tile_size: u32,
    pub cols: u32,
    pub rows: u32,
    /// The smallest texture's size before it was scaled to `tile_size`
    /// (`TextureMap`'s `minTexel`).
    pub min_sprite: u32,
    /// Texture name → tile index.
    index: HashMap<String, u32>,
    /// Tile index → name, for debugging.
    names: Vec<String>,
    /// The animated textures, until [`TextureAtlas::take_animations`].
    animations: AtlasAnimations,
}

impl TextureAtlas {
    /// The animated textures, to play outside the shared atlas.
    pub fn take_animations(&mut self) -> AtlasAnimations {
        std::mem::take(&mut self.animations)
    }

    pub fn width(&self) -> u32 {
        self.tile_size * self.cols
    }

    pub fn height(&self) -> u32 {
        self.tile_size * self.rows
    }

    /// Number of stitched tiles.
    pub fn len(&self) -> usize {
        self.names.len()
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    /// Look up a tile index by texture name.
    pub fn tile(&self, name: &str) -> Result<u32, AtlasError> {
        self.index
            .get(name)
            .copied()
            .ok_or_else(|| AtlasError::MissingTexture {
                name: name.to_string(),
            })
    }

    /// Look up a tile index, returning `None` instead of an error.
    pub fn find_tile(&self, name: &str) -> Option<u32> {
        self.index.get(name).copied()
    }

    /// Tile name by index.
    pub fn tile_name(&self, tile: u32) -> Option<&str> {
        self.names.get(tile as usize).map(|s| s.as_str())
    }

    /// Tile grid coordinates.
    #[inline]
    pub fn tile_coords(&self, tile: u32) -> (u32, u32) {
        (tile % self.cols, tile / self.cols)
    }

    /// Normalised UV rect for a tile, in `(u0, v0, u1, v1)` order.
    ///
    /// Inset by half a texel to prevent neighbouring tiles bleeding at the
    /// edges when the sampler filters — the same reason vanilla keeps a border.
    #[inline]
    pub fn tile_uv(&self, tile: u32) -> [f32; 4] {
        let (cx, cy) = self.tile_coords(tile);
        let w = self.width() as f32;
        let h = self.height() as f32;
        let ts = self.tile_size as f32;
        let inset = 0.5 / w.max(h);
        let u0 = (cx as f32 * ts) / w + inset;
        let v0 = (cy as f32 * ts) / h + inset;
        let u1 = ((cx + 1) as f32 * ts) / w - inset;
        let v1 = ((cy + 1) as f32 * ts) / h - inset;
        [u0, v0, u1, v1]
    }

    /// Build an atlas by loading each named texture from `dir`.
    ///
    /// `dir` is the `textures/blocks` directory of an assets tree; each `name`
    /// is resolved as `dir/{name}.png`. Textures that are missing are skipped
    /// rather than failing the whole atlas, so a partial assets tree still
    /// produces a usable result.
    pub fn build<P: AsRef<Path>>(dir: P, names: &[String]) -> Result<Self, AtlasError> {
        let dir = dir.as_ref();
        Self::build_from(names, |name| {
            let path = dir.join(format!("{name}.png"));
            let png = std::fs::read(&path).ok()?;
            Some(AtlasSource {
                path,
                png,
                animation: Ok(None),
            })
        })
    }

    /// Like [`build`](Self::build), reading each texture and its animation
    /// through `load`, so resource packs can supply their own textures.
    pub fn build_from(
        names: &[String],
        mut load: impl FnMut(&str) -> Option<AtlasSource>,
    ) -> Result<Self, AtlasError> {
        // Each texture's first frame, and its strip when it is animated.
        let mut images: Vec<(String, image::RgbaImage, Option<Strip>)> = Vec::new();
        let mut tile_size = 0u32;
        let mut min_sprite = u32::MAX;

        for name in names {
            let Some(AtlasSource {
                path,
                png,
                animation,
            }) = load(name)
            else {
                tracing::debug!("texture not found, skipping: {name}");
                continue;
            };
            let img = image::load_from_memory(&png).map_err(|source| AtlasError::Load {
                path: path.clone(),
                source,
            })?;
            let (w, h) = img.dimensions();
            if !w.is_power_of_two() {
                return Err(AtlasError::BadSize { path, w, h });
            }

            let (first, strip) = match animation {
                // TextureMap.loadTextureAtlas: "Unable to parse metadata
                // from …", and the texture is left out.
                Err(e) => {
                    tracing::error!("Unable to parse metadata from {}: {e}", path.display());
                    continue;
                }
                // An animated texture is a vertical strip of square frames
                // (lava_flow.png is 32x512: 16 frames of 32x32), played by
                // AtlasAnimations. Its cell starts with the strip's first
                // frame, which TextureMap uploads when it stitches.
                Ok(Some(meta)) => match Strip::cut(&img, meta) {
                    Ok(strip) => (img.crop_imm(0, 0, w, w).to_rgba8(), Some(strip)),
                    Err(e) => {
                        tracing::error!("Unable to parse metadata from {}: {e}", path.display());
                        continue;
                    }
                },
                // A strip without an animation: this port shows its first
                // frame.
                Ok(None) if w != h => {
                    if h % w != 0 {
                        return Err(AtlasError::BadSize { path, w, h });
                    }
                    tracing::debug!(
                        "strip without an animation {} ({}x{}): using frame 0",
                        path.display(),
                        w,
                        h
                    );
                    (img.crop_imm(0, 0, w, w).to_rgba8(), None)
                }
                Ok(None) => (img.to_rgba8(), None),
            };

            tile_size = tile_size.max(w);
            min_sprite = min_sprite.min(w);
            images.push((name.clone(), first, strip));
        }

        if images.is_empty() {
            return Ok(Self {
                pixels: vec![0u8; 4],
                tile_size: 1,
                cols: 1,
                rows: 1,
                min_sprite: 1,
                index: HashMap::new(),
                names: Vec::new(),
                animations: AtlasAnimations::default(),
            });
        }

        // Every tile shares one cell size. Vanilla's Stitcher packs sprites
        // of mixed sizes; a uniform grid would let a single high-resolution
        // texture (this tree ships a 64-px fire) quadruple the atlas, so
        // larger textures are resampled to MAX_TILE_SIZE. 32 keeps the
        // double-resolution liquid flow textures exact.
        let tile_size = tile_size.min(MAX_TILE_SIZE);

        // Vanilla keeps the atlas square and a power of two. Choose the
        // smallest square that fits all tiles.
        let max_side = 4096u32;
        let per_row = max_side / tile_size;
        let max_tiles = (per_row * per_row) as usize;
        if images.len() > max_tiles {
            return Err(AtlasError::TooManyTextures {
                needed: images.len(),
                max: max_side,
            });
        }

        // Vanilla keeps the block atlas square, so rows always equals cols.
        let cols = ((images.len() as f64).sqrt().ceil() as u32)
            .max(1)
            .next_power_of_two();
        let rows = cols;

        let width = tile_size * cols;
        let height = tile_size * rows;
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        let mut index = HashMap::new();
        let mut names = Vec::with_capacity(images.len());
        let mut animations = AtlasAnimations {
            tile_size,
            cols,
            sprites: Vec::new(),
        };

        for (i, (name, first, strip)) in images.into_iter().enumerate() {
            let tile = i as u32;
            let (cx, cy) = (tile % cols, tile / cols);

            // Scale up if this texture is smaller than the largest one,
            // matching vanilla's behaviour of rendering into a fixed tile size.
            let cell = scale_to_cell(&first, tile_size);
            put_cell(
                &mut pixels,
                width,
                cx * tile_size,
                cy * tile_size,
                tile_size,
                &cell,
            );
            if let Some(Strip { frames, meta }) = strip {
                animations.sprites.push(SpriteAnimation {
                    name: name.clone(),
                    tile,
                    frames: frames
                        .iter()
                        .map(|f| f.as_ref().map(|f| scale_to_cell(f, tile_size)))
                        .collect(),
                    meta,
                    frame_counter: 0,
                    tick_counter: 0,
                    shown: None,
                });
            }

            index.insert(name.clone(), tile);
            names.push(name);
        }

        Ok(Self {
            pixels,
            tile_size,
            cols,
            rows,
            min_sprite,
            index,
            names,
            animations,
        })
    }

    /// An atlas with no tiles, for use before assets are loaded.
    ///
    /// This is a placeholder, not a fallback: rendering with it produces
    /// untextured geometry, and the client logs when it is used.
    pub fn empty_placeholder() -> Self {
        Self {
            pixels: vec![255u8; 4],
            tile_size: 1,
            cols: 1,
            rows: 1,
            min_sprite: 1,
            index: HashMap::new(),
            names: Vec::new(),
            animations: AtlasAnimations::default(),
        }
    }

    /// Rebuild an atlas from its parts.
    ///
    /// Used to populate a thread-local copy for the mesher, which needs name →
    /// tile lookups without owning the atlas.
    pub fn from_parts(
        pixels: Vec<u8>,
        tile_size: u32,
        cols: u32,
        rows: u32,
        names: Vec<String>,
    ) -> Self {
        let index = names
            .iter()
            .enumerate()
            .map(|(i, n)| (n.clone(), i as u32))
            .collect();
        Self {
            pixels,
            tile_size,
            cols,
            rows,
            min_sprite: tile_size,
            index,
            names,
            animations: AtlasAnimations::default(),
        }
    }

    /// The tile names in index order.
    pub fn tile_names_cloned(&self) -> Vec<String> {
        self.names.clone()
    }

    /// How many mip levels below the full-size atlas `GameSettings.mipmapLevels`
    /// asks for: vanilla's count, which `TextureMap.loadTextureAtlas` drops
    /// to fit the smallest texture, plus one level per doubling the grid
    /// scaled the smallest textures up by (those levels hold the textures
    /// at their own size).
    pub fn mip_levels(&self, mipmap_levels: u32) -> u32 {
        if mipmap_levels == 0 {
            return 0;
        }
        let log2 = |v: u32| 31 - v.max(1).leading_zeros();
        let smallest = self.min_sprite.min(self.tile_size);
        mipmap_levels.min(log2(self.min_sprite)) + log2(self.tile_size) - log2(smallest)
    }

    /// The RGBA pixels of mip levels 1 to `levels`, each half the size of the
    /// one before: `TextureUtil.generateMipmapData` with OptiFine's
    /// `Mipmaps.alphaBlend` of each 2×2 block. Cells are powers of two on a
    /// power-of-two grid, so no block straddles two textures and this is
    /// the per-texture generation vanilla does.
    pub fn mipmaps(&self, levels: u32) -> Vec<Vec<u8>> {
        mip_chain(
            &self.pixels,
            self.width(),
            self.height(),
            self.tile_size,
            levels,
        )
    }
}

/// The mip levels of one `size`-square cell, as [`TextureAtlas::mipmaps`]
/// makes them for the whole atlas: an animated texture's frame with its
/// own mipmaps (`TextureUtil.uploadTextureMipmap`).
pub fn cell_mipmaps(pixels: &[u8], size: u32, levels: u32) -> Vec<Vec<u8>> {
    mip_chain(pixels, size, size, size, levels)
}

/// Up to `levels` mip levels of `w`×`h` RGBA pixels made of `cell`-square
/// textures, each level half the one before, while a cell is two pixels or
/// more.
fn mip_chain(base: &[u8], w: u32, h: u32, cell: u32, levels: u32) -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = Vec::new();
    let (mut w, mut h, mut cell) = (w, h, cell);
    for _ in 0..levels {
        if cell < 2 {
            break;
        }
        let prev = out.last().map_or(base, Vec::as_slice);
        let px = |x: u32, y: u32| {
            let i = ((y * w + x) * 4) as usize;
            let p = &prev[i..i + 4];
            (p[3] as u32) << 24 | (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32
        };
        let (nw, nh) = (w / 2, h / 2);
        let mut next = vec![0u8; (nw * nh * 4) as usize];
        for y in 0..nh {
            for x in 0..nw {
                let c = alpha_blend4(
                    px(2 * x, 2 * y),
                    px(2 * x + 1, 2 * y),
                    px(2 * x, 2 * y + 1),
                    px(2 * x + 1, 2 * y + 1),
                );
                let i = ((y * nw + x) * 4) as usize;
                next[i..i + 4].copy_from_slice(&[
                    (c >> 16) as u8,
                    (c >> 8) as u8,
                    c as u8,
                    (c >> 24) as u8,
                ]);
            }
        }
        out.push(next);
        (w, h, cell) = (nw, nh, cell / 2);
    }
    out
}

/// OptiFine's `Mipmaps.alphaBlend` of four ARGB pixels: the first two
/// blended, the last two blended, and the results blended.
fn alpha_blend4(c1: u32, c2: u32, c3: u32, c4: u32) -> u32 {
    alpha_blend(alpha_blend(c1, c2), alpha_blend(c3, c4))
}

/// OptiFine's `Mipmaps.alphaBlend` of two ARGB pixels: the colours weighted
/// by alpha and the alphas averaged; a transparent pixel takes the other's
/// colour and halves the alpha.
fn alpha_blend(mut c1: u32, mut c2: u32) -> u32 {
    let (mut a1, mut a2) = (c1 >> 24, c2 >> 24);
    let mut ax = (a1 + a2) / 2;
    if a1 == 0 && a2 == 0 {
        a1 = 1;
        a2 = 1;
    } else {
        if a1 == 0 {
            c1 = c2;
            ax /= 2;
        }
        if a2 == 0 {
            c2 = c1;
            ax /= 2;
        }
    }
    let ch = |s: u32| (((c1 >> s) & 255) * a1 + ((c2 >> s) & 255) * a2) / (a1 + a2);
    ax << 24 | ch(16) << 16 | ch(8) << 8 | ch(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};
    use std::fs;

    fn write_png(dir: &Path, name: &str, size: u32, color: Rgba<u8>) {
        let mut img = RgbaImage::new(size, size);
        for p in img.pixels_mut() {
            *p = color;
        }
        img.save(dir.join(format!("{name}.png"))).unwrap();
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mc_atlas_{tag}"));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn builds_atlas_from_png_files() {
        let dir = temp_dir("basic");
        write_png(&dir, "stone", 16, Rgba([128, 128, 128, 255]));
        write_png(&dir, "dirt", 16, Rgba([134, 96, 67, 255]));

        let names = vec!["stone".to_string(), "dirt".to_string()];
        let atlas = TextureAtlas::build(&dir, &names).unwrap();

        assert_eq!(atlas.len(), 2);
        assert_eq!(atlas.tile_size, 16);
        assert_eq!(atlas.tile("stone").unwrap(), 0);
        assert_eq!(atlas.tile("dirt").unwrap(), 1);
        // Square power-of-two atlas.
        assert_eq!(atlas.width(), atlas.height());
        assert!(atlas.width().is_power_of_two());
        assert_eq!(
            atlas.pixels.len(),
            (atlas.width() * atlas.height() * 4) as usize
        );
    }

    #[test]
    fn missing_textures_are_skipped_not_fatal() {
        let dir = temp_dir("missing");
        write_png(&dir, "stone", 16, Rgba([1, 2, 3, 255]));
        let names = vec!["stone".to_string(), "does_not_exist".to_string()];
        let atlas = TextureAtlas::build(&dir, &names).unwrap();
        assert_eq!(atlas.len(), 1);
        assert!(atlas.find_tile("does_not_exist").is_none());
        assert!(atlas.tile("does_not_exist").is_err());
    }

    #[test]
    fn empty_texture_list_produces_empty_atlas() {
        let dir = temp_dir("empty");
        let atlas = TextureAtlas::build(&dir, &[]).unwrap();
        assert!(atlas.is_empty());
    }

    #[test]
    fn non_power_of_two_is_rejected() {
        let dir = temp_dir("badsize");
        let img = RgbaImage::new(17, 16);
        img.save(dir.join("weird.png")).unwrap();
        let names = vec!["weird".to_string()];
        let err = TextureAtlas::build(&dir, &names).unwrap_err();
        assert!(matches!(err, AtlasError::BadSize { w: 17, h: 16, .. }));
    }

    #[test]
    fn mixed_sizes_are_scaled_to_the_largest() {
        let dir = temp_dir("mixed");
        write_png(&dir, "small", 16, Rgba([255, 0, 0, 255]));
        write_png(&dir, "big", 32, Rgba([0, 255, 0, 255]));
        let names = vec!["small".to_string(), "big".to_string()];
        let atlas = TextureAtlas::build(&dir, &names).unwrap();
        assert_eq!(atlas.tile_size, 32);
        assert_eq!(atlas.len(), 2);
    }

    #[test]
    fn tile_uv_is_within_unit_range() {
        let dir = temp_dir("uv");
        for n in ["a", "b", "c", "d", "e"] {
            write_png(&dir, n, 16, Rgba([9, 9, 9, 255]));
        }
        let names: Vec<String> = ["a", "b", "c", "d", "e"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let atlas = TextureAtlas::build(&dir, &names).unwrap();

        for t in 0..atlas.len() as u32 {
            let [u0, v0, u1, v1] = atlas.tile_uv(t);
            assert!(
                (0.0..=1.0).contains(&u0) && (0.0..=1.0).contains(&u1),
                "u out of range"
            );
            assert!(
                (0.0..=1.0).contains(&v0) && (0.0..=1.0).contains(&v1),
                "v out of range"
            );
            assert!(u0 < u1, "u0 must be left of u1");
            assert!(v0 < v1, "v0 must be above v1");
        }
    }

    #[test]
    fn tile_uvs_do_not_overlap() {
        let dir = temp_dir("overlap");
        for n in ["a", "b", "c", "d"] {
            write_png(&dir, n, 16, Rgba([7, 7, 7, 255]));
        }
        let names: Vec<String> = ["a", "b", "c", "d"].iter().map(|s| s.to_string()).collect();
        let atlas = TextureAtlas::build(&dir, &names).unwrap();
        // Distinct tiles must occupy distinct UV rectangles.
        let a = atlas.tile_uv(atlas.tile("a").unwrap());
        let b = atlas.tile_uv(atlas.tile("b").unwrap());
        assert_ne!(a, b);
        assert!(a[2] <= b[0] || b[2] <= a[0] || a[3] <= b[1] || b[3] <= a[1]);
    }

    #[test]
    fn tile_coords_are_consistent() {
        let dir = temp_dir("coords");
        for n in ["a", "b", "c", "d", "e"] {
            write_png(&dir, n, 16, Rgba([5, 5, 5, 255]));
        }
        let names: Vec<String> = ["a", "b", "c", "d", "e"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let atlas = TextureAtlas::build(&dir, &names).unwrap();
        for t in 0..atlas.len() as u32 {
            let (cx, cy) = atlas.tile_coords(t);
            assert_eq!(cy * atlas.cols + cx, t);
        }
    }

    #[test]
    fn animated_texture_strip_uses_the_first_frame() {
        // lava_flow.png is 32x512: 16 stacked frames of 32x32.
        let dir = temp_dir("animated");
        let mut img = RgbaImage::new(32, 512);
        for p in img.pixels_mut() {
            *p = Rgba([255, 0, 0, 255]);
        }
        // Mark frame 0 distinctly so we can confirm it is the one used.
        for y in 0..32 {
            for x in 0..32 {
                img.put_pixel(x, y, Rgba([0, 255, 0, 255]));
            }
        }
        img.save(dir.join("lava_flow.png")).unwrap();

        let names = vec!["lava_flow".to_string()];
        let atlas = TextureAtlas::build(&dir, &names).unwrap();
        assert_eq!(atlas.len(), 1);
        assert_eq!(atlas.tile_size, 32, "tile is one frame, not the strip");

        // The stitched tile must be the green frame 0, not a red later frame.
        let first = &atlas.pixels[0..4];
        assert_eq!(first, &[0, 255, 0, 255], "expected frame 0");
    }

    /// A `size`-wide strip whose frame `i` is filled with grey level `i`.
    fn strip_png(size: u32, frames: u32) -> Vec<u8> {
        let mut img = RgbaImage::new(size, size * frames);
        for (_, y, p) in img.enumerate_pixels_mut() {
            *p = Rgba([(y / size) as u8, 0, 0, 255]);
        }
        let mut png = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        png
    }

    fn animated(png: Vec<u8>, meta: Result<Option<AnimationMetadata>, String>) -> TextureAtlas {
        let names = vec!["anim".to_string()];
        TextureAtlas::build_from(&names, |_| {
            Some(AtlasSource {
                path: "anim.png".into(),
                png: png.clone(),
                animation: meta.clone(),
            })
        })
        .unwrap()
    }

    fn frame(index: u32, time: Option<u32>) -> AnimationFrame {
        AnimationFrame { index, time }
    }

    #[test]
    fn an_animation_plays_its_frames_for_their_times() {
        // water_still-like: frames 1 (for 2 ticks), 0 and 3, 3 ticks each
        // otherwise.
        let meta = AnimationMetadata {
            frames: vec![frame(1, Some(2)), frame(0, None), frame(3, None)],
            frame_time: 3,
        };
        let mut atlas = animated(strip_png(16, 4), Ok(Some(meta)));
        assert_eq!(atlas.tile_size, 16, "the cell holds one frame");
        // TextureMap uploads the strip's first frame when it stitches.
        assert_eq!(atlas.pixels[0], 0);
        let mut anims = atlas.take_animations();
        assert_eq!(anims.names().collect::<Vec<_>>(), ["anim"]);
        assert!(atlas.take_animations().is_empty(), "taken once");

        let mut shown = Vec::new();
        for _ in 0..12 {
            let cells = anims.tick(|_| true);
            shown.push(cells.first().map(|c| (c.x, c.y, c.size, c.pixels[0])));
        }
        let at = |grey| Some((0, 0, 16, grey));
        assert_eq!(
            shown,
            [
                None,  // frame 1's first tick
                at(0), // its second: on to frame 0
                None,
                None,
                at(3), // three ticks on frame 0, then 3
                None,
                None,
                at(1), // three on 3, then back to 1
                None,
                at(0),
                None,
                None,
            ]
        );
        assert_eq!(anims.shown().map(|c| c.pixels[0]).collect::<Vec<_>>(), [0]);
    }

    #[test]
    fn a_section_without_frames_plays_the_whole_strip() {
        let meta = AnimationMetadata {
            frames: Vec::new(),
            frame_time: 2,
        };
        let mut anims = animated(strip_png(16, 3), Ok(Some(meta))).take_animations();
        let greys: Vec<_> = (0..8)
            .map(|_| anims.tick(|_| true).first().map(|c| c.pixels[0]))
            .collect();
        assert_eq!(
            greys,
            [None, Some(1), None, Some(2), None, Some(0), None, Some(1)]
        );
    }

    #[test]
    fn a_stopped_animation_keeps_its_frame() {
        let meta = AnimationMetadata::every_frame(4, 1);
        let mut anims = animated(strip_png(16, 4), Ok(Some(meta))).take_animations();
        assert_eq!(anims.tick(|_| true)[0].pixels[0], 1);
        // OptiFine's options: an animation turned off neither ticks nor
        // goes back to its first frame.
        assert!(anims.tick(|name| name != "anim").is_empty());
        assert_eq!(anims.shown().next().unwrap().pixels[0], 1);
        assert_eq!(anims.tick(|_| true)[0].pixels[0], 2);
    }

    #[test]
    fn frames_are_scaled_to_the_cell() {
        let names = vec!["big".to_string(), "anim".to_string()];
        let big = {
            let img = RgbaImage::from_pixel(32, 32, Rgba([9, 9, 9, 255]));
            let mut png = Vec::new();
            img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
                .unwrap();
            png
        };
        let strip = strip_png(16, 2);
        let mut atlas = TextureAtlas::build_from(&names, |name| {
            Some(AtlasSource {
                path: format!("{name}.png").into(),
                png: if name == "big" {
                    big.clone()
                } else {
                    strip.clone()
                },
                animation: Ok((name == "anim").then(|| AnimationMetadata::every_frame(2, 1))),
            })
        })
        .unwrap();
        assert_eq!(atlas.tile_size, 32);
        let mut anims = atlas.take_animations();
        let cells = anims.tick(|_| true);
        assert_eq!((cells[0].x, cells[0].y, cells[0].size), (32, 0, 32));
        assert_eq!(cells[0].pixels.len(), 32 * 32 * 4);
        assert!(cells[0].pixels.chunks(4).all(|p| p == [1, 0, 0, 255]));
    }

    #[test]
    fn bad_metadata_leaves_the_texture_out() {
        // A listed frame past the end of the strip ("invalid frameindex").
        let past = AnimationMetadata {
            frames: vec![frame(0, None), frame(2, None)],
            frame_time: 1,
        };
        let atlas = animated(strip_png(16, 2), Ok(Some(past)));
        assert!(atlas.find_tile("anim").is_none());
        // A section that does not read.
        let atlas = animated(strip_png(16, 2), Err("Invalid frame time".into()));
        assert!(atlas.find_tile("anim").is_none());
        // An animated strip need not be a whole number of frames.
        let ok = AnimationMetadata::every_frame(1, 1);
        let mut img = RgbaImage::new(16, 40);
        img.put_pixel(0, 0, Rgba([5, 0, 0, 255]));
        let mut png = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let mut atlas = animated(png, Ok(Some(ok)));
        assert_eq!(atlas.find_tile("anim"), Some(0));
        assert_eq!(atlas.take_animations().len(), 1);
    }

    #[test]
    fn a_cell_mipmaps_like_the_atlas() {
        let dir = temp_dir("cellmips");
        let mut img = RgbaImage::new(16, 16);
        for (x, y, p) in img.enumerate_pixels_mut() {
            *p = Rgba([
                (x * 16) as u8,
                (y * 16) as u8,
                7,
                if x < 4 { 0 } else { 255 },
            ]);
        }
        img.save(dir.join("one.png")).unwrap();
        let atlas = TextureAtlas::build(&dir, &["one".to_string()]).unwrap();
        assert_eq!((atlas.cols, atlas.rows), (1, 1));
        let levels = atlas.mip_levels(4);
        assert_eq!(
            cell_mipmaps(&atlas.pixels, atlas.tile_size, levels),
            atlas.mipmaps(levels)
        );
    }

    #[test]
    fn non_multiple_height_is_still_rejected() {
        // 32x100 is not a whole number of frames, so it stays an error.
        let dir = temp_dir("badstrip");
        let img = RgbaImage::new(32, 100);
        img.save(dir.join("weird.png")).unwrap();
        let names = vec!["weird".to_string()];
        let err = TextureAtlas::build(&dir, &names).unwrap_err();
        assert!(matches!(err, AtlasError::BadSize { w: 32, h: 100, .. }));
    }

    #[test]
    fn alpha_blend_weights_colour_by_alpha() {
        // Opaque red and opaque blue average.
        assert_eq!(alpha_blend(0xFFFF0000, 0xFF0000FF), 0xFF7F007F);
        // A transparent pixel takes the other's colour and halves the
        // averaged alpha.
        assert_eq!(alpha_blend(0xFF20A040, 0x00FFFFFF), 0x3F20A040);
        assert_eq!(alpha_blend(0x00FFFFFF, 0x8020A040), 0x2020A040);
        // Two transparent ones average their colours and stay transparent.
        assert_eq!(alpha_blend(0x00000000, 0x00FEFEFE), 0x007F7F7F);
        // A half-transparent pixel counts for less.
        assert_eq!(alpha_blend(0xFF000000, 0x55FFFFFF), 0xAA3F3F3F);
    }

    #[test]
    fn mip_levels_follow_the_setting_and_the_smallest_texture() {
        let dir = temp_dir("miplevels");
        write_png(&dir, "small", 16, Rgba([255, 0, 0, 255]));
        write_png(&dir, "big", 32, Rgba([0, 255, 0, 255]));
        let names = vec!["small".to_string(), "big".to_string()];
        let atlas = TextureAtlas::build(&dir, &names).unwrap();
        assert_eq!(atlas.min_sprite, 16);
        assert_eq!(atlas.mip_levels(0), 0, "mipmaps off");
        // Vanilla's levels for 16-px textures, plus one for the 32-px cells.
        assert_eq!(atlas.mip_levels(4), 5);
        assert_eq!(atlas.mip_levels(2), 3);
        // TextureMap drops the levels to what the smallest texture allows.
        assert_eq!(atlas.mip_levels(9), 5);
    }

    #[test]
    fn mipmaps_halve_each_cell_without_bleeding() {
        let dir = temp_dir("mipmaps");
        // A cell half transparent, half opaque green; and a solid red cell.
        let mut img = RgbaImage::new(16, 16);
        for (x, _, p) in img.enumerate_pixels_mut() {
            *p = if x < 8 {
                Rgba([0, 0, 0, 0])
            } else {
                Rgba([0, 200, 0, 255])
            };
        }
        img.save(dir.join("half.png")).unwrap();
        write_png(&dir, "red", 16, Rgba([255, 0, 0, 255]));
        let names = vec!["half".to_string(), "red".to_string()];
        let atlas = TextureAtlas::build(&dir, &names).unwrap();
        let mips = atlas.mipmaps(atlas.mip_levels(4));
        assert_eq!(mips.len(), 4);
        for (k, m) in mips.iter().enumerate() {
            let w = atlas.width() >> (k + 1);
            assert_eq!(m.len(), (w * (atlas.height() >> (k + 1)) * 4) as usize);
        }
        // Level 1: the red cell stays red to its edge, next to the green.
        let l1 = &mips[0];
        let w1 = atlas.width() / 2;
        let at = |m: &[u8], w: u32, x: u32, y: u32| {
            let i = ((y * w + x) * 4) as usize;
            [m[i], m[i + 1], m[i + 2], m[i + 3]]
        };
        assert_eq!(at(l1, w1, 8, 0), [255, 0, 0, 255]);
        assert_eq!(at(l1, w1, 7, 0), [0, 200, 0, 255]);
        assert_eq!(at(l1, w1, 0, 0), [0, 0, 0, 0]);
        // Level 4, one pixel per cell: transparent and opaque halves give
        // the green at a quarter alpha.
        let l4 = &mips[3];
        let w4 = atlas.width() / 16;
        assert_eq!(at(l4, w4, 0, 0), [0, 200, 0, 63]);
        assert_eq!(at(l4, w4, 1, 0), [255, 0, 0, 255]);
    }
}
