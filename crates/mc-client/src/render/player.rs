//! `RenderPlayer` over `RendererLivingEntity`: the player model with its
//! armor, the item in its hand and the hurt tint.

use super::items::{Holder, block_in_3d, render_item};
use super::{RenderCtx, blended};
use crate::entity::other_player::OtherPlayer;
use crate::entity::projectile::Arrow;
use crate::entity::{CapeChase, Entity, PlayerTextures, hides_cape};
use crate::game::Game;
use crate::player::PlayerState;
use crate::world_view::ClientWorld;
use glam::Vec3;
use mc_core::{JavaRandom, MathHelper};
use mc_item::ItemStack;
use mc_item::tool::{self, UseAction};
use mc_render::tess::{AlphaTest, TessState};
use mc_render::{ModelBiped, ModelRenderer, Tess, TessBlend, TextureId, VanillaFont};
use std::f32::consts::PI;

/// `textures/entity/steve.png`
pub const STEVE: &str = "minecraft/textures/entity/steve.png";

/// `RendererLivingEntity.interpolateRotation`
fn interpolate_rotation(prev: f32, cur: f32, partial: f32) -> f32 {
    let mut d = cur - prev;
    while d < -180.0 {
        d += 360.0;
    }
    while d >= 180.0 {
        d -= 360.0;
    }
    prev + partial * d
}

/// `ItemArmor.ArmorMaterial` name as `RenderBiped.bipedArmorFilenamePrefix`
/// spells it, from the item's registry name.
fn armor_material(stack: &ItemStack) -> Option<&'static str> {
    Some(match stack.item.name.split_once('_')?.0 {
        "leather" => "leather",
        "chainmail" => "chainmail",
        "iron" => "iron",
        "diamond" => "diamond",
        "golden" => "gold",
        _ => return None,
    })
}

/// `RenderBiped.getArmorResource`: the texture of an armor `material`'s
/// `layer` (1 or 2), or of its undyed overlay. Named without building a
/// string, as each armor piece in view asks for it every frame.
fn armor_texture(material: &str, layer: u8, overlay: bool) -> &'static str {
    macro_rules! layers {
        ($($m:literal),*) => {
            match (material, layer == 2, overlay) {
                $(
                    ($m, false, false) => concat!("minecraft/textures/models/armor/", $m, "_layer_1.png"),
                    ($m, true, false) => concat!("minecraft/textures/models/armor/", $m, "_layer_2.png"),
                    ($m, false, true) => concat!("minecraft/textures/models/armor/", $m, "_layer_1_overlay.png"),
                    ($m, true, true) => concat!("minecraft/textures/models/armor/", $m, "_layer_2_overlay.png"),
                )*
                _ => "minecraft/textures/models/armor/missing.png",
            }
        };
    }
    layers!("leather", "chainmail", "iron", "diamond", "gold")
}

/// `ItemArmor.getColor`: the dye of leather armor.
fn leather_color(stack: &ItemStack) -> u32 {
    stack
        .tag
        .as_ref()
        .and_then(|t| t.get_compound("display"))
        .and_then(|t| t.get_int("color"))
        .map_or(0xA0_6540, |c| c as u32 & 0xFF_FFFF)
}

/// What `RendererLivingEntity.doRender` reads of the player apart from its
/// inventory, interpolated to a partial tick.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PlayerPose {
    /// `renderYawOffset`
    pub body_yaw: f32,
    /// `rotationYawHead`
    pub head_yaw: f32,
    /// `rotationPitch`
    pub pitch: f32,
    pub limb_swing: f32,
    pub limb_swing_amount: f32,
    /// `ticksExisted + partial`
    pub age: f32,
    /// `getSwingProgress(partial)`
    pub swing: f32,
    pub sneak: bool,
    /// `getItemInUseCount() > 0`
    pub using_item: bool,
    /// `deathTime + partial − 1` while dying (`deathTime > 0`).
    pub dying: Option<f32>,
    /// The damage tint's inputs while `hurtTime > 0` or `deathTime > 0`
    /// (CheatBreaker's Hit Color mod sets the tint).
    pub hurt_tint: Option<Hurt>,
    /// `isInvisible()`: `renderModel` leaves the body out (the armour and
    /// the held item still show).
    pub invisible: bool,
    /// What picks the held item's icon (a cast rod, a drawn bow).
    pub holder: Holder,
    /// `rotationYaw`, which deadmau5's ears turn by.
    pub yaw: f32,
    /// How far the cape's point (`field_71091_bM`…) is from the player.
    pub cape_offset: [f64; 3],
    /// `cameraYaw`: the walking bob the cape sways with.
    pub camera_yaw: f32,
    /// `distanceWalkedModified`
    pub walked: f32,
    /// `getArrowCountInEntity`: the arrows `renderArrowsStuckInEntity`
    /// draws (0 while CheatBreaker's "Hide Stuck Arrows" is on).
    pub arrow_count: i32,
    /// `getEntityId`, which seeds where the arrows stick.
    pub entity_id: i32,
}

/// What `AbstractClientPlayer` draws a player with besides its pose: its
/// skin, its cape and deadmau5's ears.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlayerLook {
    /// `getLocationSkin`: steve's when there is none.
    pub skin: Option<String>,
    /// `getLocationCape`, when `renderEquippedItems` draws it
    /// (`func_152122_n() && !isInvisible() && !getHideCape()`).
    pub cape: Option<String>,
    /// `getCommandSenderName().equals("deadmau5") && func_152123_o()`
    pub ears: bool,
    /// The player on this client, who wears CheatBreaker's cosmetics
    /// ([`RenderCtx::cosmetics`]).
    pub local: bool,
    /// The player's name as the shared cosmetics know it
    /// ([`crate::cb::cosmetics_sync::key`]).
    pub key: String,
}

impl PlayerLook {
    /// A player named `name` with `textures`; `show_capes` is OptiFine's
    /// Show Capes (`Config.isShowCapes`).
    pub fn new(
        textures: &PlayerTextures,
        name: &str,
        show_capes: bool,
        invisible: bool,
        player_flags: u8,
    ) -> Self {
        Self::new_keyed(textures, name, show_capes, invisible, player_flags, true)
    }

    fn new_keyed(
        textures: &PlayerTextures,
        name: &str,
        show_capes: bool,
        invisible: bool,
        player_flags: u8,
        keyed: bool,
    ) -> Self {
        PlayerLook {
            skin: textures.skin.clone(),
            cape: textures
                .cape(show_capes)
                .filter(|_| !invisible && !hides_cape(player_flags))
                .map(str::to_string),
            ears: name == "deadmau5" && textures.has_skin(),
            local: false,
            key: if keyed {
                crate::cb::cosmetics_sync::key(name)
            } else {
                String::new()
            },
        }
    }

    /// The client player.
    pub fn of(game: &Game, show_capes: bool) -> Self {
        let p = &game.entity;
        Self {
            local: true,
            ..Self::new(
                &p.textures,
                &game.username,
                show_capes,
                p.is_invisible(),
                p.player_flags,
            )
        }
    }

    /// Another player. `shared` says whether any shared cosmetics are
    /// known: without them the [`key`](Self::key) is left empty rather than
    /// worked out for every player every frame.
    pub fn of_other(p: &OtherPlayer, show_capes: bool, shared: bool) -> Self {
        Self::new_keyed(
            &p.textures,
            &p.name,
            show_capes,
            p.is_invisible(),
            p.player_flags,
            shared,
        )
    }
}

/// `RenderPlayer.renderEquippedItems`' turn of the cape: about x by how far
/// its point is behind and above the player (with the walking bob and the
/// sneak), about z (and back about y) by how far it is to the side.
#[allow(clippy::manual_clamp)] // RenderPlayer's own comparisons
pub fn cape_angles(p: &PlayerPose) -> [f32; 2] {
    let [dx, dy, dz] = p.cape_offset;
    let a = p.body_yaw * PI / 180.0;
    let sin = MathHelper::sin(a) as f64;
    let cos = -MathHelper::cos(a) as f64;
    let mut lift = dy as f32 * 10.0;
    if lift < -6.0 {
        lift = -6.0;
    }
    if lift > 32.0 {
        lift = 32.0;
    }
    let mut back = (dx * sin + dz * cos) as f32 * 100.0;
    let side = (dx * cos - dz * sin) as f32 * 100.0;
    if back < 0.0 {
        back = 0.0;
    }
    lift += MathHelper::sin(p.walked * 6.0) * 32.0 * p.camera_yaw;
    if p.sneak {
        lift += 25.0;
    }
    [6.0 + back / 2.0 + lift, side / 2.0]
}

/// The cape's point less the player's position, both `partial` of the way
/// through the tick (`prevPosX + (posX − prevPosX) · partial`).
fn cape_offset(chase: &CapeChase, e: &Entity, partial: f32) -> [f64; 3] {
    let partial = partial as f64;
    let at = chase.at(partial);
    [
        at[0] - (e.prev_pos_x + (e.pos_x - e.prev_pos_x) * partial),
        at[1] - (e.prev_pos_y + (e.pos_y - e.prev_pos_y) * partial),
        at[2] - (e.prev_pos_z + (e.pos_z - e.prev_pos_z) * partial),
    ]
}

/// The light-table brightness `RendererLivingEntity` tints a hurt entity
/// with (`World.getLightBrightness` of its light level).
/// What the damage tint is drawn from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hurt {
    /// `getBrightness`
    pub brightness: f32,
    pub hurt_time: i32,
    pub death_time: i32,
}

fn hurt_brightness(level: i32) -> f32 {
    let f = 1.0 - level as f32 / 15.0;
    (1.0 - f) / (f * 3.0 + 1.0)
}

impl PlayerPose {
    /// The local player at `partial`.
    pub fn of(game: &Game, partial: f32) -> Self {
        let p = &game.entity;
        let body_yaw = interpolate_rotation(p.prev_render_yaw_offset, p.render_yaw_offset, partial);
        let head_yaw = interpolate_rotation(p.prev_rotation_yaw_head, p.rotation_yaw_head, partial);
        let pitch =
            p.e.prev_rotation_pitch + (p.e.rotation_pitch - p.e.prev_rotation_pitch) * partial;
        let limb_amount =
            p.prev_limb_swing_amount + (p.limb_swing_amount - p.prev_limb_swing_amount) * partial;
        let hurt_tint = (p.hurt_time > 0 || p.death_time > 0).then(|| Hurt {
            brightness: hurt_brightness(p.light_level(&game.world, &game.env)),
            hurt_time: p.hurt_time,
            death_time: p.death_time,
        });
        PlayerPose {
            body_yaw,
            head_yaw,
            pitch,
            limb_swing: p.limb_swing - p.limb_swing_amount * (1.0 - partial),
            limb_swing_amount: limb_amount.min(1.0),
            age: p.e.ticks_existed as f32 + partial,
            swing: p.swing_progress_at(partial),
            sneak: p.is_sneaking(),
            using_item: p.item_in_use_count > 0,
            dying: (p.death_time > 0).then_some(p.death_time as f32 + partial - 1.0),
            hurt_tint,
            invisible: false,
            holder: Holder {
                fishing: game.is_fishing(p.e.entity_id),
                item_in_use_count: p.item_in_use_slot.map(|_| p.item_in_use_count),
            },
            yaw: p.e.prev_rotation_yaw + (p.e.rotation_yaw - p.e.prev_rotation_yaw) * partial,
            cape_offset: cape_offset(&p.cape, &p.e, partial),
            camera_yaw: p.prev_camera_yaw + (p.camera_yaw - p.prev_camera_yaw) * partial,
            walked: p.e.prev_distance_walked_modified
                + (p.e.distance_walked_modified - p.e.prev_distance_walked_modified) * partial,
            arrow_count: p.arrow_count,
            entity_id: p.e.entity_id,
        }
    }

    /// Another player (`EntityOtherPlayerMP`) at `partial`; `fishing` is
    /// whether a hook it cast is out.
    pub fn of_other(
        p: &OtherPlayer,
        world: &ClientWorld,
        skylight_subtracted: i32,
        partial: f32,
        fishing: bool,
    ) -> Self {
        let body_yaw = interpolate_rotation(p.prev_render_yaw_offset, p.render_yaw_offset, partial);
        let head_yaw = interpolate_rotation(p.prev_rotation_yaw_head, p.rotation_yaw_head, partial);
        let pitch =
            p.e.prev_rotation_pitch + (p.e.rotation_pitch - p.e.prev_rotation_pitch) * partial;
        let limb_amount =
            p.prev_limb_swing_amount + (p.limb_swing_amount - p.prev_limb_swing_amount) * partial;
        let hurt_tint = (p.hurt_time > 0 || p.death_time > 0).then(|| Hurt {
            brightness: hurt_brightness(p.light_level(world, skylight_subtracted)),
            hurt_time: p.hurt_time,
            death_time: p.death_time,
        });
        PlayerPose {
            body_yaw,
            head_yaw,
            pitch,
            limb_swing: p.limb_swing - p.limb_swing_amount * (1.0 - partial),
            limb_swing_amount: limb_amount.min(1.0),
            age: p.e.ticks_existed as f32 + partial,
            swing: p.swing_progress_at(partial),
            sneak: p.is_sneaking(),
            using_item: p.item_in_use_count() > 0,
            dying: (p.death_time > 0).then_some(p.death_time as f32 + partial - 1.0),
            hurt_tint,
            invisible: p.is_invisible(),
            holder: Holder {
                fishing,
                item_in_use_count: p.item_in_use.then_some(p.item_in_use_count),
            },
            yaw: p.e.prev_rotation_yaw + (p.e.rotation_yaw - p.e.prev_rotation_yaw) * partial,
            cape_offset: cape_offset(&p.cape, &p.e, partial),
            camera_yaw: p.prev_camera_yaw + (p.camera_yaw - p.prev_camera_yaw) * partial,
            walked: p.e.prev_distance_walked_modified
                + (p.e.distance_walked_modified - p.e.prev_distance_walked_modified) * partial,
            arrow_count: p.arrow_count,
            entity_id: p.e.entity_id,
        }
    }

    /// CheatBreaker's "Hide Stuck Arrows": `renderArrowsStuckInEntity`
    /// returns at once.
    pub fn hiding_stuck_arrows(self, hide: bool) -> Self {
        if hide {
            PlayerPose {
                arrow_count: 0,
                ..self
            }
        } else {
            self
        }
    }

    /// `GuiInventory.func_147046_a`: the player turned toward the mouse,
    /// `dx`/`dy` from the model's anchor to the pointer.
    pub fn facing_mouse(self, dx: f32, dy: f32) -> Self {
        let yaw = (dx / 40.0).atan();
        let pitch = (dy / 40.0).atan();
        PlayerPose {
            body_yaw: yaw * 20.0,
            head_yaw: yaw * 40.0,
            pitch: -pitch * 20.0,
            yaw: yaw * 40.0,
            ..self
        }
    }
}

/// The pose inputs shared by the body and its armor layers.
#[derive(Clone, Copy)]
struct Pose {
    limb_swing: f32,
    limb_swing_amount: f32,
    age: f32,
    head_yaw: f32,
    head_pitch: f32,
    swing: f32,
    held_item_right: i32,
    aimed_bow: bool,
    sneak: bool,
}

impl Pose {
    fn apply(&self, m: &mut ModelBiped) {
        m.on_ground = self.swing;
        m.held_item_right = self.held_item_right;
        m.aimed_bow = self.aimed_bow;
        m.is_sneak = self.sneak;
        m.set_rotation_angles(
            self.limb_swing,
            self.limb_swing_amount,
            self.age,
            self.head_yaw,
            self.head_pitch,
        );
    }
}

/// `RenderPlayer.shouldRenderPass`: the model and textures of one armor
/// slot (0 helmet … 3 boots).
fn armor_pass(
    rc: &mut RenderCtx,
    player: &PlayerState,
    pass: usize,
) -> Option<(ModelBiped, TextureId, [f32; 3], Option<TextureId>)> {
    let stack = player.inventory.armor[3 - pass].as_ref()?;
    stack.item.armor?;
    let material = armor_material(stack)?;
    let layer = if pass == 2 { 2 } else { 1 };
    let (texture, _, _) = rc.texture(armor_texture(material, layer, false));
    let mut model = ModelBiped::new(if pass == 2 { 0.5 } else { 1.0 });
    model.head.show_model = pass == 0;
    model.headwear.show_model = pass == 0;
    model.body.show_model = pass == 1 || pass == 2;
    model.right_arm.show_model = pass == 1;
    model.left_arm.show_model = pass == 1;
    model.right_leg.show_model = pass == 2 || pass == 3;
    model.left_leg.show_model = pass == 2 || pass == 3;
    if material == "leather" {
        let c = leather_color(stack);
        let color = [
            ((c >> 16) & 255) as f32 / 255.0,
            ((c >> 8) & 255) as f32 / 255.0,
            (c & 255) as f32 / 255.0,
        ];
        // func_82408_c: the undyed overlay.
        let (overlay, _, _) = rc.texture(armor_texture(material, layer, true));
        Some((model, texture, color, Some(overlay)))
    } else {
        Some((model, texture, [1.0; 3], None))
    }
}

/// The glint's texture matrix for one of its two layers over armor
/// (`RendererLivingEntity.doRender`): `glScalef(1/3)`, a turn, and a
/// translation scrolling with the entity's age (`ticksExisted + partial`).
pub fn armor_glint_matrix(layer: usize, age: f32) -> glam::Mat4 {
    let scroll = age * (0.001 + layer as f32 * 0.003) * 20.0;
    glam::Mat4::from_scale(Vec3::splat(0.333_333_34))
        * glam::Mat4::from_axis_angle(Vec3::Z, (30.0 - layer as f32 * 60.0).to_radians())
        * glam::Mat4::from_translation(Vec3::new(0.0, scroll, 0.0))
}

/// The enchantment glint over an armor model (`RendererLivingEntity.
/// doRender`, through CheatBreaker's Enchantment Glint mod): the model
/// twice more under the glint's texture matrices, with `GL_EQUAL` depth and
/// no depth writes. The model's quads just drawn (`drawn`, its vertices)
/// are copied rather than worked out again, where [`Tess::replay_quads`]
/// can.
fn render_armor_glint(
    t: &mut Tess,
    rc: &mut RenderCtx,
    (model, drawn): (&ModelBiped, std::ops::Range<usize>),
    scale: f32,
    tint: [f32; 3],
    age: f32,
) {
    let saved = super::items::begin_glint(t, rc, tint);
    t.state.depth_write = false;
    for layer in 0..2 {
        let start = match t.replay_quads(drawn.clone()) {
            Some(start) => start,
            None => {
                let start = t.vertices.len();
                model.render_parts(t, scale);
                start
            }
        };
        super::items::transform_uv(t, start, armor_glint_matrix(layer, age));
    }
    saved.restore(t);
}

/// `RenderPlayer.renderEquippedItems`: the stack in the right hand.
fn render_held_item(
    t: &mut Tess,
    rc: &mut RenderCtx,
    using: bool,
    holder: Holder,
    model: &ModelBiped,
    stack: &ItemStack,
) {
    t.push();
    model.right_arm.post_render(t, 0.0625);
    t.translate(-0.0625, 0.4375, 0.0625);
    let action = tool::use_action(stack.item);
    if block_in_3d(stack).is_some() {
        let mut f = 0.5f32;
        t.translate(0.0, 0.1875, -0.3125);
        f *= 0.75;
        t.rotate(20.0, 1.0, 0.0, 0.0);
        t.rotate(45.0, 0.0, 1.0, 0.0);
        t.scale(-f, -f, f);
    } else if stack.item.name == "bow" {
        let f = 0.625;
        t.translate(0.0, 0.125, 0.3125);
        t.rotate(-20.0, 0.0, 1.0, 0.0);
        t.scale(f, -f, f);
        t.rotate(-100.0, 1.0, 0.0, 0.0);
        t.rotate(45.0, 0.0, 1.0, 0.0);
    } else if stack.item.full_3d {
        let f = 0.625;
        // shouldRotateAroundWhenRendering
        if matches!(stack.item.class, "ItemFishingRod" | "ItemCarrotOnAStick") {
            t.rotate(180.0, 0.0, 0.0, 1.0);
            t.translate(0.0, -0.125, 0.0);
        }
        if using && action == UseAction::Block {
            t.translate(0.05, 0.0, -0.1);
            t.rotate(-50.0, 0.0, 1.0, 0.0);
            t.rotate(-10.0, 1.0, 0.0, 0.0);
            t.rotate(-60.0, 0.0, 0.0, 1.0);
        }
        t.translate(0.0, 0.1875, 0.0);
        t.scale(f, -f, f);
        t.rotate(-100.0, 1.0, 0.0, 0.0);
        t.rotate(45.0, 0.0, 1.0, 0.0);
    } else {
        let f = 0.375;
        t.translate(0.25, 0.1875, -0.1875);
        t.scale(f, f, f);
        t.rotate(60.0, 0.0, 0.0, 1.0);
        t.rotate(-90.0, 1.0, 0.0, 0.0);
        t.rotate(20.0, 0.0, 0.0, 1.0);
    }
    t.set_color(1.0, 1.0, 1.0, 1.0);
    render_item(t, rc, stack, holder);
    t.pop();
}

/// `RenderPlayer.doRender` for the local player. `pos` is the entity's
/// interpolated position relative to the render origin (`posY` is at eye
/// level for the client player); `hide_stuck_arrows` is CheatBreaker's
/// setting.
pub fn render_player(
    t: &mut Tess,
    rc: &mut RenderCtx,
    game: &Game,
    pos: Vec3,
    partial: f32,
    hide_stuck_arrows: bool,
) {
    let pose = PlayerPose::of(game, partial).hiding_stuck_arrows(hide_stuck_arrows);
    let look = PlayerLook::of(game, rc.show_capes);
    t.push();
    // renderLivingAt, with RenderPlayer's `y − yOffset`.
    t.translate(pos.x, pos.y - game.entity.e.y_offset, pos.z);
    render_model(t, rc, &game.player, &pose, &look);
    t.pop();
}

/// `RenderPlayer.doRender` for another player (`EntityOtherPlayerMP`, no
/// `yOffset`): its feet at `pos`, 0.125 lower while it sneaks, then its
/// name (`passSpecialRender`). `view` is `RenderManager.playerViewY/X`;
/// `hide_stuck_arrows` is CheatBreaker's setting.
#[allow(clippy::too_many_arguments)]
pub fn render_other_player(
    t: &mut Tess,
    rc: &mut RenderCtx,
    game: &Game,
    p: &OtherPlayer,
    pos: Vec3,
    partial: f32,
    view: (f32, f32),
    gui_enabled: bool,
    hide_stuck_arrows: bool,
    nametag: &crate::cb::mods::nametag::NametagStyle,
) {
    let pose = PlayerPose::of_other(
        p,
        &game.world,
        game.env.skylight_subtracted,
        partial,
        game.is_fishing(p.e.entity_id),
    )
    .hiding_stuck_arrows(hide_stuck_arrows);
    let look = PlayerLook::of_other(p, rc.show_capes, !rc.others.is_empty());
    let mut y = pos.y - p.e.y_offset;
    if p.is_sneaking() {
        y -= 0.125;
    }
    t.push();
    t.translate(pos.x, y, pos.z);
    render_model(t, rc, &p.state, &pose, &look);
    t.pop();
    // func_110813_b: with the GUI shown, for a player this one can see.
    if !gui_enabled || p.is_invisible() {
        return;
    }
    let Some(font) = rc.font else {
        return;
    };
    let e = &game.entity.e;
    let (dx, dy, dz) = (
        p.e.pos_x - e.pos_x,
        p.e.pos_y - e.pos_y,
        p.e.pos_z - e.pos_z,
    );
    let dist_sq = dx * dx + dy * dy + dz * dz;
    let range = if p.is_sneaking() { 32.0 } else { 64.0 };
    if dist_sq >= range * range {
        return;
    }
    // func_145748_c_().getFormattedText(): EntityPlayer's
    // getFormattedCommandSenderName, the name in its scoreboard team's
    // prefix and suffix (how servers colour names), and a reset.
    let formatted = game.remote.as_ref().map_or_else(
        || p.name.clone(),
        |r| r.scoreboard.format_player_name(&p.name),
    );
    let name = format!("{formatted}\u{a7}r");
    render_name_tag(
        t,
        font,
        &name,
        Vec3::new(pos.x, y, pos.z),
        p.e.height,
        view,
        p.is_sneaking(),
        nametag,
    );
}

/// `RendererLivingEntity.passSpecialRender` with CheatBreaker's default
/// Nametag module (background on, no text shadow, no custom colours): a
/// translucent box with the name in it, `height + 0.5` above `pos`, facing
/// the camera. Standing, the name shows faintly through walls
/// (`Render.boogaloo`); sneaking, it is only drawn faintly and never
/// through walls.
pub fn render_name_tag(
    t: &mut Tess,
    font: &VanillaFont,
    text: &str,
    pos: Vec3,
    height: f32,
    view: (f32, f32),
    sneaking: bool,
    style: &crate::cb::mods::nametag::NametagStyle,
) {
    let scale = 0.016_666_668_f32 * 1.6;
    let saved_state = t.state;
    let saved_lighting = t.lighting();
    t.push();
    t.translate(pos.x, pos.y + height + 0.5, pos.z);
    t.set_normal(0.0, 1.0, 0.0);
    t.rotate(-view.0, 0.0, 1.0, 0.0);
    t.rotate(view.1, 1.0, 0.0, 0.0);
    t.scale(-scale, -scale, scale);
    t.disable_lighting();
    if sneaking {
        t.translate(0.0, 0.25 / scale, 0.0);
    }
    let base = TessState {
        blend: TessBlend::Alpha,
        depth_write: false,
        depth_test: sneaking,
        cull: false,
        alpha_test: AlphaTest::Default,
        ..saved_state
    };
    t.state = base;
    let width = font.string_width(text);
    let half = (width / 2) as f32;
    if style.background {
        let c = style.background_color;
        let f = |s: u32| ((c >> s) & 255) as f32 / 255.0;
        t.bind(TextureId::WHITE);
        t.set_color(f(16), f(8), f(0), f(24));
        t.quad(
            [
                Vec3::new(-half - 1.0, -1.0, 0.0),
                Vec3::new(-half - 1.0, 8.0, 0.0),
                Vec3::new(half + 1.0, 8.0, 0.0),
                Vec3::new(half + 1.0, -1.0, 0.0),
            ],
            [[0.0; 2]; 4],
        );
    }
    t.set_color(1.0, 1.0, 1.0, 1.0);
    let x = -((width / 2) as f32);
    let rgb = style.text_color & 0xFF_FFFF;
    let faint = 0x2000_0000 | rgb;
    let full = (style.text_color & 0xFF00_0000).max(0x0400_0000) | rgb;
    if sneaking {
        // Only the faint pass, depth-tested.
        t.state = TessState {
            depth_write: true,
            ..base
        };
        font.draw_to(t, text, x, 0.0, faint, false);
    } else {
        // Seen through walls at 1/8, then drawn where nothing hides it.
        font.draw_to(t, text, x, 0.0, faint, false);
        t.state = TessState {
            depth_test: true,
            depth_write: true,
            ..base
        };
        font.draw_to(t, text, x, 0.0, full, style.shadow);
    }
    t.pop();
    t.state = saved_state;
    t.set_lighting(saved_lighting);
    t.set_color(1.0, 1.0, 1.0, 1.0);
}

/// Where one stuck arrow sits: the `boxList` part it is in, the point in
/// that part's box (blocks, before the part's transform) and the arrow's
/// yaw and pitch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StuckArrow {
    pub part: usize,
    pub at: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
}

/// `renderArrowsStuckInEntity`'s placement: `new Random(entityId)` picks a
/// part (`getRandomModelBox`), one of its boxes, a point in it and the
/// direction the arrow came in from, the same every frame.
pub fn stuck_arrows(model: &ModelBiped, count: i32, entity_id: i32) -> Vec<StuckArrow> {
    let parts = model.box_list();
    let mut r = JavaRandom::new(entity_id as i64);
    let mut arrows = Vec::new();
    for _ in 0..count {
        let part = r.next_int_bounded(parts.len() as i32) as usize;
        let cubes = &parts[part].cubes;
        if cubes.is_empty() {
            break;
        }
        let b = &cubes[r.next_int_bounded(cubes.len() as i32) as usize];
        let (mut fx, mut fy, mut fz) = (r.next_float(), r.next_float(), r.next_float());
        let at = [
            (b.min[0] + (b.max[0] - b.min[0]) * fx) / 16.0,
            (b.min[1] + (b.max[1] - b.min[1]) * fy) / 16.0,
            (b.min[2] + (b.max[2] - b.min[2]) * fz) / 16.0,
        ];
        fx = -(fx * 2.0 - 1.0);
        fy = -(fy * 2.0 - 1.0);
        fz = -(fz * 2.0 - 1.0);
        let h = MathHelper::sqrt_float(fx * fx + fz * fz);
        let deg = 180.0 / std::f64::consts::PI;
        arrows.push(StuckArrow {
            part,
            at,
            yaw: ((fx as f64).atan2(fz as f64) * deg) as f32,
            pitch: ((fy as f64).atan2(h as f64) * deg) as f32,
        });
    }
    arrows
}

/// `RendererLivingEntity.renderArrowsStuckInEntity` (with CheatBreaker's
/// lighting change: the item lighting stays on): `RenderArrow` draws each
/// arrow at its point, in the part's transform.
fn render_stuck_arrows(
    t: &mut Tess,
    rc: &mut RenderCtx,
    model: &ModelBiped,
    p: &PlayerPose,
    scale: f32,
) {
    if p.arrow_count <= 0 {
        return;
    }
    let parts = model.box_list();
    // new EntityArrow(world, x, y, z): no shake, not in the ground.
    let mut arrow = Arrow::new(0.0, 0.0, 0.0);
    for a in stuck_arrows(model, p.arrow_count, p.entity_id) {
        t.push();
        parts[a.part].post_render(t, scale);
        t.translate(a.at[0], a.at[1], a.at[2]);
        arrow.e.rotation_yaw = a.yaw;
        arrow.e.prev_rotation_yaw = a.yaw;
        arrow.e.rotation_pitch = a.pitch;
        arrow.e.prev_rotation_pitch = a.pitch;
        super::projectile::render_arrow(t, rc, &arrow, Vec3::ZERO, 0.0);
        t.pop();
    }
}

/// One dragon wing (`ModelDragon.wing` with its `wingTip`), on a
/// `256 × 256` texture laid out like the ender dragon's, posed for the
/// flap `f` (radians through the beat).
fn dragon_wing(f: f32) -> (ModelRenderer, ModelRenderer) {
    let (sin, cos) = (MathHelper::sin, MathHelper::cos);
    let mut wing = ModelRenderer::new(256, 256, 0, 0);
    wing.set_texture_offset(112, 88);
    wing.add_box(-56.0, -4.0, -4.0, 56, 8, 8, 0.0);
    wing.set_texture_offset(-56, 88);
    wing.add_box(-56.0, 0.0, 2.0, 56, 0, 56, 0.0);
    let mut tip = ModelRenderer::new(256, 256, 0, 0);
    tip.set_rotation_point(-56.0, 0.0, 0.0);
    tip.set_texture_offset(112, 136);
    tip.add_box(-56.0, -2.0, -2.0, 56, 4, 4, 0.0);
    tip.set_texture_offset(-56, 144);
    tip.add_box(-56.0, 0.0, 2.0, 56, 0, 56, 0.0);
    // ModelDragon's beat, tilted down behind the back so the skin shows,
    // and flapping gently.
    wing.rotate_angle = [0.75 - cos(f) * 0.2, 0.25, (sin(f) + 0.125) * 0.45 + 0.05];
    tip.rotate_angle = [0.0, 0.0, -(sin(f + 2.0) + 0.5) * 0.75];
    (wing, tip)
}

/// CheatBreaker's dragon wings on the player's back: both of the dragon's
/// wings, scaled down, flapping slowly (`age` is `ticksExisted +
/// partial`), lower while sneaking. `scale` is the model's (1/16).
fn render_wings(t: &mut Tess, age: f32, sneak: bool, scale: f32) {
    let f = age * 0.09;
    let (wing, tip) = dragon_wing(f);
    t.push();
    // Between the shoulder blades, just behind the body.
    t.translate(0.0, if sneak { 0.2 } else { 0.125 }, 0.14);
    if sneak {
        t.rotate(28.6, 1.0, 0.0, 0.0);
    }
    let size = 0.15;
    t.scale(size, size, size);
    // RenderDragon draws its wings with face culling: the membrane is a
    // box of no thickness, whose top and bottom (different parts of the
    // texture) would fight over the same pixels and flicker. The mirrored
    // wing culls front faces, as RenderDragon's `glCullFace(GL_FRONT)`.
    let saved = t.state;
    t.state.cull = true;
    for side in [1.0f32, -1.0] {
        t.cull_front = side < 0.0;
        t.push();
        t.scale(side, 1.0, 1.0);
        t.translate(-12.0 * scale, 0.0, 0.0);
        wing.post_render(t, scale);
        let mut bare = wing.clone();
        bare.rotation_point = [0.0; 3];
        bare.rotate_angle = [0.0; 3];
        bare.render(t, scale);
        tip.render(t, scale);
        t.pop();
    }
    t.cull_front = false;
    t.state = saved;
    t.pop();
}

/// `RendererLivingEntity.doRender` from `rotateCorpse` on, for a player
/// whose feet are at the origin: the model in its skin, its armor, the
/// helmet block, deadmau5's ears, the cape, the held item and the hurt
/// tint.
pub fn render_model(
    t: &mut Tess,
    rc: &mut RenderCtx,
    player: &PlayerState,
    p: &PlayerPose,
    look: &PlayerLook,
) {
    let held = player.inventory.current_item();
    let using = held.filter(|_| p.using_item);
    let action = using.map(|s| tool::use_action(s.item));
    let pose_held = if action == Some(UseAction::Block) {
        3
    } else if held.is_some() {
        1
    } else {
        0
    };
    let pose = Pose {
        limb_swing: p.limb_swing,
        limb_swing_amount: p.limb_swing_amount,
        age: p.age,
        head_yaw: p.head_yaw - p.body_yaw,
        head_pitch: p.pitch,
        swing: p.swing,
        held_item_right: pose_held,
        aimed_bow: action == Some(UseAction::Bow),
        sneak: p.sneak,
    };

    let saved_state = t.state;
    let base = t.state;
    t.push();
    // glDisable(GL_CULL_FACE)
    t.state = TessState {
        cull: false,
        alpha_test: AlphaTest::Default,
        ..base
    };
    // rotateCorpse
    t.rotate(180.0 - p.body_yaw, 0.0, 1.0, 0.0);
    if let Some(death_time) = p.dying {
        let mut f = death_time / 20.0 * 1.6;
        f = MathHelper::sqrt_float(f);
        if f > 1.0 {
            f = 1.0;
        }
        // getDeathMaxRotation
        t.rotate(f * 90.0, 0.0, 0.0, 1.0);
    }
    let scale = 0.0625f32;
    t.scale(-1.0, -1.0, 1.0);
    // preRenderCallback
    t.scale(0.9375, 0.9375, 0.9375);
    t.translate(0.0, -24.0 * scale - 0.007_812_5, 0.0);

    // renderModel: an invisible entity only sets the rotation angles.
    // The emote playing poses the body over setRotationAngles.
    // The cosmetics: this client's own, or what another player shares.
    let worn = if look.local {
        Some(rc.cosmetics.clone())
    } else {
        (!rc.others.is_empty())
            .then(|| rc.others.get(&look.key).cloned())
            .flatten()
    }
    .unwrap_or_default();
    let emote = worn.emote.map(|e| (e.emote, rc.now_ms - e.started_ms));
    let pose_model = |m: &mut ModelBiped| {
        pose.apply(m);
        if let Some((e, ms)) = emote {
            e.apply(m, ms);
        }
    };
    let mut model = ModelBiped::new(0.0);
    pose_model(&mut model);
    let skin = rc.player_texture(look.skin.as_deref());
    t.bind(skin);
    t.set_color(1.0, 1.0, 1.0, 1.0);
    if !p.invisible {
        model.render_parts(t, scale);
    }

    // The armor passes.
    let mut armor = Vec::new();
    for pass in 0..4 {
        let Some((mut m, texture, color, overlay)) = armor_pass(rc, player, pass) else {
            continue;
        };
        pose_model(&mut m);
        t.bind(texture);
        t.set_color(color[0], color[1], color[2], 1.0);
        let start = t.vertices.len();
        m.render_parts(t, scale);
        let drawn = start..t.vertices.len();
        if let Some(overlay) = overlay {
            t.bind(overlay);
            t.set_color(1.0, 1.0, 1.0, 1.0);
            m.render_parts(t, scale);
        }
        // shouldRenderPass's 15: enchanted armor glints.
        let enchanted = player.inventory.armor[3 - pass]
            .as_ref()
            .is_some_and(mc_item::enchantment::is_enchanted);
        if let (true, Some(tint)) = (enchanted, rc.glint.armor()) {
            render_armor_glint(t, rc, (&m, drawn), scale, tint, p.age);
        }
        armor.push(m);
    }
    t.set_color(1.0, 1.0, 1.0, 1.0);

    // renderEquippedItems
    t.state = TessState { cull: true, ..base };
    render_stuck_arrows(t, rc, &model, p, scale);
    if let Some(helmet) = player.inventory.armor[3].as_ref()
        && block_in_3d(helmet).is_some()
    {
        t.push();
        model.head.post_render(t, scale);
        let f = 0.625;
        t.translate(0.0, -0.25, 0.0);
        t.rotate(90.0, 0.0, 1.0, 0.0);
        t.scale(f, -f, -f);
        render_item(t, rc, helmet, p.holder);
        t.pop();
    }
    // deadmau5's ears and the cape, with no face culling (doRender's
    // glDisable(GL_CULL_FACE)).
    t.state = TessState {
        cull: false,
        alpha_test: AlphaTest::Default,
        ..base
    };
    t.set_color(1.0, 1.0, 1.0, 1.0);
    if look.ears {
        t.bind(skin);
        let yaw = p.yaw - p.body_yaw;
        for i in 0..2 {
            t.push();
            t.rotate(yaw, 0.0, 1.0, 0.0);
            t.rotate(p.pitch, 1.0, 0.0, 0.0);
            t.translate(0.375 * (i * 2 - 1) as f32, 0.0, 0.0);
            t.translate(0.0, -0.375, 0.0);
            t.rotate(-p.pitch, 1.0, 0.0, 0.0);
            t.rotate(-yaw, 0.0, 1.0, 0.0);
            let f = 1.333_333_4;
            t.scale(f, f, f);
            model.render_ears(t, scale);
            t.pop();
        }
    }
    // CheatBreaker's cape, worn over the account's own.
    let cb_cape = worn.cape.clone().filter(|_| !p.invisible);
    let cape = match cb_cape {
        Some(name) => Some(rc.texture(&crate::cb::cosmetics::cape_texture(&name)).0),
        None => look.cape.as_deref().map(|c| rc.player_texture(Some(c))),
    };
    if let Some(texture) = cape {
        t.bind(texture);
        t.push();
        t.translate(0.0, 0.0, 0.125);
        let [x, z] = cape_angles(p);
        t.rotate(x, 1.0, 0.0, 0.0);
        t.rotate(z, 0.0, 0.0, 1.0);
        t.rotate(-z, 0.0, 1.0, 0.0);
        t.rotate(180.0, 0.0, 1.0, 0.0);
        model.render_cloak(t, scale);
        t.pop();
    }
    if let Some(wings) = worn.wings.clone().filter(|_| !p.invisible) {
        let (texture, _, _) = rc.texture(&crate::cb::cosmetics::wings_texture(&wings));
        t.bind(texture);
        t.set_color(1.0, 1.0, 1.0, 1.0);
        render_wings(t, p.age, p.sneak, scale);
    }
    t.state = TessState { cull: true, ..base };
    if let Some(stack) = held {
        render_held_item(t, rc, p.using_item, p.holder, &model, stack);
    }

    // The tint while hurt or dying (red, or Hit Color's), drawn over the
    // model at equal depth.
    let tint = p
        .hurt_tint
        .and_then(|h| rc.hit_color.tint(h.hurt_time, h.death_time, h.brightness));
    if let Some(tint) = tint {
        let lighting = t.lighting();
        let light = t.brightness();
        // The lightmap unit is off for this pass; GL_LIGHTING stays on.
        t.set_brightness([1.0; 3]);
        t.state = blended(TessState {
            cull: false,
            alpha_test: AlphaTest::Off,
            depth_equal: true,
            ..base
        });
        t.bind(TextureId::WHITE);
        let [r, g, b, a] = tint.color;
        t.set_color(r, g, b, a);
        model.render_parts(t, scale);
        if tint.armor {
            for m in &armor {
                t.set_color(r, g, b, a);
                m.render_parts(t, scale);
            }
        }
        t.set_brightness(light);
        t.set_lighting(lighting);
    }

    t.pop();
    t.state = saved_state;
    t.set_color(1.0, 1.0, 1.0, 1.0);
}

/// `RenderPlayer.renderFirstPersonArm`: the bare right arm, in the skin
/// (`getLocationSkin`) `skin` names.
pub fn render_first_person_arm(t: &mut Tess, rc: &mut RenderCtx, skin: Option<&str>) {
    let mut model = ModelBiped::new(0.0);
    model.on_ground = 0.0;
    model.set_rotation_angles(0.0, 0.0, 0.0, 0.0, 0.0);
    let skin = rc.player_texture(skin);
    t.bind(skin);
    t.set_color(1.0, 1.0, 1.0, 1.0);
    model.right_arm.render(t, 0.0625);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_armor_glint_turns_its_layers_apart_and_scrolls_with_age() {
        let at = |m: glam::Mat4, u: f32, v: f32| {
            let p = m * glam::Vec4::new(u, v, 0.0, 1.0);
            [p.x, p.y]
        };
        // A third of the texture, turned 30° and −30°.
        for (layer, deg) in [(0, 30f32), (1, -30.0)] {
            let [u, v] = at(armor_glint_matrix(layer, 0.0), 1.0, 0.0);
            let a = deg.to_radians();
            assert!((u - a.cos() / 3.0).abs() < 1e-6 && (v - a.sin() / 3.0).abs() < 1e-6);
        }
        // 50 ticks in: the first layer has slid 50 × 0.001 × 20 = 1 along
        // its turned v axis, the second four times as far.
        let a = 30f32.to_radians();
        let [u, v] = at(armor_glint_matrix(0, 50.0), 0.0, 0.0);
        assert!((u + a.sin() / 3.0).abs() < 1e-5 && (v - a.cos() / 3.0).abs() < 1e-5);
        let [u, v] = at(armor_glint_matrix(1, 50.0), 0.0, 0.0);
        assert!((u - 4.0 * a.sin() / 3.0).abs() < 1e-5 && (v - 4.0 * a.cos() / 3.0).abs() < 1e-5);
    }

    #[test]
    fn armor_textures_are_named_as_get_armor_resource_names_them() {
        for material in ["leather", "chainmail", "iron", "diamond", "gold"] {
            for layer in [1u8, 2] {
                assert_eq!(
                    armor_texture(material, layer, false),
                    format!("minecraft/textures/models/armor/{material}_layer_{layer}.png")
                );
                assert_eq!(
                    armor_texture(material, layer, true),
                    format!("minecraft/textures/models/armor/{material}_layer_{layer}_overlay.png")
                );
            }
        }
    }

    #[test]
    fn stuck_arrows_land_in_the_same_places_every_frame() {
        let model = ModelBiped::new(0.0);
        let a = stuck_arrows(&model, 3, 0);
        assert_eq!(a.len(), 3);
        assert_eq!(a, stuck_arrows(&model, 3, 0));
        // new Random(0).nextInt(9) is 6: bipedLeftArm, the seventh renderer
        // the constructor makes.
        assert_eq!(a[0].part, 6);
        for s in &a {
            let b = &model.box_list()[s.part].cubes[0];
            for i in 0..3 {
                assert!(s.at[i] >= b.min[i] / 16.0 && s.at[i] <= b.max[i] / 16.0);
            }
            assert!((-180.0..=180.0).contains(&s.yaw));
            assert!((-90.0..=90.0).contains(&s.pitch));
        }
        assert_ne!(stuck_arrows(&model, 1, 1)[0], a[0]);
        let pose = PlayerPose {
            arrow_count: 2,
            ..PlayerPose::default()
        };
        assert_eq!(pose.hiding_stuck_arrows(false).arrow_count, 2);
        assert_eq!(pose.hiding_stuck_arrows(true).arrow_count, 0);
    }

    #[test]
    fn rotation_interpolates_across_the_wrap() {
        assert_eq!(interpolate_rotation(170.0, -170.0, 0.5), 180.0);
        assert_eq!(interpolate_rotation(10.0, 30.0, 0.25), 15.0);
    }

    #[test]
    fn the_cape_hangs_lifts_and_swings() {
        let still = PlayerPose::default();
        assert_eq!(cape_angles(&still), [6.0, 0.0]);
        assert_eq!(
            cape_angles(&PlayerPose {
                sneak: true,
                ..still
            }),
            [31.0, 0.0]
        );
        // Facing south (+z) with the point 0.1 behind: it lifts by 5°.
        let moving = PlayerPose {
            cape_offset: [0.0, 0.0, -0.1],
            ..still
        };
        let [x, z] = cape_angles(&moving);
        assert!((x - 11.0).abs() < 1e-4 && z.abs() < 1e-4, "{x} {z}");
        // Ahead of the player it hangs; to its side it turns.
        let ahead = PlayerPose {
            cape_offset: [0.0, 0.0, 0.1],
            ..still
        };
        assert!((cape_angles(&ahead)[0] - 6.0).abs() < 1e-4);
        let side = PlayerPose {
            cape_offset: [0.2, 0.0, 0.0],
            ..still
        };
        let [x, z] = cape_angles(&side);
        assert!((x - 6.0).abs() < 1e-4 && (z + 10.0).abs() < 1e-3, "{x} {z}");
        // The point's height lifts it, between −6° and 32°.
        let high = PlayerPose {
            cape_offset: [0.0, 10.0, 0.0],
            ..still
        };
        assert_eq!(cape_angles(&high)[0], 38.0);
        let low = PlayerPose {
            cape_offset: [0.0, -10.0, 0.0],
            ..still
        };
        assert_eq!(cape_angles(&low)[0], 0.0);
        // The walking bob.
        let walking = PlayerPose {
            walked: 0.25,
            camera_yaw: 0.1,
            ..still
        };
        let bob = MathHelper::sin(1.5) * 32.0 * 0.1;
        assert!((cape_angles(&walking)[0] - (6.0 + bob)).abs() < 1e-4);
    }

    #[test]
    fn a_look_shows_the_cape_unless_hidden_or_invisible() {
        let mut t = PlayerTextures {
            skin: Some("skins/s".into()),
            cape: Some("skins/c".into()),
            of_cape: None,
        };
        let look = PlayerLook::new(&t, "Notch", true, false, 0);
        assert_eq!(look.skin.as_deref(), Some("skins/s"));
        assert_eq!(look.cape.as_deref(), Some("skins/c"));
        assert!(!look.ears);
        assert!(PlayerLook::new(&t, "Notch", false, false, 0).cape.is_none());
        assert!(PlayerLook::new(&t, "Notch", true, true, 0).cape.is_none());
        assert!(PlayerLook::new(&t, "Notch", true, false, 2).cape.is_none());
        assert!(PlayerLook::new(&t, "deadmau5", true, false, 0).ears);
        t.skin = None;
        assert!(!PlayerLook::new(&t, "deadmau5", true, false, 0).ears);
    }

    #[test]
    fn the_ears_turn_with_the_head() {
        let mut m = ModelBiped::new(0.0);
        m.set_rotation_angles(0.0, 0.0, 0.0, 30.0, -20.0);
        let mut t = Tess::new(16, 16);
        m.render_ears(&mut t, 0.0625);
        assert_eq!(m.ears.rotate_angle[..2], m.head.rotate_angle[..2]);
        assert_eq!(m.ears.rotation_point[..2], [0.0, 0.0]);
        assert_eq!(m.cloak.cubes.len(), 1);
    }

    #[test]
    fn armor_textures_follow_the_material() {
        let s = |n: &str| ItemStack::new(mc_item::item_by_name(n).unwrap(), 1, 0);
        assert_eq!(armor_material(&s("golden_helmet")), Some("gold"));
        assert_eq!(armor_material(&s("chainmail_boots")), Some("chainmail"));
        assert_eq!(armor_material(&s("diamond_leggings")), Some("diamond"));
        assert_eq!(leather_color(&s("leather_chestplate")), 0xA0_6540);
    }
}
