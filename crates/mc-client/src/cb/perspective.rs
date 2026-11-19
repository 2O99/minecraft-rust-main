//! `module.impl.normal.perspective`: `ModulePerspective` ("Perspective"),
//! the settings of CheatBreaker's perspective system, and the two looks it
//! drives, `ModuleDragToLook` and `ModuleSnapLook` (not modules of their
//! own: `ModuleManager` keeps one of each).
//!
//! - Drag to Look (key "Drag to look", Left Alt by default): while it is
//!   held (or until it is pressed again, with "Toggle Drag to Look") the
//!   view switches to "Look View" and the mouse turns the camera instead of
//!   the player, who keeps walking and aiming where they faced
//!   (`EntityRenderer.freelookOrientCamera`, the mouse handling of
//!   `updateCameraAndRender`).
//! - Back look and Front look (unbound by default): the view behind or in
//!   front of the player while held (or toggled), F5's views without
//!   cycling it.
//! - The view bobbing of the screen and the hand apart, their intensity and
//!   "Bob Only While Sprinting"; how far damage rolls the camera; whether
//!   speed widens the view ("Static Swiftness") and how far a drawn bow
//!   narrows it ("Aiming Multiplier").
//!
//! The mod is on by default, and its defaults are vanilla's.

use super::module::Module;
use super::setting::{CondCtx, Level, Setting};
use std::cell::Cell;

const TOGGLE_BACK_CAMERA: &str = "Toggle Back Camera";
const TOGGLE_FRONT_CAMERA: &str = "Toggle Front Camera";
const LOOK_VIEW: &str = "Look View";
const TOGGLE_DRAG_TO_LOOK: &str = "Toggle Drag to Look";
const PITCH_LOCK: &str = "Pitch Lock";
const INVERT_PITCH: &str = "Invert Pitch (Up and Down)";
const INVERT_YAW: &str = "Invert Yaw (Left and Right)";
const BOB_SCREEN: &str = "Bob Screen";
const BOB_HAND: &str = "Bob Hand";
const BOB_WHILE_SPRINTING: &str = "Bob Only While Sprinting";
const SCREEN_BOBBING_INTENSITY: &str = "Screen Bobbing Intensity";
const HAND_BOBBING_INTENSITY: &str = "Hand Bobbing Intensity";
const DAMAGE_AFFECTS_CAMERA: &str = "Damage affects camera";
const HURT_CAMERA_INTENSITY: &str = "Hurt Camera Intensity";
const STATIC_SWIFTNESS: &str = "Static Swiftness";
const AIMING_MULTIPLIER: &str = "Aiming Multiplier";

/// The key bindings `GlobalSettings` adds to the controls.
pub const KEY_DRAG_TO_LOOK: &str = "Drag to look";
pub const KEY_BACK_LOOK: &str = "Back look";
pub const KEY_FRONT_LOOK: &str = "Front look";

/// `new ModulePerspective()`.
pub fn module() -> Module {
    let mut m = Module::new(super::mods::PERSPECTIVE);
    m.description = "Allows you to change how your perspective looks.";
    m.set_default_state(true);
    m.set_preview_label("Perspective", 1.0);
    m.push(Setting::label("Third Person Options"));
    m.push(
        Setting::new(TOGGLE_BACK_CAMERA, false)
            .desc("Make the back camera keybind toggled instead of held."),
    );
    m.push(
        Setting::new(TOGGLE_FRONT_CAMERA, false)
            .desc("Make the front camera keybind toggled instead of held."),
    );
    m.push(Setting::label("Drag to Look Options"));
    m.push(
        Setting::choice(LOOK_VIEW, "Third", &["Third", "Reverse", "First"])
            .desc("Change which perspective mode to use when toggling Drag to Look."),
    );
    m.push(
        Setting::new(TOGGLE_DRAG_TO_LOOK, false)
            .desc("Make the Drag to Look keybind toggled instead of held."),
    );
    m.push(Setting::new(PITCH_LOCK, true).desc("Toggle the pitch axis limitation."));
    m.push(
        Setting::new(INVERT_PITCH, false).desc("Invert the rotation pitch when moving the camera."),
    );
    m.push(Setting::new(INVERT_YAW, false).desc("Invert the rotation yaw when moving the camera."));
    m.push(Setting::label("View Bobbing Options"));
    m.push(Setting::new(BOB_SCREEN, true).desc("Bob the camera screen when moving."));
    m.push(Setting::new(BOB_HAND, true).desc("Bob the hand when moving."));
    m.push(
        Setting::choice(
            BOB_WHILE_SPRINTING,
            "OFF",
            &["OFF", "ON", "Only Hand", "Only Screen"],
        )
        .desc("Bob the hand only when sprinting."),
    );
    m.push(
        Setting::new(SCREEN_BOBBING_INTENSITY, 100.0f32)
            .unit("%")
            .range(0.0f32, 200.0f32),
    );
    m.push(
        Setting::new(HAND_BOBBING_INTENSITY, 100.0f32)
            .unit("%")
            .range(0.0f32, 200.0f32),
    );
    m.push(Setting::label("Camera Options"));
    m.push(Setting::new(DAMAGE_AFFECTS_CAMERA, true).level(Level::Simple));
    m.push(
        Setting::new(HURT_CAMERA_INTENSITY, 14.0f32)
            .unit("%")
            .range(5.0f32, 35.0f32)
            .cond(|c: &CondCtx<'_>| c.own.bool(DAMAGE_AFFECTS_CAMERA)),
    );
    m.push(
        Setting::new(STATIC_SWIFTNESS, false).desc("Determines if your FOV changes as you move."),
    );
    m.push(
        Setting::new(AIMING_MULTIPLIER, 0.15f32)
            .unit("x")
            .range(0.15f32, 0.75f32),
    );
    m
}

/// "Bob Only While Sprinting".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BobSprinting {
    Off,
    On,
    OnlyHand,
    OnlyScreen,
}

/// What `setupViewBobbing(partialTicks, bobElement)` is bobbing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BobElement {
    Screen,
    Hand,
}

/// The Perspective mod's state and settings, as the camera, the mouse
/// and the player's FOV read them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PerspectiveMod {
    /// `isEnabled`
    pub enabled: bool,
    pub toggle_back_camera: bool,
    pub toggle_front_camera: bool,
    /// "Look View" as a `thirdPersonView`: Third 1, Reverse 2, First 0.
    pub look_view: u8,
    pub toggle_drag_to_look: bool,
    pub pitch_lock: bool,
    pub invert_pitch: bool,
    pub invert_yaw: bool,
    pub bob_screen: bool,
    pub bob_hand: bool,
    pub bob_while_sprinting: BobSprinting,
    /// The intensities as fractions (the settings' percent / 100).
    pub screen_bobbing: f32,
    pub hand_bobbing: f32,
    pub damage_affects_camera: bool,
    /// "Hurt Camera Intensity": the roll in degrees (vanilla's 14).
    pub hurt_camera_intensity: f32,
    pub static_swiftness: bool,
    pub aiming_multiplier: f32,
}

impl Default for PerspectiveMod {
    fn default() -> Self {
        PerspectiveMod {
            enabled: true,
            toggle_back_camera: false,
            toggle_front_camera: false,
            look_view: 1,
            toggle_drag_to_look: false,
            pitch_lock: true,
            invert_pitch: false,
            invert_yaw: false,
            bob_screen: true,
            bob_hand: true,
            bob_while_sprinting: BobSprinting::Off,
            screen_bobbing: 1.0,
            hand_bobbing: 1.0,
            damage_affects_camera: true,
            hurt_camera_intensity: 14.0,
            static_swiftness: false,
            aiming_multiplier: 0.15,
        }
    }
}

/// What `EntityPlayerSP.getFOVMultiplier` reads of the mod: vanilla's
/// values while it is off.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FovOptions {
    /// "Static Swiftness": the movement speed leaves the view alone.
    pub static_swiftness: bool,
    /// How far a fully drawn bow narrows the view (vanilla's 0.15).
    pub aiming_multiplier: f32,
}

impl Default for FovOptions {
    fn default() -> Self {
        FovOptions {
            static_swiftness: false,
            aiming_multiplier: 0.15,
        }
    }
}

impl PerspectiveMod {
    /// The mod as its module's settings say.
    pub fn from_module(m: &Module) -> Self {
        let s = &m.settings;
        let look_view = match s.str(LOOK_VIEW) {
            "Third" => 1,
            "Reverse" => 2,
            _ => 0,
        };
        let bob_while_sprinting = match s.str(BOB_WHILE_SPRINTING) {
            "ON" => BobSprinting::On,
            "Only Hand" => BobSprinting::OnlyHand,
            "Only Screen" => BobSprinting::OnlyScreen,
            _ => BobSprinting::Off,
        };
        PerspectiveMod {
            enabled: m.enabled,
            toggle_back_camera: s.bool(TOGGLE_BACK_CAMERA),
            toggle_front_camera: s.bool(TOGGLE_FRONT_CAMERA),
            look_view,
            toggle_drag_to_look: s.bool(TOGGLE_DRAG_TO_LOOK),
            pitch_lock: s.bool(PITCH_LOCK),
            invert_pitch: s.bool(INVERT_PITCH),
            invert_yaw: s.bool(INVERT_YAW),
            bob_screen: s.bool(BOB_SCREEN),
            bob_hand: s.bool(BOB_HAND),
            bob_while_sprinting,
            screen_bobbing: s.float(SCREEN_BOBBING_INTENSITY) / 100.0,
            hand_bobbing: s.float(HAND_BOBBING_INTENSITY) / 100.0,
            damage_affects_camera: s.bool(DAMAGE_AFFECTS_CAMERA),
            hurt_camera_intensity: s.float(HURT_CAMERA_INTENSITY),
            static_swiftness: s.bool(STATIC_SWIFTNESS),
            aiming_multiplier: s.float(AIMING_MULTIPLIER),
        }
    }

    /// `hurtCameraEffect`: `None` when the mod leaves the camera alone
    /// ("Damage affects camera" off: neither the hurt roll nor the death
    /// tilt), else the hurt roll's degrees.
    pub fn hurt_camera(&self) -> Option<f32> {
        if self.enabled && !self.damage_affects_camera {
            None
        } else if self.enabled {
            Some(self.hurt_camera_intensity)
        } else {
            Some(14.0)
        }
    }

    /// `getFOVMultiplier`'s reading of the mod.
    pub fn fov_options(&self) -> FovOptions {
        if self.enabled {
            FovOptions {
                static_swiftness: self.static_swiftness,
                aiming_multiplier: self.aiming_multiplier,
            }
        } else {
            FovOptions::default()
        }
    }

    /// `ModulePerspective.setupViewBobbing`'s amplitude and intensity for
    /// `element`, given the interpolated `cameraYaw` (`bob`): `None` when
    /// nothing bobs (the element is off, or "Bob Only While Sprinting" has
    /// let the last sprint's bob run out). Each call while sprint-only
    /// bobbing applies keeps the last sprinting bob, or lets it decay by
    /// 0.00009, as Java's `prevValue` does (one value for both elements).
    pub fn view_bobbing(
        &self,
        element: BobElement,
        bob: f32,
        sprinting: bool,
    ) -> Option<(f32, f32)> {
        let (on, only, intensity) = match element {
            BobElement::Screen => (
                self.bob_screen,
                BobSprinting::OnlyScreen,
                self.screen_bobbing,
            ),
            BobElement::Hand => (self.bob_hand, BobSprinting::OnlyHand, self.hand_bobbing),
        };
        if !on {
            return None;
        }
        let sprint_only =
            self.bob_while_sprinting == BobSprinting::On || self.bob_while_sprinting == only;
        if !sprint_only {
            return Some((bob, intensity));
        }
        PREV_BOB.with(|prev| {
            let amplitude = prev.get();
            if sprinting {
                prev.set(bob);
            } else {
                prev.set((prev.get() as f64 - 0.00009) as f32);
            }
            (prev.get() >= 0.0).then_some((amplitude, intensity))
        })
    }
}

thread_local! {
    /// `ModulePerspective.prevValue`.
    static PREV_BOB: Cell<f32> = const { Cell::new(0.0) };
}

/// A look's rotation and the one before it, as `rotationYaw` /
/// `prevRotationYaw` and the pitches.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Look {
    pub yaw: f32,
    pub prev_yaw: f32,
    pub pitch: f32,
    pub prev_pitch: f32,
}

impl Look {
    /// The yaw at `partial`.
    pub fn yaw_at(&self, partial: f32) -> f32 {
        self.prev_yaw + (self.yaw - self.prev_yaw) * partial
    }

    /// The pitch at `partial`.
    pub fn pitch_at(&self, partial: f32) -> f32 {
        self.prev_pitch + (self.pitch - self.prev_pitch) * partial
    }
}

/// `ModuleDragToLook`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct DragToLook {
    pub enabled: bool,
    /// The camera's rotation while it is enabled.
    pub look: Look,
    /// The `thirdPersonView` to go back to.
    third_person_view: u8,
}

impl DragToLook {
    /// `toggle()`: with the mod on, the camera starts where the player
    /// looks, in the mod's "Look View".
    pub fn toggle(&mut self, p: &PerspectiveMod, player: Look, third_person_view: &mut u8) {
        if p.enabled {
            self.look = player;
            self.third_person_view = *third_person_view;
            *third_person_view = p.look_view;
            self.enabled = true;
        }
    }

    /// `tick()`: the view it started from back.
    pub fn end(&mut self, third_person_view: &mut u8) {
        *third_person_view = self.third_person_view;
        self.enabled = false;
    }

    /// `setAngles(x, y)`: the mouse turns the camera, inverted and limited
    /// as the mod says.
    pub fn set_angles(&mut self, x: f32, y: f32, p: &PerspectiveMod) {
        let l = &mut self.look;
        let (pitch, yaw) = (l.pitch, l.yaw);
        let x = if p.invert_yaw { -x } else { x };
        let y = if p.invert_pitch { -y } else { y };
        l.yaw = (l.yaw as f64 + x as f64 * 0.15) as f32;
        l.pitch = (l.pitch as f64 - y as f64 * 0.15) as f32;
        if p.pitch_lock {
            l.pitch = l.pitch.clamp(-90.0, 90.0);
        }
        l.prev_pitch += l.pitch - pitch;
        l.prev_yaw += l.yaw - yaw;
    }
}

/// `ModuleSnapLook`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SnapLook {
    pub enabled: bool,
    /// 1 the back camera, 2 the front one.
    pub mode: u8,
    third_person_view: u8,
}

impl SnapLook {
    /// `toggle(mode)`: with the mod on, the view behind (1) or in front of
    /// (2) the player.
    pub fn toggle(&mut self, p: &PerspectiveMod, mode: u8, third_person_view: &mut u8) {
        if p.enabled {
            self.third_person_view = *third_person_view;
            *third_person_view = if mode == 1 { 1 } else { 2 };
            self.enabled = true;
            self.mode = mode;
        }
    }

    /// Whether its key toggles rather than holds, for the current mode.
    pub fn toggled(&self, p: &PerspectiveMod) -> bool {
        (self.mode == 1 && p.toggle_back_camera) || (self.mode == 2 && p.toggle_front_camera)
    }

    /// `tick()`: the view it started from back.
    pub fn end(&mut self, third_person_view: &mut u8) {
        *third_person_view = self.third_person_view;
        self.enabled = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_vanillas_camera() {
        let m = module();
        assert!(m.enabled);
        let p = PerspectiveMod::from_module(&m);
        assert_eq!(p, PerspectiveMod::default());
        assert_eq!(p.hurt_camera(), Some(14.0));
        assert_eq!(p.fov_options(), FovOptions::default());
        assert_eq!(
            p.view_bobbing(BobElement::Screen, 0.3, false),
            Some((0.3, 1.0))
        );
        let names: Vec<&str> = m.settings.iter().map(|s| s.name.as_str()).collect();
        // After the settings every module shares, in Java's order.
        // "Third Person Options" is a label: its text is its value.
        let first = m.settings.iter().position(|s| s.name == "label").unwrap();
        assert_eq!(
            m.settings.iter().nth(first).unwrap().str(),
            "Third Person Options"
        );
        assert_eq!(names[first + 1], TOGGLE_BACK_CAMERA);
        assert_eq!(names.last(), Some(&AIMING_MULTIPLIER));
    }

    #[test]
    fn the_mod_off_is_vanilla_and_its_switches_change_the_camera() {
        let off = PerspectiveMod {
            enabled: false,
            damage_affects_camera: false,
            hurt_camera_intensity: 30.0,
            static_swiftness: true,
            ..PerspectiveMod::default()
        };
        assert_eq!(off.hurt_camera(), Some(14.0));
        assert_eq!(off.fov_options(), FovOptions::default());
        let on = PerspectiveMod {
            enabled: true,
            ..off
        };
        assert_eq!(on.hurt_camera(), None);
        assert!(on.fov_options().static_swiftness);
        let no_screen = PerspectiveMod {
            bob_screen: false,
            hand_bobbing: 0.5,
            ..PerspectiveMod::default()
        };
        assert_eq!(no_screen.view_bobbing(BobElement::Screen, 0.3, false), None);
        assert_eq!(
            no_screen.view_bobbing(BobElement::Hand, 0.3, false),
            Some((0.3, 0.5))
        );
    }

    #[test]
    fn sprint_only_bobbing_keeps_the_last_sprint_and_runs_out() {
        let p = PerspectiveMod {
            bob_while_sprinting: BobSprinting::On,
            ..PerspectiveMod::default()
        };
        PREV_BOB.with(|c| c.set(0.0));
        // The first sprinting frame bobs with what was kept (none yet),
        // then keeps its own bob.
        assert_eq!(
            p.view_bobbing(BobElement::Screen, 0.2, true),
            Some((0.0, 1.0))
        );
        assert_eq!(
            p.view_bobbing(BobElement::Screen, 0.2, false),
            Some((0.2, 1.0))
        );
        // Walking lets it decay until it is spent.
        PREV_BOB.with(|c| c.set(0.00005));
        assert_eq!(p.view_bobbing(BobElement::Screen, 0.2, false), None);
        // "Only Screen" leaves the hand as vanilla bobs it.
        let screen = PerspectiveMod {
            bob_while_sprinting: BobSprinting::OnlyScreen,
            ..PerspectiveMod::default()
        };
        assert_eq!(
            screen.view_bobbing(BobElement::Hand, 0.2, false),
            Some((0.2, 1.0))
        );
    }

    #[test]
    fn drag_to_look_turns_the_camera_and_gives_the_view_back() {
        let p = PerspectiveMod::default();
        let mut d = DragToLook::default();
        let mut view = 0u8;
        let player = Look {
            yaw: 30.0,
            prev_yaw: 28.0,
            pitch: 10.0,
            prev_pitch: 10.0,
        };
        d.toggle(&p, player, &mut view);
        assert!(d.enabled && view == 1);
        d.set_angles(100.0, -1000.0, &p);
        assert_eq!(d.look.yaw, 45.0);
        assert_eq!(d.look.pitch, 90.0, "pitch lock");
        // The interpolation keeps the offset it started with.
        assert_eq!(d.look.yaw - d.look.prev_yaw, 2.0);
        let free = PerspectiveMod {
            pitch_lock: false,
            invert_yaw: true,
            ..p
        };
        d.set_angles(100.0, -1000.0, &free);
        assert_eq!((d.look.yaw, d.look.pitch), (30.0, 240.0));
        d.end(&mut view);
        assert!(!d.enabled && view == 0);
        // With the mod off the key does nothing.
        let off = PerspectiveMod {
            enabled: false,
            ..p
        };
        d.toggle(&off, player, &mut view);
        assert!(!d.enabled && view == 0);
    }

    #[test]
    fn snap_look_shows_the_back_or_front_camera() {
        let p = PerspectiveMod {
            toggle_front_camera: true,
            ..PerspectiveMod::default()
        };
        let mut s = SnapLook::default();
        let mut view = 0u8;
        s.toggle(&p, 1, &mut view);
        assert!(s.enabled && view == 1 && !s.toggled(&p));
        s.end(&mut view);
        assert_eq!(view, 0);
        s.toggle(&p, 2, &mut view);
        assert!(view == 2 && s.toggled(&p));
    }
}
