//! The client's whitelist: only the accounts on the list in the project's
//! database (`<base>/cb/whitelist.json`, the cosmetics' database) may play.
//! The list is a JSON object whose keys are the names in lower case (the
//! value `true`), or an array of names. While the list is missing from the
//! database everyone may play, so the client works before it is set up.
//!
//! A background thread reads the list at start and every minute; the last
//! list read is kept on disk, so a week without the network still lets a
//! listed account play.

use super::cosmetics_sync::{DEFAULT_SERVER, key};
use serde_json::Value;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const READ_EVERY: Duration = Duration::from_secs(60);
const RETRY_EVERY: Duration = Duration::from_secs(5);
/// How long the list on disk stands in for one the network can't give.
const CACHE_FOR_MS: i64 = 7 * 24 * 3600 * 1000;
const CACHE_FILE: &str = "whitelist-cache.json";

/// What the database says.
#[derive(Debug, Clone, PartialEq)]
pub enum List {
    /// No list there: everyone plays.
    Open,
    /// These names (keys) only.
    Names(HashSet<String>),
}

impl List {
    /// The list from the database's JSON.
    pub fn from_json(v: &Value) -> List {
        match v {
            Value::Null => List::Open,
            Value::Object(m) => List::Names(
                m.iter()
                    .filter(|(_, v)| !matches!(v, Value::Bool(false) | Value::Null))
                    .map(|(k, _)| key(k))
                    .collect(),
            ),
            Value::Array(a) => List::Names(a.iter().filter_map(|v| v.as_str()).map(key).collect()),
            Value::String(s) => List::Names(
                s.split([',', '\n', ' '])
                    .filter(|s| !s.is_empty())
                    .map(key)
                    .collect(),
            ),
            _ => List::Names(HashSet::new()),
        }
    }

    pub fn allows(&self, name: &str) -> bool {
        match self {
            List::Open => true,
            List::Names(n) => n.contains(&key(name)),
        }
    }
}

/// Whether an account may play now.
#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    Allowed,
    /// Not on the list.
    Denied,
    /// The list was not read yet.
    Checking,
    /// The list can't be read, and none is kept on disk.
    Unverified(String),
}

#[derive(Default)]
struct State {
    list: Option<List>,
    /// The list came from the disk (the network failed).
    from_cache: bool,
    error: Option<String>,
}

/// The whitelist the game asks; the thread behind it reads the list.
pub struct Whitelist {
    state: Arc<Mutex<State>>,
}

impl Whitelist {
    /// Start reading the list (the server as the cosmetics', from
    /// `cosmetics-server.txt` in `dir` or the default).
    pub fn start(dir: &Path) -> Whitelist {
        let base = std::fs::read_to_string(dir.join("cosmetics-server.txt"))
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|_| DEFAULT_SERVER.to_string());
        let base = base.trim_end_matches('/').to_string();
        let state = Arc::new(Mutex::new(State::default()));
        if base.starts_with("https://") || base.starts_with("http://") {
            let s = state.clone();
            let cache = dir.join(CACHE_FILE);
            let _ = std::thread::Builder::new()
                .name("whitelist".into())
                .spawn(move || run(&base, &cache, &s));
        } else if let Ok(mut s) = state.lock() {
            // No server: nothing to check against.
            s.list = Some(List::Open);
        }
        Whitelist { state }
    }

    /// Everyone plays (tests).
    pub fn open() -> Whitelist {
        let state = State {
            list: Some(List::Open),
            ..Default::default()
        };
        Whitelist {
            state: Arc::new(Mutex::new(state)),
        }
    }

    pub fn verdict(&self, name: &str) -> Verdict {
        let Ok(s) = self.state.lock() else {
            return Verdict::Checking;
        };
        match (&s.list, &s.error) {
            (Some(l), _) if l.allows(name) => Verdict::Allowed,
            (Some(_), _) => Verdict::Denied,
            (None, Some(e)) => Verdict::Unverified(e.clone()),
            (None, None) => Verdict::Checking,
        }
    }

    /// The message shown to an account that may not play, `None` when it
    /// may.
    pub fn refusal(&self, name: &str) -> Option<String> {
        match self.verdict(name) {
            Verdict::Allowed => None,
            Verdict::Denied => Some(format!(
                "A conta §e{name}§r não está na whitelist deste CheatBreaker.\n\nPeça ao dono do client para liberar o seu nome."
            )),
            Verdict::Checking => {
                Some("Verificando a whitelist...\n\nTente de novo em alguns segundos.".into())
            }
            Verdict::Unverified(e) => Some(format!(
                "Não foi possível verificar a whitelist ({e}).\n\nConfira a sua internet e tente de novo."
            )),
        }
    }
}

fn wall_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// The list kept on disk, while it is recent enough.
fn read_cache(path: &PathBuf, now: i64) -> Option<List> {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    let t = v["t"].as_i64()?;
    (now - t < CACHE_FOR_MS && t <= now).then(|| List::from_json(&v["list"]))
}

fn write_cache(path: &PathBuf, list: &Value, now: i64) {
    let v = serde_json::json!({ "t": now, "list": list });
    let _ = std::fs::write(path, v.to_string());
}

fn run(base: &str, cache: &PathBuf, state: &Arc<Mutex<State>>) {
    let client = crate::http::Client::new();
    loop {
        let result = match &client {
            Ok(c) => match c.get(&format!("{base}/cb/whitelist.json"), &[]) {
                Ok(r) if r.is_success() => Ok(r.json()),
                // The database's rules don't let the list be read yet: the
                // whitelist isn't set up, and everyone plays.
                Ok(r) if r.status == 401 => Ok(Value::Null),
                Ok(r) => Err(format!("status {}", r.status)),
                Err(e) => Err(e.to_string()),
            },
            Err(e) => Err(e.to_string()),
        };
        let ok = result.is_ok();
        match result {
            Ok(v) => {
                write_cache(cache, &v, wall_ms());
                if let Ok(mut s) = state.lock() {
                    s.list = Some(List::from_json(&v));
                    s.from_cache = false;
                    s.error = None;
                }
            }
            Err(e) => {
                tracing::warn!("whitelist: reading failed: {e}");
                let cached = read_cache(cache, wall_ms());
                if let Ok(mut s) = state.lock() {
                    // A list read earlier this run stays; else the disk's.
                    if s.list.is_none() || s.from_cache {
                        s.from_cache = cached.is_some();
                        s.list = cached;
                    }
                    s.error = Some(e);
                }
            }
        }
        std::thread::sleep(if ok { READ_EVERY } else { RETRY_EVERY });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn lists_from_the_database() {
        assert_eq!(List::from_json(&Value::Null), List::Open);
        let l = List::from_json(&json!({"Cinnox21": true, "alex": true, "bob": false}));
        assert!(l.allows("cinnox21") && l.allows("ALEX"));
        assert!(!l.allows("bob") && !l.allows("steve"));
        let l = List::from_json(&json!(["Steve", "Notch"]));
        assert!(l.allows("steve") && !l.allows("alex"));
        assert!(List::from_json(&json!("a, b")).allows("b"));
    }

    #[test]
    fn verdicts() {
        let w = Whitelist::open();
        assert_eq!(w.verdict("x"), Verdict::Allowed);
        assert_eq!(w.refusal("x"), None);
        let w = Whitelist {
            state: Arc::new(Mutex::new(State::default())),
        };
        assert_eq!(w.verdict("x"), Verdict::Checking);
        w.state.lock().unwrap().list = Some(List::from_json(&json!({"a": true})));
        assert_eq!(w.verdict("A"), Verdict::Allowed);
        assert_eq!(w.verdict("b"), Verdict::Denied);
        assert!(w.refusal("b").unwrap().contains("whitelist"));
    }

    #[test]
    fn the_cache_lasts_a_week() {
        let dir = std::env::temp_dir().join("cb-whitelist-cache");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(CACHE_FILE);
        write_cache(&p, &json!({"a": true}), 1000);
        assert!(read_cache(&p, 2000).unwrap().allows("a"));
        assert_eq!(read_cache(&p, 1000 + CACHE_FOR_MS + 1), None);
    }
}
