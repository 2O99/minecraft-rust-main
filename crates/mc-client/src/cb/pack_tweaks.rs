//! `ModulePackTweaks` ("Pack Tweaks"): how some textures appear, on by
//! default (`setDefaultState(true)`), every setting at the simple level.
//!
//! - "Clear Glass" changes what the chunk mesher draws
//!   ([`mc_render::ClearGlass`]), whether or not the mod is on, as
//!   `RenderBlocks.renderBlockByRenderType` reads it.
//! - "Colored String" changes `RenderBlocks.renderBlockTripWire`, which the
//!   port does not have (tripwire is drawn as its box), so it and its color
//!   are only kept and shown.
//! - The first-person fire (`ItemRenderer.renderOverlays` /
//!   `renderFireInFirstPerson`), the fire on burning entities
//!   (`Render.doRenderShadowAndFire`), the vignette (`GuiIngame
//!   .renderVignette`), the pumpkin blur (`renderPumpkinBlur`), the
//!   survival inventory's background (`GuiInventory`), the item tooltips in
//!   containers (`GuiContainer.drawScreen`) and how dropped items turn
//!   (`RenderItem.doRender` / `renderDroppedItem`) read [`PackTweaks`].

use super::Cb;
use super::Owner;
use super::mods::PACK_TWEAKS;
use super::module::Module;
use super::setting::{CondCtx, Level, Setting, Value};

/// "Clear Glass" (`clearGlass`).
pub const CLEAR_GLASS: &str = "Clear Glass";
/// Its `acceptedStringValues`, the first the default.
pub const CLEAR_GLASS_VALUES: [&str; 3] = ["OFF", "REGULAR", "ALL"];
/// "Colored String" (`coloredString`), off by default.
pub const COLORED_STRING: &str = "Colored String";
/// "Colored String Color" (`coloredStringColor`).
pub const COLORED_STRING_COLOR: &str = "Colored String Color";
const FIRST_PERSON_FIRE: &str = "First Person Fire";
const FIRE_OPACITY: &str = "Fire Opacity";
const FIRE_HEIGHT: &str = "Fire Height";
/// "Fire on Entities" (`fireOnEntities`), on by default.
pub const FIRE_ON_ENTITIES: &str = "Fire on Entities";
/// "Vignette Type" (`forceVignette`).
pub const VIGNETTE_TYPE: &str = "Vignette Type";
const VIGNETTE_OPACITY: &str = "Vignette Opacity";
/// "Vignette Minimum Opacity" (`vignetteMinOpacity`).
pub const VIGNETTE_MIN: &str = "Vignette Minimum Opacity";
/// "Vignette Maximum Opacity" (`vignetteMaxOpacity`).
pub const VIGNETTE_MAX: &str = "Vignette Maximum Opacity";
const VIGNETTE_MULTIPLIER: &str = "Vignette Opacity Multiplier";
const PUMPKIN_OVERLAY: &str = "Show Pumpkin Overlay";
const PUMPKIN_OPACITY: &str = "Pumpkin Overlay Opacity";
const TRANSPARENT_INVENTORY: &str = "Transparent Inventory";
const TOOLTIPS: &str = "Show Inventory Tooltips";
const ROTATE_TOWARDS_CAMERA: &str = "Rotate towards camera";
const FACE_PLAYER: &str = "3D Face player";

/// `new ModulePackTweaks()`.
pub fn module() -> Module {
    let simple = |s: Setting| s.level(Level::Simple);
    let mut m = Module::new(PACK_TWEAKS);
    m.description = "Change how specific textures appear.";
    m.set_default_state(true);
    m.set_preview_icon("minecraft/client/icons/mods/packtweaks.png", 32.0, 32.0);

    m.push(simple(Setting::label("Glass Options")));
    m.push(simple(
        Setting::choice(CLEAR_GLASS, "OFF", &CLEAR_GLASS_VALUES).desc(
            "Removes the glass texture.\n\
             \n§bOFF:§r No glass textures are removed.\
             \n§bREGULAR:§r Only normal glass texture is removed.\
             \n§bALL:§r Normal and stained glass textures are removed.",
        ),
    ));

    m.push(simple(Setting::label("String Options")));
    m.push(simple(Setting::new(COLORED_STRING, false).desc(
        "Show a solid color line instead of the texture pack's string texture.",
    )));
    m.push(simple(
        Setting::color(COLORED_STRING_COLOR, 0xFFFF_0000_u32 as i32)
            .cond(|c: &CondCtx<'_>| c.own.bool(COLORED_STRING)),
    ));

    m.push(simple(Setting::label("Fire Options")));
    m.push(simple(Setting::new(FIRST_PERSON_FIRE, true)));
    let fire = |c: &CondCtx<'_>| c.own.bool(FIRST_PERSON_FIRE);
    m.push(simple(
        Setting::new(FIRE_OPACITY, 90.0f32)
            .range(0.0f32, 100.0f32)
            .unit("%")
            .cond(fire),
    ));
    m.push(simple(
        Setting::new(FIRE_HEIGHT, 1.0f32)
            .range(0.0f32, 2.0f32)
            .cond(fire),
    ));
    m.push(simple(Setting::new(FIRE_ON_ENTITIES, true)));

    m.push(simple(Setting::label("Vignette Options")));
    m.push(simple(Setting::choice(
        VIGNETTE_TYPE,
        "Vanilla",
        &["Vanilla", "Static", "Amplified"],
    )));
    let static_ = |c: &CondCtx<'_>| c.own.str(VIGNETTE_TYPE) == "Static";
    let amplified = |c: &CondCtx<'_>| c.own.str(VIGNETTE_TYPE) == "Amplified";
    m.push(simple(
        Setting::new(VIGNETTE_OPACITY, 75.0f32)
            .range(0.0f32, 100.0f32)
            .unit("%")
            .cond(static_),
    ));
    m.push(simple(
        Setting::new(VIGNETTE_MIN, 0.0f32)
            .range(0.0f32, 100.0f32)
            .unit("%")
            .cond(amplified),
    ));
    m.push(simple(
        Setting::new(VIGNETTE_MAX, 100.0f32)
            .range(0.0f32, 100.0f32)
            .unit("%")
            .cond(amplified),
    ));
    m.push(simple(
        Setting::new(VIGNETTE_MULTIPLIER, 1.0f32)
            .range(0.1f32, 10.0f32)
            .unit("x")
            .cond(amplified),
    ));

    m.push(simple(Setting::label("Pumpkin Overlay Options")));
    m.push(simple(Setting::new(PUMPKIN_OVERLAY, true)));
    m.push(simple(
        Setting::new(PUMPKIN_OPACITY, 100.0f32)
            .range(0.0f32, 100.0f32)
            .unit("%")
            .cond(|c: &CondCtx<'_>| c.own.bool(PUMPKIN_OVERLAY)),
    ));

    m.push(simple(Setting::label("Inventory Options")));
    m.push(simple(Setting::new(TRANSPARENT_INVENTORY, false)));
    m.push(simple(Setting::new(TOOLTIPS, true)));

    m.push(simple(Setting::label("Dropped Item Options")));
    m.push(simple(Setting::new(ROTATE_TOWARDS_CAMERA, false)));
    m.push(simple(Setting::new(FACE_PLAYER, false)));
    m
}

/// "Vignette Type".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VignetteType {
    /// Darker where the player stands in the dark, fancy graphics only.
    #[default]
    Vanilla,
    /// "Vignette Opacity" always, with fast graphics too.
    Static,
    /// Vanilla's darkness times the multiplier, kept between the minimum
    /// and the maximum.
    Amplified,
}

/// The Pack Tweaks mod as the renderers and screens read it. The default
/// is the mod's defaults, which draw as vanilla does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PackTweaks {
    /// `isEnabled`
    pub enabled: bool,
    pub first_person_fire: bool,
    /// 0 to 1.
    pub fire_opacity: f32,
    pub fire_height: f32,
    pub fire_on_entities: bool,
    pub vignette: VignetteType,
    /// 0 to 1, "Vignette Opacity" / 100.
    pub vignette_opacity: f32,
    /// 0 to 1.
    pub vignette_min: f32,
    pub vignette_max: f32,
    pub vignette_multiplier: f32,
    pub pumpkin_overlay: bool,
    /// 0 to 1.
    pub pumpkin_opacity: f32,
    pub transparent_inventory: bool,
    pub tooltips: bool,
    pub rotate_towards_camera: bool,
    pub face_player: bool,
}

impl Default for PackTweaks {
    fn default() -> Self {
        PackTweaks {
            enabled: true,
            first_person_fire: true,
            fire_opacity: 0.9,
            fire_height: 1.0,
            fire_on_entities: true,
            vignette: VignetteType::Vanilla,
            vignette_opacity: 0.75,
            vignette_min: 0.0,
            vignette_max: 1.0,
            vignette_multiplier: 1.0,
            pumpkin_overlay: true,
            pumpkin_opacity: 1.0,
            transparent_inventory: false,
            tooltips: true,
            rotate_towards_camera: false,
            face_player: false,
        }
    }
}

impl PackTweaks {
    pub fn from_module(m: &Module) -> Self {
        let s = &m.settings;
        let vignette = match s.str(VIGNETTE_TYPE) {
            "Static" => VignetteType::Static,
            "Amplified" => VignetteType::Amplified,
            _ => VignetteType::Vanilla,
        };
        PackTweaks {
            enabled: m.enabled,
            first_person_fire: s.bool(FIRST_PERSON_FIRE),
            fire_opacity: s.float(FIRE_OPACITY) / 100.0,
            fire_height: s.float(FIRE_HEIGHT),
            fire_on_entities: s.bool(FIRE_ON_ENTITIES),
            vignette,
            vignette_opacity: s.float(VIGNETTE_OPACITY) / 100.0,
            vignette_min: s.float(VIGNETTE_MIN) / 100.0,
            vignette_max: s.float(VIGNETTE_MAX) / 100.0,
            vignette_multiplier: s.float(VIGNETTE_MULTIPLIER),
            pumpkin_overlay: s.bool(PUMPKIN_OVERLAY),
            pumpkin_opacity: s.float(PUMPKIN_OPACITY) / 100.0,
            transparent_inventory: s.bool(TRANSPARENT_INVENTORY),
            tooltips: s.bool(TOOLTIPS),
            rotate_towards_camera: s.bool(ROTATE_TOWARDS_CAMERA),
            face_player: s.bool(FACE_PLAYER),
        }
    }

    /// The vignette type while the mod is on; vanilla's while it is off.
    fn vignette_type(&self) -> VignetteType {
        if self.enabled {
            self.vignette
        } else {
            VignetteType::Vanilla
        }
    }

    /// `renderGameOverlay`: whether the vignette is drawn, with fancy
    /// graphics or a static one.
    pub fn draws_vignette(&self, fancy_graphics: bool) -> bool {
        fancy_graphics || self.vignette_type() == VignetteType::Static
    }

    /// `renderVignette`'s target darkness, before the 1%-a-frame easing:
    /// `1 − brightness` (or the static opacity), the amplified one times the
    /// multiplier, kept between the minimum and the maximum (0 and 1 but
    /// for an amplified one). A minimum over the maximum wins, as the
    /// setting is moved up to it ([`Cb::fix_vignette_range`]).
    pub fn vignette_darkness(&self, brightness: f32) -> f32 {
        let (mut v, min, max) = match self.vignette_type() {
            VignetteType::Vanilla => (1.0 - brightness, 0.0, 1.0),
            VignetteType::Static => (self.vignette_opacity, 0.0, 1.0),
            VignetteType::Amplified => (
                (1.0 - brightness) * self.vignette_multiplier,
                self.vignette_min,
                self.vignette_max.max(self.vignette_min),
            ),
        };
        if v < min {
            v = min;
        }
        if v > max {
            v = max;
        }
        v
    }

    /// `renderPumpkinBlur`'s alpha, or `None` when the overlay is hidden.
    pub fn pumpkin_blur(&self) -> Option<f32> {
        if !self.enabled {
            return Some(1.0);
        }
        self.pumpkin_overlay.then_some(self.pumpkin_opacity)
    }

    /// `renderFireInFirstPerson`'s alpha and the flames' height
    /// (`glTranslatef`'s y), or `None` when they are hidden.
    pub fn first_person_fire(&self) -> Option<(f32, f32)> {
        if !self.enabled {
            return Some((0.9, -0.3));
        }
        self.first_person_fire
            .then_some((self.fire_opacity, -1.3 + self.fire_height))
    }

    /// `doRenderShadowAndFire`'s
    /// `pt.isEnabled() ? fireOnEntities.getValue() : true`.
    pub fn fire_on_entities(&self) -> bool {
        !self.enabled || self.fire_on_entities
    }

    /// `GuiContainer.drawScreen`: the hovered item's tooltip is drawn.
    pub fn container_tooltips(&self) -> bool {
        !self.enabled || self.tooltips
    }

    /// `GuiInventory.drawGuiContainerBackgroundLayer`: the window's
    /// texture is drawn.
    pub fn inventory_background(&self) -> bool {
        !self.enabled || !self.transparent_inventory
    }

    /// `renderDroppedItem` with fancy graphics: the slabs face the camera
    /// ("3D Face player") instead of spinning, and tip with its pitch too
    /// ("Rotate towards camera").
    pub fn dropped_faces_camera(&self) -> bool {
        self.enabled && self.face_player
    }

    /// The camera-facing sprites (fast graphics), and the fancy slabs when
    /// they face the camera: tipped with the camera's pitch. The fancy
    /// path reads the setting without the mod's state, as Java does.
    pub fn dropped_pitch(&self, fancy: bool) -> bool {
        if fancy {
            self.dropped_faces_camera() && self.rotate_towards_camera
        } else {
            self.enabled && self.rotate_towards_camera
        }
    }
}

impl Cb {
    /// The Pack Tweaks mod as the game reads it.
    pub fn pack_tweaks(&self) -> PackTweaks {
        self.module(PACK_TWEAKS)
            .map(PackTweaks::from_module)
            .unwrap_or_default()
    }

    fn pack_tweaks_setting(&self, name: &str) -> Option<(usize, usize)> {
        let i = self.module_index(PACK_TWEAKS)?;
        let j = self.modules[i].settings.index(name)?;
        Some((i, j))
    }

    /// `clearGlass.getValue()`.
    pub fn clear_glass(&self) -> &str {
        self.module(PACK_TWEAKS)
            .map_or(CLEAR_GLASS_VALUES[0], |m| m.settings.str(CLEAR_GLASS))
    }

    /// `coloredString.getValue()`.
    pub fn colored_string(&self) -> bool {
        self.module(PACK_TWEAKS)
            .is_some_and(|m| m.settings.bool(COLORED_STRING))
    }

    /// `doRenderShadowAndFire`'s fire switch.
    pub fn fire_on_entities(&self) -> bool {
        self.pack_tweaks().fire_on_entities()
    }

    /// `GuiResourcePacks`' Clear Glass button: the choice after the one
    /// the value is (ignoring case), the first after the last.
    pub fn cycle_clear_glass(&mut self) {
        let current = self.clear_glass();
        let Some(k) = CLEAR_GLASS_VALUES
            .iter()
            .position(|a| a.eq_ignore_ascii_case(current))
        else {
            return;
        };
        let next = CLEAR_GLASS_VALUES[(k + 1) % CLEAR_GLASS_VALUES.len()];
        if let Some((i, j)) = self.pack_tweaks_setting(CLEAR_GLASS) {
            self.set_value(Owner::Module(i), j, Value::Str(next.to_string()));
        }
    }

    /// `GuiResourcePacks`' Red String button:
    /// `coloredString.setValue(!coloredString)`.
    pub fn toggle_colored_string(&mut self) {
        let on = !self.colored_string();
        if let Some((i, j)) = self.pack_tweaks_setting(COLORED_STRING) {
            self.set_value(Owner::Module(i), j, Value::Bool(on));
        }
    }

    /// `renderVignette`'s
    /// `if (min > max) vignetteMaxOpacity.setValue(min)` for an amplified
    /// vignette of the mod while it is on, run when the vignette is drawn.
    pub fn fix_vignette_range(&mut self) {
        let pt = self.pack_tweaks();
        if !(pt.enabled && pt.vignette == VignetteType::Amplified)
            || pt.vignette_min <= pt.vignette_max
        {
            return;
        }
        let Some((i, min)) = self.pack_tweaks_setting(VIGNETTE_MIN) else {
            return;
        };
        let Some((_, max)) = self.pack_tweaks_setting(VIGNETTE_MAX) else {
            return;
        };
        let value = self.modules[i].settings.0[min].value.clone();
        self.set_value(Owner::Module(i), max, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_draw_as_vanilla() {
        let m = module();
        assert!(m.enabled);
        let pt = PackTweaks::from_module(&m);
        assert_eq!(pt, PackTweaks::default());
        assert!(!pt.draws_vignette(false));
        assert!(pt.draws_vignette(true));
        assert_eq!(pt.vignette_darkness(0.25), 0.75);
        assert_eq!(pt.vignette_darkness(1.5), 0.0, "kept to 0..1");
        // -1.3F + 1.0F, as Java's float sum has it.
        assert_eq!(pt.first_person_fire(), Some((0.9, -1.3f32 + 1.0)));
        assert_eq!(pt.pumpkin_blur(), Some(1.0));
        assert!(pt.fire_on_entities() && pt.container_tooltips() && pt.inventory_background());
        assert!(!pt.dropped_faces_camera() && !pt.dropped_pitch(false) && !pt.dropped_pitch(true));
        // Java's order of the settings after the shared ones.
        let names: Vec<&str> = m
            .settings
            .iter()
            .filter(|s| !s.is_label())
            .map(|s| s.name.as_str())
            .skip_while(|n| *n != CLEAR_GLASS)
            .collect();
        assert_eq!(names.first(), Some(&CLEAR_GLASS));
        assert_eq!(names.last(), Some(&FACE_PLAYER));
        assert_eq!(names.len(), 18);
    }

    #[test]
    fn the_vignette_types() {
        let static_ = PackTweaks {
            vignette: VignetteType::Static,
            vignette_opacity: 0.4,
            ..PackTweaks::default()
        };
        assert!(static_.draws_vignette(false), "fast graphics too");
        assert_eq!(static_.vignette_darkness(0.0), 0.4);
        assert_eq!(static_.vignette_darkness(1.0), 0.4);
        // The mod off: vanilla's, and only with fancy graphics.
        let off = PackTweaks {
            enabled: false,
            ..static_
        };
        assert!(!off.draws_vignette(false));
        assert_eq!(off.vignette_darkness(0.0), 1.0);

        let amplified = PackTweaks {
            vignette: VignetteType::Amplified,
            vignette_min: 0.2,
            vignette_max: 0.6,
            vignette_multiplier: 3.0,
            ..PackTweaks::default()
        };
        assert!(!amplified.draws_vignette(false));
        assert_eq!(amplified.vignette_darkness(1.0), 0.2, "the minimum");
        assert!((amplified.vignette_darkness(0.9) - 0.3).abs() < 1e-6);
        assert_eq!(amplified.vignette_darkness(0.0), 0.6, "the maximum");
        let crossed = PackTweaks {
            vignette_min: 0.8,
            vignette_max: 0.3,
            ..amplified
        };
        assert_eq!(crossed.vignette_darkness(0.0), 0.8);
    }

    #[test]
    fn the_overlays_and_items_follow_their_switches() {
        let pt = PackTweaks {
            first_person_fire: true,
            fire_opacity: 0.5,
            fire_height: 0.4,
            pumpkin_opacity: 0.25,
            transparent_inventory: true,
            tooltips: false,
            fire_on_entities: false,
            face_player: true,
            rotate_towards_camera: true,
            ..PackTweaks::default()
        };
        let (alpha, y) = pt.first_person_fire().unwrap();
        assert_eq!(alpha, 0.5);
        assert!((y - -0.9).abs() < 1e-6);
        assert_eq!(pt.pumpkin_blur(), Some(0.25));
        assert!(!pt.inventory_background() && !pt.container_tooltips() && !pt.fire_on_entities());
        assert!(pt.dropped_faces_camera() && pt.dropped_pitch(true) && pt.dropped_pitch(false));
        let hidden = PackTweaks {
            first_person_fire: false,
            pumpkin_overlay: false,
            ..pt
        };
        assert_eq!(hidden.first_person_fire(), None);
        assert_eq!(hidden.pumpkin_blur(), None);
        // The mod off: all as vanilla.
        let off = PackTweaks {
            enabled: false,
            ..hidden
        };
        assert_eq!(off.first_person_fire(), Some((0.9, -0.3)));
        assert_eq!(off.pumpkin_blur(), Some(1.0));
        assert!(off.inventory_background() && off.container_tooltips() && off.fire_on_entities());
        assert!(
            !off.dropped_faces_camera() && !off.dropped_pitch(false) && !off.dropped_pitch(true)
        );
    }
}
