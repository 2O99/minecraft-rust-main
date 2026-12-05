//! The local player: `EntityPlayerSP` with the parts of `EntityPlayer`,
//! `EntityLivingBase` and `Entity` it runs every tick.
//!
//! In single player vanilla simulates two player entities: the client's
//! `EntityClientPlayerMP` (input, movement, animation) and the integrated
//! server's `EntityPlayerMP` (health, hunger, damage), kept in step by
//! packets. This port has one world, so both halves run on this entity: the
//! client movement code as written, and the server-only branches
//! (`!worldObj.isClient`) for damage, air, fire and food.

use super::attributes::{self, AttributeModifier};
use super::{Entity, Events, MoveOpts, MoveReport};
use crate::player::{MAX_AIR, PlayerState};
use crate::world_view::ClientWorld;
use mc_core::{JavaRandom, MathHelper, Vec3};
use mc_item::potion::{self, PotionEffect};
use mc_item::{ItemStack, tool};
use mc_world::block::shape::{self, BlockHit};
use std::f32::consts::PI;

/// `KeyBinding.getIsKeyPressed` for the movement keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InputState {
    pub forward: bool,
    pub back: bool,
    pub left: bool,
    pub right: bool,
    pub jump: bool,
    pub sneak: bool,
    pub sprint: bool,
}

/// `MovementInput`
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MovementInput {
    pub move_strafe: f32,
    pub move_forward: f32,
    pub jump: bool,
    pub sneak: bool,
}

impl MovementInput {
    /// `MovementInputFromOptions.updatePlayerMoveState`
    pub fn update(&mut self, keys: &InputState) {
        self.move_strafe = 0.0;
        self.move_forward = 0.0;
        if keys.forward {
            self.move_forward += 1.0;
        }
        if keys.back {
            self.move_forward -= 1.0;
        }
        if keys.left {
            self.move_strafe += 1.0;
        }
        if keys.right {
            self.move_strafe -= 1.0;
        }
        self.jump = keys.jump;
        self.sneak = keys.sneak;
        if self.sneak {
            self.move_strafe = (self.move_strafe as f64 * 0.3) as f32;
            self.move_forward = (self.move_forward as f64 * 0.3) as f32;
        }
    }
}

/// `DamageSource`: the sources that can hurt the player without another
/// entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DamageSource {
    InFire,
    OnFire,
    Lava,
    InWall,
    Drown,
    Starve,
    Cactus,
    Fall,
    OutOfWorld,
    Generic,
    /// `magic`: poison and harming.
    Magic,
    /// `wither`: the wither effect.
    Wither,
    /// `causeMobDamage`: a melee hit by a mob (difficulty scaled).
    Mob,
}

impl DamageSource {
    /// `isUnblockable`: armor does not reduce it.
    pub fn is_unblockable(self) -> bool {
        matches!(
            self,
            DamageSource::OnFire
                | DamageSource::InWall
                | DamageSource::Drown
                | DamageSource::Starve
                | DamageSource::Fall
                | DamageSource::OutOfWorld
                | DamageSource::Generic
                | DamageSource::Magic
                | DamageSource::Wither
        )
    }

    /// `isFireDamage`: fire resistance stops it.
    pub fn is_fire_damage(self) -> bool {
        matches!(
            self,
            DamageSource::InFire | DamageSource::OnFire | DamageSource::Lava
        )
    }

    /// `isDamageAbsolute`: resistance does not reduce it.
    pub fn is_damage_absolute(self) -> bool {
        self == DamageSource::Starve
    }

    /// `canHarmInCreative`
    pub fn can_harm_in_creative(self) -> bool {
        self == DamageSource::OutOfWorld
    }

    /// `isDifficultyScaled`
    pub fn is_difficulty_scaled(self) -> bool {
        self == DamageSource::Mob
    }

    /// `getHungerDamage`: 0 for the sources that bypass armor.
    pub fn hunger_damage(self) -> f32 {
        if self.is_unblockable() { 0.0 } else { 0.3 }
    }

    /// `damageType`: the key of the `death.attack.<type>` message.
    pub fn damage_type(self) -> &'static str {
        match self {
            DamageSource::InFire => "inFire",
            DamageSource::OnFire => "onFire",
            DamageSource::Lava => "lava",
            DamageSource::InWall => "inWall",
            DamageSource::Drown => "drown",
            DamageSource::Starve => "starve",
            DamageSource::Cactus => "cactus",
            DamageSource::Fall => "fall",
            DamageSource::OutOfWorld => "outOfWorld",
            DamageSource::Generic => "generic",
            DamageSource::Magic => "magic",
            DamageSource::Wither => "wither",
            DamageSource::Mob => "mob",
        }
    }
}

/// World rules the player tick reads (`World.difficultySetting`, game
/// rules) and the sprint key.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TickEnv {
    /// `EnumDifficulty` id: 0 peaceful … 3 hard.
    pub difficulty: u32,
    /// Game rule `naturalRegeneration`.
    pub natural_regeneration: bool,
    /// Game rule `keepInventory`.
    pub keep_inventory: bool,
    /// `World.skylightSubtracted`
    pub skylight_subtracted: i32,
    /// `World.isRaining`
    pub raining: bool,
    /// The player is an `EntityClientPlayerMP` on a server's world
    /// (`worldObj.isClient`): the server deals the damage, heals, burns
    /// and feeds it, and tells the client.
    pub remote: bool,
    /// The server speaks 1.8 (through the protocol 47 translator), whose
    /// anticheats predict 1.8's movement: there a sprint doubles the
    /// flying speed.
    pub v1_8: bool,
}

impl Default for TickEnv {
    fn default() -> Self {
        TickEnv {
            difficulty: 2,
            natural_regeneration: true,
            keep_inventory: false,
            skylight_subtracted: 0,
            raining: false,
            remote: false,
            v1_8: false,
        }
    }
}

/// The player's eye height above `posY` (`EntityPlayer.getEyeHeight`): the
/// client player's `posY` already is at eye level (`yOffset` 1.62).
pub const EYE_HEIGHT: f32 = 0.12;
/// `EntityPlayer.yOffset`
pub const Y_OFFSET: f32 = 1.62;

/// A crumb `EntityPlayer.updateItemUse` throws while eating: the food's
/// `iconcrack_` particle (with the damage value for an item with
/// subtypes), from below and in front of `eyes` (the position plus
/// `getEyeHeight`), flying out and up the way the player faces. `rand` is
/// the player's own; `math` stands in for `Math.random()`. Returns the
/// particle's name, position and motion.
pub fn eating_crumb(
    rand: &mut JavaRandom,
    math: &mut JavaRandom,
    eyes: [f64; 3],
    yaw: f32,
    pitch: f32,
    stack: &ItemStack,
) -> (String, [f64; 3], [f64; 3]) {
    let (ax, ay) = (-pitch * PI / 180.0, -yaw * PI / 180.0);
    let motion = Vec3::new(
        (rand.next_float() as f64 - 0.5) * 0.1,
        math.next_double() * 0.1 + 0.1,
        0.0,
    )
    .rotate_around_x(ax)
    .rotate_around_y(ay);
    let pos = Vec3::new(
        (rand.next_float() as f64 - 0.5) * 0.3,
        -(rand.next_float() as f64) * 0.6 - 0.3,
        0.6,
    )
    .rotate_around_x(ax)
    .rotate_around_y(ay)
    .add_vector(eyes[0], eyes[1], eyes[2]);
    let mut name = format!("iconcrack_{}", stack.item.id);
    if stack.item.has_subtypes {
        name.push_str(&format!("_{}", stack.damage));
    }
    (
        name,
        [pos.x, pos.y, pos.z],
        [motion.x, motion.y + 0.05, motion.z],
    )
}

/// `EntityPlayerSP`
#[derive(Debug, Clone)]
pub struct PlayerEntity {
    pub e: Entity,

    // --- EntityLivingBase ---
    pub is_swing_in_progress: bool,
    pub swing_progress_int: i32,
    pub swing_progress: f32,
    pub prev_swing_progress: f32,
    pub hurt_time: i32,
    pub max_hurt_time: i32,
    pub attacked_at_yaw: f32,
    pub death_time: i32,
    pub hurt_resistant_time: i32,
    pub max_hurt_resistant_time: i32,
    last_damage: f32,
    pub prev_limb_swing_amount: f32,
    pub limb_swing_amount: f32,
    pub limb_swing: f32,
    pub render_yaw_offset: f32,
    pub prev_render_yaw_offset: f32,
    pub rotation_yaw_head: f32,
    pub prev_rotation_yaw_head: f32,
    pub jump_movement_factor: f32,
    /// `landMovementFactor` (`setAIMoveSpeed`).
    land_movement_factor: f32,
    move_strafing: f32,
    move_forward: f32,
    is_jumping: bool,
    jump_ticks: i32,
    /// `EntityLivingBase.cameraPitch`: the view tilt while falling.
    pub camera_pitch: f32,
    pub prev_camera_pitch: f32,
    /// `dead`: `onDeath` ran.
    pub dead: bool,
    /// The source of the damage that killed the player.
    pub death_cause: Option<DamageSource>,

    // --- EntityPlayer ---
    /// `cameraYaw`: the view bobbing amplitude.
    pub camera_yaw: f32,
    pub prev_camera_yaw: f32,
    fly_toggle_timer: i32,
    speed_in_air: f32,
    /// `itemInUseCount`: ticks left of the item being used (eating,
    /// blocking), 0 when none is.
    pub item_in_use_count: i32,
    /// The hotbar slot of `itemInUse`.
    pub item_in_use_slot: Option<usize>,
    /// The point the cape swings towards.
    pub cape: super::CapeChase,
    /// `DataWatcher` 16 (bit 1 `getHideCape`).
    pub player_flags: u8,

    // --- AbstractClientPlayer ---
    /// The skin and capes the skin manager gave.
    pub textures: super::PlayerTextures,

    // --- EntityPlayerSP ---
    pub movement_input: MovementInput,
    sprint_toggle_timer: i32,
    pub sprinting_ticks_left: i32,
    sprinting: bool,
    pub render_arm_yaw: f32,
    pub render_arm_pitch: f32,
    pub prev_render_arm_yaw: f32,
    pub prev_render_arm_pitch: f32,
    /// `timeInPortal`: how far the view is warped (0–1), by nausea here
    /// (standing in a nether portal, `inPortal`, is not simulated).
    pub time_in_portal: f32,
    pub prev_time_in_portal: f32,
    /// `DataWatcher` entry 0 as a server last sent it (bit 0 burning, bit
    /// 5 invisible; a single-player world sets the invisible bit itself).
    pub watched_flags: u8,
    /// `potionsNeedUpdate`: the effects changed since the potion colour
    /// was last worked out.
    potions_need_update: bool,
    /// `DataWatcher` entry 7: the colour of the effects' swirls (0 none).
    pub potion_color: i32,
    /// `DataWatcher` entry 8: every effect is a beacon's (fainter swirls).
    pub potion_ambient: bool,
    /// `DataWatcher` entry 9: `getArrowCountInEntity`, the arrows stuck in
    /// the player, as the server counts them.
    pub arrow_count: i32,
    /// `EntityClientPlayerMP.sendPlayerAbilities`: the abilities as they
    /// were each time flying started or stopped, for a server to hear of.
    pub ability_updates: Vec<crate::player::Capabilities>,
    /// The `Block.onEntityWalking` calls `Entity.moveEntity` made with its
    /// step sounds, for the game to carry out: the position and the block
    /// stepped on.
    pub walked_on: Vec<(i32, i32, i32, u16)>,
}

impl Default for PlayerEntity {
    fn default() -> Self {
        Self::new()
    }
}

impl PlayerEntity {
    /// `EntityPlayer(World, GameProfile)`
    pub fn new() -> Self {
        let mut e = Entity::new();
        e.y_offset = Y_OFFSET;
        e.step_height = 0.5;
        e.fire_resistance = 20;
        e.set_size(0.6, 1.8);
        PlayerEntity {
            e,
            is_swing_in_progress: false,
            swing_progress_int: 0,
            swing_progress: 0.0,
            prev_swing_progress: 0.0,
            hurt_time: 0,
            max_hurt_time: 0,
            attacked_at_yaw: 0.0,
            death_time: 0,
            hurt_resistant_time: 0,
            max_hurt_resistant_time: 20,
            last_damage: 0.0,
            prev_limb_swing_amount: 0.0,
            limb_swing_amount: 0.0,
            limb_swing: 0.0,
            render_yaw_offset: 0.0,
            prev_render_yaw_offset: 0.0,
            rotation_yaw_head: 0.0,
            prev_rotation_yaw_head: 0.0,
            jump_movement_factor: 0.02,
            land_movement_factor: 0.1,
            move_strafing: 0.0,
            move_forward: 0.0,
            is_jumping: false,
            jump_ticks: 0,
            camera_pitch: 0.0,
            prev_camera_pitch: 0.0,
            dead: false,
            death_cause: None,
            camera_yaw: 0.0,
            prev_camera_yaw: 0.0,
            fly_toggle_timer: 0,
            speed_in_air: 0.02,
            item_in_use_count: 0,
            item_in_use_slot: None,
            cape: super::CapeChase::default(),
            player_flags: 0,
            textures: super::PlayerTextures::default(),
            movement_input: MovementInput::default(),
            sprint_toggle_timer: 0,
            sprinting_ticks_left: 0,
            sprinting: false,
            render_arm_yaw: 0.0,
            render_arm_pitch: 0.0,
            prev_render_arm_yaw: 0.0,
            prev_render_arm_pitch: 0.0,
            time_in_portal: 0.0,
            prev_time_in_portal: 0.0,
            watched_flags: 0,
            potions_need_update: true,
            potion_color: 0,
            potion_ambient: false,
            arrow_count: 0,
            ability_updates: Vec::new(),
            walked_on: Vec::new(),
        }
    }

    /// Place the player with its feet at `(x, y, z)`
    /// (`setLocationAndAngles`, which adds `yOffset`).
    pub fn place(&mut self, x: f64, feet_y: f64, z: f64, yaw: f32, pitch: f32) {
        self.e.y_size = 0.0;
        self.e.set_location_and_angles(x, feet_y, z, yaw, pitch);
        self.e.prev_rotation_yaw = yaw;
        self.e.prev_rotation_pitch = pitch;
        self.render_yaw_offset = yaw;
        self.prev_render_yaw_offset = yaw;
        self.rotation_yaw_head = yaw;
        self.prev_rotation_yaw_head = yaw;
        self.render_arm_yaw = yaw;
        self.prev_render_arm_yaw = yaw;
        self.render_arm_pitch = pitch;
        self.prev_render_arm_pitch = pitch;
        self.e.motion_x = 0.0;
        self.e.motion_y = 0.0;
        self.e.motion_z = 0.0;
        self.e.fall_distance = 0.0;
    }

    /// The feet position saved as `Pos` in `level.dat` (`boundingBox.minY`
    /// is what the server-side player's `posY` holds).
    pub fn feet(&self) -> (f64, f64, f64) {
        (self.e.pos_x, self.e.bounding_box.min_y, self.e.pos_z)
    }

    /// `isSneaking`
    pub fn is_sneaking(&self) -> bool {
        self.movement_input.sneak
    }

    /// `isSprinting`
    pub fn is_sprinting(&self) -> bool {
        self.sprinting
    }

    /// `EntityPlayerSP.setSprinting` → `EntityLivingBase.setSprinting`:
    /// the sprint boost comes off the movement speed and, when sprinting,
    /// goes back on.
    pub fn set_sprinting(&mut self, state: &mut PlayerState, sprinting: bool) {
        self.sprinting = sprinting;
        if let Some(speed) = state.attributes.get_mut(attributes::MOVEMENT_SPEED) {
            let boost = attributes::sprint_modifier();
            if speed.modifier(boost.uuid).is_some() {
                speed.remove(boost.uuid);
            }
            if sprinting {
                speed.apply(boost);
            }
        }
        self.sprinting_ticks_left = if sprinting { 600 } else { 0 };
    }

    /// `isInvisible`: flag 5 of `DataWatcher` entry 0.
    pub fn is_invisible(&self) -> bool {
        self.watched_flags & (1 << 5) != 0
    }

    /// `setInvisible`
    fn set_invisible(&mut self, invisible: bool) {
        if invisible {
            self.watched_flags |= 1 << 5;
        } else {
            self.watched_flags &= !(1 << 5);
        }
    }

    /// `DataWatcher` entry 0 as a server sent it. The sprint flag is
    /// `Entity.isSprinting` itself, so the server's copy overwrites the
    /// client's (without `EntityPlayerSP.setSprinting`'s countdown); the
    /// sneak flag is not read for the client player, whose
    /// `isSneaking` is the sneak key.
    pub fn set_watched_flags(&mut self, flags: u8) {
        self.watched_flags = flags;
        self.sprinting = flags & (1 << 3) != 0;
    }

    /// `isUsingItem`
    pub fn is_using_item(&self) -> bool {
        self.item_in_use_slot.is_some()
    }

    /// `clearItemInUse`
    pub fn clear_item_in_use(&mut self) {
        self.item_in_use_slot = None;
        self.item_in_use_count = 0;
    }

    /// `isBlocking`
    pub fn is_blocking(&self, state: &PlayerState) -> bool {
        self.item_in_use_slot
            .and_then(|s| state.inventory.main[s].as_ref())
            .is_some_and(|s| tool::use_action(s.item) == tool::UseAction::Block)
    }

    /// `isEntityAlive`
    pub fn is_alive(&self, state: &PlayerState) -> bool {
        !self.e.is_dead && state.health > 0.0
    }

    /// The `generic.movementSpeed` attribute: the walk speed with the
    /// sprint boost and the speed and slowness effects on it.
    fn movement_speed(&self, state: &PlayerState) -> f64 {
        state.attributes.value(attributes::MOVEMENT_SPEED)
    }

    /// `EntityPlayer.getAIMoveSpeed`
    fn ai_move_speed(&self, state: &PlayerState) -> f32 {
        self.movement_speed(state) as f32
    }

    /// `EntityPlayerSP.getFOVMultiplier`: flying and the movement speed
    /// widen the view (not with the Perspective mod's "Static Swiftness"),
    /// a drawn bow narrows it (by the mod's "Aiming Multiplier", vanilla's
    /// 0.15 without it).
    pub fn fov_multiplier(
        &self,
        state: &PlayerState,
        fov: &crate::cb::perspective::FovOptions,
    ) -> f32 {
        let mut f = 1.0f32;
        if state.abilities.flying {
            f *= 1.1;
        }
        let walk = state.abilities.walk_speed;
        if !fov.static_swiftness {
            f = (f as f64 * ((self.movement_speed(state) / walk as f64 + 1.0) / 2.0)) as f32;
        }
        if walk == 0.0 || f.is_nan() || f.is_infinite() {
            f = 1.0;
        }
        let in_use = self
            .item_in_use_slot
            .and_then(|s| state.inventory.main[s].as_ref());
        if let Some(bow) = in_use.filter(|s| s.item.class == "ItemBow") {
            // getItemInUseDuration
            let duration = tool::max_use_duration(bow.item) - self.item_in_use_count;
            let mut drawn = duration as f32 / 20.0;
            if drawn > 1.0 {
                drawn = 1.0;
            } else {
                drawn *= drawn;
            }
            f *= 1.0 - drawn * fov.aiming_multiplier;
        }
        f
    }

    /// `getSwingProgress(partialTicks)`
    pub fn swing_progress_at(&self, partial: f32) -> f32 {
        let mut d = self.swing_progress - self.prev_swing_progress;
        if d < 0.0 {
            d += 1.0;
        }
        self.prev_swing_progress + d * partial
    }

    /// `swingItem`
    pub fn swing_item(&mut self, state: &PlayerState) {
        if !self.is_swing_in_progress
            || self.swing_progress_int >= arm_swing_animation_end(state) / 2
            || self.swing_progress_int < 0
        {
            self.swing_progress_int = -1;
            self.is_swing_in_progress = true;
        }
    }

    /// `updateArmSwingProgress`
    fn update_arm_swing_progress(&mut self, state: &PlayerState) {
        let end = arm_swing_animation_end(state);
        if self.is_swing_in_progress {
            self.swing_progress_int += 1;
            if self.swing_progress_int >= end {
                self.swing_progress_int = 0;
                self.is_swing_in_progress = false;
            }
        } else {
            self.swing_progress_int = 0;
        }
        self.swing_progress = self.swing_progress_int as f32 / end as f32;
    }

    /// `getPosition(partialTicks)`: the eye position.
    pub fn position(&self, partial: f32) -> Vec3 {
        if partial == 1.0 {
            Vec3::new(self.e.pos_x, self.e.pos_y, self.e.pos_z)
        } else {
            let p = partial as f64;
            Vec3::new(
                self.e.prev_pos_x + (self.e.pos_x - self.e.prev_pos_x) * p,
                self.e.prev_pos_y + (self.e.pos_y - self.e.prev_pos_y) * p,
                self.e.prev_pos_z + (self.e.pos_z - self.e.prev_pos_z) * p,
            )
        }
    }

    /// `getLook(partialTicks)`
    pub fn look(&self, partial: f32) -> Vec3 {
        let (yaw, pitch) = if partial == 1.0 {
            (self.e.rotation_yaw, self.e.rotation_pitch)
        } else {
            (
                self.e.prev_rotation_yaw
                    + (self.e.rotation_yaw - self.e.prev_rotation_yaw) * partial,
                self.e.prev_rotation_pitch
                    + (self.e.rotation_pitch - self.e.prev_rotation_pitch) * partial,
            )
        };
        let f1 = MathHelper::cos(-yaw * 0.017_453_292 - PI);
        let f2 = MathHelper::sin(-yaw * 0.017_453_292 - PI);
        let f3 = -MathHelper::cos(-pitch * 0.017_453_292);
        let f4 = MathHelper::sin(-pitch * 0.017_453_292);
        Vec3::new((f2 * f3) as f64, f4 as f64, (f1 * f3) as f64)
    }

    /// `rayTrace(distance, partialTicks)`: the block the player looks at.
    pub fn ray_trace(&self, world: &ClientWorld, distance: f64, partial: f32) -> Option<BlockHit> {
        let start = self.position(partial);
        let look = self.look(partial);
        let end = start.add_vector(look.x * distance, look.y * distance, look.z * distance);
        // Vanilla passes `returnLastUncollidableBlock = true`, which turns a
        // miss into a `MISS` result; a miss is `None` here.
        shape::ray_trace_blocks(world, start, end, false, false, false)
    }

    /// `addExhaustion`
    pub fn add_exhaustion(&self, state: &mut PlayerState, amount: f32) {
        if !state.abilities.invulnerable {
            state.food.exhaustion = (state.food.exhaustion + amount).min(40.0);
        }
    }

    /// `heal`
    pub fn heal(&self, state: &mut PlayerState, amount: f32) {
        if state.health > 0.0 {
            state.set_health(state.health + amount);
        }
    }

    /// `addPotionEffect`: a player takes every effect (`isPotionApplicable`
    /// turns some away only from the undead). An effect of a potion already
    /// active merges into it (`PotionEffect.combine`). `remote` is
    /// `worldObj.isClient`: only a server's world changes the attributes.
    pub fn add_potion_effect(
        &mut self,
        state: &mut PlayerState,
        effect: PotionEffect,
        remote: bool,
    ) {
        if potion::by_id(effect.id as i32).is_none() {
            return;
        }
        if let Some(active) = state.effects.get_mut(effect.id) {
            active.combine(&effect);
            let active = *active;
            self.on_changed_potion_effect(state, &active, true, remote);
        } else {
            state.effects.put(effect);
            self.on_new_potion_effect(state, &effect, remote);
        }
    }

    /// `removePotionEffectClient`: a server's `S1EPacketRemoveEntityEffect`.
    pub fn remove_potion_effect_client(&mut self, state: &mut PlayerState, id: u8) {
        state.effects.remove(id);
    }

    /// `clearActivePotions` (milk): only a server's world clears them.
    pub fn clear_active_potions(&mut self, state: &mut PlayerState, remote: bool) {
        if remote {
            return;
        }
        for id in state.effects.ids() {
            if let Some(e) = state.effects.remove(id) {
                self.on_finished_potion_effect(state, &e, remote);
            }
        }
    }

    /// `onNewPotionEffect`
    fn on_new_potion_effect(&mut self, state: &mut PlayerState, e: &PotionEffect, remote: bool) {
        self.potions_need_update = true;
        if !remote {
            apply_potion_attributes(state, e.id, e.amplifier);
        }
    }

    /// `onChangedPotionEffect`
    fn on_changed_potion_effect(
        &mut self,
        state: &mut PlayerState,
        e: &PotionEffect,
        reapply: bool,
        remote: bool,
    ) {
        self.potions_need_update = true;
        if reapply && !remote {
            remove_potion_attributes(state, e.id, e.amplifier);
            apply_potion_attributes(state, e.id, e.amplifier);
        }
    }

    /// `onFinishedPotionEffect`
    fn on_finished_potion_effect(
        &mut self,
        state: &mut PlayerState,
        e: &PotionEffect,
        remote: bool,
    ) {
        self.potions_need_update = true;
        if !remote {
            remove_potion_attributes(state, e.id, e.amplifier);
        }
    }

    /// `Potion.performEffect`: what a ready effect does this tick. On a
    /// client's world each of these is the server's to do (the client
    /// player's `heal`, `attackEntityFrom` and `addExhaustion` do nothing).
    fn perform_effect(
        &mut self,
        state: &mut PlayerState,
        id: u8,
        amplifier: i32,
        env: &TickEnv,
        events: &mut Events,
    ) {
        if env.remote {
            return;
        }
        match id {
            potion::REGENERATION => {
                if state.health < state.max_health() {
                    self.heal(state, 1.0);
                }
            }
            potion::POISON => {
                if state.health > 1.0 {
                    self.attack_entity_from(state, DamageSource::Magic, 1.0, env, events);
                }
            }
            potion::WITHER => {
                self.attack_entity_from(state, DamageSource::Wither, 1.0, env, events);
            }
            potion::HUNGER => self.add_exhaustion(state, 0.025 * (amplifier + 1) as f32),
            potion::SATURATION => state.food.add_stats(amplifier + 1, 1.0),
            // A player is not undead: healing heals and harming hurts.
            potion::INSTANT_HEALTH => {
                let amount = 4i32.wrapping_shl(amplifier as u32).max(0);
                self.heal(state, amount as f32);
            }
            potion::INSTANT_DAMAGE => {
                let amount = 6i32.wrapping_shl(amplifier as u32) as f32;
                self.attack_entity_from(state, DamageSource::Magic, amount, env, events);
            }
            _ => {}
        }
    }

    /// `EntityLivingBase.updatePotionEffects`: each effect acts when it is
    /// ready and counts down (a server's world takes it off when it runs
    /// out), then the swirls of the effects' colour.
    fn update_potion_effects(
        &mut self,
        state: &mut PlayerState,
        env: &TickEnv,
        events: &mut Events,
    ) {
        for id in state.effects.ids() {
            let Some(mut e) = state.effects.get(id).copied() else {
                continue;
            };
            // PotionEffect.onUpdate
            let lasts = if e.duration > 0 {
                if e.potion()
                    .is_some_and(|p| p.is_ready(e.duration, e.amplifier))
                {
                    self.perform_effect(state, id, e.amplifier, env, events);
                }
                e.duration -= 1;
                e.duration > 0
            } else {
                false
            };
            if let Some(active) = state.effects.get_mut(id) {
                active.duration = e.duration;
            }
            if !lasts {
                if !env.remote {
                    state.effects.remove(id);
                    self.on_finished_potion_effect(state, &e, env.remote);
                }
            } else if e.duration % 600 == 0 {
                self.on_changed_potion_effect(state, &e, false, env.remote);
            }
        }

        if self.potions_need_update {
            if !env.remote {
                let active = state.effects.ordered();
                if active.is_empty() {
                    self.potion_ambient = false;
                    self.potion_color = 0;
                    self.set_invisible(false);
                } else {
                    self.potion_color = potion::liquid_color(&active) as i32;
                    self.potion_ambient = potion::all_ambient(&active);
                    self.set_invisible(state.effects.is_active(potion::INVISIBILITY));
                }
            }
            self.potions_need_update = false;
        }

        let invisible = self.is_invisible();
        super::potion_swirl(
            &mut self.e,
            self.potion_color,
            self.potion_ambient,
            invisible,
            events,
        );
    }

    fn play_sound(&self, events: &mut Events, name: &str, volume: f32, pitch: f32) {
        events.sound(
            name,
            self.e.pos_x,
            self.e.pos_y - self.e.y_offset as f64,
            self.e.pos_z,
            volume,
            pitch,
        );
    }

    /// `EntityPlayer.attackEntityFrom` → `EntityLivingBase.attackEntityFrom`
    /// and the client's reaction (`handleHealthUpdate(2)`,
    /// `setPlayerSPHealth`). Returns whether the player was hurt.
    pub fn attack_entity_from(
        &mut self,
        state: &mut PlayerState,
        source: DamageSource,
        mut amount: f32,
        env: &TickEnv,
        events: &mut Events,
    ) -> bool {
        // EntityClientPlayerMP.attackEntityFrom: the server decides.
        if env.remote {
            return false;
        }
        if state.abilities.invulnerable && !source.can_harm_in_creative() {
            return false;
        }
        if state.health <= 0.0 {
            return false;
        }
        if source.is_difficulty_scaled() {
            match env.difficulty {
                0 => amount = 0.0,
                1 => amount = amount / 2.0 + 1.0,
                3 => amount = amount * 3.0 / 2.0,
                _ => {}
            }
        }
        if amount == 0.0 {
            return false;
        }
        // EntityLivingBase.attackEntityFrom
        if source.is_fire_damage() && state.is_potion_active(potion::FIRE_RESISTANCE) {
            return false;
        }

        self.limb_swing_amount = 1.5;
        let mut first_hit = true;
        if self.hurt_resistant_time as f32 > self.max_hurt_resistant_time as f32 / 2.0 {
            if amount <= self.last_damage {
                return false;
            }
            self.damage_entity(state, source, amount - self.last_damage);
            self.last_damage = amount;
            first_hit = false;
        } else {
            self.last_damage = amount;
            self.hurt_resistant_time = self.max_hurt_resistant_time;
            self.damage_entity(state, source, amount);
            self.max_hurt_time = 10;
            // The 1.7.10 client sees the hit a tick later, through the
            // server's packets, which it handles before that tick's entity
            // update takes one off: its view starts the hurt at 9.
            self.hurt_time = 9;
        }
        // The client learns of the hit through entity status 2, which
        // resets the yaw the view tilts towards.
        self.attacked_at_yaw = 0.0;
        if first_hit {
            // ... and which ends CheatBreaker's combo.
            let me = self.e.entity_id;
            crate::cb::mods::combat::entity_hurt(me, me, self.is_sprinting());
        }

        if state.health <= 0.0 {
            if first_hit {
                let pitch = (self.e.rand.next_float() - self.e.rand.next_float()) * 0.2 + 1.0;
                self.play_sound(events, "game.player.die", 1.0, pitch);
            }
            self.on_death(source);
        } else if first_hit {
            let pitch = (self.e.rand.next_float() - self.e.rand.next_float()) * 0.2 + 1.0;
            self.play_sound(events, "game.player.hurt", 1.0, pitch);
        }
        true
    }

    /// `EntityPlayer.damageEntity`
    fn damage_entity(&mut self, state: &mut PlayerState, source: DamageSource, mut amount: f32) {
        if !source.is_unblockable() && self.is_blocking(state) && amount > 0.0 {
            amount = (1.0 + amount) * 0.5;
        }
        // applyArmorCalculations
        if !source.is_unblockable() {
            let armor = 25 - state.inventory.total_armor_value();
            let scaled = amount * armor as f32;
            self.damage_armor(state, amount);
            amount = scaled / 25.0;
        }
        amount = apply_potion_damage_calculations(state, source, amount);
        let before = amount;
        amount = (amount - state.absorption).max(0.0);
        state.absorption = (state.absorption - (before - amount)).max(0.0);
        if amount != 0.0 {
            self.add_exhaustion(state, source.hunger_damage());
            state.set_health(state.health - amount);
        }
    }

    /// `InventoryPlayer.damageArmor`
    fn damage_armor(&mut self, state: &mut PlayerState, amount: f32) {
        let mut amount = amount / 4.0;
        if amount < 1.0 {
            amount = 1.0;
        }
        for slot in state.inventory.armor.iter_mut() {
            let Some(stack) = slot else { continue };
            if stack.item.armor.is_none() {
                continue;
            }
            if tool::damage_item(stack, amount as i32, &mut self.e.rand) {
                stack.size -= 1;
            }
            if stack.size <= 0 {
                *slot = None;
            }
        }
    }

    /// `EntityPlayer.onDeath`
    fn on_death(&mut self, source: DamageSource) {
        self.dead = true;
        self.death_cause = Some(source);
        self.e.set_size(0.2, 0.2);
        let (x, y, z) = (self.e.pos_x, self.e.pos_y, self.e.pos_z);
        self.e.set_position(x, y, z);
        self.e.motion_y = 0.100_000_001_490_116_12;
        let a = (self.attacked_at_yaw + self.e.rotation_yaw) * PI / 180.0;
        self.e.motion_x = (-MathHelper::cos(a) * 0.1) as f64;
        self.e.motion_z = (-MathHelper::sin(a) * 0.1) as f64;
        self.e.y_offset = 0.1;
    }

    /// `EntityPlayer.fall` → `EntityLivingBase.fall`
    fn fall(
        &mut self,
        world: &ClientWorld,
        state: &mut PlayerState,
        distance: f32,
        env: &TickEnv,
        events: &mut Events,
    ) {
        if state.abilities.may_fly {
            return;
        }
        let damage = MathHelper::ceiling_float_int(distance - 3.0);
        if damage > 0 {
            let name = if damage > 4 {
                "game.player.hurt.fall.big"
            } else {
                "game.player.hurt.fall.small"
            };
            self.play_sound(events, name, 1.0, 1.0);
            self.attack_entity_from(state, DamageSource::Fall, damage as f32, env, events);
            let x = MathHelper::floor_double(self.e.pos_x);
            let y = MathHelper::floor_double(
                self.e.pos_y - 0.200_000_002_980_232_24 - self.e.y_offset as f64,
            );
            let z = MathHelper::floor_double(self.e.pos_z);
            if let Some(d) = world.def(x, y, z) {
                let s = d.step_sound;
                self.play_sound(events, s.step, s.volume * 0.5, s.pitch * 0.75);
            }
        }
    }

    /// The virtual calls `Entity.moveEntity` makes after resolving a move.
    fn after_move(
        &mut self,
        world: &ClientWorld,
        state: &mut PlayerState,
        report: &MoveReport,
        env: &TickEnv,
        events: &mut Events,
    ) {
        // EntityLivingBase.updateFallState
        if !self.e.in_water {
            let pushed = !state.abilities.flying;
            self.e
                .handle_water_movement(world, pushed, "game.player.swim.splash", events);
        }
        // Entity.updateFallState
        if self.e.on_ground {
            if self.e.fall_distance > 0.0 {
                let d = self.e.fall_distance;
                self.fall(world, state, d, env, events);
                self.e.fall_distance = 0.0;
            }
        } else if report.dy < 0.0 {
            self.e.fall_distance = (self.e.fall_distance as f64 - report.dy) as f32;
        }

        if let Some(volume) = report.swim {
            let pitch = 1.0 + (self.e.rand.next_float() - self.e.rand.next_float()) * 0.4;
            self.play_sound(events, "game.player.swim", volume, pitch);
        }
        if let Some((x, y, z, block)) = report.step {
            // func_145780_a
            if world.block(x, y + 1, z) == 78 {
                let s = &mc_world::block::SOUND_TYPE_SNOW;
                self.play_sound(events, s.step, s.volume * 0.15, s.pitch);
            } else if let Some(d) = mc_world::block::block_by_id(block)
                && !d.material.liquid
            {
                let s = d.step_sound;
                self.play_sound(events, s.step, s.volume * 0.15, s.pitch);
            }
            self.walked_on.push((x, y, z, block));
        }
        if report.touched_cactus {
            self.attack_entity_from(state, DamageSource::Cactus, 1.0, env, events);
        }

        let wet = self.e.is_wet(world, env.raining);
        if report.in_fire {
            self.attack_entity_from(state, DamageSource::InFire, 1.0, env, events);
            if !wet {
                self.e.fire += 1;
                if self.e.fire == 0 {
                    self.set_fire(8);
                }
            }
        } else if self.e.fire <= 0 {
            self.e.fire = -self.e.fire_resistance;
        }
        if wet && self.e.fire > 0 {
            let pitch = 1.6 + (self.e.rand.next_float() - self.e.rand.next_float()) * 0.4;
            self.play_sound(events, "random.fizz", 0.7, pitch);
            self.e.fire = -self.e.fire_resistance;
        }
    }

    /// `Entity.onStruckByLightning`: `dealFireDamage(5)`, then alight for
    /// 8 seconds unless already burning.
    pub fn on_struck_by_lightning(
        &mut self,
        state: &mut PlayerState,
        env: &TickEnv,
        events: &mut Events,
    ) {
        self.attack_entity_from(state, DamageSource::InFire, 5.0, env, events);
        self.e.fire += 1;
        if self.e.fire == 0 {
            self.set_fire(8);
        }
    }

    /// `setFire(seconds)`
    fn set_fire(&mut self, seconds: i32) {
        let ticks = seconds * 20;
        if self.e.fire < ticks {
            self.e.fire = ticks;
        }
    }

    /// `isBurning`: on a client world also the server's word (metadata
    /// flag 0).
    pub fn is_burning(&self) -> bool {
        self.e.fire > 0 || self.watched_flags & 1 != 0
    }

    /// `Entity.moveEntity(dx, dy, dz)` with what the player's override reads.
    #[allow(clippy::too_many_arguments)]
    fn move_entity(
        &mut self,
        world: &ClientWorld,
        state: &mut PlayerState,
        dx: f64,
        dy: f64,
        dz: f64,
        env: &TickEnv,
        events: &mut Events,
    ) {
        let opts = MoveOpts {
            is_player: true,
            sneaking: self.is_sneaking(),
            can_trigger_walking: true,
            ignore_web: state.abilities.flying,
        };
        let report = self.e.move_entity(world, dx, dy, dz, opts);
        if !self.e.no_clip {
            self.after_move(world, state, &report, env, events);
        }
    }

    /// `isOnLadder`
    pub fn is_on_ladder(&self, world: &ClientWorld) -> bool {
        let x = MathHelper::floor_double(self.e.pos_x);
        let y = MathHelper::floor_double(self.e.bounding_box.min_y);
        let z = MathHelper::floor_double(self.e.pos_z);
        // Blocks.ladder, Blocks.vine
        matches!(world.block(x, y, z), 65 | 106)
    }

    /// `Block.slipperiness` under the player.
    fn slipperiness_below(&self, world: &ClientWorld) -> f32 {
        let x = MathHelper::floor_double(self.e.pos_x);
        let y = MathHelper::floor_double(self.e.bounding_box.min_y) - 1;
        let z = MathHelper::floor_double(self.e.pos_z);
        mc_world::block::block_by_id(world.block(x, y, z)).map_or(0.6, |d| d.slipperiness)
    }

    /// `EntityLivingBase.jump` and `EntityPlayer.jump`
    fn jump(&mut self, state: &mut PlayerState) {
        self.e.motion_y = 0.419_999_986_886_978_15;
        if let Some(e) = state.effects.get(potion::JUMP_BOOST) {
            self.e.motion_y += ((e.amplifier + 1) as f32 * 0.1) as f64;
        }
        if self.sprinting {
            let yaw = self.e.rotation_yaw * 0.017_453_292;
            self.e.motion_x -= (MathHelper::sin(yaw) * 0.2) as f64;
            self.e.motion_z += (MathHelper::cos(yaw) * 0.2) as f64;
        }
        if self.sprinting {
            self.add_exhaustion(state, 0.8);
        } else {
            self.add_exhaustion(state, 0.2);
        }
    }

    /// `EntityLivingBase.moveEntityWithHeading`
    fn living_move_with_heading(
        &mut self,
        world: &ClientWorld,
        state: &mut PlayerState,
        strafe: f32,
        forward: f32,
        env: &TickEnv,
        events: &mut Events,
    ) {
        let flying = state.abilities.flying;
        if self.e.in_water && !flying {
            let y0 = self.e.pos_y;
            self.e.move_flying(strafe, forward, 0.02);
            let (mx, my, mz) = (self.e.motion_x, self.e.motion_y, self.e.motion_z);
            self.move_entity(world, state, mx, my, mz, env, events);
            self.e.motion_x *= 0.800_000_011_920_929;
            self.e.motion_y *= 0.800_000_011_920_929;
            self.e.motion_z *= 0.800_000_011_920_929;
            self.e.motion_y -= 0.02;
            if self.e.is_collided_horizontally
                && self.e.is_offset_position_in_liquid(
                    world,
                    self.e.motion_x,
                    self.e.motion_y + 0.600_000_023_841_857_9 - self.e.pos_y + y0,
                    self.e.motion_z,
                )
            {
                self.e.motion_y = 0.300_000_011_920_928_96;
            }
        } else if self.e.handle_lava_movement(world) && !flying {
            let y0 = self.e.pos_y;
            self.e.move_flying(strafe, forward, 0.02);
            let (mx, my, mz) = (self.e.motion_x, self.e.motion_y, self.e.motion_z);
            self.move_entity(world, state, mx, my, mz, env, events);
            self.e.motion_x *= 0.5;
            self.e.motion_y *= 0.5;
            self.e.motion_z *= 0.5;
            self.e.motion_y -= 0.02;
            if self.e.is_collided_horizontally
                && self.e.is_offset_position_in_liquid(
                    world,
                    self.e.motion_x,
                    self.e.motion_y + 0.600_000_023_841_857_9 - self.e.pos_y + y0,
                    self.e.motion_z,
                )
            {
                self.e.motion_y = 0.300_000_011_920_928_96;
            }
        } else {
            let mut friction = 0.91f32;
            if self.e.on_ground {
                friction = self.slipperiness_below(world) * 0.91;
            }
            let k = 0.162_771_36 / (friction * friction * friction);
            let speed = if self.e.on_ground {
                self.ai_move_speed(state) * k
            } else {
                self.jump_movement_factor
            };
            self.e.move_flying(strafe, forward, speed);
            friction = 0.91;
            if self.e.on_ground {
                friction = self.slipperiness_below(world) * 0.91;
            }

            if self.is_on_ladder(world) {
                let limit = 0.15f32;
                self.e.motion_x = self.e.motion_x.clamp(-limit as f64, limit as f64);
                self.e.motion_z = self.e.motion_z.clamp(-limit as f64, limit as f64);
                self.e.fall_distance = 0.0;
                if self.e.motion_y < -0.15 {
                    self.e.motion_y = -0.15;
                }
                if self.is_sneaking() && self.e.motion_y < 0.0 {
                    self.e.motion_y = 0.0;
                }
            }

            let (mx, my, mz) = (self.e.motion_x, self.e.motion_y, self.e.motion_z);
            self.move_entity(world, state, mx, my, mz, env, events);

            if self.e.is_collided_horizontally && self.is_on_ladder(world) {
                self.e.motion_y = 0.2;
            }

            // The client holds the player in place over chunks that have
            // not arrived yet.
            let (cx, cz) = (self.e.pos_x as i32, self.e.pos_z as i32);
            if !world.contains(cx >> 4, cz >> 4) {
                self.e.motion_y = if self.e.pos_y > 0.0 { -0.1 } else { 0.0 };
            } else {
                self.e.motion_y -= 0.08;
            }
            self.e.motion_y *= 0.980_000_019_073_486_3;
            self.e.motion_x *= friction as f64;
            self.e.motion_z *= friction as f64;
        }

        self.prev_limb_swing_amount = self.limb_swing_amount;
        let dx = self.e.pos_x - self.e.prev_pos_x;
        let dz = self.e.pos_z - self.e.prev_pos_z;
        let mut d = MathHelper::sqrt_double(dx * dx + dz * dz) * 4.0;
        if d > 1.0 {
            d = 1.0;
        }
        self.limb_swing_amount += (d - self.limb_swing_amount) * 0.4;
        self.limb_swing += self.limb_swing_amount;
    }

    /// `EntityPlayer.moveEntityWithHeading`
    fn move_entity_with_heading(
        &mut self,
        world: &ClientWorld,
        state: &mut PlayerState,
        strafe: f32,
        forward: f32,
        env: &TickEnv,
        events: &mut Events,
    ) {
        let (x0, y0, z0) = (self.e.pos_x, self.e.pos_y, self.e.pos_z);
        if state.abilities.flying {
            let my = self.e.motion_y;
            let saved = self.jump_movement_factor;
            // 1.8's EntityPlayer.moveEntityWithHeading flies twice as fast
            // sprinting; 1.7.10's does not.
            let sprint = if env.v1_8 && self.sprinting { 2.0 } else { 1.0 };
            self.jump_movement_factor = state.abilities.fly_speed * sprint;
            self.living_move_with_heading(world, state, strafe, forward, env, events);
            self.e.motion_y = my * 0.6;
            self.jump_movement_factor = saved;
        } else {
            self.living_move_with_heading(world, state, strafe, forward, env, events);
        }
        self.add_movement_stat(
            world,
            state,
            self.e.pos_x - x0,
            self.e.pos_y - y0,
            self.e.pos_z - z0,
        );
    }

    /// `addMovementStat`: the exhaustion of moving.
    fn add_movement_stat(
        &mut self,
        world: &ClientWorld,
        state: &mut PlayerState,
        dx: f64,
        dy: f64,
        dz: f64,
    ) {
        if self.e.is_inside_of_material(world, "water", EYE_HEIGHT) {
            let cm = (MathHelper::sqrt_double(dx * dx + dy * dy + dz * dz) * 100.0).round() as i32;
            if cm > 0 {
                self.add_exhaustion(state, 0.015 * cm as f32 * 0.01);
            }
        } else if self.e.in_water {
            let cm = (MathHelper::sqrt_double(dx * dx + dz * dz) * 100.0).round() as i32;
            if cm > 0 {
                self.add_exhaustion(state, 0.015 * cm as f32 * 0.01);
            }
        } else if self.is_on_ladder(world) {
            // distanceClimbedStat only.
        } else if self.e.on_ground {
            let cm = (MathHelper::sqrt_double(dx * dx + dz * dz) * 100.0).round() as i32;
            if cm > 0 {
                if self.sprinting {
                    self.add_exhaustion(state, 0.099_999_994 * cm as f32 * 0.01);
                } else {
                    self.add_exhaustion(state, 0.01 * cm as f32 * 0.01);
                }
            }
        }
    }

    /// `EntityPlayerSP.func_145771_j`: slide out of a block the player's
    /// corner is inside.
    fn push_out_of_blocks(&mut self, world: &ClientWorld, x: f64, y: f64, z: f64) {
        let bx = MathHelper::floor_double(x);
        let by = MathHelper::floor_double(y);
        let bz = MathHelper::floor_double(z);
        let fx = x - bx as f64;
        let fz = z - bz as f64;
        // isBlockTranslucent is (despite its name) Block.isNormalCube.
        let cube = |x: i32, y: i32, z: i32| world.def(x, y, z).is_some_and(|d| d.is_normal_cube());
        if cube(bx, by, bz) || cube(bx, by + 1, bz) {
            let west = !cube(bx - 1, by, bz) && !cube(bx - 1, by + 1, bz);
            let east = !cube(bx + 1, by, bz) && !cube(bx + 1, by + 1, bz);
            let north = !cube(bx, by, bz - 1) && !cube(bx, by + 1, bz - 1);
            let south = !cube(bx, by, bz + 1) && !cube(bx, by + 1, bz + 1);
            let mut side = -1;
            let mut best = 9999.0;
            if west && fx < best {
                best = fx;
                side = 0;
            }
            if east && 1.0 - fx < best {
                best = 1.0 - fx;
                side = 1;
            }
            if north && fz < best {
                best = fz;
                side = 4;
            }
            if south && 1.0 - fz < best {
                side = 5;
            }
            let v = 0.1f32 as f64;
            match side {
                0 => self.e.motion_x = -v,
                1 => self.e.motion_x = v,
                4 => self.e.motion_z = -v,
                5 => self.e.motion_z = v,
                _ => {}
            }
        }
    }

    /// `isEntityInsideOpaqueBlock`
    pub fn is_inside_opaque_block(&self, world: &ClientWorld) -> bool {
        for i in 0..8 {
            let ox = ((i % 2) as f32 - 0.5) * self.e.width * 0.8;
            let oy = (((i >> 1) % 2) as f32 - 0.5) * 0.1;
            let oz = (((i >> 2) % 2) as f32 - 0.5) * self.e.width * 0.8;
            let x = MathHelper::floor_double(self.e.pos_x + ox as f64);
            let y = MathHelper::floor_double(self.e.pos_y + EYE_HEIGHT as f64 + oy as f64);
            let z = MathHelper::floor_double(self.e.pos_z + oz as f64);
            if world.def(x, y, z).is_some_and(|d| d.is_normal_cube()) {
                return true;
            }
        }
        false
    }

    /// `Entity.getBrightness`: the light level at the player, 0–15.
    pub fn light_level(&self, world: &ClientWorld, env: &TickEnv) -> i32 {
        let x = MathHelper::floor_double(self.e.pos_x);
        let z = MathHelper::floor_double(self.e.pos_z);
        if !world.contains(x >> 4, z >> 4) {
            return 0;
        }
        let h = (self.e.bounding_box.max_y - self.e.bounding_box.min_y) * 0.66;
        let y = MathHelper::floor_double(self.e.pos_y - self.e.y_offset as f64 + h);
        world.block_light_value(x, y, z, env.skylight_subtracted)
    }

    /// `EntityLivingBase.onEntityUpdate` (with `Entity.onEntityUpdate`).
    fn on_entity_update(
        &mut self,
        world: &ClientWorld,
        state: &mut PlayerState,
        env: &TickEnv,
        events: &mut Events,
    ) {
        self.prev_swing_progress = self.swing_progress;

        // Entity.onEntityUpdate
        self.e.prev_distance_walked_modified = self.e.distance_walked_modified;
        self.e.prev_pos_x = self.e.pos_x;
        self.e.prev_pos_y = self.e.pos_y;
        self.e.prev_pos_z = self.e.pos_z;
        self.e.prev_rotation_pitch = self.e.rotation_pitch;
        self.e.prev_rotation_yaw = self.e.rotation_yaw;

        if self.sprinting && !self.e.in_water {
            let x = MathHelper::floor_double(self.e.pos_x);
            let y = MathHelper::floor_double(
                self.e.pos_y - 0.200_000_002_980_232_24 - self.e.y_offset as f64,
            );
            let z = MathHelper::floor_double(self.e.pos_z);
            let id = world.block(x, y, z);
            // CheatBreaker: the Particles mod's "Show Sprinting Particles".
            if crate::cb::particles::sprint_particles() && id != 0 {
                let meta = world.metadata(x, y, z);
                let px =
                    self.e.pos_x + (self.e.rand.next_float() as f64 - 0.5) * self.e.width as f64;
                let pz =
                    self.e.pos_z + (self.e.rand.next_float() as f64 - 0.5) * self.e.width as f64;
                events.particle(
                    &format!("blockcrack_{id}_{meta}"),
                    [px, self.e.bounding_box.min_y + 0.1, pz],
                    [-self.e.motion_x * 4.0, 1.5, -self.e.motion_z * 4.0],
                );
            }
        }

        let pushed = !state.abilities.flying;
        self.e
            .handle_water_movement(world, pushed, "game.player.swim.splash", events);

        if env.remote {
            // A client world only shows the server's fire (flag 0).
            self.e.fire = 0;
        } else if self.e.fire > 0 {
            if self.e.fire % 20 == 0 {
                self.attack_entity_from(state, DamageSource::OnFire, 1.0, env, events);
            }
            self.e.fire -= 1;
        }
        if self.e.handle_lava_movement(world) {
            // setOnFireFromLava
            self.attack_entity_from(state, DamageSource::Lava, 4.0, env, events);
            self.set_fire(15);
            self.e.fall_distance *= 0.5;
        }
        if self.e.pos_y < -64.0 {
            // kill()
            self.attack_entity_from(state, DamageSource::OutOfWorld, 4.0, env, events);
        }
        self.e.first_update = false;

        // EntityLivingBase.onEntityUpdate
        if self.is_alive(state) && self.is_inside_opaque_block(world) {
            self.attack_entity_from(state, DamageSource::InWall, 1.0, env, events);
        }
        if self.is_alive(state) && self.e.is_inside_of_material(world, "water", EYE_HEIGHT) {
            if !state.is_potion_active(potion::WATER_BREATHING) && !state.abilities.invulnerable {
                // decreaseAirSupply (Respiration is enchantment 5)
                let respiration = state.inventory.armor[3]
                    .as_ref()
                    .map_or(0, |s| tool::enchantment_level(s, 5));
                let keep = respiration > 0 && self.e.rand.next_int_bounded(respiration + 1) > 0;
                if !keep {
                    state.air -= 1;
                }
                if state.air == -20 {
                    state.air = 0;
                    for _ in 0..8 {
                        let ox = self.e.rand.next_float() - self.e.rand.next_float();
                        let oy = self.e.rand.next_float() - self.e.rand.next_float();
                        let oz = self.e.rand.next_float() - self.e.rand.next_float();
                        events.particle(
                            "bubble",
                            [
                                self.e.pos_x + ox as f64,
                                self.e.pos_y + oy as f64,
                                self.e.pos_z + oz as f64,
                            ],
                            [self.e.motion_x, self.e.motion_y, self.e.motion_z],
                        );
                    }
                    self.attack_entity_from(state, DamageSource::Drown, 2.0, env, events);
                }
            }
        } else {
            state.air = MAX_AIR;
        }
        if self.is_alive(state) && self.e.in_water {
            self.e.fire = self.e.fire.min(0);
        }
        if self.is_burning() && state.abilities.invulnerable {
            self.e.fire = 0;
        }

        self.prev_camera_pitch = self.camera_pitch;
        if self.hurt_time > 0 {
            self.hurt_time -= 1;
        }
        if self.hurt_resistant_time > 0 {
            self.hurt_resistant_time -= 1;
        }
        if state.health <= 0.0 {
            // onDeathUpdate: the body goes in a puff of smoke at 20, and
            // the death screen takes over.
            self.death_time += 1;
            if self.death_time == 20 {
                super::death_puffs(&mut self.e, events);
            }
            if self.death_time > 20 {
                self.death_time = 20;
            }
        }
        self.update_potion_effects(state, env, events);
        self.prev_render_yaw_offset = self.render_yaw_offset;
        self.prev_rotation_yaw_head = self.rotation_yaw_head;
        self.e.prev_rotation_yaw = self.e.rotation_yaw;
        self.e.prev_rotation_pitch = self.e.rotation_pitch;
    }

    /// `EntityPlayerSP.onLivingUpdate` up to `super.onLivingUpdate()`.
    fn sp_living_update(
        &mut self,
        world: &ClientWorld,
        state: &mut PlayerState,
        keys: &InputState,
        env: &TickEnv,
    ) {
        if self.sprinting_ticks_left > 0 {
            self.sprinting_ticks_left -= 1;
            if self.sprinting_ticks_left == 0 {
                self.set_sprinting(state, false);
            }
        }
        if self.sprint_toggle_timer > 0 {
            self.sprint_toggle_timer -= 1;
        }

        // Nausea with more than three seconds left warps the view in; the
        // warp fades out at 0.05 a tick.
        self.prev_time_in_portal = self.time_in_portal;
        if state
            .effects
            .get(potion::NAUSEA)
            .is_some_and(|e| e.duration > 60)
        {
            self.time_in_portal += 0.006_666_667;
            if self.time_in_portal > 1.0 {
                self.time_in_portal = 1.0;
            }
        } else {
            if self.time_in_portal > 0.0 {
                self.time_in_portal -= 0.05;
            }
            if self.time_in_portal < 0.0 {
                self.time_in_portal = 0.0;
            }
        }

        let was_jumping = self.movement_input.jump;
        let threshold = 0.8f32;
        let was_forward = self.movement_input.move_forward >= threshold;
        self.movement_input.update(keys);
        if self.is_using_item() {
            self.movement_input.move_strafe *= 0.2;
            self.movement_input.move_forward *= 0.2;
            self.sprint_toggle_timer = 0;
        }
        if self.movement_input.sneak && self.e.y_size < 0.2 {
            self.e.y_size = 0.2;
        }

        let w = self.e.width as f64 * 0.35;
        let y = self.e.bounding_box.min_y + 0.5;
        let (px, pz) = (self.e.pos_x, self.e.pos_z);
        self.push_out_of_blocks(world, px - w, y, pz + w);
        self.push_out_of_blocks(world, px - w, y, pz - w);
        self.push_out_of_blocks(world, px + w, y, pz - w);
        self.push_out_of_blocks(world, px + w, y, pz + w);

        let can_sprint = state.food.level as f32 > 6.0 || state.abilities.may_fly;
        let using = self.is_using_item();
        let blind = state.is_potion_active(potion::BLINDNESS);
        if self.e.on_ground
            && !was_forward
            && self.movement_input.move_forward >= threshold
            && !self.sprinting
            && can_sprint
            && !using
            && !blind
        {
            if self.sprint_toggle_timer <= 0 && !keys.sprint {
                self.sprint_toggle_timer = 7;
            } else {
                self.set_sprinting(state, true);
            }
        }
        if !self.sprinting
            && self.movement_input.move_forward >= threshold
            && can_sprint
            && !using
            && !blind
            && keys.sprint
        {
            self.set_sprinting(state, true);
        }
        if self.sprinting
            && (self.movement_input.move_forward < threshold
                || self.e.is_collided_horizontally
                || !can_sprint)
        {
            self.set_sprinting(state, false);
        }

        if state.abilities.may_fly && !was_jumping && self.movement_input.jump {
            if self.fly_toggle_timer == 0 {
                self.fly_toggle_timer = 7;
            } else {
                state.abilities.flying = !state.abilities.flying;
                if env.remote {
                    self.ability_updates.push(state.abilities);
                }
                self.fly_toggle_timer = 0;
            }
        }
        if state.abilities.flying {
            if self.movement_input.sneak {
                self.e.motion_y -= 0.15;
            }
            if self.movement_input.jump {
                self.e.motion_y += 0.15;
            }
        }
    }

    /// CheatBreaker's `toggleSprintVersionOnLivingUpdate` up to
    /// `super.onLivingUpdate()`: the keys through ToggleSprint's helper,
    /// the sprint from its toggle, the boosted creative flight, and its
    /// constants written as products (not always vanilla's values).
    fn toggle_sprint_living_update(
        &mut self,
        world: &ClientWorld,
        state: &mut PlayerState,
        keys: &InputState,
        env: &TickEnv,
        ts: &crate::cb::mods::toggle_sprint::Active,
    ) {
        use crate::cb::mods::toggle_sprint::{self as toggle, PlayerView};
        if self.sprinting_ticks_left > 0 {
            self.sprinting_ticks_left -= 1;
            if self.sprinting_ticks_left == 0 {
                self.set_sprinting(state, false);
            }
        }
        if self.sprint_toggle_timer > 0 {
            self.sprint_toggle_timer -= 1;
        }

        self.prev_time_in_portal = self.time_in_portal;
        if state
            .effects
            .get(potion::NAUSEA)
            .is_some_and(|e| e.duration > 60)
        {
            self.time_in_portal += 9.803_922e-5_f32 * 68.0;
            if self.time_in_portal > 1.0 {
                self.time_in_portal = 1.0;
            }
        } else {
            if self.time_in_portal > 0.0 {
                self.time_in_portal -= 0.923_913_06_f32 * 0.054_117_646;
            }
            if self.time_in_portal < 0.0 {
                self.time_in_portal = 0.0;
            }
        }

        let was_jumping = self.movement_input.jump;
        let threshold = 0.484_848_5_f32 * 1.65;
        let was_forward = self.movement_input.move_forward >= threshold;
        let view = PlayerView {
            // Nothing rides on this client.
            riding: false,
            flying: state.abilities.flying,
            creative: state.abilities.instabuild,
            food_level: state.food.level,
        };
        let now = crate::cb::mods::clock_ms();
        toggle::update_move_state(&mut self.movement_input, keys, &view, ts, now);
        if self.is_using_item() {
            self.movement_input.move_strafe *= 2.238_095_3_f32 * 0.089_361_705;
            self.movement_input.move_forward *= 0.444_444_45_f32 * 0.450_000_02;
            self.sprint_toggle_timer = 0;
        }
        if self.movement_input.sneak && self.e.y_size < 0.114_583_336_f32 * 1.745_454_5 {
            self.e.y_size = 0.203_703_7_f32 * 0.981_818_2;
        }

        let w = self.e.width as f64;
        let y = self.e.bounding_box.min_y;
        let (px, pz) = (self.e.pos_x, self.e.pos_z);
        self.push_out_of_blocks(
            world,
            px - w * (1.317_647_058_823_529_4 * 0.265_625),
            y + 1.3f32 as f64 * 0.384_615_398_722_993_4,
            pz + w * (0.649_999_966_791_699_6 * 0.538_461_565_971_374_5),
        );
        self.push_out_of_blocks(
            world,
            px - w * (0.636_999_968_866_111_3 * 0.549_450_576_305_389_4),
            y + 0.191_358_032_576_868_43 * 2.612_903_118_133_545,
            pz - w * (5.692_307_472_229_004 * 0.061_486_488_863_706_154),
        );
        self.push_out_of_blocks(
            world,
            px + w * (3.266_666_650_772_094_7 * 0.107_142_857_664_180_57),
            y + 0.342_105_269_597_177_8 * 1.461_538_434_028_625_5,
            pz - w * (0.8875f32 as f64 * 0.394_366_202_480_238_24),
        );
        self.push_out_of_blocks(
            world,
            px + w * (1.510_638_356_208_801_3 * 0.231_690_131_897_870_85),
            y + 1.103_448_271_751_403_8 * 0.453_125_001_688_022_17,
            pz + w * (0.051_724_139_600_992_2 * 6.766_666_448_199_094),
        );

        // Fed, or flying (not merely allowed to fly as in vanilla).
        let can_sprint = state.food.level as f32 > 6.0 || state.abilities.flying;
        let not_toggle = !ts.toggle_sprint;
        let double_tap = ts.double_tap;
        let using = self.is_using_item();
        let blind = state.is_potion_active(potion::BLINDNESS);
        if not_toggle {
            if double_tap
                && self.e.on_ground
                && !was_forward
                && self.movement_input.move_forward >= threshold
                && !self.sprinting
                && can_sprint
                && !using
                && !blind
            {
                if self.sprint_toggle_timer <= 0 && !keys.sprint {
                    self.sprint_toggle_timer = 7;
                } else {
                    self.set_sprinting(state, true);
                    toggle::set_sprint_state(true, false);
                }
            }
            if !self.sprinting
                && self.movement_input.move_forward >= threshold
                && can_sprint
                && !using
                && !blind
                && keys.sprint
            {
                self.set_sprinting(state, true);
                toggle::set_sprint_state(true, false);
            }
        } else {
            let (toggled, super_sus) = toggle::helper(|h| (h.sprinting, h.super_sus));
            if !(!can_sprint || using || blind || super_sus || double_tap && self.sprinting) {
                self.set_sprinting(state, toggled);
            }
            if double_tap
                && !toggled
                && self.e.on_ground
                && !was_forward
                && self.movement_input.move_forward >= threshold
                && !self.sprinting
                && can_sprint
                && !using
                && !blind
            {
                if self.sprint_toggle_timer == 0 {
                    self.sprint_toggle_timer = 7;
                } else {
                    self.set_sprinting(state, true);
                    toggle::set_sprint_state(true, true);
                    self.sprint_toggle_timer = 0;
                }
            }
        }
        if self.sprinting
            && (self.movement_input.move_forward < threshold
                || self.e.is_collided_horizontally
                || !can_sprint)
        {
            self.set_sprinting(state, false);
            let (super_sus, a_sus) = toggle::helper(|h| (h.super_sus, h.a_sus));
            if super_sus || not_toggle || a_sus {
                toggle::set_sprint_state(false, false);
            }
        }

        let amount = ts.fly_boost_amount;
        if ts.fly_boost && state.abilities.flying && keys.sprint && state.abilities.instabuild {
            state.abilities.fly_speed = 0.027_272_727_f32 * 1.833_333_4 * amount;
            if self.movement_input.sneak {
                self.e.motion_y -=
                    0.652_631_580_829_620_4 * 0.229_838_709_014_542_5 * amount as f64;
            }
            if self.movement_input.jump {
                self.e.motion_y +=
                    0.010_843_373_743_157_76 * 13.833_333_015_441_895 * amount as f64;
            }
        } else if state.abilities.fly_speed != 0.012_962_962_5_f32 * 3.857_143 {
            state.abilities.fly_speed = 4.714_286_f32 * 0.010_606_061;
        }

        if state.abilities.may_fly && !was_jumping && self.movement_input.jump {
            if self.fly_toggle_timer == 0 {
                self.fly_toggle_timer = 7;
            } else {
                state.abilities.flying = !state.abilities.flying;
                if env.remote {
                    self.ability_updates.push(state.abilities);
                }
                self.fly_toggle_timer = 0;
            }
        }
        if state.abilities.flying {
            if self.movement_input.sneak {
                self.e.motion_y -= 0.333_870_958_754_721_34 * 0.449_275_374_412_536_6;
            }
            if self.movement_input.jump {
                self.e.motion_y += 0.128_260_869_122_032_24 * 1.169_491_529_464_721_7;
            }
        }
    }

    /// `EntityPlayerSP.onLivingUpdate` → `EntityPlayer.onLivingUpdate` →
    /// `EntityLivingBase.onLivingUpdate`.
    fn on_living_update(
        &mut self,
        world: &ClientWorld,
        state: &mut PlayerState,
        keys: &InputState,
        env: &TickEnv,
        events: &mut Events,
    ) {
        // --- EntityPlayerSP: CheatBreaker's own while ToggleSprint is on ---
        match crate::cb::mods::toggle_sprint::active() {
            Some(ts) => self.toggle_sprint_living_update(world, state, keys, env, &ts),
            None => self.sp_living_update(world, state, keys, env),
        }

        // --- EntityPlayer ---
        if self.fly_toggle_timer > 0 {
            self.fly_toggle_timer -= 1;
        }
        // `ticksExisted % 20 * 12 == 0` is `(ticksExisted % 20) * 12 == 0`.
        // (`EntityClientPlayerMP.heal` does nothing.)
        if !env.remote
            && env.difficulty == 0
            && state.health < state.max_health()
            && env.natural_regeneration
            && self.e.ticks_existed % 20 * 12 == 0
        {
            self.heal(state, 1.0);
        }
        state.inventory.decrement_animations();
        self.prev_camera_yaw = self.camera_yaw;

        // --- EntityLivingBase ---
        if self.jump_ticks > 0 {
            self.jump_ticks -= 1;
        }
        if self.e.motion_x.abs() < 0.005 {
            self.e.motion_x = 0.0;
        }
        if self.e.motion_y.abs() < 0.005 {
            self.e.motion_y = 0.0;
        }
        if self.e.motion_z.abs() < 0.005 {
            self.e.motion_z = 0.0;
        }

        if state.health <= 0.0 {
            // isMovementBlocked
            self.is_jumping = false;
            self.move_strafing = 0.0;
            self.move_forward = 0.0;
        } else {
            // updateEntityActionState
            self.update_arm_swing_progress(state);
            self.move_strafing = self.movement_input.move_strafe;
            self.move_forward = self.movement_input.move_forward;
            self.is_jumping = self.movement_input.jump;
            self.prev_render_arm_yaw = self.render_arm_yaw;
            self.prev_render_arm_pitch = self.render_arm_pitch;
            self.render_arm_pitch = (self.render_arm_pitch as f64
                + (self.e.rotation_pitch - self.render_arm_pitch) as f64 * 0.5)
                as f32;
            self.render_arm_yaw = (self.render_arm_yaw as f64
                + (self.e.rotation_yaw - self.render_arm_yaw) as f64 * 0.5)
                as f32;
            self.rotation_yaw_head = self.e.rotation_yaw;
        }

        if self.is_jumping {
            if !self.e.in_water && !self.e.handle_lava_movement(world) {
                if self.e.on_ground && self.jump_ticks == 0 {
                    self.jump(state);
                    self.jump_ticks = 10;
                }
            } else {
                self.e.motion_y += 0.039_999_999_105_930_33;
            }
        } else {
            self.jump_ticks = 0;
        }

        self.move_strafing *= 0.98;
        self.move_forward *= 0.98;
        let (strafe, forward) = (self.move_strafing, self.move_forward);
        self.move_entity_with_heading(world, state, strafe, forward, env, events);

        // --- EntityPlayer, after super.onLivingUpdate ---
        // A server's world sets the speed's base to the walk speed; a
        // client's hears it in `S20PacketEntityProperties`.
        if !env.remote
            && let Some(speed) = state.attributes.get_mut(attributes::MOVEMENT_SPEED)
        {
            speed.set_base(state.abilities.walk_speed as f64);
        }
        self.jump_movement_factor = self.speed_in_air;
        if self.sprinting {
            self.jump_movement_factor =
                (self.jump_movement_factor as f64 + self.speed_in_air as f64 * 0.3) as f32;
        }
        self.land_movement_factor = self.ai_move_speed(state);
        let mut bob = MathHelper::sqrt_double(
            self.e.motion_x * self.e.motion_x + self.e.motion_z * self.e.motion_z,
        );
        let mut tilt = ((-self.e.motion_y * 0.200_000_002_980_232_24).atan() as f32) * 15.0;
        if bob > 0.1 {
            bob = 0.1;
        }
        if !self.e.on_ground || state.health <= 0.0 {
            bob = 0.0;
        }
        if self.e.on_ground || state.health <= 0.0 {
            tilt = 0.0;
        }
        self.camera_yaw += (bob - self.camera_yaw) * 0.4;
        self.camera_pitch += (tilt - self.camera_pitch) * 0.8;

        // --- EntityPlayerSP, after super.onLivingUpdate ---
        if self.e.on_ground && state.abilities.flying {
            state.abilities.flying = false;
            if env.remote {
                self.ability_updates.push(state.abilities);
            }
        }
    }

    /// `FoodStats.onUpdate`
    fn update_food(&mut self, state: &mut PlayerState, env: &TickEnv, events: &mut Events) {
        if state.food.exhaustion > 4.0 {
            state.food.exhaustion -= 4.0;
            if state.food.saturation > 0.0 {
                state.food.saturation = (state.food.saturation - 1.0).max(0.0);
            } else if env.difficulty != 0 {
                state.food.level = (state.food.level - 1).max(0);
            }
        }
        let should_heal = state.health > 0.0 && state.health < state.max_health();
        if env.natural_regeneration && state.food.level >= 18 && should_heal {
            state.food.timer += 1;
            if state.food.timer >= 80 {
                self.heal(state, 1.0);
                state.food.exhaustion = (state.food.exhaustion + 3.0).min(40.0);
                state.food.timer = 0;
            }
        } else if state.food.level <= 0 {
            state.food.timer += 1;
            if state.food.timer >= 80 {
                if state.health > 10.0
                    || env.difficulty == 3
                    || state.health > 1.0 && env.difficulty == 2
                {
                    self.attack_entity_from(state, DamageSource::Starve, 1.0, env, events);
                }
                state.food.timer = 0;
            }
        } else {
            state.food.timer = 0;
        }
    }

    /// `EntityPlayer.onUpdate`: one game tick.
    pub fn on_update(
        &mut self,
        world: &ClientWorld,
        state: &mut PlayerState,
        keys: &InputState,
        env: &TickEnv,
        events: &mut Events,
    ) {
        self.e.last_tick_pos_x = self.e.pos_x;
        self.e.last_tick_pos_y = self.e.pos_y;
        self.e.last_tick_pos_z = self.e.pos_z;
        self.e.ticks_existed += 1;

        self.on_entity_update(world, state, env, events);
        self.on_living_update(world, state, keys, env, events);

        // EntityLivingBase.onUpdate: the body turns towards the movement.
        let dx = self.e.pos_x - self.e.prev_pos_x;
        let dz = self.e.pos_z - self.e.prev_pos_z;
        let dist = (dx * dx + dz * dz) as f32;
        let mut target = self.render_yaw_offset;
        if dist > 0.002_500_000_2 {
            target = dz.atan2(dx) as f32 * 180.0 / PI - 90.0;
        }
        if self.swing_progress > 0.0 {
            target = self.e.rotation_yaw;
        }
        // func_110146_f
        let d = MathHelper::wrap_angle_to_180_float(target - self.render_yaw_offset);
        self.render_yaw_offset += d * 0.3;
        let head =
            MathHelper::wrap_angle_to_180_float(self.e.rotation_yaw - self.render_yaw_offset)
                .clamp(-75.0, 75.0);
        self.render_yaw_offset = self.e.rotation_yaw - head;
        if head * head > 2500.0 {
            self.render_yaw_offset += head * 0.2;
        }

        while self.e.rotation_yaw - self.e.prev_rotation_yaw < -180.0 {
            self.e.prev_rotation_yaw -= 360.0;
        }
        while self.e.rotation_yaw - self.e.prev_rotation_yaw >= 180.0 {
            self.e.prev_rotation_yaw += 360.0;
        }
        while self.render_yaw_offset - self.prev_render_yaw_offset < -180.0 {
            self.prev_render_yaw_offset -= 360.0;
        }
        while self.render_yaw_offset - self.prev_render_yaw_offset >= 180.0 {
            self.prev_render_yaw_offset += 360.0;
        }
        while self.e.rotation_pitch - self.e.prev_rotation_pitch < -180.0 {
            self.e.prev_rotation_pitch -= 360.0;
        }
        while self.e.rotation_pitch - self.e.prev_rotation_pitch >= 180.0 {
            self.e.prev_rotation_pitch += 360.0;
        }
        while self.rotation_yaw_head - self.prev_rotation_yaw_head < -180.0 {
            self.prev_rotation_yaw_head -= 360.0;
        }
        while self.rotation_yaw_head - self.prev_rotation_yaw_head >= 180.0 {
            self.prev_rotation_yaw_head += 360.0;
        }

        // EntityPlayer.onUpdate after super.onUpdate: the cape's point.
        self.cape.update([self.e.pos_x, self.e.pos_y, self.e.pos_z]);

        // `if (!worldObj.isClient) foodStats.onUpdate(this)`
        if !env.remote {
            self.update_food(state, env, events);
        }
    }

    /// `EntityLivingBase.handleHealthUpdate` for the server's entity status
    /// about the client player: 2 it was hurt, 3 it died. (Status 9, the
    /// end of eating, is the game's: it changes the inventory.)
    pub fn handle_health_update(
        &mut self,
        status: i8,
        state: &mut PlayerState,
        events: &mut Events,
    ) {
        match status {
            2 => {
                self.limb_swing_amount = 1.5;
                self.hurt_resistant_time = self.max_hurt_resistant_time;
                self.hurt_time = 10;
                self.max_hurt_time = 10;
                self.attacked_at_yaw = 0.0;
                let pitch = (self.e.rand.next_float() - self.e.rand.next_float()) * 0.2 + 1.0;
                self.play_sound(events, "game.player.hurt", 1.0, pitch);
                // attackEntityFrom(DamageSource.generic, 0): the client
                // player ignores it.
            }
            3 => {
                let pitch = (self.e.rand.next_float() - self.e.rand.next_float()) * 0.2 + 1.0;
                self.play_sound(events, "game.player.die", 1.0, pitch);
                state.health = 0.0;
                self.on_death(DamageSource::Generic);
            }
            _ => {}
        }
    }

    /// `EntityClientPlayerMP.setPlayerSPHealth` (the first value the server
    /// sends is taken as it is) → `EntityPlayerSP.setPlayerSPHealth`: a
    /// loss hurts the player by the difference, a gain makes the hearts
    /// flash once.
    pub fn set_player_sp_health(&mut self, state: &mut PlayerState, health: f32, first: bool) {
        if first {
            state.set_health(health);
            return;
        }
        let loss = state.health - health;
        if loss <= 0.0 {
            state.set_health(health);
            if loss < 0.0 {
                self.hurt_resistant_time = self.max_hurt_resistant_time / 2;
            }
        } else {
            self.last_damage = loss;
            self.hurt_resistant_time = self.max_hurt_resistant_time;
            // EntityClientPlayerMP.damageEntity: no armour, no absorption.
            state.set_health(state.health - loss);
            self.hurt_time = 10;
            self.max_hurt_time = 10;
        }
    }
}

/// `EntityLivingBase.applyPotionDamageCalculations`: resistance takes a
/// fifth off per level (except for the void), and what is left is never
/// below zero. The protection enchantments' share is not ported.
fn apply_potion_damage_calculations(state: &PlayerState, source: DamageSource, amount: f32) -> f32 {
    if source.is_damage_absolute() {
        return amount;
    }
    let mut amount = amount;
    if let Some(e) = state.effects.get(potion::RESISTANCE)
        && source != DamageSource::OutOfWorld
    {
        let reduced = (e.amplifier + 1).wrapping_mul(5);
        let left = 25 - reduced;
        amount = amount * left as f32 / 25.0;
    }
    if amount <= 0.0 {
        return 0.0;
    }
    amount
}

/// `getArmSwingAnimationEnd`: haste quickens the swing, mining fatigue
/// slows it.
pub fn arm_swing_animation_end(state: &PlayerState) -> i32 {
    if let Some(e) = state.effects.get(potion::HASTE) {
        6 - (1 + e.amplifier)
    } else if let Some(e) = state.effects.get(potion::MINING_FATIGUE) {
        6 + (1 + e.amplifier) * 2
    } else {
        6
    }
}

/// `Potion.applyAttributesModifiersToEntity`: the potion's modifier, named
/// after the potion and the amplifier, at the amplifier's strength
/// (`func_111183_a`); absorption also adds its hearts (`PotionAbsoption`).
fn apply_potion_attributes(state: &mut PlayerState, id: u8, amplifier: i32) {
    let Some(p) = potion::by_id(id as i32) else {
        return;
    };
    if id == potion::ABSORPTION {
        let extra = 4i32.wrapping_mul(amplifier.wrapping_add(1)) as f32;
        state.absorption = (state.absorption + extra).max(0.0);
    }
    let Some(m) = p.modifier else {
        return;
    };
    let Some(inst) = state.attributes.get_mut(m.attribute.name()) else {
        return;
    };
    let uuid = attributes::parse_uuid(m.uuid);
    inst.remove(uuid);
    if let Some(modifier) = AttributeModifier::new(
        uuid,
        format!("{} {amplifier}", p.name),
        p.modifier_amount(amplifier, &m),
        m.operation as i32,
    ) {
        inst.apply(modifier);
    }
}

/// `Potion.removeAttributesModifiersFromEntity`: absorption takes its
/// hearts back (`PotionAbsoption`) and the end of health boost brings the
/// health down to the maximum (`PotionHealthBoost`).
fn remove_potion_attributes(state: &mut PlayerState, id: u8, amplifier: i32) {
    let Some(p) = potion::by_id(id as i32) else {
        return;
    };
    if id == potion::ABSORPTION {
        let extra = 4i32.wrapping_mul(amplifier.wrapping_add(1)) as f32;
        state.absorption = (state.absorption - extra).max(0.0);
    }
    if let Some(m) = p.modifier
        && let Some(inst) = state.attributes.get_mut(m.attribute.name())
    {
        inst.remove(attributes::parse_uuid(m.uuid));
    }
    if id == potion::HEALTH_BOOST && state.health > state.max_health() {
        let max = state.max_health();
        state.set_health(max);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::{GameType, MAX_HEALTH};
    use mc_world::Chunk;
    use mc_world::block::VanillaBlocks;

    /// A flat stone floor at y = 0..=63 over a 3×3 chunk area.
    fn flat_world() -> ClientWorld {
        let mut w = ClientWorld::new();
        for cx in -1..=1 {
            for cz in -1..=1 {
                let mut c = Chunk::new(cx, cz, true);
                for x in 0..16 {
                    for z in 0..16 {
                        for y in 60..64 {
                            c.set_block(x, y, z, 1, 0, &VanillaBlocks);
                        }
                    }
                }
                c.generate_skylight_map(&VanillaBlocks);
                w.insert(c);
            }
        }
        w
    }

    fn tick(
        p: &mut PlayerEntity,
        w: &ClientWorld,
        s: &mut PlayerState,
        keys: &InputState,
        n: usize,
    ) {
        let mut ev = Events::default();
        for _ in 0..n {
            p.on_update(w, s, keys, &TickEnv::default(), &mut ev);
        }
    }

    #[test]
    fn player_falls_and_lands_on_the_floor() {
        let w = flat_world();
        let mut s = PlayerState::new(GameType::Survival);
        let mut p = PlayerEntity::new();
        p.place(8.5, 66.0, 8.5, 0.0, 0.0);
        tick(&mut p, &w, &mut s, &InputState::default(), 40);
        assert!(p.e.on_ground);
        assert!((p.e.bounding_box.min_y - 64.0).abs() < 1e-9);
        assert!((p.e.pos_y - (64.0 + 1.62f32 as f64)).abs() < 1e-6);
        assert_eq!(s.health, MAX_HEALTH, "a two block drop does no damage");
    }

    #[test]
    fn walking_speed_matches_vanilla() {
        // Vanilla walking converges on 4.317 blocks per second.
        let w = flat_world();
        let mut s = PlayerState::new(GameType::Survival);
        let mut p = PlayerEntity::new();
        p.place(8.5, 64.0, -8.0, 0.0, 0.0);
        let keys = InputState {
            forward: true,
            ..Default::default()
        };
        tick(&mut p, &w, &mut s, &keys, 40);
        let z0 = p.e.pos_z;
        tick(&mut p, &w, &mut s, &keys, 20);
        let speed = p.e.pos_z - z0;
        assert!((speed - 4.317).abs() < 0.01, "walk speed {speed}");
        assert!(p.e.on_ground);
    }

    #[test]
    fn sprinting_is_thirty_percent_faster() {
        let w = flat_world();
        let mut s = PlayerState::new(GameType::Survival);
        let mut p = PlayerEntity::new();
        p.place(8.5, 64.0, -12.0, 0.0, 0.0);
        let keys = InputState {
            forward: true,
            sprint: true,
            ..Default::default()
        };
        tick(&mut p, &w, &mut s, &keys, 40);
        assert!(p.is_sprinting());
        let z0 = p.e.pos_z;
        tick(&mut p, &w, &mut s, &keys, 20);
        let speed = p.e.pos_z - z0;
        assert!((speed - 5.612).abs() < 0.01, "sprint speed {speed}");
    }

    #[test]
    fn a_sprint_doubles_flying_speed_only_on_1_8() {
        let first_step = |v1_8: bool| {
            let w = flat_world();
            let mut s = PlayerState::new(GameType::Survival);
            s.abilities.may_fly = true;
            s.abilities.flying = true;
            let mut p = PlayerEntity::new();
            p.place(8.5, 70.0, -12.0, 0.0, 0.0);
            p.set_sprinting(&mut s, true);
            let env = TickEnv {
                remote: true,
                v1_8,
                ..TickEnv::default()
            };
            let keys = InputState {
                forward: true,
                sprint: true,
                ..Default::default()
            };
            let z0 = p.e.pos_z;
            p.on_update(&w, &mut s, &keys, &env, &mut Events::default());
            p.e.pos_z - z0
        };
        // fly speed 0.05 × moveForward 0.98, doubled by 1.8's sprint.
        assert!(
            (first_step(false) - 0.049).abs() < 1e-6,
            "{}",
            first_step(false)
        );
        assert!(
            (first_step(true) - 0.098).abs() < 1e-6,
            "{}",
            first_step(true)
        );
    }

    #[test]
    fn jump_apex_matches_vanilla() {
        let w = flat_world();
        let mut s = PlayerState::new(GameType::Survival);
        let mut p = PlayerEntity::new();
        p.place(8.5, 64.0, 8.5, 0.0, 0.0);
        tick(&mut p, &w, &mut s, &InputState::default(), 5);
        let keys = InputState {
            jump: true,
            ..Default::default()
        };
        let mut top: f64 = 0.0;
        let mut ev = Events::default();
        for _ in 0..12 {
            p.on_update(&w, &mut s, &keys, &TickEnv::default(), &mut ev);
            top = top.max(p.e.bounding_box.min_y - 64.0);
        }
        // 0.42, 0.7532, 1.0013, 1.1661, 1.2492; the next upward speed
        // (0.003) is below the 0.005 cutoff of `onLivingUpdate`.
        assert!((top - 1.2492).abs() < 0.001, "jump apex {top}");
    }

    #[test]
    fn long_falls_hurt() {
        let w = flat_world();
        let mut s = PlayerState::new(GameType::Survival);
        let mut p = PlayerEntity::new();
        p.place(8.5, 73.5, 8.5, 0.0, 0.0);
        tick(&mut p, &w, &mut s, &InputState::default(), 60);
        assert!(p.e.on_ground);
        // `updateFallState` does not count the tick that lands, so 9.5
        // blocks leave a fall distance of about 8.4: ceil(8.4 − 3) = 6.
        assert_eq!(s.health, MAX_HEALTH - 6.0);
        assert_eq!(p.hurt_resistant_time, 0);
    }

    #[test]
    fn creative_players_take_no_fall_damage_and_can_fly() {
        let w = flat_world();
        let mut s = PlayerState::new(GameType::Creative);
        let mut p = PlayerEntity::new();
        p.place(8.5, 80.0, 8.5, 0.0, 0.0);
        tick(&mut p, &w, &mut s, &InputState::default(), 80);
        assert_eq!(s.health, MAX_HEALTH);
        // Double-tap jump toggles flight.
        let jump = InputState {
            jump: true,
            ..Default::default()
        };
        tick(&mut p, &w, &mut s, &jump, 1);
        tick(&mut p, &w, &mut s, &InputState::default(), 1);
        tick(&mut p, &w, &mut s, &jump, 1);
        assert!(s.abilities.flying);
        tick(&mut p, &w, &mut s, &jump, 10);
        let y = p.e.bounding_box.min_y;
        tick(&mut p, &w, &mut s, &InputState::default(), 40);
        assert!(s.abilities.flying, "still flying");
        assert!(p.e.bounding_box.min_y > 64.5, "hovering at {y}");
    }

    #[test]
    fn sneaking_stops_at_ledges() {
        let mut w = flat_world();
        // Remove the floor beyond z = 10 in the centre chunk.
        for x in 0..16 {
            for z in 10..16 {
                for y in 60..64 {
                    w.set_block(x, y, z, 0, 0);
                }
            }
        }
        let mut s = PlayerState::new(GameType::Survival);
        let mut p = PlayerEntity::new();
        p.place(8.5, 64.0, 8.0, 0.0, 0.0);
        let keys = InputState {
            forward: true,
            sneak: true,
            ..Default::default()
        };
        tick(&mut p, &w, &mut s, &keys, 200);
        assert!(p.e.on_ground, "did not walk off");
        assert!(p.e.pos_z < 10.31, "stopped at the edge: {}", p.e.pos_z);
    }

    #[test]
    fn movement_input_scales_while_sneaking() {
        let mut m = MovementInput::default();
        m.update(&InputState {
            forward: true,
            left: true,
            sneak: true,
            ..Default::default()
        });
        assert_eq!(m.move_forward, 0.3);
        assert_eq!(m.move_strafe, 0.3);
        assert!(m.sneak && !m.jump);
    }

    #[test]
    fn look_vector_follows_yaw_and_pitch() {
        let mut p = PlayerEntity::new();
        p.place(0.0, 64.0, 0.0, 0.0, 0.0);
        let l = p.look(1.0);
        assert!(l.z > 0.999 && l.x.abs() < 1e-3 && l.y.abs() < 1e-3);
        p.e.rotation_pitch = -90.0;
        assert!(p.look(1.0).y > 0.999);
    }

    /// The blocks a second the player walks after a forty-tick run-up.
    fn walk_speed(p: &mut PlayerEntity, s: &mut PlayerState, z: f64) -> f64 {
        let w = flat_world();
        p.place(8.5, 64.0, z, 0.0, 0.0);
        let keys = InputState {
            forward: true,
            ..Default::default()
        };
        tick(p, &w, s, &keys, 40);
        let z0 = p.e.pos_z;
        tick(p, &w, s, &keys, 20);
        p.e.pos_z - z0
    }

    /// `getFOVMultiplier`: a drawn bow narrows the view by 0.15 at full
    /// draw (the square of the draw before), or by the Perspective mod's
    /// "Aiming Multiplier"; "Static Swiftness" leaves speed out.
    #[test]
    fn a_drawn_bow_narrows_the_view() {
        use crate::cb::perspective::FovOptions;
        let mut s = PlayerState::new(GameType::Survival);
        let mut p = PlayerEntity::new();
        let vanilla = FovOptions::default();
        assert_eq!(p.fov_multiplier(&s, &vanilla), 1.0);
        let bow = mc_item::item_by_name("bow").unwrap();
        s.inventory.main[0] = Some(ItemStack::new(bow, 1, 0));
        p.item_in_use_slot = Some(0);
        p.item_in_use_count = 72000 - 10;
        assert_eq!(p.fov_multiplier(&s, &vanilla), 1.0 - 0.25 * 0.15);
        p.item_in_use_count = 72000 - 40;
        assert_eq!(p.fov_multiplier(&s, &vanilla), 1.0 - 0.15);
        let aiming = FovOptions {
            static_swiftness: false,
            aiming_multiplier: 0.75,
        };
        assert_eq!(p.fov_multiplier(&s, &aiming), 0.25);
        // A sword being blocked with is no bow.
        let sword = mc_item::item_by_name("diamond_sword").unwrap();
        s.inventory.main[0] = Some(ItemStack::new(sword, 1, 0));
        assert_eq!(p.fov_multiplier(&s, &vanilla), 1.0);
        // Swiftness widens the view, but not with "Static Swiftness".
        p.clear_item_in_use();
        p.add_potion_effect(&mut s, PotionEffect::new(potion::SPEED, 200, 1), false);
        assert!(p.fov_multiplier(&s, &vanilla) > 1.0);
        let fixed = FovOptions {
            static_swiftness: true,
            ..vanilla
        };
        assert_eq!(p.fov_multiplier(&s, &fixed), 1.0);
    }

    #[test]
    fn swiftness_speeds_the_walk_up_and_runs_out() {
        let mut s = PlayerState::new(GameType::Survival);
        let mut p = PlayerEntity::new();
        // Swiftness II for long enough to measure: 0.2 × 2 on operation 2.
        p.add_potion_effect(&mut s, PotionEffect::new(potion::SPEED, 200, 1), false);
        let speed = walk_speed(&mut p, &mut s, -12.0);
        assert!((speed - 4.317 * 1.4).abs() < 0.02, "swift walk {speed}");
        // The effect counted down while walking.
        assert_eq!(s.effects.get(potion::SPEED).unwrap().duration, 140);
        // When it runs out it takes its modifier with it.
        let mut ev = Events::default();
        let w = flat_world();
        for _ in 0..140 {
            p.on_update(
                &w,
                &mut s,
                &InputState::default(),
                &TickEnv::default(),
                &mut ev,
            );
        }
        assert!(!s.is_potion_active(potion::SPEED));
        let base = s.attributes.value(attributes::MOVEMENT_SPEED);
        assert_eq!(base, 0.100_000_001_490_116_12);
        let speed = walk_speed(&mut p, &mut s, -12.0);
        assert!((speed - 4.317).abs() < 0.01, "walk {speed}");
    }

    #[test]
    fn slowness_and_the_fov_follow_the_attribute() {
        let mut s = PlayerState::new(GameType::Survival);
        let mut p = PlayerEntity::new();
        let fov = p.fov_multiplier(&s, &Default::default());
        p.add_potion_effect(&mut s, PotionEffect::new(potion::SPEED, 200, 0), false);
        assert!(
            p.fov_multiplier(&s, &Default::default()) > fov,
            "swiftness widens the view"
        );
        p.clear_active_potions(&mut s, false);
        assert_eq!(
            p.fov_multiplier(&s, &Default::default()),
            fov,
            "milk takes the modifier off"
        );
        p.add_potion_effect(&mut s, PotionEffect::new(potion::SLOWNESS, 200, 0), false);
        let speed = walk_speed(&mut p, &mut s, -12.0);
        assert!((speed - 4.317 * 0.85).abs() < 0.02, "slow walk {speed}");
    }

    #[test]
    fn fire_resistance_keeps_fire_and_lava_off() {
        let mut s = PlayerState::new(GameType::Survival);
        let mut p = PlayerEntity::new();
        let (env, mut ev) = (TickEnv::default(), Events::default());
        p.add_potion_effect(
            &mut s,
            PotionEffect::new(potion::FIRE_RESISTANCE, 3600, 0),
            false,
        );
        for source in [
            DamageSource::Lava,
            DamageSource::OnFire,
            DamageSource::InFire,
        ] {
            assert!(!p.attack_entity_from(&mut s, source, 4.0, &env, &mut ev));
        }
        assert_eq!(s.health, MAX_HEALTH);
        // Other damage still hurts.
        assert!(p.attack_entity_from(&mut s, DamageSource::Fall, 4.0, &env, &mut ev));
        assert_eq!(s.health, MAX_HEALTH - 4.0);
        // Without the effect lava burns.
        let mut s = PlayerState::new(GameType::Survival);
        let mut p = PlayerEntity::new();
        assert!(p.attack_entity_from(&mut s, DamageSource::Lava, 4.0, &env, &mut ev));
        assert!(s.health < MAX_HEALTH);
    }

    #[test]
    fn resistance_cuts_damage_by_a_fifth_a_level() {
        let mut s = PlayerState::new(GameType::Survival);
        let mut p = PlayerEntity::new();
        let (env, mut ev) = (TickEnv::default(), Events::default());
        p.add_potion_effect(&mut s, PotionEffect::new(potion::RESISTANCE, 200, 1), false);
        assert!(p.attack_entity_from(&mut s, DamageSource::Fall, 10.0, &env, &mut ev));
        // (25 − 2 × 5) / 25 of 10.
        assert!((s.health - (MAX_HEALTH - 6.0)).abs() < 1e-5, "{}", s.health);
    }

    #[test]
    fn regeneration_heals_every_fifty_ticks() {
        let w = flat_world();
        let mut s = PlayerState::new(GameType::Survival);
        let mut p = PlayerEntity::new();
        p.place(8.5, 64.0, 8.5, 0.0, 0.0);
        s.set_health(10.0);
        p.add_potion_effect(
            &mut s,
            PotionEffect::new(potion::REGENERATION, 100, 0),
            false,
        );
        let env = TickEnv {
            natural_regeneration: false,
            ..TickEnv::default()
        };
        let mut ev = Events::default();
        for _ in 0..100 {
            p.on_update(&w, &mut s, &InputState::default(), &env, &mut ev);
        }
        // At 100 and 50 ticks left.
        assert_eq!(s.health, 12.0);
        assert!(!s.is_potion_active(potion::REGENERATION));
    }

    #[test]
    fn a_servers_effects_leave_the_attributes_to_it() {
        let w = flat_world();
        let mut s = PlayerState::new(GameType::Survival);
        let mut p = PlayerEntity::new();
        p.place(8.5, 64.0, 8.5, 0.0, 0.0);
        let env = TickEnv {
            remote: true,
            ..TickEnv::default()
        };
        p.add_potion_effect(&mut s, PotionEffect::new(potion::SPEED, 2, 1), true);
        assert_eq!(
            s.attributes.value(attributes::MOVEMENT_SPEED),
            0.100_000_001_490_116_12,
            "S20 brings the modifier"
        );
        let mut ev = Events::default();
        for _ in 0..5 {
            p.on_update(&w, &mut s, &InputState::default(), &env, &mut ev);
        }
        // The client counts down to 0 and waits for S1E.
        assert_eq!(s.effects.get(potion::SPEED).unwrap().duration, 0);
        p.remove_potion_effect_client(&mut s, potion::SPEED);
        assert!(s.effects.is_empty());
    }

    #[test]
    fn effects_and_attributes_survive_saving() {
        let mut s = PlayerState::new(GameType::Survival);
        let mut p = PlayerEntity::new();
        p.add_potion_effect(&mut s, PotionEffect::new(potion::SPEED, 1200, 1), false);
        p.add_potion_effect(
            &mut s,
            PotionEffect::new(potion::HEALTH_BOOST, 1200, 0),
            false,
        );
        assert_eq!(s.max_health(), 24.0);
        s.set_health(23.0);
        let mut c = mc_nbt::NbtCompound::new();
        s.write_nbt(&mut c);
        let back = PlayerState::read_nbt(&c, GameType::Survival);
        assert_eq!(back.effects.ordered(), s.effects.ordered());
        assert_eq!(back.max_health(), 24.0);
        assert_eq!(back.health, 23.0, "health reads after the boost");
        assert_eq!(
            back.attributes.value(attributes::MOVEMENT_SPEED),
            s.attributes.value(attributes::MOVEMENT_SPEED)
        );
    }

    #[test]
    fn toggle_sprint_sprints_without_the_key_and_boosts_flight() {
        use crate::cb::mods::toggle_sprint;
        let w = flat_world();
        let mut s = PlayerState::new(GameType::Survival);
        let mut p = PlayerEntity::new();
        p.place(8.5, 64.0, -12.0, 0.0, 0.0);
        let mut m = toggle_sprint::module();
        m.enabled = true;
        toggle_sprint::helper(|h| *h = toggle_sprint::Helper::default());
        toggle_sprint::publish(Some(&m));
        let forward = InputState {
            forward: true,
            ..Default::default()
        };
        // The toggle starts on: forward alone sprints.
        tick(&mut p, &w, &mut s, &forward, 40);
        assert!(p.is_sprinting());
        let z0 = p.e.pos_z;
        tick(&mut p, &w, &mut s, &forward, 20);
        let speed = p.e.pos_z - z0;
        assert!((speed - 5.612).abs() < 0.01, "sprint speed {speed}");
        assert_eq!(
            toggle_sprint::helper(|h| h.status.clone()),
            "Sprinting (Toggled)"
        );
        // A tap of the sprint key turns it off.
        let sprint = InputState {
            sprint: true,
            ..forward
        };
        tick(&mut p, &w, &mut s, &sprint, 1);
        tick(&mut p, &w, &mut s, &forward, 1);
        assert!(!p.is_sprinting());
        assert_eq!(toggle_sprint::helper(|h| h.status.clone()), "");

        // Creative flight with the sprint key: four times the speed.
        let mut s = PlayerState::new(GameType::Creative);
        s.abilities.flying = true;
        let mut p = PlayerEntity::new();
        p.place(8.5, 70.0, 8.5, 0.0, 0.0);
        tick(&mut p, &w, &mut s, &sprint, 1);
        assert_eq!(s.abilities.fly_speed, 0.027_272_727_f32 * 1.833_333_4 * 4.0);
        assert!((s.abilities.fly_speed - 0.2).abs() < 1e-6);
        assert_eq!(
            toggle_sprint::helper(|h| h.status.clone()),
            "Flying (4.00x boost)"
        );
        tick(&mut p, &w, &mut s, &forward, 1);
        assert!((s.abilities.fly_speed - 0.05).abs() < 1e-6);
        assert_eq!(toggle_sprint::helper(|h| h.status.clone()), "Flying");

        // Disabled: vanilla again, no sprint without the key.
        toggle_sprint::publish(None);
        let mut s = PlayerState::new(GameType::Survival);
        let mut p = PlayerEntity::new();
        p.place(8.5, 64.0, -12.0, 0.0, 0.0);
        tick(&mut p, &w, &mut s, &forward, 20);
        assert!(!p.is_sprinting());
    }
}
