//! CheatBreaker's cosmetics (capes, dragon wings) and emotes, unlocked
//! locally.
//!
//! The Java client was granted cosmetics by CheatBreaker's WebSocket
//! (`WSPacketCosmetics`), which no longer exists, and its cosmetic and
//! emote classes are not part of the reference this port follows. This is
//! the port's own version: every cape and pair of wings CheatBreaker's
//! resources carry can be worn, and the nine emotes played, by the player
//! on this client. Nobody else sees them (there is no server to tell).
//!
//! What is worn is kept in `cosmetics.json` next to CheatBreaker's other
//! config files.

use mc_render::ModelBiped;
use serde_json::json;
use std::f32::consts::PI;
use std::path::{Path, PathBuf};

/// The capes CheatBreaker's resources carry, under
/// `assets/minecraft/client/capes/` without `.png`.
pub const CAPES: &[&str] = &[
    "cb",
    "cb2",
    "cb_gold",
    "cb_test",
    "classic/cb_black",
    "classic/cb_white",
    "dark/blue",
    "dark/green",
    "dark/orange",
    "dark/pink",
    "dark/purple",
    "dark/red",
    "dark/teal",
    "dark/yellow",
    "dark_gradient/blue",
    "dark_gradient/green",
    "dark_gradient/light_blue",
    "dark_gradient/orange",
    "dark_gradient/pink",
    "dark_gradient/purple",
    "dark_gradient/red",
    "dark_gradient/yellow",
    "items/gapple",
    "items/golden_carrot",
    "items/potion",
    "items/steak",
    "items/sword",
    "media/tiktok",
    "media/twitch",
    "media/twitch_purple",
    "media/youtube",
    "media/youtube_black",
    "media/youtube_red",
    "trailer/black",
    "trailer/white",
    "custom/ass",
    "custom/dack",
    "custom/qiir",
    "custom/roses",
    "custom/turbine",
    "custom/waterfall",
];

/// The wings, under `assets/minecraft/client/wings/` without `.png`
/// (textures laid out like the ender dragon's).
pub const WINGS: &[&str] = &[
    "black",
    "blue",
    "dark_blue",
    "green",
    "purple",
    "red",
    "turquoise",
    "yellow",
];

/// A cape's texture.
pub fn cape_texture(name: &str) -> String {
    format!("minecraft/client/capes/{name}.png")
}

/// A pair of wings' texture.
pub fn wings_texture(name: &str) -> String {
    format!("minecraft/client/wings/{name}.png")
}

/// The flat picture of a pair of wings the menu shows.
pub fn wings_preview(name: &str) -> String {
    let file = match name {
        "dark_blue" => "darkblue",
        n => n,
    };
    format!("minecraft/client/preview/wings/{file}.png")
}

/// A name for the menu: "dark_gradient/light_blue" → "Dark Gradient Light
/// Blue".
pub fn display_name(name: &str) -> String {
    let special = match name {
        "cb" => Some("CheatBreaker"),
        "cb2" => Some("CheatBreaker 2"),
        "cb_gold" => Some("CheatBreaker Gold"),
        "cb_test" => Some("CheatBreaker Test"),
        _ => None,
    };
    if let Some(s) = special {
        return s.to_string();
    }
    name.split(['/', '_'])
        .filter(|w| !w.is_empty())
        .map(|w| match w {
            "cb" => "CB".to_string(),
            "tiktok" => "TikTok".to_string(),
            "youtube" => "YouTube".to_string(),
            w => {
                let mut c = w.chars();
                c.next()
                    .map(|f| f.to_uppercase().chain(c).collect())
                    .unwrap_or_default()
            }
        })
        .collect::<Vec<String>>()
        .join(" ")
}

/// The emotes, in the order of their ids (`EmoteManager`'s registry).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Emote {
    Wave,
    HandsUp,
    Floss,
    Dab,
    TPose,
    Shrug,
    Facepalm,
    NarutoRun,
    SuperFacepalm,
}

impl Emote {
    pub const ALL: [Emote; 9] = [
        Emote::Wave,
        Emote::HandsUp,
        Emote::Floss,
        Emote::Dab,
        Emote::TPose,
        Emote::Shrug,
        Emote::Facepalm,
        Emote::NarutoRun,
        Emote::SuperFacepalm,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Emote::Wave => "Wave",
            Emote::HandsUp => "Hands Up",
            Emote::Floss => "Floss",
            Emote::Dab => "Dab",
            Emote::TPose => "T-Pose",
            Emote::Shrug => "Shrug",
            Emote::Facepalm => "Facepalm",
            Emote::NarutoRun => "Naruto Run",
            Emote::SuperFacepalm => "Super Facepalm",
        }
    }

    /// Its icon in the emote wheel.
    pub fn icon(self) -> &'static str {
        match self {
            Emote::Wave => "minecraft/client/emote/wave.png",
            Emote::HandsUp => "minecraft/client/emote/handsup.png",
            Emote::Floss => "minecraft/client/emote/floss.png",
            Emote::Dab => "minecraft/client/emote/dab.png",
            Emote::TPose => "minecraft/client/emote/tpose.png",
            Emote::Shrug => "minecraft/client/emote/shrug.png",
            Emote::Facepalm => "minecraft/client/emote/facepalm.png",
            Emote::NarutoRun => "minecraft/client/emote/narutorun.png",
            Emote::SuperFacepalm => "minecraft/client/emote/superfacepalm.png",
        }
    }

    /// How long it plays, in milliseconds.
    pub fn duration_ms(self) -> i64 {
        match self {
            Emote::Dab | Emote::Shrug => 2_500,
            Emote::Floss | Emote::NarutoRun => 5_000,
            _ => 3_500,
        }
    }

    /// The arms, legs and head `secs` into the emote, as
    /// `[head x, head y, head z, right arm x, y, z, left arm x, y, z,
    /// right leg x, y, z, left leg x, y, z]` in radians.
    fn target(self, secs: f32) -> [f32; 15] {
        let s = |f: f32| (secs * f).sin();
        let mut a = [0.0f32; 15];
        match self {
            Emote::Wave => {
                a[5] = 2.55 + 0.35 * s(11.0);
                a[3] = -0.15;
            }
            Emote::HandsUp => {
                // Straight up and a little apart (raised, a positive z
                // would cross them over the head).
                a[3] = -2.9;
                a[5] = -0.3 - 0.1 * s(7.0);
                a[6] = -2.9;
                a[8] = 0.3 + 0.1 * s(7.0);
                a[0] = -0.25;
            }
            Emote::Floss => {
                // Arms swing side to side together, one in front of the
                // body and one behind, swapping each beat; the hips go
                // the other way.
                let beat = s(PI * 3.0);
                let side = s(PI * 1.5);
                a[5] = 0.55 * beat;
                a[8] = 0.55 * beat;
                a[3] = 0.45 * side;
                a[6] = -0.45 * side;
                // The legs lean against the hips' sway (set in `apply`)
                // so the feet stay planted, and step a little.
                a[11] = 0.22 * beat;
                a[14] = 0.22 * beat;
                a[9] = 0.12 * side;
                a[12] = -0.12 * side;
                a[2] = 0.08 * beat;
            }
            Emote::Dab => {
                // As the wheel's icon: the right arm folded across the chest
                // at shoulder height, the left one out and up, the head
                // dropped towards the folded arm.
                a[0] = 0.5;
                a[1] = 0.35;
                a[2] = 0.3;
                a[3] = -1.6;
                a[4] = -1.25;
                a[8] = -2.05;
            }
            Emote::TPose => {
                a[5] = PI / 2.0;
                a[8] = -PI / 2.0;
            }
            Emote::Shrug => {
                let up = 0.1 * s(6.0).abs();
                a[3] = -0.55;
                a[5] = 0.65 + up;
                a[6] = -0.55;
                a[8] = -0.65 - up;
                a[2] = 0.18;
            }
            Emote::Facepalm => {
                // The right hand on the face (inwards is a negative y for
                // the right arm), the head bowed into it.
                a[0] = 0.4 + 0.05 * s(4.0);
                a[3] = -1.85;
                a[4] = -0.75;
            }
            Emote::NarutoRun => {
                // Arms straight out behind, legs running; the body leans
                // forward in `apply`.
                let run = (secs * 14.0).cos();
                a[0] = -0.15;
                a[3] = 1.55;
                a[6] = 1.55;
                a[5] = 0.12;
                a[8] = -0.12;
                a[9] = run * 1.0;
                a[12] = -run * 1.0;
            }
            Emote::SuperFacepalm => {
                a[0] = 0.45 + 0.05 * s(4.0);
                a[3] = -1.85;
                a[4] = -0.6;
                a[6] = -1.85;
                a[7] = 0.6;
            }
        }
        a
    }

    /// Pose `m` (already posed by `setRotationAngles`) `ms` into the emote:
    /// the emote's angles eased in over its first 200 ms and out over its
    /// last.
    pub fn apply(self, m: &mut ModelBiped, ms: i64) {
        let d = self.duration_ms();
        if !(0..d).contains(&ms) {
            return;
        }
        let k = (ms.min(d - ms) as f32 / 200.0).min(1.0);
        let k = k * k * (3.0 - 2.0 * k);
        let a = self.target(ms as f32 / 1000.0);
        let parts = [
            &mut m.head,
            &mut m.right_arm,
            &mut m.left_arm,
            &mut m.right_leg,
            &mut m.left_leg,
        ];
        for (i, part) in parts.into_iter().enumerate() {
            for axis in 0..3 {
                let from = part.rotate_angle[axis];
                part.rotate_angle[axis] = from + (a[i * 3 + axis] - from) * k;
            }
        }
        if self == Emote::NarutoRun {
            // Leaning forward the way sneaking bends the model, further.
            let ease = |v: &mut f32, to: f32| *v += (to - *v) * k;
            ease(&mut m.body.rotate_angle[0], 0.6);
            for leg in [&mut m.right_leg, &mut m.left_leg] {
                ease(&mut leg.rotation_point[1], 9.0);
                ease(&mut leg.rotation_point[2], 5.0);
            }
            ease(&mut m.head.rotation_point[1], 1.0);
            m.headwear.rotation_point = m.head.rotation_point;
        }
        if self == Emote::Floss {
            // The hips sway against the arms: the body swings about the
            // neck, carrying the hips (and the shoulders) sideways, while
            // the legs lean the other way (in `target`) so the feet stay.
            let sway = -0.22 * (ms as f32 / 1000.0 * PI * 3.0).sin() * k;
            m.body.rotate_angle[2] = sway;
            let (sin, cos) = sway.sin_cos();
            let at = |x: f32, y: f32| (x * cos - y * sin, x * sin + y * cos);
            for (leg, x) in [(&mut m.right_leg, -1.9f32), (&mut m.left_leg, 1.9)] {
                let (px, py) = at(x, 12.0);
                leg.rotation_point[0] = px;
                leg.rotation_point[1] = py;
            }
            for (arm, x) in [(&mut m.right_arm, -5.0f32), (&mut m.left_arm, 5.0)] {
                let (px, py) = at(x, 2.0);
                arm.rotation_point[0] = px;
                arm.rotation_point[1] = py;
            }
        }
        m.headwear.rotate_angle = m.head.rotate_angle;
    }
}

/// An emote being played.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Playing {
    pub emote: Emote,
    /// When it started (`System.currentTimeMillis`).
    pub started_ms: i64,
    /// The view it was started from, to go back to; [`Playing::NO_VIEW`]
    /// until the game has switched to the front view for it.
    pub prev_view: u8,
}

impl Playing {
    pub const NO_VIEW: u8 = u8::MAX;

    pub fn over(&self, now_ms: i64) -> bool {
        now_ms - self.started_ms >= self.emote.duration_ms()
    }
}

/// What the player draws itself with: the cape and wings worn and the
/// emote playing.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Worn {
    pub cape: Option<String>,
    pub wings: Option<String>,
    pub emote: Option<Playing>,
}

/// The player's cosmetics and where they are saved.
#[derive(Debug, Clone, Default)]
pub struct Cosmetics {
    pub worn: Worn,
    file: Option<PathBuf>,
}

impl Cosmetics {
    /// `cosmetics.json` in `dir`; nothing worn when missing or unreadable,
    /// and a name the resources do not carry is dropped.
    pub fn load(dir: &Path) -> Self {
        let file = dir.join("cosmetics.json");
        let v: serde_json::Value = std::fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let pick = |key: &str, list: &[&str]| {
            v[key]
                .as_str()
                .filter(|n| list.contains(n))
                .map(str::to_string)
        };
        Cosmetics {
            worn: Worn {
                cape: pick("cape", CAPES),
                wings: pick("wings", WINGS),
                emote: None,
            },
            file: Some(file),
        }
    }

    fn save(&self) {
        let Some(file) = &self.file else {
            return;
        };
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let v = json!({ "cape": self.worn.cape, "wings": self.worn.wings });
        let _ = std::fs::write(file, serde_json::to_vec_pretty(&v).unwrap_or_default());
    }

    /// Wear `cape` (none takes it off).
    pub fn set_cape(&mut self, cape: Option<&str>) {
        self.worn.cape = cape.filter(|c| CAPES.contains(c)).map(str::to_string);
        self.save();
    }

    pub fn set_wings(&mut self, wings: Option<&str>) {
        self.worn.wings = wings.filter(|w| WINGS.contains(w)).map(str::to_string);
        self.save();
    }

    /// Start `emote` at `now_ms` (another one playing is replaced; the view
    /// to go back to stays the first one's).
    pub fn play(&mut self, emote: Emote, now_ms: i64) {
        let prev_view = self.worn.emote.map_or(Playing::NO_VIEW, |p| p.prev_view);
        self.worn.emote = Some(Playing {
            emote,
            started_ms: now_ms,
            prev_view,
        });
    }

    /// Stop the emote (over, or cancelled by a click): the view it started
    /// from, if the game had switched away from it.
    pub fn stop(&mut self) -> Option<u8> {
        self.worn
            .emote
            .take()
            .map(|p| p.prev_view)
            .filter(|&v| v != Playing::NO_VIEW)
    }

    /// The game's part, once a tick: a new emote switches the view `view`
    /// to the front one (2) so the player sees it, and one that is over
    /// puts the view back.
    pub fn tick(&mut self, now_ms: i64, view: &mut u8) {
        let Some(p) = &mut self.worn.emote else {
            return;
        };
        if p.prev_view == Playing::NO_VIEW {
            p.prev_view = *view;
            *view = 2;
        }
        if p.over(now_ms)
            && let Some(v) = self.stop()
        {
            *view = v;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_read_well() {
        assert_eq!(
            display_name("dark_gradient/light_blue"),
            "Dark Gradient Light Blue"
        );
        assert_eq!(display_name("media/youtube_red"), "Media YouTube Red");
        assert_eq!(display_name("classic/cb_black"), "Classic CB Black");
        assert_eq!(display_name("cb_gold"), "CheatBreaker Gold");
    }

    #[test]
    fn what_is_worn_is_saved() {
        let dir = std::env::temp_dir().join(format!("cb-cosmetics-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut c = Cosmetics::load(&dir);
        assert_eq!(c.worn, Worn::default());
        c.set_cape(Some("dark/red"));
        c.set_wings(Some("blue"));
        let back = Cosmetics::load(&dir);
        assert_eq!(back.worn.cape.as_deref(), Some("dark/red"));
        assert_eq!(back.worn.wings.as_deref(), Some("blue"));
        c.set_cape(None);
        c.set_wings(Some("not-a-wing"));
        let back = Cosmetics::load(&dir);
        assert_eq!((back.worn.cape, back.worn.wings), (None, None));
        std::fs::write(dir.join("cosmetics.json"), r#"{"cape":"../../x"}"#).unwrap();
        assert_eq!(Cosmetics::load(&dir).worn.cape, None, "only known capes");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_emote_eases_in_and_ends() {
        let mut m = ModelBiped::new(0.0);
        Emote::TPose.apply(&mut m, 0);
        assert_eq!(m.right_arm.rotate_angle[2], 0.0, "starts from the pose");
        Emote::TPose.apply(&mut m, 1000);
        assert!((m.right_arm.rotate_angle[2] - PI / 2.0).abs() < 1e-5);
        assert!((m.left_arm.rotate_angle[2] + PI / 2.0).abs() < 1e-5);
        let mut m = ModelBiped::new(0.0);
        Emote::TPose.apply(&mut m, Emote::TPose.duration_ms());
        assert_eq!(m.right_arm.rotate_angle[2], 0.0, "over");
        let mut c = Cosmetics::default();
        let mut view = 0;
        c.play(Emote::Dab, 100);
        c.tick(150, &mut view);
        assert_eq!(view, 2, "seen from the front");
        c.play(Emote::Wave, 200);
        c.tick(250, &mut view);
        assert_eq!(
            c.worn.emote.map(|p| p.prev_view),
            Some(0),
            "first view kept"
        );
        c.tick(200 + Emote::Wave.duration_ms(), &mut view);
        assert_eq!((view, c.worn.emote), (0, None), "over: the view is back");
        c.play(Emote::Dab, 0);
        assert_eq!(c.stop(), None, "stopped before the game switched");
    }

    #[test]
    fn every_emote_and_wing_has_its_picture() {
        for e in Emote::ALL {
            assert!(e.icon().ends_with(".png") && !e.name().is_empty());
        }
        assert_eq!(
            wings_preview("dark_blue"),
            "minecraft/client/preview/wings/darkblue.png"
        );
        assert_eq!(
            cape_texture("dark/red"),
            "minecraft/client/capes/dark/red.png"
        );
    }
}
