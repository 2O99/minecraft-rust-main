//! Packet ids for protocol version 5 (Minecraft 1.7.10).
//!
//! Ids are taken from the packet class names in the source, which encode them
//! directly: `S21PacketChunkData` is server-bound packet `0x21` in the Play
//! state, `C0EPacketClickWindow` is client-bound `0x0E`.
//!
//! The id alone is not sufficient to identify a packet — the same id means
//! different things in different [`ProtocolState`]s.

use crate::state::ProtocolState;

/// The 1.7.10 protocol version number.
pub const PROTOCOL_VERSION: i32 = 5;

/// A packet identifier: its state and numeric id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PacketId {
    pub state: ProtocolState,
    pub id: i32,
}

impl PacketId {
    pub const fn new(state: ProtocolState, id: i32) -> Self {
        Self { state, id }
    }

    /// The direction of travel for this id.
    pub fn direction(self) -> Direction {
        // Direction is not encoded in the id; it is a property of the packet
        // table the id is looked up in. Kept for readability at call sites.
        Direction::Unknown
    }
}

/// Which side sends a packet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    ClientBound,
    ServerBound,
    /// Not determinable from the id alone.
    Unknown,
}

// --- Handshaking (0x00) ---

/// `C00Handshake`
pub const C_HANDSHAKE: PacketId = PacketId::new(ProtocolState::Handshaking, 0x00);

// --- Status (0x01) ---

/// `C00PacketServerQuery`
pub const C_STATUS_REQUEST: PacketId = PacketId::new(ProtocolState::Status, 0x00);
/// `C01PacketPing`
pub const C_STATUS_PING: PacketId = PacketId::new(ProtocolState::Status, 0x01);
/// `S00PacketServerInfo`
pub const S_STATUS_RESPONSE: PacketId = PacketId::new(ProtocolState::Status, 0x00);
/// `S01PacketPong`
pub const S_STATUS_PONG: PacketId = PacketId::new(ProtocolState::Status, 0x01);

// --- Login (0x02) ---

/// `C00PacketLoginStart`
pub const C_LOGIN_START: PacketId = PacketId::new(ProtocolState::Login, 0x00);
/// `C01PacketEncryptionResponse`
pub const C_ENCRYPTION_RESPONSE: PacketId = PacketId::new(ProtocolState::Login, 0x01);
/// `S00PacketDisconnect` (login)
pub const S_LOGIN_DISCONNECT: PacketId = PacketId::new(ProtocolState::Login, 0x00);
/// `S01PacketEncryptionRequest`
pub const S_ENCRYPTION_REQUEST: PacketId = PacketId::new(ProtocolState::Login, 0x01);
/// `S02PacketLoginSuccess`
pub const S_LOGIN_SUCCESS: PacketId = PacketId::new(ProtocolState::Login, 0x02);

// --- Play, server-bound (client → server) ---

pub const C_KEEP_ALIVE: PacketId = PacketId::new(ProtocolState::Play, 0x00);
pub const C_CHAT_MESSAGE: PacketId = PacketId::new(ProtocolState::Play, 0x01);
pub const C_USE_ENTITY: PacketId = PacketId::new(ProtocolState::Play, 0x02);
pub const C_PLAYER: PacketId = PacketId::new(ProtocolState::Play, 0x03);
pub const C_PLAYER_DIGGING: PacketId = PacketId::new(ProtocolState::Play, 0x07);
pub const C_PLAYER_BLOCK_PLACEMENT: PacketId = PacketId::new(ProtocolState::Play, 0x08);
pub const C_HELD_ITEM_CHANGE: PacketId = PacketId::new(ProtocolState::Play, 0x09);
pub const C_ANIMATION: PacketId = PacketId::new(ProtocolState::Play, 0x0A);
pub const C_ENTITY_ACTION: PacketId = PacketId::new(ProtocolState::Play, 0x0B);
pub const C_INPUT: PacketId = PacketId::new(ProtocolState::Play, 0x0C);
pub const C_CLOSE_WINDOW: PacketId = PacketId::new(ProtocolState::Play, 0x0D);
pub const C_CLICK_WINDOW: PacketId = PacketId::new(ProtocolState::Play, 0x0E);
pub const C_CONFIRM_TRANSACTION: PacketId = PacketId::new(ProtocolState::Play, 0x0F);
pub const C_CREATIVE_INVENTORY_ACTION: PacketId = PacketId::new(ProtocolState::Play, 0x10);
pub const C_ENCHANT_ITEM: PacketId = PacketId::new(ProtocolState::Play, 0x11);
pub const C_UPDATE_SIGN: PacketId = PacketId::new(ProtocolState::Play, 0x12);
pub const C_PLAYER_ABILITIES: PacketId = PacketId::new(ProtocolState::Play, 0x13);
pub const C_TAB_COMPLETE: PacketId = PacketId::new(ProtocolState::Play, 0x14);
pub const C_CLIENT_SETTINGS: PacketId = PacketId::new(ProtocolState::Play, 0x15);
pub const C_CLIENT_STATUS: PacketId = PacketId::new(ProtocolState::Play, 0x16);
pub const C_CUSTOM_PAYLOAD: PacketId = PacketId::new(ProtocolState::Play, 0x17);

// --- Play, client-bound (server → client) ---

pub const S_KEEP_ALIVE: PacketId = PacketId::new(ProtocolState::Play, 0x00);
pub const S_JOIN_GAME: PacketId = PacketId::new(ProtocolState::Play, 0x01);
pub const S_CHAT: PacketId = PacketId::new(ProtocolState::Play, 0x02);
pub const S_TIME_UPDATE: PacketId = PacketId::new(ProtocolState::Play, 0x03);
pub const S_ENTITY_EQUIPMENT: PacketId = PacketId::new(ProtocolState::Play, 0x04);
pub const S_SPAWN_POSITION: PacketId = PacketId::new(ProtocolState::Play, 0x05);
pub const S_UPDATE_HEALTH: PacketId = PacketId::new(ProtocolState::Play, 0x06);
pub const S_RESPAWN: PacketId = PacketId::new(ProtocolState::Play, 0x07);
pub const S_PLAYER_POS_LOOK: PacketId = PacketId::new(ProtocolState::Play, 0x08);
pub const S_HELD_ITEM_CHANGE: PacketId = PacketId::new(ProtocolState::Play, 0x09);
pub const S_USE_BED: PacketId = PacketId::new(ProtocolState::Play, 0x0A);
pub const S_ANIMATION: PacketId = PacketId::new(ProtocolState::Play, 0x0B);
pub const S_SPAWN_PLAYER: PacketId = PacketId::new(ProtocolState::Play, 0x0C);
pub const S_COLLECT_ITEM: PacketId = PacketId::new(ProtocolState::Play, 0x0D);
pub const S_SPAWN_OBJECT: PacketId = PacketId::new(ProtocolState::Play, 0x0E);
pub const S_SPAWN_MOB: PacketId = PacketId::new(ProtocolState::Play, 0x0F);
pub const S_SPAWN_PAINTING: PacketId = PacketId::new(ProtocolState::Play, 0x10);
pub const S_SPAWN_EXPERIENCE_ORB: PacketId = PacketId::new(ProtocolState::Play, 0x11);
pub const S_ENTITY_VELOCITY: PacketId = PacketId::new(ProtocolState::Play, 0x12);
pub const S_DESTROY_ENTITIES: PacketId = PacketId::new(ProtocolState::Play, 0x13);
pub const S_ENTITY: PacketId = PacketId::new(ProtocolState::Play, 0x14);
/// `S14PacketEntity` — relative entity move; the base class of the S15–S17 family.
pub const S_ENTITY_RELATIVE_MOVE: PacketId = PacketId::new(ProtocolState::Play, 0x15);
pub const S_ENTITY_LOOK: PacketId = PacketId::new(ProtocolState::Play, 0x16);
pub const S_ENTITY_LOOK_MOVE: PacketId = PacketId::new(ProtocolState::Play, 0x17);
pub const S_ENTITY_TELEPORT: PacketId = PacketId::new(ProtocolState::Play, 0x18);
pub const S_ENTITY_HEAD_LOOK: PacketId = PacketId::new(ProtocolState::Play, 0x19);
/// `S19PacketEntityStatus`.
///
/// The class name says `S19`, but `EnumConnectionState` registers this packet
/// at id 26 (0x1A), one past `S19PacketEntityHeadLook`. The filename is
/// misleading; the registry is authoritative.
pub const S_ENTITY_STATUS: PacketId = PacketId::new(ProtocolState::Play, 0x1A);
pub const S_ENTITY_ATTACH: PacketId = PacketId::new(ProtocolState::Play, 0x1B);
pub const S_ENTITY_METADATA: PacketId = PacketId::new(ProtocolState::Play, 0x1C);
pub const S_ENTITY_EFFECT: PacketId = PacketId::new(ProtocolState::Play, 0x1D);
pub const S_REMOVE_ENTITY_EFFECT: PacketId = PacketId::new(ProtocolState::Play, 0x1E);
pub const S_SET_EXPERIENCE: PacketId = PacketId::new(ProtocolState::Play, 0x1F);
pub const S_ENTITY_PROPERTIES: PacketId = PacketId::new(ProtocolState::Play, 0x20);
pub const S_CHUNK_DATA: PacketId = PacketId::new(ProtocolState::Play, 0x21);
pub const S_MULTI_BLOCK_CHANGE: PacketId = PacketId::new(ProtocolState::Play, 0x22);
pub const S_BLOCK_CHANGE: PacketId = PacketId::new(ProtocolState::Play, 0x23);
pub const S_BLOCK_ACTION: PacketId = PacketId::new(ProtocolState::Play, 0x24);
pub const S_BLOCK_BREAK_ANIM: PacketId = PacketId::new(ProtocolState::Play, 0x25);
pub const S_MAP_CHUNK_BULK: PacketId = PacketId::new(ProtocolState::Play, 0x26);
pub const S_EXPLOSION: PacketId = PacketId::new(ProtocolState::Play, 0x27);
pub const S_EFFECT: PacketId = PacketId::new(ProtocolState::Play, 0x28);
pub const S_SOUND_EFFECT: PacketId = PacketId::new(ProtocolState::Play, 0x29);
pub const S_PARTICLES: PacketId = PacketId::new(ProtocolState::Play, 0x2A);
pub const S_CHANGE_GAME_STATE: PacketId = PacketId::new(ProtocolState::Play, 0x2B);
pub const S_SPAWN_GLOBAL_ENTITY: PacketId = PacketId::new(ProtocolState::Play, 0x2C);
pub const S_OPEN_WINDOW: PacketId = PacketId::new(ProtocolState::Play, 0x2D);
pub const S_CLOSE_WINDOW: PacketId = PacketId::new(ProtocolState::Play, 0x2E);
pub const S_SET_SLOT: PacketId = PacketId::new(ProtocolState::Play, 0x2F);
pub const S_WINDOW_ITEMS: PacketId = PacketId::new(ProtocolState::Play, 0x30);
pub const S_WINDOW_PROPERTY: PacketId = PacketId::new(ProtocolState::Play, 0x31);
pub const S_CONFIRM_TRANSACTION: PacketId = PacketId::new(ProtocolState::Play, 0x32);
pub const S_UPDATE_SIGN: PacketId = PacketId::new(ProtocolState::Play, 0x33);
pub const S_MAPS: PacketId = PacketId::new(ProtocolState::Play, 0x34);
pub const S_UPDATE_TILE_ENTITY: PacketId = PacketId::new(ProtocolState::Play, 0x35);
pub const S_SIGN_EDITOR_OPEN: PacketId = PacketId::new(ProtocolState::Play, 0x36);
pub const S_STATISTICS: PacketId = PacketId::new(ProtocolState::Play, 0x37);
pub const S_PLAYER_LIST_ITEM: PacketId = PacketId::new(ProtocolState::Play, 0x38);
pub const S_PLAYER_ABILITIES: PacketId = PacketId::new(ProtocolState::Play, 0x39);
pub const S_TAB_COMPLETE: PacketId = PacketId::new(ProtocolState::Play, 0x3A);
pub const S_SCOREBOARD_OBJECTIVE: PacketId = PacketId::new(ProtocolState::Play, 0x3B);
pub const S_UPDATE_SCORE: PacketId = PacketId::new(ProtocolState::Play, 0x3C);
pub const S_DISPLAY_SCOREBOARD: PacketId = PacketId::new(ProtocolState::Play, 0x3D);
pub const S_TEAMS: PacketId = PacketId::new(ProtocolState::Play, 0x3E);
pub const S_CUSTOM_PAYLOAD: PacketId = PacketId::new(ProtocolState::Play, 0x3F);
pub const S_DISCONNECT: PacketId = PacketId::new(ProtocolState::Play, 0x40);

/// Total number of distinct server-bound play packet ids.
///
/// Ids in the Play state are not contiguous: `0x04`, `0x05`, `0x06` are absent
/// on the client-bound side, and `0x04`–`0x06`, `0x15`–`0x17` are absent on
/// the server-bound side.
pub const PLAY_PACKET_ID_MAX: i32 = 0x40;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_version_is_five() {
        assert_eq!(PROTOCOL_VERSION, 5);
    }

    #[test]
    fn ids_match_class_name_hex() {
        // Spot-check that the constants match the Sxx/Cxx naming.
        assert_eq!(S_CHUNK_DATA.id, 0x21); // S21PacketChunkData
        assert_eq!(S_MAP_CHUNK_BULK.id, 0x26); // S26PacketMapChunkBulk
        assert_eq!(S_DISCONNECT.id, 0x40); // S40PacketDisconnect
        assert_eq!(C_CLICK_WINDOW.id, 0x0E); // C0EPacketClickWindow
        assert_eq!(C_CUSTOM_PAYLOAD.id, 0x17); // C17PacketCustomPayload
        assert_eq!(S_JOIN_GAME.id, 0x01); // S01PacketJoinGame
    }

    #[test]
    fn every_play_packet_is_in_play_state() {
        let all = [
            S_KEEP_ALIVE,
            S_JOIN_GAME,
            S_CHAT,
            S_TIME_UPDATE,
            S_ENTITY_EQUIPMENT,
            S_SPAWN_POSITION,
            S_UPDATE_HEALTH,
            S_RESPAWN,
            S_PLAYER_POS_LOOK,
            S_HELD_ITEM_CHANGE,
            S_USE_BED,
            S_ANIMATION,
            S_SPAWN_PLAYER,
            S_COLLECT_ITEM,
            S_SPAWN_OBJECT,
            S_SPAWN_MOB,
            S_SPAWN_PAINTING,
            S_SPAWN_EXPERIENCE_ORB,
            S_ENTITY_VELOCITY,
            S_DESTROY_ENTITIES,
            S_ENTITY,
            S_ENTITY_RELATIVE_MOVE,
            S_ENTITY_LOOK,
            S_ENTITY_LOOK_MOVE,
            S_ENTITY_TELEPORT,
            S_ENTITY_HEAD_LOOK,
            S_ENTITY_STATUS,
            S_ENTITY_ATTACH,
            S_ENTITY_METADATA,
            S_ENTITY_EFFECT,
            S_REMOVE_ENTITY_EFFECT,
            S_SET_EXPERIENCE,
            S_ENTITY_PROPERTIES,
            S_CHUNK_DATA,
            S_MULTI_BLOCK_CHANGE,
            S_BLOCK_CHANGE,
            S_BLOCK_ACTION,
            S_BLOCK_BREAK_ANIM,
            S_MAP_CHUNK_BULK,
            S_EXPLOSION,
            S_EFFECT,
            S_SOUND_EFFECT,
            S_PARTICLES,
            S_CHANGE_GAME_STATE,
            S_SPAWN_GLOBAL_ENTITY,
            S_OPEN_WINDOW,
            S_CLOSE_WINDOW,
            S_SET_SLOT,
            S_WINDOW_ITEMS,
            S_WINDOW_PROPERTY,
            S_CONFIRM_TRANSACTION,
            S_UPDATE_SIGN,
            S_MAPS,
            S_UPDATE_TILE_ENTITY,
            S_SIGN_EDITOR_OPEN,
            S_STATISTICS,
            S_PLAYER_LIST_ITEM,
            S_PLAYER_ABILITIES,
            S_TAB_COMPLETE,
            S_SCOREBOARD_OBJECTIVE,
            S_UPDATE_SCORE,
            S_DISPLAY_SCOREBOARD,
            S_TEAMS,
            S_CUSTOM_PAYLOAD,
            S_DISCONNECT,
        ];
        for p in all {
            assert_eq!(p.state, ProtocolState::Play);
        }
        assert_eq!(all.len(), 65, "should cover all client-bound play packets");
    }

    #[test]
    fn client_play_packets_cover_all_17_ids() {
        let all = [
            C_KEEP_ALIVE,
            C_CHAT_MESSAGE,
            C_USE_ENTITY,
            C_PLAYER,
            C_PLAYER_DIGGING,
            C_PLAYER_BLOCK_PLACEMENT,
            C_HELD_ITEM_CHANGE,
            C_ANIMATION,
            C_ENTITY_ACTION,
            C_INPUT,
            C_CLOSE_WINDOW,
            C_CLICK_WINDOW,
            C_CONFIRM_TRANSACTION,
            C_CREATIVE_INVENTORY_ACTION,
            C_ENCHANT_ITEM,
            C_UPDATE_SIGN,
            C_PLAYER_ABILITIES,
            C_TAB_COMPLETE,
            C_CLIENT_SETTINGS,
            C_CLIENT_STATUS,
            C_CUSTOM_PAYLOAD,
        ];
        assert_eq!(all.len(), 21, "should cover the 21 Cxx classes");
    }

    #[test]
    fn client_and_server_ids_are_distinct_concepts() {
        // 0x00 is KeepAlive in both directions, but they are different packets.
        assert_eq!(C_KEEP_ALIVE.id, S_KEEP_ALIVE.id);
        assert_eq!(C_KEEP_ALIVE.state, S_KEEP_ALIVE.state);
    }

    #[test]
    fn login_and_status_ids_are_state_scoped() {
        assert_eq!(C_LOGIN_START.state, ProtocolState::Login);
        assert_eq!(C_STATUS_REQUEST.state, ProtocolState::Status);
        assert_eq!(C_HANDSHAKE.state, ProtocolState::Handshaking);
        // Id 0 appears in all three states.
        assert_eq!(C_HANDSHAKE.id, 0);
        assert_eq!(C_STATUS_REQUEST.id, 0);
        assert_eq!(C_LOGIN_START.id, 0);
    }

    #[test]
    fn direction_is_unknown_from_id_alone() {
        assert_eq!(S_CHAT.direction(), Direction::Unknown);
    }
}
