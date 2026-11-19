//! The LOGIN protocol state as the client starts it (`GuiConnecting` +
//! `NetHandlerLoginClient`): `C00Handshake(next = LOGIN)`,
//! `C00PacketLoginStart`, then one of `S00PacketDisconnect`,
//! `S01PacketEncryptionRequest` or `S02PacketLoginSuccess`. An online-mode
//! server asks for encryption first: the client answers with
//! `C01PacketEncryptionResponse`, both sides switch to AES/CFB8, and the
//! server's next answer comes encrypted.

use crate::buf::PacketBuffer;
use crate::chat::Component;
use crate::crypt::{CryptError, RsaPublicKey};
use crate::status::{StatusError, handshake, read_packet, write_packet};
use std::io::{Read, Write};

/// The first answer to a login attempt.
#[derive(Debug, Clone, PartialEq)]
pub enum LoginReply {
    /// `S00PacketDisconnect`: the server refused the login.
    Disconnect(Component),
    /// `S01PacketEncryptionRequest`: an online-mode server that needs the
    /// session service.
    EncryptionRequest {
        server_id: String,
        public_key: Vec<u8>,
        verify_token: Vec<u8>,
    },
    /// `S02PacketLoginSuccess`: the connection moves to the PLAY state.
    Success { uuid: String, name: String },
}

fn bad(e: impl std::fmt::Display) -> StatusError {
    StatusError::Protocol(e.to_string())
}

/// `S01PacketEncryptionRequest` reads arrays with a short length prefix.
fn read_short_array(b: &mut PacketBuffer) -> Result<Vec<u8>, StatusError> {
    let n = b.read_short().map_err(bad)?;
    if n < 0 {
        return Err(bad("negative array length"));
    }
    b.read_bytes(n as usize).map_err(bad)
}

/// Send the handshake and login start, and read the server's answer.
/// `protocol` is 5, or −1332 for CheatBreaker servers (`GuiConnecting`).
pub fn start<S: Read + Write>(
    s: &mut S,
    protocol: i32,
    host: &str,
    port: u16,
    username: &str,
) -> Result<LoginReply, StatusError> {
    let mut hs = PacketBuffer::new();
    hs.write_var_int(protocol);
    hs.write_string(host).map_err(bad)?;
    hs.write_short(port as i16);
    hs.write_var_int(2);
    if protocol == crate::PROTOCOL_VERSION {
        handshake(s, host, port, 2)?;
    } else {
        write_packet(s, 0x00, &hs)?;
    }
    let mut start = PacketBuffer::new();
    start.write_string(username).map_err(bad)?;
    write_packet(s, 0x00, &start)?;
    read_reply(s)
}

/// `C01PacketEncryptionResponse(secretKey, publicKey, verifyToken)`: the
/// shared secret and the server's verify token, each encrypted with the
/// server's key (`CryptManager.encryptData`) and written as a blob with a
/// short length. It goes out unencrypted; the connection switches to the
/// cipher once it is sent.
pub fn send_encryption_response<W: Write>(
    w: &mut W,
    public_key: &RsaPublicKey,
    secret: &[u8; 16],
    verify_token: &[u8],
) -> Result<(), StatusError> {
    let crypt = |e: CryptError| bad(e);
    let mut p = PacketBuffer::new();
    for blob in [
        public_key.encrypt(secret).map_err(crypt)?,
        public_key.encrypt(verify_token).map_err(crypt)?,
    ] {
        p.write_short(blob.len() as i16);
        p.write_bytes(&blob);
    }
    write_packet(w, 0x01, &p)?;
    Ok(())
}

/// The server's next LOGIN packet (`NetHandlerLoginClient`'s handlers).
pub fn read_reply<R: Read>(s: &mut R) -> Result<LoginReply, StatusError> {
    let (id, mut b) = read_packet(s)?;
    match id {
        0x00 => {
            let json = b.read_string(32767).map_err(bad)?;
            Ok(LoginReply::Disconnect(
                Component::from_json_str(&json).unwrap_or_else(|_| Component::text(json)),
            ))
        }
        0x01 => Ok(LoginReply::EncryptionRequest {
            server_id: b.read_string(20).map_err(bad)?,
            public_key: read_short_array(&mut b)?,
            verify_token: read_short_array(&mut b)?,
        }),
        0x02 => Ok(LoginReply::Success {
            uuid: b.read_string(36).map_err(bad)?,
            name: b.read_string(16).map_err(bad)?,
        }),
        other => Err(bad(format!("unexpected login packet {other:#x}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    struct Duplex {
        input: Cursor<Vec<u8>>,
        output: Vec<u8>,
    }
    impl Read for Duplex {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.input.read(buf)
        }
    }
    impl Write for Duplex {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.output.extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    fn reply(id: i32, f: impl FnOnce(&mut PacketBuffer)) -> Duplex {
        let mut p = PacketBuffer::new();
        f(&mut p);
        let mut input = Vec::new();
        write_packet(&mut input, id, &p).unwrap();
        Duplex {
            input: Cursor::new(input),
            output: Vec::new(),
        }
    }

    #[test]
    fn login_replies_parse() {
        let mut d = reply(0x02, |p| {
            p.write_string("069a79f4-44e9-4726-a5be-fca90e38aaf5")
                .unwrap();
            p.write_string("Notch").unwrap();
        });
        assert_eq!(
            start(&mut d, 5, "localhost", 25565, "Notch").unwrap(),
            LoginReply::Success {
                uuid: "069a79f4-44e9-4726-a5be-fca90e38aaf5".into(),
                name: "Notch".into()
            }
        );
        let mut out = Cursor::new(d.output);
        let (_, mut hs) = read_packet(&mut out).unwrap();
        assert_eq!(hs.read_var_int().unwrap(), 5);
        let _ = hs.read_string(255).unwrap();
        let _ = hs.read_short().unwrap();
        assert_eq!(hs.read_var_int().unwrap(), 2, "next state LOGIN");
        let (id, mut ls) = read_packet(&mut out).unwrap();
        assert_eq!((id, ls.read_string(16).unwrap().as_str()), (0, "Notch"));

        let mut d = reply(0x00, |p| p.write_string(r#"{"text":"Banned"}"#).unwrap());
        match start(&mut d, -1332, "h", 1, "a").unwrap() {
            LoginReply::Disconnect(c) => assert_eq!(c.unformatted_text(&|_| None), "Banned"),
            other => panic!("{other:?}"),
        }
        let mut d = reply(0x01, |p| {
            p.write_string("").unwrap();
            p.write_short(2);
            p.write_bytes(&[1, 2]);
            p.write_short(1);
            p.write_bytes(&[9]);
        });
        assert!(matches!(
            start(&mut d, 5, "h", 1, "a").unwrap(),
            LoginReply::EncryptionRequest { ref verify_token, .. } if verify_token == &[9]
        ));
    }

    #[test]
    fn the_encryption_response_carries_the_secret_and_the_cipher_takes_over() {
        use crate::crypt::tests::{test_key, test_key_decrypt};
        use crate::crypt::{Cfb8, CipherReader, CipherWriter};
        let (_, key) = test_key();
        let secret = [5u8; 16];
        let mut out = Vec::new();
        send_encryption_response(&mut out, &key, &secret, &[1, 2, 3, 4]).unwrap();
        // What NetHandlerLoginServer.processEncryptionResponse reads.
        let (id, mut p) = read_packet(&mut Cursor::new(out)).unwrap();
        assert_eq!(id, 0x01);
        let shared = read_short_array(&mut p).unwrap();
        let token = read_short_array(&mut p).unwrap();
        assert_eq!(shared.len(), 128);
        assert_eq!(test_key_decrypt(&key, &shared), secret);
        assert_eq!(test_key_decrypt(&key, &token), [1, 2, 3, 4]);

        // The server's answer comes through the cipher.
        let mut wire = Vec::new();
        {
            let mut w = CipherWriter::new(&mut wire, Cfb8::new(&secret));
            let mut s = PacketBuffer::new();
            s.write_string("069a79f4-44e9-4726-a5be-fca90e38aaf5")
                .unwrap();
            s.write_string("Notch").unwrap();
            write_packet(&mut w, 0x02, &s).unwrap();
        }
        let mut r = CipherReader::new(&wire[..], Cfb8::new(&secret));
        assert_eq!(
            read_reply(&mut r).unwrap(),
            LoginReply::Success {
                uuid: "069a79f4-44e9-4726-a5be-fca90e38aaf5".into(),
                name: "Notch".into()
            }
        );
    }
}
