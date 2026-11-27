//! The connection to a server in the PLAY state (`NetworkManager`).
//!
//! Netty reads and decodes the server's packets on its own thread and
//! queues them (`channelRead0` → `receivedPacketsQueue`); the game thread
//! handles what has arrived once a tick (`processReceivedPackets`).
//! Packets the game sends are written out as they are queued. Here one
//! thread reads and decodes, another writes.
//!
//! An online-mode login leaves the connection encrypted
//! (`NetworkManager.enableEncryption`): the "decrypt" and "encrypt"
//! handlers sit below the frame splitter and prepender, so whole frames
//! are deciphered as they arrive and enciphered as they leave.

use mc_protocol::chat::Component;
use mc_protocol::crypt::{Cfb8, CipherReader, CipherWriter};
use mc_protocol::play::{ClientPacket, ServerPacket, decode_frame};
use mc_protocol::status::{StatusError, read_packet, write_packet};
use std::collections::VecDeque;
use std::io::{BufReader, BufWriter, ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};

/// Which protocol the server speaks: 1.7.10's own, or 1.8's through a
/// translator.
#[derive(Debug, Clone, Default)]
pub enum Wire {
    #[default]
    V5,
    V47(Arc<mc_protocol::v47::Translator>),
}

impl Wire {
    fn read<R: Read>(&self, r: &mut R) -> Result<(i32, mc_protocol::PacketBuffer), StatusError> {
        match self {
            Wire::V5 => read_packet(r),
            Wire::V47(t) => mc_protocol::v47::read_frame(r, t.threshold()),
        }
    }

    fn decode(
        &self,
        id: i32,
        payload: mc_protocol::PacketBuffer,
    ) -> Result<Vec<ServerPacket>, mc_protocol::play::PlayError> {
        match self {
            Wire::V5 => decode_frame(id, payload).map(|p| vec![p]),
            Wire::V47(t) => t.decode(id, payload),
        }
    }

    fn write<W: Write>(&self, w: &mut W, packet: &ClientPacket) -> std::io::Result<()> {
        let encoded = match self {
            Wire::V5 => packet.encode().map(Some),
            Wire::V47(t) => t.encode(packet),
        };
        match encoded {
            Ok(Some((id, payload))) => match self {
                Wire::V47(t) => {
                    for (rid, reply) in t.take_replies() {
                        mc_protocol::v47::write_frame(w, rid, &reply, t.threshold())?;
                    }
                    mc_protocol::v47::write_frame(w, id, &payload, t.threshold())
                }
                Wire::V5 => write_packet(w, id, &payload),
            },
            Ok(None) => Ok(()),
            Err(e) => {
                tracing::warn!("Could not encode {packet:?}: {e}");
                Ok(())
            }
        }
    }
}

/// The two ciphers of an encrypted connection, each where the login left
/// it.
#[derive(Debug)]
pub struct Ciphers {
    /// `NettyEncryptingDecoder`: already past the login's last packet.
    pub decrypt: Cfb8,
    /// `NettyEncryptingEncoder`: nothing sent through it yet.
    pub encrypt: Cfb8,
}

/// What the reader thread hands the game.
enum Incoming {
    Packet(Box<ServerPacket>),
    /// `NetworkManager.closeChannel`: why the connection ended.
    Closed(Component),
}

/// `NetworkManager.exceptionCaught` / `channelInactive`: the reason a read
/// failure gives.
fn read_failure(e: &StatusError) -> Component {
    match e {
        StatusError::Io(io) => match io.kind() {
            // ReadTimeoutHandler's TimeoutException.
            ErrorKind::WouldBlock | ErrorKind::TimedOut => {
                Component::translate("disconnect.timeout", vec![])
            }
            ErrorKind::UnexpectedEof
            | ErrorKind::ConnectionReset
            | ErrorKind::ConnectionAborted
            | ErrorKind::BrokenPipe => Component::translate("disconnect.endOfStream", vec![]),
            _ => internal_exception(&format!("java.io.IOException: {io}")),
        },
        StatusError::Protocol(msg) => internal_exception(&format!(
            "io.netty.handler.codec.DecoderException: java.io.IOException: {msg}"
        )),
    }
}

/// `disconnect.genericReason` with "Internal Exception: " and the cause.
fn internal_exception(cause: &str) -> Component {
    Component::translate(
        "disconnect.genericReason",
        vec![Component::text(format!("Internal Exception: {cause}"))],
    )
}

/// One server connection.
pub struct Connection {
    stream: TcpStream,
    incoming: Receiver<Incoming>,
    outgoing: Option<Sender<ClientPacket>>,
    /// Packets that arrived before the game was ready for them
    /// (`processReceivedPackets` handles at most 1000 a tick).
    backlog: VecDeque<ServerPacket>,
    /// `terminationReason`
    exit_message: Option<Component>,
    open: bool,
    /// The server speaks 1.8 through the translator.
    v1_8: bool,
}

impl Connection {
    /// Take over a connection the login left in the PLAY state, encrypted
    /// when the login turned encryption on.
    pub fn new(stream: TcpStream, ciphers: Option<Ciphers>) -> std::io::Result<Self> {
        Self::with_wire(stream, ciphers, Wire::V5)
    }

    /// [`Connection::new`] for a server speaking `wire`.
    pub fn with_wire(
        stream: TcpStream,
        ciphers: Option<Ciphers>,
        wire: Wire,
    ) -> std::io::Result<Self> {
        let v1_8 = matches!(wire, Wire::V47(_));
        let write_wire = wire.clone();
        let read_half = stream.try_clone()?;
        let write_half = stream.try_clone()?;
        let (source, sink): (Box<dyn Read + Send>, Box<dyn Write + Send>) = match ciphers {
            Some(c) => (
                Box::new(CipherReader::new(read_half, c.decrypt)),
                Box::new(CipherWriter::new(write_half, c.encrypt)),
            ),
            None => (Box::new(read_half), Box::new(write_half)),
        };
        let (in_tx, incoming) = mpsc::channel();
        let (outgoing, out_rx) = mpsc::channel::<ClientPacket>();
        let replies = outgoing.clone();

        // Neither thread is joined: shutting the socket down ends both.
        std::thread::Builder::new()
            .name("Netty Client IO #0".into())
            .spawn(move || {
                let mut r = BufReader::with_capacity(1 << 16, source);
                'frames: loop {
                    let reason = match wire.read(&mut r) {
                        Ok((id, payload)) => match wire.decode(id, payload) {
                            Ok(packets) => {
                                for packet in packets {
                                    match packet {
                                        // `Packet.hasPriority`: Netty's thread
                                        // handles these at once
                                        // (`NetworkManager.channelRead0`)
                                        // instead of queueing them for the
                                        // game. The keep-alive is answered
                                        // even while the game is busy, and a
                                        // kick ends the connection with its
                                        // own reason before the socket closes.
                                        ServerPacket::KeepAlive { id } => {
                                            let _ = replies.send(ClientPacket::KeepAlive { id });
                                        }
                                        ServerPacket::Disconnect { json } => {
                                            let reason = Component::from_json_str(&json)
                                                .unwrap_or_else(|_| Component::text(json));
                                            let _ = in_tx.send(Incoming::Closed(reason));
                                            return;
                                        }
                                        packet => {
                                            if in_tx
                                                .send(Incoming::Packet(Box::new(packet)))
                                                .is_err()
                                            {
                                                return;
                                            }
                                        }
                                    }
                                }
                                continue 'frames;
                            }
                            Err(e) => internal_exception(&format!(
                                "io.netty.handler.codec.DecoderException: java.io.IOException: {e}"
                            )),
                        },
                        Err(e) => read_failure(&e),
                    };
                    let _ = in_tx.send(Incoming::Closed(reason));
                    return;
                }
            })?;

        std::thread::Builder::new()
            .name("Netty Client IO #1".into())
            .spawn(move || {
                let mut w = BufWriter::new(sink);
                for packet in out_rx {
                    if write_wire.write(&mut w, &packet).is_err() {
                        // The reader sees the socket fail too and reports it.
                        return;
                    }
                }
            })?;

        Ok(Connection {
            stream,
            incoming,
            outgoing: Some(outgoing),
            backlog: VecDeque::new(),
            exit_message: None,
            open: true,
            v1_8,
        })
    }

    /// Whether the server speaks 1.8 (protocol 47).
    pub fn is_1_8(&self) -> bool {
        self.v1_8
    }

    /// `NetHandlerPlayClient.addToSendQueue`
    pub fn send(&self, packet: ClientPacket) {
        if !self.open {
            return;
        }
        if let Some(tx) = &self.outgoing {
            let _ = tx.send(packet);
        }
    }

    /// Move what the reader has decoded into the backlog, noting a closed
    /// channel.
    fn pump(&mut self) {
        loop {
            match self.incoming.try_recv() {
                Ok(Incoming::Packet(p)) => self.backlog.push_back(*p),
                Ok(Incoming::Closed(reason)) => {
                    self.close_channel(reason);
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    if self.open {
                        self.close_channel(Component::translate("disconnect.endOfStream", vec![]));
                    }
                    break;
                }
            }
        }
    }

    /// `isChannelOpen`
    pub fn is_open(&mut self) -> bool {
        self.pump();
        self.open
    }

    /// The next packet `processReceivedPackets` would handle.
    pub fn receive(&mut self) -> Option<ServerPacket> {
        self.pump();
        if !self.open {
            return None;
        }
        self.backlog.pop_front()
    }

    /// `getExitMessage`
    pub fn exit_message(&self) -> Option<&Component> {
        self.exit_message.as_ref()
    }

    /// `closeChannel(reason)`: the first reason sticks.
    pub fn close_channel(&mut self, reason: Component) {
        if self.open {
            self.open = false;
            self.exit_message = Some(reason);
            self.backlog.clear();
            self.outgoing = None;
            let _ = self.stream.shutdown(Shutdown::Both);
        }
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.outgoing = None;
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn write(s: &mut TcpStream, p: ServerPacket) {
        let (id, payload) = p.encode().unwrap();
        write_packet(s, id, &payload).unwrap();
    }

    fn read(s: &mut TcpStream) -> ClientPacket {
        let (id, mut buf) = read_packet(s).unwrap();
        ClientPacket::decode(id, &mut buf).unwrap()
    }

    fn wait_closed(conn: &mut Connection) {
        while conn.is_open() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn keep_alives_are_answered_and_a_kick_closes_with_its_reason() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            write(&mut s, ServerPacket::KeepAlive { id: 42 });
            // The reader thread echoes it by itself.
            assert_eq!(read(&mut s), ClientPacket::KeepAlive { id: 42 });
            write(
                &mut s,
                ServerPacket::TimeUpdate {
                    total_time: 5,
                    day_time: 6,
                },
            );
            assert_eq!(
                read(&mut s),
                ClientPacket::Chat {
                    message: "ok".into()
                }
            );
            write(
                &mut s,
                ServerPacket::Disconnect {
                    json: r#"{"text":"bye"}"#.into(),
                },
            );
        });
        let stream = TcpStream::connect(addr).unwrap();
        let mut conn = Connection::new(stream, None).unwrap();
        let packet = loop {
            if let Some(p) = conn.receive() {
                break p;
            }
            assert!(conn.is_open());
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert_eq!(
            packet,
            ServerPacket::TimeUpdate {
                total_time: 5,
                day_time: 6
            }
        );
        conn.send(ClientPacket::Chat {
            message: "ok".into(),
        });
        server.join().unwrap();
        wait_closed(&mut conn);
        assert_eq!(
            conn.exit_message(),
            Some(&Component::from_json_str(r#"{"text":"bye"}"#).unwrap())
        );
    }

    #[test]
    fn a_hang_up_closes_with_end_of_stream() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let _ = listener.accept().unwrap();
        });
        let stream = TcpStream::connect(addr).unwrap();
        let mut conn = Connection::new(stream, None).unwrap();
        server.join().unwrap();
        wait_closed(&mut conn);
        assert_eq!(
            conn.exit_message(),
            Some(&Component::translate("disconnect.endOfStream", vec![]))
        );
    }

    /// After an online-mode login both directions go through AES/CFB8,
    /// the reader carrying on from where the login's reads left it.
    #[test]
    fn an_encrypted_connection_ciphers_both_ways() {
        let secret = [0x42u8; 16];
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            let mut out = CipherWriter::new(s.try_clone().unwrap(), Cfb8::new(&secret));
            let mut inp = CipherReader::new(s, Cfb8::new(&secret));
            // The last LOGIN packet, which the client reads before the
            // connection takes over.
            let mut login = mc_protocol::PacketBuffer::new();
            login.write_string("ok").unwrap();
            write_packet(&mut out, 0x02, &login).unwrap();
            let (id, payload) = ServerPacket::KeepAlive { id: 7 }.encode().unwrap();
            write_packet(&mut out, id, &payload).unwrap();
            let (id, mut buf) = read_packet(&mut inp).unwrap();
            assert_eq!(
                ClientPacket::decode(id, &mut buf).unwrap(),
                ClientPacket::KeepAlive { id: 7 }
            );
            let (id, payload) = ServerPacket::TimeUpdate {
                total_time: 1,
                day_time: 2,
            }
            .encode()
            .unwrap();
            write_packet(&mut out, id, &payload).unwrap();
            // Held open until the client has answered.
            let (id, mut buf) = read_packet(&mut inp).unwrap();
            assert_eq!(
                ClientPacket::decode(id, &mut buf).unwrap(),
                ClientPacket::Chat {
                    message: "encrypted".into()
                }
            );
        });
        let mut stream = TcpStream::connect(addr).unwrap();
        let mut login = CipherReader::new(&mut stream, Cfb8::new(&secret));
        let (id, mut buf) = read_packet(&mut login).unwrap();
        assert_eq!((id, buf.read_string(16).unwrap().as_str()), (2, "ok"));
        let (_, decrypt) = login.into_parts();
        let ciphers = Ciphers {
            decrypt,
            encrypt: Cfb8::new(&secret),
        };
        let mut conn = Connection::new(stream, Some(ciphers)).unwrap();
        let packet = loop {
            if let Some(p) = conn.receive() {
                break p;
            }
            assert!(conn.is_open(), "{:?}", conn.exit_message());
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert_eq!(
            packet,
            ServerPacket::TimeUpdate {
                total_time: 1,
                day_time: 2
            }
        );
        conn.send(ClientPacket::Chat {
            message: "encrypted".into(),
        });
        server.join().unwrap();
    }

    /// A 1.8 server: compression switched on in PLAY, a keep-alive answered
    /// in 1.8's layout, chat with its position byte.
    #[test]
    fn a_1_8_connection_translates_both_ways() {
        use mc_protocol::v47::{read_frame, write_frame};
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut p = mc_protocol::PacketBuffer::new();
            p.write_var_int(64);
            write_frame(&mut s, 0x46, &p, -1).unwrap();
            let mut p = mc_protocol::PacketBuffer::new();
            p.write_var_int(300);
            write_frame(&mut s, 0x00, &p, 64).unwrap();
            let (id, mut b) = read_frame(&mut s, 64).unwrap();
            assert_eq!((id, b.read_var_int().unwrap()), (0x00, 300));
            let mut p = mc_protocol::PacketBuffer::new();
            p.write_string(&format!(r#"{{"text":"{}"}}"#, "x".repeat(100)))
                .unwrap();
            p.write_byte(0);
            write_frame(&mut s, 0x02, &p, 64).unwrap();
            let (id, mut b) = read_frame(&mut s, 64).unwrap();
            assert_eq!((id, b.read_string(100).unwrap().as_str()), (0x01, "hi"));
        });
        let stream = TcpStream::connect(addr).unwrap();
        let wire = Wire::V47(Arc::new(mc_protocol::v47::Translator::new()));
        let mut conn = Connection::with_wire(stream, None, wire).unwrap();
        let packet = loop {
            if let Some(p) = conn.receive() {
                break p;
            }
            assert!(conn.is_open(), "{:?}", conn.exit_message());
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert!(matches!(packet, ServerPacket::Chat { .. }));
        conn.send(ClientPacket::Chat {
            message: "hi".into(),
        });
        server.join().unwrap();
    }
}
