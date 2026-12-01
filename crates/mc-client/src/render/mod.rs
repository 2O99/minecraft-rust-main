//! Drawing the game world around the terrain: the camera
//! (`EntityRenderer.setupCameraTransform`), entities (`RenderManager`,
//! `RenderPlayer`, `RenderItem`), tile entities with a renderer of their
//! own (`TileEntityRendererDispatcher`), the first-person hand (`ItemRenderer`),
//! the block outline and damage overlay (`RenderGlobal`), particles
//! (`EffectRenderer`) and rain and snow (`EntityRenderer.renderRainSnow`).
//!
//! Everything here is recorded into [`Tess`] lists, which the renderer
//! draws between and after the terrain passes in vanilla's order.

pub mod camera;
pub mod custom_sky;
pub mod fire;
pub mod fog;
pub mod hand;
pub mod items;
pub mod overlays;
pub mod player;
pub mod projectile;
pub mod shadow;
pub mod sky;
pub mod tile_entity;
pub mod weather;

#[cfg(test)]
mod fight_bench;

use crate::assets::Assets;
use crate::entity::Entity;
use crate::entity::projectile::Projectile;
use crate::game::Game;
use crate::gui::{Gpu, Textures};
use glam::{DVec3, Vec3};
use mc_render::tess::{AlphaTest, Fog, TessBlend, TessState};
use mc_render::{ChunkMesher, Tess, TextureAtlas, TextureId, View, lightmap_rgb_flash};

/// What the entity renderers need besides the game state: textures and the
/// light curve of the moment.
pub struct RenderCtx<'a> {
    pub gpu: Gpu<'a>,
    pub assets: &'a Assets,
    pub textures: &'a mut Textures,
    /// `TextureMap.locationBlocksTexture`
    pub atlas: &'a TextureAtlas,
    pub atlas_texture: TextureId,
    /// `ColorizerGrass.getGrassColor(0.5, 1.0)` (inventory tint).
    pub grass: u32,
    /// `ColorizerFoliage.getFoliageColor(0.5, 1.0)`
    pub foliage: u32,
    /// `World.getSunBrightness`
    pub sun_brightness: f32,
    /// `GameSettings.gammaSetting`
    pub gamma: f32,
    /// `World.lastLightningBolt > 0`: the sky light is not dimmed by the sun.
    pub sky_flash: bool,
    /// `getNightVisionBrightness` while the player has night vision, else 0.
    pub night_vision: f32,
    /// `Minecraft.getSystemTime()`
    pub now_ms: i64,
    /// `RenderManager.getFontRenderer()`, for name tags.
    pub font: Option<&'a mc_render::VanillaFont>,
    /// OptiFine's Show Capes (`Config.isShowCapes`).
    pub show_capes: bool,
    /// CheatBreaker's Enchantment Glint mod.
    pub glint: crate::cb::glint::GlintMod,
    /// CheatBreaker's Hit Color mod.
    pub hit_color: crate::cb::hit_color::HitColorMod,
    /// The cape, wings and emote the player on this client wears.
    pub cosmetics: crate::cb::cosmetics::Worn,
    /// What the other players of the port wear, by their name's key.
    pub others: std::collections::HashMap<String, crate::cb::cosmetics::Worn>,
}

/// The lightmap colours [`RenderCtx::light`] has worked out, for the
/// settings in `key` (sun brightness, gamma, lightning flash, night vision).
struct LightmapCache {
    key: Option<[u32; 4]>,
    /// One bit for each `(block, sky)` pair in `rgb`.
    known: [u64; 4],
    rgb: [[f32; 3]; 256],
}

thread_local! {
    static LIGHTMAP: std::cell::RefCell<LightmapCache> = const {
        std::cell::RefCell::new(LightmapCache {
            key: None,
            known: [0; 4],
            rgb: [[0.0; 3]; 256],
        })
    };
}

/// [`lightmap_rgb_flash`] through [`LIGHTMAP`].
fn cached_light(light: (u8, u8), sun: f32, gamma: f32, flash: bool, night_vision: f32) -> [f32; 3] {
    let (block, sky) = (light.0.min(15), light.1.min(15));
    let key = [
        sun.to_bits(),
        gamma.to_bits(),
        flash as u32,
        night_vision.to_bits(),
    ];
    LIGHTMAP.with_borrow_mut(|m| {
        if m.key != Some(key) {
            m.key = Some(key);
            m.known = [0; 4];
        }
        let i = block as usize * 16 + sky as usize;
        if m.known[i / 64] & (1 << (i % 64)) == 0 {
            m.known[i / 64] |= 1 << (i % 64);
            m.rgb[i] = lightmap_rgb_flash(block, sky, sun, gamma, flash, night_vision);
        }
        m.rgb[i]
    })
}

impl RenderCtx<'_> {
    /// `TextureManager.bindTexture(new ResourceLocation(path))`
    pub fn texture(&mut self, resource: &str) -> (TextureId, u32, u32) {
        self.textures
            .get_sized(&mut self.gpu, self.assets, resource)
    }

    /// A player's skin or cape by its location (`skins/<hash>`,
    /// `capeof/<name>`): the downloaded image once there is one, else
    /// `ThreadDownloadImageData`'s fallback, steve's skin.
    pub fn player_texture(&mut self, location: Option<&str>) -> TextureId {
        match location.and_then(|l| self.textures.dynamic(l)) {
            Some(t) => t,
            None => self.texture(player::STEVE).0,
        }
    }

    /// The lightmap colour for a `(block, sky)` light pair
    /// (`OpenGlHelper.setLightmapTextureCoords`).
    ///
    /// Each pair is worked out once for the lightmap's settings of the
    /// moment: every particle asks for four of them each frame (a fight's
    /// crits number in the hundreds), nearly always the same few.
    pub fn light(&self, light: (u8, u8)) -> [f32; 3] {
        cached_light(
            light,
            self.sun_brightness,
            self.gamma,
            self.sky_flash,
            self.night_vision,
        )
    }

    /// The lightmap colour at fractional `(block, sky)` levels: the
    /// lightmap texture is sampled with `GL_LINEAR`, so a coordinate
    /// between texels blends the four around it.
    pub fn light_lerp(&self, block: f32, sky: f32) -> [f32; 3] {
        let (b0, s0) = (block.floor(), sky.floor());
        let (fb, fs) = (block - b0, sky - s0);
        let at = |b: f32, s: f32| {
            let level = |v: f32| (v as i32).clamp(0, 15) as u8;
            self.light((level(b), level(s)))
        };
        let (c00, c10) = (at(b0, s0), at(b0 + 1.0, s0));
        let (c01, c11) = (at(b0, s0 + 1.0), at(b0 + 1.0, s0 + 1.0));
        std::array::from_fn(|i| {
            let lo = c00[i] + (c10[i] - c00[i]) * fb;
            let hi = c01[i] + (c11[i] - c01[i]) * fb;
            lo + (hi - lo) * fs
        })
    }

    /// The atlas UV rectangle of a block texture.
    pub fn block_uv(&self, icon: &str) -> Option<[f32; 4]> {
        self.atlas.find_tile(icon).map(|t| self.atlas.tile_uv(t))
    }
}

/// Per-frame render settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SceneOpts {
    /// `Timer.renderPartialTicks`
    pub partial: f32,
    /// `GameSettings.thirdPersonView`: 0 first person, 1 behind, 2 front.
    pub third_person: u8,
    /// `GameSettings.fovSetting`, degrees.
    pub fov: f32,
    /// OptiFine's Dynamic FOV: sprinting and flying widen the view.
    pub dynamic_fov: bool,
    pub view_bobbing: bool,
    /// `renderDistanceChunks`
    pub render_distance: i32,
    /// `farPlaneDistance` (the render distance cut by OptiFine's fog).
    pub far_plane: f32,
    /// The world is the End: the far clipping distance is 256.
    pub the_end: bool,
    pub fancy_graphics: bool,
    /// The chunks' `RenderBlocks` settings (CheatBreaker's Clear Glass
    /// among them), which `RenderGlobal.renderBlocksRg` shares and draws
    /// the block-damage overlay with.
    pub mesher: ChunkMesher,
    /// `GameSettings.hideGUI` (F1).
    pub hide_gui: bool,
    /// Display size in pixels.
    pub target: (u32, u32),
    /// The world's `GL_FOG` settings, or `None` while it is off (OptiFine's
    /// Fog: OFF).
    pub fog: Option<Fog>,
    /// OptiFine's zoom (`Config.zoomMode`): a quarter of the field of view.
    pub zoom: bool,
    /// The FPS Boost's "Entity Distance" and "Tile Entity Distance", in
    /// blocks (0: no limit).
    pub entity_distance: f32,
    pub tile_entity_distance: f32,
    /// CheatBreaker's "Hide Moving Arrows" and "Hide Grounded Arrows"
    /// (`RenderArrow.cancelRendering`).
    pub hide_moving_arrows: bool,
    pub hide_grounded_arrows: bool,
    /// CheatBreaker's "Hide Stuck Arrows"
    /// (`RendererLivingEntity.renderArrowsStuckInEntity`).
    pub hide_stuck_arrows: bool,
    /// CheatBreaker's "Entity Shadows" (`Render.doRenderShadowAndFire`),
    /// drawn whatever `fancy_graphics` says.
    pub entity_shadows: bool,
    /// The fire on burning entities (`doRenderShadowAndFire`): Pack
    /// Tweaks' "Fire on Entities" while the mod is on, else always.
    pub fire_on_entities: bool,
    /// OptiFine's sky, sun, moon, stars and clouds switches.
    pub sky: sky::SkyOptions,
    /// CheatBreaker's Perspective mod: its bobbing and hurt camera.
    pub perspective: crate::cb::perspective::PerspectiveMod,
    /// CheatBreaker's Pack Tweaks: the first-person fire and dropped items.
    pub pack_tweaks: crate::cb::pack_tweaks::PackTweaks,
    /// Drag to Look's camera while it is on (`ModuleDragToLook.enabled`):
    /// the view turns with it instead of the player.
    pub free_look: Option<crate::cb::perspective::Look>,
    /// The Nametag mod's look (vanilla's while it is off).
    pub nametag: crate::cb::mods::nametag::NametagStyle,
    /// The Block Overlay mod while it is on.
    pub block_overlay: Option<crate::cb::mods::block_overlay::BlockOverlay>,
    /// The Hitbox mod while it is on.
    pub hitbox: Option<crate::cb::mods::hitbox::Hitbox>,
}

/// One frame of world drawing besides the terrain.
pub struct Scene {
    /// The camera the terrain is drawn with.
    pub view: View,
    /// `renderSky`'s sunrise glow, sun, moon and stars (or the End's sky
    /// box): drawn over the upper sky plane, under the lower one.
    pub sky: Tess,
    /// The clouds while the eye is below 128: drawn before the terrain.
    pub clouds_below: Tess,
    /// The clouds while the eye is above them: drawn after the translucent
    /// pass, before the hand.
    pub clouds_above: Tess,
    /// Entities, the block outline, the damage overlay and particles:
    /// drawn after terrain pass 0, before the translucent pass.
    pub world: Tess,
    /// The first-person hand and view overlays: drawn last, after the
    /// depth buffer is cleared.
    pub hand: Tess,
    /// The player's height above the horizon
    /// (`getPosition(partial).yCoord − World.getHorizon()`).
    pub above_horizon: f32,
}

/// `GL_BLEND` on with the standard alpha function.
pub(crate) fn blended(base: TessState) -> TessState {
    TessState {
        blend: TessBlend::Alpha,
        ..base
    }
}

/// `EntityRenderer.renderWorld`, without the terrain. `tile_entities` are
/// the blocks the chunk renderers list for their tile entity's own
/// renderer (`RenderGlobal.tileEntities`); `custom_sky` is OptiFine's
/// custom sky (`CustomSky`).
/// `Frustrum.isBoundingBoxInFrustum(entity.boundingBox)`.
pub fn entity_in_view(frustum: &mc_render::Frustum, e: &Entity) -> bool {
    let b = &e.bounding_box;
    frustum.intersects_box(
        DVec3::new(b.min_x, b.min_y, b.min_z),
        DVec3::new(b.max_x, b.max_y, b.max_z),
    )
}

/// `RenderGlobal.countEntitiesRendered` and `countEntitiesTotal`, by the
/// rules [`build_scene`] draws entities by: the player itself only from
/// behind or in front, the other players within their range, items and
/// falling blocks in view, projectiles within their range and in view
/// (the fishing hook whatever the view).
pub fn entity_counts(
    game: &Game,
    frustum: &mc_render::Frustum,
    origin: DVec3,
    third_person: bool,
) -> (usize, usize) {
    let in_view = |e: &Entity| entity_in_view(frustum, e);
    let me = usize::from(third_person && in_view(&game.entity.e));
    let players = game
        .players
        .iter()
        .filter(|o| {
            let (dx, dy, dz) = (
                o.e.pos_x - origin.x,
                o.e.pos_y - origin.y,
                o.e.pos_z - origin.z,
            );
            let edge = (o.e.width as f64 * 2.0 + o.e.height as f64) / 3.0 * 64.0;
            dx * dx + dy * dy + dz * dz < edge * edge && in_view(&o.e)
        })
        .count();
    let items = game.items.iter().filter(|i| in_view(&i.e)).count();
    let falling = game.falling.iter().filter(|f| in_view(&f.e)).count();
    let projectiles = game
        .projectiles
        .iter()
        .filter(|p| {
            let e = p.entity();
            let (dx, dy, dz) = (e.pos_x - origin.x, e.pos_y - origin.y, e.pos_z - origin.z);
            p.in_render_range(dx * dx + dy * dy + dz * dz)
                && (matches!(p, Projectile::FishHook(_)) || in_view(e))
        })
        .count();
    let total =
        1 + game.players.len() + game.items.len() + game.falling.len() + game.projectiles.len();
    (me + players + items + falling + projectiles, total)
}

pub fn build_scene(
    game: &Game,
    rc: &mut RenderCtx,
    o: &SceneOpts,
    tile_entities: &[(i32, i32, i32)],
    custom_sky: &mut custom_sky::CustomSky,
) -> Scene {
    let aspect = o.target.0 as f32 / o.target.1.max(1) as f32;
    let cam = camera::setup(game, o, aspect);
    let origin = cam.view.origin;
    // RenderGlobal.renderEntities: an entity is drawn only when its box is
    // in the camera's frustum (`isBoundingBoxInFrustum`), or it ignores
    // the check (`ignoreFrustumCheck`: the fishing hook).
    let frustum = mc_render::Frustum::new(&cam.view);
    // In the frustum, and within the FPS Boost's "Entity Distance".
    let in_view =
        |e: &Entity| entity_in_view(&frustum, e) && !beyond_entity(e, origin, o.entity_distance);

    let camera_tess = || {
        let mut t = Tess::new(o.target.0, o.target.1);
        t.set_modelview(cam.view.modelview);
        // `Tess` keeps the projection in wgpu clip space already.
        t.perspective(cam.fov, aspect, 0.05, cam.clip_distance);
        t
    };

    // --- renderSky, then the clouds below 128 ---
    let mut sky_tess = camera_tess();
    sky::render_sky(&mut sky_tess, rc, game, o.partial, &o.sky, custom_sky);
    let mut clouds_below = camera_tess();
    let mut clouds_above = camera_tess();
    match sky::cloud_pass(game.entity.e.pos_y, o.sky.clouds_height) {
        sky::CloudPass::BeforeTerrain => {
            sky::render_clouds(&mut clouds_below, rc, game, o.partial, &o.sky, o.fog)
        }
        sky::CloudPass::AfterWorld => {
            sky::render_clouds(&mut clouds_above, rc, game, o.partial, &o.sky, o.fog)
        }
        sky::CloudPass::None => {}
    }

    let mut t = camera_tess();
    t.set_fog(o.fog);

    // --- renderEntities: weather effects first ---
    let e = &game.entity.e;
    for bolt in &game.bolts {
        if bolt.in_range_to_render(e.pos_x, e.pos_y, e.pos_z) {
            let at = DVec3::from(bolt.pos) - origin;
            weather::render_lightning_bolt(&mut t, rc, game, bolt, at);
        }
    }
    t.enable_standard_item_lighting();
    let p = &game.entity;
    if o.third_person != 0 && in_view(&p.e) {
        let pos = p.e.render_pos(o.partial);
        let rel = Vec3::new(
            (pos[0] - origin.x) as f32,
            (pos[1] - origin.y) as f32,
            (pos[2] - origin.z) as f32,
        );
        let burning = p.is_burning();
        let light = entity_light(rc, game, &p.e, burning);
        t.set_brightness(light);
        t.set_color(1.0, 1.0, 1.0, 1.0);
        player::render_player(&mut t, rc, game, rel, o.partial, o.hide_stuck_arrows);
        if o.nametag.show_own
            && (!o.hide_gui || o.nametag.when_gui_hidden)
            && !p.is_invisible()
            && let Some(font) = rc.font
        {
            let mut y = rel.y - p.e.y_offset;
            if p.is_sneaking() {
                y -= 0.125;
            }
            player::render_name_tag(
                &mut t,
                font,
                &format!("{}\u{a7}r", game.username),
                Vec3::new(rel.x, y, rel.z),
                p.e.height,
                (cam.view_yaw, cam.view_pitch),
                p.is_sneaking(),
                &o.nametag,
            );
        }
        if o.entity_shadows {
            // EntityPlayerSP: getShadowSize() is half its height.
            let c = shadow::Caster {
                shadow: shadow::Shadow::PLAYER,
                pos: DVec3::from(pos),
                current: DVec3::new(p.e.pos_x, p.e.pos_y, p.e.pos_z),
                height: p.e.height / 2.0,
                invisible: p.is_invisible(),
            };
            entity_shadow(&mut t, rc, game, light, &c, origin);
        }
        if burning && o.fire_on_entities {
            entity_fire(&mut t, rc, light, &p.e, rel, cam.view_yaw);
        }
    }
    // The server's other players, within isInRangeToRender3d (64 blocks
    // times their average bounding-box edge).
    for other in &game.players {
        let (dx, dy, dz) = (
            other.e.pos_x - origin.x,
            other.e.pos_y - origin.y,
            other.e.pos_z - origin.z,
        );
        let edge = (other.e.width as f64 * 2.0 + other.e.height as f64) / 3.0 * 64.0;
        if dx * dx + dy * dy + dz * dz >= edge * edge || !in_view(&other.e) {
            continue;
        }
        let pos = other.e.render_pos(o.partial);
        let rel = Vec3::new(
            (pos[0] - origin.x) as f32,
            (pos[1] - origin.y) as f32,
            (pos[2] - origin.z) as f32,
        );
        let burning = other.is_burning();
        let light = entity_light(rc, game, &other.e, burning);
        t.set_brightness(light);
        t.set_color(1.0, 1.0, 1.0, 1.0);
        player::render_other_player(
            &mut t,
            rc,
            game,
            other,
            rel,
            o.partial,
            (cam.view_yaw, cam.view_pitch),
            !o.hide_gui || o.nametag.when_gui_hidden,
            o.hide_stuck_arrows,
            &o.nametag,
        );
        if o.entity_shadows {
            // EntityOtherPlayerMP.getShadowSize() is 0.
            let c = shadow::Caster {
                shadow: shadow::Shadow::PLAYER,
                pos: DVec3::from(pos),
                current: DVec3::new(other.e.pos_x, other.e.pos_y, other.e.pos_z),
                height: 0.0,
                invisible: other.is_invisible(),
            };
            entity_shadow(&mut t, rc, game, light, &c, origin);
        }
        if burning && o.fire_on_entities {
            entity_fire(&mut t, rc, light, &other.e, rel, cam.view_yaw);
        }
    }
    // Holograms: only their names, within the 64 blocks names show at.
    if (!o.hide_gui || o.nametag.when_gui_hidden)
        && let Some(font) = rc.font
    {
        let me = &game.entity.e;
        for h in game.holograms.iter().filter(|h| h.shows_name()) {
            let [x, y, z] = h.pos();
            let (dx, dy, dz) = (x - me.pos_x, y - me.pos_y, z - me.pos_z);
            if dx * dx + dy * dy + dz * dz >= 64.0 * 64.0 {
                continue;
            }
            let rel = Vec3::new(
                (x - origin.x) as f32,
                (y - origin.y) as f32,
                (z - origin.z) as f32,
            );
            player::render_name_tag(
                &mut t,
                font,
                &format!("{}\u{a7}r", h.name),
                rel,
                h.height(),
                (cam.view_yaw, cam.view_pitch),
                false,
                &o.nametag,
            );
        }
    }
    for item in game.items.iter().filter(|i| in_view(&i.e)) {
        let pos = item.e.render_pos(o.partial);
        let rel = Vec3::new(
            (pos[0] - origin.x) as f32,
            (pos[1] - origin.y) as f32,
            (pos[2] - origin.z) as f32,
        );
        let burning = item.e.is_burning();
        let light = entity_light(rc, game, &item.e, burning);
        t.set_brightness(light);
        t.set_color(1.0, 1.0, 1.0, 1.0);
        items::render_item_entity(
            &mut t,
            rc,
            item,
            rel,
            o.partial,
            o.fancy_graphics,
            (cam.view_yaw, cam.view_pitch),
            &o.pack_tweaks,
        );
        if o.entity_shadows {
            let c = shadow::Caster {
                shadow: shadow::Shadow::ITEM,
                pos: DVec3::from(pos),
                current: DVec3::new(item.e.pos_x, item.e.pos_y, item.e.pos_z),
                height: item.e.height / 2.0,
                invisible: false,
            };
            entity_shadow(&mut t, rc, game, light, &c, origin);
        }
        if burning && o.fire_on_entities {
            entity_fire(&mut t, rc, light, &item.e, rel, cam.view_yaw);
        }
    }
    for f in game.falling.iter().filter(|f| in_view(&f.e)) {
        let pos = f.e.render_pos(o.partial);
        let rel = Vec3::new(
            (pos[0] - origin.x) as f32,
            (pos[1] - origin.y) as f32,
            (pos[2] - origin.z) as f32,
        );
        // EntityFallingBlock.canRenderOnFire() is false: a burning one is
        // only lit as one.
        let light = entity_light(rc, game, &f.e, f.e.is_burning());
        t.set_brightness(light);
        t.set_color(1.0, 1.0, 1.0, 1.0);
        items::render_falling_block(&mut t, rc, f, rel);
        if o.entity_shadows {
            // EntityFallingBlock.getShadowSize() is 0.
            let c = shadow::Caster {
                shadow: shadow::Shadow::FALLING_BLOCK,
                pos: DVec3::from(pos),
                current: DVec3::new(f.e.pos_x, f.e.pos_y, f.e.pos_z),
                height: 0.0,
                invisible: false,
            };
            entity_shadow(&mut t, rc, game, light, &c, origin);
        }
    }
    let view = (cam.view_yaw, cam.view_pitch);
    for p in &game.projectiles {
        let e = p.entity();
        let (dx, dy, dz) = (e.pos_x - origin.x, e.pos_y - origin.y, e.pos_z - origin.z);
        if !p.in_render_range(dx * dx + dy * dy + dz * dz)
            || !(matches!(p, Projectile::FishHook(_)) || in_view(e))
        {
            continue;
        }
        let pos = e.render_pos(o.partial);
        let rel = Vec3::new(
            (pos[0] - origin.x) as f32,
            (pos[1] - origin.y) as f32,
            (pos[2] - origin.z) as f32,
        );
        let burning = e.is_burning();
        let light = entity_light(rc, game, e, burning);
        t.set_brightness(light);
        t.set_color(1.0, 1.0, 1.0, 1.0);
        match p {
            Projectile::Thrown(thrown) => projectile::render_thrown(&mut t, rc, thrown, rel, view),
            Projectile::Arrow(arrow) => {
                if !projectile::cancel_rendering(
                    arrow,
                    o.hide_moving_arrows,
                    o.hide_grounded_arrows,
                ) {
                    projectile::render_arrow(&mut t, rc, arrow, rel, o.partial)
                }
            }
            Projectile::FishHook(hook) => projectile::render_fish_hook(
                &mut t,
                rc,
                game,
                hook,
                rel,
                o.partial,
                view,
                o.third_person,
            ),
        }
        // RenderArrow's "Hide ... Arrows" only skip doRender: the fire of a
        // hidden flaming arrow is still drawn.
        if burning && o.fire_on_entities {
            entity_fire(&mut t, rc, light, e, rel, cam.view_yaw);
        }
    }
    // --- block entities ---
    t.enable_standard_item_lighting();
    tile_entity::render_tile_entities(
        &mut t,
        rc,
        game,
        tile_entities,
        origin,
        o.partial,
        &frustum,
        o.tile_entity_distance,
    );
    t.disable_lighting();
    t.set_brightness([1.0; 3]);
    t.set_color(1.0, 1.0, 1.0, 1.0);
    t.state = TessState::default();

    // --- outline, damage, particles ---
    if !o.hide_gui
        && let Some(hit) = game.mouse_over
    {
        overlays::draw_selection_box(&mut t, game, hit.x, hit.y, hit.z, origin, o.block_overlay);
    }
    if let Some(h) = o.hitbox {
        overlays::draw_hitboxes(&mut t, game, &h, origin, o.partial, o.third_person != 0);
    }
    overlays::draw_block_damage(&mut t, rc, game, origin, o.mesher);
    overlays::render_particles(&mut t, rc, game, origin, o.partial, o.third_person == 2);
    t.state = TessState::default();
    t.set_color(1.0, 1.0, 1.0, 1.0);
    t.set_brightness([1.0; 3]);

    // --- weather ---
    weather::render_rain_snow(&mut t, rc, game, origin, o.partial);
    t.state = TessState::default();

    // --- renderHand ---
    let mut h = Tess::new(o.target.0, o.target.1);
    hand::render_hand(&mut h, rc, game, o, aspect, o.far_plane);

    Scene {
        view: cam.view,
        sky: sky_tess,
        clouds_below,
        clouds_above,
        world: t,
        hand: h,
        above_horizon: (cam.eye_y - game.sky_horizon()) as f32,
    }
}

/// The FPS Boost's "Entity Distance" (`V17FpsBoostHooks.shouldSkipEntity`):
/// farther than `limit` blocks from the view, with a limit set.
fn beyond_entity(e: &Entity, origin: DVec3, limit: f32) -> bool {
    let (dx, dy, dz) = (e.pos_x - origin.x, e.pos_y - origin.y, e.pos_z - origin.z);
    limit > 0.0 && dx * dx + dy * dy + dz * dz > f64::from(limit * limit)
}

/// `RenderManager.renderEntityStatic`'s light: the entity's
/// `getBrightnessForRender`, or the brightest while it is burning.
fn entity_light(rc: &RenderCtx, game: &Game, e: &Entity, burning: bool) -> [f32; 3] {
    rc.light(if burning {
        fire::BURNING_LIGHT
    } else {
        e.light_for_render(&game.world)
    })
}

/// `doRenderShadowAndFire`'s fire, after the shadow, in the light the
/// entity was drawn with.
fn entity_fire(t: &mut Tess, rc: &RenderCtx, light: [f32; 3], e: &Entity, rel: Vec3, yaw: f32) {
    t.set_brightness(light);
    fire::render_entity_on_fire(t, rc, e, rel, yaw);
}

/// `RenderManager.renderEntityStatic` → `doRenderShadowAndFire`: the
/// shadow after the entity, in the light the entity was drawn with.
fn entity_shadow(
    t: &mut Tess,
    rc: &mut RenderCtx,
    game: &Game,
    light: [f32; 3],
    c: &shadow::Caster,
    origin: DVec3,
) {
    t.set_brightness(light);
    shadow::render_shadow(t, rc, game, c, origin);
}

/// `glAlphaFunc(GL_GREATER, 0.1)` state for cut-out textures drawn double
/// sided (`glDisable(GL_CULL_FACE)`).
pub(crate) fn no_cull(base: TessState) -> TessState {
    TessState {
        cull: false,
        alpha_test: AlphaTest::Default,
        ..base
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_render::camera::Camera;

    #[test]
    fn the_lightmap_cache_follows_the_settings() {
        let at = |sun: f32, gamma: f32, flash: bool, nv: f32| {
            let mut out = Vec::new();
            for block in [0u8, 7, 15, 20] {
                for sky in [0u8, 3, 15] {
                    out.push((
                        light_of(sun, gamma, flash, nv, (block, sky)),
                        lightmap_rgb_flash(block, sky, sun, gamma, flash, nv),
                    ));
                }
            }
            out
        };
        for (sun, gamma, flash, nv) in [
            (1.0, 0.0, false, 0.0),
            (0.2, 0.0, false, 0.0),
            (0.2, 1.0, false, 0.0),
            (0.2, 1.0, true, 0.0),
            (0.2, 1.0, true, 0.7),
            (1.0, 0.0, false, 0.0),
        ] {
            for (cached, direct) in at(sun, gamma, flash, nv) {
                assert_eq!(cached, direct);
            }
        }
    }

    /// [`RenderCtx::light`] without a whole render context.
    fn light_of(sun: f32, gamma: f32, flash: bool, nv: f32, l: (u8, u8)) -> [f32; 3] {
        cached_light(l, sun, gamma, flash, nv)
    }

    #[test]
    fn entities_out_of_the_frustum_are_not_drawn() {
        // At (8, 70, 8) looking south (+z).
        let mut c = Camera::new();
        c.position = Vec3::new(8.0, 70.0, 8.0);
        c.fov = 70.0;
        c.near = 0.05;
        c.far = 256.0;
        let f = mc_render::Frustum::new(&View::from_camera(&c, 16.0 / 9.0));
        let at = |x: f64, z: f64| {
            let mut e = Entity::new();
            e.set_size(0.6, 1.8);
            e.set_position(x, 70.0, z);
            entity_in_view(&f, &e)
        };
        assert!(at(8.0, 16.0), "ahead");
        assert!(!at(8.0, 0.0), "behind");
        assert!(!at(40.0, 10.0), "far to the side");
        assert!(at(8.0, 8.3), "around the camera");
    }
}
