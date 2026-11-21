//! The faces of the saved accounts, for the title screen's account list.
//!
//! Each account's skin is looked up once a run, off the game thread: the
//! session service's profile gives the skin's address, the skin gives its
//! face (the head's front with the hat over it). The faces are kept in
//! `<gameDir>/cheatbreaker-heads/<uuid>.png`, so they show at once on the
//! next start while the fresh ones download.

use image::RgbaImage;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// The session service's profiles, by UUID without dashes.
const PROFILE_URL: &str = "https://sessionserver.mojang.com/session/minecraft/profile/";

enum State {
    /// Downloading.
    Pending,
    /// A face to upload.
    Ready(RgbaImage),
    /// Uploaded (or never to be found).
    Done,
}

fn states() -> &'static Mutex<HashMap<String, State>> {
    static STATES: OnceLock<Mutex<HashMap<String, State>>> = OnceLock::new();
    STATES.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The profiles the session service gave, by UUID: the game reads its own
/// player's from here instead of asking again within the minute.
fn profiles() -> &'static Mutex<HashMap<String, (std::time::Instant, Vec<u8>)>> {
    static PROFILES: OnceLock<Mutex<HashMap<String, (std::time::Instant, Vec<u8>)>>> =
        OnceLock::new();
    PROFILES.get_or_init(|| Mutex::new(HashMap::new()))
}

/// How long a looked-up profile is used again (the skin may change).
const PROFILE_KEPT: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// The session service's answer for `uuid` (without dashes), when it was
/// given in the last minutes.
pub fn known_profile(uuid: &str) -> Option<Vec<u8>> {
    let p = profiles().lock().unwrap_or_else(|e| e.into_inner());
    p.get(uuid)
        .filter(|(at, _)| at.elapsed() < PROFILE_KEPT)
        .map(|(_, body)| body.clone())
}

/// Keep the session service's answer for `uuid`.
pub(crate) fn remember_profile(uuid: &str, body: Vec<u8>) {
    profiles()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(uuid.to_string(), (std::time::Instant::now(), body));
}

fn cache_file(game_dir: &Path, uuid: &str) -> PathBuf {
    game_dir
        .join("cheatbreaker-heads")
        .join(format!("{uuid}.png"))
}

/// The face of a skin: the head's front (8, 8) with the hat (40, 8) over
/// it, unless the hat layer is one solid colour, as old skins left it.
pub fn face_of(skin: &RgbaImage) -> Option<RgbaImage> {
    if skin.width() < 64 || skin.height() < 32 {
        return None;
    }
    let mut face = image::imageops::crop_imm(skin, 8, 8, 8, 8).to_image();
    let hat = image::imageops::crop_imm(skin, 40, 8, 8, 8).to_image();
    let first = *hat.get_pixel(0, 0);
    let solid = hat.pixels().all(|p| p[3] == 255 && *p == first);
    if !solid {
        image::imageops::overlay(&mut face, &hat, 0, 0);
    }
    for p in face.pixels_mut() {
        p[3] = 255;
    }
    Some(face)
}

/// The skin's address in a profile from the session service.
fn skin_url(profile: &[u8]) -> Option<String> {
    let v: serde_json::Value = serde_json::from_slice(profile).ok()?;
    let value = v
        .get("properties")?
        .as_array()?
        .iter()
        .find(|p| p.get("name").and_then(|n| n.as_str()) == Some("textures"))?
        .get("value")?
        .as_str()?;
    let textures: serde_json::Value =
        serde_json::from_slice(&crate::skins::decode_base64(value)).ok()?;
    Some(
        textures
            .pointer("/textures/SKIN/url")?
            .as_str()?
            .to_string(),
    )
}

/// How often to ask again when the session service says "too many
/// requests" (it allows one look at a profile about every half minute), and
/// how long to wait each time.
const RETRIES: u32 = 4;
const RETRY_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

fn download(uuid: &str) -> Option<RgbaImage> {
    let http = crate::http::Client::new().ok()?;
    let url = format!("{PROFILE_URL}{uuid}");
    let mut tries = 0;
    let profile = loop {
        let (status, body) = http.get_bytes(&url).ok()?;
        match status {
            200 => break body,
            429 if tries < RETRIES => {
                tries += 1;
                std::thread::sleep(RETRY_WAIT);
            }
            _ => return None,
        }
    };
    remember_profile(uuid, profile.clone());
    let (status, png) = http.get_bytes(&skin_url(&profile)?).ok()?;
    if status != 200 {
        return None;
    }
    face_of(&image::load_from_memory(&png).ok()?.to_rgba8())
}

/// Start finding the face of `uuid` (once a run); the saved one, if any, is
/// ready at once.
pub fn request(game_dir: &Path, uuid: &str) {
    let mut s = states().lock().unwrap_or_else(|e| e.into_inner());
    if s.contains_key(uuid) {
        return;
    }
    let file = cache_file(game_dir, uuid);
    match image::open(&file) {
        Ok(img) => s.insert(uuid.to_string(), State::Ready(img.to_rgba8())),
        Err(_) => s.insert(uuid.to_string(), State::Pending),
    };
    drop(s);
    let key = uuid.to_string();
    let uuid = uuid.to_string();
    let spawned = std::thread::Builder::new()
        .name("account-head".into())
        .spawn(move || {
            let face = download(&uuid);
            if let Some(f) = &face {
                if let Some(dir) = file.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let _ = f.save(&file);
            }
            let mut s = states().lock().unwrap_or_else(|e| e.into_inner());
            match face {
                Some(f) => s.insert(uuid, State::Ready(f)),
                // Keep the saved face, if it was shown.
                None if matches!(s.get(&uuid), Some(State::Pending)) => s.insert(uuid, State::Done),
                None => None,
            };
        });
    if spawned.is_err() {
        let mut s = states().lock().unwrap_or_else(|e| e.into_inner());
        if matches!(s.get(&key), Some(State::Pending)) {
            s.insert(key, State::Done);
        }
    }
}

/// The faces found since the last call, to upload.
pub fn take_ready() -> Vec<(String, RgbaImage)> {
    let mut s = states().lock().unwrap_or_else(|e| e.into_inner());
    let ready: Vec<String> = s
        .iter()
        .filter(|(_, st)| matches!(st, State::Ready(_)))
        .map(|(k, _)| k.clone())
        .collect();
    ready
        .into_iter()
        .filter_map(|k| match s.insert(k.clone(), State::Done) {
            Some(State::Ready(img)) => Some((k, img)),
            _ => None,
        })
        .collect()
}

/// Where the texture of `uuid`'s face is kept.
pub fn location(uuid: &str) -> String {
    format!("cheatbreaker/heads/{uuid}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_face_is_the_head_with_the_hat_over_it() {
        let mut skin = RgbaImage::new(64, 64);
        skin.put_pixel(8, 8, image::Rgba([10, 20, 30, 255]));
        skin.put_pixel(9, 8, image::Rgba([10, 20, 30, 255]));
        skin.put_pixel(41, 8, image::Rgba([200, 0, 0, 255]));
        let face = face_of(&skin).unwrap();
        assert_eq!(face.dimensions(), (8, 8));
        assert_eq!(face.get_pixel(0, 0).0, [10, 20, 30, 255]);
        assert_eq!(face.get_pixel(1, 0).0, [200, 0, 0, 255]);
        assert!(face_of(&RgbaImage::new(16, 16)).is_none());
    }

    #[test]
    fn a_solid_hat_layer_is_left_off() {
        let mut skin = RgbaImage::from_pixel(64, 32, image::Rgba([0, 0, 0, 255]));
        skin.put_pixel(8, 8, image::Rgba([10, 20, 30, 255]));
        let face = face_of(&skin).unwrap();
        assert_eq!(face.get_pixel(0, 0).0, [10, 20, 30, 255]);
    }

    #[test]
    fn the_skin_address_comes_from_the_textures_property() {
        // {"textures":{"SKIN":{"url":"http://textures.minecraft.net/texture/ab"}}}
        let payload = "eyJ0ZXh0dXJlcyI6eyJTS0lOIjp7InVybCI6Imh0dHA6Ly90ZXh0dXJlcy5taW5lY3JhZnQubmV0L3RleHR1cmUvYWIifX19";
        let profile = format!(
            r#"{{"id":"x","name":"y","properties":[{{"name":"textures","value":"{payload}"}}]}}"#
        );
        assert_eq!(
            skin_url(profile.as_bytes()).as_deref(),
            Some("http://textures.minecraft.net/texture/ab")
        );
        assert_eq!(skin_url(br#"{"id":"x","properties":[]}"#), None);
    }
}
