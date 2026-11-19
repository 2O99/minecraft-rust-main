//! The four protocol states and the transitions between them.
//!
//! Ported from `net.minecraft.network.EnumConnectionState` (named
//! `ConnectionState` in this remap).
//!
//! The state machine matters: packet ids are only meaningful *within* a state.
//! Packet id `0x00` is Handshake, StatusRequest, LoginStart, or KeepAlive
//! depending on the current state, so decoding without tracking state silently
//! misinterprets the stream.

/// The protocol state of a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProtocolState {
    /// Before any handshake has been processed.
    Handshaking,
    /// Server-list ping (`?` in the multiplayer screen).
    Status,
    /// Authentication and encryption setup.
    Login,
    /// Normal gameplay.
    Play,
}

impl ProtocolState {
    /// The id written on the wire in `C00Handshake.nextState`.
    pub fn id(self) -> i32 {
        match self {
            ProtocolState::Handshaking => 0,
            ProtocolState::Status => 1,
            ProtocolState::Login => 2,
            ProtocolState::Play => 3,
        }
    }

    pub fn from_id(id: i32) -> Option<Self> {
        match id {
            0 => Some(ProtocolState::Handshaking),
            1 => Some(ProtocolState::Status),
            2 => Some(ProtocolState::Login),
            3 => Some(ProtocolState::Play),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ProtocolState::Handshaking => "HANDSHAKING",
            ProtocolState::Status => "STATUS",
            ProtocolState::Login => "LOGIN",
            ProtocolState::Play => "PLAY",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_roundtrip() {
        for state in [
            ProtocolState::Handshaking,
            ProtocolState::Status,
            ProtocolState::Login,
            ProtocolState::Play,
        ] {
            assert_eq!(ProtocolState::from_id(state.id()), Some(state));
        }
    }

    #[test]
    fn invalid_id_rejected() {
        assert_eq!(ProtocolState::from_id(4), None);
        assert_eq!(ProtocolState::from_id(-1), None);
    }

    #[test]
    fn ids_match_1_7_10_wire_values() {
        assert_eq!(ProtocolState::Handshaking.id(), 0);
        assert_eq!(ProtocolState::Status.id(), 1);
        assert_eq!(ProtocolState::Login.id(), 2);
        assert_eq!(ProtocolState::Play.id(), 3);
    }

    #[test]
    fn names_are_stable() {
        assert_eq!(ProtocolState::Play.name(), "PLAY");
        assert_eq!(ProtocolState::Login.name(), "LOGIN");
    }
}
