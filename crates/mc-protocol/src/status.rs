//! Server list pinging (`OldServerPinger`): the STATUS protocol state
//! (`C00Handshake` → `C00PacketServerQuery` → `S00PacketServerInfo` →
//! `C01PacketPing` → `S01PacketPong`) and the pre-1.7 `0xFE 0x01` legacy
//! ping used when a server does not speak the 1.7 protocol.
//!
//! The functions are blocking and take any `Read + Write` stream, so they
//! run on a worker thread in the client and on in-memory pipes in tests.

use crate::PROTOCOL_VERSION;
use crate::buf::PacketBuffer;
use crate::chat::Component;
use serde_json::Value;
use std::io::{self, Read, Write};

/// The largest frame accepted while pinging (the status JSON with a 64×64
/// favicon is well under this).
const MAX_FRAME: usize = 2 * 1024 * 1024;

/// `ServerStatusResponse`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StatusResponse {
    /// `description`.
    pub description: Option<Component>,
    /// `players`: (max, online, sample names).
    pub players: Option<Players>,
    /// `version`: (name, protocol).
    pub version: Option<(String, i32)>,
    /// `favicon`, a `data:` URL.
    pub favicon: Option<String>,
    /// CheatBreaker's `lcServer` marker (`ServerStatusResponse.lcString`).
    pub lc_server: Option<String>,
}

/// `ServerStatusResponse.PlayerCountData`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Players {
    pub max: i32,
    pub online: i32,
    pub sample: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum StatusError {
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("bad packet: {0}")]
    Protocol(String),
}

fn protocol(e: impl std::fmt::Display) -> StatusError {
    StatusError::Protocol(e.to_string())
}

impl StatusResponse {
    /// `ServerStatusResponse.Serializer.deserialize`.
    pub fn from_json(v: &Value) -> Result<StatusResponse, StatusError> {
        let o = v
            .as_object()
            .ok_or_else(|| protocol("status is not an object"))?;
        let description = match o.get("description") {
            Some(d) => Some(Component::from_json(d).map_err(protocol)?),
            None => None,
        };
        let players = o
            .get("players")
            .and_then(Value::as_object)
            .map(|p| Players {
                max: p.get("max").and_then(Value::as_i64).unwrap_or(0) as i32,
                online: p.get("online").and_then(Value::as_i64).unwrap_or(0) as i32,
                sample: p
                    .get("sample")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|e| {
                                e.get("name").and_then(Value::as_str).map(str::to_string)
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
            });
        let version = o.get("version").and_then(Value::as_object).map(|v| {
            (
                v.get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                v.get("protocol").and_then(Value::as_i64).unwrap_or(0) as i32,
            )
        });
        Ok(StatusResponse {
            description,
            players,
            version,
            favicon: o.get("favicon").and_then(Value::as_str).map(str::to_string),
            lc_server: o.get("lcServer").map(|v| match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            }),
        })
    }
}

/// Write one frame: `VarInt length | VarInt id | payload`.
pub fn write_packet<W: Write>(w: &mut W, id: i32, payload: &PacketBuffer) -> io::Result<()> {
    let mut body = PacketBuffer::new();
    body.write_var_int(id);
    body.write_bytes(payload.as_slice());
    let mut frame = PacketBuffer::new();
    frame.write_var_int(body.len() as i32);
    frame.write_bytes(body.as_slice());
    w.write_all(frame.as_slice())?;
    w.flush()
}

/// Read one frame and split off its packet id.
pub fn read_packet<R: Read>(r: &mut R) -> Result<(i32, PacketBuffer), StatusError> {
    let mut len: u32 = 0;
    for i in 0..3 {
        let mut b = [0u8; 1];
        r.read_exact(&mut b)?;
        len |= ((b[0] & 0x7F) as u32) << (7 * i);
        if b[0] & 0x80 == 0 {
            let len = len as usize;
            if len > MAX_FRAME {
                return Err(protocol(format!("frame of {len} bytes")));
            }
            let mut data = vec![0u8; len];
            r.read_exact(&mut data)?;
            let mut buf = PacketBuffer::from_bytes(data);
            let id = buf.read_var_int().map_err(protocol)?;
            return Ok((id, buf));
        }
    }
    Err(protocol("length wider than 21 bits"))
}

/// `C00Handshake(5, host, port, next)`.
pub fn handshake<W: Write>(w: &mut W, host: &str, port: u16, next_state: i32) -> io::Result<()> {
    let mut p = PacketBuffer::new();
    p.write_var_int(PROTOCOL_VERSION);
    p.write_string(host).map_err(io::Error::other)?;
    p.write_short(port as i16);
    p.write_var_int(next_state);
    write_packet(w, 0x00, &p)
}

/// Query a server's status and round-trip time. `now_ms` is the clock the
/// ping timestamp is taken from (`Minecraft.getSystemTime`).
pub fn query<S: Read + Write>(
    s: &mut S,
    host: &str,
    port: u16,
    now_ms: &dyn Fn() -> i64,
) -> Result<(StatusResponse, i64), StatusError> {
    let status = query_info(s, host, port)?;
    let rtt = query_pong(s, now_ms)?;
    Ok((status, rtt))
}

/// The first half of a ping: `C00Handshake` and `C00PacketServerQuery`,
/// answered by `S00PacketServerInfo`.
pub fn query_info<S: Read + Write>(
    s: &mut S,
    host: &str,
    port: u16,
) -> Result<StatusResponse, StatusError> {
    handshake(s, host, port, 1)?;
    write_packet(s, 0x00, &PacketBuffer::new())?;
    let (id, mut buf) = read_packet(s)?;
    if id != 0x00 {
        return Err(protocol(format!(
            "expected server info, got packet {id:#x}"
        )));
    }
    let json = buf.read_string(32767).map_err(protocol)?;
    let v: Value = serde_json::from_str(&json).map_err(protocol)?;
    StatusResponse::from_json(&v)
}

/// The second half, sent once the info has arrived: `C01PacketPing` with
/// the time, echoed by `S01PacketPong`; the round trip in milliseconds.
pub fn query_pong<S: Read + Write>(
    s: &mut S,
    now_ms: &dyn Fn() -> i64,
) -> Result<i64, StatusError> {
    let mut ping = PacketBuffer::new();
    ping.write_long(now_ms());
    write_packet(s, 0x01, &ping)?;
    let (id, mut buf) = read_packet(s)?;
    if id != 0x01 {
        return Err(protocol(format!("expected pong, got packet {id:#x}")));
    }
    let echoed = buf.read_long().map_err(protocol)?;
    Ok(now_ms() - echoed)
}

/// The answer to a legacy ping.
#[derive(Debug, Clone, PartialEq)]
pub struct LegacyStatus {
    pub protocol: i32,
    pub version: String,
    pub motd: String,
    pub online: i32,
    pub max: i32,
}

/// The bytes of `OldServerPinger.func_147225_b`'s legacy request.
pub fn legacy_request(host: &str, port: u16) -> Vec<u8> {
    let mut b = vec![0xFE, 0x01, 0xFA];
    let tag: Vec<u16> = "MC|PingHost".encode_utf16().collect();
    b.extend_from_slice(&(tag.len() as u16).to_be_bytes());
    for c in tag {
        b.extend_from_slice(&c.to_be_bytes());
    }
    let h: Vec<u16> = host.encode_utf16().collect();
    b.extend_from_slice(&((7 + 2 * h.len()) as u16).to_be_bytes());
    b.push(127);
    b.extend_from_slice(&(h.len() as u16).to_be_bytes());
    for c in h {
        b.extend_from_slice(&c.to_be_bytes());
    }
    b.extend_from_slice(&(port as i32).to_be_bytes());
    b
}

/// `OldServerPinger.func_147225_b`: the legacy ping. `None` when the reply
/// is not the `§1` format.
pub fn legacy_query<S: Read + Write>(
    s: &mut S,
    host: &str,
    port: u16,
) -> Result<Option<LegacyStatus>, StatusError> {
    s.write_all(&legacy_request(host, port))?;
    s.flush()?;
    let mut head = [0u8; 3];
    s.read_exact(&mut head)?;
    if head[0] != 0xFF {
        return Ok(None);
    }
    let n = i16::from_be_bytes([head[1], head[2]]).max(0) as usize;
    let mut data = vec![0u8; n * 2];
    s.read_exact(&mut data)?;
    let units: Vec<u16> = data
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_be_bytes(*c))
        .collect();
    let text = String::from_utf16_lossy(&units);
    let parts: Vec<&str> = text.splitn(6, '\0').collect();
    if parts.len() < 6 || parts[0] != "\u{a7}1" {
        return Ok(None);
    }
    let int = |s: &str, d: i32| s.parse::<i32>().unwrap_or(d);
    Ok(Some(LegacyStatus {
        protocol: int(parts[1], 0),
        version: parts[2].to_string(),
        motd: parts[3].to_string(),
        online: int(parts[4], -1),
        max: int(parts[5], -1),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// A stream that replays canned server bytes and records what the
    /// client wrote.
    struct Pipe {
        input: VecDeque<u8>,
        output: Vec<u8>,
    }

    impl Read for Pipe {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let n = buf.len().min(self.input.len());
            for b in buf.iter_mut().take(n) {
                *b = self.input.pop_front().unwrap();
            }
            Ok(n)
        }
    }

    impl Write for Pipe {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.output.extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn frame(id: i32, payload: PacketBuffer) -> Vec<u8> {
        let mut out = Vec::new();
        write_packet(&mut out, id, &payload).unwrap();
        out
    }

    #[test]
    fn status_query_round_trip() {
        let json = r#"{"description":{"text":"Hello","color":"aqua"},"players":{"max":100,"online":2,"sample":[{"id":"","name":"Notch"}]},"version":{"name":"1.7.10","protocol":5},"favicon":"data:image/png;base64,AAAA","lcServer":"x"}"#;
        let mut info = PacketBuffer::new();
        info.write_string(json).unwrap();
        let mut pong = PacketBuffer::new();
        pong.write_long(1000);
        let mut input = frame(0, info);
        input.extend(frame(1, pong));
        let mut p = Pipe {
            input: input.into(),
            output: Vec::new(),
        };
        let (s, ping) = query(&mut p, "localhost", 25565, &|| 1042).unwrap();
        assert_eq!(ping, 42);
        assert_eq!(s.version, Some(("1.7.10".into(), 5)));
        assert_eq!(
            s.players.as_ref().unwrap().sample,
            vec!["Notch".to_string()]
        );
        assert_eq!(s.lc_server.as_deref(), Some("x"));
        assert_eq!(
            s.description.unwrap().formatted_text(&|_| None),
            "\u{a7}bHello\u{a7}r"
        );
        // Handshake, query and ping were written in order.
        let mut out = std::io::Cursor::new(p.output);
        let (id, mut hs) = read_packet(&mut out).unwrap();
        assert_eq!(id, 0);
        assert_eq!(hs.read_var_int().unwrap(), 5);
        assert_eq!(hs.read_string(255).unwrap(), "localhost");
        assert_eq!(hs.read_short().unwrap() as u16, 25565);
        assert_eq!(hs.read_var_int().unwrap(), 1);
        assert_eq!(read_packet(&mut out).unwrap().0, 0);
        assert_eq!(read_packet(&mut out).unwrap().0, 1);
    }

    #[test]
    fn legacy_ping_parses_section_one_reply() {
        let text = "\u{a7}1\u{0}127\u{0}1.6.4\u{0}A server\u{0}3\u{0}20";
        let units: Vec<u16> = text.encode_utf16().collect();
        let mut input = vec![0xFF];
        input.extend_from_slice(&(units.len() as i16).to_be_bytes());
        for u in &units {
            input.extend_from_slice(&u.to_be_bytes());
        }
        let mut p = Pipe {
            input: input.into(),
            output: Vec::new(),
        };
        let s = legacy_query(&mut p, "h", 25565).unwrap().unwrap();
        assert_eq!(
            (s.version.as_str(), s.motd.as_str(), s.online, s.max),
            ("1.6.4", "A server", 3, 20)
        );
        assert_eq!(&p.output[..3], &[0xFE, 0x01, 0xFA]);
        assert_eq!(p.output.len(), 3 + 2 + 22 + 2 + 1 + 2 + 2 + 4);
    }

    #[test]
    fn oversized_frames_are_rejected() {
        let mut c = std::io::Cursor::new(vec![0xFF, 0xFF, 0x7F]);
        assert!(read_packet(&mut c).is_err());
    }
}
