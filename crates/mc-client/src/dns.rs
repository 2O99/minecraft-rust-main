//! The SRV lookup behind `ServerAddress.getServerAddress`.
//!
//! Vanilla asks JNDI's DNS provider (`com.sun.jndi.dns.DnsContextFactory`
//! with `com.sun.jndi.dns.timeout.retries` 1) for the `SRV` attribute of
//! `_minecraft._tcp.<host>` and splits the first record's text,
//! `priority weight port target`, for the port and the target. Any failure
//! keeps the host as written, on port 25565.
//!
//! On Windows the system resolver answers (`DnsQuery_W`). Elsewhere the
//! query goes over UDP to the `nameserver`s of `/etc/resolv.conf` with a
//! one-second timeout per server, as JNDI's `DnsClient` does, and again over
//! TCP when the answer comes back truncated.

/// One SRV record (`ResourceRecord.decodeSrv`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Srv {
    pub priority: u16,
    pub weight: u16,
    pub port: u16,
    /// The target as JNDI's `DnsName` prints it: absolute, so with the
    /// root's trailing dot (`mc.example.net.`). Vanilla connects to that
    /// name and sends it in its handshake as it is.
    pub target: String,
}

/// `getServerAddress`'s query: the first SRV record answering
/// `_minecraft._tcp.<host>`, or `None` when there is none or the lookup
/// fails.
pub fn minecraft_srv(host: &str) -> Option<Srv> {
    lookup_srv(&format!("_minecraft._tcp.{host}"))
}

/// A name printed absolute, as `DnsName.toString` does.
#[cfg(any(windows, test))]
fn absolute(name: &str) -> String {
    if name.ends_with('.') {
        name.to_string()
    } else {
        format!("{name}.")
    }
}

/// The first SRV record of the answer, from the system resolver.
#[cfg(windows)]
fn lookup_srv(name: &str) -> Option<Srv> {
    use windows_sys::Win32::NetworkManagement::Dns::{
        DNS_QUERY_STANDARD, DNS_RECORDA, DNS_RECORDW, DNS_TYPE_SRV, DnsFree, DnsFreeRecordList,
        DnsQuery_W,
    };
    /// `DNS_RECORD_FLAGS.Section` (the low two bits): the answer.
    const SECTION_ANSWER: u32 = 1;
    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let mut list: *mut DNS_RECORDA = std::ptr::null_mut();
    // SAFETY: `wide` is NUL-terminated and outlives the call, and `list`
    // receives a record list the resolver allocates.
    let status = unsafe {
        DnsQuery_W(
            wide.as_ptr(),
            DNS_TYPE_SRV,
            DNS_QUERY_STANDARD,
            std::ptr::null_mut(),
            &mut list,
            std::ptr::null_mut(),
        )
    };
    if status != 0 || list.is_null() {
        return None;
    }
    let mut found = None;
    // DnsQuery_W fills the list with the wide-string form of the records.
    let mut rec = list as *const DNS_RECORDW;
    while !rec.is_null() {
        // SAFETY: each record of the list stays valid until `DnsFree`;
        // `Flags` is a plain DWORD bit field and `Data` holds the SRV
        // variant when `wType` says so.
        let r = unsafe { &*rec };
        if r.wType == DNS_TYPE_SRV && unsafe { r.Flags.DW } & 3 == SECTION_ANSWER {
            let srv = unsafe { r.Data.SRV };
            found = Some(Srv {
                priority: srv.wPriority,
                weight: srv.wWeight,
                port: srv.wPort,
                // SAFETY: the target is a NUL-terminated string of the list.
                target: absolute(&unsafe { wide_str(srv.pNameTarget) }),
            });
            break;
        }
        rec = r.pNext;
    }
    // SAFETY: `list` came from DnsQuery_W and is freed once.
    unsafe { DnsFree(list as *const _, DnsFreeRecordList) };
    found
}

/// A NUL-terminated UTF-16 string.
///
/// # Safety
/// `p` is null or points at a NUL-terminated UTF-16 string.
#[cfg(windows)]
unsafe fn wide_str(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut n = 0;
    // SAFETY: the string is NUL-terminated (the caller's contract).
    while unsafe { *p.add(n) } != 0 {
        n += 1;
    }
    // SAFETY: the `n` units before the NUL are part of the string.
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, n) })
}

/// The first SRV record of the answer, from the `/etc/resolv.conf`
/// servers in turn (`DnsClient.query`): a server that times out or fails
/// passes the query on, a missing name ends it.
#[cfg(not(windows))]
fn lookup_srv(name: &str) -> Option<Srv> {
    let conf = std::fs::read_to_string("/etc/resolv.conf").ok()?;
    for server in wire::nameservers(&conf) {
        match wire::ask(server, name, std::time::Duration::from_millis(1000)) {
            Some(wire::Reply::Answer(srv)) => return srv,
            Some(wire::Reply::NoName) => return None,
            _ => {}
        }
    }
    None
}

/// JNDI's `DnsClient`: DNS messages and one query to one server.
#[cfg(any(not(windows), test))]
mod wire {
    use super::Srv;
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpStream, UdpSocket};
    use std::time::{Duration, Instant};

    /// `ResourceRecord.TYPE_SRV`.
    pub const TYPE_SRV: u16 = 33;
    const CLASS_IN: u16 = 1;

    /// What a server answered.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Reply {
        /// The answer, with its first SRV record if it has one.
        Answer(Option<Srv>),
        /// NXDOMAIN (`NameNotFoundException`): no other server is asked.
        NoName,
        /// Any other response code: the next server is asked.
        Failed(u8),
        /// The answer did not fit in the datagram: ask again over TCP.
        Truncated,
    }

    /// `DnsClient.makeQueryPacket`: one question, recursion desired.
    /// `None` for a name DNS cannot carry (an empty or over-long label).
    pub fn query_packet(id: u16, name: &str, qtype: u16) -> Option<Vec<u8>> {
        let name = name.strip_suffix('.').unwrap_or(name);
        if name.len() > 253 {
            return None;
        }
        let mut p = Vec::with_capacity(18 + name.len());
        p.extend_from_slice(&id.to_be_bytes());
        // RD set; one question, no other records.
        p.extend_from_slice(&[0x01, 0x00, 0, 1, 0, 0, 0, 0, 0, 0]);
        for label in name.split('.') {
            if label.is_empty() || label.len() > 63 {
                return None;
            }
            p.push(label.len() as u8);
            p.extend_from_slice(label.as_bytes());
        }
        p.push(0);
        p.extend_from_slice(&qtype.to_be_bytes());
        p.extend_from_slice(&CLASS_IN.to_be_bytes());
        Some(p)
    }

    /// Read a reply to the query `id` (`DnsClient.isMatchResponse`, then
    /// `checkResponseCode`, then the truncation check); `None` when it is
    /// not one or is malformed.
    pub fn parse_reply(msg: &[u8], id: u16) -> Option<Reply> {
        if msg.len() < 12 || u16::from_be_bytes([msg[0], msg[1]]) != id || msg[2] & 0x80 == 0 {
            return None;
        }
        match msg[3] & 0x0F {
            0 => {}
            3 => return Some(Reply::NoName),
            code => return Some(Reply::Failed(code)),
        }
        if msg[2] & 0x02 != 0 {
            return Some(Reply::Truncated);
        }
        let questions = u16::from_be_bytes([msg[4], msg[5]]);
        let answers = u16::from_be_bytes([msg[6], msg[7]]);
        let mut pos = 12;
        for _ in 0..questions {
            pos = skip_name(msg, pos)? + 4;
        }
        for _ in 0..answers {
            let fixed = skip_name(msg, pos)?;
            let rr = msg.get(fixed..fixed + 10)?;
            let rtype = u16::from_be_bytes([rr[0], rr[1]]);
            let len = u16::from_be_bytes([rr[8], rr[9]]) as usize;
            let data = fixed + 10;
            let d = msg.get(data..data + len)?;
            if rtype == TYPE_SRV && len >= 7 {
                return Some(Reply::Answer(Some(Srv {
                    priority: u16::from_be_bytes([d[0], d[1]]),
                    weight: u16::from_be_bytes([d[2], d[3]]),
                    port: u16::from_be_bytes([d[4], d[5]]),
                    target: read_name(msg, data + 6)?,
                })));
            }
            pos = data + len;
        }
        Some(Reply::Answer(None))
    }

    /// Where the (possibly compressed) name at `pos` ends.
    fn skip_name(msg: &[u8], mut pos: usize) -> Option<usize> {
        loop {
            let len = *msg.get(pos)?;
            match len & 0xC0 {
                0 if len == 0 => return Some(pos + 1),
                0 => pos += 1 + len as usize,
                0xC0 => return Some(pos + 2).filter(|&end| end <= msg.len()),
                _ => return None,
            }
        }
    }

    /// `ResourceRecord.decodeName` (labels read as ISO-8859-1, compression
    /// pointers followed), printed absolute as `DnsName.toString` does.
    fn read_name(msg: &[u8], mut pos: usize) -> Option<String> {
        let mut out = String::new();
        let mut jumps = 0;
        loop {
            let len = *msg.get(pos)? as usize;
            match len & 0xC0 {
                0 if len == 0 => break,
                0 => {
                    let label = msg.get(pos + 1..pos + 1 + len)?;
                    out.extend(label.iter().map(|&b| b as char));
                    out.push('.');
                    pos += 1 + len;
                }
                0xC0 => {
                    jumps += 1;
                    if jumps > 64 {
                        return None;
                    }
                    pos = ((len & 0x3F) << 8) | *msg.get(pos + 1)? as usize;
                }
                _ => return None,
            }
        }
        if out.is_empty() {
            out.push('.');
        }
        Some(out)
    }

    /// `ResolverConfigurationImpl.nameservers` on Unix: the addresses of
    /// the first five `nameserver` lines, on port 53.
    pub fn nameservers(conf: &str) -> Vec<SocketAddr> {
        conf.lines()
            .filter_map(|line| {
                let mut words = line.split_whitespace();
                if words.next()? != "nameserver" {
                    return None;
                }
                let ip: std::net::IpAddr = words.next()?.parse().ok()?;
                Some(SocketAddr::new(ip, 53))
            })
            .take(5)
            .collect()
    }

    /// A query id (`DnsClient` draws one at random).
    fn query_id() -> u16 {
        use std::hash::{BuildHasher, Hasher};
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        h.write_u128(t);
        h.finish() as u16
    }

    /// `DnsClient.doUdpQuery` for an SRV record against one server, then
    /// `doTcpQuery` when the reply is truncated. `None` when the server
    /// does not answer in time.
    pub fn ask(server: SocketAddr, name: &str, timeout: Duration) -> Option<Reply> {
        let id = query_id();
        let query = query_packet(id, name, TYPE_SRV)?;
        let local: SocketAddr = if server.is_ipv4() {
            (std::net::Ipv4Addr::UNSPECIFIED, 0).into()
        } else {
            (std::net::Ipv6Addr::UNSPECIFIED, 0).into()
        };
        let socket = UdpSocket::bind(local).ok()?;
        socket.connect(server).ok()?;
        socket.send(&query).ok()?;
        let deadline = Instant::now() + timeout;
        let mut buf = [0u8; 4096];
        loop {
            let left = deadline.checked_duration_since(Instant::now())?;
            socket
                .set_read_timeout(Some(left.max(Duration::from_millis(1))))
                .ok()?;
            let n = socket.recv(&mut buf).ok()?;
            match parse_reply(&buf[..n], id) {
                Some(Reply::Truncated) => return ask_tcp(server, &query, id, timeout),
                Some(reply) => return Some(reply),
                // Not the answer to this query: keep listening.
                None => {}
            }
        }
    }

    /// `DnsClient.doTcpQuery`: the same query, length-prefixed, over TCP.
    fn ask_tcp(server: SocketAddr, query: &[u8], id: u16, timeout: Duration) -> Option<Reply> {
        let mut s = TcpStream::connect_timeout(&server, timeout).ok()?;
        s.set_read_timeout(Some(timeout)).ok()?;
        let mut framed = (query.len() as u16).to_be_bytes().to_vec();
        framed.extend_from_slice(query);
        s.write_all(&framed).ok()?;
        let mut len = [0u8; 2];
        s.read_exact(&mut len).ok()?;
        let mut msg = vec![0u8; u16::from_be_bytes(len) as usize];
        s.read_exact(&mut msg).ok()?;
        match parse_reply(&msg, id)? {
            Reply::Truncated => None,
            reply => Some(reply),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::wire::{self, Reply};
    use super::*;

    /// A reply to `query` (its id and question) with these answer records,
    /// each `(owner, type, rdata)`; an owner of `None` points back at the
    /// question's name.
    fn reply(query: &[u8], flags: [u8; 2], answers: &[(Option<&str>, u16, Vec<u8>)]) -> Vec<u8> {
        let mut m = query[..2].to_vec();
        m.push(0x80 | flags[0]);
        m.push(flags[1]);
        m.extend_from_slice(&[0, 1]);
        m.extend_from_slice(&(answers.len() as u16).to_be_bytes());
        m.extend_from_slice(&[0, 0, 0, 0]);
        m.extend_from_slice(&query[12..]);
        for (owner, rtype, data) in answers {
            match owner {
                Some(name) => m.extend(name_bytes(name)),
                None => m.extend_from_slice(&[0xC0, 12]),
            }
            m.extend_from_slice(&rtype.to_be_bytes());
            m.extend_from_slice(&[0, 1, 0, 0, 1, 0x2C]);
            m.extend_from_slice(&(data.len() as u16).to_be_bytes());
            m.extend_from_slice(data);
        }
        m
    }

    fn name_bytes(name: &str) -> Vec<u8> {
        let mut b = Vec::new();
        for label in name.split('.').filter(|l| !l.is_empty()) {
            b.push(label.len() as u8);
            b.extend_from_slice(label.as_bytes());
        }
        b.push(0);
        b
    }

    fn srv_data(priority: u16, weight: u16, port: u16, target: &[u8]) -> Vec<u8> {
        let mut d = Vec::new();
        d.extend_from_slice(&priority.to_be_bytes());
        d.extend_from_slice(&weight.to_be_bytes());
        d.extend_from_slice(&port.to_be_bytes());
        d.extend_from_slice(target);
        d
    }

    const NAME: &str = "_minecraft._tcp.example.net";

    #[test]
    fn the_query_asks_for_srv_with_recursion() {
        let q = wire::query_packet(0x1234, NAME, wire::TYPE_SRV).unwrap();
        assert_eq!(&q[..12], &[0x12, 0x34, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
        let mut tail = name_bytes(NAME);
        tail.extend_from_slice(&[0, 33, 0, 1]);
        assert_eq!(&q[12..], &tail[..]);
        assert_eq!(
            wire::query_packet(1, "example.net.", 33),
            wire::query_packet(1, "example.net", 33),
            "a trailing dot is the root"
        );
        assert_eq!(wire::query_packet(1, "a..b", 33), None);
        assert_eq!(wire::query_packet(1, &"x".repeat(64), 33), None);
    }

    #[test]
    fn the_first_srv_record_of_the_answer_is_taken() {
        let q = wire::query_packet(7, NAME, wire::TYPE_SRV).unwrap();
        let r = reply(
            &q,
            [1, 0x80],
            &[
                (
                    None,
                    33,
                    srv_data(0, 5, 25570, &name_bytes("mc.example.net")),
                ),
                (
                    None,
                    33,
                    srv_data(0, 5, 25571, &name_bytes("b.example.net")),
                ),
            ],
        );
        assert_eq!(
            wire::parse_reply(&r, 7),
            Some(Reply::Answer(Some(Srv {
                priority: 0,
                weight: 5,
                port: 25570,
                target: "mc.example.net.".into(),
            })))
        );
        // Behind a CNAME, and with the target compressed onto the
        // question's name.
        let r = reply(
            &q,
            [1, 0x80],
            &[
                (None, 5, name_bytes("srv.example.net")),
                (
                    Some("srv.example.net"),
                    33,
                    srv_data(1, 2, 25565, &[2, b'm', b'c', 0xC0, 28]),
                ),
            ],
        );
        let Some(Reply::Answer(Some(srv))) = wire::parse_reply(&r, 7) else {
            panic!("no SRV in {r:?}");
        };
        assert_eq!((srv.port, srv.target.as_str()), (25565, "mc.example.net."));
        // An answer without SRV records.
        let r = reply(&q, [1, 0x80], &[(None, 1, vec![127, 0, 0, 1])]);
        assert_eq!(wire::parse_reply(&r, 7), Some(Reply::Answer(None)));
    }

    #[test]
    fn response_codes_and_strays() {
        let q = wire::query_packet(9, NAME, wire::TYPE_SRV).unwrap();
        assert_eq!(
            wire::parse_reply(&reply(&q, [1, 0x83], &[]), 9),
            Some(Reply::NoName)
        );
        assert_eq!(
            wire::parse_reply(&reply(&q, [1, 0x82], &[]), 9),
            Some(Reply::Failed(2))
        );
        assert_eq!(
            wire::parse_reply(&reply(&q, [3, 0x80], &[]), 9),
            Some(Reply::Truncated)
        );
        assert_eq!(
            wire::parse_reply(&reply(&q, [1, 0x80], &[]), 10),
            None,
            "another id"
        );
        assert_eq!(wire::parse_reply(&q, 9), None, "a query, not a reply");
        let mut cut = reply(&q, [1, 0x80], &[(None, 33, srv_data(0, 0, 1, &[0]))]);
        cut.truncate(cut.len() - 3);
        assert_eq!(wire::parse_reply(&cut, 9), None);
    }

    #[test]
    fn nameservers_come_from_resolv_conf() {
        let conf = "# generated\nsearch lan\nnameserver 192.168.1.1\n  nameserver ::1\n\
                    ;nameserver 10.0.0.1\nnameserver fe80::1%eth0\noptions ndots:1\n";
        let expect: Vec<std::net::SocketAddr> = vec![
            "192.168.1.1:53".parse().unwrap(),
            "[::1]:53".parse().unwrap(),
        ];
        assert_eq!(wire::nameservers(conf), expect);
    }

    #[test]
    fn a_server_is_asked_over_udp_then_tcp_when_truncated() {
        use std::io::{Read, Write};
        use std::net::{TcpListener, UdpSocket};
        use std::time::Duration;
        // A UDP and a TCP socket on the same local port.
        let (udp, tcp) = (0..20)
            .find_map(|_| {
                let udp = UdpSocket::bind("127.0.0.1:0").ok()?;
                let tcp = TcpListener::bind(udp.local_addr().ok()?).ok()?;
                Some((udp, tcp))
            })
            .expect("a free port");
        let server = udp.local_addr().unwrap();
        let worker = std::thread::spawn(move || {
            let answer = |q: &[u8]| {
                reply(
                    q,
                    [1, 0x80],
                    &[(
                        None,
                        33,
                        srv_data(0, 0, 25599, &name_bytes("play.example.net")),
                    )],
                )
            };
            // First query: answered over UDP.
            let mut buf = [0u8; 512];
            let (n, from) = udp.recv_from(&mut buf).unwrap();
            udp.send_to(&answer(&buf[..n]), from).unwrap();
            // Second: a stray reply, then a truncated one, then TCP.
            let (n, from) = udp.recv_from(&mut buf).unwrap();
            let mut stray = answer(&buf[..n]);
            stray[0] ^= 0xFF;
            udp.send_to(&stray, from).unwrap();
            udp.send_to(&reply(&buf[..n], [3, 0x80], &[]), from)
                .unwrap();
            let (mut s, _) = tcp.accept().unwrap();
            let mut len = [0u8; 2];
            s.read_exact(&mut len).unwrap();
            let mut q = vec![0u8; u16::from_be_bytes(len) as usize];
            s.read_exact(&mut q).unwrap();
            let a = answer(&q);
            s.write_all(&(a.len() as u16).to_be_bytes()).unwrap();
            s.write_all(&a).unwrap();
        });
        let expect = Some(Reply::Answer(Some(Srv {
            priority: 0,
            weight: 0,
            port: 25599,
            target: "play.example.net.".into(),
        })));
        let t = Duration::from_secs(5);
        assert_eq!(wire::ask(server, NAME, t), expect);
        assert_eq!(wire::ask(server, NAME, t), expect);
        worker.join().unwrap();
        // Nobody answering: the query times out.
        let silent = UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = silent.local_addr().unwrap();
        assert_eq!(wire::ask(addr, NAME, Duration::from_millis(200)), None);
    }

    #[test]
    fn names_print_absolute() {
        assert_eq!(absolute("mc.example.net"), "mc.example.net.");
        assert_eq!(absolute("mc.example.net."), "mc.example.net.");
    }

    /// The reserved `.invalid` domain has no records: the lookup fails
    /// quietly, as vanilla's does.
    #[test]
    fn a_missing_record_is_none() {
        assert_eq!(minecraft_srv("port-test.invalid"), None);
    }
}
