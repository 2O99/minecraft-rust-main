//! The multiplayer server list: `ServerData`, `ServerList` (`servers.dat`),
//! `ServerAddress`, CheatBreaker's unsafe-server table, and the background
//! pinger behind the server list (`OldServerPinger` driven from
//! `ServerListEntryNormal`).

use mc_nbt::{NbtCompound, NbtTag};
use mc_protocol::status::{self, StatusResponse};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// `ServerData.ServerResourceMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResourceMode {
    Enabled,
    Disabled,
    #[default]
    Prompt,
}

impl ResourceMode {
    /// The `addServer.resourcePack.*` translation key.
    pub fn key(self) -> &'static str {
        match self {
            ResourceMode::Enabled => "addServer.resourcePack.enabled",
            ResourceMode::Disabled => "addServer.resourcePack.disabled",
            ResourceMode::Prompt => "addServer.resourcePack.prompt",
        }
    }

    /// The next mode when the button is clicked (enum order, wrapping).
    pub fn next(self) -> Self {
        match self {
            ResourceMode::Enabled => ResourceMode::Disabled,
            ResourceMode::Disabled => ResourceMode::Prompt,
            ResourceMode::Prompt => ResourceMode::Enabled,
        }
    }
}

/// What a ping found out (`ServerData`'s runtime fields).
#[derive(Debug, Clone, PartialEq)]
pub struct PingState {
    /// `pingToServer`: −2 while pinging, −1 on failure, else milliseconds.
    pub ping: i64,
    pub motd: String,
    pub population: String,
    /// `version` (protocol) and `gameVersion`.
    pub version: i32,
    pub game_version: String,
    pub player_list: Option<String>,
    pub lunar: bool,
    /// The favicon PNG, base64 (without the `data:` prefix).
    pub icon: Option<String>,
    /// Whether the icon field was part of the reply (absent clears it).
    pub icon_reported: bool,
}

impl Default for PingState {
    fn default() -> Self {
        PingState {
            ping: -2,
            motd: String::new(),
            population: String::new(),
            version: mc_protocol::PROTOCOL_VERSION,
            game_version: "1.7.10".into(),
            player_list: None,
            lunar: false,
            icon: None,
            icon_reported: false,
        }
    }
}

/// `ServerData`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ServerData {
    pub name: String,
    pub ip: String,
    /// `field_147411_m`: the stored base64 icon.
    pub icon: Option<String>,
    pub resource_mode: ResourceMode,
    /// Pinned servers are never written to `servers.dat`.
    pub dont_save: bool,
    /// LAN servers (`field_152588_l`).
    pub lan: bool,
}

impl ServerData {
    pub fn new(name: impl Into<String>, ip: impl Into<String>) -> Self {
        ServerData {
            name: name.into(),
            ip: ip.into(),
            ..Default::default()
        }
    }

    /// `getNBTCompound`.
    pub fn to_nbt(&self) -> NbtCompound {
        let mut c = NbtCompound::new();
        c.put("name", NbtTag::String(self.name.clone()));
        c.put("ip", NbtTag::String(self.ip.clone()));
        if let Some(i) = &self.icon {
            c.put("icon", NbtTag::String(i.clone()));
        }
        match self.resource_mode {
            ResourceMode::Enabled => c.put("acceptTextures", NbtTag::Byte(1)),
            ResourceMode::Disabled => c.put("acceptTextures", NbtTag::Byte(0)),
            ResourceMode::Prompt => {}
        }
        c
    }

    /// `getServerDataFromNBTCompound`.
    pub fn from_nbt(c: &NbtCompound) -> Self {
        let s = |k: &str| match c.get(k) {
            Some(NbtTag::String(s)) => s.clone(),
            _ => String::new(),
        };
        let icon = match c.get("icon") {
            Some(NbtTag::String(s)) => Some(s.clone()),
            _ => None,
        };
        let resource_mode = match c.get("acceptTextures") {
            Some(NbtTag::Byte(b)) => {
                if *b != 0 {
                    ResourceMode::Enabled
                } else {
                    ResourceMode::Disabled
                }
            }
            _ => ResourceMode::Prompt,
        };
        ServerData {
            name: s("name"),
            ip: s("ip"),
            icon,
            resource_mode,
            dont_save: false,
            lan: false,
        }
    }

    /// `ServerData.isCheatBreakerServer`.
    pub fn is_cheatbreaker(state: &PingState) -> bool {
        state.version == -1332
    }
}

/// `ServerList`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ServerList {
    pub servers: Vec<ServerData>,
    path: PathBuf,
}

/// `GlobalSettings.pinnedServers`: (name, address). The reference client
/// ships the list empty (its entries are commented out).
pub const PINNED_SERVERS: [(&str, &str); 0] = [];

/// `UnsafeServerAction`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnsafeAction {
    Warn,
    Block,
}

/// `GlobalSettings.unsafeServers`: (address prefix, message, action).
pub const UNSAFE_SERVERS: [(&str, &str, UnsafeAction); 4] = [
    (
        "warnedserver.us",
        "This server is a test IP for warned servers",
        UnsafeAction::Warn,
    ),
    (
        "blockedserver.us",
        "This server is a test IP for blocked servers",
        UnsafeAction::Block,
    ),
    (
        "bridge.rip",
        "Bridge Network is unsafe.",
        UnsafeAction::Warn,
    ),
    ("potpvp.com", "Potpvp is unsafe.", UnsafeAction::Warn),
];

/// `GuiMultiplayer.func_146791_a`'s unsafe-server check: the address
/// starts with the entry, or is the entry wrapped in alphanumerics
/// (`([a-zA-Z0-9]+)entry([a-zA-Z0-9]+)`, where the dots of the entry are
/// regex wildcards).
pub fn unsafe_server(ip: &str) -> Option<(&'static str, UnsafeAction)> {
    let ip = ip.to_lowercase();
    UNSAFE_SERVERS.iter().find_map(|(entry, msg, action)| {
        let hit = ip.starts_with(entry) || wrapped_match(&ip, entry);
        hit.then_some((*msg, *action))
    })
}

/// `s.matches("([a-zA-Z0-9]+)" + entry + "([a-zA-Z0-9]+)")`, with `.` in
/// `entry` matching any character.
fn wrapped_match(s: &str, entry: &str) -> bool {
    let s: Vec<char> = s.chars().collect();
    let e: Vec<char> = entry.chars().collect();
    if s.len() < e.len() + 2 {
        return false;
    }
    (1..=s.len() - e.len() - 1).any(|start| {
        let end = start + e.len();
        s[..start].iter().all(char::is_ascii_alphanumeric)
            && s[end..].iter().all(char::is_ascii_alphanumeric)
            && !s[end..].is_empty()
            && s[start..end]
                .iter()
                .zip(&e)
                .all(|(a, b)| *b == '.' || a == b)
    })
}

impl ServerList {
    pub fn path(game_dir: &Path) -> PathBuf {
        game_dir.join("servers.dat")
    }

    /// `loadServerList`: pinned servers first, then `servers.dat`.
    /// `servers.dat` is uncompressed NBT (`CompressedStreamTools.read`).
    pub fn load(game_dir: &Path) -> Self {
        let path = Self::path(game_dir);
        let mut servers = Vec::new();
        match std::fs::read(&path) {
            Ok(bytes) => match mc_nbt::read_root(
                &mut std::io::Cursor::new(&bytes[..]),
                &mut mc_nbt::NbtSizeTracker::unlimited(),
            ) {
                Ok(root) => {
                    for (name, ip) in PINNED_SERVERS {
                        servers.push(ServerData {
                            dont_save: true,
                            ..ServerData::new(name, ip)
                        });
                    }
                    if let Some(NbtTag::List(list)) = root.get("servers") {
                        for t in list.iter() {
                            if let NbtTag::Compound(c) = t {
                                servers.push(ServerData::from_nbt(c));
                            }
                        }
                    }
                }
                Err(e) => tracing::error!("Couldn't load server list: {e}"),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => tracing::error!("Couldn't load server list: {e}"),
        }
        ServerList { servers, path }
    }

    /// `saveServerList` (`CompressedStreamTools.safeWrite`: write a temp
    /// file, then replace).
    pub fn save(&self) {
        let mut list = mc_nbt::NbtList::new();
        for s in self.servers.iter().filter(|s| !s.dont_save) {
            // Every element is a compound, so the push cannot mismatch.
            let _ = list.push(NbtTag::Compound(s.to_nbt()));
        }
        let mut root = NbtCompound::new();
        root.put("servers", NbtTag::List(list));
        let result = (|| -> std::io::Result<()> {
            let mut out = Vec::new();
            mc_nbt::write_root(&root, &mut out)
                .map_err(|e| std::io::Error::other(e.to_string()))?;
            if let Some(dir) = self.path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let tmp = self.path.with_extension("dat_tmp");
            std::fs::write(&tmp, out)?;
            std::fs::rename(&tmp, &self.path)
        })();
        if let Err(e) = result {
            tracing::error!("Couldn't save server list: {e}");
        }
    }

    /// `swapServers`: pinned servers never move.
    pub fn swap(&mut self, a: usize, b: usize) {
        if a < self.servers.len()
            && b < self.servers.len()
            && !self.servers[a].dont_save
            && !self.servers[b].dont_save
        {
            self.servers.swap(a, b);
            self.save();
        }
    }
}

/// `ServerAddress`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerAddress {
    pub host: String,
    pub port: u16,
}

fn parse_int(s: &str, default: i32) -> i32 {
    s.trim().parse().unwrap_or(default)
}

impl ServerAddress {
    /// `ServerAddress.func_78860_a` without the SRV lookup: `host`,
    /// `host:port` and `[ipv6]:port`.
    pub fn parse_literal(s: &str) -> (String, i32) {
        let mut parts: Vec<String> = s.split(':').map(str::to_string).collect();
        if s.starts_with('[')
            && let Some(close) = s.find(']').filter(|i| *i > 0)
        {
            let host = s[1..close].to_string();
            let rest = s[close + 1..].trim();
            parts = match rest.strip_prefix(':') {
                Some(p) => vec![host, p.to_string()],
                None => vec![host],
            };
        }
        if parts.len() > 2 {
            parts = vec![s.to_string()];
        }
        let port = parts.get(1).map_or(25565, |p| parse_int(p, 25565));
        (parts.swap_remove(0), port)
    }

    /// `func_78860_a`: when no explicit port is given, the
    /// `_minecraft._tcp.<host>` SRV record (if `srv` finds one) supplies
    /// the target and port.
    pub fn parse(s: &str, srv: &dyn Fn(&str) -> Option<(String, u16)>) -> ServerAddress {
        let (mut host, mut port) = Self::parse_literal(s);
        if port == 25565
            && let Some((h, p)) = srv(&host)
        {
            host = h;
            port = p as i32;
        }
        ServerAddress {
            host,
            port: port as u16,
        }
    }
}

/// `ServerAddress.getServerAddress`: the target (with JNDI's trailing dot)
/// and port of the `_minecraft._tcp.<host>` SRV record, or `None`, which
/// keeps the host on port 25565.
pub fn srv(host: &str) -> Option<(String, u16)> {
    crate::dns::minecraft_srv(host).map(|r| (r.target, r.port))
}

/// `InetAddress.getByName(host)` with a port: Java lists IPv4 addresses
/// first (`java.net.preferIPv6Addresses` is false by default), so
/// `localhost` is 127.0.0.1 even where the system resolver puts ::1 first.
pub fn resolve(host: &str, port: u16) -> Option<std::net::SocketAddr> {
    let all: Vec<_> = (host, port).to_socket_addrs().ok()?.collect();
    all.iter()
        .find(|a| a.is_ipv4())
        .or_else(|| all.first())
        .copied()
}

/// `OldServerPinger.func_147224_a` and its legacy fallback, run to
/// completion on the calling thread.
pub fn ping(address: &str, timeout: Duration) -> PingState {
    let slot = Mutex::new(PingState::default());
    ping_into(address, timeout, &slot);
    slot.into_inner().unwrap_or_else(|e| e.into_inner())
}

/// `ServerListEntryNormal`'s pinger task: `OldServerPinger.func_147224_a`
/// with the steps landing in `slot` as the Java fields change. The entry
/// stays as it is (`pingToServer` −2) while the address is looked up and
/// the connection opens, reads "Pinging..." (−1) once it is open, then
/// takes the server's info and finally the round trip. A host that does
/// not resolve or a connection that cannot be opened ends the task
/// ("Can't resolve hostname" / "Can't connect to server."); a connection
/// that closes before the info arrives logs "Can't ping" and falls back on
/// the legacy ping (`func_147225_b`).
pub fn ping_into(address: &str, timeout: Duration, slot: &Mutex<PingState>) {
    let set = |f: &dyn Fn(&mut PingState)| {
        let mut st = slot.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut st)
    };
    let addr = ServerAddress::parse(address, &srv);
    let Some(sock) = resolve(&addr.host, addr.port) else {
        set(&|st| {
            st.ping = -1;
            st.motd = "\u{a7}4Can't resolve hostname".into();
        });
        return;
    };
    let connect = || -> std::io::Result<TcpStream> {
        let s = TcpStream::connect_timeout(&sock, timeout)?;
        s.set_read_timeout(Some(timeout))?;
        s.set_write_timeout(Some(timeout))?;
        s.set_nodelay(true)?;
        Ok(s)
    };
    let mut stream = match connect() {
        Ok(s) => s,
        Err(_) => {
            set(&|st| {
                st.ping = -1;
                st.motd = "\u{a7}4Can't connect to server.".into();
            });
            return;
        }
    };
    set(&|st| {
        st.motd = "Pinging...".into();
        st.ping = -1;
        st.player_list = None;
    });
    let start = std::time::Instant::now();
    let now = move || start.elapsed().as_millis() as i64;
    match status::query_info(&mut stream, &addr.host, addr.port) {
        Ok(resp) => {
            set(&|st| apply_status(st, &resp));
            // A pong that never comes leaves the round trip at −1.
            if let Ok(rtt) = status::query_pong(&mut stream, &now) {
                set(&|st| st.ping = rtt);
            }
        }
        Err(e) => {
            tracing::error!("Can't ping {address}: {e}");
            set(&|st| {
                st.motd = "\u{a7}4Can't connect to server.".into();
                st.population = String::new();
            });
            // func_147225_b: the legacy ping may still fill in the entry.
            if let Ok(mut s) = connect()
                && let Ok(Some(l)) = status::legacy_query(&mut s, &addr.host, addr.port)
            {
                set(&|st| {
                    st.version = -1;
                    st.game_version = l.version.clone();
                    st.motd = l.motd.clone();
                    st.population = format!("\u{a7}7{}\u{a7}8/\u{a7}7{}", l.online, l.max);
                });
            }
        }
    }
}

/// `handleServerInfo`.
fn apply_status(st: &mut PingState, r: &StatusResponse) {
    st.lunar = r.lc_server.is_some();
    st.motd = r
        .description
        .as_ref()
        .map(|d| d.formatted_text(&|_| None))
        .unwrap_or_default();
    match &r.version {
        Some((name, proto)) => {
            st.game_version = name.clone();
            st.version = *proto;
        }
        None => {
            st.game_version = "Old".into();
            st.version = 0;
        }
    }
    match &r.players {
        Some(p) => {
            st.population = format!("\u{a7}7{}\u{a7}8/\u{a7}7{}", p.online, p.max);
            if !p.sample.is_empty() {
                let mut list = p.sample.join("\n");
                if (p.sample.len() as i32) < p.online {
                    list.push_str(&format!(
                        "\n... and {} more ...",
                        p.online - p.sample.len() as i32
                    ));
                }
                st.player_list = Some(list);
            }
        }
        None => st.population = "\u{a7}8???".into(),
    }
    st.icon_reported = true;
    st.icon = match &r.favicon {
        Some(f) => match f.strip_prefix("data:image/png;base64,") {
            Some(b) => Some(b.to_string()),
            None => {
                tracing::error!("Invalid server icon (unknown format)");
                None
            }
        },
        None => None,
    };
}

/// Pings running in the background (`ServerListEntryNormal.field_148302_b`,
/// a pool of five daemon threads). Results are shared slots the screen
/// reads every frame.
/// Queued pings: the address and the slot its result goes to.
type PingJobs = Arc<Mutex<Vec<(String, Arc<Mutex<PingState>>)>>>;

#[derive(Default)]
pub struct Pinger {
    jobs: PingJobs,
    workers: usize,
    stop: Arc<std::sync::atomic::AtomicBool>,
}

impl Pinger {
    pub fn new() -> Self {
        Self::default()
    }

    /// Queue a ping; the returned slot reads "Pinging..." until it ends.
    pub fn submit(&mut self, address: &str) -> Arc<Mutex<PingState>> {
        let slot = Arc::new(Mutex::new(PingState::default()));
        self.jobs
            .lock()
            .unwrap()
            .push((address.to_string(), slot.clone()));
        if self.workers < 5 {
            self.workers += 1;
            let jobs = self.jobs.clone();
            let stop = self.stop.clone();
            std::thread::Builder::new()
                .name(format!("Server Pinger #{}", self.workers))
                .spawn(move || {
                    loop {
                        if stop.load(std::sync::atomic::Ordering::Relaxed) {
                            return;
                        }
                        // The executor's queue runs its tasks in order.
                        let job = {
                            let mut q = jobs.lock().unwrap();
                            (!q.is_empty()).then(|| q.remove(0))
                        };
                        let Some((addr, slot)) = job else {
                            std::thread::sleep(Duration::from_millis(50));
                            continue;
                        };
                        ping_into(&addr, Duration::from_secs(5), &slot);
                    }
                })
                .ok();
        }
        slot
    }

    /// `func_147226_b`: cancel queued pings and let the workers exit.
    pub fn cancel(&mut self) {
        self.jobs.lock().unwrap().clear();
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

impl Drop for Pinger {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn addresses_parse_like_server_address() {
        assert_eq!(
            ServerAddress::parse_literal("mc.example.net"),
            ("mc.example.net".into(), 25565)
        );
        assert_eq!(
            ServerAddress::parse_literal("mc.example.net:25566"),
            ("mc.example.net".into(), 25566)
        );
        assert_eq!(
            ServerAddress::parse_literal("[::1]:25570"),
            ("::1".into(), 25570)
        );
        assert_eq!(ServerAddress::parse_literal("[::1]"), ("::1".into(), 25565));
        assert_eq!(
            ServerAddress::parse_literal("a:b:c"),
            ("a:b:c".into(), 25565)
        );
        assert_eq!(
            ServerAddress::parse_literal("host:notaport"),
            ("host".into(), 25565)
        );
        let srv = |h: &str| (h == "example.net").then(|| ("mc.example.net.".to_string(), 25570));
        assert_eq!(
            ServerAddress::parse("example.net", &srv),
            ServerAddress {
                host: "mc.example.net.".into(),
                port: 25570
            }
        );
        assert_eq!(ServerAddress::parse("example.net:1234", &srv).port, 1234);
    }

    #[test]
    fn servers_dat_round_trips() {
        let dir = std::env::temp_dir().join(format!("mc-servers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut l = ServerList::load(&dir);
        assert!(l.servers.is_empty());
        l.servers.push(ServerData::new("A", "a.example"));
        l.servers.push(ServerData {
            icon: Some("iVBOR".into()),
            resource_mode: ResourceMode::Disabled,
            ..ServerData::new("B", "b.example:25570")
        });
        l.save();
        let back = ServerList::load(&dir);
        assert_eq!(back.servers, l.servers);
        let mut back = back;
        back.swap(0, 1);
        assert_eq!(ServerList::load(&dir).servers[0].name, "B");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unsafe_servers_match_prefix_and_wrapped_forms() {
        assert_eq!(
            unsafe_server("Bridge.rip"),
            Some(("Bridge Network is unsafe.", UnsafeAction::Warn))
        );
        assert_eq!(
            unsafe_server("blockedserver.us:25565").map(|x| x.1),
            Some(UnsafeAction::Block)
        );
        assert!(
            unsafe_server("na.potpvp.comx").is_none(),
            "dots are not alphanumeric"
        );
        assert!(unsafe_server("xpotpvp.comx").is_some());
        assert!(unsafe_server("example.com").is_none());
    }

    #[test]
    fn status_fills_ping_state() {
        let json = serde_json::json!({
            "description": "Hi",
            "players": {"max": 10, "online": 3, "sample": [{"name": "a"}]},
            "version": {"name": "1.7.10", "protocol": 5},
            "favicon": "data:image/png;base64,QUJD"
        });
        let r = StatusResponse::from_json(&json).unwrap();
        let mut st = PingState::default();
        apply_status(&mut st, &r);
        assert_eq!(st.motd, "Hi\u{a7}r");
        assert_eq!(st.population, "\u{a7}73\u{a7}8/\u{a7}710");
        assert_eq!(st.player_list.as_deref(), Some("a\n... and 2 more ..."));
        assert_eq!(st.icon.as_deref(), Some("QUJD"));
    }

    #[test]
    fn unreachable_server_reports_failure() {
        // Port 1 on localhost refuses connections.
        let st = ping("127.0.0.1:1", Duration::from_millis(500));
        assert_eq!(st.ping, -1);
        assert!(st.motd.contains("Can't connect"), "{}", st.motd);
        assert_eq!(st.population, "");
    }

    /// A status server on a free local port, run by `serve` on its own
    /// thread. The address carries that port, so no SRV lookup is made.
    fn status_server(
        serve: impl FnOnce(std::net::TcpListener) + Send + 'static,
    ) -> (String, std::thread::JoinHandle<()>) {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = format!("127.0.0.1:{}", l.local_addr().unwrap().port());
        (addr, std::thread::spawn(move || serve(l)))
    }

    /// Read `C00Handshake` and `C00PacketServerQuery`, answer with this
    /// `S00PacketServerInfo`.
    fn answer_info(s: &mut TcpStream, json: &str) {
        let (id, mut hs) = status::read_packet(s).unwrap();
        assert_eq!(id, 0);
        assert_eq!(hs.read_var_int().unwrap(), mc_protocol::PROTOCOL_VERSION);
        assert_eq!(hs.read_string(255).unwrap(), "127.0.0.1");
        assert_eq!(status::read_packet(s).unwrap().0, 0);
        let mut info = mc_protocol::PacketBuffer::new();
        info.write_string(json).unwrap();
        status::write_packet(s, 0, &info).unwrap();
    }

    const INFO: &str = r#"{"description":"Hi","players":{"max":20,"online":1},"version":{"name":"1.7.10","protocol":5}}"#;

    #[test]
    fn a_ping_takes_the_info_then_the_round_trip() {
        let (addr, server) = status_server(|l| {
            let (mut s, _) = l.accept().unwrap();
            answer_info(&mut s, INFO);
            let (id, mut ping) = status::read_packet(&mut s).unwrap();
            assert_eq!(id, 1);
            let mut pong = mc_protocol::PacketBuffer::new();
            pong.write_long(ping.read_long().unwrap());
            status::write_packet(&mut s, 1, &pong).unwrap();
        });
        let st = ping(&addr, Duration::from_secs(2));
        server.join().unwrap();
        assert_eq!(st.motd, "Hi\u{a7}r");
        assert_eq!(st.population, "\u{a7}71\u{a7}8/\u{a7}720");
        assert_eq!((st.version, st.game_version.as_str()), (5, "1.7.10"));
        assert!(st.ping >= 0, "{}", st.ping);
    }

    /// `handlePong` never runs: the entry keeps the info and shows no
    /// connection (−1).
    #[test]
    fn a_ping_without_a_pong_keeps_the_info() {
        let (addr, server) = status_server(|l| {
            let (mut s, _) = l.accept().unwrap();
            answer_info(&mut s, INFO);
        });
        let st = ping(&addr, Duration::from_secs(2));
        server.join().unwrap();
        assert_eq!(st.motd, "Hi\u{a7}r");
        assert_eq!(st.ping, -1);
    }

    /// `onDisconnect` before the info: "Can't connect to server.", then the
    /// legacy ping (`func_147225_b`) fills the entry in.
    #[test]
    fn a_connection_closed_before_the_info_tries_the_legacy_ping() {
        let (addr, server) = status_server(|l| {
            drop(l.accept().unwrap());
            let (mut s, _) = l.accept().unwrap();
            let port = l.local_addr().unwrap().port();
            let mut req = vec![0u8; status::legacy_request("127.0.0.1", port).len()];
            s.read_exact(&mut req).unwrap();
            assert_eq!(req, status::legacy_request("127.0.0.1", port));
            let units: Vec<u16> = "\u{a7}1\u{0}78\u{0}1.6.4\u{0}Old one\u{0}3\u{0}10"
                .encode_utf16()
                .collect();
            let mut kick = vec![0xFF];
            kick.extend_from_slice(&(units.len() as u16).to_be_bytes());
            for u in units {
                kick.extend_from_slice(&u.to_be_bytes());
            }
            s.write_all(&kick).unwrap();
        });
        let st = ping(&addr, Duration::from_secs(2));
        server.join().unwrap();
        assert_eq!((st.version, st.game_version.as_str()), (-1, "1.6.4"));
        assert_eq!(st.motd, "Old one");
        assert_eq!(st.population, "\u{a7}73\u{a7}8/\u{a7}710");
        assert_eq!(st.ping, -1);
    }
}

/// `ThreadLanServerPing.getMotdFromPingResponse`.
pub fn lan_motd(s: &str) -> String {
    let Some(a) = s.find("[MOTD]") else {
        return "missing no".into();
    };
    let start = a + "[MOTD]".len();
    match s[start..].find("[/MOTD]") {
        Some(b) => s[start..start + b].to_string(),
        None => "missing no".into(),
    }
}

/// `ThreadLanServerPing.getAdFromPingResponse`: the port, if the reply
/// has exactly one `[/MOTD]` followed by `[AD]port[/AD]`.
pub fn lan_ad(s: &str) -> Option<String> {
    let a = s.find("[/MOTD]")?;
    let after = a + "[/MOTD]".len();
    if s[after..].contains("[/MOTD]") {
        return None;
    }
    let b = after + s[after..].find("[AD]")? + "[AD]".len();
    let c = s[b..].find("[/AD]")?;
    Some(s[b..b + c].to_string())
}

/// `LanServerDetector.LanServer`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanServer {
    pub motd: String,
    /// `host:port`.
    pub address: String,
}

/// `LanServerDetector.LanServerList` plus its `ThreadLanServerFind`.
pub struct LanDetector {
    servers: Arc<Mutex<(Vec<LanServer>, bool)>>,
    stop: Arc<std::sync::atomic::AtomicBool>,
}

impl LanDetector {
    /// `func_77551_a`: record a multicast announcement from `from`.
    fn announce(list: &mut (Vec<LanServer>, bool), text: &str, from: std::net::IpAddr) {
        let Some(port) = lan_ad(text) else { return };
        let address = format!("{from}:{port}");
        if !list.0.iter().any(|s| s.address == address) {
            list.0.push(LanServer {
                motd: lan_motd(text),
                address,
            });
            list.1 = true;
        }
    }

    /// Start listening on 224.0.2.60:4445. Fails when the socket cannot
    /// be bound ("Unable to start LAN server detection").
    pub fn start() -> std::io::Result<LanDetector> {
        use std::net::{Ipv4Addr, UdpSocket};
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 4445))?;
        socket.join_multicast_v4(&Ipv4Addr::new(224, 0, 2, 60), &Ipv4Addr::UNSPECIFIED)?;
        socket.set_read_timeout(Some(Duration::from_millis(500)))?;
        let servers = Arc::new(Mutex::new((Vec::new(), false)));
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (list, flag) = (servers.clone(), stop.clone());
        std::thread::Builder::new()
            .name("LanServerDetector".into())
            .spawn(move || {
                let mut buf = [0u8; 1024];
                while !flag.load(std::sync::atomic::Ordering::Relaxed) {
                    match socket.recv_from(&mut buf) {
                        Ok((n, from)) => {
                            let text = String::from_utf8_lossy(&buf[..n]).to_string();
                            Self::announce(&mut list.lock().unwrap(), &text, from.ip());
                        }
                        Err(e)
                            if matches!(
                                e.kind(),
                                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                            ) => {}
                        Err(e) => {
                            tracing::error!("Couldn't ping server: {e}");
                            break;
                        }
                    }
                }
            })?;
        Ok(LanDetector { servers, stop })
    }

    /// `getWasUpdated` + `getLanServers` + `setWasNotUpdated`.
    pub fn take_update(&self) -> Option<Vec<LanServer>> {
        let mut g = self.servers.lock().unwrap();
        if g.1 {
            g.1 = false;
            Some(g.0.clone())
        } else {
            None
        }
    }
}

impl Drop for LanDetector {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

#[cfg(test)]
mod lan_tests {
    use super::*;

    #[test]
    fn lan_announcements_parse() {
        let s = "[MOTD]Steve - New World[/MOTD][AD]51234[/AD]";
        assert_eq!(lan_motd(s), "Steve - New World");
        assert_eq!(lan_ad(s).as_deref(), Some("51234"));
        assert_eq!(lan_ad("[MOTD]x[/MOTD][/MOTD][AD]1[/AD]"), None);
        assert_eq!(lan_motd("nothing"), "missing no");
        let mut list = (Vec::new(), false);
        let ip: std::net::IpAddr = "192.168.0.5".parse().unwrap();
        LanDetector::announce(&mut list, s, ip);
        LanDetector::announce(&mut list, s, ip);
        assert_eq!(list.0.len(), 1);
        assert_eq!(list.0[0].address, "192.168.0.5:51234");
        assert!(list.1);
    }
}
