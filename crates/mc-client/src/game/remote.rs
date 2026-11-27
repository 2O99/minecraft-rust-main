//! The game against a server: `NetHandlerPlayClient` (what the server
//! sends), `EntityClientPlayerMP` (what the local player tells it) and the
//! network half of `PlayerControllerMP`.
//!
//! A multiplayer [`Game`] runs as a `WorldClient`. The server owns the
//! world: blocks change when a packet says so or when the client predicts
//! its own click, the other entities go where the server puts them, and
//! nothing only a server runs (block updates, drops, liquids, the weather
//! clock, food) runs here.

use super::{DamagedBlock, Game, TickInput};
use crate::entity::attributes::ATTACK_DAMAGE;
use crate::entity::falling::FallingBlock;
use crate::entity::item::ItemEntity;
use crate::entity::lightning::LightningBolt;
use crate::entity::other_player::{OtherPlayer, Rands};
use crate::entity::particle::CritTarget;
use crate::entity::player::{EYE_HEIGHT, InputState, PlayerEntity, Y_OFFSET};
use crate::entity::projectile::{Arrow, FishHook, Projectile, Target, Throwable, ThrownKind};
use crate::entity::{Entity, Events, WorldEvent, fresh_seed};
use crate::net::Connection;
use crate::player::{
    Capabilities, ChestWindow, ContainerAction, DispenserWindow, FurnaceWindow, GameType,
    MAX_HEALTH, PlayerState, Workbench,
};
use crate::scoreboard::{JavaException, Scoreboard};
use crate::servers::ServerData;
use crate::weather::WeatherState;
use crate::world_view::ClientWorld;
use mc_core::{JavaRandom, MathHelper, Vec3};
use mc_item::enchantment::{CreatureAttribute, living_modifier};
use mc_item::potion::{self, is_effect_instant, potion_color};
use mc_item::tool;
use mc_item::{ItemStack, item_by_id};
use mc_physics::movement::CollidingBoxes;
use mc_protocol::chat::Component;
use mc_protocol::play::{
    ChunkData, ClientPacket, EntityProperty, MetaValue, ServerPacket, Slot, WatchedObject,
    explosion_block,
};
use mc_world::Chunk;
use mc_world::block::shape::{self, HitType};
use mc_world::block::{VanillaBlocks, block_by_id};
use std::collections::HashMap;
use std::f32::consts::PI;

/// `Items.arrow`
const ARROW: u16 = 262;
/// `Items.potionitem`
const POTION: u16 = 373;
/// `Items.ender_eye`
const ENDER_EYE: u16 = 381;
/// `Enchantment.knockback.effectId`
const ENCH_KNOCKBACK: i16 = 19;
/// `Enchantment.infinity.effectId`
const ENCH_INFINITY: i16 = 51;

/// What the network asks of the screens and the chat.
#[derive(Debug, Clone, PartialEq)]
pub enum UiRequest {
    /// `GuiNewChat.printChatMessage`
    Chat(Component),
    /// `NetHandlerPlayClient.handleChat`: a chat packet, which CheatBreaker's
    /// Chat mod may ding for before `printChatMessage`.
    HandleChat(Component),
    /// `displayGuiScreen(new GuiDownloadTerrain(...))`
    DownloadTerrain,
    /// `displayGuiScreen(null)`: the terrain arrived, or the server closed
    /// the container the player had open.
    CloseScreen,
    /// `displayGUIWorkbench`: a `GuiCrafting` for this window replaces the
    /// screen showing (the player's `workbench` is already set).
    OpenWorkbench(u8),
    /// `displayGUIChest`: a `GuiChest` for this window replaces the screen
    /// showing (the player's `chest` is already set).
    OpenChest(u8),
    /// `func_146101_a` (`displayGUIFurnace`): a `GuiFurnace` for this window
    /// replaces the screen showing (the player's `furnace` is already set).
    OpenFurnace(u8),
    /// `func_146102_a` (`displayGUIDispenser`): a `GuiDispenser` for this
    /// window replaces the screen showing (the player's `dispenser` is
    /// already set).
    OpenDispenser(u8),
    /// `setDimensionAndSpawnPlayer`: a `GuiGameOver` showing closes.
    CloseGameOver,
    /// `/cb debug`
    ToggleDebug,
    /// `S3APacketTabComplete`: completions for the chat.
    TabComplete(Vec<String>),
    /// `NetHandlerPlayClient.onDisconnect`: the connection ended.
    Disconnected(Component),
}

/// `MinecraftServer.getPossibleCompletions` in a single-player game: no
/// server command is ported, so a command completes to nothing; otherwise
/// the last word completes to the names of the players that start with it
/// (`CommandBase.doesStringStartWith`), here only this one.
pub fn local_completions(text: &str, username: &str) -> Vec<String> {
    if text.starts_with('/') {
        return Vec::new();
    }
    let last = text.rsplit(' ').next().unwrap_or("");
    if username.to_lowercase().starts_with(&last.to_lowercase()) {
        vec![username.to_string()]
    } else {
        Vec::new()
    }
}

/// `S01PacketJoinGame`
#[derive(Debug, Clone, PartialEq)]
pub struct JoinGame {
    pub entity_id: i32,
    pub hardcore: bool,
    pub game_type: GameType,
    pub dimension: i32,
    pub difficulty: u8,
    pub max_players: u8,
    pub level_type: String,
}

/// What `EntityClientPlayerMP` last told the server.
#[derive(Debug, Clone, Default)]
struct Sent {
    /// `oldPosX`, `oldMinY`, `oldPosY`, `oldPosZ`
    old_pos_x: f64,
    old_min_y: f64,
    old_pos_y: f64,
    old_pos_z: f64,
    /// `oldRotationYaw`, `oldRotationPitch`
    old_yaw: f32,
    old_pitch: f32,
    /// `wasSneaking` (CheatBreaker's name for the sprint flag sent).
    was_sprinting: bool,
    /// `shouldStopSneaking` (the sneak flag sent).
    was_sneaking: bool,
    /// `ticksSinceMovePacket`
    ticks_since_move_packet: i32,
}

/// The connection to a server and what the client keeps of it.
pub struct Remote {
    conn: Connection,
    /// The server joined, for the disconnect screen's way back.
    pub server: ServerData,
    /// `Session.getUsername`
    pub username: String,
    pub uuid: String,
    /// `thePlayer.dimension`
    pub dimension: i32,
    /// `WorldInfo.isHardcoreModeEnabled`
    pub hardcore: bool,
    /// `WorldClient.difficultySetting`
    pub difficulty: u8,
    /// `currentServerMaxPlayers`
    pub max_players: u8,
    pub level_type: String,
    /// `EntityClientPlayerMP.func_142021_k`: the server's `MC|Brand`.
    pub server_brand: Option<String>,
    /// `WorldInfo.getSpawnX/Y/Z`
    pub spawn: (i32, i32, i32),
    /// `doneLoadingTerrain`
    done_loading_terrain: bool,
    /// `playerInfoList`: the tab list in the order names arrived, with
    /// their ping.
    pub player_list: Vec<(String, i16)>,
    /// `WorldClient.getScoreboard`: made with each `WorldClient` of
    /// `handleJoinGame`, kept through `handleRespawn`
    /// (`setWorldScoreboard`).
    pub scoreboard: Scoreboard,
    sent: Sent,
    /// `PlayerControllerMP.currentPlayerItem`
    current_player_item: usize,
    /// `EntityClientPlayerMP.hasSetHealth`
    has_set_health: bool,
    /// `Container.transactionID` of the player's own container.
    transaction_id: i16,
    /// `Container.transactionID` of the window the server opened (each
    /// new container counts from 0).
    window_transaction_id: i16,
    /// `RenderGlobal.damagedBlocks` of the other players, by breaker id,
    /// with the `cloudTickCounter` of their last update.
    pub damaged_blocks: HashMap<i32, (DamagedBlock, i32)>,
    /// `RenderGlobal.cloudTickCounter`
    cloud_tick_counter: i32,
    /// `NetHandlerPlayClient.avRandomizer`
    av_rand: JavaRandom,
    /// The `C15PacketClientSettings` last sent.
    last_settings: Option<ClientPacket>,
    /// `onDisconnect` has run.
    disconnected: bool,
    /// The withers and ender dragons the server spawned (`IBossDisplayData`),
    /// for the boss bar: `BossStatus` follows the last one.
    pub bosses: Vec<Boss>,
}

/// A wither or ender dragon (`IBossDisplayData`): `BossStatus.bossName`
/// and `healthScale`.
#[derive(Debug, Clone, PartialEq)]
pub struct Boss {
    pub entity_id: i32,
    /// `EntityList` id: 63 the dragon, 64 the wither.
    pub kind: u8,
    /// `func_145748_c_`: the custom name (watcher 10), else the entity's.
    pub name: String,
    /// `getHealth` (watcher 6).
    pub health: f32,
    pub max_health: f32,
}

impl Boss {
    /// A boss from `S0FPacketSpawnMob`, or `None` for any other mob.
    pub fn spawned(entity_id: i32, kind: u8, metadata: &[WatchedObject]) -> Option<Boss> {
        let (name, max_health) = match kind {
            63 => ("Ender Dragon", 200.0),
            64 => ("Wither", 300.0),
            _ => return None,
        };
        let mut b = Boss {
            entity_id,
            kind,
            name: name.to_string(),
            health: max_health,
            max_health,
        };
        b.update(metadata);
        Some(b)
    }

    /// `S1CPacketEntityMetadata`: the health and the custom name.
    pub fn update(&mut self, metadata: &[WatchedObject]) {
        for w in metadata {
            match (w.index, &w.value) {
                (6, MetaValue::Float(h)) => self.health = *h,
                (10, MetaValue::String(n)) if !n.is_empty() => self.name = n.clone(),
                _ => {}
            }
        }
    }

    /// `BossStatus.healthScale`.
    pub fn health_scale(&self) -> f32 {
        (self.health / self.max_health).clamp(0.0, 1.0)
    }
}

impl Remote {
    /// A connection the login left in the PLAY state.
    pub fn new(conn: Connection, server: ServerData, username: String, uuid: String) -> Self {
        Remote {
            conn,
            server,
            username,
            uuid,
            dimension: 0,
            hardcore: false,
            difficulty: 0,
            max_players: 20,
            level_type: "default".into(),
            server_brand: None,
            spawn: (8, 64, 8),
            done_loading_terrain: false,
            player_list: Vec::new(),
            scoreboard: Scoreboard::default(),
            sent: Sent::default(),
            current_player_item: 0,
            has_set_health: false,
            transaction_id: 0,
            window_transaction_id: 0,
            damaged_blocks: HashMap::new(),
            cloud_tick_counter: 0,
            av_rand: JavaRandom::new(fresh_seed()),
            last_settings: None,
            disconnected: false,
            bosses: Vec::new(),
        }
    }

    /// `addToSendQueue`
    pub fn send(&self, packet: ClientPacket) {
        self.conn.send(packet);
    }

    /// `NetworkManager.closeChannel`
    pub fn close(&mut self, reason: Component) {
        self.conn.close_channel(reason);
    }

    /// The reason `updateController` hands `onDisconnect`.
    fn exit_reason(&self) -> Component {
        self.conn
            .exit_message()
            .cloned()
            .unwrap_or_else(|| Component::text("Disconnected from server"))
    }

    /// Whether `onDisconnect` has run.
    pub fn disconnected(&self) -> bool {
        self.disconnected
    }

    /// Before the world exists: the first packet a server sends is
    /// `S01PacketJoinGame`. `Ok(None)` while it has not come, the reason
    /// when the connection ended first.
    pub fn await_join(&mut self) -> Result<Option<JoinGame>, Box<Component>> {
        while let Some(packet) = self.conn.receive() {
            if let ServerPacket::JoinGame {
                entity_id,
                hardcore,
                game_type,
                dimension,
                difficulty,
                max_players,
                level_type,
            } = packet
            {
                return Ok(Some(JoinGame {
                    entity_id,
                    hardcore,
                    game_type: GameType::from_id(game_type as i32),
                    dimension: dimension as i32,
                    difficulty,
                    max_players,
                    level_type,
                }));
            }
            // Nothing else can be handled before there is a world.
        }
        if self.conn.is_open() {
            Ok(None)
        } else {
            Err(Box::new(self.exit_reason()))
        }
    }
}

/// `PacketBuffer.readItemStackFromBuffer`: the stack a slot packet holds
/// (an item id this client doesn't know is left out).
pub fn slot_to_stack(slot: Option<Slot>) -> Option<ItemStack> {
    let s = slot?;
    if s.id < 0 {
        return None;
    }
    let item = item_by_id(s.id as u16)?;
    let mut stack = ItemStack::new(item, s.count as i32, s.damage as i32);
    stack.tag = s.tag;
    Some(stack)
}

/// `PacketBuffer.writeItemStackToBuffer`
pub fn stack_to_slot(s: &ItemStack) -> Slot {
    Slot {
        id: s.item.id as i16,
        count: s.size as i8,
        damage: s.damage as i16,
        tag: s.tag.clone(),
    }
}

/// A packed angle: `(float)(b * 360) / 256.0F`.
fn angle(b: i8) -> f32 {
    (b as i32 * 360) as f32 / 256.0
}

/// `Block.getBlockById`: an id no block has is air.
fn known_block(id: i32) -> u16 {
    if (1..4096).contains(&id) && block_by_id(id as u16).is_some() {
        id as u16
    } else {
        0
    }
}

/// `IChatComponent.Serializer.func_150699_a`; text that is not JSON shows
/// as it is.
fn parse_chat(json: &str) -> Component {
    Component::from_json_str(json).unwrap_or_else(|_| Component::text(json.to_string()))
}

/// A scoreboard handler that threw. In Java the exception leaves
/// `NetworkManager.processReceivedPackets` and ends the game with a crash
/// report; the port keeps what the handler changed before it and plays
/// on.
fn scoreboard_threw(handler: &str, result: Result<(), JavaException>) {
    if let Err(e) = result {
        tracing::warn!("{handler}: {e}");
    }
}

/// `MathHelper.randomFloatClamp`
fn random_float_clamp(r: &mut JavaRandom, min: f32, max: f32) -> f32 {
    if min >= max {
        min
    } else {
        r.next_float() * (max - min) + min
    }
}

/// `C13PacketPlayerAbilities(capabilities)`
fn abilities_packet(c: &Capabilities) -> ClientPacket {
    ClientPacket::PlayerAbilities {
        invulnerable: c.invulnerable,
        flying: c.flying,
        allow_flying: c.may_fly,
        creative: c.instabuild,
        fly_speed: c.fly_speed,
        walk_speed: c.walk_speed,
    }
}

/// A red `ChatComponentTranslation`.
fn red(key: &str) -> Component {
    let mut c = Component::translate(key, vec![]);
    c.style.color = Some('c');
    c
}

/// An entity `WorldClient.getEntityByID` found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EntityRef {
    Local,
    Player(usize),
    Item(usize),
    Falling(usize),
    Projectile(usize),
}

impl Game {
    /// `NetHandlerPlayClient.handleJoinGame`: the world of a server just
    /// joined. `colormaps` is any world whose colour maps the new one
    /// takes; `settings` is the `C15PacketClientSettings` of the options.
    pub fn new_remote(
        colormaps: &ClientWorld,
        remote: Remote,
        join: JoinGame,
        settings: ClientPacket,
    ) -> Game {
        let mut g = Game::new(
            colormaps.emptied().into_remote(),
            PlayerState::new(GameType::Survival),
            PlayerEntity::new(),
            0,
            0,
        );
        g.env.remote = true;
        g.env.v1_8 = remote.conn.is_1_8();
        g.remote = Some(Box::new(remote));
        // There is no client player until the join makes one.
        g.skin_requests.clear();
        g.handle_join_game(join);
        // gameSettings.sendSettingsToServer, then the client's brand.
        g.send_settings(settings);
        g.send(ClientPacket::CustomPayload {
            channel: "MC|Brand".into(),
            data: b"vanilla".to_vec(),
        });
        g
    }

    /// Whether this is a server's world.
    pub fn is_remote(&self) -> bool {
        self.remote.is_some()
    }

    /// `NetHandlerPlayClient.addToSendQueue`; nothing in a single-player
    /// game.
    pub fn send(&self, packet: ClientPacket) {
        if let Some(r) = &self.remote {
            r.send(packet);
        }
    }

    /// `GameSettings.sendSettingsToServer`, when the options changed since
    /// the last time.
    pub fn send_settings(&mut self, settings: ClientPacket) {
        match self.remote.as_mut() {
            Some(r) => {
                if r.last_settings.as_ref() != Some(&settings) {
                    r.send(settings.clone());
                    r.last_settings = Some(settings);
                }
            }
            None => {
                // The integrated server's EntityPlayerMP.func_147100_a:
                // setHideCape(1, !showCape), which its tracker sends back.
                if let ClientPacket::ClientSettings { show_cape, .. } = settings {
                    let flags = self.entity.player_flags;
                    self.entity.player_flags = crate::entity::set_hide_cape(flags, !show_cape);
                }
            }
        }
    }

    /// `NetworkManager.closeChannel(new ChatComponentText("Quitting"))`:
    /// the player left.
    pub fn quit(&mut self) {
        // A single-player world is saved with what an open chest's,
        // furnace's or dispenser's window holds.
        self.sync_open_chest();
        self.sync_open_furnace();
        self.sync_open_dispenser();
        if let Some(r) = self.remote.as_mut() {
            r.close(Component::text("Quitting"));
            r.disconnected = true;
        }
    }

    /// `PlayerControllerMP.setGameType`
    fn set_game_type(&mut self, game_type: GameType) {
        self.player.game_type = game_type;
        self.player.abilities.configure(game_type);
    }

    /// `handleJoinGame`: a new `PlayerControllerMP` and `WorldClient`, the
    /// player created at its spawn, and the download screen.
    fn handle_join_game(&mut self, join: JoinGame) {
        // new PlayerControllerMP: survival until setGameType.
        self.controller = super::Controller {
            current_block: (-1, -1, -1),
            ..Default::default()
        };
        self.player.game_type = GameType::Survival;
        if let Some(r) = self.remote.as_mut() {
            r.current_player_item = 0;
            r.dimension = join.dimension;
            r.hardcore = join.hardcore;
            r.difficulty = join.difficulty;
            r.max_players = join.max_players;
            r.level_type = join.level_type.clone();
            r.done_loading_terrain = false;
            // The new WorldClient's own Scoreboard.
            r.scoreboard = Scoreboard::default();
        }
        self.load_world(join.difficulty);
        self.spawn_remote_player();
        self.entity.e.entity_id = join.entity_id;
        self.ui.push(UiRequest::DownloadTerrain);
        self.set_game_type(join.game_type);
    }

    /// `Minecraft.loadWorld` with a new `WorldClient`: no chunks, no
    /// entities, no effects, spawn at (8, 64, 8).
    fn load_world(&mut self, difficulty: u8) {
        self.world = self.world.emptied();
        self.env.difficulty = difficulty as u32;
        self.clear_world_entities();
        self.weather = WeatherState::default();
        self.daylight_cycle = true;
        self.total_time = 0;
        self.day_time = 0;
        self.last_lightning_bolt = 0;
        if let Some(r) = self.remote.as_mut() {
            r.spawn = (8, 64, 8);
        }
    }

    /// Everything the old world held.
    fn clear_world_entities(&mut self) {
        self.players.clear();
        self.items.clear();
        self.falling.clear();
        self.holograms.clear();
        self.projectiles.clear();
        self.bolts.clear();
        self.effects.clear();
        self.damaged_block = None;
        self.mouse_over = None;
        self.mouse_over_none = false;
        self.pointed_entity = None;
        if let Some(r) = self.remote.as_mut() {
            r.damaged_blocks.clear();
        }
    }

    /// `PlayerControllerMP.func_147493_a`, `flipPlayer`,
    /// `preparePlayerToSpawn` and `setPlayerCapabilities`: a new
    /// `EntityClientPlayerMP` at the world's spawn, facing north.
    fn spawn_remote_player(&mut self) {
        let game_type = self.player.game_type;
        self.player = PlayerState::new(game_type);
        self.entity = PlayerEntity::new();
        self.skin_requests.push(super::SkinRequest::Local);
        let (sx, sy, sz) = self.remote.as_ref().map_or((8, 64, 8), |r| r.spawn);
        // The EntityPlayer constructor: setLocationAndAngles(spawn + 0.5,
        // spawn y + 1, ...).
        self.entity
            .place(sx as f64 + 0.5, (sy + 1) as f64, sz as f64 + 0.5, 0.0, 0.0);
        self.prepare_player_to_spawn();
        // flipPlayer
        self.entity.e.rotation_yaw = -180.0;
        if let Some(r) = self.remote.as_mut() {
            r.sent = Sent::default();
            r.has_set_health = false;
        }
        self.client_health = self.player.health;
        self.client_hurt_resistant_time = 0;
    }

    /// `EntityPlayer.preparePlayerToSpawn`: the player rises out of any
    /// block it is inside, stops, looks level and has full health.
    fn prepare_player_to_spawn(&mut self) {
        let e = &mut self.entity.e;
        e.y_offset = Y_OFFSET;
        e.set_size(0.6, 1.8);
        while e.pos_y > 0.0 {
            e.set_position(e.pos_x, e.pos_y, e.pos_z);
            let mut boxes = CollidingBoxes::new();
            shape::colliding_boxes(&self.world, &e.bounding_box, &mut boxes);
            if boxes.is_empty() {
                break;
            }
            e.pos_y += 1.0;
        }
        e.motion_x = 0.0;
        e.motion_y = 0.0;
        e.motion_z = 0.0;
        e.rotation_pitch = 0.0;
        self.player.health = MAX_HEALTH;
        self.entity.death_time = 0;
    }

    /// `handleRespawn`: a new world when the dimension changes, then a new
    /// player in it (`setDimensionAndSpawnPlayer`).
    fn handle_respawn(
        &mut self,
        dimension: i32,
        difficulty: u8,
        game_type: u8,
        level_type: String,
    ) {
        let changed = self
            .remote
            .as_ref()
            .is_some_and(|r| r.dimension != dimension);
        if let Some(r) = self.remote.as_mut() {
            r.bosses.clear();
        }
        if changed {
            if let Some(r) = self.remote.as_mut() {
                r.done_loading_terrain = false;
                r.difficulty = difficulty;
                r.level_type = level_type;
            }
            self.load_world(difficulty);
            // loadWorld keeps the player and prepares it again.
            self.prepare_player_to_spawn();
            if let Some(r) = self.remote.as_mut() {
                r.dimension = dimension;
            }
            self.ui.push(UiRequest::DownloadTerrain);
        }
        self.set_dimension_and_spawn_player();
        self.set_game_type(GameType::from_id(game_type as i32));
    }

    /// `Minecraft.setDimensionAndSpawnPlayer`: the dead entities go, and
    /// a new player with the old one's id takes its place at (8, 64, 8).
    fn set_dimension_and_spawn_player(&mut self) {
        if let Some(r) = self.remote.as_mut() {
            r.spawn = (8, 64, 8);
        }
        // WorldClient.removeAllEntities only drops the dead ones.
        self.players.retain(|p| !p.e.is_dead);
        self.items.retain(|i| !i.e.is_dead);
        self.falling.retain(|f| !f.e.is_dead);
        self.projectiles.retain(|p| !p.entity().is_dead);
        let id = self.entity.e.entity_id;
        self.spawn_remote_player();
        self.entity.e.entity_id = id;
        // setPlayerCapabilities with the controller's game type.
        let g = self.player.game_type;
        self.player.abilities.configure(g);
        self.ui.push(UiRequest::CloseGameOver);
    }

    // --- Packets --------------------------------------------------------

    /// `PlayerControllerMP.updateController` after `syncCurrentPlayItem`:
    /// the packets that arrived (at most 1001 a tick), or `onDisconnect`
    /// once the connection has ended.
    fn process_received_packets(&mut self) {
        let Some(r) = self.remote.as_mut() else {
            return;
        };
        if r.disconnected {
            return;
        }
        if !r.conn.is_open() {
            r.disconnected = true;
            let reason = r.exit_reason();
            self.ui.push(UiRequest::Disconnected(reason));
            return;
        }
        for _ in 0..=1000 {
            let Some(packet) = self.remote.as_mut().and_then(|r| r.conn.receive()) else {
                break;
            };
            self.handle_packet(packet);
            if self.remote.as_ref().is_none_or(|r| r.disconnected) {
                break;
            }
        }
    }

    /// HitFix (`GlobalSettings.hitFix`): `processReceivedPackets` outside
    /// `runTick`, which `Minecraft.runGameLoop` calls before each tick and
    /// once a frame after them, as the HitFix mod does on Forge's
    /// `ClientTickEvent` and `RenderTickEvent` (START): the packets that
    /// came in are handled within the frame they arrive in, 1.8.9's timing,
    /// instead of waiting up to a tick for `updateController`. Only an open
    /// connection is drained (`isChannelOpen`); one that closed is left to
    /// the tick, which reports it. Whether anything was drained.
    pub fn drain_packets(&mut self) -> bool {
        let open = match self.remote.as_mut() {
            Some(r) if !r.disconnected => r.conn.is_open(),
            _ => false,
        };
        if open {
            self.process_received_packets();
        }
        open
    }

    /// The handler of each `INetHandlerPlayClient` packet.
    fn handle_packet(&mut self, packet: ServerPacket) {
        use ServerPacket as P;
        match packet {
            // The reader thread answers keep-alives and kicks itself.
            P::KeepAlive { .. } | P::Disconnect { .. } => {}
            P::JoinGame {
                entity_id,
                hardcore,
                game_type,
                dimension,
                difficulty,
                max_players,
                level_type,
            } => {
                self.handle_join_game(JoinGame {
                    entity_id,
                    hardcore,
                    game_type: GameType::from_id(game_type as i32),
                    dimension: dimension as i32,
                    difficulty,
                    max_players,
                    level_type,
                });
                if let Some(s) = self.remote.as_mut().and_then(|r| r.last_settings.take()) {
                    self.send_settings(s);
                }
                self.send(ClientPacket::CustomPayload {
                    channel: "MC|Brand".into(),
                    data: b"vanilla".to_vec(),
                });
            }
            P::Chat { json } => self.ui.push(UiRequest::HandleChat(parse_chat(&json))),
            P::TabComplete { matches } => self.ui.push(UiRequest::TabComplete(matches)),
            P::TimeUpdate {
                total_time,
                day_time,
            } => {
                self.total_time = total_time;
                // WorldClient.setWorldTime: a negative time stops the clock.
                if day_time < 0 {
                    self.day_time = -day_time;
                    self.daylight_cycle = false;
                } else {
                    self.day_time = day_time;
                    self.daylight_cycle = true;
                }
            }
            P::EntityEquipment {
                entity_id,
                slot,
                item,
            } => {
                let stack = slot_to_stack(item);
                match self.find_entity(entity_id) {
                    Some(EntityRef::Player(i)) => {
                        self.players[i].set_current_item_or_armor(slot, stack);
                    }
                    Some(EntityRef::Local) => {
                        // EntityPlayer.setCurrentItemOrArmor
                        let inv = &mut self.player.inventory;
                        if slot == 0 {
                            inv.main[inv.current] = stack;
                        } else if (1..=4).contains(&slot) {
                            inv.armor[slot as usize - 1] = stack;
                        }
                    }
                    _ => {}
                }
            }
            P::SpawnPosition { x, y, z } => {
                if let Some(r) = self.remote.as_mut() {
                    r.spawn = (x, y, z);
                }
            }
            P::UpdateHealth {
                health,
                food,
                saturation,
            } => {
                let first = self.remote.as_mut().is_some_and(|r| {
                    let first = !r.has_set_health;
                    r.has_set_health = true;
                    first
                });
                self.entity
                    .set_player_sp_health(&mut self.player, health, first);
                self.player.food.level = food;
                self.player.food.saturation = saturation;
            }
            P::Respawn {
                dimension,
                difficulty,
                game_type,
                level_type,
            } => self.handle_respawn(dimension, difficulty, game_type, level_type),
            P::PlayerPosLook {
                x,
                y,
                z,
                yaw,
                pitch,
                on_ground,
            } => self.handle_player_pos_look(x, y, z, yaw, pitch, on_ground),
            P::HeldItemChange { slot } => {
                if (0..9).contains(&slot) {
                    self.player.inventory.current = slot as usize;
                }
            }
            P::Animation { entity_id, kind } => self.handle_animation(entity_id, kind),
            P::SpawnPlayer {
                entity_id,
                uuid,
                name,
                properties,
                x,
                y,
                z,
                yaw,
                pitch,
                current_item,
                metadata,
            } => {
                // new EntityOtherPlayerMP(world, profile): the skin manager
                // looks the profile's textures up.
                let profile = crate::skins::GameProfile {
                    id: crate::session::undashed_uuid(&uuid),
                    name: name.clone(),
                    properties: properties
                        .into_iter()
                        .map(|(name, value, signature)| crate::skins::Property {
                            name,
                            value,
                            signature: Some(signature),
                        })
                        .collect(),
                };
                self.skin_requests
                    .push(super::SkinRequest::Other { entity_id, profile });
                let mut p = OtherPlayer::new(entity_id, name);
                // The raw fixed-point position lands in prevPos and
                // lastTickPos (a vanilla slip setPositionAndRotation only
                // half covers).
                p.e.server_pos = [x, y, z];
                p.e.last_tick_pos_x = x as f64;
                p.e.last_tick_pos_y = y as f64;
                p.e.last_tick_pos_z = z as f64;
                p.state.inventory.main[0] = if current_item == 0 {
                    None
                } else {
                    item_by_id(current_item as u16).map(|i| ItemStack::new(i, 1, 0))
                };
                p.e.set_position_and_rotation(
                    x as f64 / 32.0,
                    y as f64 / 32.0,
                    z as f64 / 32.0,
                    angle(yaw),
                    angle(pitch),
                );
                self.remove_entity_by_id(entity_id);
                self.players.push(p);
                let i = self.players.len() - 1;
                self.apply_metadata(EntityRef::Player(i), metadata);
            }
            P::CollectItem { collected_id, .. } => {
                if self.find_entity(collected_id).is_some() {
                    // playSoundAtEntity("random.pop" / "random.orb"): silent
                    // on a client world; the server sends the sound.
                    let r = &mut self.remote.as_mut().expect("remote").av_rand;
                    let _ = r.next_float();
                    let _ = r.next_float();
                    // EntityPickupFX (the item flying to the collector) is
                    // not ported.
                    self.remove_entity_by_id(collected_id);
                }
            }
            P::SpawnObject {
                entity_id,
                kind,
                x,
                y,
                z,
                pitch,
                yaw,
                data,
                speed,
            } => self.handle_spawn_object(entity_id, kind, (x, y, z), pitch, yaw, data, speed),
            P::EntityVelocity {
                entity_id,
                vx,
                vy,
                vz,
            } => {
                if let Some(r) = self.find_entity(entity_id) {
                    self.set_velocity(
                        r,
                        vx as f64 / 8000.0,
                        vy as f64 / 8000.0,
                        vz as f64 / 8000.0,
                    );
                }
            }
            P::SpawnMob {
                entity_id,
                kind,
                metadata,
                x,
                y,
                z,
                ..
            } => {
                if kind == crate::entity::hologram::KIND {
                    self.holograms.retain(|h| h.entity_id != entity_id);
                    self.holograms.push(crate::entity::hologram::Hologram::new(
                        entity_id,
                        [x, y, z],
                        &metadata,
                    ));
                    return;
                }
                if let Some(b) = Boss::spawned(entity_id, kind, &metadata)
                    && let Some(r) = self.remote.as_mut()
                {
                    r.bosses.retain(|o| o.entity_id != entity_id);
                    r.bosses.push(b);
                }
            }
            P::DestroyEntities { ids } => {
                if let Some(r) = self.remote.as_mut() {
                    r.bosses.retain(|b| !ids.contains(&b.entity_id));
                }
                for id in ids {
                    self.remove_entity_by_id(id);
                }
            }
            P::Entity { entity_id } => self.move_entity(entity_id, (0, 0, 0), None),
            P::EntityRelMove {
                entity_id,
                dx,
                dy,
                dz,
            } => self.move_entity(entity_id, (dx, dy, dz), None),
            P::EntityLook {
                entity_id,
                yaw,
                pitch,
            } => self.move_entity(entity_id, (0, 0, 0), Some((yaw, pitch))),
            P::EntityLookMove {
                entity_id,
                dx,
                dy,
                dz,
                yaw,
                pitch,
            } => self.move_entity(entity_id, (dx, dy, dz), Some((yaw, pitch))),
            P::EntityTeleport {
                entity_id,
                x,
                y,
                z,
                yaw,
                pitch,
            } => self.teleport_entity(entity_id, (x, y, z), yaw, pitch),
            P::EntityHeadLook { entity_id, yaw } => match self.find_entity(entity_id) {
                Some(EntityRef::Player(i)) => self.players[i].rotation_yaw_head = angle(yaw),
                Some(EntityRef::Local) => self.entity.rotation_yaw_head = angle(yaw),
                _ => {}
            },
            P::EntityStatus { entity_id, status } => self.handle_entity_status(entity_id, status),
            P::EntityMetadata {
                entity_id,
                metadata,
            } => {
                if let Some(b) = self
                    .remote
                    .as_mut()
                    .and_then(|r| r.bosses.iter_mut().find(|b| b.entity_id == entity_id))
                {
                    b.update(&metadata);
                }
                if let Some(h) = self.holograms.iter_mut().find(|h| h.entity_id == entity_id) {
                    h.update(&metadata);
                } else if let Some(r) = self.find_entity(entity_id) {
                    self.apply_metadata(r, metadata);
                }
            }
            P::SetExperience { bar, level, total } => {
                self.player.xp_progress = bar;
                self.player.xp_level = level;
                self.player.xp_total = total;
            }
            P::ChunkData(c) => self.handle_chunk_data(c),
            P::MapChunkBulk { chunks, .. } => {
                for mut c in chunks {
                    c.full = true;
                    self.load_chunk(c);
                }
            }
            P::MultiBlockChange {
                chunk_x,
                chunk_z,
                records,
            } => {
                for rec in records {
                    self.world.set_block(
                        chunk_x * 16 + rec.x as i32,
                        rec.y as i32,
                        chunk_z * 16 + rec.z as i32,
                        known_block(rec.block),
                        rec.meta,
                    );
                }
            }
            P::BlockChange {
                x,
                y,
                z,
                block,
                meta,
            } => {
                self.world.set_block(x, y, z, known_block(block), meta);
            }
            P::BlockBreakAnim {
                breaker_id,
                x,
                y,
                z,
                stage,
            } => self.destroy_block_partially(breaker_id, x, y, z, stage as i32),
            P::Explosion {
                x,
                y,
                z,
                radius,
                records,
                push,
            } => self.handle_explosion(x, y, z, radius, &records, push),
            P::Effect {
                kind,
                x,
                y,
                z,
                data,
                global,
            } => {
                if global {
                    self.broadcast_sound(kind, x, y, z);
                } else {
                    self.play_aux_sfx(kind, x, y, z, data);
                }
            }
            P::SoundEffect {
                name,
                x,
                y,
                z,
                volume,
                pitch,
            } => {
                let at = |v: i32| (v as f32 / 8.0) as f64;
                self.events
                    .sound(&name, at(x), at(y), at(z), volume, pitch as f32 / 63.0);
            }
            P::Particles {
                name,
                x,
                y,
                z,
                ox,
                oy,
                oz,
                speed,
                count,
            } => {
                let pos = [x as f64, y as f64, z as f64];
                if count == 0 {
                    let motion = [
                        (speed * ox) as f64,
                        (speed * oy) as f64,
                        (speed * oz) as f64,
                    ];
                    self.spawn_particle(&name, pos, motion);
                } else {
                    for _ in 0..count {
                        let r = &mut self.remote.as_mut().expect("remote").av_rand;
                        let dx = r.next_gaussian() * ox as f64;
                        let dy = r.next_gaussian() * oy as f64;
                        let dz = r.next_gaussian() * oz as f64;
                        let mx = r.next_gaussian() * speed as f64;
                        let my = r.next_gaussian() * speed as f64;
                        let mz = r.next_gaussian() * speed as f64;
                        self.spawn_particle(
                            &name,
                            [pos[0] + dx, pos[1] + dy, pos[2] + dz],
                            [mx, my, mz],
                        );
                    }
                }
            }
            P::ChangeGameState { reason, value } => self.handle_change_game_state(reason, value),
            // A bolt is never looked up by its id again.
            P::SpawnGlobalEntity { kind, x, y, z, .. } => {
                if kind == 1 {
                    self.bolts.push(LightningBolt::new(
                        x as f64 / 32.0,
                        y as f64 / 32.0,
                        z as f64 / 32.0,
                    ));
                }
            }
            P::OpenWindow {
                window_id,
                inventory_type,
                title,
                slot_count,
                use_title,
                ..
            } => match inventory_type {
                0 => self.open_remote_chest(window_id, title, slot_count as usize, use_title),
                1 => self.open_remote_workbench(window_id),
                2 => self.open_remote_furnace(window_id, title, use_title),
                3 | 10 => {
                    let dropper = inventory_type == 10;
                    self.open_remote_dispenser(window_id, dropper, title, use_title)
                }
                // The other container screens are not ported: the window
                // is closed again at once, so the server stops waiting on
                // it.
                _ => self.send(ClientPacket::CloseWindow { window_id }),
            },
            P::CloseWindow { .. } => {
                // closeScreenNoPacket, whatever the window: the cursor
                // empties, openContainer is the player's own again and the
                // screen closes (the client's container throws nothing).
                self.player.inventory.cursor = None;
                self.player.workbench = None;
                self.player.chest = None;
                self.player.furnace = None;
                self.player.dispenser = None;
                self.ui.push(UiRequest::CloseScreen);
            }
            P::WindowProperty {
                window_id,
                property,
                value,
            } => self.handle_window_property(window_id, property, value),
            P::BlockAction {
                x,
                y,
                z,
                event_id,
                event_param,
                block,
            } => self.chest_block_event(x, y, z, block, event_id, event_param),
            P::SetSlot {
                window_id,
                slot,
                item,
            } => self.handle_set_slot(window_id, slot, slot_to_stack(item)),
            P::WindowItems { window_id, items } => {
                // putStacksInSlots on inventoryContainer or openContainer.
                let open = self.player.open_window_id();
                if window_id == 0 || window_id == open {
                    for (i, item) in items.into_iter().enumerate() {
                        self.put_window_slot(window_id, i as i16, slot_to_stack(item));
                    }
                }
            }
            P::ConfirmTransaction {
                window_id,
                action,
                accepted,
            } => {
                // handleConfirmTransaction: inventoryContainer or the open
                // window.
                let known = window_id == 0 || window_id as u8 == self.player.open_window_id();
                if known && !accepted {
                    self.send(ClientPacket::ConfirmTransaction {
                        window_id: window_id as u8,
                        action,
                        accepted: true,
                    });
                }
            }
            P::PlayerListItem { name, online, ping } => {
                if let Some(r) = self.remote.as_mut() {
                    let at = r.player_list.iter().position(|(n, _)| *n == name);
                    match (at, online) {
                        (None, true) => r.player_list.push((name, ping)),
                        (Some(i), true) => r.player_list[i].1 = ping,
                        (Some(i), false) => {
                            r.player_list.remove(i);
                        }
                        (None, false) => {}
                    }
                }
            }
            P::PlayerAbilities {
                invulnerable,
                flying,
                allow_flying,
                creative,
                fly_speed,
                walk_speed,
            } => {
                let a = &mut self.player.abilities;
                a.flying = flying;
                a.instabuild = creative;
                a.invulnerable = invulnerable;
                a.may_fly = allow_flying;
                a.fly_speed = fly_speed;
                a.walk_speed = walk_speed;
            }
            P::CustomPayload { channel, data } if channel == "MC|Brand" => {
                if let Some(r) = self.remote.as_mut() {
                    r.server_brand = Some(String::from_utf8_lossy(&data).into_owned());
                }
            }
            // handleEntityEffect: the client player's effects (another
            // entity's are not kept).
            P::EntityEffect {
                entity_id,
                effect_id,
                amplifier,
                duration,
            } => {
                if matches!(self.find_entity(entity_id), Some(EntityRef::Local))
                    && mc_item::potion::by_id(effect_id as i32).is_some()
                {
                    let mut e = mc_item::potion::PotionEffect::new(
                        effect_id as u8,
                        duration as i32,
                        amplifier as i32,
                    );
                    e.duration_max = duration == 32767;
                    self.entity.add_potion_effect(&mut self.player, e, true);
                }
            }
            P::RemoveEntityEffect {
                entity_id,
                effect_id,
            } => {
                if matches!(self.find_entity(entity_id), Some(EntityRef::Local)) {
                    self.entity
                        .remove_potion_effect_client(&mut self.player, effect_id);
                }
            }
            P::EntityProperties {
                entity_id,
                properties,
            } => {
                if matches!(self.find_entity(entity_id), Some(EntityRef::Local)) {
                    self.handle_entity_properties(properties);
                }
            }
            P::ScoreboardObjective {
                name,
                display_name,
                action,
            } => {
                if let Some(r) = self.remote.as_mut() {
                    let done = r.scoreboard.handle_objective(&name, &display_name, action);
                    scoreboard_threw("handleScoreboardObjective", done);
                }
            }
            P::UpdateScore {
                player,
                action,
                objective,
                value,
            } => {
                if let Some(r) = self.remote.as_mut() {
                    r.scoreboard
                        .handle_score(&player, action, &objective, value);
                }
            }
            P::DisplayScoreboard {
                position,
                objective,
            } => {
                if let Some(r) = self.remote.as_mut() {
                    let done = r.scoreboard.handle_display(position, &objective);
                    scoreboard_threw("handleDisplayScoreboard", done);
                }
            }
            P::Teams {
                name,
                mode,
                display_name,
                prefix,
                suffix,
                friendly_flags,
                players,
            } => {
                if let Some(r) = self.remote.as_mut() {
                    let done = r.scoreboard.handle_team(
                        &name,
                        mode,
                        &display_name,
                        &prefix,
                        &suffix,
                        friendly_flags,
                        &players,
                    );
                    scoreboard_threw("handleTeams", done);
                }
            }
            // Mobs, paintings, experience orbs, vehicles, other entities'
            // effects and attributes, signs, maps, tile entities,
            // statistics and tab completion are not ported.
            _ => {}
        }
    }

    /// `thePlayer.sendQueue`'s `playerInfoList` (names and
    /// `responseTime`s) and `currentServerMaxPlayers`. In single player
    /// the integrated server's list holds the player alone, with the ping
    /// of 0 `ServerConfigurationManager.playerLoggedIn` sent, out of its 8
    /// slots; its later ping updates are not modelled.
    pub fn player_info_list(&self) -> (Vec<(String, i16)>, i32) {
        match &self.remote {
            Some(r) => (r.player_list.clone(), i32::from(r.max_players)),
            None => (vec![(self.username.clone(), 0)], 8),
        }
    }

    /// `theWorld.getScoreboard()`, taken out for the HUD (whose tab list
    /// adds scores to it, as `func_96529_a` does) while the screen context
    /// borrows the game; [`Game::put_scoreboard`] puts it back. A single
    /// player world's is empty: the integrated server's `scoreboard.dat`
    /// is not ported.
    pub fn take_scoreboard(&mut self) -> Scoreboard {
        self.remote
            .as_mut()
            .map(|r| std::mem::take(&mut r.scoreboard))
            .unwrap_or_default()
    }

    /// Put back what [`Game::take_scoreboard`] took.
    pub fn put_scoreboard(&mut self, scoreboard: Scoreboard) {
        if let Some(r) = self.remote.as_mut() {
            r.scoreboard = scoreboard;
        }
    }

    /// `handlePlayerPosLook`: the server moves the player and hears back
    /// where it now is; the first one ends the terrain download.
    fn handle_player_pos_look(
        &mut self,
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
        on_ground: bool,
    ) {
        let e = &mut self.entity.e;
        e.y_size = 0.0;
        e.motion_x = 0.0;
        e.motion_y = 0.0;
        e.motion_z = 0.0;
        e.set_position_and_rotation(x, y, z, yaw, pitch);
        let reply = ClientPacket::PlayerPosLook {
            x: e.pos_x,
            y: e.bounding_box.min_y,
            stance: e.pos_y,
            z: e.pos_z,
            yaw,
            pitch,
            on_ground,
        };
        self.send(reply);
        let first = self.remote.as_mut().is_some_and(|r| {
            let first = !r.done_loading_terrain;
            r.done_loading_terrain = true;
            first
        });
        if first {
            let e = &mut self.entity.e;
            e.prev_pos_x = e.pos_x;
            e.prev_pos_y = e.pos_y;
            e.prev_pos_z = e.pos_z;
            self.ui.push(UiRequest::CloseScreen);
        }
    }

    /// `WorldClient.getEntityByID`
    fn find_entity(&self, id: i32) -> Option<EntityRef> {
        if id == self.entity.e.entity_id {
            return Some(EntityRef::Local);
        }
        if let Some(i) = self
            .players
            .iter()
            .position(|p| p.e.entity_id == id && !p.e.is_dead)
        {
            return Some(EntityRef::Player(i));
        }
        if let Some(i) = self
            .items
            .iter()
            .position(|p| p.e.entity_id == id && !p.e.is_dead)
        {
            return Some(EntityRef::Item(i));
        }
        if let Some(i) = self
            .falling
            .iter()
            .position(|p| p.e.entity_id == id && !p.e.is_dead)
        {
            return Some(EntityRef::Falling(i));
        }
        self.projectiles
            .iter()
            .position(|p| p.entity().entity_id == id && !p.entity().is_dead)
            .map(EntityRef::Projectile)
    }

    /// Run `f` on an entity, with the world beside it.
    fn with_entity<R>(
        &mut self,
        r: EntityRef,
        f: impl FnOnce(&mut Entity, &ClientWorld) -> R,
    ) -> R {
        let world = &self.world;
        let e = match r {
            EntityRef::Local => &mut self.entity.e,
            EntityRef::Player(i) => &mut self.players[i].e,
            EntityRef::Item(i) => &mut self.items[i].e,
            EntityRef::Falling(i) => &mut self.falling[i].e,
            EntityRef::Projectile(i) => self.projectiles[i].entity_mut(),
        };
        f(e, world)
    }

    /// `Entity.setVelocity`, as each class overrides it.
    fn set_velocity(&mut self, r: EntityRef, x: f64, y: f64, z: f64) {
        match r {
            EntityRef::Projectile(i) => self.projectiles[i].set_velocity(x, y, z),
            _ => self.with_entity(r, |e, _| e.set_velocity(x, y, z)),
        }
    }

    /// `WorldClient.removeEntityFromWorld`. The local player is never in
    /// the id table this looks in.
    fn remove_entity_by_id(&mut self, id: i32) {
        self.players.retain(|p| p.e.entity_id != id);
        self.items.retain(|p| p.e.entity_id != id);
        self.falling.retain(|p| p.e.entity_id != id);
        self.holograms.retain(|h| h.entity_id != id);
        self.projectiles.retain(|p| p.entity().entity_id != id);
        if self.pointed_entity == Some(id) {
            self.pointed_entity = None;
        }
    }

    /// Whether an id names a player (`instanceof EntityPlayer`; the only
    /// living entities a client world holds here).
    fn is_player_id(&self, id: i32) -> bool {
        matches!(
            self.find_entity(id),
            Some(EntityRef::Local | EntityRef::Player(_))
        )
    }

    /// `handleSpawnObject` for the objects ported: dropped items, falling
    /// blocks, arrows, thrown items and fishing hooks.
    #[allow(clippy::too_many_arguments)]
    fn handle_spawn_object(
        &mut self,
        id: i32,
        kind: i8,
        (x, y, z): (i32, i32, i32),
        pitch: i8,
        yaw: i8,
        data: i32,
        speed: Option<(i16, i16, i16)>,
    ) {
        let (px, py, pz) = (x as f64 / 32.0, y as f64 / 32.0, z as f64 / 32.0);
        let mut data = data;
        let thrown = |kind| Projectile::Thrown(Throwable::new(px, py, pz, kind));
        let projectile = match kind {
            // EntityFishHook, for a player only; func_149002_g(0).
            90 => {
                let angler = data;
                data = 0;
                if !self.is_player_id(angler) {
                    return;
                }
                Some(Projectile::FishHook(FishHook::new(px, py, pz, angler)))
            }
            60 => Some(Projectile::Arrow(Arrow::new(px, py, pz))),
            61 => Some(thrown(ThrownKind::Snowball)),
            62 => Some(thrown(ThrownKind::Egg)),
            65 => Some(thrown(ThrownKind::EnderPearl)),
            73 => {
                let potion = thrown(ThrownKind::Potion(data));
                data = 0;
                Some(potion)
            }
            75 => {
                data = 0;
                Some(thrown(ThrownKind::ExpBottle))
            }
            _ => None,
        };
        let r = if let Some(p) = projectile {
            self.remove_entity_by_id(id);
            self.projectiles.push(p);
            EntityRef::Projectile(self.projectiles.len() - 1)
        } else {
            match kind {
                2 => {
                    self.remove_entity_by_id(id);
                    self.items.push(ItemEntity::new_client(px, py, pz));
                    EntityRef::Item(self.items.len() - 1)
                }
                70 => {
                    let block = known_block(data & 65535);
                    let mut f = FallingBlock::new(px, py, pz, block, (data >> 16) as u8);
                    f.client = true;
                    self.remove_entity_by_id(id);
                    self.falling.push(f);
                    // func_149002_g(0): its velocity is not used.
                    data = 0;
                    EntityRef::Falling(self.falling.len() - 1)
                }
                // Eyes of ender, fireworks, fireballs, wither skulls, boats,
                // minecarts, TNT, item frames, leash knots and ender
                // crystals are not ported.
                _ => return,
            }
        };
        self.with_entity(r, |e, _| {
            e.server_pos = [x, y, z];
            e.rotation_pitch = angle(pitch);
            e.rotation_yaw = angle(yaw);
            e.entity_id = id;
        });
        if data > 0 {
            // An arrow's data names who shot it (EntityLivingBase).
            if kind == 60
                && self.is_player_id(data)
                && let EntityRef::Projectile(i) = r
                && let Projectile::Arrow(a) = &mut self.projectiles[i]
            {
                a.shooter = Some(data);
            }
            if let Some((vx, vy, vz)) = speed {
                self.set_velocity(
                    r,
                    vx as f64 / 8000.0,
                    vy as f64 / 8000.0,
                    vz as f64 / 8000.0,
                );
            }
        }
    }

    /// `handleEntityMovement`: a relative move and maybe a look, reached
    /// over three ticks. (The server never moves the local player this
    /// way.)
    fn move_entity(&mut self, id: i32, (dx, dy, dz): (i8, i8, i8), look: Option<(i8, i8)>) {
        if let Some(h) = self.holograms.iter_mut().find(|h| h.entity_id == id) {
            h.server_pos[0] += dx as i32;
            h.server_pos[1] += dy as i32;
            h.server_pos[2] += dz as i32;
            return;
        }
        let Some(r) = self.find_entity(id).filter(|r| *r != EntityRef::Local) else {
            return;
        };
        let (x, y, z, yaw, pitch) = self.with_entity(r, |e, _| {
            e.server_pos[0] += dx as i32;
            e.server_pos[1] += dy as i32;
            e.server_pos[2] += dz as i32;
            let (yaw, pitch) = match look {
                Some((yaw, pitch)) => (angle(yaw), angle(pitch)),
                None => (e.rotation_yaw, e.rotation_pitch),
            };
            (
                e.server_pos[0] as f64 / 32.0,
                e.server_pos[1] as f64 / 32.0,
                e.server_pos[2] as f64 / 32.0,
                yaw,
                pitch,
            )
        });
        self.set_position_and_rotation2(r, x, y, z, yaw, pitch);
    }

    /// `handleEntityTeleport`: an absolute position, 1/64 block up.
    fn teleport_entity(&mut self, id: i32, (x, y, z): (i32, i32, i32), yaw: i8, pitch: i8) {
        if let Some(h) = self.holograms.iter_mut().find(|h| h.entity_id == id) {
            h.server_pos = [x, y, z];
            return;
        }
        let Some(r) = self.find_entity(id).filter(|r| *r != EntityRef::Local) else {
            return;
        };
        self.with_entity(r, |e, _| e.server_pos = [x, y, z]);
        self.set_position_and_rotation2(
            r,
            x as f64 / 32.0,
            y as f64 / 32.0 + 0.015625,
            z as f64 / 32.0,
            angle(yaw),
            angle(pitch),
        );
    }

    /// `setPositionAndRotation2(x, y, z, yaw, pitch, 3)`: other players
    /// and fishing hooks glide there, the rest jump.
    fn set_position_and_rotation2(
        &mut self,
        r: EntityRef,
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
    ) {
        match r {
            EntityRef::Player(i) => {
                self.players[i].set_position_and_rotation2(x, y, z, yaw, pitch, 3)
            }
            EntityRef::Projectile(i) => {
                self.projectiles[i].set_position_and_rotation2(&self.world, x, y, z, yaw, pitch)
            }
            _ => self.with_entity(r, |e, world| {
                e.set_position_and_rotation2(world, x, y, z, yaw, pitch)
            }),
        }
    }

    /// `handleAnimation`: 0 swing, 1 hurt, and the sparks out of an entity
    /// struck by a critical hit (4) or an enchanted weapon (5), as
    /// CheatBreaker's particle module has them. (2, leaving a bed, is not
    /// ported.)
    fn handle_animation(&mut self, id: i32, kind: u8) {
        let found = self.find_entity(id);
        match (found, kind) {
            (Some(EntityRef::Local), 0) => self.swing_item(),
            (Some(EntityRef::Player(i)), 0) => self.players[i].swing_item(),
            (Some(EntityRef::Local), 1) => {
                self.entity.hurt_time = 10;
                self.entity.max_hurt_time = 10;
                self.entity.attacked_at_yaw = 0.0;
            }
            (Some(EntityRef::Player(i)), 1) => self.players[i].perform_hurt_animation(),
            _ => {}
        }
        if found.is_some() {
            for (name, multiplier) in self.effects.cb.animation_bursts(kind) {
                self.add_crit_emitter(id, name, multiplier);
            }
        }
    }

    /// What `EntityCrit2FX` reads of the entity `id`, if the world has it.
    pub(super) fn crit_target(&self, id: i32) -> Option<CritTarget> {
        let e = match self.find_entity(id)? {
            EntityRef::Local => &self.entity.e,
            EntityRef::Player(i) => &self.players[i].e,
            EntityRef::Item(i) => &self.items[i].e,
            EntityRef::Falling(i) => &self.falling[i].e,
            EntityRef::Projectile(i) => self.projectiles[i].entity(),
        };
        Some(CritTarget {
            pos_x: e.pos_x,
            pos_z: e.pos_z,
            min_y: e.bounding_box.min_y,
            width: e.width,
            height: e.height,
        })
    }

    /// `handleEntityStatus` → `Entity.handleHealthUpdate`.
    fn handle_entity_status(&mut self, id: i32, status: i8) {
        let found = self.find_entity(id);
        match found {
            Some(EntityRef::Local) => match status {
                // EntityPlayer.handleHealthUpdate(9): onItemUseFinish
                9 => self.finish_item_use(),
                2 | 3 => {
                    self.entity
                        .handle_health_update(status, &mut self.player, &mut self.events);
                    if status == 3 {
                        // onDeath: inventory.dropAllItems (a client world's
                        // keepInventory is off); the client drops nothing.
                        let _ = self.player.inventory.take_all_items();
                    }
                }
                _ => {}
            },
            Some(EntityRef::Player(i)) => {
                let rands = Rands {
                    world: &mut self.rand,
                    math: &mut self.math_random,
                };
                self.players[i].handle_health_update(status, &mut self.events, rands);
            }
            _ => {}
        }
        // CheatBreaker's combo counters hear of a hurt entity the world has.
        if status == 2 && found.is_some() {
            let me = self.entity.e.entity_id;
            crate::cb::mods::combat::entity_hurt(id, me, self.entity.is_sprinting());
        }
    }

    /// `handleEntityProperties` for the client player: each attribute takes
    /// the server's base value and modifiers (all named "Unknown synced
    /// attribute modifier"). Vanilla registers an attribute it does not
    /// know with a default below its own minimum, which throws; such an
    /// attribute is skipped here.
    fn handle_entity_properties(&mut self, properties: Vec<EntityProperty>) {
        for p in properties {
            let Some(inst) = self.player.attributes.get_mut(&p.key) else {
                continue;
            };
            inst.set_base(p.base);
            inst.remove_all();
            for m in p.modifiers {
                if let Some(m) = crate::entity::attributes::AttributeModifier::new(
                    m.uuid.as_u128(),
                    "Unknown synced attribute modifier",
                    m.amount,
                    m.operation as i32,
                ) {
                    inst.apply(m);
                }
            }
        }
    }

    /// `DataWatcher.updateWatchedObjectsFromList` for the values ported.
    fn apply_metadata(&mut self, r: EntityRef, metadata: Vec<WatchedObject>) {
        for w in metadata {
            match (r, w.index, w.value) {
                (EntityRef::Local, 0, MetaValue::Byte(b)) => self.entity.set_watched_flags(b as u8),
                (EntityRef::Local, 1, MetaValue::Short(s)) => self.player.air = s,
                (EntityRef::Local, 6, MetaValue::Float(f)) => self.player.health = f,
                (EntityRef::Local, 7, MetaValue::Int(i)) => self.entity.potion_color = i,
                (EntityRef::Local, 8, MetaValue::Byte(b)) => self.entity.potion_ambient = b > 0,
                (EntityRef::Local, 9, MetaValue::Byte(b)) => self.entity.arrow_count = b as i32,
                (EntityRef::Local, 16, MetaValue::Byte(b)) => self.entity.player_flags = b as u8,
                (EntityRef::Local, 17, MetaValue::Float(f)) => self.player.absorption = f.max(0.0),
                (EntityRef::Local, 18, MetaValue::Int(i)) => self.player.score = i,
                (EntityRef::Player(i), 0, MetaValue::Byte(b)) => self.players[i].flags = b as u8,
                (EntityRef::Player(i), 16, MetaValue::Byte(b)) => {
                    self.players[i].player_flags = b as u8;
                }
                (EntityRef::Player(i), 6, MetaValue::Float(f)) => self.players[i].health = f,
                (EntityRef::Player(i), 7, MetaValue::Int(c)) => self.players[i].potion_color = c,
                (EntityRef::Player(i), 8, MetaValue::Byte(b)) => {
                    self.players[i].potion_ambient = b > 0;
                }
                (EntityRef::Player(i), 9, MetaValue::Byte(b)) => {
                    self.players[i].arrow_count = b as i32;
                }
                // Entity.dataWatcher 0: the flags every entity has.
                (EntityRef::Item(i), 0, MetaValue::Byte(b)) => self.items[i].e.flags = b as u8,
                (EntityRef::Falling(i), 0, MetaValue::Byte(b)) => {
                    self.falling[i].e.flags = b as u8;
                }
                (EntityRef::Projectile(i), 0, MetaValue::Byte(b)) => {
                    self.projectiles[i].entity_mut().flags = b as u8;
                }
                (EntityRef::Item(i), 10, MetaValue::Slot(s)) => {
                    if let Some(stack) = slot_to_stack(s) {
                        self.items[i].stack = stack;
                    }
                }
                // EntityArrow.setIsCritical
                (EntityRef::Projectile(i), 16, MetaValue::Byte(b)) => {
                    if let Projectile::Arrow(a) = &mut self.projectiles[i] {
                        a.critical = b & 1 != 0;
                    }
                }
                _ => {}
            }
        }
    }

    /// `handleChunkData`: a full chunk with no sections unloads it.
    fn handle_chunk_data(&mut self, c: ChunkData) {
        if c.is_unload() {
            self.world.remove(c.x, c.z);
            self.world.mark_chunk_for_render_update(c.x, c.z);
            return;
        }
        self.load_chunk(c);
    }

    /// `doPreChunk(x, z, true)` for a full chunk, then `Chunk.fillChunk`
    /// of a chunk the client has.
    fn load_chunk(&mut self, c: ChunkData) {
        let has_sky = self.remote.as_ref().is_none_or(|r| r.dimension == 0);
        if c.full {
            self.world.insert(Chunk::new(c.x, c.z, has_sky));
        }
        if let Some(chunk) = self.world.chunk_mut(c.x, c.z)
            && let Err(e) = chunk.fill_chunk(&c.data, c.primary, c.add, c.full, &VanillaBlocks)
        {
            tracing::warn!("Bad chunk data at {}, {}: {e}", c.x, c.z);
        }
        self.world.mark_chunk_for_render_update(c.x, c.z);
    }

    /// `RenderGlobal.destroyBlockPartially` for another player's breaking.
    fn destroy_block_partially(&mut self, breaker: i32, x: i32, y: i32, z: i32, stage: i32) {
        let Some(r) = self.remote.as_mut() else {
            return;
        };
        if (0..10).contains(&stage) {
            let tick = r.cloud_tick_counter;
            let entry = r
                .damaged_blocks
                .entry(breaker)
                .or_insert((DamagedBlock { x, y, z, stage: 0 }, tick));
            if (entry.0.x, entry.0.y, entry.0.z) != (x, y, z) {
                entry.0 = DamagedBlock { x, y, z, stage: 0 };
            }
            entry.0.stage = stage as u8;
            entry.1 = tick;
        } else {
            r.damaged_blocks.remove(&breaker);
        }
    }

    /// `handleExplosion` → `Explosion.doExplosionB(true)` on the client's
    /// world, then the push on the player.
    fn handle_explosion(
        &mut self,
        x: f64,
        y: f64,
        z: f64,
        size: f32,
        records: &[(i8, i8, i8)],
        push: (f32, f32, f32),
    ) {
        // playSoundEffect("random.explode", ...): silent on a client world.
        let _ = self.rand.next_float();
        let _ = self.rand.next_float();
        let big = if size >= 2.0 {
            "hugeexplosion"
        } else {
            "largeexplode"
        };
        self.spawn_particle(big, [x, y, z], [1.0, 0.0, 0.0]);
        for &rec in records {
            let (bx, by, bz) = explosion_block(x, y, z, rec);
            let id = self.world.block(bx, by, bz);
            let px = (bx as f32 + self.rand.next_float()) as f64;
            let py = (by as f32 + self.rand.next_float()) as f64;
            let pz = (bz as f32 + self.rand.next_float()) as f64;
            let (mut dx, mut dy, mut dz) = (px - x, py - y, pz - z);
            let dist = MathHelper::sqrt_double(dx * dx + dy * dy + dz * dz) as f64;
            dx /= dist;
            dy /= dist;
            dz /= dist;
            let mut s = 0.5 / (dist / size as f64 + 0.1);
            s *= (self.rand.next_float() * self.rand.next_float() + 0.3) as f64;
            dx *= s;
            dy *= s;
            dz *= s;
            self.spawn_particle(
                "explode",
                [(px + x) / 2.0, (py + y) / 2.0, (pz + z) / 2.0],
                [dx, dy, dz],
            );
            self.spawn_particle("smoke", [px, py, pz], [dx, dy, dz]);
            if id != 0 {
                // No drops and no block callbacks on a client world.
                self.world.set_block(bx, by, bz, 0, 0);
            }
        }
        let e = &mut self.entity.e;
        e.motion_x += push.0 as f64;
        e.motion_y += push.1 as f64;
        e.motion_z += push.2 as f64;
    }

    /// `handleChangeGameState`
    fn handle_change_game_state(&mut self, reason: u8, value: f32) {
        match reason {
            0 => self.ui.push(UiRequest::Chat(Component::translate(
                "tile.bed.notValid",
                vec![],
            ))),
            3 => self.ui.push(UiRequest::Chat(Component::translate(
                "gameMode.changed",
                vec![],
            ))),
            _ => {}
        }
        let w = &mut self.weather;
        match reason {
            1 => {
                w.clock.raining = true;
                w.rain_strength = 0.0;
                w.prev_rain_strength = 0.0;
            }
            2 => {
                w.clock.raining = false;
                w.rain_strength = 1.0;
                w.prev_rain_strength = 1.0;
            }
            3 => {
                let g = GameType::from_id(MathHelper::floor_float(value + 0.5));
                self.set_game_type(g);
            }
            6 => {
                let e = &self.entity.e;
                let (x, y, z) = (e.pos_x, e.pos_y + EYE_HEIGHT as f64, e.pos_z);
                self.events
                    .sound("random.successful_hit", x, y, z, 0.18, 0.45);
            }
            7 => {
                w.rain_strength = value;
                w.prev_rain_strength = value;
            }
            8 => {
                w.thunder_strength = value;
                w.prev_thunder_strength = value;
            }
            // 4 (the end credits) and 5 (the demo screens) are not ported.
            _ => {}
        }
    }

    /// `handleSetSlot`
    fn handle_set_slot(&mut self, window_id: i8, slot: i16, stack: Option<ItemStack>) {
        if window_id == -1 {
            self.player.inventory.cursor = stack;
            return;
        }
        if window_id == 0 && (36..45).contains(&slot) {
            let i = (slot - 36) as usize;
            let mut stack = stack;
            if let Some(s) = stack.as_mut() {
                let old = self.player.inventory.main[i].as_ref();
                if old.is_none_or(|o| o.size < s.size) {
                    s.animations_to_go = 5;
                }
            }
            self.player.inventory.main[i] = stack;
            self.replaced_hotbar_slot(i);
        } else if window_id as u8 == self.player.open_window_id()
            && (window_id != 0 || !self.creative_items_tab)
        {
            self.put_window_slot(window_id as u8, slot, stack);
        }
    }

    /// `Container.putStackInSlot` of the player's container (window 0) or
    /// of the open window.
    fn put_window_slot(&mut self, window_id: u8, slot: i16, stack: Option<ItemStack>) {
        if window_id == 0 {
            self.put_container_slot(slot, stack);
        } else if self.player.chest.is_some() {
            self.put_chest_slot(slot, stack);
        } else if self.player.furnace.is_some() {
            self.put_furnace_slot(slot, stack);
        } else if self.player.dispenser.is_some() {
            self.put_dispenser_slot(slot, stack);
        } else {
            self.put_workbench_slot(slot, stack);
        }
    }

    /// `handleWindowProperty`: `updateProgressBar` of the open container,
    /// if the property is for it. Only `ContainerFurnace`'s are ported (0
    /// the cook time, 1 the burn time, 2 the fuel's full burn time); the
    /// enchanting table's, the brewing stand's, the anvil's and the
    /// beacon's windows are not.
    fn handle_window_property(&mut self, window_id: u8, property: i16, value: i16) {
        let Some(f) = self.player.furnace.as_mut() else {
            return;
        };
        if f.window_id != window_id {
            return;
        }
        let value = value as i32;
        match property {
            0 => f.cook_time = value,
            1 => f.burn_time = value,
            2 => f.item_burn_time = value,
            _ => {}
        }
    }

    /// `handleOpenWindow`, type 2: `func_146101_a(new TileEntityFurnace())`,
    /// named with the title only when the server says so (`func_148900_g`),
    /// then `openContainer.windowId = id`. As for a chest, the screen
    /// showing goes first, emptying the cursor and the 2×2 grid; the
    /// furnace's stacks follow in `S30` and `S2F`, its progress in `S31`.
    fn open_remote_furnace(&mut self, window_id: u8, title: String, use_title: bool) {
        let p = &mut self.player;
        p.inventory.cursor = None;
        p.craft = Default::default();
        p.craft_result = None;
        p.workbench = None;
        p.chest = None;
        p.dispenser = None;
        p.furnace = Some(FurnaceWindow {
            window_id,
            title: if use_title {
                title
            } else {
                "container.furnace".to_owned()
            },
            custom_title: use_title,
            ..Default::default()
        });
        if let Some(r) = self.remote.as_mut() {
            r.window_transaction_id = 0;
        }
        self.ui.push(UiRequest::OpenFurnace(window_id));
    }

    /// `ContainerFurnace.putStackInSlot`: 0–2 the furnace, 3–29 the
    /// inventory, 30–38 the hotbar.
    fn put_furnace_slot(&mut self, slot: i16, stack: Option<ItemStack>) {
        match slot {
            0..=2 => {
                if let Some(f) = self.player.furnace.as_mut() {
                    f.items[slot as usize] = stack;
                }
            }
            3..=29 => self.player.inventory.main[slot as usize + 6] = stack,
            30..=38 => {
                let i = (slot - 30) as usize;
                self.player.inventory.main[i] = stack;
                self.replaced_hotbar_slot(i);
            }
            _ => {}
        }
    }

    /// `handleOpenWindow`, type 0: `displayGUIChest(new
    /// InventoryBasic(title, useTitle, slots))`, then
    /// `openContainer.windowId = id`. As for a crafting table, the screen
    /// showing goes first, emptying the cursor and the 2×2 grid; the
    /// window's stacks follow in `S30` and `S2F`.
    fn open_remote_chest(&mut self, window_id: u8, title: String, slots: usize, use_title: bool) {
        let p = &mut self.player;
        p.inventory.cursor = None;
        p.craft = Default::default();
        p.craft_result = None;
        p.workbench = None;
        p.furnace = None;
        p.dispenser = None;
        p.chest = Some(ChestWindow {
            window_id,
            title,
            custom_title: use_title,
            items: vec![None; slots],
            chests: Vec::new(),
            ender_chest: None,
        });
        if let Some(r) = self.remote.as_mut() {
            r.window_transaction_id = 0;
        }
        self.ui.push(UiRequest::OpenChest(window_id));
    }

    /// `ContainerChest.putStackInSlot`: the chest's rows, then the
    /// inventory and the hotbar.
    fn put_chest_slot(&mut self, slot: i16, stack: Option<ItemStack>) {
        let Some(chest) = self.player.chest.as_mut() else {
            return;
        };
        let rows = chest.rows() * 9;
        let Ok(slot) = usize::try_from(slot) else {
            return;
        };
        if slot < rows {
            chest.items[slot] = stack;
        } else if slot < rows + 27 {
            self.player.inventory.main[slot - rows + 9] = stack;
        } else if slot < rows + 36 {
            let i = slot - rows - 27;
            self.player.inventory.main[i] = stack;
            self.replaced_hotbar_slot(i);
        }
    }

    /// `handleOpenWindow`, types 3 and 10: `func_146102_a(new
    /// TileEntityDispenser())`, a `TileEntityDropper` for 10, named with the
    /// title only when the server says so (`func_146018_a`), then
    /// `openContainer.windowId = id`. As for a chest, the screen showing
    /// goes first, emptying the cursor and the 2×2 grid; the nine stacks
    /// follow in `S30` and `S2F`.
    fn open_remote_dispenser(
        &mut self,
        window_id: u8,
        dropper: bool,
        title: String,
        use_title: bool,
    ) {
        let p = &mut self.player;
        p.inventory.cursor = None;
        p.craft = Default::default();
        p.craft_result = None;
        p.workbench = None;
        p.chest = None;
        p.furnace = None;
        let title = if use_title {
            title
        } else if dropper {
            "container.dropper".to_owned()
        } else {
            "container.dispenser".to_owned()
        };
        p.dispenser = Some(DispenserWindow {
            window_id,
            title,
            custom_title: use_title,
            ..Default::default()
        });
        if let Some(r) = self.remote.as_mut() {
            r.window_transaction_id = 0;
        }
        self.ui.push(UiRequest::OpenDispenser(window_id));
    }

    /// `ContainerDispenser.putStackInSlot`: 0–8 the dispenser, 9–35 the
    /// inventory, 36–44 the hotbar.
    fn put_dispenser_slot(&mut self, slot: i16, stack: Option<ItemStack>) {
        match slot {
            0..=8 => {
                if let Some(d) = self.player.dispenser.as_mut() {
                    d.items[slot as usize] = stack;
                }
            }
            9..=35 => self.player.inventory.main[slot as usize] = stack,
            36..=44 => {
                let i = (slot - 36) as usize;
                self.player.inventory.main[i] = stack;
                self.replaced_hotbar_slot(i);
            }
            _ => {}
        }
    }

    /// `handleOpenWindow`, type 1: `displayGUIWorkbench` where the player
    /// stands (a client is not told where the table is), then
    /// `openContainer.windowId = id`. The screen showing goes first
    /// (`displayGuiScreen` → `onGuiClosed`): its container throws nothing
    /// on a client but empties the cursor and the 2×2 grid. The window's
    /// contents follow in `S30` and `S2F`.
    fn open_remote_workbench(&mut self, window_id: u8) {
        let p = &mut self.player;
        p.inventory.cursor = None;
        p.craft = Default::default();
        p.craft_result = None;
        p.chest = None;
        p.furnace = None;
        p.dispenser = None;
        let e = &self.entity.e;
        p.workbench = Some(Workbench {
            window_id,
            pos: (
                MathHelper::floor_double(e.pos_x),
                MathHelper::floor_double(e.pos_y),
                MathHelper::floor_double(e.pos_z),
            ),
            ..Default::default()
        });
        if let Some(r) = self.remote.as_mut() {
            r.window_transaction_id = 0;
        }
        self.ui.push(UiRequest::OpenWorkbench(window_id));
    }

    /// `ContainerWorkbench.putStackInSlot`: 0 the result (set as it is),
    /// 1–9 the grid (which recomputes the result), 10–36 the inventory,
    /// 37–45 the hotbar.
    fn put_workbench_slot(&mut self, slot: i16, stack: Option<ItemStack>) {
        match slot {
            0 => {
                if let Some(w) = self.player.workbench.as_mut() {
                    w.result = stack;
                }
            }
            1..=9 => {
                if let Some(w) = self.player.workbench.as_mut() {
                    w.grid[slot as usize - 1] = stack;
                }
                self.player.on_workbench_changed();
            }
            10..=36 => self.player.inventory.main[slot as usize - 1] = stack,
            37..=45 => {
                let i = (slot - 37) as usize;
                self.player.inventory.main[i] = stack;
                self.replaced_hotbar_slot(i);
            }
            _ => {}
        }
    }

    /// `ContainerPlayer.putStackInSlot`: 0 the crafting result (set as it
    /// is), 1–4 the crafting grid (which recomputes the result), 5–8 the
    /// armour from the helmet down, 9–35 the inventory, 36–44 the hotbar.
    fn put_container_slot(&mut self, slot: i16, stack: Option<ItemStack>) {
        let inv = &mut self.player.inventory;
        match slot {
            0 => self.player.craft_result = stack,
            1..=4 => {
                self.player.craft[slot as usize - 1] = stack;
                self.player.on_craft_matrix_changed();
            }
            5..=8 => inv.armor[(8 - slot) as usize] = stack,
            9..=35 => inv.main[slot as usize] = stack,
            36..=44 => {
                let i = (slot - 36) as usize;
                inv.main[i] = stack;
                self.replaced_hotbar_slot(i);
            }
            _ => {}
        }
    }

    /// A packet put a new stack in a hotbar slot. `EntityPlayer.onUpdate`
    /// compares the held stack with `itemInUse` by identity, so using the
    /// old one stops.
    fn replaced_hotbar_slot(&mut self, i: usize) {
        if self.entity.item_in_use_slot == Some(i) {
            self.entity.clear_item_in_use();
        }
    }

    // --- Effects --------------------------------------------------------

    /// `RenderGlobal.playAuxSFX`: the sounds and particles of world events
    /// (`World.playAuxSFX`).
    pub(super) fn play_aux_sfx(&mut self, kind: i32, x: i32, y: i32, z: i32, data: i32) {
        let half = |v: i32| v as f64 + 0.5;
        let centre = |v: i32| (v as f32 + 0.5) as f64;
        let mob = |name: &'static str, volume: f32| Some((name, volume));
        let mob_sound = match kind {
            1007 => mob("mob.ghast.charge", 10.0),
            1008 => mob("mob.ghast.fireball", 10.0),
            1009 => mob("mob.ghast.fireball", 2.0),
            1010 => mob("mob.zombie.wood", 2.0),
            1011 => mob("mob.zombie.metal", 2.0),
            1012 => mob("mob.zombie.woodbreak", 2.0),
            1014 => mob("mob.wither.shoot", 2.0),
            1015 => mob("mob.bat.takeoff", 0.05),
            1016 => mob("mob.zombie.infect", 2.0),
            1017 => mob("mob.zombie.unfect", 2.0),
            _ => None,
        };
        if let Some((name, volume)) = mob_sound {
            let pitch = (self.rand.next_float() - self.rand.next_float()) * 0.2 + 1.0;
            self.events
                .sound(name, half(x), half(y), half(z), volume, pitch);
            return;
        }
        match kind {
            1000 => self
                .events
                .sound("random.click", x as f64, y as f64, z as f64, 1.0, 1.0),
            1001 => self
                .events
                .sound("random.click", x as f64, y as f64, z as f64, 1.0, 1.2),
            1002 => self
                .events
                .sound("random.bow", x as f64, y as f64, z as f64, 1.0, 1.2),
            1003 => self.door_sound(x, y, z),
            1004 => {
                let pitch = 2.6 + (self.rand.next_float() - self.rand.next_float()) * 0.8;
                self.events
                    .sound("random.fizz", centre(x), centre(y), centre(z), 0.5, pitch);
            }
            1020..=1022 => {
                let (name, volume) = match kind {
                    1020 => ("random.anvil_break", 1.0),
                    1021 => ("random.anvil_use", 1.0),
                    _ => ("random.anvil_land", 0.3),
                };
                let pitch = self.rand.next_float() * 0.1 + 0.9;
                self.events
                    .sound(name, centre(x), centre(y), centre(z), volume, pitch);
            }
            2000 => {
                // Dispenser smoke out of the facing `data` names.
                let dx = data % 3 - 1;
                let dz = data / 3 % 3 - 1;
                let bx = x as f64 + dx as f64 * 0.6 + 0.5;
                let by = y as f64 + 0.5;
                let bz = z as f64 + dz as f64 * 0.6 + 0.5;
                for _ in 0..10 {
                    let r = &mut self.rand;
                    let s = r.next_double() * 0.2 + 0.01;
                    let px = bx + dx as f64 * 0.01 + (r.next_double() - 0.5) * dz as f64 * 0.5;
                    let py = by + (r.next_double() - 0.5) * 0.5;
                    let pz = bz + dz as f64 * 0.01 + (r.next_double() - 0.5) * dx as f64 * 0.5;
                    let mx = dx as f64 * s + r.next_gaussian() * 0.01;
                    let my = -0.03 + r.next_gaussian() * 0.01;
                    let mz = dz as f64 * s + r.next_gaussian() * 0.01;
                    self.spawn_particle("smoke", [px, py, pz], [mx, my, mz]);
                }
            }
            2001 => {
                let id = (data & 4095) as u16;
                let meta = (data >> 12 & 255) as u8;
                self.play_block_break(x, y, z, id, meta);
            }
            2002 => {
                // A splash potion breaking: the glass of its bottle, a
                // hundred swirls in its colour flying out, and the smash.
                let (px, py, pz) = (x as f64, y as f64, z as f64);
                let glass = format!("iconcrack_{POTION}_{data}");
                for _ in 0..8 {
                    let r = &mut self.rand;
                    let m = [
                        r.next_gaussian() * 0.15,
                        r.next_double() * 0.2,
                        r.next_gaussian() * 0.15,
                    ];
                    self.spawn_particle(&glass, [px, py, pz], m);
                }
                // Items.potionitem.getColorFromDamage, isEffectInstant
                let c = potion_color(data);
                let channel = |shift: u32| ((c >> shift) & 255) as f32 / 255.0;
                let (red, green, blue) = (channel(16), channel(8), channel(0));
                let name = if is_effect_instant(data) {
                    "instantSpell"
                } else {
                    "spell"
                };
                for _ in 0..100 {
                    let r = &mut self.rand;
                    let d = r.next_double() * 4.0;
                    let a = r.next_double() * std::f64::consts::PI * 2.0;
                    let (mx, mz) = (a.cos() * d, a.sin() * d);
                    let my = 0.01 + r.next_double() * 0.5;
                    let at = [px + mx * 0.1, py + 0.3, pz + mz * 0.1];
                    self.spawn_misc_particle(name, at, [mx, my, mz], |p, rand| {
                        let k = 0.75 + rand.next_float() * 0.25;
                        p.color = [red * k, green * k, blue * k];
                        p.multiply_velocity(d as f32);
                    });
                }
                let pitch = self.rand.next_float() * 0.1 + 0.9;
                self.events
                    .sound("game.potion.smash", half(x), half(y), half(z), 1.0, pitch);
            }
            2003 => {
                // An eye of ender breaking: its fragments and a ring of
                // portal particles drawn in.
                let (px, py, pz) = (x as f64 + 0.5, y as f64, z as f64 + 0.5);
                let fragment = format!("iconcrack_{ENDER_EYE}");
                for _ in 0..8 {
                    let r = &mut self.rand;
                    let m = [
                        r.next_gaussian() * 0.15,
                        r.next_double() * 0.2,
                        r.next_gaussian() * 0.15,
                    ];
                    self.spawn_particle(&fragment, [px, py, pz], m);
                }
                let mut a = 0.0f64;
                while a < std::f64::consts::PI * 2.0 {
                    let at = [px + a.cos() * 5.0, py - 0.4, pz + a.sin() * 5.0];
                    self.spawn_particle("portal", at, [a.cos() * -5.0, 0.0, a.sin() * -5.0]);
                    self.spawn_particle("portal", at, [a.cos() * -7.0, 0.0, a.sin() * -7.0]);
                    a += 0.157_079_632_679_489_66;
                }
            }
            2004 => {
                // A mob spawner's puff.
                for _ in 0..20 {
                    let r = &mut self.rand;
                    let p = [
                        x as f64 + 0.5 + (r.next_float() as f64 - 0.5) * 2.0,
                        y as f64 + 0.5 + (r.next_float() as f64 - 0.5) * 2.0,
                        z as f64 + 0.5 + (r.next_float() as f64 - 0.5) * 2.0,
                    ];
                    self.spawn_particle("smoke", p, [0.0; 3]);
                    self.spawn_particle("flame", p, [0.0; 3]);
                }
            }
            2006 => {
                // Dust where something fell from `data` blocks up.
                let id = self.world.block(x, y, z);
                if id != 0 {
                    let meta = self.world.metadata(x, y, z);
                    let s = ((0.2 + data as f32 / 15.0).min(10.0) as f64).min(2.5);
                    let n = (150.0 * s) as i32;
                    let name = format!("blockdust_{id}_{meta}");
                    let at = [
                        (x as f32 + 0.5) as f64,
                        (y as f32 + 1.0) as f64,
                        (z as f32 + 0.5) as f64,
                    ];
                    for _ in 0..n {
                        let a = random_float_clamp(&mut self.rand, 0.0, PI * 2.0);
                        let f = random_float_clamp(&mut self.rand, 0.75, 1.0) as f64;
                        let my = 0.200_000_002_980_232_24 + s / 100.0;
                        let mx = (MathHelper::cos(a) * 0.2) as f64 * f * f * (s + 0.2);
                        let mz = (MathHelper::sin(a) * 0.2) as f64 * f * f * (s + 0.2);
                        self.spawn_particle(&name, at, [mx, my, mz]);
                    }
                }
            }
            // ItemDye.func_150918_a: bone meal's sparkles over a block that
            // isn't air, up to its height (`Item.itemRand`).
            2005 if self.world.def(x, y, z).is_some() => {
                let max_y = shape::block_bounds(&self.world, x, y, z)[4];
                let n = if data == 0 { 15 } else { data };
                for _ in 0..n {
                    let r = &mut self.item_rand;
                    let m = [
                        r.next_gaussian() * 0.02,
                        r.next_gaussian() * 0.02,
                        r.next_gaussian() * 0.02,
                    ];
                    let p = [
                        (x as f32 + r.next_float()) as f64,
                        y as f64 + r.next_float() as f64 * max_y,
                        (z as f32 + r.next_float()) as f64,
                    ];
                    self.spawn_particle("happyVillager", p, m);
                }
            }
            // 1005 (records) is not ported.
            _ => {}
        }
    }

    /// `RenderGlobal.broadcastSound`: the wither's spawn and the dragon's
    /// death, heard two blocks from the camera towards where they happened.
    fn broadcast_sound(&mut self, kind: i32, x: i32, y: i32, z: i32) {
        let (name, volume) = match kind {
            1013 => ("mob.wither.spawn", 1.0),
            1018 => ("mob.enderdragon.end", 5.0),
            _ => return,
        };
        let e = &self.entity.e;
        let (dx, dy, dz) = (x as f64 - e.pos_x, y as f64 - e.pos_y, z as f64 - e.pos_z);
        let d = (dx * dx + dy * dy + dz * dz).sqrt();
        let (mut px, mut py, mut pz) = (e.pos_x, e.pos_y, e.pos_z);
        if d > 0.0 {
            px += dx / d * 2.0;
            py += dy / d * 2.0;
            pz += dz / d * 2.0;
        }
        self.events.sound(name, px, py, pz, volume, 1.0);
    }

    // --- The local player -------------------------------------------------

    /// `EntityPlayerSP.swingItem`; `EntityClientPlayerMP` also tells the
    /// server.
    pub(super) fn swing_item(&mut self) {
        self.entity.swing_item(&self.player);
        self.send(ClientPacket::Animation {
            entity_id: self.entity.e.entity_id,
            kind: 1,
        });
    }

    /// `PlayerControllerMP.syncCurrentPlayItem`
    pub(super) fn sync_current_play_item(&mut self) {
        let current = self.player.inventory.current;
        if let Some(r) = self.remote.as_mut()
            && current != r.current_player_item
        {
            r.current_player_item = current;
            r.send(ClientPacket::HeldItemChange {
                slot: current as i16,
            });
        }
    }

    /// `PlayerControllerMP.attackEntity` →
    /// `EntityPlayer.attackTargetEntityWithCurrentItem` on the client: the
    /// server does the damage; the client knocks the target back, slows
    /// itself, shows the sparks of a critical or enchanted hit and wears
    /// the weapon.
    pub(super) fn attack_entity(&mut self, id: i32) {
        // CheatBreaker: the Reach Display's range, from the eyes to the hit.
        if let Some(at) = self.pointed_hit {
            crate::cb::mods::combat::attack(at.distance_to(self.entity.position(1.0)));
        }
        self.sync_current_play_item();
        // addToSendQueue: CheatBreaker's combo counters remember the attack
        // on an entity the world has.
        if self.find_entity(id).is_some() {
            crate::cb::mods::combat::attacked(id);
        }
        self.send(ClientPacket::UseEntity {
            target_id: id,
            attack: true,
        });
        // Only EntityOtherPlayerMP.attackEntityFrom says yes on a client
        // (falling blocks can be hit but never are).
        let Some(EntityRef::Player(i)) = self.find_entity(id) else {
            return;
        };
        let held = self.held().cloned();
        // The attack damage attribute (only its base on a client: the
        // weapon's modifiers are the server's) and what sharpness adds
        // against a player.
        let damage = self.player.attributes.value(ATTACK_DAMAGE) as f32;
        let bonus = living_modifier(held.as_ref(), CreatureAttribute::Undefined);
        let mut knockback = held
            .as_ref()
            .map_or(0, |s| tool::enchantment_level(s, ENCH_KNOCKBACK));
        if self.entity.is_sprinting() {
            knockback += 1;
        }
        if !(damage > 0.0 || bonus > 0.0) {
            return;
        }
        let e = &self.entity.e;
        // Nothing rides on this client.
        let critical = e.fall_distance > 0.0
            && !e.on_ground
            && !self.entity.is_on_ladder(&self.world)
            && !e.in_water
            && !self.player.is_potion_active(potion::BLINDNESS);
        if knockback > 0 {
            let yaw = self.entity.e.rotation_yaw * PI / 180.0;
            let t = &mut self.players[i].e;
            t.motion_x += (-MathHelper::sin(yaw) * knockback as f32 * 0.5) as f64;
            t.motion_y += 0.1;
            t.motion_z += (MathHelper::cos(yaw) * knockback as f32 * 0.5) as f64;
            self.entity.e.motion_x *= 0.6;
            self.entity.e.motion_z *= 0.6;
            self.entity.set_sprinting(&mut self.player, false);
        }
        // onCriticalHit and onEnchantmentCritical (EntityPlayerSP), as
        // CheatBreaker's particle module has them.
        let singleplayer = !self.is_remote();
        for (name, multiplier) in self
            .effects
            .cb
            .attack_bursts(singleplayer, critical, bonus > 0.0)
        {
            self.add_crit_emitter(id, name, multiplier);
        }
        if let Some(stack) = held {
            // ItemStack.hitEntity → Item.hitEntity → damageItem
            let wear = tool::hit_entity_damage(stack.item);
            if wear > 0 && !self.creative() {
                self.damage_held_item(wear);
            }
        }
        // addExhaustion does nothing on a client world.
    }

    /// `PlayerControllerMP.interactWithEntitySendPacket`: whether the
    /// click was used up. Neither a player nor a falling block takes one
    /// (`EntityPlayer.interactWith`), so the item is used next.
    pub(super) fn interact_with_entity(&mut self, id: i32) -> bool {
        self.sync_current_play_item();
        self.send(ClientPacket::UseEntity {
            target_id: id,
            attack: false,
        });
        false
    }

    /// `EntityRenderer.getMouseOver`: the block or entity under the
    /// crosshair (`objectMouseOver`).
    pub fn update_mouse_over(&mut self, partial: f32) {
        self.pointed_entity = None;
        self.pointed_hit = None;
        let reach = self.reach() as f64;
        let eyes = self.entity.position(partial);
        let look = self.entity.look(partial);
        let end = eyes.add_vector(look.x * reach, look.y * reach, look.z * reach);
        let hit = shape::ray_trace_blocks_typed(&self.world, eyes, end, false, false, true);
        self.mouse_over = hit.filter(|(t, _)| *t == HitType::Block).map(|(_, h)| h);
        self.mouse_over_none = hit.is_none();
        // extendedReach: 6 blocks for a creative player, else 3.
        let range = if self.creative() { 6.0 } else { reach.min(3.0) };
        let mut nearest = match &hit {
            Some((_, h)) => h.pos.distance_to(eyes),
            None => range,
        };
        let block_distance = nearest;
        let end = eyes.add_vector(look.x * range, look.y * range, look.z * range);
        let area = self
            .entity
            .e
            .bounding_box
            .add_coord(look.x * range, look.y * range, look.z * range)
            .expand(1.0, 1.0, 1.0);
        // canBeCollidedWith: living players and falling blocks.
        let candidates = self
            .players
            .iter()
            .map(|p| (p.e.entity_id, p.e.is_dead, p.e.bounding_box))
            .chain(
                self.falling
                    .iter()
                    .map(|f| (f.e.entity_id, f.e.is_dead, f.e.bounding_box)),
            );
        let mut pointed = None;
        for (id, dead, bb) in candidates {
            if dead || !bb.intersects_with(&area) {
                continue;
            }
            // getCollisionBorderSize
            let bb = bb.expand(0.1, 0.1, 0.1);
            let intercept = bb.calculate_intercept(eyes, end);
            if bb.is_vec_inside(eyes) {
                if 0.0 < nearest || nearest == 0.0 {
                    // The hit is the intercept, or the eyes without one.
                    pointed = Some((id, intercept.map_or(eyes, |(at, _)| at)));
                    nearest = 0.0;
                }
            } else if let Some((at, _)) = intercept {
                let d = eyes.distance_to(at);
                if d < nearest || nearest == 0.0 {
                    pointed = Some((id, at));
                    nearest = d;
                }
            }
        }
        if let Some((id, at)) = pointed
            && (nearest < block_distance || hit.is_none())
        {
            self.pointed_entity = Some(id);
            self.pointed_hit = Some(at);
            self.mouse_over = None;
            self.mouse_over_none = false;
        }
    }

    /// `EntityClientPlayerMP.sendMotionUpdates`: the sprint and sneak
    /// flags when they change, then where the player is and looks, as
    /// little as says it.
    fn send_motion_updates(&mut self) {
        let sprinting = self.entity.is_sprinting();
        let sneaking = self.entity.is_sneaking();
        let id = self.entity.e.entity_id;
        let e = &self.entity.e;
        let Some(r) = self.remote.as_mut() else {
            return;
        };
        let s = &mut r.sent;
        let action = |action| ClientPacket::EntityAction {
            entity_id: id,
            action,
            jump_boost: 0,
        };
        if sprinting != s.was_sprinting {
            r.conn.send(action(if sprinting { 4 } else { 5 }));
            s.was_sprinting = sprinting;
        }
        if sneaking != s.was_sneaking {
            r.conn.send(action(if sneaking { 1 } else { 2 }));
            s.was_sneaking = sneaking;
        }
        let dx = e.pos_x - s.old_pos_x;
        let dy = e.bounding_box.min_y - s.old_min_y;
        let dz = e.pos_z - s.old_pos_z;
        let dyaw = (e.rotation_yaw - s.old_yaw) as f64;
        let dpitch = (e.rotation_pitch - s.old_pitch) as f64;
        let moved = dx * dx + dy * dy + dz * dz > 9.0e-4 || s.ticks_since_move_packet >= 20;
        let rotated = dyaw != 0.0 || dpitch != 0.0;
        let (x, y, stance, z) = (e.pos_x, e.bounding_box.min_y, e.pos_y, e.pos_z);
        let (yaw, pitch, on_ground) = (e.rotation_yaw, e.rotation_pitch, e.on_ground);
        r.conn.send(match (moved, rotated) {
            (true, true) => ClientPacket::PlayerPosLook {
                x,
                y,
                stance,
                z,
                yaw,
                pitch,
                on_ground,
            },
            (true, false) => ClientPacket::PlayerPosition {
                x,
                y,
                stance,
                z,
                on_ground,
            },
            (false, true) => ClientPacket::PlayerLook {
                yaw,
                pitch,
                on_ground,
            },
            (false, false) => ClientPacket::Player { on_ground },
        });
        s.ticks_since_move_packet += 1;
        if moved {
            s.old_pos_x = x;
            s.old_min_y = y;
            s.old_pos_y = stance;
            s.old_pos_z = z;
            s.ticks_since_move_packet = 0;
        }
        if rotated {
            s.old_yaw = yaw;
            s.old_pitch = pitch;
        }
    }

    /// `PlayerControllerMP.onStoppedUsingItem`: the use key let go. Only a
    /// bow does something then (`ItemBow.onPlayerStoppedUsing`).
    pub(super) fn on_stopped_using_item(&mut self) {
        self.sync_current_play_item();
        self.send(ClientPacket::PlayerDigging {
            status: 5,
            x: 0,
            y: 0,
            z: 0,
            face: 255,
        });
        let slot = self.entity.item_in_use_slot;
        let bow = slot
            .and_then(|s| self.player.inventory.main[s].as_ref())
            .is_some_and(|s| s.item.class == "ItemBow");
        if bow && self.is_remote() {
            self.release_bow();
        }
        self.entity.clear_item_in_use();
    }

    /// `ItemBow.onPlayerStoppedUsing` on the client's world: the server
    /// shoots the arrow; the client wears the bow and spends the arrow.
    fn release_bow(&mut self) {
        let Some(stack) = self.held() else {
            return;
        };
        let held_for = tool::max_use_duration(stack.item) - self.entity.item_in_use_count;
        let creative = self.creative();
        let infinite = creative || tool::enchantment_level(stack, ENCH_INFINITY) > 0;
        let arrow = self
            .player
            .inventory
            .main
            .iter()
            .position(|s| s.as_ref().is_some_and(|s| s.item.id == ARROW));
        if !infinite && arrow.is_none() {
            return;
        }
        let mut f = held_for as f32 / 20.0;
        f = (f * f + f * 2.0) / 3.0;
        if (f as f64) < 0.1 {
            return;
        }
        if !creative {
            self.damage_held_item(1);
        }
        // playSoundAtEntity("random.bow", 1.0, 1.0 / (itemRand * 0.4 + 1.2)
        // + f * 0.5): silent on a client world.
        let _ = self.item_rand.next_float();
        if !infinite {
            // consumeInventoryItem(Items.arrow)
            if let Some(i) = arrow
                && let Some(s) = self.player.inventory.main[i].as_mut()
            {
                s.size -= 1;
                if s.size <= 0 {
                    self.player.inventory.main[i] = None;
                }
            }
        }
    }

    /// `Item.onItemRightClick` on the client's world for the items whose
    /// client half takes from the stack before the server's answer: the
    /// throwables, ender pearls and the fishing rod's cast. Returns
    /// whether the held stack changed, or `None` for any other item.
    pub(super) fn client_throw_item(&mut self, slot: usize) -> Option<bool> {
        let stack = self.player.inventory.main[slot].as_ref()?;
        let creative = self.creative();
        let splash = stack.item.class == "ItemPotion" && stack.damage & 16384 != 0;
        let take = match stack.item.class {
            "ItemSnowball" | "ItemEgg" | "ItemExpBottle" => !creative,
            "ItemPotion" if splash => !creative,
            "ItemEnderPearl" if creative => return Some(false),
            "ItemEnderPearl" => {
                self.pearls_thrown = self.pearls_thrown.wrapping_add(1);
                true
            }
            "ItemFishingRod" => {
                // No hook is out (EntityFishHook is not ported): the cast's
                // sound (silent here) and a swing.
                let _ = self.item_rand.next_float();
                self.swing_item();
                return Some(false);
            }
            _ => return None,
        };
        if take && let Some(s) = self.player.inventory.main[slot].as_mut() {
            s.size -= 1;
        }
        // playSoundAtEntity("random.bow", 0.5, 0.4 / (itemRand * 0.4 +
        // 0.8)): silent on a client world.
        let _ = self.item_rand.next_float();
        if self.player.inventory.main[slot]
            .as_ref()
            .is_some_and(|s| s.size <= 0)
        {
            self.player.inventory.main[slot] = None;
        }
        Some(take)
    }

    /// `ItemBow.onItemRightClick`: drawn in creative mode or with an arrow
    /// in the inventory.
    pub(super) fn can_draw_bow(&self) -> bool {
        self.creative()
            || self
                .player
                .inventory
                .main
                .iter()
                .flatten()
                .any(|s| s.item.id == ARROW)
    }

    /// What the inventory screens did, for the server
    /// (`PlayerControllerMP.windowClick`, `sendSlotPacket`, `closeScreen`).
    /// A single-player game is its own server, whose containers are the
    /// screens' own: it puts a chest's, a furnace's or a dispenser's window
    /// stacks back into them, pays for the furnace output taken
    /// (`SlotFurnace`), closes the container whose screen closed, and
    /// throws the stacks the creative screen threw (slot −1). A client's
    /// world pays no experience: its server does.
    pub fn drain_container_actions(&mut self) {
        let actions = std::mem::take(&mut self.player.container_actions);
        let smelted = std::mem::take(&mut self.player.smelted);
        let creative = self.player.game_type == GameType::Creative;
        let Some(r) = self.remote.as_mut() else {
            self.sync_open_chest();
            self.sync_open_furnace();
            self.sync_open_dispenser();
            for (stack, n) in smelted {
                self.pay_smelting_xp(&stack, n);
            }
            for a in actions {
                match a {
                    ContainerAction::Creative {
                        slot: -1,
                        item: Some(s),
                    } => self.creative_drop(s),
                    ContainerAction::Close { window_id } => {
                        self.close_chest(window_id);
                        self.close_furnace(window_id);
                        self.close_dispenser(window_id);
                    }
                    _ => {}
                }
            }
            return;
        };
        for a in actions {
            match a {
                ContainerAction::Click {
                    window_id,
                    slot,
                    button,
                    mode,
                    item,
                } => {
                    // Container.getNextTransactionID, of the container
                    // clicked.
                    let counter = if window_id == 0 {
                        &mut r.transaction_id
                    } else {
                        &mut r.window_transaction_id
                    };
                    *counter = counter.wrapping_add(1);
                    let action = *counter;
                    r.send(ClientPacket::ClickWindow {
                        window_id,
                        slot,
                        button,
                        action,
                        mode,
                        item: item.as_ref().map(stack_to_slot),
                    });
                }
                ContainerAction::Creative { slot, item } => {
                    // sendSlotPacket / sendPacketDropItem: creative only.
                    if creative {
                        r.send(ClientPacket::CreativeInventoryAction {
                            slot,
                            item: item.as_ref().map(stack_to_slot),
                        });
                    }
                }
                ContainerAction::Close { window_id } => {
                    r.send(ClientPacket::CloseWindow { window_id });
                    // closeScreenNoPacket: openContainer is the player's
                    // own again.
                    if self
                        .player
                        .chest
                        .as_ref()
                        .is_some_and(|c| c.window_id == window_id)
                    {
                        self.player.chest = None;
                    }
                    if self
                        .player
                        .furnace
                        .as_ref()
                        .is_some_and(|f| f.window_id == window_id)
                    {
                        self.player.furnace = None;
                    }
                    if self
                        .player
                        .dispenser
                        .as_ref()
                        .is_some_and(|d| d.window_id == window_id)
                    {
                        self.player.dispenser = None;
                    }
                }
            }
        }
    }

    /// `EntityClientPlayerMP.sendChatMessage`: CheatBreaker's own two
    /// commands stay here, the rest goes to the server. A single-player
    /// game's integrated server (`NetHandlerPlayServer.processChatMessage`)
    /// answers itself, in chat packets. Whether the line went on (which
    /// starts the Chat mod's ding cooldown).
    pub fn send_chat(&mut self, line: &str, username: &str) -> bool {
        if line == "/cb chat" {
            // ChatHandler.sendBrandedChatMessage
            self.ui.push(UiRequest::Chat(Component::text(
                "Nox has been CheatBreaker Bunned!",
            )));
            return false;
        }
        if line == "/cb debug" {
            self.ui.push(UiRequest::ToggleDebug);
            return false;
        }
        if self.is_remote() {
            self.send(ClientPacket::Chat {
                message: line.to_string(),
            });
            return true;
        }
        // StringUtils.normalizeSpace
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.starts_with('/') {
            // No server command is ported yet: CommandNotFoundException.
            self.ui
                .push(UiRequest::HandleChat(red("commands.generic.notFound")));
        } else {
            // ChatComponentTranslation("chat.type.text", [name, message])
            let mut name = Component::text(username.to_string());
            name.style.click = Some(mc_protocol::chat::ClickEvent {
                action: mc_protocol::chat::ClickAction::SuggestCommand,
                value: format!("/msg {username} "),
            });
            self.ui.push(UiRequest::HandleChat(Component::translate(
                "chat.type.text",
                vec![name, Component::text(line)],
            )));
        }
        true
    }

    /// `C14PacketTabComplete`: a server answers in an
    /// `S3APacketTabComplete`; a single-player game's integrated server
    /// answers itself ([`local_completions`]).
    pub fn tab_complete(&mut self, text: &str, username: &str) {
        if self.is_remote() {
            self.send(ClientPacket::TabComplete {
                text: text.to_string(),
            });
        } else {
            self.ui
                .push(UiRequest::TabComplete(local_completions(text, username)));
        }
    }

    /// `Minecraft.runTick` against a server.
    /// The entities a projectile can strike (`canBeCollidedWith`): the
    /// players and falling blocks that are not dead.
    fn projectile_targets(&self) -> Vec<Target> {
        let mut targets = Vec::with_capacity(self.players.len() + self.falling.len() + 1);
        let e = &self.entity.e;
        if !e.is_dead {
            // EntityClientPlayerMP.attackEntityFrom: false.
            targets.push(Target {
                id: e.entity_id,
                bounding_box: e.bounding_box,
                takes_hits: false,
                player: true,
                damage_disabled: self.player.abilities.invulnerable,
            });
        }
        for p in self.players.iter().filter(|p| !p.e.is_dead) {
            // EntityOtherPlayerMP.attackEntityFrom: true. Its capabilities
            // are never sent, so they are the defaults.
            targets.push(Target {
                id: p.e.entity_id,
                bounding_box: p.e.bounding_box,
                takes_hits: true,
                player: true,
                damage_disabled: false,
            });
        }
        for f in self.falling.iter().filter(|f| !f.e.is_dead) {
            targets.push(Target {
                id: f.e.entity_id,
                bounding_box: f.e.bounding_box,
                takes_hits: false,
                player: false,
                damage_disabled: false,
            });
        }
        targets
    }

    pub(super) fn tick_remote(&mut self, input: &TickInput) {
        if self.right_click_delay_timer > 0 {
            self.right_click_delay_timer -= 1;
        }
        self.update_mouse_over(1.0);
        // PlayerControllerMP.updateController
        self.sync_current_play_item();
        self.process_received_packets();
        // Where Java fires TickEvent: the combat counters' handlers.
        crate::cb::mods::combat::after_packets();
        if self.remote.as_ref().is_none_or(|r| r.disconnected) {
            return;
        }
        let alive = self.player.health > 0.0;
        if input.focus && alive {
            self.handle_input(input);
        } else if !input.focus {
            self.left_click_counter = 10000;
        }
        self.update_renderer();
        // RenderGlobal.updateClouds: another player's crack that has not
        // changed for 400 ticks goes.
        if let Some(r) = self.remote.as_mut() {
            r.cloud_tick_counter += 1;
            if r.cloud_tick_counter % 20 == 0 {
                let now = r.cloud_tick_counter;
                r.damaged_blocks.retain(|_, (_, tick)| now - *tick <= 400);
            }
            // drawBlockDamageTexture forgets a crack more than 32 blocks
            // from the viewer.
            let e = &self.entity.e;
            let (px, py, pz) = (e.pos_x, e.pos_y, e.pos_z);
            r.damaged_blocks.retain(|_, (d, _)| {
                let (dx, dy, dz) = (d.x as f64 - px, d.y as f64 - py, d.z as f64 - pz);
                dx * dx + dy * dy + dz * dz <= 1024.0
            });
        }

        // World.updateEntities: the bolts (whose sounds the server sends),
        // then the entities (`updateEntityWithOptionalForce`, whose
        // `checkChunksExist` a server's world always passes: a player
        // teleported where no chunk has arrived yet keeps moving, sinking
        // at 0.1 a tick).
        if self.last_lightning_bolt > 0 {
            self.last_lightning_bolt -= 1;
        }
        self.env.raining = self.weather.is_raining();
        let mut silent = Events::default();
        for bolt in &mut self.bolts {
            if bolt.on_update(&mut silent) {
                self.last_lightning_bolt = 2;
            }
        }
        self.bolts.retain(|b| !b.is_dead);
        let loaded = |world: &ClientWorld, e: &Entity| {
            let x = MathHelper::floor_double(e.pos_x);
            let z = MathHelper::floor_double(e.pos_z);
            world.check_chunks_exist(x - 32, 0, z - 32, x + 32, 0, z + 32)
        };
        if loaded(&self.world, &self.entity.e) {
            self.tick_item_use();
            let keys = if input.focus {
                input.keys
            } else {
                InputState::default()
            };
            self.entity.on_update(
                &self.world,
                &mut self.player,
                &keys,
                &self.env,
                &mut self.events,
            );
            self.walk_on_blocks();
            // sendPlayerAbilities, as EntityPlayerSP toggled flying.
            for caps in std::mem::take(&mut self.entity.ability_updates) {
                self.send(abilities_packet(&caps));
            }
            self.send_motion_updates();
        }
        for p in &mut self.players {
            if loaded(&self.world, &p.e) {
                let rands = Rands {
                    world: &mut self.rand,
                    math: &mut self.math_random,
                };
                p.on_update(&self.world, &mut self.events, rands);
            }
        }
        let raining = self.env.raining;
        for item in &mut self.items {
            if loaded(&self.world, &item.e) {
                item.on_update(&self.world, raining, &mut silent);
            }
        }
        for f in &mut self.falling {
            if loaded(&self.world, &f.e) {
                let _ = f.on_update(&self.world);
            }
        }
        if !self.projectiles.is_empty() {
            let targets = self.projectile_targets();
            for p in &mut self.projectiles {
                if loaded(&self.world, p.entity()) {
                    p.on_update(&self.world, &targets, &mut silent);
                }
            }
        }
        // The tile entities: the chests' lids.
        self.tick_chest_lids();
        // The client world's sounds are silent; its particles show.
        self.events.0.extend(
            silent
                .0
                .into_iter()
                .filter(|ev| matches!(ev, WorldEvent::Particle { .. })),
        );
        self.players.retain(|p| !p.e.is_dead);
        self.items.retain(|i| !i.e.is_dead);
        self.falling.retain(|f| !f.e.is_dead);
        self.projectiles.retain(|p| !p.entity().is_dead);

        // WorldClient.tick: the weather (where there is a sky) and the
        // clocks.
        if self.remote.as_ref().is_some_and(|r| r.dimension == 0) {
            self.weather.update_client();
        }
        self.total_time += 1;
        if self.daylight_cycle {
            self.day_time += 1;
        }

        self.dispatch_particles();
        // doVoidFogParticles, then updateEffects.
        self.animate_tick();
        self.update_effects();
        // The local player is the client player: its own health and
        // hurt timer drive the hearts.
        self.client_hurt_resistant_time = self.entity.hurt_resistant_time;
        self.client_health = self.player.health;
    }

    /// The eye position the server's trace for items starts at
    /// (`getMovingObjectPositionFromPlayer`): on a client the player's
    /// `posY` is already at the eyes.
    pub(super) fn item_trace_start(&self) -> Vec3 {
        let e = &self.entity.e;
        if self.is_remote() {
            Vec3::new(e.pos_x, e.pos_y, e.pos_z)
        } else {
            Vec3::new(e.pos_x, e.bounding_box.min_y + 1.62, e.pos_z)
        }
    }

    /// `ItemBucket.tryPlaceContainedLiquid` in the Nether: water boils
    /// away (the fizz is the server's to send; the smoke shows here).
    pub(super) fn boil_water(&mut self, x: i32, y: i32, z: i32) {
        for _ in 0..8 {
            let p = [
                x as f64 + self.math_random.next_double(),
                y as f64 + self.math_random.next_double(),
                z as f64 + self.math_random.next_double(),
            ];
            self.spawn_particle("largesmoke", p, [0.0; 3]);
        }
    }

    /// Whether a bucket of water poured here boils away
    /// (`provider.isHellWorld`).
    pub fn is_hell(&self) -> bool {
        self.remote.as_ref().is_some_and(|r| r.dimension == -1)
    }

    /// The world is the End (`provider.dimensionId == 1`).
    pub fn is_the_end(&self) -> bool {
        self.remote.as_ref().is_some_and(|r| r.dimension == 1)
    }

    /// `EntityOtherPlayerMP`s' items: whether `id` names a player of the
    /// server's.
    pub fn player_by_id(&self, id: i32) -> Option<&OtherPlayer> {
        self.players.iter().find(|p| p.e.entity_id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_single_player_game_completes_the_last_word_to_the_player() {
        assert_eq!(local_completions("hi st", "Steve"), vec!["Steve"]);
        assert_eq!(local_completions("hi ", "Steve"), vec!["Steve"]);
        assert!(local_completions("hi x", "Steve").is_empty());
        assert!(local_completions("/gamemode st", "Steve").is_empty());
    }
    use mc_item::item_by_name;

    #[test]
    fn packed_angles_and_slots_round_trip() {
        assert_eq!(angle(64), 90.0);
        assert_eq!(angle(-128), -180.0);
        let stone = item_by_name("stone").unwrap();
        let s = ItemStack::new(stone, 12, 0);
        let back = slot_to_stack(Some(stack_to_slot(&s))).unwrap();
        assert_eq!((back.item.id, back.size, back.damage), (1, 12, 0));
        assert!(
            slot_to_stack(Some(Slot {
                id: -1,
                count: 1,
                damage: 0,
                tag: None
            }))
            .is_none()
        );
        assert_eq!(known_block(1), 1);
        assert_eq!(known_block(4000), 0);
    }

    /// A client game on a loopback connection, and the server's end of it.
    fn connected() -> (Game, std::net::TcpStream) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let stream = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (server, _) = listener.accept().unwrap();
        // A packet the client never sends fails the test instead of
        // hanging it.
        server
            .set_read_timeout(Some(std::time::Duration::from_secs(10)))
            .unwrap();
        let conn = Connection::new(stream, None).unwrap();
        let remote = Remote::new(
            conn,
            ServerData::new("", ""),
            "Tester".into(),
            String::new(),
        );
        let mut entity = PlayerEntity::new();
        entity.place(8.5, 64.0, 8.5, 0.0, 0.0);
        let player = PlayerState::new(GameType::Survival);
        let mut g = Game::new(ClientWorld::new().into_remote(), player, entity, 0, 0);
        g.remote = Some(Box::new(remote));
        (g, server)
    }

    /// HitFix: a packet that came in is handled by a drain between ticks,
    /// with no tick run; a connection that closed is left to the tick's
    /// `updateController`, which reports it.
    #[test]
    fn a_drain_between_ticks_handles_what_came_in() {
        use std::time::{Duration, Instant};
        let (mut g, mut server) = connected();
        let time = ServerPacket::TimeUpdate {
            total_time: 1234,
            day_time: 6000,
        };
        let (id, payload) = time.encode().unwrap();
        mc_protocol::status::write_packet(&mut server, id, &payload).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while g.total_time != 1234 {
            assert!(g.drain_packets(), "the connection is open");
            assert!(Instant::now() < deadline, "the packet never came");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(g.day_time, 6000);

        drop(server);
        while g.drain_packets() {
            assert!(Instant::now() < deadline, "the close never came");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(!g.remote.as_ref().unwrap().disconnected);
        g.tick(&TickInput::default());
        assert!(g.remote.as_ref().unwrap().disconnected);
    }

    #[test]
    fn a_player_teleported_where_no_chunk_has_arrived_keeps_moving() {
        let (mut g, mut server) = connected();
        g.world.insert(Chunk::new(0, 0, true));
        // S08 far from the only chunk: the reply, then every tick the
        // player moves (sinking at 0.1 a tick over a missing chunk) and
        // tells the server, as `ChunkProviderClient.chunkExists` lets it.
        g.handle_player_pos_look(1000.5, 81.62, 1000.5, 90.0, 0.0, false);
        assert!(matches!(
            sent(&mut server),
            ClientPacket::PlayerPosLook { x, .. } if x == 1000.5
        ));
        for _ in 0..3 {
            g.tick(&TickInput::default());
        }
        let y = g.entity.e.pos_y;
        assert!((y - (81.62 - 2.0 * 0.098)).abs() < 1e-3, "{y}");
        match sent(&mut server) {
            ClientPacket::PlayerPosLook { x, z, .. }
            | ClientPacket::PlayerPosition { x, z, .. } => {
                assert_eq!((x, z), (1000.5, 1000.5));
            }
            other => panic!("{other:?}"),
        }
        // Only the height range can fail in a server's world.
        assert!(g.world.check_chunks_exist(990, 0, 990, 1030, 0, 1030));
        assert!(!g.world.check_chunks_exist(990, 256, 990, 1030, 300, 1030));
        // A missing chunk reads as the provider's `EmptyChunk`: unlit.
        let sky = mc_world::LightType::Sky;
        assert_eq!(g.world.saved_light_value(sky, 1000, 80, 1000), 0);
        assert_eq!(g.world.light_for_render(1000, 80, 1000), (0, 0));
        // A single-player world only has the chunks it loaded.
        let local = ClientWorld::new();
        assert!(!local.check_chunks_exist(990, 0, 990, 1030, 0, 1030));
        assert_eq!(local.saved_light_value(sky, 1000, 80, 1000), 15);
    }

    #[test]
    fn critical_hits_and_splash_potions_throw_their_particles() {
        use crate::entity::particle::MiscKind;
        let (mut g, _server) = connected();
        let mut other = OtherPlayer::new(42, "Other".into());
        other.e.set_position_and_rotation(9.5, 64.0, 9.5, 0.0, 0.0);
        g.players.push(other);

        // S0B 4 and 5: three ticks of sparks out of the player's middle.
        g.handle_animation(42, 4);
        g.handle_animation(42, 5);
        g.handle_animation(99, 4);
        assert_eq!(g.effects.emitters.len(), 2, "none for an unknown entity");
        let tiles = |g: &Game, t| {
            g.effects
                .misc
                .iter()
                .filter(|p| p.texture_index == t)
                .count()
        };
        assert!(tiles(&g, 65) > 0 && tiles(&g, 66) > 0);
        assert!(
            g.effects
                .misc
                .iter()
                .all(|p| (p.e.pos_y - 64.9).abs() < 1.0 && (p.e.pos_x - 9.5).abs() < 1.0)
        );
        g.update_effects();
        g.update_effects();
        assert!(g.effects.emitters.is_empty());

        // The player's own hit while falling: a critical one; with
        // sharpness, an enchanted one too.
        g.effects.clear();
        g.entity.e.on_ground = false;
        g.entity.e.fall_distance = 0.5;
        g.attack_entity(42);
        assert_eq!(g.effects.emitters.len(), 1);
        assert!(g.effects.misc.iter().all(|p| p.texture_index == 65));
        g.effects.clear();
        g.entity.e.on_ground = true;
        g.entity.e.fall_distance = 0.0;
        let mut sword = ItemStack::new(item_by_name("diamond_sword").unwrap(), 1, 0);
        let mut sharpness = mc_nbt::NbtCompound::new();
        sharpness.put_short("id", 16);
        sharpness.put_short("lvl", 2);
        let mut list = mc_nbt::NbtList::new();
        list.push_compound(sharpness).unwrap();
        let mut tag = mc_nbt::NbtCompound::new();
        tag.put_list("ench", list);
        sword.tag = Some(tag);
        g.player.inventory.main[0] = Some(sword);
        g.attack_entity(42);
        assert_eq!(g.effects.emitters.len(), 1);
        assert!(g.effects.misc.iter().all(|p| p.texture_index == 66));

        // 2002: the glass of a splash potion of healing, and its red
        // swirls, instant ones.
        g.effects.clear();
        g.play_aux_sfx(2002, 8, 64, 8, 16421);
        assert_eq!(g.effects.items.len(), 8);
        assert!(
            g.effects
                .items
                .iter()
                .all(|p| p.item.name == "potion" && p.damage == 16421)
        );
        assert_eq!(g.effects.misc.len(), 100);
        for p in &g.effects.misc {
            assert_eq!(p.kind, MiscKind::Spell { base: 144 });
            assert!(p.color[0] > 0.7 && p.color[2] < 0.15, "{:?}", p.color);
        }
        // 2003: an eye of ender's fragments.
        g.effects.clear();
        g.play_aux_sfx(2003, 8, 64, 8, 0);
        assert_eq!(g.effects.items.len(), 8);
        assert!(g.effects.items.iter().all(|p| p.item.name == "ender_eye"));
    }

    #[test]
    fn a_spawned_player_asks_for_its_skin_and_may_hide_its_cape() {
        use crate::entity::hides_cape;
        use crate::skins::{Found, Owner, Property, Slot};
        let (mut g, _server) = connected();
        assert_eq!(g.skin_requests, vec![super::super::SkinRequest::Local]);
        g.skin_requests.clear();
        let hide = || {
            vec![WatchedObject {
                index: 16,
                value: MetaValue::Byte(2),
            }]
        };
        g.handle_packet(ServerPacket::SpawnPlayer {
            entity_id: 42,
            uuid: "069a79f4-44e9-4726-a5be-fca90e38aaf5".into(),
            name: "Notch".into(),
            properties: vec![("textures".into(), "e30=".into(), "c2ln".into())],
            x: 0,
            y: 64 * 32,
            z: 0,
            yaw: 0,
            pitch: 0,
            current_item: 0,
            metadata: hide(),
        });
        let [super::super::SkinRequest::Other { entity_id, profile }] = g.skin_requests.as_slice()
        else {
            panic!("{:?}", g.skin_requests);
        };
        assert_eq!(*entity_id, 42);
        assert_eq!(
            profile.id.as_deref(),
            Some("069a79f444e94726a5befca90e38aaf5")
        );
        assert_eq!(profile.name, "Notch");
        assert_eq!(
            profile.properties,
            vec![Property {
                name: "textures".into(),
                value: "e30=".into(),
                signature: Some("c2ln".into()),
            }]
        );
        assert!(hides_cape(g.players[0].player_flags));

        // The skin manager's callbacks reach that player, not another of
        // the same id.
        let notch = Owner::Player {
            entity_id: 42,
            name: "Notch".into(),
        };
        g.set_player_texture(&Found {
            owner: notch,
            slot: Slot::Skin,
            location: "skins/abc".into(),
        });
        g.set_player_texture(&Found {
            owner: Owner::Player {
                entity_id: 42,
                name: "jeb_".into(),
            },
            slot: Slot::Cape,
            location: "skins/def".into(),
        });
        assert_eq!(g.players[0].textures.skin.as_deref(), Some("skins/abc"));
        assert!(g.players[0].textures.cape.is_none());
        g.set_player_texture(&Found {
            owner: Owner::Local,
            slot: Slot::OptifineCape,
            location: "capeof/Tester".into(),
        });
        assert_eq!(g.entity.textures.of_cape.as_deref(), Some("capeof/Tester"));

        // The client player's own watched byte 16.
        let id = g.entity.e.entity_id;
        g.handle_packet(ServerPacket::EntityMetadata {
            entity_id: id,
            metadata: hide(),
        });
        assert!(hides_cape(g.entity.player_flags));
        // A respawn makes a new client player, which asks again.
        g.handle_respawn(0, 1, 0, "default".into());
        assert_eq!(g.skin_requests.len(), 2);
        assert!(!hides_cape(g.entity.player_flags));
        assert!(g.entity.textures.of_cape.is_none());
    }

    #[test]
    fn single_player_hides_the_cape_as_the_options_say() {
        let mut g = Game::new(
            ClientWorld::new(),
            PlayerState::new(GameType::Survival),
            PlayerEntity::new(),
            0,
            0,
        );
        let settings = |show_cape| ClientPacket::ClientSettings {
            locale: "en_US".into(),
            view_distance: 8,
            chat_visibility: 0,
            chat_colors: true,
            difficulty: 2,
            show_cape,
        };
        g.send_settings(settings(false));
        assert!(crate::entity::hides_cape(g.entity.player_flags));
        g.send_settings(settings(true));
        assert!(!crate::entity::hides_cape(g.entity.player_flags));
        // A respawn asks for the new client player's skin.
        g.skin_requests.clear();
        g.respawn_at(0.0, 64.0, 0.0);
        assert_eq!(g.skin_requests, vec![super::super::SkinRequest::Local]);
    }

    #[test]
    fn the_player_list_follows_s38_and_s01() {
        let (mut g, _server) = connected();
        let list = |g: &Game| g.player_info_list();
        // currentServerMaxPlayers starts at 20.
        assert_eq!(list(&g), (Vec::new(), 20));
        let item = |name: &str, online: bool, ping: i16| ServerPacket::PlayerListItem {
            name: name.into(),
            online,
            ping,
        };
        g.handle_packet(item("Notch", true, 1000));
        g.handle_packet(item("jeb_", true, 35));
        g.handle_packet(item("Notch", true, 120));
        // Removing a name not listed does nothing.
        g.handle_packet(item("Steve", false, 9999));
        assert_eq!(
            list(&g).0,
            [("Notch".to_string(), 120), ("jeb_".to_string(), 35)]
        );
        g.handle_packet(item("Notch", false, 9999));
        g.handle_packet(item("Notch", true, 0));
        assert_eq!(
            list(&g).0,
            [("jeb_".to_string(), 35), ("Notch".to_string(), 0)]
        );
        // A join sets the slots; the list belongs to the connection and
        // stays.
        g.handle_join_game(JoinGame {
            entity_id: 7,
            hardcore: false,
            game_type: GameType::Survival,
            dimension: 0,
            difficulty: 1,
            max_players: 60,
            level_type: "default".into(),
        });
        assert_eq!(list(&g).1, 60);
        assert_eq!(list(&g).0.len(), 2);
        // In single player the integrated server lists the player alone,
        // at ping 0, out of 8.
        g.remote = None;
        g.username = "Tester".into();
        assert_eq!(list(&g), (vec![("Tester".to_string(), 0)], 8));
    }

    #[test]
    fn scoreboard_packets_fill_the_worlds_scoreboard() {
        let (mut g, _server) = connected();
        let team = |mode: i8, players: &[&str]| ServerPacket::Teams {
            name: "red".into(),
            mode,
            display_name: "Red".into(),
            prefix: "§c".into(),
            suffix: String::new(),
            friendly_flags: 3,
            players: players.iter().map(|p| p.to_string()).collect(),
        };
        g.handle_packet(ServerPacket::ScoreboardObjective {
            name: "kills".into(),
            display_name: "§eKills".into(),
            action: 0,
        });
        g.handle_packet(ServerPacket::DisplayScoreboard {
            position: 1,
            objective: "kills".into(),
        });
        g.handle_packet(ServerPacket::UpdateScore {
            player: "Notch".into(),
            action: 0,
            objective: "kills".into(),
            value: 3,
        });
        g.handle_packet(team(0, &["Notch"]));
        // Creating the team again throws in Java (a crash); here it
        // changes nothing and the game goes on.
        g.handle_packet(team(0, &["jeb_"]));
        g.handle_packet(ServerPacket::DisplayScoreboard {
            position: 5,
            objective: "kills".into(),
        });
        let board = |g: &Game| g.remote.as_ref().unwrap().scoreboard.clone();
        let b = board(&g);
        let kills = b.display_slot(1).unwrap();
        assert_eq!(b.objective(kills).display_name, "§eKills");
        assert_eq!(b.sorted_scores(kills), [("Notch".to_string(), 3)]);
        assert_eq!(b.format_player_name("Notch"), "§cNotch");
        assert_eq!(b.format_player_name("jeb_"), "jeb_");
        // The HUD borrows it and gives it back with what it added.
        let mut taken = g.take_scoreboard();
        *taken.score_mut("jeb_", Some(kills)) = 0;
        g.put_scoreboard(taken);
        assert_eq!(board(&g).sorted_scores(kills).len(), 2);
        // A dimension change keeps the scoreboard (setWorldScoreboard)...
        g.handle_respawn(-1, 1, 0, "default".into());
        assert_eq!(board(&g).display_slot(1), Some(kills));
        // ...a join makes a new world with a new one.
        g.handle_join_game(JoinGame {
            entity_id: 7,
            hardcore: false,
            game_type: GameType::Survival,
            dimension: 0,
            difficulty: 1,
            max_players: 20,
            level_type: "default".into(),
        });
        let b = board(&g);
        assert!(b.display_slot(1).is_none());
        assert!(b.get_objective("kills").is_none());
        assert!(b.team("red").is_none());
        // Single player's is empty.
        g.remote = None;
        assert!(g.take_scoreboard().display_slot(1).is_none());
    }

    /// The next packet the client sent.
    fn sent(s: &mut std::net::TcpStream) -> ClientPacket {
        let (id, mut buf) = mc_protocol::status::read_packet(s).unwrap();
        ClientPacket::decode(id, &mut buf).unwrap()
    }

    fn slot(name: &str, n: i32) -> Option<Slot> {
        Some(stack_to_slot(&ItemStack::new(
            item_by_name(name).unwrap(),
            n,
            0,
        )))
    }

    #[test]
    fn a_crafting_table_window_from_the_server() {
        let (mut g, mut server) = connected();
        g.player.inventory.main[30] = Some(ItemStack::new(item_by_name("dirt").unwrap(), 1, 0));
        // S2D: the window, where the player stands; the screen showing
        // empties the cursor.
        g.player.inventory.cursor = Some(ItemStack::new(item_by_name("stick").unwrap(), 1, 0));
        g.handle_packet(ServerPacket::OpenWindow {
            window_id: 5,
            inventory_type: 1,
            title: "Crafting".into(),
            slot_count: 9,
            use_title: true,
            entity_id: None,
        });
        assert_eq!(g.ui, [UiRequest::OpenWorkbench(5)]);
        let w = g.player.workbench.as_ref().unwrap();
        assert_eq!((w.window_id, w.pos), (5, (8, 65, 8)));
        assert!(g.player.inventory.cursor.is_none());
        // S30: result, grid, inventory, hotbar.
        let mut items = vec![None; 46];
        items[0] = slot("diamond", 1);
        items[1] = slot("log", 1);
        items[10] = slot("stone", 7);
        items[37] = slot("apple", 2);
        g.handle_packet(ServerPacket::WindowItems {
            window_id: 5,
            items,
        });
        let w = g.player.workbench.as_ref().unwrap();
        assert_eq!(w.grid[0].as_ref().unwrap().item.name, "log");
        assert_eq!(w.result.as_ref().unwrap().item.name, "planks", "recomputed");
        let inv = &g.player.inventory;
        assert_eq!(inv.main[9].as_ref().unwrap().item.name, "stone");
        assert_eq!(inv.main[0].as_ref().unwrap().item.name, "apple");
        assert!(inv.main[30].is_none(), "the window's slots, all of them");
        // S2F for the grid; one for the player's own window leaves the
        // inventory alone while another is open (but not the hotbar).
        g.handle_set_slot(5, 2, slot_to_stack(slot("log", 1)));
        g.handle_set_slot(0, 9, slot_to_stack(slot("gold_ingot", 1)));
        g.handle_set_slot(0, 36, slot_to_stack(slot("bread", 1)));
        let inv = &g.player.inventory;
        assert_eq!(inv.main[9].as_ref().unwrap().item.name, "stone");
        assert_eq!(inv.main[0].as_ref().unwrap().item.name, "bread");
        assert!(g.player.workbench.as_ref().unwrap().grid[1].is_some());
        // Clicks go to window 5 with its own transaction numbers.
        g.player.container_actions.push(ContainerAction::Click {
            window_id: 5,
            slot: 0,
            button: 0,
            mode: 0,
            item: None,
        });
        g.player.container_actions.push(ContainerAction::Click {
            window_id: 0,
            slot: 9,
            button: 0,
            mode: 0,
            item: None,
        });
        g.drain_container_actions();
        let click = |window_id, slot, action| ClientPacket::ClickWindow {
            window_id,
            slot,
            button: 0,
            action,
            mode: 0,
            item: None,
        };
        assert_eq!(sent(&mut server), click(5, 0, 1));
        assert_eq!(sent(&mut server), click(0, 9, 1));
        // S32: a refused click on the window is acknowledged on it; one
        // for a window not open is not.
        for window_id in [3, 5] {
            g.handle_packet(ServerPacket::ConfirmTransaction {
                window_id,
                action: 1,
                accepted: false,
            });
        }
        assert_eq!(
            sent(&mut server),
            ClientPacket::ConfirmTransaction {
                window_id: 5,
                action: 1,
                accepted: true,
            }
        );
        // S2E closes it, whatever the window.
        g.ui.clear();
        g.handle_packet(ServerPacket::CloseWindow { window_id: 5 });
        assert!(g.player.workbench.is_none());
        assert_eq!(g.ui, [UiRequest::CloseScreen]);
        // Another window opens with its numbers from 1 again; a type not
        // ported is closed at once.
        g.handle_packet(ServerPacket::OpenWindow {
            window_id: 6,
            inventory_type: 1,
            title: "Crafting".into(),
            slot_count: 9,
            use_title: true,
            entity_id: None,
        });
        g.player.container_actions.push(ContainerAction::Click {
            window_id: 6,
            slot: 1,
            button: 0,
            mode: 0,
            item: None,
        });
        g.player
            .container_actions
            .push(ContainerAction::Close { window_id: 6 });
        g.drain_container_actions();
        assert_eq!(sent(&mut server), click(6, 1, 1));
        assert_eq!(
            sent(&mut server),
            ClientPacket::CloseWindow { window_id: 6 }
        );
        g.handle_packet(ServerPacket::OpenWindow {
            window_id: 7,
            inventory_type: 4,
            title: "Enchant".into(),
            slot_count: 0,
            use_title: false,
            entity_id: None,
        });
        assert_eq!(
            sent(&mut server),
            ClientPacket::CloseWindow { window_id: 7 }
        );
    }

    #[test]
    fn projectiles_from_the_server() {
        let (mut g, _server) = connected();
        g.entity.e.entity_id = 1;
        let spawn = |entity_id, kind, data, speed| ServerPacket::SpawnObject {
            entity_id,
            kind,
            x: 8 * 32,
            y: 70 * 32,
            z: 8 * 32,
            pitch: 0,
            yaw: 0,
            data,
            speed,
        };
        // S0E 60: an arrow the local player shot, its velocity in the
        // packet; S1C 16 marks it critical.
        g.handle_packet(spawn(10, 60, 1, Some((8000, 0, 0))));
        g.handle_packet(ServerPacket::EntityMetadata {
            entity_id: 10,
            metadata: vec![WatchedObject {
                index: 16,
                value: MetaValue::Byte(1),
            }],
        });
        let Some(EntityRef::Projectile(i)) = g.find_entity(10) else {
            panic!("no arrow");
        };
        let Projectile::Arrow(a) = &g.projectiles[i] else {
            panic!("not an arrow");
        };
        assert_eq!((a.shooter, a.critical), (Some(1), true));
        assert_eq!((a.e.motion_x, a.e.rotation_yaw), (1.0, 90.0));
        // A Flame arrow: S1C 0, the flags every entity has, sets it alight
        // (`isBurning` on a client world).
        assert!(!g.projectiles[i].entity().is_burning());
        g.handle_packet(ServerPacket::EntityMetadata {
            entity_id: 10,
            metadata: vec![WatchedObject {
                index: 0,
                value: MetaValue::Byte(1),
            }],
        });
        assert!(g.projectiles[i].entity().is_burning());
        // An arrow whose data is its own id has no shooter.
        g.handle_packet(spawn(11, 60, 11, Some((0, -8000, 0))));
        let Some(EntityRef::Projectile(i)) = g.find_entity(11) else {
            panic!("no arrow");
        };
        assert!(matches!(&g.projectiles[i], Projectile::Arrow(a) if a.shooter.is_none()));
        // 73: the potion's damage value; no velocity until S12.
        g.handle_packet(spawn(12, 73, 16421, Some((8000, 0, 0))));
        let Some(EntityRef::Projectile(i)) = g.find_entity(12) else {
            panic!("no potion");
        };
        let Projectile::Thrown(t) = &g.projectiles[i] else {
            panic!("not thrown");
        };
        assert_eq!(t.kind, ThrownKind::Potion(16421));
        assert_eq!(t.e.motion_x, 0.0);
        g.handle_packet(ServerPacket::EntityVelocity {
            entity_id: 12,
            vx: 0,
            vy: 4000,
            vz: 0,
        });
        assert_eq!(g.projectiles[i].entity().motion_y, 0.5);
        // 90: a hook only for a player; it makes the rod show cast.
        g.handle_packet(spawn(13, 90, 99, None));
        assert!(g.find_entity(13).is_none());
        g.handle_packet(spawn(13, 90, 1, None));
        assert!(g.is_fishing(1));
        // A position glides the hook there and restores its velocity.
        g.handle_packet(ServerPacket::EntityVelocity {
            entity_id: 13,
            vx: 800,
            vy: 0,
            vz: 0,
        });
        g.handle_packet(ServerPacket::EntityTeleport {
            entity_id: 13,
            x: 11 * 32,
            y: 70 * 32,
            z: 8 * 32,
            yaw: 0,
            pitch: 0,
        });
        let Some(EntityRef::Projectile(i)) = g.find_entity(13) else {
            panic!("no hook");
        };
        assert_eq!(g.projectiles[i].entity().pos_x, 8.0, "not there yet");
        assert_eq!(g.projectiles[i].entity().motion_x, 0.1);
        // S13 takes them away, and the rod is wound in.
        g.handle_packet(ServerPacket::DestroyEntities {
            ids: vec![10, 11, 12, 13],
        });
        assert!(g.projectiles.is_empty());
        assert!(!g.is_fishing(1));
    }

    #[test]
    fn a_dispenser_window_from_the_server() {
        let (mut g, mut server) = connected();
        g.player.inventory.cursor = Some(ItemStack::new(item_by_name("stick").unwrap(), 1, 0));
        // S2D type 3: a TileEntityDispenser, named only when the server
        // says so.
        g.handle_packet(ServerPacket::OpenWindow {
            window_id: 6,
            inventory_type: 3,
            title: "ignored".into(),
            slot_count: 9,
            use_title: false,
            entity_id: None,
        });
        assert_eq!(g.ui, [UiRequest::OpenDispenser(6)]);
        assert_eq!(g.player.open_window_id(), 6);
        assert!(g.player.inventory.cursor.is_none());
        let d = g.player.dispenser.as_ref().unwrap();
        assert_eq!(
            (d.title.as_str(), d.custom_title),
            ("container.dispenser", false)
        );
        // S30: the nine slots, the inventory, the hotbar.
        let arrows = stack_to_slot(&ItemStack::new(item_by_name("arrow").unwrap(), 33, 0));
        let dirt = stack_to_slot(&ItemStack::new(item_by_name("dirt").unwrap(), 2, 0));
        let mut items = vec![None; 45];
        items[4] = Some(arrows);
        items[9] = Some(dirt.clone());
        items[44] = Some(dirt);
        g.handle_packet(ServerPacket::WindowItems {
            window_id: 6,
            items,
        });
        let d = g.player.dispenser.as_ref().unwrap();
        assert_eq!(d.items[4].as_ref().map(|s| s.size), Some(33));
        assert_eq!(g.player.inventory.main[9].as_ref().map(|s| s.size), Some(2));
        assert_eq!(g.player.inventory.main[8].as_ref().map(|s| s.size), Some(2));
        // S2F: one slot; another window's is dropped.
        let tnt = stack_to_slot(&ItemStack::new(item_by_name("tnt").unwrap(), 1, 0));
        g.handle_packet(ServerPacket::SetSlot {
            window_id: 6,
            slot: 0,
            item: Some(tnt.clone()),
        });
        g.handle_packet(ServerPacket::SetSlot {
            window_id: 5,
            slot: 1,
            item: Some(tnt),
        });
        let d = g.player.dispenser.as_ref().unwrap();
        assert!(d.items[0].is_some() && d.items[1].is_none());
        // A click on the window counts its own transactions; the window
        // closes with C0D.
        g.player.container_actions.push(ContainerAction::Click {
            window_id: 6,
            slot: 4,
            button: 0,
            mode: 0,
            item: None,
        });
        g.player
            .container_actions
            .push(ContainerAction::Close { window_id: 6 });
        g.drain_container_actions();
        assert_eq!(
            sent(&mut server),
            ClientPacket::ClickWindow {
                window_id: 6,
                slot: 4,
                button: 0,
                action: 1,
                mode: 0,
                item: None,
            }
        );
        assert_eq!(
            sent(&mut server),
            ClientPacket::CloseWindow { window_id: 6 }
        );
        assert!(g.player.dispenser.is_none());
        // S2D type 10: a dropper, here with a name of its own.
        g.handle_packet(ServerPacket::OpenWindow {
            window_id: 7,
            inventory_type: 10,
            title: "Sorter".into(),
            slot_count: 9,
            use_title: true,
            entity_id: None,
        });
        let d = g.player.dispenser.as_ref().unwrap();
        assert_eq!((d.title.as_str(), d.custom_title), ("Sorter", true));
        g.handle_packet(ServerPacket::OpenWindow {
            window_id: 8,
            inventory_type: 10,
            title: "Sorter".into(),
            slot_count: 9,
            use_title: false,
            entity_id: None,
        });
        let d = g.player.dispenser.as_ref().unwrap();
        assert_eq!((d.window_id, d.title.as_str()), (8, "container.dropper"));
        // S2E closes it; another window type replaces it.
        g.handle_packet(ServerPacket::CloseWindow { window_id: 8 });
        assert!(g.player.dispenser.is_none());
        g.handle_packet(ServerPacket::OpenWindow {
            window_id: 9,
            inventory_type: 3,
            title: String::new(),
            slot_count: 9,
            use_title: false,
            entity_id: None,
        });
        g.handle_packet(ServerPacket::OpenWindow {
            window_id: 10,
            inventory_type: 2,
            title: String::new(),
            slot_count: 3,
            use_title: false,
            entity_id: None,
        });
        assert!(g.player.dispenser.is_none());
        assert_eq!(g.player.open_window_id(), 10);
    }

    #[test]
    fn a_furnace_window_from_the_server() {
        let (mut g, mut server) = connected();
        g.player.inventory.cursor = Some(ItemStack::new(item_by_name("stick").unwrap(), 1, 0));
        // S2D type 2: the title only counts when the server says so.
        g.handle_packet(ServerPacket::OpenWindow {
            window_id: 4,
            inventory_type: 2,
            title: "ignored".into(),
            slot_count: 3,
            use_title: false,
            entity_id: None,
        });
        assert_eq!(g.ui, [UiRequest::OpenFurnace(4)]);
        assert_eq!(g.player.open_window_id(), 4);
        assert!(g.player.inventory.cursor.is_none());
        let f = g.player.furnace.as_ref().unwrap();
        assert_eq!(
            (f.title.as_str(), f.custom_title),
            ("container.furnace", false)
        );
        // S30: the furnace's three slots, the inventory, the hotbar.
        let coal = stack_to_slot(&ItemStack::new(item_by_name("coal").unwrap(), 5, 0));
        let ore = stack_to_slot(&ItemStack::new(item_by_name("iron_ore").unwrap(), 2, 0));
        let mut items = vec![None; 39];
        items[1] = Some(coal);
        items[3] = Some(ore.clone());
        items[38] = Some(ore);
        g.handle_packet(ServerPacket::WindowItems {
            window_id: 4,
            items,
        });
        let f = g.player.furnace.as_ref().unwrap();
        assert_eq!(f.items[1].as_ref().map(|s| s.size), Some(5));
        assert_eq!(g.player.inventory.main[9].as_ref().map(|s| s.size), Some(2));
        assert_eq!(g.player.inventory.main[8].as_ref().map(|s| s.size), Some(2));
        // S31: the progress bars; another window's are dropped.
        for (property, value) in [(0, 80), (1, 1500), (2, 1600)] {
            g.handle_packet(ServerPacket::WindowProperty {
                window_id: 4,
                property,
                value,
            });
        }
        g.handle_packet(ServerPacket::WindowProperty {
            window_id: 5,
            property: 0,
            value: 3,
        });
        let f = g.player.furnace.as_mut().unwrap();
        assert_eq!(
            (f.cook_time, f.burn_time, f.item_burn_time),
            (80, 1500, 1600)
        );
        assert_eq!(f.cook_progress_scaled(24), 9);
        assert_eq!(f.burn_time_remaining_scaled(13), 12);
        // Output taken pays nothing on a server's world; the window closes
        // with C0D.
        g.player
            .smelted
            .push((ItemStack::new(item_by_name("iron_ingot").unwrap(), 1, 0), 3));
        g.player
            .container_actions
            .push(ContainerAction::Close { window_id: 4 });
        g.drain_container_actions();
        assert_eq!(
            sent(&mut server),
            ClientPacket::CloseWindow { window_id: 4 }
        );
        assert!(g.player.furnace.is_none());
        assert_eq!(g.player.xp_total, 0);
        assert!(g.player.smelted.is_empty());
        // A named furnace keeps its name.
        g.handle_packet(ServerPacket::OpenWindow {
            window_id: 5,
            inventory_type: 2,
            title: "Kiln".into(),
            slot_count: 3,
            use_title: true,
            entity_id: None,
        });
        let f = g.player.furnace.as_ref().unwrap();
        assert_eq!((f.title.as_str(), f.custom_title), ("Kiln", true));
        // S2E closes it.
        g.handle_packet(ServerPacket::CloseWindow { window_id: 5 });
        assert!(g.player.furnace.is_none());
    }

    #[test]
    fn a_chest_window_from_the_server() {
        let (mut g, mut server) = connected();
        g.player.inventory.cursor = Some(ItemStack::new(item_by_name("stick").unwrap(), 1, 0));
        g.player.inventory.main[30] = Some(ItemStack::new(item_by_name("dirt").unwrap(), 1, 0));
        // S2D type 0: an InventoryBasic of the server's name and size.
        g.handle_packet(ServerPacket::OpenWindow {
            window_id: 3,
            inventory_type: 0,
            title: "container.chestDouble".into(),
            slot_count: 54,
            use_title: false,
            entity_id: None,
        });
        assert_eq!(g.ui, [UiRequest::OpenChest(3)]);
        let c = g.player.chest.as_ref().unwrap();
        assert_eq!(
            (c.window_id, c.rows(), c.title.as_str(), c.custom_title),
            (3, 6, "container.chestDouble", false)
        );
        assert!(g.player.inventory.cursor.is_none());
        assert_eq!(g.player.open_window_id(), 3);
        // S30: the chest's 54 slots, the inventory, the hotbar.
        let mut items = vec![None; 90];
        items[0] = slot("diamond", 2);
        items[53] = slot("log", 4);
        items[54] = slot("stone", 7);
        items[81] = slot("apple", 1);
        g.handle_packet(ServerPacket::WindowItems {
            window_id: 3,
            items,
        });
        let c = g.player.chest.as_ref().unwrap();
        assert_eq!(c.items[0].as_ref().unwrap().size, 2);
        assert_eq!(c.items[53].as_ref().unwrap().item.name, "log");
        let inv = &g.player.inventory;
        assert_eq!(inv.main[9].as_ref().unwrap().item.name, "stone");
        assert_eq!(inv.main[0].as_ref().unwrap().item.name, "apple");
        assert!(inv.main[30].is_none());
        // S2F: a chest slot, then a hotbar slot through the window.
        g.handle_set_slot(3, 1, slot_to_stack(slot("gold_ingot", 3)));
        g.handle_set_slot(3, 82, slot_to_stack(slot("bread", 5)));
        assert_eq!(
            g.player.chest.as_ref().unwrap().items[1]
                .as_ref()
                .unwrap()
                .size,
            3
        );
        assert_eq!(
            g.player.inventory.main[1].as_ref().unwrap().item.name,
            "bread"
        );
        // Clicks carry the window's own transaction numbers; closing the
        // screen sends C0D and the window is gone.
        g.player.container_actions.push(ContainerAction::Click {
            window_id: 3,
            slot: 53,
            button: 0,
            mode: 1,
            item: None,
        });
        g.player
            .container_actions
            .push(ContainerAction::Close { window_id: 3 });
        g.drain_container_actions();
        assert_eq!(
            sent(&mut server),
            ClientPacket::ClickWindow {
                window_id: 3,
                slot: 53,
                button: 0,
                action: 1,
                mode: 1,
                item: None,
            }
        );
        assert_eq!(
            sent(&mut server),
            ClientPacket::CloseWindow { window_id: 3 }
        );
        assert!(g.player.chest.is_none());
        assert_eq!(g.player.open_window_id(), 0);
        // S24 event 1 for the chest there: how many players use it, which
        // opens its lid; one for another block is dropped.
        g.world.insert(Chunk::new(0, 0, true));
        g.world.set_block(1, 64, 3, 54, 2);
        g.handle_packet(ServerPacket::BlockAction {
            x: 1,
            y: 64,
            z: 3,
            event_id: 1,
            event_param: 2,
            block: 54,
        });
        g.handle_packet(ServerPacket::BlockAction {
            x: 1,
            y: 64,
            z: 3,
            event_id: 1,
            event_param: 0,
            block: 146,
        });
        assert_eq!(g.chest_lids[&(1, 64, 3)].players, 2);
        g.tick_chest_lids();
        assert!((g.chest_lids[&(1, 64, 3)].angle - 0.1).abs() < 1e-6);
        // A client's world is silent: the server sends the sound.
        assert!(g.events.0.is_empty());
    }

    #[test]
    fn a_client_lights_the_redstone_ore_it_hits_before_the_server_says_so() {
        let (mut g, mut server) = connected();
        g.world.insert(Chunk::new(0, 0, true));
        g.world.set_block(8, 62, 9, 73, 0);
        g.click_block(8, 62, 9, 1);
        assert!(matches!(
            sent(&mut server),
            ClientPacket::PlayerDigging { status: 0, .. }
        ));
        // The client's own onBlockClicked: lit on its world, a speck on
        // each open face but the bottom one (vanilla tests `py < 0`, which
        // the speck under the ore never is).
        assert_eq!(g.world.block(8, 62, 9), 74);
        assert_eq!(g.effects.misc.len(), 5);
        assert!(g.effects.misc.iter().all(|p| p.e.pos_y >= 62.0));
        // With damage left from another block the client's world leaves
        // the ore to the server.
        g.world.set_block(8, 62, 9, 73, 0);
        g.effects.clear();
        g.reset_block_removing();
        let _ = sent(&mut server);
        g.controller.cur_block_damage = 0.5;
        g.click_block(8, 62, 9, 1);
        assert_eq!(g.world.block(8, 62, 9), 73);
        assert!(g.effects.misc.is_empty());
    }
}
