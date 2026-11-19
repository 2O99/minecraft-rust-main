//! The other players on a server
//! (`net.minecraft.client.entity.EntityOtherPlayerMP`).

use super::player::eating_crumb;
use super::{CapeChase, Entity, Events, PlayerTextures, WorldEvent, death_puffs, potion_swirl};
use crate::player::{GameType, MAX_HEALTH, PlayerState};
use crate::world_view::ClientWorld;
use mc_core::{JavaRandom, MathHelper};
use mc_item::ItemStack;
use mc_item::tool::{self, UseAction};
use std::f32::consts::PI;

/// `EntityOtherPlayerMP.getEyeHeight`: its `posY` is at the feet.
pub const EYE_HEIGHT: f32 = 1.82;

/// The randoms an update draws from besides the player's own:
/// `worldObj.rand` and `Math.random()`.
pub struct Rands<'a> {
    pub world: &'a mut JavaRandom,
    pub math: &'a mut JavaRandom,
}

/// `DataWatcher` entry 0 bits (`Entity.getFlag`).
pub const FLAG_BURNING: u8 = 1;
pub const FLAG_SNEAKING: u8 = 1 << 1;
pub const FLAG_SPRINTING: u8 = 1 << 3;
/// `isEating`: the player is using its held item.
pub const FLAG_EATING: u8 = 1 << 4;
pub const FLAG_INVISIBLE: u8 = 1 << 5;

/// `EntityOtherPlayerMP`: a player the server tracks near this one. It does
/// not move by itself: each position the server sends is reached over the
/// next three ticks.
#[derive(Debug, Clone)]
pub struct OtherPlayer {
    pub e: Entity,
    /// `getCommandSenderName`
    pub name: String,
    /// `inventory`: what the server shows of it, the held item in slot 0
    /// (`currentItem` stays 0) and the armour.
    pub state: PlayerState,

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
    pub prev_limb_swing_amount: f32,
    pub limb_swing_amount: f32,
    pub limb_swing: f32,
    pub render_yaw_offset: f32,
    pub prev_render_yaw_offset: f32,
    pub rotation_yaw_head: f32,
    pub prev_rotation_yaw_head: f32,
    /// `DataWatcher` 6: `getHealth`.
    pub health: f32,
    /// `DataWatcher` 0: the `FLAG_*` bits.
    pub flags: u8,
    /// `DataWatcher` 7: the colour of the active potion effects, 0 for
    /// none.
    pub potion_color: i32,
    /// `DataWatcher` 8: they all come from a beacon.
    pub potion_ambient: bool,
    /// `DataWatcher` 9: `getArrowCountInEntity`, the arrows stuck in it
    /// (only a server counts them down).
    pub arrow_count: i32,
    pub camera_yaw: f32,
    pub prev_camera_yaw: f32,
    pub camera_pitch: f32,
    pub prev_camera_pitch: f32,

    // --- EntityPlayer ---
    /// `itemInUse != null`
    pub item_in_use: bool,
    /// `itemInUseCount`
    pub item_in_use_count: i32,
    /// The point the cape swings towards.
    pub cape: CapeChase,
    /// `DataWatcher` 16 (bit 1 `getHideCape`).
    pub player_flags: u8,

    // --- AbstractClientPlayer ---
    /// The skin and capes the skin manager gave.
    pub textures: PlayerTextures,

    // --- EntityOtherPlayerMP ---
    /// `isItemInUse`: the eating flag turned the item use on.
    is_item_in_use: bool,
    /// `otherPlayerMPPosRotationIncrements`
    increments: i32,
    /// `otherPlayerMPX/Y/Z/Yaw/Pitch`
    target: [f64; 5],
}

impl OtherPlayer {
    /// `EntityOtherPlayerMP(World, GameProfile)`: no `yOffset` (its
    /// `posY` is at the feet), no step height, no collisions.
    pub fn new(entity_id: i32, name: String) -> Self {
        let mut e = Entity::new();
        e.entity_id = entity_id;
        e.set_size(0.6, 1.8);
        e.y_offset = 0.0;
        e.step_height = 0.0;
        e.no_clip = true;
        e.fire_resistance = 20;
        OtherPlayer {
            e,
            name,
            state: PlayerState::new(GameType::Survival),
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
            prev_limb_swing_amount: 0.0,
            limb_swing_amount: 0.0,
            limb_swing: 0.0,
            render_yaw_offset: 0.0,
            prev_render_yaw_offset: 0.0,
            rotation_yaw_head: 0.0,
            prev_rotation_yaw_head: 0.0,
            health: MAX_HEALTH,
            flags: 0,
            potion_color: 0,
            potion_ambient: false,
            arrow_count: 0,
            camera_yaw: 0.0,
            prev_camera_yaw: 0.0,
            camera_pitch: 0.0,
            prev_camera_pitch: 0.0,
            item_in_use: false,
            item_in_use_count: 0,
            cape: CapeChase::default(),
            player_flags: 0,
            textures: PlayerTextures::default(),
            is_item_in_use: false,
            increments: 0,
            target: [0.0; 5],
        }
    }

    /// `isSneaking`
    pub fn is_sneaking(&self) -> bool {
        self.flags & FLAG_SNEAKING != 0
    }

    /// `isBurning`: a client world only knows the server's flag.
    pub fn is_burning(&self) -> bool {
        self.flags & FLAG_BURNING != 0
    }

    /// `isInvisible`
    pub fn is_invisible(&self) -> bool {
        self.flags & FLAG_INVISIBLE != 0
    }

    /// `getHeldItem`
    pub fn held(&self) -> Option<&ItemStack> {
        self.state.inventory.main[0].as_ref()
    }

    /// `setPositionAndRotation2`: where the server says the player is, to
    /// be reached in `increments` ticks.
    pub fn set_position_and_rotation2(
        &mut self,
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
        increments: i32,
    ) {
        self.target = [x, y, z, yaw as f64, pitch as f64];
        self.increments = increments;
    }

    /// `setCurrentItemOrArmor`: slot 0 is the held item, 1–4 the armour
    /// from the boots up.
    pub fn set_current_item_or_armor(&mut self, slot: i16, stack: Option<ItemStack>) {
        if slot == 0 {
            // EntityPlayer.onUpdate drops an item use whose stack is no
            // longer the one held.
            if self.item_in_use {
                self.clear_item_in_use();
            }
            self.state.inventory.main[0] = stack;
        } else if (1..=4).contains(&slot) {
            self.state.inventory.armor[slot as usize - 1] = stack;
        }
    }

    /// `swingItem`
    pub fn swing_item(&mut self) {
        if !self.is_swing_in_progress
            || self.swing_progress_int >= 6 / 2
            || self.swing_progress_int < 0
        {
            self.swing_progress_int = -1;
            self.is_swing_in_progress = true;
        }
    }

    /// `performHurtAnimation`
    pub fn perform_hurt_animation(&mut self) {
        self.hurt_time = 10;
        self.max_hurt_time = 10;
        self.attacked_at_yaw = 0.0;
    }

    /// `EntityLivingBase.handleHealthUpdate`: 2 hurt, 3 dead, and 9 the
    /// item used up. The sounds go through `Entity.playSound`, which a
    /// client world leaves to the server.
    pub fn handle_health_update(&mut self, status: i8, events: &mut Events, rands: Rands<'_>) {
        match status {
            2 => {
                self.limb_swing_amount = 1.5;
                self.hurt_resistant_time = self.max_hurt_resistant_time;
                self.hurt_time = 10;
                self.max_hurt_time = 10;
                self.attacked_at_yaw = 0.0;
            }
            3 => {
                self.health = 0.0;
                // EntityPlayer.onDeath
                self.e.set_size(0.2, 0.2);
                let (x, y, z) = (self.e.pos_x, self.e.pos_y, self.e.pos_z);
                self.e.set_position(x, y, z);
                self.e.motion_y = 0.100_000_001_490_116_12;
                let a = (self.attacked_at_yaw + self.e.rotation_yaw) * PI / 180.0;
                self.e.motion_x = (-MathHelper::cos(a) * 0.1) as f64;
                self.e.motion_z = (-MathHelper::sin(a) * 0.1) as f64;
                self.e.y_offset = 0.1;
                // inventory.dropAllItems (a client world's `keepInventory`
                // is always off): the stacks leave the body. The item
                // entities that makes on the client world are not kept.
                let _ = self.state.inventory.take_all_items();
            }
            // EntityPlayer.handleHealthUpdate(9) → onItemUseFinish: the
            // last crumbs, then the client's copy of the held stack is
            // eaten or drunk from (an `EntityOtherPlayerMP` is never in
            // creative mode).
            9 if self.item_in_use => {
                let mut rands = rands;
                self.update_item_use(16, events, &mut rands);
                let held = &mut self.state.inventory.main[0];
                if let Some(stack) = held.as_mut() {
                    let item = stack.item;
                    let empty_container = match (tool::use_action(item), item.class) {
                        (_, "ItemBucketMilk") => Some("bucket"),
                        (_, "ItemPotion") => Some("glass_bottle"),
                        (UseAction::Eat, "ItemSoup") => Some("bowl"),
                        (UseAction::Eat, _) => None,
                        _ => {
                            self.clear_item_in_use();
                            return;
                        }
                    };
                    stack.size -= 1;
                    let bottle = item.class == "ItemPotion" && stack.size > 0;
                    if item.class == "ItemSoup" || stack.size <= 0 {
                        *held = empty_container
                            .and_then(mc_item::item_by_name)
                            .map(|c| ItemStack::new(c, 1, 0));
                    }
                    if bottle && let Some(b) = mc_item::item_by_name("glass_bottle") {
                        let _ = self
                            .state
                            .inventory
                            .add_item_stack(&mut ItemStack::new(b, 1, 0), false);
                    }
                }
                self.clear_item_in_use();
            }
            _ => {}
        }
    }

    /// `setItemInUse`
    fn set_item_in_use(&mut self, duration: i32) {
        if !self.item_in_use {
            self.item_in_use = true;
            self.item_in_use_count = duration;
        }
    }

    /// `clearItemInUse`
    fn clear_item_in_use(&mut self) {
        self.item_in_use = false;
        self.item_in_use_count = 0;
    }

    /// `EntityPlayer.updateItemUse(itemInUse, count)`: `count` crumbs of
    /// the food being eaten. The eating and drinking sounds go through
    /// `playSoundToNearExcept`, which a client world drops (the server
    /// sends them), though they roll their randoms.
    fn update_item_use(&mut self, count: i32, events: &mut Events, rands: &mut Rands<'_>) {
        let Some(stack) = self.held().cloned() else {
            return;
        };
        match tool::use_action(stack.item) {
            UseAction::Drink => {
                let _ = rands.world.next_float();
            }
            UseAction::Eat => {
                let e = &self.e;
                let eyes = [e.pos_x, e.pos_y + EYE_HEIGHT as f64, e.pos_z];
                let (yaw, pitch) = (e.rotation_yaw, e.rotation_pitch);
                for _ in 0..count {
                    let (name, pos, motion) =
                        eating_crumb(&mut self.e.rand, rands.math, eyes, yaw, pitch, &stack);
                    events.particle(&name, pos, motion);
                }
                let r = &mut self.e.rand;
                let _ = r.next_int_bounded(2);
                let _ = r.next_float();
                let _ = r.next_float();
            }
            _ => {}
        }
    }

    /// `getItemInUseCount`
    pub fn item_in_use_count(&self) -> i32 {
        if self.item_in_use {
            self.item_in_use_count
        } else {
            0
        }
    }

    /// `updateArmSwingProgress`
    fn update_arm_swing_progress(&mut self) {
        let end = 6;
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

    /// `getSwingProgress(partialTicks)`
    pub fn swing_progress_at(&self, partial: f32) -> f32 {
        let mut d = self.swing_progress - self.prev_swing_progress;
        if d < 0.0 {
            d += 1.0;
        }
        self.prev_swing_progress + d * partial
    }

    /// `Entity.getBrightness`: the light level at the player, 0–15.
    pub fn light_level(&self, world: &ClientWorld, skylight_subtracted: i32) -> i32 {
        let x = MathHelper::floor_double(self.e.pos_x);
        let z = MathHelper::floor_double(self.e.pos_z);
        if !world.contains(x >> 4, z >> 4) {
            return 0;
        }
        let h = (self.e.bounding_box.max_y - self.e.bounding_box.min_y) * 0.66;
        let y = MathHelper::floor_double(self.e.pos_y - self.e.y_offset as f64 + h);
        world.block_light_value(x, y, z, skylight_subtracted)
    }

    /// `World.updateEntity` → `EntityOtherPlayerMP.onUpdate`. Particles the
    /// player gives off go to `events`; its sounds are the server's to
    /// send.
    pub fn on_update(&mut self, world: &ClientWorld, events: &mut Events, mut rands: Rands<'_>) {
        // World.updateEntityWithOptionalForce
        self.e.last_tick_pos_x = self.e.pos_x;
        self.e.last_tick_pos_y = self.e.pos_y;
        self.e.last_tick_pos_z = self.e.pos_z;
        self.e.prev_rotation_yaw = self.e.rotation_yaw;
        self.e.prev_rotation_pitch = self.e.rotation_pitch;
        self.e.ticks_existed += 1;

        // EntityPlayer.onUpdate: the item being used, crumbling over its
        // last 25 ticks.
        if self.item_in_use {
            if self.held().is_some() {
                let count = self.item_in_use_count;
                if count <= 25 && count % 4 == 0 {
                    self.update_item_use(5, events, &mut rands);
                }
                // `--itemInUseCount == 0 && !isClient`: never finishes here.
                self.item_in_use_count -= 1;
            } else {
                self.clear_item_in_use();
            }
        }

        self.on_entity_update(world, events);
        self.on_living_update();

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

        // EntityOtherPlayerMP.onUpdate: the legs swing with the distance
        // moved.
        self.prev_limb_swing_amount = self.limb_swing_amount;
        let dx = self.e.pos_x - self.e.prev_pos_x;
        let dz = self.e.pos_z - self.e.prev_pos_z;
        let swing = (MathHelper::sqrt_double(dx * dx + dz * dz) * 4.0).min(1.0);
        self.limb_swing_amount += (swing - self.limb_swing_amount) * 0.4;
        self.limb_swing += self.limb_swing_amount;

        let eating = self.flags & FLAG_EATING != 0;
        if !self.is_item_in_use && eating && self.held().is_some() {
            let duration = self.held().map_or(0, |s| tool::max_use_duration(s.item));
            self.set_item_in_use(duration);
            self.is_item_in_use = true;
        } else if self.is_item_in_use && !eating {
            self.clear_item_in_use();
            self.is_item_in_use = false;
        }
    }

    /// `EntityLivingBase.onEntityUpdate` (with `Entity.onEntityUpdate`) on
    /// a client world.
    fn on_entity_update(&mut self, world: &ClientWorld, events: &mut Events) {
        self.prev_swing_progress = self.swing_progress;
        let e = &mut self.e;
        e.prev_distance_walked_modified = e.distance_walked_modified;
        e.prev_pos_x = e.pos_x;
        e.prev_pos_y = e.pos_y;
        e.prev_pos_z = e.pos_z;
        e.prev_rotation_pitch = e.rotation_pitch;
        e.prev_rotation_yaw = e.rotation_yaw;

        if self.flags & FLAG_SPRINTING != 0 && !e.in_water {
            let x = MathHelper::floor_double(e.pos_x);
            let y =
                MathHelper::floor_double(e.pos_y - 0.200_000_002_980_232_24 - e.y_offset as f64);
            let z = MathHelper::floor_double(e.pos_z);
            let id = world.block(x, y, z);
            // CheatBreaker: the Particles mod's "Show Sprinting Particles".
            if crate::cb::particles::sprint_particles() && id != 0 {
                let meta = world.metadata(x, y, z);
                let px = e.pos_x + (e.rand.next_float() as f64 - 0.5) * e.width as f64;
                let pz = e.pos_z + (e.rand.next_float() as f64 - 0.5) * e.width as f64;
                events.particle(
                    &format!("blockcrack_{id}_{meta}"),
                    [px, e.bounding_box.min_y + 0.1, pz],
                    [-e.motion_x * 4.0, 1.5, -e.motion_z * 4.0],
                );
            }
        }
        // handleWaterMovement: the splash particles show, its sound is the
        // server's.
        let mut splash = Events::default();
        e.handle_water_movement(world, true, "game.player.swim.splash", &mut splash);
        events.0.extend(
            splash
                .0
                .into_iter()
                .filter(|ev| matches!(ev, WorldEvent::Particle { .. })),
        );
        // `if (worldObj.isClient) fire = 0`
        e.fire = 0;
        e.first_update = false;

        self.prev_camera_pitch = self.camera_pitch;
        if self.hurt_time > 0 {
            self.hurt_time -= 1;
        }
        if self.hurt_resistant_time > 0 {
            self.hurt_resistant_time -= 1;
        }
        if self.health <= 0.0 {
            // onDeathUpdate: the body goes in a puff of smoke after a
            // second.
            self.death_time += 1;
            if self.death_time == 20 {
                self.e.is_dead = true;
                death_puffs(&mut self.e, events);
            }
        }
        // updatePotionEffects: its own effects are the server's; the
        // swirls show their colour.
        let invisible = self.is_invisible();
        potion_swirl(
            &mut self.e,
            self.potion_color,
            self.potion_ambient,
            invisible,
            events,
        );
        self.prev_render_yaw_offset = self.render_yaw_offset;
        self.prev_rotation_yaw_head = self.rotation_yaw_head;
        self.e.prev_rotation_yaw = self.e.rotation_yaw;
        self.e.prev_rotation_pitch = self.e.rotation_pitch;
    }

    /// `EntityOtherPlayerMP.onLivingUpdate`: a third of the way to where
    /// the server put the player, and the view bobbing values.
    fn on_living_update(&mut self) {
        // updateEntityActionState
        self.update_arm_swing_progress();

        if self.increments > 0 {
            let n = self.increments as f64;
            let [tx, ty, tz, tyaw, tpitch] = self.target;
            let e = &mut self.e;
            let x = e.pos_x + (tx - e.pos_x) / n;
            let y = e.pos_y + (ty - e.pos_y) / n;
            let z = e.pos_z + (tz - e.pos_z) / n;
            let mut dyaw = tyaw - e.rotation_yaw as f64;
            while dyaw < -180.0 {
                dyaw += 360.0;
            }
            while dyaw >= 180.0 {
                dyaw -= 360.0;
            }
            e.rotation_yaw = (e.rotation_yaw as f64 + dyaw / n) as f32;
            e.rotation_pitch =
                (e.rotation_pitch as f64 + (tpitch - e.rotation_pitch as f64) / n) as f32;
            self.increments -= 1;
            e.set_position(x, y, z);
            let (yaw, pitch) = (e.rotation_yaw, e.rotation_pitch);
            e.set_rotation(yaw, pitch);
        }

        self.prev_camera_yaw = self.camera_yaw;
        let e = &self.e;
        let mut bob = MathHelper::sqrt_double(e.motion_x * e.motion_x + e.motion_z * e.motion_z);
        let mut tilt = ((-e.motion_y * 0.200_000_002_980_232_24).atan() as f32) * 15.0;
        if bob > 0.1 {
            bob = 0.1;
        }
        if !e.on_ground || self.health <= 0.0 {
            bob = 0.0;
        }
        if e.on_ground || self.health <= 0.0 {
            tilt = 0.0;
        }
        self.camera_yaw += (bob - self.camera_yaw) * 0.4;
        self.camera_pitch += (tilt - self.camera_pitch) * 0.8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tick(p: &mut OtherPlayer, w: &ClientWorld, ev: &mut Events) {
        let (mut world, mut math) = (JavaRandom::new(1), JavaRandom::new(2));
        let rands = Rands {
            world: &mut world,
            math: &mut math,
        };
        p.on_update(w, ev, rands);
    }

    fn particles(ev: &Events) -> Vec<&str> {
        ev.0.iter()
            .filter_map(|e| match e {
                WorldEvent::Particle { name, .. } => Some(name.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn crumbs_fly_from_the_mouth_over_the_last_ticks_of_eating() {
        let w = ClientWorld::new();
        let mut p = OtherPlayer::new(7, "Notch".into());
        p.e.set_position_and_rotation(0.0, 64.0, 0.0, 0.0, 0.0);
        let fish = mc_item::item_by_name("cooked_fished").unwrap();
        p.set_current_item_or_armor(0, Some(ItemStack::new(fish, 1, 1)));
        p.flags = FLAG_EATING;
        let mut ev = Events::default();
        // 32 ticks to eat (the use starts at the end of the first): none
        // until 25 are left, then 5 whenever the count is a multiple of 4.
        for _ in 0..9 {
            tick(&mut p, &w, &mut ev);
        }
        assert!(particles(&ev).is_empty());
        assert_eq!(p.item_in_use_count(), 24);
        tick(&mut p, &w, &mut ev);
        assert_eq!(p.item_in_use_count(), 23);
        let names = particles(&ev);
        let crumb = format!("iconcrack_{}_1", fish.id);
        assert_eq!(names, vec![crumb.as_str(); 5], "a fish has subtypes");
        let WorldEvent::Particle { pos, motion, .. } = &ev.0[0] else {
            unreachable!()
        };
        // In front of the face (+z at yaw 0), below its 1.82.
        assert!(pos[2] > 0.5 && pos[1] < 65.82 && pos[1] > 64.9, "{pos:?}");
        assert!(motion[1] > 0.1, "{motion:?}");
        ev.0.clear();
        // The last bite: 16 more.
        let (mut world, mut math) = (JavaRandom::new(1), JavaRandom::new(2));
        let rands = Rands {
            world: &mut world,
            math: &mut math,
        };
        p.handle_health_update(9, &mut ev, rands);
        assert_eq!(particles(&ev).len(), 16);
    }

    #[test]
    fn potion_swirls_in_the_colour_the_server_says() {
        let w = ClientWorld::new();
        let mut p = OtherPlayer::new(7, "Notch".into());
        p.e.set_position_and_rotation(0.0, 64.0, 0.0, 0.0, 0.0);
        let mut ev = Events::default();
        for _ in 0..40 {
            tick(&mut p, &w, &mut ev);
        }
        assert!(particles(&ev).is_empty(), "no effects");
        p.potion_color = 0x7C_AFC6;
        for _ in 0..40 {
            tick(&mut p, &w, &mut ev);
        }
        let swirls: Vec<_> =
            ev.0.iter()
                .filter_map(|e| match e {
                    WorldEvent::Particle { name, pos, motion } => Some((name, pos, motion)),
                    _ => None,
                })
                .collect();
        // About every other tick.
        assert!((8..=32).contains(&swirls.len()), "{}", swirls.len());
        for (name, pos, motion) in swirls {
            assert_eq!(name, "mobSpell");
            assert!(pos[1] >= 64.0 && pos[1] <= 65.8);
            assert!((motion[0] - 0x7C as f64 / 255.0).abs() < 1e-9);
        }
    }

    #[test]
    fn moves_a_third_of_the_way_each_tick() {
        let w = ClientWorld::new();
        let mut p = OtherPlayer::new(7, "Notch".into());
        p.e.set_position_and_rotation(0.0, 64.0, 0.0, 0.0, 0.0);
        p.set_position_and_rotation2(3.0, 64.0, 0.0, 90.0, 0.0, 3);
        let mut ev = Events::default();
        tick(&mut p, &w, &mut ev);
        assert!((p.e.pos_x - 1.0).abs() < 1e-9);
        assert!((p.e.rotation_yaw - 30.0).abs() < 1e-4);
        tick(&mut p, &w, &mut ev);
        tick(&mut p, &w, &mut ev);
        assert!((p.e.pos_x - 3.0).abs() < 1e-9);
        // Then it stays put.
        tick(&mut p, &w, &mut ev);
        assert!((p.e.pos_x - 3.0).abs() < 1e-9);
        assert!(p.limb_swing_amount > 0.0);
    }

    #[test]
    fn eating_flag_starts_and_stops_the_item_use() {
        let w = ClientWorld::new();
        let mut p = OtherPlayer::new(7, "Notch".into());
        let apple = mc_item::item_by_name("apple").unwrap();
        p.set_current_item_or_armor(0, Some(ItemStack::new(apple, 1, 0)));
        let mut ev = Events::default();
        p.flags = FLAG_EATING;
        tick(&mut p, &w, &mut ev);
        assert_eq!(p.item_in_use_count(), 32);
        tick(&mut p, &w, &mut ev);
        assert_eq!(p.item_in_use_count(), 31);
        p.flags = 0;
        tick(&mut p, &w, &mut ev);
        assert_eq!(p.item_in_use_count(), 0);
    }

    #[test]
    fn dies_a_second_after_its_health_runs_out() {
        let w = ClientWorld::new();
        let mut p = OtherPlayer::new(7, "Notch".into());
        p.health = 0.0;
        let mut ev = Events::default();
        for _ in 0..19 {
            tick(&mut p, &w, &mut ev);
        }
        assert!(!p.e.is_dead);
        assert!(particles(&ev).is_empty());
        tick(&mut p, &w, &mut ev);
        assert!(p.e.is_dead);
        assert_eq!(particles(&ev), vec!["explode"; 20]);
    }
}
