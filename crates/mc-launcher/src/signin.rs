//! Signing in on a thread, with the client's own Microsoft sign-in: the
//! device code, then Xbox Live, XSTS, the Minecraft services and the
//! profile (which fails for an account that does not own the game), and
//! the player's face for the account card.

use mc_client::accounts::Account;
use mc_client::auth::{self, AuthError, DeviceCode, Poll, Step};
use mc_client::http::Client;
use serde_json::Value;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// What the sign-in thread reports.
#[derive(Debug)]
pub enum Update {
    /// The code to enter, and where.
    Code(DeviceCode),
    Step(Step),
    Done(Box<Account>),
    Failed(AuthError),
    /// The code ran out before the player used it.
    Expired,
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// Start signing in; `send` gets every [`Update`], from the thread. Setting
/// `cancel` stops it quietly.
pub fn start(send: impl Fn(Update) + Send + 'static, cancel: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        let http = match Client::new() {
            Ok(c) => c,
            Err(e) => {
                return send(Update::Failed(AuthError::Network {
                    service: "Windows",
                    reason: e.to_string(),
                }));
            }
        };
        let code = match auth::request_device_code(&http, now_ms()) {
            Ok(c) => c,
            Err(e) => return send(Update::Failed(e)),
        };
        send(Update::Code(code.clone()));
        let mut interval = code.interval.max(1);
        loop {
            for _ in 0..interval * 10 {
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            if now_ms() > code.expires_at {
                return send(Update::Expired);
            }
            match auth::poll_device_code(&http, &code) {
                Ok(Poll::Pending) => {}
                Ok(Poll::SlowDown) => interval += 5,
                Ok(Poll::Done(msa)) => {
                    if cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    let signed = auth::sign_in(&http, msa, now_ms(), |s| send(Update::Step(s)));
                    return send(match signed {
                        Ok(s) => Update::Done(Box::new(Account::from_sign_in(&s))),
                        Err(e) => Update::Failed(e),
                    });
                }
                Err(e) => return send(Update::Failed(e)),
            }
        }
    });
}

/// The face on an account's skin: the 8 × 8 head with the hat layer over
/// it, from the session server's profile.
pub fn fetch_face(uuid: &str) -> Option<image::RgbaImage> {
    let http = Client::new().ok()?;
    let url = format!("https://sessionserver.mojang.com/session/minecraft/profile/{uuid}");
    let r = http.get(&url, &[]).ok()?;
    if !r.is_success() {
        return None;
    }
    let profile = r.json();
    let value = profile["properties"]
        .as_array()?
        .iter()
        .find(|p| p["name"] == "textures")?["value"]
        .as_str()?
        .to_string();
    let textures: Value = serde_json::from_slice(&mc_client::skins::decode_base64(&value)).ok()?;
    let skin_url = textures["textures"]["SKIN"]["url"].as_str()?;
    let (status, png) = http.get_bytes(skin_url).ok()?;
    if status != 200 {
        return None;
    }
    face_of(&image::load_from_memory(&png).ok()?.to_rgba8())
}

/// The face of a 64 × 32 or 64 × 64 skin.
pub fn face_of(skin: &image::RgbaImage) -> Option<image::RgbaImage> {
    if skin.width() < 64 || skin.height() < 32 {
        return None;
    }
    let mut face = image::imageops::crop_imm(skin, 8, 8, 8, 8).to_image();
    let hat = image::imageops::crop_imm(skin, 40, 8, 8, 8).to_image();
    image::imageops::overlay(&mut face, &hat, 0, 0);
    Some(face)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_face_is_the_head_with_the_hat_over_it() {
        let mut skin = image::RgbaImage::new(64, 32);
        skin.put_pixel(8, 8, image::Rgba([10, 20, 30, 255]));
        skin.put_pixel(9, 8, image::Rgba([10, 20, 30, 255]));
        skin.put_pixel(41, 8, image::Rgba([200, 0, 0, 255])); // the hat over (1, 0)
        let face = face_of(&skin).unwrap();
        assert_eq!(face.dimensions(), (8, 8));
        assert_eq!(face.get_pixel(0, 0).0, [10, 20, 30, 255]);
        assert_eq!(face.get_pixel(1, 0).0, [200, 0, 0, 255]);
        assert!(face_of(&image::RgbaImage::new(16, 16)).is_none());
    }
}
