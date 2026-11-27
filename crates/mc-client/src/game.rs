//! The running single-player game: the world, the player and what happens
//! each tick.
//!
//! Vanilla splits this between the client (`Minecraft.runTick`,
//! `PlayerControllerMP`, `ItemRenderer`) and the integrated server
//! (`ItemInWorldManager`, `WorldServer`, the server-side entities), joined
//! by packets. This port runs one world, so [`Game`] carries both halves:
//! the client's click handling and block-damage bookkeeping, and the
//! server's block removal, drops, item entities and pickup.

mod block_tick;
mod chest;
mod dispenser;
mod display;
mod fire;
mod furnace;
mod remote;

pub use chest::ChestLid;
pub use furnace::Furnace;

pub use remote::{JoinGame, Remote, UiRequest, slot_to_stack, stack_to_slot};

use crate::entity::falling::{FallingBlock, FallingEvent};
use crate::entity::item::ItemEntity;
use crate::entity::lightning::LightningBolt;
use crate::entity::other_player::OtherPlayer;
use crate::entity::particle::{EffectRenderer, FxSettings};
use crate::entity::player::{EYE_HEIGHT, InputState, PlayerEntity, TickEnv, eating_crumb};
use crate::entity::projectile::Projectile;
use crate::entity::{Events, WorldEvent, fresh_seed};
use crate::player::{GameType, MAX_AIR, MAX_HEALTH, PlayerState, Workbench};
use crate::ticks::PendingTicks;
use crate::weather::{RainSettings, WeatherState};
use crate::world_view::{ClientWorld, is_material};
use mc_core::{JavaRandom, MathHelper};
use mc_item::tool::{self, UseAction};
use mc_item::{ItemStack, item_by_id};
use mc_physics::AxisAlignedBB;
use mc_world::biome::biome_or_default;
use mc_world::block::liquid::{self, LiquidScratch, LiquidWorld};
use mc_world::block::place::{self, ItemUse, NeighborEffect, Placer, UseSoundKind};
use mc_world::block::shape::{self, BlockHit};
use mc_world::block::{BlockDef, block_by_id, drops};
use mc_world::celestial::{self, Weather};
use std::collections::VecDeque;
use std::f32::consts::PI;

/// `Blocks.redstone_ore` and `Blocks.lit_redstone_ore`.
const REDSTONE_ORE: u16 = 73;
const LIT_REDSTONE_ORE: u16 = 74;

/// Either `BlockRedstoneOre`.
fn is_redstone_ore(id: u16) -> bool {
    id == REDSTONE_ORE || id == LIT_REDSTONE_ORE
}

/// The key bindings the game reads each tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TickInput {
    /// The movement keys (`getIsKeyPressed`).
    pub keys: InputState,
    /// `keyBindAttack.getIsKeyPressed()`
    pub attack_held: bool,
    /// `keyBindUseItem.getIsKeyPressed()`
    pub use_held: bool,
    /// `keyBindAttack.isPressed()` counts since the last tick.
    pub attack_presses: u32,
    pub use_presses: u32,
    pub pick_presses: u32,
    pub drop_presses: u32,
    /// `GuiScreen.isCtrlKeyDown()` for the drop key.
    pub drop_stack: bool,
    /// `currentScreen == null && inGameHasFocus`
    pub focus: bool,
}

/// `ItemRenderer`'s equip animation.
#[derive(Debug, Clone, Default)]
pub struct HeldItem {
    /// `itemToRender`
    pub item: Option<ItemStack>,
    pub equipped_progress: f32,
    pub prev_equipped_progress: f32,
    equipped_slot: Option<usize>,
}

impl HeldItem {
    /// `updateEquippedItem`
    fn update(&mut self, current: Option<&ItemStack>, slot: usize) {
        self.prev_equipped_progress = self.equipped_progress;
        // Java compares stack identity (`var2 == itemToRender`): the stack
        // in an unchanged slot stays "the same" while it wears down or
        // shrinks. A stack of the same item in the same slot stands in.
        let mut same = self.equipped_slot == Some(slot)
            && match (current, self.item.as_ref()) {
                (Some(a), Some(b)) => a.item.id == b.item.id,
                (None, None) => true,
                _ => false,
            };
        if current.is_none() && self.item.is_none() {
            same = true;
        }
        if let (Some(a), Some(b)) = (current, self.item.as_ref())
            && a.item.id == b.item.id
            && a.damage == b.damage
        {
            same = true;
        }
        if same && self.item.as_ref() != current {
            self.item = current.cloned();
        }
        let max = 0.4f32;
        let target = if same { 1.0f32 } else { 0.0 };
        let step = (target - self.equipped_progress).clamp(-max, max);
        self.equipped_progress += step;
        if self.equipped_progress < 0.1 {
            self.item = current.cloned();
            self.equipped_slot = Some(slot);
        }
    }

    /// `resetEquippedProgress`
    pub fn reset(&mut self) {
        self.equipped_progress = 0.0;
    }
}

/// `PlayerControllerMP`'s block-breaking state.
#[derive(Debug, Clone, Default)]
struct Controller {
    /// `currentBlockX/Y/Z`
    current_block: (i32, i32, i32),
    /// `currentItemHittingBlock`
    current_item: Option<ItemStack>,
    /// `curBlockDamageMP`
    cur_block_damage: f32,
    step_sound_tick_counter: f32,
    block_hit_delay: i32,
    is_hitting_block: bool,
}

/// One world change an `onNeighborBlockChange` makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NeighborStep {
    /// `World.setBlock` with these flags.
    Set {
        x: i32,
        y: i32,
        z: i32,
        id: u16,
        meta: u8,
        flags: u8,
    },
    /// `Block.dropBlockAsItem(world, x, y, z, meta, 0)` for this block.
    Drop {
        x: i32,
        y: i32,
        z: i32,
        id: u16,
        meta: u8,
    },
    /// `playAuxSFX(2001, …)`: the break sound and fragments.
    BreakEffect {
        x: i32,
        y: i32,
        z: i32,
        id: u16,
        meta: u8,
    },
    /// `BlockLiquid.func_149799_m`: lava and water fizzing.
    Fizz { x: i32, y: i32, z: i32 },
    /// `BlockStaticLiquid.setNotStationary`, if the still liquid `id` is
    /// still there.
    Unsettle { x: i32, y: i32, z: i32, id: u16 },
}

/// A frame of the `notifyBlocksOfNeighborChange` recursion.
#[derive(Debug)]
enum NotifyFrame {
    /// The neighbours of a change, `next` the one to tell next.
    Neighbors { x: i32, y: i32, z: i32, next: usize },
    /// What is left of one `onNeighborBlockChange`.
    Steps(VecDeque<NeighborStep>),
}

/// What a right click on a block did, for `Minecraft.func_147121_ag`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RightClick {
    /// `PlayerControllerMP.onPlayerRightClick`: swing the arm, and don't
    /// go on to `onItemRightClick`.
    used: bool,
    /// The client's own `onItemUse` took items off the stack. What only
    /// the server takes (a bed, a sign) reaches the client in a slot packet
    /// later and doesn't restart the equip animation.
    client_used_items: bool,
}

/// `DestroyBlockProgress`: the crack overlay on the block being mined.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DamagedBlock {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    /// `getPartialBlockDamage`: 0–9, the `destroy_stage_<n>` texture.
    pub stage: u8,
}

/// A player whose skin and capes are to be looked up: what
/// `AbstractClientPlayer`'s constructor starts, for the game's owner to
/// hand to [`crate::skins::SkinManager::player_created`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkinRequest {
    /// A new client player (`EntityClientPlayerMP`), whose profile is the
    /// session's.
    Local,
    /// Another player (`EntityOtherPlayerMP`), with the profile
    /// `S0CPacketSpawnPlayer` gave it.
    Other {
        entity_id: i32,
        profile: crate::skins::GameProfile,
    },
}

/// The world, the player and the entities of a running game.
pub struct Game {
    pub world: ClientWorld,
    /// `thePlayer`: inventory, health, food, experience, abilities.
    pub player: PlayerState,
    /// `thePlayer`: position, movement and animation.
    pub entity: PlayerEntity,
    pub items: Vec<ItemEntity>,
    pub falling: Vec<FallingBlock>,
    /// A 1.8 server's armor stands, as the text they float.
    pub holograms: Vec<crate::entity::hologram::Hologram>,
    /// Arrows, thrown items and fishing hooks a server spawned.
    pub projectiles: Vec<Projectile>,
    /// `effectRenderer`
    pub effects: EffectRenderer,
    /// Sounds (and unhandled particle requests) since the last drain.
    pub events: Events,
    /// `World.rand`
    pub rand: JavaRandom,
    /// `objectMouseOver` when it is a block.
    pub mouse_over: Option<BlockHit>,
    left_click_counter: i32,
    right_click_delay_timer: i32,
    controller: Controller,
    /// `RenderGlobal.damagedBlocks` (the local player's entry).
    pub damaged_block: Option<DamagedBlock>,
    /// Ender pearls the player threw (the Cooldowns mod starts its timer
    /// when this changes).
    pub pearls_thrown: u32,
    /// `entityRenderer.itemRenderer`
    pub held: HeldItem,
    /// `EntityRenderer.fovModifierHand`
    pub fov_modifier_hand: f32,
    pub fov_modifier_hand_prev: f32,
    /// `EntityRenderer.fogColor1` and `fogColor2`: the light about the view
    /// entity, eased towards each tick, that darkens the fog colour.
    pub fog_color1: f32,
    pub fog_color2: f32,
    /// `EntityRenderer.rendererUpdateCount`
    pub renderer_update_count: i32,
    /// Difficulty and game rules.
    pub env: TickEnv,
    /// `WorldInfo.getWorldTotalTime`
    pub total_time: i64,
    /// `WorldInfo.getWorldTime`
    pub day_time: i64,
    /// The Time Changer's time of day: what the sky, the light and the
    /// clock show instead of `day_time`, which the game keeps (and saves)
    /// as it is ([`Game::sky_time`]).
    pub visual_day_time: Option<i64>,
    /// The Time Changer's "Horizon Y Level" ([`Game::sky_horizon`]).
    pub horizon_offset: f64,
    /// Game rule `doDaylightCycle`.
    pub daylight_cycle: bool,
    /// Game rule `doTileDrops`.
    pub do_tile_drops: bool,
    /// Game rule `doFireTick`: fire burns, spreads and goes out, and
    /// lightning sets fires.
    pub do_fire_tick: bool,
    /// `WorldServer`'s pending block updates.
    pub ticks: PendingTicks,
    /// The fields of `Blocks.flowing_water` and `flowing_lava`.
    liquid_scratch: [LiquidScratch; 2],
    /// Rain and thunder (`World.rainingStrength`, `thunderingStrength` and
    /// the `WorldInfo` clock).
    pub weather: WeatherState,
    /// The options rain is drawn with.
    pub rain_settings: RainSettings,
    /// What the Perspective mod changes of the hand's FOV
    /// (`getFOVMultiplier`), set each tick.
    pub fov_options: crate::cb::perspective::FovOptions,
    /// OptiFine's switches for the particles `doSpawnParticle` makes.
    pub fx_settings: FxSettings,
    /// `WorldClient.rand`: the client world's own random, which the
    /// display ticks and `doSpawnParticle` draw from (in single player the
    /// integrated server's world has its own).
    client_rand: JavaRandom,
    /// A single-player world of `WorldType.FLAT`, which has no void
    /// particles (`getWorldHasVoidParticles`).
    pub flat_world: bool,
    /// `EntityRenderer.random`
    renderer_rand: JavaRandom,
    /// `EntityRenderer.rainSoundCounter`
    rain_sound_counter: i32,
    /// `World.weatherEffects`: lightning bolts.
    pub bolts: Vec<LightningBolt>,
    /// `World.lastLightningBolt`: ticks the sky stays lit by a bolt.
    pub last_lightning_bolt: i32,
    /// `RenderGlobal.cloudTickCounter`: game ticks run, which the clouds
    /// drift by.
    pub cloud_tick_counter: i32,
    /// `World.updateLCG`
    update_lcg: i32,
    /// The server world's `skylightSubtracted`
    /// (`calculateSkylightSubtracted(1.0F)`, worked out each tick before
    /// the clock moves): how much darker than stored the sky light is for
    /// the blocks that grow by light. The client's own, for drawing, is
    /// [`TickEnv::skylight_subtracted`].
    pub server_skylight_subtracted: i32,
    /// `ServerConfigurationManager.getViewDistance`, which the integrated
    /// server copies from the render distance each tick: the radius of the
    /// chunks around the player that get block ticks (`activeChunkSet`).
    pub view_distance: i32,
    /// The distance to a log `BlockLeaves.updateTick` last found, kept by
    /// each kind of leaves (`field_150128_a`'s centre).
    leaves_distance: [i32; 2],
    /// `Item.itemRand`
    item_rand: JavaRandom,
    /// The client player's `hurtResistantTime`, which only
    /// `EntityPlayerSP.setPlayerSPHealth` sets: it makes the hearts' outline
    /// flash (`GuiIngame.func_110327_a`).
    pub client_hurt_resistant_time: i32,
    /// The health the client player last heard of from the server.
    client_health: f32,
    /// The server this game is played on (`NetHandlerPlayClient`); `None`
    /// for a single-player game.
    pub remote: Option<Box<Remote>>,
    /// A server's other players (`EntityOtherPlayerMP`).
    pub players: Vec<OtherPlayer>,
    /// `objectMouseOver` when it is an entity: its id.
    pub pointed_entity: Option<i32>,
    /// And its `hitVec`: where the crosshair met the entity (CheatBreaker's
    /// Reach Display measures to it).
    pub pointed_hit: Option<mc_core::Vec3>,
    /// `objectMouseOver == null`: the trace ran out of loaded world.
    mouse_over_none: bool,
    /// What the game asks of the screens.
    pub ui: Vec<UiRequest>,
    /// The players created since the last drain, for the skin manager.
    pub skin_requests: Vec<SkinRequest>,
    /// The client player's `getCommandSenderName`: the session's name.
    pub username: String,
    /// The creative screen shows a tab other than the inventory
    /// (`handleSetSlot` leaves its slots alone).
    pub creative_items_tab: bool,
    /// `NetHandlerPlayServer.field_147375_m`: the single-player server's
    /// limit on stacks the creative screen throws.
    creative_drop_threshold: i32,
    /// `EntityPlayerMP.currentWindowId`: the single-player server's last
    /// window id (1–100).
    current_window_id: u8,
    /// `Math.random()`
    math_random: JavaRandom,
    /// `BlockChest.field_149955_b`: where a broken chest's stacks fly.
    chest_rand: JavaRandom,
    /// The lids of the chests that are open or moving, by position.
    pub chest_lids: std::collections::BTreeMap<(i32, i32, i32), ChestLid>,
    /// The furnaces' tile entities the game has looked at, by position
    /// (their chunks hold the same as NBT).
    pub furnaces: std::collections::BTreeMap<(i32, i32, i32), Furnace>,
    /// `BlockFurnace.field_149933_a`: where a broken furnace's stacks fly.
    furnace_rand: JavaRandom,
    /// `BlockFurnace.field_149934_M`: a furnace is going on or out, which
    /// spills nothing.
    furnace_switching: bool,
    /// `BlockDispenser.field_149942_b`: where a broken dispenser's or
    /// dropper's stacks fly.
    dispenser_rand: JavaRandom,
}

impl Game {
    pub fn new(
        world: ClientWorld,
        player: PlayerState,
        entity: PlayerEntity,
        total_time: i64,
        day_time: i64,
    ) -> Self {
        let client_health = player.health;
        Game {
            world,
            player,
            entity,
            items: Vec::new(),
            falling: Vec::new(),
            holograms: Vec::new(),
            projectiles: Vec::new(),
            effects: EffectRenderer::default(),
            events: Events::default(),
            rand: JavaRandom::new(fresh_seed()),
            mouse_over: None,
            left_click_counter: 0,
            right_click_delay_timer: 0,
            controller: Controller {
                current_block: (-1, -1, -1),
                ..Default::default()
            },
            damaged_block: None,
            pearls_thrown: 0,
            held: HeldItem::default(),
            fov_modifier_hand: 1.0,
            fov_modifier_hand_prev: 1.0,
            fog_color1: 0.0,
            fog_color2: 0.0,
            renderer_update_count: 0,
            env: TickEnv::default(),
            total_time,
            day_time,
            visual_day_time: None,
            horizon_offset: 0.0,
            daylight_cycle: true,
            do_tile_drops: true,
            do_fire_tick: true,
            ticks: PendingTicks::default(),
            liquid_scratch: Default::default(),
            weather: WeatherState::default(),
            rain_settings: RainSettings::default(),
            fov_options: Default::default(),
            fx_settings: FxSettings::default(),
            client_rand: JavaRandom::new(fresh_seed()),
            flat_world: false,
            renderer_rand: JavaRandom::new(fresh_seed()),
            rain_sound_counter: 0,
            bolts: Vec::new(),
            last_lightning_bolt: 0,
            cloud_tick_counter: 0,
            update_lcg: JavaRandom::new(fresh_seed()).next_int(),
            // World.calculateInitialSkylight
            server_skylight_subtracted: celestial::skylight_subtracted(
                celestial::celestial_angle(day_time, 1.0),
                Weather::default(),
            ),
            // IntegratedPlayerList: func_152611_a(10)
            view_distance: 10,
            leaves_distance: [0; 2],
            item_rand: JavaRandom::new(fresh_seed()),
            client_hurt_resistant_time: 0,
            client_health,
            remote: None,
            players: Vec::new(),
            pointed_entity: None,
            pointed_hit: None,
            mouse_over_none: false,
            ui: Vec::new(),
            // The client player the game starts with.
            skin_requests: vec![SkinRequest::Local],
            username: String::new(),
            creative_items_tab: false,
            creative_drop_threshold: 0,
            current_window_id: 0,
            math_random: JavaRandom::new(fresh_seed()),
            chest_rand: JavaRandom::new(fresh_seed()),
            chest_lids: Default::default(),
            furnaces: Default::default(),
            furnace_rand: JavaRandom::new(fresh_seed()),
            furnace_switching: false,
            dispenser_rand: JavaRandom::new(fresh_seed()),
        }
    }

    /// `EntityPlayerSP.setPlayerSPHealth` for the health packet the server
    /// sends after a change: a loss makes the hearts flash for a second, a
    /// gain for one tick. The countdown is the client player's
    /// `EntityLivingBase.onEntityUpdate`.
    fn sync_client_health(&mut self) {
        if self.client_hurt_resistant_time > 0 {
            self.client_hurt_resistant_time -= 1;
        }
        let health = self.player.health;
        if health < self.client_health {
            self.client_hurt_resistant_time = self.entity.max_hurt_resistant_time;
        } else if health > self.client_health {
            self.client_hurt_resistant_time = self.entity.max_hurt_resistant_time / 2;
        }
        self.client_health = health;
    }

    pub fn creative(&self) -> bool {
        self.player.creative()
    }

    /// `PlayerControllerMP.getBlockReachDistance`
    pub fn reach(&self) -> f32 {
        if self.creative() { 5.0 } else { 4.5 }
    }

    // --- World changes ------------------------------------------------------

    /// `World.playSoundEffect` at the centre of a block.
    fn block_sound(&mut self, name: &str, x: i32, y: i32, z: i32, volume: f32, pitch: f32) {
        self.events.sound(
            name,
            (x as f32 + 0.5) as f64,
            (y as f32 + 0.5) as f64,
            (z as f32 + 0.5) as f64,
            volume,
            pitch,
        );
    }

    /// `RenderGlobal.playAuxSFX(2001, …)`: the break sound and fragments.
    fn play_block_break(&mut self, x: i32, y: i32, z: i32, id: u16, meta: u8) {
        if let Some(def) = block_by_id(id).filter(|_| id != 0) {
            let s = def.step_sound;
            self.block_sound(
                s.break_sound,
                x,
                y,
                z,
                (s.volume + 1.0) / 2.0,
                s.pitch * 0.8,
            );
        }
        self.effects
            .add_block_destroy_effects(&self.world, x, y, z, id, meta);
    }

    /// `Block.dropBlockAsItem_do` for each stack of a harvest, at the
    /// positions the drop rolled on `World.rand`; then its experience and
    /// the block it leaves behind at `(x, y, z)`.
    fn spawn_harvest(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        (harvest, positions): (drops::Harvest, Vec<[f64; 3]>),
    ) {
        for (d, [px, py, pz]) in harvest.drops.iter().zip(positions) {
            if let Some(item) = item_by_id(d.item) {
                let mut e = ItemEntity::new(px, py, pz, ItemStack::new(item, d.count, d.damage));
                e.delay_before_can_pickup = 10;
                self.items.push(e);
            }
        }
        // `dropXpOnBlockBreak` spawns orbs the player then collects; orbs
        // are not ported, so each one's experience is credited directly.
        self.add_experience_orbs(harvest.xp);
        if let Some((id, meta)) = harvest.replacement {
            self.set_block(x, y, z, id, meta);
        }
    }

    /// `World.scheduleBlockUpdate` for the block now at a position.
    fn schedule(&mut self, x: i32, y: i32, z: i32, delay: i64) {
        let id = self.world.block(x, y, z);
        self.schedule_block(x, y, z, id, delay);
    }

    /// `WorldServer.scheduleBlockUpdate` (`func_147454_a`): an update of the
    /// block `id` at a position `delay` ticks from now, once per position
    /// and block, if the position's chunk is loaded. (An air entry would
    /// never run, so none is made.)
    fn schedule_block(&mut self, x: i32, y: i32, z: i32, id: u16, delay: i64) {
        if id == 0 || !self.world.check_chunks_exist(x, y, z, x, y, z) {
            return;
        }
        self.ticks.add(x, y, z, id, self.total_time + delay, 0);
    }

    /// `AnvilChunkLoader.loadEntities`: a chunk's saved `TileTicks` become
    /// pending updates.
    pub fn load_chunk_ticks(&mut self, cx: i32, cz: i32) {
        let now = self.total_time;
        if let Some(c) = self.world.chunk_mut(cx, cz)
            && !c.tile_ticks.is_empty()
        {
            self.ticks.load_chunk(c, now);
        }
    }

    /// `World.setBlockMetadataWithNotify`: the metadata alone
    /// (`Chunk.setBlockMetadata`, no `onBlockAdded`), then with flag 1 the
    /// neighbours.
    fn set_metadata_flags(&mut self, x: i32, y: i32, z: i32, meta: u8, flags: u8) -> bool {
        let id = self.world.block(x, y, z);
        let render = self.marks_for_update(flags);
        let changed = self.world.set_block_marking(x, y, z, id, meta, render);
        // A client's world tells no neighbours (`!isRemote`).
        if changed && flags & 1 != 0 && !self.is_remote() {
            self.notify_neighbors(x, y, z);
        }
        changed
    }

    /// `Block.dropBlockAsItem(world, x, y, z, meta, 0)` (air drops nothing:
    /// `BlockAir.dropBlockAsItemWithChance`).
    fn drop_block(&mut self, x: i32, y: i32, z: i32, id: u16, meta: u8) {
        // Only a server's world drops items (`dropBlockAsItem_do`).
        if id == 0 || self.is_remote() {
            return;
        }
        let harvest = drops::drop_block_as_item_with_chance(
            x,
            y,
            z,
            id,
            meta,
            1.0,
            0,
            self.do_tile_drops,
            &mut self.rand,
        );
        self.spawn_harvest(x, y, z, harvest);
    }

    /// `BlockLiquid.func_149799_m`: `random.fizz` at volume 0.5, its pitch
    /// from `World.rand`. Its eight `largesmoke` puffs are spawned on the
    /// server world, whose `WorldManager.spawnParticle` drops them, so no
    /// client ever shows them.
    fn fizz(&mut self, x: i32, y: i32, z: i32) {
        let pitch = 2.6 + (self.rand.next_float() - self.rand.next_float()) * 0.8;
        self.block_sound("random.fizz", x, y, z, 0.5, pitch);
    }

    /// Whether a `setBlock` / `setBlockMetadataWithNotify` with `flags`
    /// calls `markBlockForUpdate`: flag 2, and on a client's world not
    /// flag 4 (`(flags & 2) != 0 && (!isRemote || (flags & 4) == 0)`).
    fn marks_for_update(&self, flags: u8) -> bool {
        flags & 2 != 0 && (!self.is_remote() || flags & 4 == 0)
    }

    /// `World.setBlock(x, y, z, block, meta, 3)` on the server world.
    pub fn set_block(&mut self, x: i32, y: i32, z: i32, id: u16, meta: u8) -> bool {
        self.set_block_flags(x, y, z, id, meta, 3)
    }

    /// `World.setBlock(x, y, z, block, meta, flags)` on the server world:
    /// the change, the replaced block's `breakBlock` (a chest, a furnace or
    /// a dispenser spills its stacks, a log or leaves mark the leaves
    /// around for decay), `Block.onBlockAdded` (run by
    /// `Chunk.func_150807_a` whenever the block or its metadata changed)
    /// and, with flag 1, `notifyBlocksOfNeighborChange`.
    fn set_block_flags(&mut self, x: i32, y: i32, z: i32, id: u16, meta: u8, flags: u8) -> bool {
        let remote = self.is_remote();
        let old = self.world.block(x, y, z);
        // breakBlock reads the tile entity the change removes.
        let (spilled, smelting, dispensing) = if remote {
            (Vec::new(), Vec::new(), Vec::new())
        } else {
            (
                self.chest_spill(x, y, z, id),
                self.furnace_spill(x, y, z, id),
                self.dispenser_spill(x, y, z, id),
            )
        };
        let render = self.marks_for_update(flags);
        let changed = self.world.set_block_marking(x, y, z, id, meta, render);
        // On a client's world `Chunk.func_150807_a` skips `breakBlock` and
        // `onBlockAdded`, and `setBlock` tells no neighbours.
        if changed && !remote {
            self.scatter_chest_items(x, y, z, spilled);
            self.scatter_furnace_items(x, y, z, smelting);
            self.scatter_dispenser_items(x, y, z, dispensing);
            self.mark_leaves_around(x, y, z, old);
            self.on_block_added(x, y, z, id);
            if flags & 1 != 0 {
                self.notify_neighbors(x, y, z);
            }
        }
        changed
    }

    /// `Block.onBlockAdded` for the blocks that do something there in this
    /// port: those that fall schedule their first update (`BlockFalling`,
    /// `BlockDragonEgg`), whatever is below them; lava touching water
    /// hardens, and a flowing liquid schedules its first tick
    /// (`BlockLiquid`, `BlockDynamicLiquid`); chests, furnaces, dispensers
    /// and droppers turn and get their tile entity (`BlockChest`,
    /// `BlockFurnace`, `BlockDispenser`), as an ender chest gets its own;
    /// fire lights a portal or waits for its first update (`BlockFire`).
    fn on_block_added(&mut self, x: i32, y: i32, z: i32, id: u16) {
        if let Some(rate) = place::falling_tick_rate(id) {
            self.schedule(x, y, z, rate as i64);
        }
        if id == fire::FIRE {
            self.fire_added(x, y, z);
        }
        if liquid::is_liquid(id) {
            liquid::on_block_added(self, x, y, z, id);
        }
        if chest::is_chest(id) {
            self.chest_added(x, y, z, id);
        }
        if chest::is_ender_chest(id) {
            self.ender_chest_added(x, y, z);
        }
        if furnace::is_furnace(id) {
            self.furnace_added(x, y, z);
        }
        if dispenser::is_dispenser(id) {
            self.dispenser_added(x, y, z);
        }
    }

    /// `World.notifyBlocksOfNeighborChange`: the six neighbours, west, east,
    /// down, up, north, south, each run `Block.onNeighborBlockChange`.
    ///
    /// In vanilla that is a recursion: a block that drops tells its own
    /// neighbours before the next neighbour of the first change hears of
    /// it, and the rest of its `onNeighborBlockChange` (the item a door
    /// drops after both halves went) runs after that. The frames of that
    /// recursion are kept on a stack here, so a long column of cactus or
    /// vines can't overflow the thread's.
    fn notify_neighbors(&mut self, x: i32, y: i32, z: i32) {
        if self.is_remote() {
            return;
        }
        const SIDES: [(i32, i32, i32); 6] = [
            (-1, 0, 0),
            (1, 0, 0),
            (0, -1, 0),
            (0, 1, 0),
            (0, 0, -1),
            (0, 0, 1),
        ];
        let mut stack = vec![NotifyFrame::Neighbors { x, y, z, next: 0 }];
        // Every change destroys or lowers a block, so this always ends; the
        // cap only guards against a cycle a bug might make.
        let mut budget = 1 << 16;
        while let Some(frame) = stack.last_mut() {
            match frame {
                NotifyFrame::Neighbors { next: 6, .. } => {
                    stack.pop();
                }
                NotifyFrame::Neighbors { x, y, z, next } => {
                    let (dx, dy, dz) = SIDES[*next];
                    *next += 1;
                    let (nx, ny, nz) = (*x + dx, *y + dy, *z + dz);
                    let steps = self.on_neighbor_block_change(nx, ny, nz);
                    if !steps.is_empty() {
                        stack.push(NotifyFrame::Steps(steps));
                    }
                }
                NotifyFrame::Steps(steps) => match steps.pop_front() {
                    None => {
                        stack.pop();
                    }
                    Some(step) => {
                        if let Some((x, y, z)) = self.apply_neighbor_step(step)
                            && budget > 0
                        {
                            budget -= 1;
                            stack.push(NotifyFrame::Neighbors { x, y, z, next: 0 });
                        }
                    }
                },
            }
        }
    }

    /// `Block.onNeighborBlockChange` at `(x, y, z)` on the server world, as
    /// the world changes it makes, in order.
    fn on_neighbor_block_change(&mut self, x: i32, y: i32, z: i32) -> VecDeque<NeighborStep> {
        use NeighborStep::{BreakEffect, Drop, Set};
        let id = self.world.block(x, y, z);
        // BlockFalling, BlockDragonEgg: an update in a few ticks, which
        // lets the block fall if nothing holds it by then.
        if let Some(rate) = place::falling_tick_rate(id) {
            self.schedule(x, y, z, rate as i64);
            return VecDeque::new();
        }
        // BlockLiquid: lava touching water hardens and fizzes;
        // BlockStaticLiquid then starts flowing if it is still there.
        if liquid::is_liquid(id) {
            let mut steps = VecDeque::new();
            if let Some(into) = liquid::mix_result(self, x, y, z, id) {
                if let Some(block) = into {
                    steps.push_back(Set {
                        x,
                        y,
                        z,
                        id: block,
                        meta: 0,
                        flags: 3,
                    });
                }
                steps.push_back(NeighborStep::Fizz { x, y, z });
            }
            if liquid::is_still(id) {
                steps.push_back(NeighborStep::Unsettle { x, y, z, id });
            }
            return steps;
        }
        let mut effect = place::on_neighbor_change(&self.world, x, y, z);
        // BlockMushroom.canBlockStay also asks for the light, which
        // `on_neighbor_change` takes as dim.
        if effect == NeighborEffect::None
            && block_by_id(id).is_some_and(|d| d.class == "BlockMushroom")
            && !self.mushroom_can_stay(x, y, z)
        {
            effect = NeighborEffect::Drop;
        }
        let meta = self.world.metadata(x, y, z);
        let flags = effect.update_flags(id);
        let air = |y: i32| Set {
            x,
            y,
            z,
            id: 0,
            meta: 0,
            flags,
        };
        let drop = Drop { x, y, z, id, meta };
        // BlockDoor sets its halves to air first and drops the door after.
        let door = block_by_id(id).is_some_and(|d| d.class == "BlockDoor");
        VecDeque::from(match effect {
            NeighborEffect::None | NeighborEffect::Fall => vec![],
            NeighborEffect::Drop if door => vec![air(y), drop],
            NeighborEffect::Drop => vec![drop, air(y)],
            NeighborEffect::Remove => vec![air(y)],
            NeighborEffect::Set(id, meta) => vec![Set {
                x,
                y,
                z,
                id,
                meta,
                flags,
            }],
            // World.func_147480_a(x, y, z, true)
            NeighborEffect::Destroy => vec![BreakEffect { x, y, z, id, meta }, drop, air(y)],
            NeighborEffect::DropWithAbove if door => vec![air(y), air(y + 1), drop],
            // BlockDoublePlant.func_149855_e
            NeighborEffect::DropWithAbove => vec![drop, air(y + 1), air(y)],
        })
    }

    /// One step of an `onNeighborBlockChange`. Returns the position whose
    /// neighbours hear of it next: a change made with flag 1.
    fn apply_neighbor_step(&mut self, step: NeighborStep) -> Option<(i32, i32, i32)> {
        match step {
            NeighborStep::Set {
                x,
                y,
                z,
                id,
                meta,
                flags,
            } => {
                let old = self.world.block(x, y, z);
                let render = self.marks_for_update(flags);
                let changed = self.world.set_block_marking(x, y, z, id, meta, render);
                if changed {
                    self.mark_leaves_around(x, y, z, old);
                    self.on_block_added(x, y, z, id);
                }
                (changed && flags & 1 != 0).then_some((x, y, z))
            }
            NeighborStep::Drop { x, y, z, id, meta } => {
                self.drop_block(x, y, z, id, meta);
                None
            }
            NeighborStep::BreakEffect { x, y, z, id, meta } => {
                self.play_block_break(x, y, z, id, meta);
                None
            }
            NeighborStep::Fizz { x, y, z } => {
                self.fizz(x, y, z);
                None
            }
            NeighborStep::Unsettle { x, y, z, id } => {
                if self.world.block(x, y, z) == id {
                    // Flags 2: the neighbours don't hear of it.
                    liquid::set_not_stationary(self, x, y, z, id);
                }
                None
            }
        }
    }

    // --- Experience ---------------------------------------------------------

    /// `EntityPlayer.addExperience`
    pub fn add_experience(&mut self, amount: i32) {
        let p = &mut self.player;
        p.score += amount;
        let amount = amount.min(i32::MAX - p.xp_total);
        p.xp_progress += amount as f32 / p.xp_bar_cap() as f32;
        p.xp_total += amount;
        while p.xp_progress >= 1.0 {
            p.xp_progress = (p.xp_progress - 1.0) * p.xp_bar_cap() as f32;
            p.xp_level += 1;
            p.xp_progress /= p.xp_bar_cap() as f32;
        }
    }

    /// `EntityPlayer.fishEntity != null` for the player with this id: a
    /// hook it cast is in the world (`EntityFishHook.setDead` clears it).
    /// A skin manager callback (`func_152121_a`, `setLocationOfCape`): the
    /// texture a player now draws its skin or a cape with. A player that
    /// has gone since is not called.
    pub fn set_player_texture(&mut self, found: &crate::skins::Found) {
        use crate::skins::{Owner, Slot};
        let textures = match &found.owner {
            Owner::Local => &mut self.entity.textures,
            Owner::Player { entity_id, name } => match self
                .players
                .iter_mut()
                .find(|p| p.e.entity_id == *entity_id && p.name == *name)
            {
                Some(p) => &mut p.textures,
                None => return,
            },
        };
        let location = Some(found.location.clone());
        match found.slot {
            Slot::Skin => textures.skin = location,
            Slot::Cape => textures.cape = location,
            Slot::OptifineCape => textures.of_cape = location,
        }
    }

    pub fn is_fishing(&self, player_id: i32) -> bool {
        self.projectiles.iter().any(|p| match p {
            Projectile::FishHook(h) => h.angler == player_id && !h.e.is_dead,
            _ => false,
        })
    }

    // --- PlayerControllerMP -------------------------------------------------

    fn held(&self) -> Option<&ItemStack> {
        self.player.inventory.current_item()
    }

    /// `EntityPlayer.getCurrentPlayerStrVsBlock`
    fn strength_vs_block(&self, def: &BlockDef) -> f32 {
        let held = self.held();
        let mut f = tool::inventory_strength_vs_block(held, def);
        if f > 1.0
            && let Some(stack) = held
        {
            let efficiency = tool::enchantment_level(stack, tool::ENCH_EFFICIENCY);
            if efficiency > 0 {
                let bonus = (efficiency * efficiency + 1) as f32;
                if !tool::can_harvest_block(stack.item, def) && f <= 1.0 {
                    f += bonus * 0.08;
                } else {
                    f += bonus;
                }
            }
        }
        // Aqua Affinity is enchantment 6, on the helmet.
        let aqua = self
            .player
            .inventory
            .armor
            .iter()
            .flatten()
            .any(|s| tool::enchantment_level(s, 6) > 0);
        if self
            .entity
            .e
            .is_inside_of_material(&self.world, "water", EYE_HEIGHT)
            && !aqua
        {
            f /= 5.0;
        }
        if !self.entity.e.on_ground {
            f /= 5.0;
        }
        f
    }

    /// `Block.getPlayerRelativeBlockHardness`: the damage one tick of
    /// mining does (1.0 breaks the block).
    pub fn relative_hardness(&self, def: &BlockDef) -> f32 {
        let hardness = def.hardness;
        if hardness < 0.0 {
            return 0.0;
        }
        if !tool::inventory_can_harvest_block(self.held(), def) {
            self.strength_vs_block(def) / hardness / 100.0
        } else {
            self.strength_vs_block(def) / hardness / 30.0
        }
    }

    /// `EntityPlayer.isCurrentToolAdventureModeExempt`
    fn adventure_exempt(&self, x: i32, y: i32, z: i32) -> bool {
        if self.player.abilities.may_build {
            return true;
        }
        let Some(def) = self.world.def(x, y, z) else {
            return false;
        };
        // Material.isAdventureModeExempt
        if matches!(
            def.material.name,
            "glass" | "redstoneLight" | "ice" | "field_151598_x"
        ) {
            return true;
        }
        self.held().is_some_and(|s| {
            tool::can_harvest_block(s.item, def) || tool::strength_vs_block(s.item, def) > 1.0
        })
    }

    /// `World.destroyBlockInWorldPartially`
    fn set_damage_stage(&mut self, stage: i32) {
        let (x, y, z) = self.controller.current_block;
        self.damaged_block = (0..10).contains(&stage).then_some(DamagedBlock {
            x,
            y,
            z,
            stage: stage as u8,
        });
    }

    /// `PlayerControllerMP.onPlayerDestroyBlock` with the server's
    /// `ItemInWorldManager.tryHarvestBlock`.
    fn destroy_block(&mut self, x: i32, y: i32, z: i32) -> bool {
        if self.player.game_type == GameType::Adventure && !self.adventure_exempt(x, y, z) {
            return false;
        }
        if self.creative() && self.held().is_some_and(|s| s.item.class == "ItemSword") {
            return false;
        }
        let id = self.world.block(x, y, z);
        let Some(def) = block_by_id(id).filter(|_| id != 0) else {
            return false;
        };
        let meta = self.world.metadata(x, y, z);
        self.play_block_break(x, y, z, id, meta);
        let creative = self.creative();
        if self.is_remote() {
            // The client's half: the block goes from its world and the
            // tool wears; the server breaks it for real and drops what it
            // drops.
            let changed = self.set_block(x, y, z, 0, 0);
            self.controller.current_block.1 = -1;
            if !creative {
                let wear = self
                    .held()
                    .map_or(0, |s| tool::block_destroyed_damage(s.item, def));
                if wear > 0 {
                    self.damage_held_item(wear);
                }
            }
            return changed;
        }

        // removeBlock: Block.onBlockHarvested (what it drops, with the hand
        // before it wears, and the blocks it removes), World.setBlockToAir
        // (with Block.breakBlock).
        let hand = self.harvest_context();
        let side_drops = drops::break_side_effect_drops(
            &self.world,
            x,
            y,
            z,
            id,
            meta,
            &hand,
            creative,
            self.do_tile_drops,
            &mut self.rand,
        );
        let side_changes = drops::break_side_effects(&self.world, x, y, z, id, meta, creative);
        self.spawn_harvest(x, y, z, side_drops);
        for c in side_changes {
            self.set_block(c.x, c.y, c.z, c.id, c.meta);
        }
        let changed = self.set_block(x, y, z, 0, 0);
        self.controller.current_block.1 = -1;

        if !creative {
            // EntityPlayer.canHarvestBlock, before the tool wears.
            let can_harvest = tool::inventory_can_harvest_block(self.held(), def);
            // ItemStack.func_150999_a → Item.onBlockDestroyed
            let wear = self
                .held()
                .map_or(0, |s| tool::block_destroyed_damage(s.item, def));
            if wear > 0 {
                self.damage_held_item(wear);
            }
            if changed && can_harvest {
                // Block.harvestBlock, with the enchantments of what the
                // hand holds now.
                let ctx = self.harvest_context();
                let exhaustion = drops::harvest_exhaustion(id, meta, &ctx);
                if exhaustion > 0.0 {
                    self.entity.add_exhaustion(&mut self.player, exhaustion);
                }
                let harvest = drops::harvest_block_in_world(
                    &self.world,
                    x,
                    y,
                    z,
                    id,
                    meta,
                    &ctx,
                    false,
                    self.do_tile_drops,
                    &mut self.rand,
                );
                self.spawn_harvest(x, y, z, harvest);
            }
        }
        changed
    }

    /// `ItemStack.damageItem(amount, player)` for the held stack, outside
    /// creative mode: it wears, and when it breaks the stack loses an item
    /// (`renderBrokenItemStack`'s sound) and an emptied slot is cleared
    /// (`destroyCurrentEquippedItem`).
    fn damage_held_item(&mut self, amount: i32) {
        let slot = self.player.inventory.current;
        let Some(stack) = self.player.inventory.main[slot].as_mut() else {
            return;
        };
        if !tool::damage_item(stack, amount, &mut self.entity.e.rand) {
            return;
        }
        stack.size = (stack.size - 1).max(0);
        if stack.size == 0 {
            self.player.inventory.main[slot] = None;
        }
        // renderBrokenItemStack
        let pitch = 0.8 + self.rand.next_float() * 0.4;
        let e = &self.entity.e;
        self.events.sound(
            "random.break",
            e.pos_x,
            e.pos_y - e.y_offset as f64,
            e.pos_z,
            0.8,
            pitch,
        );
    }

    /// The held item as `Block.harvestBlock` and `onBlockHarvested` see it
    /// (`EnchantmentHelper.getSilkTouchModifier`, `getFortuneModifier`).
    fn harvest_context(&self) -> drops::HarvestContext {
        let held = self.held();
        drops::HarvestContext {
            held_item: held.map(|s| s.item.id),
            silk_touch: held.is_some_and(|s| tool::enchantment_level(s, tool::ENCH_SILK_TOUCH) > 0),
            fortune: held.map_or(0, |s| tool::enchantment_level(s, tool::ENCH_FORTUNE)),
        }
    }

    /// `sameToolAndBlock`
    fn same_tool_and_block(&self, x: i32, y: i32, z: i32) -> bool {
        let same_item = match (self.controller.current_item.as_ref(), self.held()) {
            (None, None) => true,
            (Some(a), Some(b)) => {
                a.item.id == b.item.id
                    && a.tags_equal(b)
                    && (b.item.is_damageable() || a.damage == b.damage)
            }
            _ => false,
        };
        (x, y, z) == self.controller.current_block && same_item
    }

    /// `PlayerControllerMP.clickBlock`
    fn click_block(&mut self, x: i32, y: i32, z: i32, side: u8) {
        if self.player.game_type == GameType::Adventure && !self.adventure_exempt(x, y, z) {
            return;
        }
        if self.creative() {
            self.send_digging(0, x, y, z, side);
            // clickBlockCreative
            if !self.extinguish_fire(x, y, z, side) {
                self.destroy_block(x, y, z);
            }
            self.controller.block_hit_delay = 5;
        } else if !self.controller.is_hitting_block || !self.same_tool_and_block(x, y, z) {
            if self.controller.is_hitting_block {
                let (cx, cy, cz) = self.controller.current_block;
                self.send_digging(1, cx, cy, cz, side);
            }
            self.send_digging(0, x, y, z, side);
            if !self.is_remote() {
                // The START_DIGGING packet: the server's
                // ItemInWorldManager.onBlockClicked puts out the fire on the
                // face first.
                self.extinguish_fire(x, y, z, side);
            }
            // Block.onBlockClicked, on the client's world only while no
            // damage is left from another block (`curBlockDamageMP == 0`)
            // and on the server's always. Of the blocks that react (note
            // blocks and the dragon egg too) redstone ore is ported.
            if is_redstone_ore(self.world.block(x, y, z)) {
                let client = self.controller.cur_block_damage == 0.0;
                self.touch_redstone_ore(x, y, z, client);
            }
            let def = self.world.def(x, y, z);
            if def.is_some_and(|d| self.relative_hardness(d) >= 1.0) {
                self.destroy_block(x, y, z);
            } else {
                self.controller.is_hitting_block = true;
                self.controller.current_block = (x, y, z);
                self.controller.current_item = self.held().cloned();
                self.controller.cur_block_damage = 0.0;
                self.controller.step_sound_tick_counter = 0.0;
                self.set_damage_stage(-1);
            }
        }
    }

    /// `World.extinguishFire`: hitting a face of a block puts out the fire
    /// beside it (`playAuxSFX(1004)`: `random.fizz`).
    fn extinguish_fire(&mut self, x: i32, y: i32, z: i32, side: u8) -> bool {
        let (dx, dy, dz) = match side {
            0 => (0, -1, 0),
            1 => (0, 1, 0),
            2 => (0, 0, -1),
            3 => (0, 0, 1),
            4 => (-1, 0, 0),
            5 => (1, 0, 0),
            _ => (0, 0, 0),
        };
        let (x, y, z) = (x + dx, y + dy, z + dz);
        if !self
            .world
            .def(x, y, z)
            .is_some_and(|d| d.class == "BlockFire")
        {
            return false;
        }
        let pitch = 2.6 + (self.rand.next_float() - self.rand.next_float()) * 0.8;
        self.block_sound("random.fizz", x, y, z, 0.5, pitch);
        self.set_block(x, y, z, 0, 0);
        true
    }

    /// `C07PacketPlayerDigging` (status 0 start, 1 abort, 2 finish); nothing
    /// in a single-player game.
    fn send_digging(&self, status: u8, x: i32, y: i32, z: i32, face: u8) {
        self.send(mc_protocol::play::ClientPacket::PlayerDigging {
            status,
            x,
            y,
            z,
            face,
        });
    }

    /// `resetBlockRemoving`
    fn reset_block_removing(&mut self) {
        if self.controller.is_hitting_block {
            let (x, y, z) = self.controller.current_block;
            self.send_digging(1, x, y, z, 255);
        }
        self.controller.is_hitting_block = false;
        self.controller.cur_block_damage = 0.0;
        self.damaged_block = None;
    }

    /// `onPlayerDamageBlock`
    fn damage_block(&mut self, x: i32, y: i32, z: i32, side: u8) {
        self.sync_current_play_item();
        if self.controller.block_hit_delay > 0 {
            self.controller.block_hit_delay -= 1;
        } else if self.creative() {
            self.controller.block_hit_delay = 5;
            self.send_digging(0, x, y, z, side);
            if !self.extinguish_fire(x, y, z, side) {
                self.destroy_block(x, y, z);
            }
        } else if self.same_tool_and_block(x, y, z) {
            let Some(def) = self.world.def(x, y, z) else {
                self.controller.is_hitting_block = false;
                return;
            };
            self.controller.cur_block_damage += self.relative_hardness(def);
            if self.controller.step_sound_tick_counter % 4.0 == 0.0 {
                let s = def.step_sound;
                self.block_sound(s.step, x, y, z, (s.volume + 1.0) / 8.0, s.pitch * 0.5);
            }
            self.controller.step_sound_tick_counter += 1.0;
            if self.controller.cur_block_damage >= 1.0 {
                self.controller.is_hitting_block = false;
                self.send_digging(2, x, y, z, side);
                self.destroy_block(x, y, z);
                self.controller.cur_block_damage = 0.0;
                self.controller.step_sound_tick_counter = 0.0;
                self.controller.block_hit_delay = 5;
            }
            let stage = (self.controller.cur_block_damage * 10.0) as i32 - 1;
            self.set_damage_stage(stage);
        } else {
            self.click_block(x, y, z, side);
        }
    }

    // --- Minecraft click handling ------------------------------------------

    /// `Minecraft.func_147115_a`: the attack key held on a block.
    fn send_click_block_to_controller(&mut self, held: bool) {
        if !held {
            self.left_click_counter = 0;
        }
        if self.left_click_counter > 0 {
            return;
        }
        match self.mouse_over.filter(|_| held) {
            Some(hit) => {
                if self.world.block(hit.x, hit.y, hit.z) != 0 {
                    self.damage_block(hit.x, hit.y, hit.z, hit.side);
                    if self.adventure_exempt(hit.x, hit.y, hit.z) {
                        self.effects.add_block_hit_effects(
                            &self.world,
                            hit.x,
                            hit.y,
                            hit.z,
                            hit.side,
                        );
                        self.swing_item();
                    }
                }
            }
            None => self.reset_block_removing(),
        }
    }

    /// `Minecraft.func_147116_af`: the attack key was pressed.
    fn click_mouse(&mut self) {
        if self.left_click_counter > 0 {
            return;
        }
        self.swing_item();
        if let Some(id) = self.pointed_entity {
            self.attack_entity(id);
            return;
        }
        match self.mouse_over {
            // objectMouseOver == null: nothing was traced at all. A miss
            // (the ray ended in the air) does nothing.
            None => {
                if self.mouse_over_none && !self.creative() {
                    self.left_click_counter = crate::cb::mods::hit_fix::cooldown(10);
                }
            }
            Some(hit) => {
                if self.world.block(hit.x, hit.y, hit.z) == 0 {
                    if !self.creative() {
                        self.left_click_counter = crate::cb::mods::hit_fix::cooldown(10);
                    }
                } else {
                    self.click_block(hit.x, hit.y, hit.z, hit.side);
                }
            }
        }
    }

    /// `Minecraft.func_147121_ag`: the use key was pressed.
    fn right_click_mouse(&mut self) {
        self.right_click_delay_timer = 4;
        let mut use_item = true;
        let slot = self.player.inventory.current;
        if let Some(id) = self.pointed_entity {
            if self.interact_with_entity(id) {
                use_item = false;
            }
        } else if let Some(hit) = self.mouse_over
            && self.world.block(hit.x, hit.y, hit.z) != 0
        {
            let before = self.held().map_or(0, |s| s.size);
            let click = self.player_right_click(hit);
            if click.used {
                use_item = false;
                self.swing_item();
            }
            let Some(stack) = self.player.inventory.main[slot].as_ref() else {
                return;
            };
            if stack.size <= 0 {
                self.player.inventory.main[slot] = None;
            } else if (click.client_used_items && stack.size != before) || self.creative() {
                self.held.reset();
            }
        }
        if use_item && self.held().is_some() && self.send_use_item() {
            self.held.reset();
        }
    }

    /// `PlayerControllerMP.onPlayerRightClick` with the server's
    /// `ItemInWorldManager.activateBlockOrUseItem`.
    ///
    /// Vanilla runs `Item.onItemUse` twice: on the client's world, where
    /// its return value swings the arm (beds, signs, hoes and fire charges
    /// answer `true` there and leave the blocks to the server), and on the
    /// server's, whose blocks, sounds and use of the stack are what the
    /// world gets. Both see the world as it is before the click.
    fn player_right_click(&mut self, hit: BlockHit) -> RightClick {
        self.sync_current_play_item();
        let nothing = RightClick {
            used: false,
            client_used_items: false,
        };
        let used = RightClick {
            used: true,
            ..nothing
        };
        let h = [
            hit.pos.x as f32 - hit.x as f32,
            hit.pos.y as f32 - hit.y as f32,
            hit.pos.z as f32 - hit.z as f32,
        ];
        let sneak_with_item = self.entity.is_sneaking() && self.held().is_some();
        let activated = !sneak_with_item && self.activate_block(hit.x, hit.y, hit.z);
        let remote = self.is_remote();
        if activated && !remote {
            return used;
        }
        let held = self.held().map(|s| (s.item.id, s.damage));
        let creative = self.creative();
        let e = &self.entity.e;
        let placer = Placer {
            x: e.pos_x,
            y: e.pos_y,
            z: e.pos_z,
            yaw: e.rotation_yaw,
            pitch: e.rotation_pitch,
            y_offset: e.y_offset,
            creative,
        };
        let player_bb = e.bounding_box;
        // World.checkNoEntityCollision(box, entity): living entities and
        // falling blocks (`preventEntitySpawning`) are in the way, items
        // are not; `ignore_placer` leaves the player out.
        let blockers: Vec<AxisAlignedBB> = self
            .falling
            .iter()
            .filter(|f| !f.e.is_dead)
            .map(|f| f.e.bounding_box)
            .chain(
                self.players
                    .iter()
                    .filter(|p| !p.e.is_dead)
                    .map(|p| p.e.bounding_box),
            )
            .collect();
        let no_collision = |bb: &AxisAlignedBB, ignore_placer: bool| {
            (ignore_placer || !player_bb.intersects_with(bb))
                && !blockers.iter().any(|f| f.intersects_with(bb))
        };
        let world = &self.world;
        let light = |x: i32, y: i32, z: i32| world.full_block_light_value(x, y, z);
        // ItemBlock.func_150936_a: an ItemBlock that can't go there sends
        // no packet and doesn't swing.
        let fits = held.and_then(|(item_id, damage)| {
            place::can_place_item_block_on_side(
                world,
                item_id,
                damage,
                hit.x,
                hit.y,
                hit.z,
                hit.side,
                &|bb| no_collision(bb, false),
                &light,
            )
        });
        if remote {
            if !activated && fits == Some(false) {
                return nothing;
            }
            // C08PacketPlayerBlockPlacement with the stack as it is before
            // the client's onItemUse.
            self.send(mc_protocol::play::ClientPacket::PlayerBlockPlacement {
                x: hit.x,
                y: hit.y,
                z: hit.z,
                direction: hit.side,
                item: self.held().map(stack_to_slot),
                hit_x: h[0],
                hit_y: h[1],
                hit_z: h[2],
            });
            if activated {
                return used;
            }
        }
        let Some((item_id, damage)) = held else {
            return nothing;
        };
        // EntityPlayer.canPlayerEdit, which every onItemUse asks.
        if fits == Some(false) || !self.player.abilities.may_build {
            return nothing;
        }
        let use_on = |is_client: bool| {
            place::on_item_use(
                world,
                is_client,
                item_id,
                damage,
                hit.x,
                hit.y,
                hit.z,
                hit.side,
                h,
                &placer,
                &no_collision,
                &light,
            )
        };
        let client = use_on(true);
        if remote {
            // Only the client's onItemUse runs here; the server's answer
            // comes back as block changes and slot packets.
            self.apply_item_use(&client, creative);
            return RightClick {
                used: client.result,
                client_used_items: client.consumed != 0,
            };
        }
        let server = use_on(false);
        self.apply_item_use(&server, creative);
        RightClick {
            used: client.result,
            client_used_items: client.consumed != 0,
        }
    }

    /// What the server's `Item.onItemUse` did, applied to the world: the
    /// blocks with their `World.setBlock` flags, the neighbour
    /// notifications made after them, the sound, and what the stack lost
    /// (in creative mode `activateBlockOrUseItem` puts the stack back as it
    /// was).
    fn apply_item_use(&mut self, u: &ItemUse, creative: bool) {
        let remote = self.is_remote();
        // BlockChest.onBlockPlacedBy: a stack with a display name names the
        // chest.
        let name = self
            .held()
            .and_then(ItemStack::display_name_tag)
            .map(str::to_owned);
        for (i, (c, &flags)) in u.changes.iter().zip(&u.flags).enumerate() {
            match u.placed_meta {
                // ItemBlock.placeBlockAt on the server's world: setBlock with
                // the item's metadata (onBlockAdded runs), then what
                // onBlockPlacedBy / onPostBlockPlaced set — unless
                // onBlockAdded did away with the block, which skips them
                // and everything they do.
                Some(placed) if i == 0 && !remote => {
                    self.set_block_flags(c.x, c.y, c.z, c.id, placed, flags);
                    if self.world.block(c.x, c.y, c.z) != c.id {
                        break;
                    }
                    self.set_metadata_flags(c.x, c.y, c.z, c.meta, 3);
                }
                // A block already there is turned
                // (setBlockMetadataWithNotify), not set again.
                _ if i > 0 && self.world.block(c.x, c.y, c.z) == c.id => {
                    self.set_metadata_flags(c.x, c.y, c.z, c.meta, flags);
                }
                _ => {
                    self.set_block_flags(c.x, c.y, c.z, c.id, c.meta, flags);
                }
            }
        }
        if let (Some(name), Some(c)) = (name, u.changes.first()) {
            if !remote && chest::is_chest(c.id) && self.world.block(c.x, c.y, c.z) == c.id {
                self.name_chest(c.x, c.y, c.z, &name);
            }
            // BlockFurnace.onBlockPlacedBy names the furnace the same way,
            // BlockDispenser's a dispenser or a dropper.
            if !remote && furnace::is_furnace(c.id) && self.world.block(c.x, c.y, c.z) == c.id {
                self.name_furnace(c.x, c.y, c.z, &name);
            }
            if !remote && dispenser::is_dispenser(c.id) && self.world.block(c.x, c.y, c.z) == c.id {
                self.name_dispenser(c.x, c.y, c.z, &name);
            }
        }
        for &(x, y, z) in &u.notify {
            self.notify_neighbors(x, y, z);
        }
        if let Some((x, y, z)) = u.bone_meal {
            // ItemDye.func_150919_a's growth, then World.playAuxSFX(2005, …),
            // which the server sends to the players near, this one included.
            self.fertilize(x, y, z);
            self.play_aux_sfx(2005, x, y, z, 0);
        }
        if remote {
            // playSoundEffect is silent on a client's world (the server
            // sends the sound); the fire's pitch still rolls itemRand.
            if u.sound
                .is_some_and(|s| matches!(s.kind, UseSoundKind::FireIgnite))
            {
                let _ = self.item_rand.next_float();
            }
        } else if let Some(sound) = u.sound {
            let (x, y, z) = sound.position();
            match sound.kind {
                UseSoundKind::Place(block) | UseSoundKind::Step(block) => {
                    if let Some(def) = block_by_id(block) {
                        let s = def.step_sound;
                        let name = match sound.kind {
                            UseSoundKind::Place(_) => s.place_sound,
                            _ => s.step,
                        };
                        self.events
                            .sound(name, x, y, z, (s.volume + 1.0) / 2.0, s.pitch * 0.8);
                    }
                }
                UseSoundKind::FireIgnite => {
                    let pitch = self.item_rand.next_float() * 0.4 + 0.8;
                    self.events.sound("fire.ignite", x, y, z, 1.0, pitch);
                }
            }
        }
        if creative {
            return;
        }
        let slot = self.player.inventory.current;
        if let Some(stack) = self.player.inventory.main[slot].as_mut() {
            stack.size -= u.consumed;
        }
        if u.item_damage > 0 {
            self.damage_held_item(u.item_damage);
        }
    }

    /// `Block.onBlockActivated` for the blocks whose use does not need a
    /// screen: doors, trapdoors, fence gates, levers and cake. Blocks that
    /// open a container or drive redstone report the click as handled (so
    /// nothing is placed against them) without the unported effect.
    fn activate_block(&mut self, x: i32, y: i32, z: i32) -> bool {
        let Some(def) = self.world.def(x, y, z) else {
            return false;
        };
        let meta = self.world.metadata(x, y, z);
        match def.class {
            "BlockDoor" => {
                if def.material.name == "iron" {
                    return true;
                }
                // func_150012_g: the combined metadata of both halves.
                let top = meta & 8 != 0;
                let lower = if top {
                    self.world.metadata(x, y - 1, z)
                } else {
                    meta
                };
                let new = (lower & 7) ^ 4;
                let ly = if top { y - 1 } else { y };
                self.world.set_metadata(x, ly, z, new);
                self.door_sound(x, y, z);
                true
            }
            "BlockTrapDoor" => {
                if def.material.name == "iron" {
                    return true;
                }
                self.world.set_metadata(x, y, z, meta ^ 4);
                self.door_sound(x, y, z);
                true
            }
            "BlockFenceGate" => {
                let mut m = meta;
                if m & 4 != 0 {
                    m &= !4;
                } else {
                    let yaw = self.entity.e.rotation_yaw;
                    let facing =
                        (MathHelper::floor_double((yaw * 4.0 / 360.0) as f64 + 0.5) & 3) as u8 % 4;
                    if m & 3 == (facing + 2) % 4 {
                        m = facing;
                    }
                    m |= 4;
                }
                self.world.set_metadata(x, y, z, m);
                self.door_sound(x, y, z);
                true
            }
            // A client's world leaves the lever to the server.
            "BlockLever" if self.is_remote() => true,
            "BlockLever" => {
                let flipped = 8 - (meta & 8);
                self.world.set_metadata(x, y, z, (meta & 7) + flipped);
                let pitch = if flipped > 0 { 0.6 } else { 0.5 };
                self.events.sound(
                    "random.click",
                    x as f64 + 0.5,
                    y as f64 + 0.5,
                    z as f64 + 0.5,
                    0.3,
                    pitch,
                );
                true
            }
            "BlockCake" => {
                // func_150036_b
                if self.player.food.level < 20 && !self.player.abilities.invulnerable {
                    self.add_food(2, 0.1);
                    if meta + 1 >= 6 {
                        self.set_block(x, y, z, 0, 0);
                    } else {
                        self.world.set_metadata(x, y, z, meta + 1);
                    }
                }
                true
            }
            // The client's world only answers true; the server opens it.
            "BlockWorkbench" => {
                if !self.is_remote() {
                    self.display_gui_workbench(x, y, z);
                }
                true
            }
            "BlockChest" => {
                if !self.is_remote()
                    && let Some(chests) = self.chest_inventory(x, y, z)
                {
                    self.display_gui_chest(chests);
                }
                true
            }
            "BlockFurnace" => {
                if !self.is_remote() {
                    self.display_gui_furnace(x, y, z);
                }
                true
            }
            "BlockDispenser" | "BlockDropper" => {
                if !self.is_remote() {
                    self.display_gui_dispenser(x, y, z);
                }
                true
            }
            "BlockEnderChest" => {
                if !self.is_remote() {
                    self.activate_ender_chest(x, y, z);
                }
                true
            }
            "BlockHopper"
            | "BlockAnvil"
            | "BlockEnchantmentTable"
            | "BlockBrewingStand"
            | "BlockBeacon"
            | "BlockBed"
            | "BlockNote"
            | "BlockCommandBlock" => true,
            "BlockRedstoneRepeater" => {
                // The next delay, on both worlds.
                let delay = (((meta & 12) >> 2) + 1) << 2 & 12;
                self.set_metadata_flags(x, y, z, delay | meta & 3, 3);
                true
            }
            "BlockRedstoneComparator" => {
                // The mode flips (subtract ↔ compare). The output the new
                // mode gives (func_149972_c) needs redstone power, which
                // is not ported.
                let powered = self.world.block(x, y, z) == 150 || meta & 8 != 0;
                let subtract = meta & 4 == 0;
                let mut new = meta & 3;
                if subtract {
                    new |= 4;
                }
                if powered {
                    new |= 8;
                }
                if !self.is_remote() {
                    let pitch = if subtract { 0.55 } else { 0.5 };
                    self.events.sound(
                        "random.click",
                        x as f64 + 0.5,
                        y as f64 + 0.5,
                        z as f64 + 0.5,
                        0.3,
                        pitch,
                    );
                }
                self.set_metadata_flags(x, y, z, new, 2);
                true
            }
            "BlockButtonStone" | "BlockButtonWood" => {
                // BlockButton.onBlockActivated presses the button on the
                // client's world too; the server lets it go again. (The
                // single-player world has no button updates yet.)
                if self.is_remote() && meta & 8 == 0 {
                    self.set_metadata_flags(x, y, z, meta | 8, 3);
                }
                true
            }
            // Lit up, and the click goes on to the item (`super` answers
            // false).
            "BlockRedstoneOre" => {
                self.touch_redstone_ore(x, y, z, true);
                false
            }
            _ => false,
        }
    }

    /// `BlockRedstoneOre.func_150185_e`, when the ore is hit, walked on or
    /// used: it sparkles (`func_150186_m`, seen only from the client's world,
    /// with its `rand`) and lights up. Without `client` only the server's
    /// world runs it, which a server's client doesn't see.
    fn touch_redstone_ore(&mut self, x: i32, y: i32, z: i32, client: bool) {
        if client {
            self.redstone_ore_sparkle(x, y, z);
        } else if self.is_remote() {
            return;
        }
        if self.world.block(x, y, z) == REDSTONE_ORE {
            self.set_block(x, y, z, LIT_REDSTONE_ORE, 0);
        }
    }

    /// `Block.onEntityWalking` for the blocks the player stepped on this
    /// tick (only redstone ore does anything).
    fn walk_on_blocks(&mut self) {
        for (x, y, z, block) in std::mem::take(&mut self.entity.walked_on) {
            if is_redstone_ore(block) {
                self.touch_redstone_ore(x, y, z, true);
            }
        }
    }

    /// `playAuxSFX(1003, …)`: a door opening or closing.
    fn door_sound(&mut self, x: i32, y: i32, z: i32) {
        let name = if self.math_random.next_double() < 0.5 {
            "random.door_open"
        } else {
            "random.door_close"
        };
        let pitch = self.rand.next_float() * 0.1 + 0.9;
        self.events.sound(
            name,
            x as f64 + 0.5,
            y as f64 + 0.5,
            z as f64 + 0.5,
            1.0,
            pitch,
        );
    }

    /// `FoodStats.addStats`
    fn add_food(&mut self, heal: i32, saturation: f32) {
        let f = &mut self.player.food;
        f.level = (heal + f.level).min(20);
        f.saturation = (f.saturation + heal as f32 * saturation * 2.0).min(f.level as f32);
    }

    /// `PlayerControllerMP.sendUseItem` → `Item.onItemRightClick`: start
    /// eating, drinking, blocking or drawing a bow, put on armour, throw
    /// something, or use a bucket, lily pad or glass bottle on what the
    /// item's own trace finds. Returns whether the held stack changed.
    fn send_use_item(&mut self) -> bool {
        self.sync_current_play_item();
        let slot = self.player.inventory.current;
        let Some(stack) = self.player.inventory.main[slot].as_ref() else {
            return false;
        };
        let remote = self.is_remote();
        if remote {
            self.send(mc_protocol::play::ClientPacket::PlayerBlockPlacement {
                x: -1,
                y: -1,
                z: -1,
                direction: 255,
                item: Some(stack_to_slot(stack)),
                hit_x: 0.0,
                hit_y: 0.0,
                hit_z: 0.0,
            });
        }
        if matches!(
            stack.item.class,
            "ItemBucket" | "ItemLilyPad" | "ItemGlassBottle"
        ) {
            return if remote {
                self.client_use_item(slot)
            } else {
                self.try_use_item(slot)
            };
        }
        if let Some(changed) = self.equip_armor(slot) {
            return changed;
        }
        if remote {
            // The client takes the thrown item; the server throws it.
            if let Some(changed) = self.client_throw_item(slot) {
                return changed;
            }
        }
        let Some(stack) = self.player.inventory.main[slot].as_ref() else {
            return false;
        };
        let splash = stack.item.class == "ItemPotion" && stack.damage & 16384 != 0;
        let start = match tool::use_action(stack.item) {
            UseAction::Eat => tool::food_for_stack(stack).is_some_and(|f| {
                (f.always_edible || self.player.food.level < 20)
                    && !self.player.abilities.invulnerable
            }),
            // A splash potion is thrown, not drunk (single-player worlds
            // don't throw it yet: no projectiles are ported).
            UseAction::Drink => !splash,
            UseAction::Block => true,
            // ItemBow.onItemRightClick: drawn with an arrow to shoot, or in
            // creative mode. A single-player world has no arrows to shoot
            // yet, so its bows are not drawn.
            UseAction::Bow => remote && self.can_draw_bow(),
            UseAction::None => false,
        };
        if start && self.entity.item_in_use_slot != Some(slot) {
            self.entity.item_in_use_slot = Some(slot);
            self.entity.item_in_use_count = tool::max_use_duration(stack.item);
        }
        false
    }

    /// `ItemArmor.onItemRightClick`: a piece of armour goes on when its
    /// slot is empty, and the stack in the hand is spent. `None` for an
    /// item that is not armour.
    fn equip_armor(&mut self, slot: usize) -> Option<bool> {
        let stack = self.player.inventory.main[slot].as_ref()?;
        let (armor_type, _) = stack.item.armor?;
        // EntityLiving.getArmorPosition(stack) - 1
        let at = 3usize.checked_sub(armor_type as usize)?;
        if self.player.inventory.armor[at].is_some() {
            return Some(false);
        }
        // setCurrentItemOrArmor(position, stack.copy()); stackSize = 0
        let mut worn = stack.clone();
        worn.animations_to_go = 0;
        self.player.inventory.armor[at] = Some(worn);
        self.player.inventory.main[slot] = None;
        Some(true)
    }

    /// `sendUseItem` for a bucket, lily pad or glass bottle against a
    /// server: only the client's `onItemRightClick` runs, on its own world.
    fn client_use_item(&mut self, slot: usize) -> bool {
        let Some(before) = self.player.inventory.main[slot].as_ref().map(|s| s.size) else {
            return false;
        };
        match self.on_item_right_click(slot) {
            Some(new) => {
                self.player.inventory.main[slot] = (new.size != 0).then_some(new);
                true
            }
            None => {
                let size = self.player.inventory.main[slot]
                    .as_ref()
                    .map_or(0, |s| s.size);
                if size == before {
                    return false;
                }
                if size == 0 {
                    self.player.inventory.main[slot] = None;
                }
                true
            }
        }
    }

    /// `ItemInWorldManager.tryUseItem` for the items whose
    /// `onItemRightClick` changes the world.
    ///
    /// Vanilla runs `onItemRightClick` twice, on the client's stack and
    /// world (`sendUseItem`, whose answer restarts the equip animation) and
    /// on the server's, whose result the slot keeps; there a creative
    /// player's stack gets its size back. Both runs start from the same
    /// world, so one serves for both: the client's answer is whether the
    /// stack changed before that restoration.
    fn try_use_item(&mut self, slot: usize) -> bool {
        let Some(before) = self.player.inventory.main[slot].clone() else {
            return false;
        };
        let replaced = self.on_item_right_click(slot);
        let same = replaced.is_none();
        let Some(mut after) = replaced.or_else(|| self.player.inventory.main[slot].clone()) else {
            return false;
        };
        let client_changed = !same || after.size != before.size;
        if same
            && after.size == before.size
            && tool::max_use_duration(after.item) <= 0
            && after.damage == before.damage
        {
            return false;
        }
        if self.creative() {
            after.size = before.size;
            if after.item.is_damageable() {
                after.damage = before.damage;
            }
        }
        self.player.inventory.main[slot] = (after.size != 0).then_some(after);
        client_changed
    }

    /// `Item.getMovingObjectPositionFromPlayer`: five blocks along the look
    /// from the eyes, which the server puts 1.62 above the feet. A trace
    /// for liquids stops on their sources; the others pass through blocks
    /// without a collision box.
    fn item_ray_trace(&self, liquids: bool) -> Option<BlockHit> {
        let start = self.item_trace_start();
        let look = self.entity.look(1.0);
        let end = start.add_vector(look.x * 5.0, look.y * 5.0, look.z * 5.0);
        shape::ray_trace_blocks(&self.world, start, end, liquids, !liquids, false)
    }

    /// `onItemRightClick` of `ItemBucket`, `ItemLilyPad` and
    /// `ItemGlassBottle` for the stack in `slot`. Returns the new stack the
    /// item hands back, or `None` when it hands back the stack it was given
    /// (which it may have shrunk in place).
    fn on_item_right_click(&mut self, slot: usize) -> Option<ItemStack> {
        const WATERLILY: u16 = 111;
        let item = self.player.inventory.main[slot].as_ref()?.item;
        // ItemBucket.isFull: what a full bucket pours.
        let contents = match item.name {
            "water_bucket" => Some(liquid::FLOWING_WATER),
            "lava_bucket" => Some(liquid::FLOWING_LAVA),
            _ => None,
        };
        let hit = self.item_ray_trace(contents.is_none())?;
        // World.canMineBlock (only a dedicated server guards its spawn) and
        // EntityPlayer.canPlayerEdit, as none of these items edits blocks
        // by itself.
        if !self.player.abilities.may_build {
            return None;
        }
        let (x, y, z) = (hit.x, hit.y, hit.z);
        let material = self.world.def(x, y, z).map_or("air", |d| d.material.name);
        let meta = self.world.metadata(x, y, z);
        let creative = self.creative();
        match (item.class, contents) {
            ("ItemBucket", None) => {
                let filled = match material {
                    "water" if meta == 0 => "water_bucket",
                    "lava" if meta == 0 => "lava_bucket",
                    _ => return None,
                };
                self.set_block(x, y, z, 0, 0);
                // func_150910_a: a creative player keeps the empty bucket.
                if creative {
                    return None;
                }
                self.fill_container(slot, filled)
            }
            ("ItemBucket", Some(liquid_id)) => {
                let (dx, dy, dz) = match hit.side {
                    0 => (0, -1, 0),
                    1 => (0, 1, 0),
                    2 => (0, 0, -1),
                    3 => (0, 0, 1),
                    4 => (-1, 0, 0),
                    _ => (1, 0, 0),
                };
                if self.try_place_contained_liquid(x + dx, y + dy, z + dz, liquid_id) && !creative {
                    return mc_item::item_by_name("bucket").map(|b| ItemStack::new(b, 1, 0));
                }
                None
            }
            ("ItemLilyPad", _) => {
                if material == "water" && meta == 0 && self.world.block(x, y + 1, z) == 0 {
                    self.set_block(x, y + 1, z, WATERLILY, 0);
                    if !creative && let Some(s) = self.player.inventory.main[slot].as_mut() {
                        s.size -= 1;
                    }
                }
                None
            }
            ("ItemGlassBottle", _) if material == "water" => self.fill_container(slot, "potion"),
            _ => None,
        }
    }

    /// The end of `ItemBucket.func_150910_a` and of
    /// `ItemGlassBottle.onItemRightClick`: one item of the stack becomes the
    /// filled one, which takes the stack's place if it was the last, or
    /// else goes into the inventory, or is thrown out when that is full.
    fn fill_container(&mut self, slot: usize, filled: &str) -> Option<ItemStack> {
        let filled = mc_item::item_by_name(filled)?;
        let stack = self.player.inventory.main[slot].as_mut()?;
        stack.size -= 1;
        if stack.size <= 0 {
            return Some(ItemStack::new(filled, 1, 0));
        }
        let creative = self.creative();
        let mut new = ItemStack::new(filled, 1, 0);
        if !self.player.inventory.add_item_stack(&mut new, creative) {
            // dropPlayerItemWithRandomChoice(stack, false)
            self.throw_item(ItemStack::new(filled, 1, 0));
        }
        None
    }

    /// `ItemBucket.tryPlaceContainedLiquid`: the liquid goes into air or
    /// any block that is not solid, breaking it first (with its drops)
    /// unless it is a liquid. Water poured in the Nether boils away
    /// instead (a single-player world has no Nether yet).
    fn try_place_contained_liquid(&mut self, x: i32, y: i32, z: i32, liquid_id: u16) -> bool {
        let id = self.world.block(x, y, z);
        let material = block_by_id(id).map(|d| d.material);
        let not_solid = material.is_none_or(|m| !m.solid);
        if id != 0 && !not_solid {
            return false;
        }
        if self.is_hell() && liquid_id == liquid::FLOWING_WATER {
            // playSoundEffect("random.fizz", ...) is silent on a client's
            // world; its pitch still rolls World.rand.
            let _ = self.rand.next_float();
            let _ = self.rand.next_float();
            self.boil_water(x, y, z);
            return true;
        }
        // Only a server's world breaks what was there.
        if !self.is_remote() && id != 0 && not_solid && !material.is_some_and(|m| m.liquid) {
            // World.func_147480_a(x, y, z, true)
            let meta = self.world.metadata(x, y, z);
            self.play_block_break(x, y, z, id, meta);
            self.drop_block(x, y, z, id, meta);
            self.set_block(x, y, z, 0, 0);
        }
        self.set_block(x, y, z, liquid_id, 0);
        true
    }

    /// `EntityPlayer.updateItemUse(stack, count)`: the sounds of eating and
    /// drinking, and `count` crumbs of food.
    fn update_item_use(&mut self, stack: &ItemStack, count: i32) {
        let e = &self.entity.e;
        let (x, y, z) = (e.pos_x, e.pos_y - e.y_offset as f64, e.pos_z);
        let eyes = [e.pos_x, e.pos_y + EYE_HEIGHT as f64, e.pos_z];
        let (yaw, pitch) = (e.rotation_yaw, e.rotation_pitch);
        match tool::use_action(stack.item) {
            UseAction::Drink => {
                let pitch = self.rand.next_float() * 0.1 + 0.9;
                self.events.sound("random.drink", x, y, z, 0.5, pitch);
            }
            UseAction::Eat => {
                for _ in 0..count {
                    let (name, pos, motion) = eating_crumb(
                        &mut self.entity.e.rand,
                        &mut self.math_random,
                        eyes,
                        yaw,
                        pitch,
                        stack,
                    );
                    self.spawn_particle(&name, pos, motion);
                }
                let r = &mut self.entity.e.rand;
                let volume = 0.5 + 0.5 * r.next_int_bounded(2) as f32;
                let pitch = (r.next_float() - r.next_float()) * 0.2 + 1.0;
                self.events.sound("random.eat", x, y, z, volume, pitch);
            }
            _ => {}
        }
    }

    /// The first part of `EntityPlayer.onUpdate`: the item being used. On
    /// a client's world the use never finishes by itself: the server says
    /// when (`S19PacketEntityStatus` 9).
    fn tick_item_use(&mut self) {
        let Some(slot) = self.entity.item_in_use_slot else {
            return;
        };
        let stack = self.player.inventory.main[slot].as_ref();
        let Some(stack) = stack.filter(|_| slot == self.player.inventory.current) else {
            self.entity.clear_item_in_use();
            return;
        };
        let count = self.entity.item_in_use_count;
        if count <= 25 && count % 4 == 0 {
            let stack = stack.clone();
            self.update_item_use(&stack, 5);
        }
        self.entity.item_in_use_count -= 1;
        if self.entity.item_in_use_count == 0 && !self.is_remote() {
            self.finish_item_use();
        }
    }

    /// `EntityPlayer.onItemUseFinish`: the last bite or sip.
    fn finish_item_use(&mut self) {
        let Some(slot) = self.entity.item_in_use_slot else {
            return;
        };
        let Some(stack) = self.player.inventory.main[slot].clone() else {
            self.entity.clear_item_in_use();
            return;
        };
        self.update_item_use(&stack, 16);
        let before = self.player.inventory.main[slot]
            .as_ref()
            .map_or(0, |s| s.size);
        let current = self.player.inventory.current;
        match self.on_eaten(slot) {
            // A new stack (the bowl, bucket or bottle) takes the slot.
            Some(new) => {
                self.player.inventory.main[current] = (new.size != 0).then_some(new);
            }
            None => {
                let size = self.player.inventory.main[slot]
                    .as_ref()
                    .map_or(0, |s| s.size);
                if size != before && size == 0 {
                    self.player.inventory.main[current] = None;
                }
            }
        }
        self.entity.clear_item_in_use();
    }

    /// `Item.onEaten` (`ItemFood`, `ItemSoup`, `ItemBucketMilk`,
    /// `ItemPotion`) on the stack in `slot`. Returns the stack that takes
    /// its place, or `None` when the item hands back the stack it was given.
    /// The effects a potion or food gives and milk's cure are a server's
    /// world's to hand out.
    fn on_eaten(&mut self, slot: usize) -> Option<ItemStack> {
        let creative = self.creative();
        let remote = self.is_remote();
        let stack = self.player.inventory.main[slot].as_mut()?;
        let item = stack.item;
        let new = |name: &str| mc_item::item_by_name(name).map(|i| ItemStack::new(i, 1, 0));
        match (tool::use_action(item), item.class) {
            (_, "ItemBucketMilk") => {
                if !creative {
                    stack.size -= 1;
                }
                let empty = stack.size <= 0;
                self.entity.clear_active_potions(&mut self.player, remote);
                if empty {
                    return new("bucket");
                }
                None
            }
            (_, "ItemPotion") => {
                if !creative {
                    stack.size -= 1;
                }
                let empty = stack.size <= 0;
                if !remote {
                    // addPotionEffect(new PotionEffect(effect)): the copy
                    // keeps the potion, duration and amplifier only.
                    for e in mc_item::potion::effects(stack) {
                        let copy =
                            mc_item::potion::PotionEffect::new(e.id, e.duration, e.amplifier);
                        self.entity.add_potion_effect(&mut self.player, copy, false);
                    }
                }
                if !creative {
                    if empty {
                        return new("glass_bottle");
                    }
                    if let Some(mut bottle) = new("glass_bottle") {
                        let _ = self.player.inventory.add_item_stack(&mut bottle, creative);
                    }
                }
                None
            }
            (UseAction::Eat, class) => {
                let food = tool::food_for_stack(stack);
                let damage = stack.damage;
                stack.size -= 1;
                if let Some(f) = food {
                    self.add_food(f.heal, f.saturation);
                }
                // playSoundAtEntity: only a server's world is heard.
                let pitch = self.rand.next_float() * 0.1 + 0.9;
                if !remote {
                    let e = &self.entity.e;
                    self.events.sound(
                        "random.burp",
                        e.pos_x,
                        e.pos_y - e.y_offset as f64,
                        e.pos_z,
                        0.5,
                        pitch,
                    );
                }
                self.on_food_eaten(item, damage);
                if class == "ItemSoup" {
                    return new("bowl");
                }
                None
            }
            _ => None,
        }
    }

    /// `ItemFood.onFoodEaten` and the overrides of `ItemAppleGold` and
    /// `ItemFishFood`: the effects eating gives.
    fn on_food_eaten(&mut self, item: &'static mc_item::ItemDef, damage: i32) {
        use mc_item::potion::{self as p, PotionEffect};
        let remote = self.is_remote();
        let give = |g: &mut Self, id: u8, duration: i32, amplifier: i32| {
            let e = PotionEffect::new(id, duration, amplifier);
            g.entity.add_potion_effect(&mut g.player, e, remote);
        };
        match item.class {
            "ItemAppleGold" => {
                if !remote {
                    give(self, p::ABSORPTION, 2400, 0);
                }
                // The enchanted apple gives its own effects instead of
                // ItemFood's.
                if damage > 0 {
                    if !remote {
                        give(self, p::REGENERATION, 600, 4);
                        give(self, p::RESISTANCE, 6000, 0);
                        give(self, p::FIRE_RESISTANCE, 6000, 0);
                    }
                    return;
                }
            }
            // FishType.PUFFERFISH (on either side of the connection).
            "ItemFishFood" if damage == 3 => {
                give(self, p::POISON, 1200, 3);
                give(self, p::HUNGER, 300, 2);
                give(self, p::NAUSEA, 300, 1);
            }
            _ => {}
        }
        if !remote
            && let Some((id, seconds, amplifier, chance)) = tool::food_potion_effect(item)
            && self.rand.next_float() < chance
        {
            give(self, id, seconds * 20, amplifier);
        }
    }

    /// `Minecraft.func_147112_ai`: the pick-block key.
    fn pick_block(&mut self) {
        let Some(hit) = self.mouse_over else {
            return;
        };
        let Some((id, damage)) = drops::pick_block(&self.world, hit.x, hit.y, hit.z) else {
            return;
        };
        let Some(item) = item_by_id(id) else {
            return;
        };
        let creative = self.creative();
        self.player
            .inventory
            .pick_item(item, damage, item.has_subtypes, creative);
        if creative && self.player.game_type == GameType::Creative {
            // sendSlotPacket: the hotbar slot of the player's container.
            let current = self.player.inventory.current;
            self.send(mc_protocol::play::ClientPacket::CreativeInventoryAction {
                slot: 36 + current as i16,
                item: self.player.inventory.main[current]
                    .as_ref()
                    .map(stack_to_slot),
            });
        }
    }

    /// `EntityPlayerMP.displayGUIWorkbench`: the next window id
    /// (`getNextWindowId`), then the screen (`S2D` → `GuiCrafting`) over a
    /// `ContainerWorkbench` for the table at `x, y, z`.
    fn display_gui_workbench(&mut self, x: i32, y: i32, z: i32) {
        self.current_window_id = self.current_window_id % 100 + 1;
        let window_id = self.current_window_id;
        self.player.workbench = Some(Workbench {
            window_id,
            pos: (x, y, z),
            ..Default::default()
        });
        self.ui.push(UiRequest::OpenWorkbench(window_id));
    }

    /// `EntityPlayerMP.onUpdate`: an open container the player can no
    /// longer use closes. `ContainerWorkbench` wants its crafting table
    /// still there and the player's feet within 8 blocks of its centre;
    /// `ContainerChest` the same of every chest it shows, `ContainerFurnace`
    /// of its furnace, `ContainerDispenser` of its dispenser.
    fn check_open_container(&mut self) {
        if let Some(w) = &self.player.workbench {
            let (x, y, z) = w.pos;
            let e = &self.entity.e;
            let (dx, dy, dz) = (
                e.pos_x - (x as f64 + 0.5),
                e.pos_y - e.y_offset as f64 - (y as f64 + 0.5),
                e.pos_z - (z as f64 + 0.5),
            );
            let table = self
                .world
                .def(x, y, z)
                .is_some_and(|d| d.name == "crafting_table");
            if table && dx * dx + dy * dy + dz * dz <= 64.0 {
                return;
            }
        } else if let Some(c) = &self.player.chest {
            if self.can_use_chest_window(c) {
                return;
            }
        } else if let Some(f) = &self.player.furnace {
            if self.can_use_furnace_window(f) {
                return;
            }
        } else if let Some(d) = &self.player.dispenser {
            if self.can_use_dispenser_window(d) {
                return;
            }
        } else {
            return;
        }
        self.close_container();
    }

    /// `EntityPlayerMP.closeScreen`: `S2E`, then `closeContainer` →
    /// `onContainerClosed`, which throws out the cursor stack and a
    /// table's grid and closes a chest; a furnace or a dispenser keeps its
    /// stacks.
    fn close_container(&mut self) {
        let mut thrown: Vec<ItemStack> = self.player.inventory.cursor.take().into_iter().collect();
        if let Some(w) = self.player.workbench.take() {
            thrown.extend(w.grid.into_iter().flatten());
        }
        if let Some(c) = self.player.chest.take() {
            self.close_chest_window(c);
        }
        self.sync_open_furnace();
        self.player.furnace = None;
        self.sync_open_dispenser();
        self.player.dispenser = None;
        for stack in thrown {
            self.throw_item(stack);
        }
        self.ui.push(UiRequest::CloseScreen);
    }

    /// `EntityPlayer.func_146097_a(stack, false, true)`: throw a stack in
    /// the direction the player looks (the drop key, or a stack thrown out
    /// of an inventory screen).
    pub fn throw_item(&mut self, stack: ItemStack) {
        // EntityClientPlayerMP.joinEntityItemWithWorld does nothing: the
        // server throws.
        if stack.size <= 0 || self.is_remote() {
            return;
        }
        let e = &mut self.entity.e;
        let mut item = ItemEntity::new(
            e.pos_x,
            e.pos_y - 0.300_000_011_920_928_96 + EYE_HEIGHT as f64,
            e.pos_z,
            stack,
        );
        item.delay_before_can_pickup = 40;
        let yaw = e.rotation_yaw / 180.0 * PI;
        let pitch = e.rotation_pitch / 180.0 * PI;
        let mut f = 0.3f32;
        item.e.motion_x = (-MathHelper::sin(yaw) * MathHelper::cos(pitch) * f) as f64;
        item.e.motion_z = (MathHelper::cos(yaw) * MathHelper::cos(pitch) * f) as f64;
        item.e.motion_y = (-MathHelper::sin(pitch) * f + 0.1) as f64;
        f = 0.02;
        let angle = e.rand.next_float() * PI * 2.0;
        f *= e.rand.next_float();
        item.e.motion_x += (angle as f64).cos() * f as f64;
        item.e.motion_y += ((e.rand.next_float() - e.rand.next_float()) * 0.1) as f64;
        item.e.motion_z += (angle as f64).sin() * f as f64;
        self.items.push(item);
    }

    /// `NetHandlerPlayServer.processCreativeInventoryAction` for slot −1,
    /// as the single-player server runs it: a stack the creative screen
    /// threw, at most ten at once and then one a second
    /// (`field_147375_m`), gone after a minute
    /// (`setAgeToCreativeDespawnTime`).
    pub fn creative_drop(&mut self, stack: ItemStack) {
        let valid = stack.damage >= 0 && stack.size > 0 && stack.size <= 64;
        if self.player.game_type != GameType::Creative
            || !valid
            || self.creative_drop_threshold >= 200
        {
            return;
        }
        self.creative_drop_threshold += 20;
        let before = self.items.len();
        self.throw_item(stack);
        if self.items.len() > before
            && let Some(item) = self.items.last_mut()
        {
            item.age = 4800;
        }
    }

    /// `EntityPlayer.dropOneItem(wholeStack)`. `EntityClientPlayerMP` only
    /// asks the server, which drops it and sends the slot back.
    fn drop_one_item(&mut self, whole_stack: bool) {
        if self.is_remote() {
            self.send_digging(if whole_stack { 3 } else { 4 }, 0, 0, 0, 0);
            return;
        }
        let slot = self.player.inventory.current;
        let n = match self.player.inventory.main[slot].as_ref() {
            Some(s) if whole_stack => s.size,
            Some(_) => 1,
            None => return,
        };
        if let Some(stack) = self.player.inventory.decr_stack_size(slot, n) {
            self.throw_item(stack);
        }
    }

    /// `EntityPlayer.onDeath`: the inventory scatters around the body
    /// (`func_146097_a(stack, true, false)`).
    fn drop_inventory_on_death(&mut self) {
        if self.env.keep_inventory {
            return;
        }
        let stacks = self.player.inventory.take_all_items();
        for stack in stacks {
            let e = &mut self.entity.e;
            let mut item = ItemEntity::new(
                e.pos_x,
                e.pos_y - 0.300_000_011_920_928_96 + EYE_HEIGHT as f64,
                e.pos_z,
                stack,
            );
            item.delay_before_can_pickup = 40;
            let speed = e.rand.next_float() * 0.5;
            let angle = e.rand.next_float() * PI * 2.0;
            item.e.motion_x = (-MathHelper::sin(angle) * speed) as f64;
            item.e.motion_z = (MathHelper::cos(angle) * speed) as f64;
            item.e.motion_y = 0.200_000_002_980_232_24;
            self.items.push(item);
        }
    }

    /// Respawn the player with its feet at a position
    /// (`ServerConfigurationManager.respawnPlayer`).
    pub fn respawn_at(&mut self, x: f64, feet_y: f64, z: f64) {
        let game_type = self.player.game_type;
        let mut fresh = PlayerState::new(game_type);
        if self.env.keep_inventory {
            fresh.inventory = std::mem::take(&mut self.player.inventory);
            fresh.xp_level = self.player.xp_level;
            fresh.xp_total = self.player.xp_total;
            fresh.xp_progress = self.player.xp_progress;
        }
        fresh.score = self.player.score;
        // clonePlayer always keeps the ender chest inventory.
        fresh.ender_items = std::mem::take(&mut self.player.ender_items);
        fresh.health = MAX_HEALTH;
        fresh.air = MAX_AIR;
        self.player = fresh;
        self.entity = PlayerEntity::new();
        self.skin_requests.push(SkinRequest::Local);
        self.entity.place(x, feet_y, z, 0.0, 0.0);
        self.controller = Controller {
            current_block: (-1, -1, -1),
            ..Default::default()
        };
        self.damaged_block = None;
        self.held = HeldItem::default();
        // A new EntityClientPlayerMP, already at the health the server
        // sends.
        self.client_health = self.player.health;
        self.client_hurt_resistant_time = 0;
    }

    // --- The tick -----------------------------------------------------------

    /// The key handling of `Minecraft.runTick` while no screen is open.
    fn handle_input(&mut self, input: &TickInput) {
        if self.left_click_counter > 0 {
            self.left_click_counter -= 1;
        }
        for _ in 0..input.drop_presses {
            self.drop_one_item(input.drop_stack);
        }
        if self.entity.is_using_item() {
            if !input.use_held {
                self.on_stopped_using_item();
            }
        } else {
            for _ in 0..input.attack_presses {
                self.click_mouse();
            }
            for _ in 0..input.use_presses {
                self.right_click_mouse();
            }
            for _ in 0..input.pick_presses {
                self.pick_block();
            }
        }
        if input.use_held && self.right_click_delay_timer == 0 && !self.entity.is_using_item() {
            self.right_click_mouse();
        }
        self.send_click_block_to_controller(input.attack_held && input.focus);
    }

    /// `EntityItem.searchForOtherItemsNearby` for every item that asks.
    fn merge_items(&mut self) {
        for i in 0..self.items.len() {
            if self.items[i].e.is_dead || !self.items[i].wants_merge() {
                continue;
            }
            let range = self.items[i].e.bounding_box.expand(0.5, 0.0, 0.5);
            for j in 0..self.items.len() {
                if i == j || self.items[j].e.is_dead {
                    continue;
                }
                if !self.items[j].e.bounding_box.intersects_with(&range) {
                    continue;
                }
                let (a, b) = if i < j {
                    let (lo, hi) = self.items.split_at_mut(j);
                    (&mut lo[i], &mut hi[0])
                } else {
                    let (lo, hi) = self.items.split_at_mut(i);
                    (&mut hi[0], &mut lo[j])
                };
                a.combine_items(b);
                if self.items[i].e.is_dead {
                    break;
                }
            }
        }
    }

    /// `EntityPlayer.onLivingUpdate`: collide with the entities around the
    /// player (`EntityItem.onCollideWithPlayer`).
    fn pick_up_items(&mut self) {
        if self.player.health <= 0.0 {
            return;
        }
        let range = self.entity.e.bounding_box.expand(1.0, 0.5, 1.0);
        let creative = self.creative();
        for item in &mut self.items {
            if item.e.is_dead
                || item.delay_before_can_pickup != 0
                || !item.e.bounding_box.intersects_with(&range)
            {
                continue;
            }
            if self
                .player
                .inventory
                .add_item_stack(&mut item.stack, creative)
            {
                let r = &mut self.entity.e.rand;
                let pitch = ((r.next_float() - r.next_float()) * 0.7 + 1.0) * 2.0;
                let e = &self.entity.e;
                self.events.sound(
                    "random.pop",
                    e.pos_x,
                    e.pos_y - e.y_offset as f64,
                    e.pos_z,
                    0.2,
                    pitch,
                );
                if item.stack.size <= 0 {
                    item.e.is_dead = true;
                }
            }
        }
    }

    /// `WorldServer.tickUpdates`: the block updates due this tick, at most
    /// 1000, for the blocks still there.
    fn tick_scheduled(&mut self) {
        for e in self.ticks.take_due(self.total_time) {
            // One whose chunk went away is dropped (`scheduleBlockUpdate`
            // finds no chunk again).
            if !self.world.check_chunks_exist(e.x, e.y, e.z, e.x, e.y, e.z) {
                continue;
            }
            let id = self.world.block(e.x, e.y, e.z);
            if id != 0 && id == e.block {
                self.update_tick(e.x, e.y, e.z, id);
            }
        }
    }

    /// `Block.updateTick`, scheduled or random, of the blocks it is ported
    /// for: falling blocks, flowing liquids, still lava (setting fire),
    /// fire, lit redstone ore and the blocks that grow, spread, melt and
    /// decay (`block_tick`).
    fn update_tick(&mut self, x: i32, y: i32, z: i32, id: u16) {
        const LAVA: u16 = 11;
        if place::falling_tick_rate(id).is_some() {
            // BlockFalling.updateTick → func_149830_m
            if place::on_neighbor_change(&self.world, x, y, z) == NeighborEffect::Fall
                && let Some(f) = FallingBlock::from_block(&self.world, x, y, z)
            {
                self.falling.push(f);
            }
        } else if liquid::is_flowing(id) {
            liquid::flowing_tick(self, x, y, z, id, None);
        } else if id == LAVA {
            // BlockStaticLiquid.updateTick
            liquid::still_lava_tick(self, x, y, z);
        } else if id == fire::FIRE {
            self.fire_tick(x, y, z);
        } else if id == LIT_REDSTONE_ORE {
            // BlockRedstoneOre.updateTick: lit ore goes out again.
            self.set_block(x, y, z, REDSTONE_ORE, 0);
        } else {
            self.plant_update_tick(x, y, z, id);
        }
    }

    fn tick_falling(&mut self) {
        let mut falling = std::mem::take(&mut self.falling);
        for f in &mut falling {
            match f.on_update(&self.world) {
                Some(FallingEvent::RemoveBlock { x, y, z }) => {
                    self.set_block(x, y, z, 0, 0);
                }
                Some(FallingEvent::PlaceBlock { x, y, z, id, meta }) => {
                    self.set_block(x, y, z, id, meta);
                }
                Some(FallingEvent::DropItem { id, damage }) => {
                    if let Some(item) = item_by_id(id) {
                        // entityDropItem(stack, 0)
                        let mut e = ItemEntity::new(
                            f.e.pos_x,
                            f.e.pos_y,
                            f.e.pos_z,
                            ItemStack::new(item, 1, damage),
                        );
                        e.delay_before_can_pickup = 10;
                        self.items.push(e);
                    }
                }
                None => {}
            }
        }
        falling.retain(|f| !f.e.is_dead);
        // Blocks that started falling during this pass.
        falling.append(&mut self.falling);
        self.falling = falling;
    }

    /// Particle requests entities made through `World.spawnParticle`, each
    /// through `RenderGlobal.doSpawnParticle`.
    fn dispatch_particles(&mut self) {
        let events = std::mem::take(&mut self.events.0);
        let mut kept = Vec::with_capacity(events.len());
        for ev in events {
            match ev {
                WorldEvent::Particle { name, pos, motion } => {
                    self.spawn_particle(&name, pos, motion);
                }
                other => kept.push(other),
            }
        }
        // Whatever was queued while spawning (nothing at present) goes
        // after what was there.
        kept.append(&mut self.events.0);
        self.events.0 = kept;
    }

    /// `EntityRenderer.addRainParticles`: splashes where the rain lands
    /// within ten blocks of the player (smoke where it lands on lava), and
    /// now and then the rain sound from one of them, quieter under a roof.
    fn add_rain_particles(&mut self) {
        let opts = self.rain_settings;
        let mut strength = self.weather.rain();
        if !opts.fancy {
            strength /= 2.0;
        }
        if strength == 0.0 || !opts.splash {
            return;
        }
        let rand = &mut self.renderer_rand;
        rand.set_seed((self.renderer_update_count as i64).wrapping_mul(312_987_231));
        let e = &self.entity.e;
        let px = MathHelper::floor_double(e.pos_x);
        let py = MathHelper::floor_double(e.pos_y);
        let pz = MathHelper::floor_double(e.pos_z);
        let r = 10;
        let mut sound_pos = [0.0f64; 3];
        let mut splashes = 0;
        let mut count = (100.0 * strength * strength) as i32;
        match opts.particles {
            1 => count >>= 1,
            2 => count = 0,
            _ => {}
        }
        for _ in 0..count {
            let x = px + rand.next_int_bounded(r) - rand.next_int_bounded(r);
            let z = pz + rand.next_int_bounded(r) - rand.next_int_bounded(r);
            let h = self.world.precipitation_height(x, z);
            let below = self.world.def(x, h - 1, z);
            let biome = biome_or_default(self.world.biome_id(x, z));
            if h <= py + r
                && h >= py - r
                && biome.can_spawn_lightning_bolt()
                && biome.temperature_at(x, h, z) >= 0.15
            {
                let fx = rand.next_float();
                let fz = rand.next_float();
                // getBlockBoundsMinY of the block the drop lands on.
                let min_y = if below.is_some() {
                    shape::block_bounds(&self.world, x, h - 1, z)[1]
                } else {
                    0.0
                };
                let pos = [
                    (x as f32 + fx) as f64,
                    (h as f32 + 0.1) as f64 - min_y,
                    (z as f32 + fz) as f64,
                ];
                if is_material(below, "lava") {
                    self.effects.add_smoke(pos, [0.0; 3]);
                } else if below.is_some() {
                    splashes += 1;
                    if rand.next_int_bounded(splashes) == 0 {
                        sound_pos = pos;
                    }
                    self.effects.add_rain(pos[0], pos[1], pos[2]);
                }
            }
        }
        // `random.nextInt(3) < rainSoundCounter++`
        if splashes > 0 {
            let roll = rand.next_int_bounded(3);
            let counter = self.rain_sound_counter;
            self.rain_sound_counter += 1;
            if roll < counter {
                self.rain_sound_counter = 0;
                let sheltered =
                    sound_pos[1] > e.pos_y + 1.0 && self.world.precipitation_height(px, pz) > py;
                let (volume, pitch) = if sheltered { (0.1, 0.5) } else { (0.2, 1.0) };
                let [x, y, z] = sound_pos;
                self.events
                    .sound("ambient.weather.rain", x, y, z, volume, pitch);
            }
        }
    }

    /// `World.updateEntities`' weather effects: each bolt flickers (each new
    /// flicker setting fire at it), and while lit strikes what stands next
    /// to it (`Entity.onStruckByLightning`) and lights the sky.
    fn update_bolts(&mut self) {
        let mut bolts = std::mem::take(&mut self.bolts);
        for bolt in &mut bolts {
            let lit = bolt.on_update(&mut self.events);
            if bolt.flickered {
                let at = bolt.pos.map(|v| v.floor() as i32);
                let at = (at[0], at[1], at[2]);
                self.bolt_fire(at, &[at]);
            }
            if !lit {
                continue;
            }
            self.last_lightning_bolt = 2;
            let bb = bolt.strike_box();
            if !self.entity.dead && self.entity.e.bounding_box.intersects_with(&bb) {
                self.entity
                    .on_struck_by_lightning(&mut self.player, &self.env, &mut self.events);
            }
            for item in &mut self.items {
                if item.e.bounding_box.intersects_with(&bb) {
                    item.on_struck_by_lightning();
                }
            }
        }
        bolts.retain(|b| !b.is_dead);
        self.bolts = bolts;
    }

    /// `World.updateLCG`'s next value, shifted as every use shifts it.
    fn next_lcg(&mut self) -> i32 {
        self.update_lcg = self.update_lcg.wrapping_mul(3).wrapping_add(1_013_904_223);
        self.update_lcg >> 2
    }

    /// `WorldServer.func_147456_g` for each chunk within the view distance
    /// of the player (`activeChunkSet`, `func_152379_p`): during a
    /// thunderstorm a 1 in 100000 chance of a bolt at a random column, if
    /// rain reaches the ground there (`canLightningStrikeAt`); a 1 in 16
    /// chance of ice forming on still water and, while it rains, snow
    /// settling and a cauldron filling at a random column; then three
    /// random block ticks in each 16-block section holding blocks that tick
    /// randomly. (Vanilla walks the chunks in a hash set's order; here they
    /// go row by row.)
    fn tick_blocks(&mut self) {
        const ICE: u16 = 79;
        const SNOW_LAYER: u16 = 78;
        const CAULDRON: u16 = 118;
        let raining = self.weather.is_raining();
        let thundering = self.weather.is_thundering();
        let pcx = MathHelper::floor_double(self.entity.e.pos_x / 16.0);
        let pcz = MathHelper::floor_double(self.entity.e.pos_z / 16.0);
        let r = self.view_distance;
        for cx in pcx - r..=pcx + r {
            for cz in pcz - r..=pcz + r {
                if !self.world.contains(cx, cz) {
                    continue;
                }
                let (x0, z0) = (cx * 16, cz * 16);
                if self.rand.next_int_bounded(100_000) == 0 && raining && thundering {
                    let r = self.next_lcg();
                    let x = x0 + (r & 15);
                    let z = z0 + ((r >> 8) & 15);
                    let y = self.world.precipitation_height(x, z);
                    if self.world.can_lightning_strike_at(x, y, z, raining) {
                        self.strike_lightning(x, y, z);
                    }
                }

                if self.rand.next_int_bounded(16) == 0 {
                    let r = self.next_lcg();
                    let x = x0 + (r & 15);
                    let z = z0 + ((r >> 8) & 15);
                    let y = self.world.precipitation_height(x, z);
                    if self.world.is_block_freezable_naturally(x, y - 1, z) {
                        self.set_block(x, y - 1, z, ICE, 0);
                    }
                    if raining && self.world.can_snow_at(x, y, z) {
                        self.set_block(x, y, z, SNOW_LAYER, 0);
                    }
                    if raining
                        && biome_or_default(self.world.biome_id(x, z)).can_spawn_lightning_bolt()
                    {
                        // Block.fillWithRain: only BlockCauldron does anything.
                        if self.world.block(x, y - 1, z) == CAULDRON
                            && self.rand.next_int_bounded(20) == 1
                        {
                            let meta = self.world.metadata(x, y - 1, z);
                            if meta < 3 {
                                self.set_metadata_flags(x, y - 1, z, meta + 1, 2);
                            }
                        }
                    }
                }

                for sy in 0..16 {
                    let ticking = self.world.chunk(cx, cz).is_some_and(|c| {
                        c.section(sy as usize)
                            .is_some_and(|s| s.needs_random_tick())
                    });
                    if !ticking {
                        continue;
                    }
                    for _ in 0..3 {
                        let r = self.next_lcg();
                        let x = x0 + (r & 15);
                        let z = z0 + ((r >> 8) & 15);
                        let y = sy * 16 + ((r >> 16) & 15);
                        let id = self.world.block(x, y, z);
                        if block_by_id(id).is_some_and(|d| d.ticks_randomly) {
                            self.random_tick(x, y, z, id);
                        }
                    }
                }
            }
        }
    }

    /// `Block.updateTick` from a random tick: the same as a scheduled one.
    /// (Of the blocks that tick randomly, portals' pigmen and the redstone
    /// blocks' updates are not ported.)
    fn random_tick(&mut self, x: i32, y: i32, z: i32, id: u16) {
        self.update_tick(x, y, z, id);
    }

    /// `EntityRenderer.updateRenderer`: the hand's FOV, the fog's
    /// brightness, the held item's equip animation and the rain splashes.
    fn update_renderer(&mut self) {
        self.fov_modifier_hand_prev = self.fov_modifier_hand;
        let target = self.entity.fov_multiplier(&self.player, &self.fov_options);
        self.fov_modifier_hand += (target - self.fov_modifier_hand) * 0.5;
        self.fov_modifier_hand = self.fov_modifier_hand.clamp(0.1, 1.5);
        self.fog_color2 = self.fog_color1;
        // World.getLightBrightness at the view entity's block.
        let e = &self.entity.e;
        let level = self.world.block_light_value(
            MathHelper::floor_double(e.pos_x),
            MathHelper::floor_double(e.pos_y),
            MathHelper::floor_double(e.pos_z),
            self.env.skylight_subtracted,
        );
        let f = 1.0 - level as f32 / 15.0;
        let brightness = (1.0 - f) / (f * 3.0 + 1.0);
        let target = crate::render::fog::fog_brightness_target(brightness, self.view_distance);
        self.fog_color1 += (target - self.fog_color1) * 0.1;
        self.renderer_update_count += 1;
        let slot = self.player.inventory.current;
        self.held
            .update(self.player.inventory.main[slot].as_ref(), slot);
        self.add_rain_particles();
    }

    /// One game tick (`Minecraft.runTick` and the server tick), when the
    /// game is not paused.
    /// A tick of a paused single-player game. In 1.7.10 only the
    /// integrated server stops; the client's world still runs
    /// `updateEntities`, so a player paused in the air falls back to the
    /// ground (with no keys held) and the view settles. Here the one world
    /// is the server's too, so only the player moves, and only until it
    /// has landed and the view's bob, tilt and arm have settled.
    pub fn tick_paused(&mut self) {
        if self.remote.is_some() || self.entity.dead || self.paused_player_settled() {
            return;
        }
        // The reference 1.7.10 stops in its tracks as the menu opens; only
        // the fall goes on.
        self.entity.e.motion_x = 0.0;
        self.entity.e.motion_z = 0.0;
        self.entity.on_update(
            &self.world,
            &mut self.player,
            &InputState::default(),
            &self.env,
            &mut self.events,
        );
        self.walk_on_blocks();
    }

    /// Nothing left for [`Self::tick_paused`] to move: on the ground,
    /// still, and the view's interpolated values at rest.
    fn paused_player_settled(&self) -> bool {
        let p = &self.entity;
        let e = &p.e;
        let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
        e.on_ground
            && e.motion_x.abs() < 1e-3
            && e.motion_z.abs() < 1e-3
            && near(e.distance_walked_modified, e.prev_distance_walked_modified)
            && near(p.camera_pitch, p.prev_camera_pitch)
            && near(p.camera_yaw, p.prev_camera_yaw)
            && p.camera_pitch.abs() < 1e-2
            && p.camera_yaw.abs() < 1e-2
            && near(p.render_arm_pitch, p.prev_render_arm_pitch)
            && near(p.render_arm_yaw, p.prev_render_arm_yaw)
    }

    pub fn tick(&mut self, input: &TickInput) {
        // RenderGlobal.updateClouds, each tick the game runs.
        self.cloud_tick_counter = self.cloud_tick_counter.wrapping_add(1);
        if self.remote.is_some() {
            self.tick_remote(input);
            return;
        }
        if self.right_click_delay_timer > 0 {
            self.right_click_delay_timer -= 1;
        }
        // NetHandlerPlayServer.onNetworkTick
        if self.creative_drop_threshold > 0 {
            self.creative_drop_threshold -= 1;
        }
        self.update_mouse_over(1.0);
        // Where Java fires TickEvent: the combat counters' handlers.
        crate::cb::mods::combat::after_packets();
        let alive = self.player.health > 0.0;
        if input.focus && alive {
            self.handle_input(input);
        } else if !input.focus {
            // A screen is open: `leftClickCounter = 10000`.
            self.left_click_counter = 10000;
        }

        self.update_renderer();

        // World.updateEntities
        if self.last_lightning_bolt > 0 {
            self.last_lightning_bolt -= 1;
        }
        let raining = self.weather.is_raining();
        self.env.raining = raining;
        self.update_bolts();
        self.tick_item_use();
        let keys = if input.focus {
            input.keys
        } else {
            InputState::default()
        };
        let was_dead = self.entity.dead;
        self.entity.on_update(
            &self.world,
            &mut self.player,
            &keys,
            &self.env,
            &mut self.events,
        );
        self.walk_on_blocks();
        if self.entity.dead && !was_dead {
            self.drop_inventory_on_death();
            self.reset_block_removing();
        }
        self.check_open_container();
        self.pick_up_items();

        let mut items = std::mem::take(&mut self.items);
        for item in &mut items {
            item.on_update(&self.world, raining, &mut self.events);
        }
        self.items = items;
        self.merge_items();
        self.items.retain(|i| !i.e.is_dead);
        self.tick_falling();
        // The tile entities after the entities.
        self.tick_chest_lids();
        self.tick_furnaces();

        // WorldServer.tick: World.tick (updateWeather), the sky's darkening,
        // then the clocks.
        self.weather.update(&mut self.rand);
        self.server_skylight_subtracted = celestial::skylight_subtracted(
            celestial::celestial_angle(self.day_time, 1.0),
            Weather {
                rain: self.weather.rain(),
                thunder: self.weather.thunder(),
                lightning: 0.0,
            },
        );
        self.total_time += 1;
        if self.daylight_cycle {
            self.day_time += 1;
        }
        self.tick_scheduled();
        self.tick_blocks();
        self.sync_client_health();

        self.dispatch_particles();
        // Minecraft.runTick: doVoidFogParticles, then updateEffects.
        self.animate_tick();
        self.update_effects();
    }
}

/// Water and lava act on the server world: its block callbacks, its
/// pending updates, its item drops and `World.rand`.
impl LiquidWorld for Game {
    fn block(&mut self, x: i32, y: i32, z: i32) -> u16 {
        self.world.block(x, y, z)
    }

    fn meta(&mut self, x: i32, y: i32, z: i32) -> u8 {
        self.world.metadata(x, y, z)
    }

    fn set_block(&mut self, x: i32, y: i32, z: i32, id: u16, meta: u8, flags: u32) -> bool {
        self.set_block_flags(x, y, z, id, meta, flags as u8)
    }

    fn set_meta(&mut self, x: i32, y: i32, z: i32, meta: u8, flags: u32) -> bool {
        self.set_metadata_flags(x, y, z, meta, flags as u8)
    }

    fn notify_neighbors(&mut self, x: i32, y: i32, z: i32) {
        Game::notify_neighbors(self, x, y, z)
    }

    fn schedule(&mut self, x: i32, y: i32, z: i32, id: u16, delay: i32) {
        self.schedule_block(x, y, z, id, delay as i64)
    }

    fn drop_block_as_item(&mut self, x: i32, y: i32, z: i32, id: u16, meta: u8) {
        self.drop_block(x, y, z, id, meta)
    }

    fn fizz(&mut self, x: i32, y: i32, z: i32) {
        Game::fizz(self, x, y, z)
    }

    fn rand(&mut self) -> &mut JavaRandom {
        &mut self.rand
    }

    fn scratch(&mut self, lava: bool) -> &mut LiquidScratch {
        &mut self.liquid_scratch[lava as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_item::item_by_name;
    use mc_world::Chunk;
    use mc_world::block::VanillaBlocks;

    /// Stone up to y = 63 around the origin, player standing at (8.5, 64, 8.5)
    /// looking straight down.
    fn game(game_type: GameType) -> Game {
        let mut world = ClientWorld::new();
        for cx in -2..=2 {
            for cz in -2..=2 {
                let mut c = Chunk::new(cx, cz, true);
                for x in 0..16 {
                    for z in 0..16 {
                        for y in 60..64 {
                            c.set_block(x, y, z, 1, 0, &VanillaBlocks);
                        }
                    }
                }
                c.generate_skylight_map(&VanillaBlocks);
                world.insert(c);
            }
        }
        let mut entity = PlayerEntity::new();
        entity.place(8.5, 64.0, 8.5, 0.0, 90.0);
        let mut g = Game::new(world, PlayerState::new(game_type), entity, 0, 6000);
        // Settle on the ground, in game with the attack key up (which
        // clears the `leftClickCounter` a closed screen leaves behind).
        for _ in 0..5 {
            g.tick(&focused());
        }
        g
    }

    fn focused() -> TickInput {
        TickInput {
            focus: true,
            ..Default::default()
        }
    }

    #[test]
    fn creative_screen_drops_are_limited_and_short_lived() {
        use crate::player::ContainerAction;
        let mut g = game(GameType::Creative);
        let dirt = || ItemStack::new(item_by_name("dirt").unwrap(), 1, 0);
        let thrown = |g: &Game| g.items.iter().map(|i| i.stack.size).sum::<i32>();
        for _ in 0..12 {
            g.player.container_actions.push(ContainerAction::Creative {
                slot: -1,
                item: Some(dirt()),
            });
        }
        g.drain_container_actions();
        assert_eq!(thrown(&g), 10, "ten at once, the rest lost");
        assert!(g.items.iter().all(|i| i.age == 4800));
        // One more a second.
        for _ in 0..20 {
            g.tick(&focused());
        }
        g.creative_drop(dirt());
        g.creative_drop(dirt());
        assert_eq!(thrown(&g), 11);
        // Only a creative player's.
        let mut s = game(GameType::Survival);
        s.creative_drop(dirt());
        assert!(s.items.is_empty());
    }

    #[test]
    fn rain_splashes_around_the_player_and_plays_its_sound() {
        use crate::entity::particle::MiscKind;
        use crate::level::WeatherClock;
        let mut g = game(GameType::Survival);
        assert!(g.effects.misc.is_empty(), "no splashes in clear weather");
        g.weather = WeatherState::new(WeatherClock {
            raining: true,
            rain_time: 50_000,
            thundering: false,
            thunder_time: 50_000,
        });
        let mut sounds = 0;
        for _ in 0..10 {
            g.tick(&focused());
            sounds += g
                .events
                .0
                .drain(..)
                .filter(|e| matches!(e, WorldEvent::Sound { name, .. } if name == "ambient.weather.rain"))
                .count();
        }
        assert!(!g.effects.misc.is_empty());
        assert!(g.effects.misc.iter().all(|p| p.kind == MiscKind::Rain));
        assert!(sounds > 0, "the counter reaches 3 within four ticks");
        // Minimal particles: no splashes.
        g.rain_settings.particles = 2;
        g.effects.clear();
        g.tick(&focused());
        assert!(g.effects.misc.is_empty());
    }

    #[test]
    fn a_bolt_strikes_the_player_and_lights_the_sky() {
        let mut g = game(GameType::Survival);
        let health = g.player.health;
        g.bolts.push(LightningBolt::new(8.0, 64.0, 8.0));
        g.tick(&focused());
        assert_eq!(g.last_lightning_bolt, 2);
        assert!(g.player.health < health);
        // A player's fireResistance of 20 keeps `++fire` below zero: the
        // bolt alone does not set them alight (its fire blocks would).
        assert!(g.entity.e.fire <= 0);
        assert!(g.events.0.iter().any(
            |e| matches!(e, WorldEvent::Sound { name, .. } if name == "ambient.weather.thunder")
        ));
        for _ in 0..40 {
            g.tick(&focused());
        }
        assert!(g.bolts.is_empty());
        assert_eq!(g.last_lightning_bolt, 0);
    }

    #[test]
    fn rain_puts_out_a_burning_player() {
        use crate::level::WeatherClock;
        let mut g = game(GameType::Survival);
        g.entity.e.fire = 100;
        g.tick(&focused());
        assert!(g.entity.e.fire > 0, "dry: still burning");
        g.weather = WeatherState::new(WeatherClock {
            raining: true,
            rain_time: 50_000,
            thundering: false,
            thunder_time: 50_000,
        });
        g.tick(&focused());
        assert!(g.entity.e.fire <= 0, "{}", g.entity.e.fire);
    }

    #[test]
    fn looking_down_targets_the_block_underfoot() {
        let mut g = game(GameType::Survival);
        g.update_mouse_over(1.0);
        let hit = g.mouse_over.expect("a block");
        assert_eq!((hit.x, hit.y, hit.z, hit.side), (8, 63, 8, 1));
    }

    #[test]
    fn creative_breaks_blocks_instantly_without_drops() {
        let mut g = game(GameType::Creative);
        let click = TickInput {
            attack_presses: 1,
            attack_held: true,
            ..focused()
        };
        g.tick(&click);
        assert_eq!(g.world.block(8, 63, 8), 0);
        assert!(g.items.is_empty());
        assert_eq!(g.effects.digging.len(), 64);
        // Holding the button breaks the next block after the 5 tick delay.
        let hold = TickInput {
            attack_held: true,
            ..focused()
        };
        for _ in 0..5 {
            g.tick(&hold);
        }
        assert_eq!(g.world.block(8, 62, 8), 1);
        g.tick(&hold);
        assert_eq!(g.world.block(8, 62, 8), 0);
    }

    #[test]
    fn survival_mining_takes_time_and_drops_the_block() {
        let mut g = game(GameType::Survival);
        // Stone by hand: 1 / 1.5 / 100 per tick → 150 ticks.
        let click = TickInput {
            attack_presses: 1,
            attack_held: true,
            ..focused()
        };
        g.tick(&click);
        let hold = TickInput {
            attack_held: true,
            ..focused()
        };
        let mut ticks = 1;
        while g.world.block(8, 63, 8) != 0 && ticks < 400 {
            g.tick(&hold);
            ticks += 1;
            if ticks == 75 {
                assert_eq!(g.damaged_block.map(|d| d.stage), Some(3), "half way");
            }
        }
        assert!((150..=152).contains(&ticks), "{ticks} ticks");
        // A bare hand cannot harvest stone: nothing drops.
        assert!(g.items.is_empty());
        assert!(g.damaged_block.is_none());
    }

    #[test]
    fn a_pickaxe_mines_stone_faster_and_drops_cobblestone() {
        let mut g = game(GameType::Survival);
        g.player.inventory.main[0] = Some(ItemStack::new(
            item_by_name("wooden_pickaxe").unwrap(),
            1,
            0,
        ));
        let click = TickInput {
            attack_presses: 1,
            attack_held: true,
            ..focused()
        };
        g.tick(&click);
        let hold = TickInput {
            attack_held: true,
            ..focused()
        };
        let mut ticks = 1;
        while g.world.block(8, 63, 8) != 0 && ticks < 400 {
            g.tick(&hold);
            ticks += 1;
        }
        // 2 / 1.5 / 30 per tick → 23 ticks.
        assert!((23..=25).contains(&ticks), "{ticks} ticks");
        assert_eq!(g.items.len(), 1);
        assert_eq!(g.items[0].stack.item.name, "cobblestone");
        assert_eq!(g.player.inventory.main[0].as_ref().unwrap().damage, 1);
        // The drop is picked up once its delay runs out.
        for _ in 0..40 {
            g.tick(&TickInput::default());
        }
        assert!(g.items.is_empty());
        assert!(
            g.player
                .inventory
                .main
                .iter()
                .flatten()
                .any(|s| s.item.name == "cobblestone")
        );
    }

    #[test]
    fn placing_a_block_consumes_it_in_survival_only() {
        for (game_type, left) in [(GameType::Survival, 2), (GameType::Creative, 3)] {
            let mut g = game(game_type);
            g.player.inventory.main[0] =
                Some(ItemStack::new(item_by_name("cobblestone").unwrap(), 3, 0));
            // Look at the floor two blocks ahead.
            g.entity.e.rotation_pitch = 45.0;
            g.tick(&focused());
            let hit = g.mouse_over.expect("floor");
            let click = TickInput {
                use_presses: 1,
                use_held: true,
                ..focused()
            };
            g.tick(&click);
            assert_eq!(g.world.block(hit.x, hit.y + 1, hit.z), 4);
            assert_eq!(g.player.inventory.main[0].as_ref().unwrap().size, left);
        }
    }

    #[test]
    fn blocks_cannot_be_placed_inside_the_player() {
        let mut g = game(GameType::Survival);
        g.player.inventory.main[0] =
            Some(ItemStack::new(item_by_name("cobblestone").unwrap(), 3, 0));
        // Looking straight down: the target space is where the player stands.
        g.tick(&TickInput {
            use_presses: 1,
            ..focused()
        });
        assert_eq!(g.world.block(8, 64, 8), 0);
        assert_eq!(g.player.inventory.main[0].as_ref().unwrap().size, 3);
    }

    /// Right-click the floor two blocks ahead with `stack` in the first
    /// slot, once the equip animation has settled; returns the block hit.
    fn use_on_floor(g: &mut Game, stack: ItemStack) -> BlockHit {
        g.player.inventory.main[0] = Some(stack);
        g.entity.e.rotation_pitch = 45.0;
        for _ in 0..10 {
            g.tick(&focused());
        }
        assert_eq!(g.held.equipped_progress, 1.0);
        let hit = g.mouse_over.expect("floor");
        g.tick(&TickInput {
            use_presses: 1,
            ..focused()
        });
        hit
    }

    #[test]
    fn a_crafting_table_opens_its_window_and_closes_when_out_of_reach() {
        let mut g = game(GameType::Survival);
        g.world.set_block(8, 64, 10, 58, 0);
        // Looking at the table with an empty hand.
        g.entity.e.rotation_pitch = 45.0;
        run_ticks(&mut g, 2);
        g.tick(&focused());
        let hit = g.mouse_over.expect("the table");
        assert_eq!((hit.x, hit.y, hit.z), (8, 64, 10));
        g.tick(&TickInput {
            use_presses: 1,
            ..focused()
        });
        assert_eq!(g.ui, [UiRequest::OpenWorkbench(1)]);
        let w = g.player.workbench.as_ref().unwrap();
        assert_eq!((w.window_id, w.pos), (1, (8, 64, 10)));
        assert_eq!(g.world.block(8, 64, 10), 58, "nothing placed against it");
        // Open, the screen leaves the game running; within 8 blocks of its
        // centre the window stays.
        let grid = &mut g.player.workbench.as_mut().unwrap().grid;
        grid[0] = Some(stack("cobblestone", 3));
        grid[4] = Some(stack("stick", 1));
        g.player.inventory.cursor = Some(stack("dirt", 2));
        g.entity.place(8.5, 64.0, 17.5, 0.0, 0.0);
        run_ticks(&mut g, 1);
        assert!(g.player.workbench.is_some());
        // Further away it closes: the cursor and the grid are thrown out.
        g.ui.clear();
        g.entity.place(8.5, 64.0, 19.5, 0.0, 0.0);
        run_ticks(&mut g, 1);
        assert!(g.player.workbench.is_none() && g.player.inventory.cursor.is_none());
        assert_eq!(g.ui, [UiRequest::CloseScreen]);
        let mut thrown: Vec<_> = g.items.iter().map(|i| i.stack.item.name).collect();
        thrown.sort_unstable();
        assert_eq!(thrown, ["cobblestone", "dirt", "stick"]);
        // The next window is 2; breaking the table closes it too.
        g.entity.place(8.5, 64.0, 8.5, 0.0, 45.0);
        g.ui.clear();
        assert!(g.activate_block(8, 64, 10));
        assert_eq!(g.player.open_window_id(), 2);
        assert!(g.set_block(8, 64, 10, 0, 0));
        run_ticks(&mut g, 1);
        assert!(g.player.workbench.is_none());
        assert_eq!(g.ui, [UiRequest::OpenWorkbench(2), UiRequest::CloseScreen]);
    }

    #[test]
    fn window_ids_run_from_1_to_100() {
        let mut g = game(GameType::Survival);
        g.current_window_id = 99;
        g.display_gui_workbench(0, 63, 0);
        assert_eq!(g.player.open_window_id(), 100);
        g.display_gui_workbench(0, 63, 0);
        assert_eq!(g.player.open_window_id(), 1);
    }

    fn sound_played(g: &Game, sound: &str) -> bool {
        g.events
            .0
            .iter()
            .any(|e| matches!(e, WorldEvent::Sound { name, .. } if name == sound))
    }

    fn stack(name: &str, size: i32) -> ItemStack {
        ItemStack::new(item_by_name(name).unwrap(), size, 0)
    }

    fn run_ticks(g: &mut Game, n: usize) {
        for _ in 0..n {
            g.tick(&TickInput::default());
        }
    }

    #[test]
    fn a_still_source_spreads_over_the_floor_once_a_neighbour_changes() {
        let mut g = game(GameType::Creative);
        // Still water beside stone: nothing happens until the stone goes.
        g.world.set_block(3, 64, 3, 9, 0);
        g.world.set_block(4, 64, 3, 1, 0);
        run_ticks(&mut g, 20);
        assert_eq!(g.world.block(2, 64, 3), 0);
        assert!(g.set_block(4, 64, 3, 0, 0));
        assert_eq!(g.world.block(3, 64, 3), 8, "setNotStationary");
        run_ticks(&mut g, 300);
        assert_eq!(g.world.block(3, 64, 3), 9, "the source settles again");
        assert_eq!(
            (g.world.block(0, 64, 3), g.world.metadata(0, 64, 3)),
            (9, 3)
        );
        assert_eq!(
            (g.world.block(3, 64, -4), g.world.metadata(3, 64, -4)),
            (9, 7)
        );
        assert_eq!(g.world.block(3, 64, -5), 0, "seven blocks and no further");
        assert!(g.ticks.is_empty(), "every flow settled");
    }

    #[test]
    fn lava_meeting_water_hardens_with_a_fizz() {
        let mut g = game(GameType::Creative);
        g.world.set_block(3, 64, 3, 11, 0);
        g.world.set_block(5, 64, 3, 11, 2);
        g.set_block(4, 64, 3, 9, 0);
        assert_eq!(g.world.block(3, 64, 3), 49, "a source makes obsidian");
        assert_eq!(g.world.block(5, 64, 3), 4, "thin lava makes cobblestone");
        assert!(sound_played(&g, "random.fizz"));
    }

    #[test]
    fn flowing_lava_onto_water_makes_stone() {
        let mut g = game(GameType::Creative);
        g.world.set_block(3, 63, 3, 9, 0);
        g.set_block(3, 64, 3, 10, 0);
        run_ticks(&mut g, 31);
        assert_eq!(g.world.block(3, 63, 3), 1);
    }

    #[test]
    fn flowing_water_washes_a_torch_away_and_drops_it() {
        let mut g = game(GameType::Survival);
        g.world.set_block(4, 64, 3, 50, 5);
        g.set_block(3, 64, 3, 8, 0);
        run_ticks(&mut g, 6);
        assert_eq!(g.world.block(4, 64, 3), 8);
        assert!(g.items.iter().any(|i| i.stack.item.id == 50));
    }

    #[test]
    fn still_water_freezes_in_a_cold_biome() {
        let mut g = game(GameType::Creative);
        // Ice Plains under the player: a sheet of still water at y = 63.
        for cx in -2..=2 {
            for cz in -2..=2 {
                let c = g.world.chunk_mut(cx, cz).unwrap();
                c.set_biomes([12; 256]);
            }
        }
        for x in 0..16 {
            for z in 0..16 {
                g.world.set_block(x, 63, z, 9, 0);
            }
        }
        run_ticks(&mut g, 400);
        let ice = (0..16)
            .flat_map(|x| (0..16).map(move |z| (x, z)))
            .filter(|&(x, z)| g.world.block(x, 63, z) == 79)
            .count();
        assert!(ice > 0, "no ice after 400 ticks");
    }

    #[test]
    fn a_cactus_breaks_off_when_a_block_is_set_beside_it() {
        let mut g = game(GameType::Survival);
        g.set_block(10, 63, 8, 12, 0);
        g.set_block(10, 64, 8, 81, 0);
        g.set_block(10, 65, 8, 81, 0);
        assert_eq!(g.world.block(10, 65, 8), 81);
        g.events.0.clear();
        g.set_block(11, 64, 8, 1, 0);
        // World.func_147480_a: the piece beside the stone breaks with its
        // effect and drops, and the piece above loses its support.
        assert_eq!(g.world.block(10, 64, 8), 0);
        assert_eq!(g.world.block(10, 65, 8), 0);
        assert_eq!(g.items.len(), 2);
        assert!(g.items.iter().all(|i| i.stack.item.name == "cactus"));
        assert!(sound_played(&g, "dig.cloth"));
        assert!(!g.effects.digging.is_empty());
    }

    #[test]
    fn a_door_drops_once_when_the_floor_under_it_goes() {
        let mut g = game(GameType::Survival);
        g.set_block(10, 64, 8, 64, 0);
        g.set_block(10, 65, 8, 64, 8);
        assert_eq!(g.world.block(10, 64, 8), 64, "the halves hold each other");
        g.set_block(10, 63, 8, 0, 0);
        assert_eq!(g.world.block(10, 64, 8), 0);
        assert_eq!(g.world.block(10, 65, 8), 0);
        assert_eq!(g.items.len(), 1);
        assert_eq!(g.items[0].stack.item.name, "wooden_door");
    }

    #[test]
    fn a_double_plant_goes_whole_when_its_soil_goes() {
        let mut g = game(GameType::Survival);
        g.set_block(10, 63, 8, 3, 0);
        g.set_block(10, 64, 8, 175, 0);
        g.set_block(10, 65, 8, 175, 8);
        assert_eq!(g.world.block(10, 64, 8), 175);
        g.set_block(10, 63, 8, 1, 0);
        assert_eq!(g.world.block(10, 64, 8), 0);
        assert_eq!(g.world.block(10, 65, 8), 0);
        // One sunflower, from the lower half.
        assert_eq!(g.items.len(), 1);
        assert_eq!(g.items[0].stack.item.name, "double_plant");
    }

    #[test]
    fn sand_falls_after_two_ticks_and_a_dragon_egg_after_five() {
        for (id, rate) in [(12u16, 2), (122, 5)] {
            let mut g = game(GameType::Survival);
            g.set_block(10, 70, 8, id, 0);
            for _ in 1..rate {
                g.tick(&TickInput::default());
            }
            assert!(g.falling.is_empty(), "block {id} too early");
            g.tick(&TickInput::default());
            assert_eq!(g.falling.len(), 1, "block {id} after {rate} ticks");
        }
    }

    #[test]
    fn flint_and_steel_lights_a_fire_that_a_click_puts_out() {
        let mut g = game(GameType::Survival);
        let hit = use_on_floor(&mut g, stack("flint_and_steel", 1));
        assert_eq!(g.world.block(hit.x, hit.y + 1, hit.z), 51);
        assert_eq!(g.player.inventory.main[0].as_ref().unwrap().damage, 1);
        assert!(sound_played(&g, "fire.ignite"));
        // The fire doesn't stop the ray: a click on the floor's top face
        // puts it out (World.extinguishFire).
        g.events.0.clear();
        g.tick(&TickInput {
            attack_presses: 1,
            attack_held: true,
            ..focused()
        });
        assert_eq!(g.world.block(hit.x, hit.y + 1, hit.z), 0);
        assert!(sound_played(&g, "random.fizz"));
        assert_eq!(g.world.block(hit.x, hit.y, hit.z), 1);
    }

    #[test]
    fn a_hoe_tills_dirt_into_farmland_with_its_step_sound() {
        let mut g = game(GameType::Survival);
        g.entity.e.rotation_pitch = 45.0;
        g.tick(&focused());
        let floor = g.mouse_over.expect("floor");
        g.set_block(floor.x, floor.y, floor.z, 3, 0);
        let hit = use_on_floor(&mut g, stack("wooden_hoe", 1));
        assert_eq!((hit.x, hit.y, hit.z), (floor.x, floor.y, floor.z));
        assert_eq!(g.world.block(hit.x, hit.y, hit.z), 60);
        assert_eq!(g.player.inventory.main[0].as_ref().unwrap().damage, 1);
        let step = block_by_id(60).unwrap().step_sound.step;
        assert!(sound_played(&g, step), "{step}");
    }

    #[test]
    fn only_what_the_client_places_itself_restarts_the_equip_animation() {
        // ItemBlock: the client takes the block from the stack at once.
        let mut g = game(GameType::Survival);
        use_on_floor(&mut g, stack("cobblestone", 2));
        assert_eq!(g.player.inventory.main[0].as_ref().unwrap().size, 1);
        assert!(g.held.equipped_progress < 1.0);
        // ItemBed: the client only swings; the server places both halves.
        let mut g = game(GameType::Survival);
        let hit = use_on_floor(&mut g, stack("bed", 2));
        assert_eq!(g.world.block(hit.x, hit.y + 1, hit.z), 26);
        assert_eq!(g.world.block(hit.x, hit.y + 1, hit.z + 1), 26);
        assert_eq!(g.world.metadata(hit.x, hit.y + 1, hit.z + 1), 8);
        assert_eq!(g.player.inventory.main[0].as_ref().unwrap().size, 1);
        assert_eq!(g.held.equipped_progress, 1.0);
    }

    #[test]
    fn the_hearts_flash_after_a_loss_and_blink_once_after_a_gain() {
        let mut g = game(GameType::Survival);
        assert_eq!(g.client_hurt_resistant_time, 0);
        g.player.health -= 4.0;
        g.tick(&focused());
        assert_eq!(g.client_hurt_resistant_time, 20);
        for _ in 0..30 {
            g.tick(&focused());
        }
        assert_eq!(g.client_hurt_resistant_time, 0);
        g.player.health += 1.0;
        g.tick(&focused());
        assert_eq!(g.client_hurt_resistant_time, 10, "one flashing tick");
        g.tick(&focused());
        assert_eq!(g.client_hurt_resistant_time, 9);
    }

    #[test]
    fn dropped_items_fly_forward_and_can_be_picked_up_later() {
        let mut g = game(GameType::Survival);
        g.entity.e.rotation_pitch = 0.0;
        g.player.inventory.main[0] = Some(ItemStack::new(item_by_name("apple").unwrap(), 5, 0));
        g.tick(&TickInput {
            drop_presses: 1,
            ..focused()
        });
        assert_eq!(g.player.inventory.main[0].as_ref().unwrap().size, 4);
        assert_eq!(g.items.len(), 1);
        assert!(g.items[0].e.motion_z > 0.1, "thrown along +Z");
        assert_eq!(g.items[0].delay_before_can_pickup, 39);
    }

    /// Right-clicks with `stack` in the first slot, looking 45° down along
    /// +Z from (8.5, 64, 8.5): an item's own trace enters (8, 64, 10)
    /// through its north face, or meets the floor at (8, 63, 10).
    fn use_ahead(g: &mut Game, stack: ItemStack) {
        g.player.inventory.main[0] = Some(stack);
        g.entity.e.rotation_pitch = 45.0;
        for _ in 0..10 {
            g.tick(&focused());
        }
        g.tick(&TickInput {
            use_presses: 1,
            ..focused()
        });
    }

    fn held_name(g: &Game) -> &'static str {
        g.player.inventory.main[0].as_ref().unwrap().item.name
    }

    #[test]
    fn a_bucket_scoops_up_a_water_source_and_pours_it_back_out() {
        let mut g = game(GameType::Survival);
        g.world.set_block(8, 64, 10, liquid::WATER, 0);
        use_ahead(&mut g, stack("bucket", 1));
        assert_eq!(g.world.block(8, 64, 10), 0, "the source is taken");
        assert_eq!(held_name(&g), "water_bucket");
        assert!(g.held.equipped_progress < 1.0, "a new stack in the hand");
        // A full bucket's trace finds the floor; the water goes on top of
        // it, flowing.
        use_ahead(&mut g, stack("water_bucket", 1));
        assert_eq!(g.world.block(8, 64, 10), liquid::FLOWING_WATER);
        assert_eq!(g.world.metadata(8, 64, 10), 0);
        assert_eq!(held_name(&g), "bucket");
        run_ticks(&mut g, 10);
        // Flowing water ticks randomly too (BlockLiquid's
        // setTickRandomly), so a random tick may already have settled it.
        assert!(
            matches!(
                g.world.block(8, 64, 11),
                liquid::FLOWING_WATER | liquid::WATER
            ),
            "it spreads"
        );
    }

    #[test]
    fn a_creative_bucket_neither_fills_nor_empties() {
        let mut g = game(GameType::Creative);
        g.world.set_block(8, 64, 10, liquid::LAVA, 0);
        use_ahead(&mut g, stack("bucket", 1));
        assert_eq!(g.world.block(8, 64, 10), 0, "the lava is still taken");
        assert_eq!(held_name(&g), "bucket");
        use_ahead(&mut g, stack("lava_bucket", 1));
        assert_eq!(g.world.block(8, 64, 10), liquid::FLOWING_LAVA);
        assert_eq!(held_name(&g), "lava_bucket");
    }

    #[test]
    fn bone_meal_on_grass_is_used_up_and_sparkles() {
        use crate::entity::particle::MiscKind;
        let bone_meal = || ItemStack::new(item_by_name("dye").unwrap(), 3, 15);
        let held = |g: &Game| g.player.inventory.main[0].as_ref().unwrap().size;
        let sparkles = |g: &Game| {
            g.effects
                .misc
                .iter()
                .filter(|p| matches!(p.kind, MiscKind::Aura) && p.texture_index == 82)
                .count()
        };
        let mut g = game(GameType::Survival);
        g.world.set_block(8, 63, 10, 2, 0);
        let hit = use_on_floor(&mut g, bone_meal());
        assert_eq!((hit.x, hit.y, hit.z), (8, 63, 10));
        assert_ne!(g.world.block(8, 64, 10), 0, "something grows on it");
        assert_eq!(held(&g), 2);
        // playAuxSFX(2005): fifteen happyVillager motes over the block.
        assert_eq!(sparkles(&g), 15);
        // In creative the stack stays as it was.
        let mut g = game(GameType::Creative);
        g.world.set_block(8, 63, 10, 2, 0);
        use_on_floor(&mut g, bone_meal());
        assert_ne!(g.world.block(8, 64, 10), 0);
        assert_eq!(held(&g), 3);
        // Stone takes none.
        let mut g = game(GameType::Survival);
        use_on_floor(&mut g, bone_meal());
        assert_eq!(held(&g), 3);
        assert_eq!(sparkles(&g), 0);
    }

    #[test]
    fn one_bucket_of_a_stack_fills_and_finds_a_free_slot_or_is_thrown() {
        let mut g = game(GameType::Survival);
        g.world.set_block(8, 64, 10, liquid::WATER, 0);
        use_ahead(&mut g, stack("bucket", 3));
        assert_eq!(g.player.inventory.main[0].as_ref().unwrap().size, 2);
        let full = g.player.inventory.main[1].as_ref().unwrap();
        assert_eq!(full.item.name, "water_bucket");
        // With no room left the full bucket is thrown out.
        let mut g = game(GameType::Survival);
        g.world.set_block(8, 64, 10, liquid::WATER, 0);
        for s in 1..36 {
            g.player.inventory.main[s] = Some(stack("stone", 64));
        }
        use_ahead(&mut g, stack("bucket", 3));
        assert_eq!(g.player.inventory.main[0].as_ref().unwrap().size, 2);
        assert_eq!(g.items.len(), 1);
        assert_eq!(g.items[0].stack.item.name, "water_bucket");
    }

    #[test]
    fn poured_water_breaks_a_torch_in_its_way_and_drops_it() {
        let mut g = game(GameType::Survival);
        g.world.set_block(8, 64, 10, 50, 5);
        // The full bucket's trace passes through the torch, which has no
        // collision box, to the floor; the torch gives way.
        use_ahead(&mut g, stack("water_bucket", 1));
        assert_eq!(g.world.block(8, 64, 10), liquid::FLOWING_WATER);
        assert_eq!(g.items.len(), 1);
        assert_eq!(g.items[0].stack.item.name, "torch");
        // A solid block stops the trace: the water goes against the face it
        // hit.
        let mut g = game(GameType::Survival);
        g.world.set_block(8, 64, 10, 1, 0);
        use_ahead(&mut g, stack("water_bucket", 1));
        assert_eq!(g.world.block(8, 64, 10), 1);
        assert_eq!(g.world.block(8, 64, 9), liquid::FLOWING_WATER);
        assert_eq!(held_name(&g), "bucket");
        // A solid block without a collision box (a stone pressure plate)
        // can't be poured into.
        let mut g = game(GameType::Survival);
        g.world.set_block(8, 64, 10, 70, 0);
        use_ahead(&mut g, stack("water_bucket", 1));
        assert_eq!(g.world.block(8, 64, 10), 70);
        assert_eq!(held_name(&g), "water_bucket");
    }

    #[test]
    fn a_lily_pad_floats_on_a_water_source() {
        let mut g = game(GameType::Survival);
        g.world.set_block(8, 64, 10, liquid::WATER, 0);
        use_ahead(&mut g, stack("waterlily", 2));
        assert_eq!(g.world.block(8, 65, 10), 111);
        assert_eq!(g.player.inventory.main[0].as_ref().unwrap().size, 1);
    }

    #[test]
    fn a_glass_bottle_fills_with_water_into_the_inventory() {
        let mut g = game(GameType::Survival);
        g.world.set_block(8, 64, 10, liquid::WATER, 0);
        use_ahead(&mut g, stack("glass_bottle", 3));
        assert_eq!(g.world.block(8, 64, 10), liquid::WATER, "the water stays");
        assert_eq!(g.player.inventory.main[0].as_ref().unwrap().size, 2);
        let bottle = g.player.inventory.main[1].as_ref().unwrap();
        assert_eq!((bottle.item.name, bottle.damage), ("potion", 0));
        assert!(g.held.equipped_progress < 1.0);
    }

    #[test]
    fn experience_levels_follow_xp_bar_cap() {
        let mut g = game(GameType::Survival);
        g.add_experience(17);
        assert_eq!(g.player.xp_level, 1);
        assert_eq!(g.player.xp_total, 17);
        g.add_experience(10);
        assert_eq!(g.player.xp_level, 1);
        assert!((g.player.xp_progress - 10.0 / 17.0).abs() < 1e-5);
    }

    fn red_specks(g: &Game) -> Vec<[f64; 3]> {
        use crate::entity::particle::MiscKind;
        g.effects
            .misc
            .iter()
            .filter(|p| p.kind == MiscKind::Reddust)
            .map(|p| [p.e.pos_x, p.e.pos_y, p.e.pos_z])
            .collect()
    }

    #[test]
    fn redstone_ore_lights_up_when_hit_and_goes_out_on_its_update_tick() {
        let mut g = game(GameType::Survival);
        g.world.set_block(8, 63, 8, REDSTONE_ORE, 0);
        g.effects.clear();
        g.click_block(8, 63, 8, 1);
        assert_eq!(g.world.block(8, 63, 8), LIT_REDSTONE_ORE);
        assert!(g.controller.is_hitting_block, "still to be mined");
        // func_150186_m: of its six specks only the one moved onto the
        // open top face is outside the block.
        let specks = red_specks(&g);
        assert_eq!(specks.len(), 1, "{specks:?}");
        assert!((specks[0][1] - 64.0625).abs() < 1e-9);
        // Hitting lit ore sparkles again and leaves it lit.
        g.reset_block_removing();
        g.click_block(8, 63, 8, 1);
        assert_eq!(g.world.block(8, 63, 8), LIT_REDSTONE_ORE);
        assert_eq!(red_specks(&g).len(), 2);
        // updateTick (from a random tick): out again.
        g.random_tick(8, 63, 8, LIT_REDSTONE_ORE);
        assert_eq!(g.world.block(8, 63, 8), REDSTONE_ORE);
        // A hit while damage is left from another block: the client's
        // world skips onBlockClicked (no sparkle), the server's still
        // lights the ore.
        g.effects.clear();
        g.reset_block_removing();
        g.controller.cur_block_damage = 0.5;
        g.click_block(8, 63, 8, 1);
        assert_eq!(g.world.block(8, 63, 8), LIT_REDSTONE_ORE);
        assert!(red_specks(&g).is_empty());
    }

    #[test]
    fn walking_on_redstone_ore_lights_it_where_the_steps_fall() {
        let mut g = game(GameType::Survival);
        g.entity.e.rotation_pitch = 0.0;
        // The random ticks that put lit ore out, made repeatable.
        g.update_lcg = 0;
        for z in 8..24 {
            g.world.set_block(8, 63, z, REDSTONE_ORE, 0);
        }
        let walk = TickInput {
            keys: InputState {
                forward: true,
                ..Default::default()
            },
            ..focused()
        };
        for _ in 0..40 {
            g.tick(&walk);
        }
        // onEntityWalking comes with each step sound, every 1 / 0.6 blocks
        // walked: some of the blocks walked over, not all.
        let walked = MathHelper::floor_double(g.entity.e.pos_z);
        let lit: Vec<i32> = (8..24)
            .filter(|&z| g.world.block(8, 63, z) == LIT_REDSTONE_ORE)
            .collect();
        assert!(lit.len() >= 3, "{lit:?}");
        assert!(lit.iter().all(|&z| z <= walked), "{lit:?} up to {walked}");
        assert!(
            ((8..=walked).count() as f64 * 0.6 + 1.0) >= lit.len() as f64,
            "{lit:?}"
        );
    }

    #[test]
    fn using_redstone_ore_lights_it_and_the_click_goes_on_to_the_item() {
        let mut g = game(GameType::Survival);
        g.world.set_block(8, 63, 10, REDSTONE_ORE, 0);
        use_ahead(&mut g, stack("cobblestone", 2));
        assert_eq!(g.world.block(8, 63, 10), LIT_REDSTONE_ORE);
        assert_eq!(g.world.block(8, 64, 10), 4, "placed on top of it");
        assert_eq!(held_name(&g), "cobblestone");
        assert_eq!(g.player.inventory.main[0].as_ref().unwrap().size, 1);
    }

    #[test]
    fn a_placed_dispenser_faces_the_player_opens_and_spills() {
        let mut g = game(GameType::Survival);
        // A stack named on an anvil names the dispenser it places.
        let mut named = stack("dispenser", 1);
        let mut display = mc_nbt::NbtCompound::new();
        display.put_string("Name", "Arrows");
        let mut tag = mc_nbt::NbtCompound::new();
        tag.put_compound("display", display);
        named.tag = Some(tag);
        use_ahead(&mut g, named);
        // On the floor 1.5 blocks ahead, too close to face up or down: it
        // faces the player (north).
        assert_eq!(g.world.block(8, 64, 10), 23);
        assert_eq!(g.world.metadata(8, 64, 10), 2);
        assert!(g.player.inventory.main[0].is_none());
        let te = &g.world.chunk(0, 0).unwrap().tile_entities[&(8, 64, 10)];
        assert_eq!(te.get_string("id"), Some("Trap"));
        assert_eq!(te.get_string("CustomName"), Some("Arrows"));
        // Using it opens its window rather than placing against it.
        g.ui.clear();
        use_ahead(&mut g, stack("cobblestone", 1));
        assert_eq!(g.ui, [UiRequest::OpenDispenser(1)]);
        assert_eq!(g.world.block(8, 64, 11), 0);
        let w = g.player.dispenser.as_ref().unwrap();
        assert_eq!((w.title.as_str(), w.custom_title), ("Arrows", true));
        // What the window holds reaches the tile entity as the screens'
        // actions are taken in.
        g.player.dispenser.as_mut().unwrap().items[4] = Some(stack("arrow", 20));
        g.drain_container_actions();
        let d = dispenser::Dispenser::read_nbt(
            &g.world.chunk(0, 0).unwrap().tile_entities[&(8, 64, 10)],
        );
        assert_eq!(d.items[4], Some(stack("arrow", 20)));
        // Out of reach it closes, keeping its stacks.
        g.ui.clear();
        g.entity.place(8.5, 64.0, 19.5, 0.0, 0.0);
        run_ticks(&mut g, 1);
        assert!(g.player.dispenser.is_none());
        assert_eq!(g.ui, [UiRequest::CloseScreen]);
        // Broken, it spills them.
        assert!(g.set_block(8, 64, 10, 0, 0));
        let arrows: i32 = g
            .items
            .iter()
            .filter(|i| i.stack.item.name == "arrow")
            .map(|i| i.stack.size)
            .sum();
        assert_eq!(arrows, 20);
    }

    #[test]
    fn a_placed_ender_chest_faces_the_player_and_keeps_the_players_stacks() {
        let mut g = game(GameType::Survival);
        g.player.ender_items[13] = Some(stack("diamond", 4));
        use_ahead(&mut g, stack("ender_chest", 1));
        // Facing the player, who looks south (onBlockPlacedBy).
        assert_eq!(g.world.block(8, 64, 10), 130);
        assert_eq!(g.world.metadata(8, 64, 10), 2);
        let te = &g.world.chunk(0, 0).unwrap().tile_entities[&(8, 64, 10)];
        assert_eq!(te.get_string("id"), Some("EnderChest"));
        // Using it opens the player's own inventory in a chest's window.
        g.ui.clear();
        use_ahead(&mut g, stack("cobblestone", 1));
        assert_eq!(g.ui, [UiRequest::OpenChest(1)]);
        let c = g.player.chest.as_ref().unwrap();
        assert_eq!(c.title, "container.enderchest");
        assert_eq!(c.items[13], Some(stack("diamond", 4)));
        // A click's result reaches the inventory as the actions are taken in.
        g.player.chest.as_mut().unwrap().items[13] = None;
        g.player.chest.as_mut().unwrap().items[0] = Some(stack("cobblestone", 1));
        g.drain_container_actions();
        assert_eq!(g.player.ender_items[0], Some(stack("cobblestone", 1)));
        assert_eq!(g.player.ender_items[13], None);
        // Out of reach it closes; the lid shuts.
        g.ui.clear();
        g.entity.place(8.5, 64.0, 19.5, 0.0, 0.0);
        run_ticks(&mut g, 1);
        assert!(g.player.chest.is_none());
        assert_eq!(g.ui, [UiRequest::CloseScreen]);
        assert_eq!(g.chest_lids.get(&(8, 64, 10)).map_or(0, |l| l.players), 0);
        // Broken, it drops obsidian and spills nothing: the stacks stay
        // the player's, through death too.
        assert!(g.set_block(8, 64, 10, 0, 0));
        assert!(g.items.is_empty());
        g.respawn_at(8.5, 64.0, 8.5);
        assert_eq!(g.player.ender_items[0], Some(stack("cobblestone", 1)));
    }

    #[test]
    fn time_advances_with_the_daylight_cycle() {
        let mut g = game(GameType::Survival);
        let (t, d) = (g.total_time, g.day_time);
        g.tick(&TickInput::default());
        assert_eq!((g.total_time, g.day_time), (t + 1, d + 1));
        g.daylight_cycle = false;
        g.tick(&TickInput::default());
        assert_eq!((g.total_time, g.day_time), (t + 2, d + 1));
    }
}
