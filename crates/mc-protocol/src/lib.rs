//! Minecraft 1.7.10 network protocol.
//!
//! Ported from `net.minecraft.network` and `net.minecraft.network.PacketBuffer`.
//!
//! The 1.7.10 protocol is version **5**. It is a length-prefixed, optionally
//! zlib-compressed stream of packets over TCP, where each packet is
//! `VarInt length | VarInt packet id | payload`.
//!
//! # Module layout
//!
//! - [`buf`] — the wire codecs: VarInt, VarLong, strings, UUIDs, NBT, slots.
//!   These are the primitives every packet is built from.
//! - [`packet`] — packet ids and the packet registry.
//! - [`state`] — the four protocol states and their transitions.
//! - [`chat`] — `IChatComponent` JSON and `getFormattedText`.
//! - [`status`] — server list pinging (STATUS state and the legacy ping).
//! - [`login`] — the LOGIN state, with the encryption handshake.
//! - [`crypt`] — `CryptManager`: SHA-1 server hashes, RSA and the AES/CFB8
//!   stream cipher of online-mode connections.
//! - [`play`] — PLAY-state packets: [`play::ServerPacket`] decoding,
//!   [`play::ClientPacket`] encoding, item slots, entity metadata and chunk
//!   payloads.

pub mod buf;
pub mod chat;
pub mod crypt;
pub mod login;
pub mod packet;
pub mod play;
pub mod state;
pub mod status;
pub mod v47;

pub use buf::{MAX_STRING_BYTES, PacketBuffer, VarIntDecodeError};
pub use packet::{PROTOCOL_VERSION, PacketId};
pub use state::ProtocolState;
