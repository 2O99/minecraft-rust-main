//! Sharing the cosmetics between the players of the port: each client
//! publishes the cape, wings and emote its player wears, and reads the
//! other players', so everyone sees everyone's.
//!
//! The shared place is a Firebase Realtime Database (or anything that
//! speaks its REST: `PUT <base>/cb/players/<name>.json` stores a player,
//! `GET <base>/cb/players.json` gives them all). Players are known by
//! their name in lower case, which is what the game shows of the others.
//! A background thread does the exchanges, so the game never waits on the
//! network; a failed one is tried again later.

use super::cosmetics::{CAPES, Emote, Playing, WINGS, Worn};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The project's database, unless `cosmetics-server.txt` in the config
/// folder names another (or is empty, turning sharing off).
pub const DEFAULT_SERVER: &str = "https://cheatbreakerakeno-default-rtdb.firebaseio.com";

/// How often the others are read, and how often the player is published
/// again unchanged (so a lost write heals).
const READ_EVERY: Duration = Duration::from_millis(1500);
const REPUBLISH_EVERY_MS: i64 = 60_000;

/// What one player shares.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Shared {
    pub cape: Option<String>,
    pub wings: Option<String>,
    /// The emote playing and when it started on its player's clock: the
    /// start tells a new play of the same emote from the old one.
    pub emote: Option<(Emote, i64)>,
}

impl Shared {
    /// What the player wearing `worn` shares.
    pub fn of(worn: &Worn) -> Shared {
        Shared {
            cape: worn.cape.clone(),
            wings: worn.wings.clone(),
            emote: worn.emote.map(|p| (p.emote, p.started_ms)),
        }
    }

    /// The JSON stored for it; `now` marks when.
    pub fn to_json(&self, now: i64) -> Value {
        json!({
            "cape": self.cape,
            "wings": self.wings,
            "emote": self.emote.map(|(e, _)| e.name()),
            "emoteStart": self.emote.map(|(_, s)| s),
            "t": now,
        })
    }

    /// One stored player; names the resources do not carry are dropped.
    pub fn from_json(v: &Value) -> Shared {
        let pick = |key: &str, list: &[&str]| {
            v[key]
                .as_str()
                .filter(|n| list.contains(n))
                .map(str::to_string)
        };
        let emote = v["emote"]
            .as_str()
            .and_then(|n| Emote::ALL.into_iter().find(|e| e.name() == n))
            .zip(v["emoteStart"].as_i64());
        Shared {
            cape: pick("cape", CAPES),
            wings: pick("wings", WINGS),
            emote,
        }
    }
}

/// A key the database takes for a player's name (`.`, `#`, `$`, `[`, `]`
/// and `/` are not allowed; Minecraft names never have them anyway).
pub fn key(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Another player as this client draws them.
#[derive(Debug, Clone, Default)]
struct Other {
    shared: Shared,
    /// When this client saw the emote start, on its own clock (the two
    /// clocks need not agree).
    seen_ms: i64,
}

#[derive(Default)]
struct State {
    /// The player's own, waiting to be written: their key and what they
    /// share.
    pending: Option<(String, Shared)>,
    others: HashMap<String, Other>,
    /// The last error, for the log.
    error: Option<String>,
}

/// The sharing: a handle the game keeps, and the thread behind it.
pub struct CosmeticsSync {
    state: Arc<Mutex<State>>,
    /// What was last handed to the thread, and when.
    last: Option<(String, Shared, i64)>,
    pub enabled: bool,
}

impl CosmeticsSync {
    /// Read the server from `dir` and start the thread (none when sharing
    /// is off).
    pub fn start(dir: &Path) -> CosmeticsSync {
        let base = std::fs::read_to_string(dir.join("cosmetics-server.txt"))
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|_| DEFAULT_SERVER.to_string());
        let base = base.trim_end_matches('/').to_string();
        let state = Arc::new(Mutex::new(State::default()));
        let enabled = base.starts_with("https://") || base.starts_with("http://");
        if enabled {
            let s = state.clone();
            let _ = std::thread::Builder::new()
                .name("cosmetics-sync".into())
                .spawn(move || run(&base, &s));
        }
        CosmeticsSync {
            state,
            last: None,
            enabled,
        }
    }

    /// Sharing off (tests, or no server).
    pub fn off() -> CosmeticsSync {
        CosmeticsSync {
            state: Arc::new(Mutex::new(State::default())),
            last: None,
            enabled: false,
        }
    }

    /// Once a tick: hand the player's cosmetics to the thread when they
    /// changed (or a while went by).
    pub fn publish(&mut self, name: &str, worn: &Worn, now_ms: i64) {
        if !self.enabled || name.is_empty() {
            return;
        }
        let k = key(name);
        let shared = Shared::of(worn);
        let same = self.last.as_ref().is_some_and(|(lk, ls, at)| {
            *lk == k && *ls == shared && now_ms - at < REPUBLISH_EVERY_MS
        });
        if same {
            return;
        }
        self.last = Some((k.clone(), shared.clone(), now_ms));
        if let Ok(mut s) = self.state.lock() {
            s.pending = Some((k, shared));
        }
    }

    /// What the other players wear now, by [`key`] of their name: their
    /// emote only while it plays.
    pub fn others(&self, now_ms: i64) -> HashMap<String, Worn> {
        let Ok(s) = self.state.lock() else {
            return HashMap::new();
        };
        s.others
            .iter()
            .map(|(k, o)| {
                let emote = o
                    .shared
                    .emote
                    .map(|(emote, _)| Playing {
                        emote,
                        started_ms: o.seen_ms,
                        prev_view: Playing::NO_VIEW,
                    })
                    .filter(|p| !p.over(now_ms));
                let worn = Worn {
                    cape: o.shared.cape.clone(),
                    wings: o.shared.wings.clone(),
                    emote,
                };
                (k.clone(), worn)
            })
            .collect()
    }
}

fn wall_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// Fold a read of every player into what this client knows: a new emote
/// start is seen at `now`.
fn merge(others: &mut HashMap<String, Other>, all: &Value, own: Option<&str>, now: i64) {
    let Some(map) = all.as_object() else {
        others.clear();
        return;
    };
    others.retain(|k, _| map.contains_key(k));
    for (k, v) in map {
        if Some(k.as_str()) == own {
            continue;
        }
        let shared = Shared::from_json(v);
        let o = others.entry(k.clone()).or_default();
        if shared.emote != o.shared.emote {
            o.seen_ms = now;
        }
        o.shared = shared;
    }
}

/// The thread: write the player when asked, read everyone every
/// [`READ_EVERY`].
fn run(base: &str, state: &Arc<Mutex<State>>) {
    let Ok(client) = crate::http::Client::new() else {
        return;
    };
    let mut own: Option<String> = None;
    loop {
        let pending = state.lock().ok().and_then(|mut s| s.pending.take());
        if let Some((k, shared)) = pending {
            let url = format!("{base}/cb/players/{k}.json");
            match client.put_json(&url, &shared.to_json(wall_ms())) {
                Ok(r) if r.is_success() => own = Some(k),
                other => {
                    let why = match other {
                        Ok(r) => format!("status {}", r.status),
                        Err(e) => e.to_string(),
                    };
                    tracing::warn!("cosmetics: publishing failed: {why}");
                    if let Ok(mut s) = state.lock() {
                        // Tried again with the next change or heartbeat,
                        // unless a newer one is already waiting.
                        s.pending.get_or_insert((k, shared));
                        s.error = Some(why);
                    }
                }
            }
        }
        match client.get(&format!("{base}/cb/players.json"), &[]) {
            Ok(r) if r.is_success() => {
                let all = r.json();
                if let Ok(mut s) = state.lock() {
                    merge(&mut s.others, &all, own.as_deref(), wall_ms());
                    s.error = None;
                }
            }
            Ok(r) => {
                if let Ok(mut s) = state.lock() {
                    s.error = Some(format!("status {}", r.status));
                }
            }
            Err(e) => {
                if let Ok(mut s) = state.lock() {
                    s.error = Some(e.to_string());
                }
            }
        }
        std::thread::sleep(READ_EVERY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn worn() -> Worn {
        Worn {
            cape: Some(CAPES[0].to_string()),
            wings: Some(WINGS[0].to_string()),
            emote: Some(Playing {
                emote: Emote::Dab,
                started_ms: 1_000,
                prev_view: 0,
            }),
        }
    }

    #[test]
    fn what_is_shared_survives_the_json() {
        let s = Shared::of(&worn());
        assert_eq!(Shared::from_json(&s.to_json(5)), s);
        assert_eq!(
            Shared::from_json(&json!({"cape": "not a cape"})),
            Shared::default()
        );
    }

    #[test]
    fn names_become_keys() {
        assert_eq!(key("Cinnox21"), "cinnox21");
        assert_eq!(key("a.b/c"), "a_b_c");
    }

    #[test]
    fn a_new_emote_starts_when_this_client_sees_it() {
        let mut others = HashMap::new();
        let all = json!({
            "me": Shared::of(&worn()).to_json(0),
            "bob": Shared::of(&worn()).to_json(0),
        });
        merge(&mut others, &all, Some("me"), 50_000);
        assert!(!others.contains_key("me"));
        assert_eq!(others["bob"].seen_ms, 50_000);
        // The same play read again keeps its start.
        merge(&mut others, &all, Some("me"), 51_000);
        assert_eq!(others["bob"].seen_ms, 50_000);
        // Gone from the database: gone here.
        merge(&mut others, &json!({}), Some("me"), 52_000);
        assert!(others.is_empty());
    }

    #[test]
    fn others_show_the_emote_while_it_plays() {
        let sync = CosmeticsSync::off();
        {
            let mut s = sync.state.lock().unwrap();
            let all = json!({ "bob": Shared::of(&worn()).to_json(0) });
            merge(&mut s.others, &all, None, 10_000);
        }
        let w = &sync.others(10_500)["bob"];
        assert_eq!(w.cape.as_deref(), Some(CAPES[0]));
        assert_eq!(w.emote.map(|p| p.emote), Some(Emote::Dab));
        let later = 10_000 + Emote::Dab.duration_ms();
        assert!(sync.others(later)["bob"].emote.is_none());
    }

    #[test]
    fn unchanged_cosmetics_are_not_sent_again_at_once() {
        let mut sync = CosmeticsSync::off();
        sync.enabled = true;
        sync.publish("Me", &worn(), 0);
        assert!(sync.state.lock().unwrap().pending.take().is_some());
        sync.publish("Me", &worn(), 1_000);
        assert!(sync.state.lock().unwrap().pending.is_none());
        sync.publish("Me", &worn(), REPUBLISH_EVERY_MS + 1);
        assert!(sync.state.lock().unwrap().pending.is_some());
    }
}
