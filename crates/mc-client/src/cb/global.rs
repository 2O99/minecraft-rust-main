//! `config.GlobalSettings`: the client-wide options the HUD editor's
//! settings page lists, in Java's order.
//!
//! Every setting is kept (global.cfg round-trips), but only some change
//! the port's behaviour; docs/COMPATIBILITY.md lists which.

use super::setting::{CondCtx, Level, Setting, Settings};

pub const SHOW_DEBUG_OUTPUT: &str = "Show Debug Output";
pub const MUTE_CB_SOUNDS: &str = "Mute CheatBreaker sounds";
pub const ENABLE_FPS_BOOST: &str = "Enable FPS Boost";
pub const FULLBRIGHT: &str = "Fullbright";
pub const ENTITY_SHADOWS: &str = "Entity Shadows";
pub const SLOW_CHUNK_LOADING: &str = "Slow chunk loading";
/// Not in this CheatBreaker build: the newer one's FPS Boost options, with
/// the 600 Client's `V17FpsBoostHooks` behind them.
pub const MULTITHREADED_CHUNK_LOADING: &str = "Multithreaded Chunk Loading";
pub const ENTITY_DISTANCE: &str = "Entity Distance";
pub const TILE_ENTITY_DISTANCE: &str = "Tile Entity Distance";
pub const LOWER_ANIMATION_TICKS: &str = "Lower Animation Ticks";
pub const HIDE_GROUNDED_ARROWS: &str = "Hide Grounded Arrows";
pub const HIDE_STUCK_ARROWS: &str = "Hide Stuck Arrows";
pub const HIDE_MOVING_ARROWS: &str = "Hide Moving Arrows";
pub const USE_CUSTOM_FPS_LIMITER: &str = "Use Custom FPS Limiter";
pub const LIMIT_WHEN_UNFOCUSED: &str = "Limit When Game is Unfocused";
pub const MAXIMUM_FPS: &str = "Maximum FPS";
pub const UNFOCUSED_FPS: &str = "Unfocused FPS";
pub const MAIN_MENU_FPS: &str = "Main Menu FPS";
pub const ENABLE_TEAM_VIEW: &str = "Enable Team View";
pub const CURRENT_MENU: &str = "Current Menu";
pub const RAW_MOUSE_INPUT: &str = "Raw Mouse Input";
pub const MOD_LIST: &str = "Mod List";
pub const DARK_MODE: &str = "Dark Mode";
pub const CUSTOMIZATION_LEVEL: &str = "Customization Level";
pub const SHOW_MOD_NAME: &str = "Show Mod Name (GUI)";
pub const SNAP_MODULES: &str = "Snap mods to other mods (GUI)";
pub const SNAPPING_STRENGTH: &str = "Snapping Strength";
pub const SHOW_POTION_INFO: &str = "Show Potion info in inventory";
pub const SHIFT_POTION_INFO: &str = "Potion info shifts inventory";
pub const SHOW_HUD_IN_DEBUG: &str = "Show HUD while in debug view";
pub const GUI_BLUR: &str = "GUI Blur";
pub const CONTAINER_BACKGROUND: &str = "Container Background";
pub const STREAMER_MODE: &str = "Streamer Mode";
pub const DISABLE_MOD_MENU_KEYBIND: &str = "Disable Mod Menu Keybind";
pub const NOTIFY_WHEN_PRESSED: &str = "Notify when pressed";
pub const HOLD_MODS_BUTTON: &str = "Require Mods Button Held in Game Menu";
pub const HOLD_DURATION: &str = "Hold Duration";
pub const WIDE_PACK_MENU: &str = "Wide Pack Menu";
pub const TRANSPARENT_BACKGROUND: &str = "Transparent background";
pub const PACK_FOLDER_INFO: &str = "Show Pack Folder Information";
pub const PACK_FOLDER_ICONS: &str = "Show Pack Folder Icons";
pub const PACK_ICONS: &str = "Show Pack Icons";
pub const PACK_DESCRIPTIONS: &str = "Show Pack Descriptions";
pub const PACK_SEARCH_BAR: &str = "Show Search Bar";
pub const PACK_SORT_METHOD: &str = "Sort Method";
pub const PACK_SMOOTH_SCROLLING: &str = "Smooth Scrolling";
pub const PACK_LIST_BACKGROUND: &str = "List Background color";
/// `hitFix`: HitFix's packet timing in `Minecraft.runGameLoop`.
pub const HIT_FIX: &str = "Improved hit registration (1.8.9 timing)";
pub const MOD_SCALE: &str = "Mod Scale";
pub const MOD_SCALE_MULTIPLIER: &str = "Mod Scale Multiplier";
pub const HOTBAR_SCALE: &str = "Hotbar Scale";
pub const HOTBAR_SCALE_MULTIPLIER: &str = "Hotbar Scale Multiplier";
pub const LEGACY_SCALING: &str = "Use Legacy Scaling";
pub const SHOW_OPTIFINE_CAPES: &str = "Show OptiFine Capes";
pub const RESET_COLORS: &str = "Apply Default Color When Enabling Mods";
pub const DEFAULT_COLOR: &str = "Default color";
pub const SHOW_BOTTOM_SKY_LAYER: &str = "Show Bottom Sky Layer";
pub const BORDERLESS_FULLSCREEN: &str = "Borderless Fullscreen";
pub const UNFULLSCREEN_WHEN_UNFOCUSED: &str = "Unfullscreen when Unfocused";
pub const WHOLE_FRAMES: &str = "Whole Frames for Recording";

/// `CBDebugOutput.uuids`: the accounts that see the debug settings.
pub const DEBUG_UUIDS: [&str; 4] = [
    "d8f72541-823d-4ded-9f7f-b67fdb34f43c",
    "285c25e3-74f6-47e0-81a6-4e74ceb54ed3",
    "2beaac97-f357-493a-9b8c-f7f1976a8f0d",
    "d9c7b72a-d236-484a-b622-ddf6edea6d79",
];

/// Whether `player_id` (with or without dashes) is one of
/// [`DEBUG_UUIDS`].
pub fn is_debug_user(player_id: &str) -> bool {
    let id: String = player_id
        .chars()
        .filter(|c| *c != '-')
        .collect::<String>()
        .to_ascii_lowercase();
    DEBUG_UUIDS.iter().any(|u| u.replace('-', "") == id)
}

fn own(c: &CondCtx<'_>, name: &str) -> bool {
    c.own.bool(name)
}

/// CheatBreaker's `GameSettings.getGamma`, which the lightmap reads:
/// "Fullbright" (under "Enable FPS Boost", both on by default) sets the
/// brightness to 100, far past the slider's "Bright" (1), so every light
/// level comes out fully lit.
pub fn gamma(global: &Settings, gamma_setting: f32) -> f32 {
    if fullbright(global) {
        100.0
    } else {
        gamma_setting
    }
}

/// "Enable FPS Boost" with "Fullbright": the lightmap is at full
/// brightness and `World.updateLightByType` returns at once.
pub fn fullbright(global: &Settings) -> bool {
    global.bool(ENABLE_FPS_BOOST) && global.bool(FULLBRIGHT)
}

/// "Show Bottom Sky Layer" (`RenderGlobal.renderSky`'s
/// `showBottomSkyLayer`): "ON" always draws the sky's lower plane, "OFF"
/// never, and "No Custom Sky" while no custom sky is loaded
/// (`!Config.isCustomSky() || CustomSky.getWorldSkyLayers() == null`):
/// `custom_sky` says whether one is.
pub fn show_bottom_sky_layer(global: &Settings, custom_sky: bool) -> bool {
    match global.str(SHOW_BOTTOM_SKY_LAYER) {
        "No Custom Sky" => !custom_sky,
        value => value == "ON",
    }
}

/// CheatBreaker's "Slow chunk loading" (`EntityRenderer.chunkLoadTimer`):
/// the chunk renderers update only on frames where the timer is 0. It
/// counts frames and wraps at `100 / (100 − value × 0.995)`: every 4th
/// frame at the default 70%. Returns whether this frame updates them.
pub fn chunk_load_frame(global: &Settings, timer: &mut f32) -> bool {
    let value = global.float(SLOW_CHUNK_LOADING);
    if value == 0.0 || !global.bool(ENABLE_FPS_BOOST) {
        *timer = 0.0;
    }
    let update = *timer == 0.0;
    *timer += 1.0;
    if *timer as f64 >= 100.0 / (100.0 - value as f64 * 0.995) {
        *timer = 0.0;
    }
    update
}

/// A distance slider as the 600 Client reads it (`getEntityRenderDistance`,
/// `getTileEntityRenderDistance`): 0% is no limit; above, `base + (1 −
/// value) · span` blocks, nearer the higher the value. 0 for no limit.
fn render_distance(global: &Settings, name: &str, base: f32, span: f32) -> f32 {
    let value = global.float(name).clamp(0.0, 100.0);
    if !global.bool(ENABLE_FPS_BOOST) || value <= 0.0 {
        0.0
    } else {
        base + (1.0 - value / 100.0) * span
    }
}

/// How far entities other than the viewer are drawn, in blocks (0: as
/// vanilla): 128 down to 16.
pub fn entity_distance(global: &Settings) -> f32 {
    render_distance(global, ENTITY_DISTANCE, 16.0, 112.0)
}

/// How far tile entities (chests, signs, skulls…) are drawn, in blocks (0:
/// vanilla's 64): 64 down to 8.
pub fn tile_entity_distance(global: &Settings) -> f32 {
    render_distance(global, TILE_ENTITY_DISTANCE, 8.0, 56.0)
}

/// Chunks meshed on several threads at once (off: one at a time).
pub fn multithreaded_chunk_loading(global: &Settings) -> bool {
    !global.bool(ENABLE_FPS_BOOST) || global.bool(MULTITHREADED_CHUNK_LOADING)
}

/// The animated textures (water, lava, fire…) step every other tick.
pub fn lower_animation_ticks(global: &Settings) -> bool {
    global.bool(ENABLE_FPS_BOOST) && global.bool(LOWER_ANIMATION_TICKS)
}
/// `new GlobalSettings()`'s `settingsList`.
pub fn settings() -> Settings {
    let mut s = Settings::default();
    let mut add = |x: Setting| s.push(x);
    let debug: super::setting::Cond = |c| c.cb.env.debug_user;
    add(Setting::label("Debug Settings").cond(debug));
    add(Setting::new(SHOW_DEBUG_OUTPUT, false)
        .desc("Show any debug information.")
        .cond(debug));
    add(Setting::label("Audio Settings"));
    add(Setting::new(MUTE_CB_SOUNDS, false)
        .desc("Mute notification sounds generated from CheatBreaker."));
    add(Setting::new("Pin Radio Player", false).desc("Pin the radio to the HUD."));
    add(Setting::new("Radio Volume", 85)
        .desc("Adjusts the volume of the Dash Radio.")
        .range(0, 100)
        .unit("%")
        .center("MEDIUM"));
    add(Setting::label("FPS Boost"));
    add(Setting::new(ENABLE_FPS_BOOST, true)
        .desc("Enables all FPS boost settings in this category."));
    add(Setting::new(MULTITHREADED_CHUNK_LOADING, true)
        .desc("Builds chunks on several threads at once.")
        .cond(|c| own(c, ENABLE_FPS_BOOST)));
    add(Setting::new(SLOW_CHUNK_LOADING, 70.0f32)
        .desc(
            "Determines how fast chunks should load as a percentage.\
             \n§e§oHigher values may increase performance!\
             \n§6§oHigher values will make chunks load slower.\
             \n\
             \n§276% - 100%:§r Slowest chunk loading speed (Higher FPS).\
             \n§a51% - 75%:§r Slow chunk loading speed (High FPS).\
             \n§e50%:§r Medium chunk loading speed (Medium FPS).\
             \n§626% - 49%:§r Fast chunk loading speed (Low FPS).\
             \n§c0.1% - 25%:§r Faster chunk loading speed (Lower FPS).\
             \n§b0%:§r Vanilla chunk loading speed (Lowest FPS).",
        )
        .range(0.0f32, 100.0f32)
        .unit("%")
        .center("MEDIUM")
        .icons("fps-inverse-52", "fps-52")
        .cond(|c| own(c, ENABLE_FPS_BOOST)));
    add(Setting::new(ENTITY_DISTANCE, 18.75f32)
        .desc(
            "How far away other entities are drawn.\n             
§b0%:§r As far as vanilla draws them.\n             
§e§oHigher values draw them nearer, for more FPS (16 blocks at 100%).",
        )
        .range(0.0f32, 100.0f32)
        .unit("%")
        .center("MEDIUM")
        .icons("fps-inverse-52", "fps-52")
        .cond(|c| own(c, ENABLE_FPS_BOOST)));
    add(Setting::new(TILE_ENTITY_DISTANCE, 18.75f32)
        .desc(
            "How far away chests, signs, skulls and other block entities are drawn.\n             
§b0%:§r As far as vanilla draws them (64 blocks).\n             
§e§oHigher values draw them nearer, for more FPS (8 blocks at 100%).",
        )
        .range(0.0f32, 100.0f32)
        .unit("%")
        .center("MEDIUM")
        .icons("fps-inverse-52", "fps-52")
        .cond(|c| own(c, ENABLE_FPS_BOOST)));
    add(Setting::new(FULLBRIGHT, true)
        .desc("Set the brightness/gamma to the max.")
        .cond(|c| own(c, ENABLE_FPS_BOOST)));
    add(Setting::new(LOWER_ANIMATION_TICKS, true)
        .desc("Animated textures (water, lava, fire) update every other tick.")
        .cond(|c| own(c, ENABLE_FPS_BOOST)));
    add(Setting::new(ENTITY_SHADOWS, true).desc("Draws a shadow below entities."));
    add(Setting::new(HIDE_GROUNDED_ARROWS, false));
    add(Setting::new("Hide Foliage", false)
        .desc("Hides things like tall grass, flowers, and shrubs"));
    add(Setting::new(HIDE_STUCK_ARROWS, false));
    add(Setting::new(HIDE_MOVING_ARROWS, false));
    add(Setting::new("Hide Placed Skulls", false));
    add(Setting::label("FPS Limiting Settings"));
    add(Setting::new(USE_CUSTOM_FPS_LIMITER, false).desc(
        "Overrides the default FPS limiter with a custom one.\
         \n§e§oWill not override when VSync is enabled.",
    ));
    add(Setting::new(LIMIT_WHEN_UNFOCUSED, false)
        .desc("Limits the FPS when you are not interacting with the game."));
    add(Setting::new(MAXIMUM_FPS, 390)
        .range(5, 1000)
        .unit(" FPS")
        .icons("fps-inverse-52", "fps-52")
        .cond(|c| own(c, USE_CUSTOM_FPS_LIMITER)));
    add(Setting::new(UNFOCUSED_FPS, 60)
        .range(1, 390)
        .unit(" FPS")
        .icons("fps-inverse-52", "fps-52")
        .cond(|c| own(c, LIMIT_WHEN_UNFOCUSED)));
    add(Setting::new(MAIN_MENU_FPS, 90)
        .range(30, 500)
        .unit(" FPS")
        .icons("fps-inverse-52", "fps-52"));
    add(Setting::label("Team View Settings"));
    add(Setting::new(ENABLE_TEAM_VIEW, true).desc("Enables the Team View."));
    add(Setting::new("Show off-screen marker", true)
        .desc("Show a marker above players.")
        .cond(|c| own(c, ENABLE_TEAM_VIEW)));
    add(Setting::new("Show distance", true)
        .desc("Show the distance amount above a your teammates' heads.")
        .cond(|c| own(c, ENABLE_TEAM_VIEW)));
    add(Setting::new(CURRENT_MENU, 1)
        .desc("Sets which main menu should show.\n\n0: 2017\n1: 2018\n2: 2016")
        .range(0, 2));
    add(Setting::label("Display Settings"));
    add(Setting::new(BORDERLESS_FULLSCREEN, false));
    add(Setting::new(UNFULLSCREEN_WHEN_UNFOCUSED, false));
    add(Setting::new(RAW_MOUSE_INPUT, false).desc(
        "Turn the camera with the mouse's own movement, without Windows' pointer speed or \"Enhance pointer precision\". Applies the next time the mouse is grabbed.",
    ));
    add(Setting::new(WHOLE_FRAMES, false).desc(
        "With VSync off, only whole frames reach the screen, so a screen recorder never catches a torn one. Off, each frame is shown as soon as it is drawn.",
    ));
    add(Setting::label("Hud Editor Settings"));
    add(Setting::choice(MOD_LIST, "Normal", &["Normal", "Compact"]).level(Level::Advanced));
    add(Setting::new(DARK_MODE, false).desc("Switch between light and dark mode."));
    add(Setting::choice(
        CUSTOMIZATION_LEVEL,
        "Simple",
        &["Simple", "Medium", "Advanced"],
    ));
    add(Setting::new(SHOW_MOD_NAME, true).level(Level::Medium));
    add(Setting::new(SNAP_MODULES, true).level(Level::Simple));
    add(Setting::new(SNAPPING_STRENGTH, 2.0f32)
        .range(1.0f32, 10.0f32)
        .unit("px")
        .level(Level::Medium)
        .cond(|c| own(c, SNAP_MODULES)));
    add(Setting::label("Render Settings"));
    add(Setting::new(SHOW_POTION_INFO, true).cond(|c| {
        c.cb.module(super::mods::POTION_EFFECTS)
            .is_some_and(|m| m.enabled)
    }));
    add(Setting::new(SHIFT_POTION_INFO, false)
        .desc("Choose to make the potion info shift the inventory position."));
    add(Setting::new("Show Achievements", true));
    add(Setting::new(SHOW_HUD_IN_DEBUG, false)
        .desc("Show the CheatBreaker HUD when the debug view is open."));
    add(Setting::new(GUI_BLUR, false).desc("Blurs the menus."));
    add(Setting::choice(
        CONTAINER_BACKGROUND,
        "CheatBreaker",
        &["Vanilla", "CheatBreaker", "None"],
    ));
    add(Setting::choice(
        SHOW_BOTTOM_SKY_LAYER,
        "No Custom Sky",
        &["OFF", "No Custom Sky", "ON"],
    )
    .cond(|c| c.cb.env.sky_enabled));
    add(Setting::label("Streamer Mode Settings"));
    add(Setting::new(STREAMER_MODE, false).desc("Enables Streamer Mode Features"));
    add(Setting::new(DISABLE_MOD_MENU_KEYBIND, true)
        .desc("Disables the Mod Menu keybind from opening the Mod Menu when Streamer Mode is enabled.")
        .cond(|c| own(c, STREAMER_MODE)));
    add(Setting::new(NOTIFY_WHEN_PRESSED, true)
        .desc("Notifies when the player presses the Mod Menu keybind while disabled.")
        .cond(|c| own(c, STREAMER_MODE) && own(c, DISABLE_MOD_MENU_KEYBIND)));
    add(Setting::new(HOLD_MODS_BUTTON, true)
        .desc("Requires the mouse to be held for a certain period of time when clicking on Mods.")
        .cond(|c| own(c, STREAMER_MODE)));
    add(Setting::new(HOLD_DURATION, 5.0f32)
        .desc("The amount of time the Mods button must be held down before entering the Mod Menu.")
        .range(1.0f32, 10.0f32)
        .unit("s")
        .cond(|c| own(c, STREAMER_MODE) && own(c, HOLD_MODS_BUTTON)));
    add(Setting::label("Resource Pack Settings").level(Level::Medium));
    add(Setting::new(WIDE_PACK_MENU, false).level(Level::Medium));
    add(Setting::new(TRANSPARENT_BACKGROUND, false)
        .desc("Remove the dirt background in the resource pack menu.")
        .level(Level::Medium));
    add(Setting::new(PACK_FOLDER_INFO, true)
        .desc("Show the ")
        .level(Level::Advanced));
    add(Setting::new(PACK_FOLDER_ICONS, true).level(Level::Advanced));
    add(Setting::new(PACK_ICONS, true).level(Level::Advanced));
    add(Setting::new(PACK_DESCRIPTIONS, true).level(Level::Advanced));
    add(Setting::new(PACK_SEARCH_BAR, true).level(Level::Advanced));
    add(Setting::choice(PACK_SORT_METHOD, "A-Z", &["A-Z", "Z-A"])
        .desc(
            "Sort packs in a specific order.\
             \n\
             \n§bA-Z:§r Sort packs alphabetically starting from A to Z.\
             \n§bZ-A:§r Sort packs alphabetically in reverse starting from Z to A.",
        )
        .level(Level::Medium));
    add(Setting::new(PACK_SMOOTH_SCROLLING, false)
        .desc("Makes scrolling smooth")
        .level(Level::Medium));
    add(Setting::color(PACK_LIST_BACKGROUND, 0x80000000u32 as i32)
        .desc("Change the background color in the resource pack lists.")
        .level(Level::Medium));
    add(Setting::label("Network Settings"));
    add(Setting::new(HIT_FIX, true).desc(
        "Process inbound packets before tick physics (1.8.9 timing). Improves hit registration responsiveness.",
    ));
    add(Setting::label("Keybind Handling Settings"));
    add(Setting::new("Modern Keybind Handling", true));
    add(Setting::new("Exclude Sneak Keybind", true).cond(|c| own(c, "Modern Keybind Handling")));
    add(Setting::new("Exclude Block/Throw Keybind", true)
        .cond(|c| own(c, "Modern Keybind Handling")));
    add(Setting::label("Scaling Settings"));
    let scales = ["Default", "Small", "Normal", "Large", "Auto"];
    add(Setting::choice(MOD_SCALE, "Default", &scales));
    add(Setting::new(MOD_SCALE_MULTIPLIER, 1.0f32)
        .range(0.25f32, 2.0f32)
        .unit("x"));
    add(Setting::choice(HOTBAR_SCALE, "Default", &scales));
    add(Setting::new(HOTBAR_SCALE_MULTIPLIER, 1.0f32)
        .range(0.25f32, 2.0f32)
        .unit("x"));
    add(Setting::new(LEGACY_SCALING, false));
    add(Setting::label("Screenshot Settings").level(Level::Medium));
    add(Setting::new("Make Shutter Sound", true).level(Level::Medium));
    add(Setting::new("Copy Screenshot Automatically", false).level(Level::Medium));
    add(Setting::new("Send Message", true).level(Level::Medium));
    add(Setting::new("Compact Options", false)
        .level(Level::Advanced)
        .cond(|c| own(c, "Send Message")));
    add(Setting::new("Show Open Option", true)
        .level(Level::Medium)
        .cond(|c| own(c, "Send Message")));
    add(Setting::new("Show Copy Option", true)
        .level(Level::Medium)
        .cond(|c| own(c, "Send Message")));
    add(Setting::new("Show Upload Option", true)
        .level(Level::Medium)
        .cond(|c| own(c, "Send Message")));
    add(Setting::label("Cosmetic Settings"));
    add(Setting::new(SHOW_OPTIFINE_CAPES, true));
    add(Setting::new("Show OptiFine Hats", true));
    add(Setting::new("Show CheatBreaker Capes", true));
    add(Setting::new("Show CheatBreaker Wings", true));
    add(Setting::new("Show Minecraft Capes", false));
    let windows: super::setting::Cond = |_| cfg!(windows);
    add(Setting::label("Discord Rich Presence Settings").cond(windows));
    add(Setting::new("Show Discord Rich Presence", true).cond(windows));
    add(Setting::new("Show Active Server", true)
        .cond(|c| cfg!(windows) && own(c, "Show Discord Rich Presence")));
    add(Setting::new("Show Active Account", true)
        .cond(|c| cfg!(windows) && own(c, "Show Discord Rich Presence")));
    add(Setting::label("Color Settings"));
    add(Setting::new(RESET_COLORS, true));
    add(Setting::color(DEFAULT_COLOR, -1)
        .desc("Change the default color that will be displayed when mods are enabled."));
    add(Setting::color("Emote Radial color", 0x8033334Du32 as i32)
        .desc("Change the color for the highlighted radial in emotes.")
        .level(Level::Medium));
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_and_defaults() {
        let s = settings();
        let names: Vec<&str> = s
            .iter()
            .filter(|x| !x.is_label())
            .map(|x| x.name.as_str())
            .collect();
        // CheatBreaker's and the newer FPS Boost's four.
        // and the port's Raw Mouse Input and Whole Frames for Recording.
        assert_eq!(names.len(), 85);
        assert_eq!(names[0], SHOW_DEBUG_OUTPUT);
        assert_eq!(names[names.len() - 1], "Emote Radial color");
        assert_eq!(s.int(MAIN_MENU_FPS), 90);
        assert_eq!(s.int(PACK_LIST_BACKGROUND), 0x80000000u32 as i32);
        assert_eq!(s.int("Emote Radial color"), 0x8033334Du32 as i32);
        assert_eq!(s.float(SNAPPING_STRENGTH), 2.0);
        assert_eq!(s.str(CONTAINER_BACKGROUND), "CheatBreaker");
        assert_eq!(s.iter().filter(|x| x.is_label()).count(), 17);
        assert!(is_debug_user("d8f72541823d4ded9f7fb67fdb34f43c"));
        assert!(!is_debug_user("00000000000000000000000000000000"));
    }

    #[test]
    fn fullbright_is_on_by_default() {
        let mut s = settings();
        assert_eq!(gamma(&s, 0.5), 100.0);
        s.get_mut(FULLBRIGHT).value = false.into();
        assert_eq!(gamma(&s, 0.5), 0.5);
        s.get_mut(FULLBRIGHT).value = true.into();
        s.get_mut(ENABLE_FPS_BOOST).value = false.into();
        assert_eq!(gamma(&s, 0.5), 0.5);
    }

    #[test]
    fn the_newer_fps_boost_options() {
        let mut s = settings();
        // 18.75% by default: 16 + 0.8125·112 and 8 + 0.8125·56 blocks.
        assert!((entity_distance(&s) - 107.0).abs() < 1e-3);
        assert!((tile_entity_distance(&s) - 53.5).abs() < 1e-3);
        assert!(multithreaded_chunk_loading(&s) && lower_animation_ticks(&s));
        // The ends: 0% is vanilla, 100% the nearest.
        s.get_mut(ENTITY_DISTANCE).value = 0.0f32.into();
        s.get_mut(TILE_ENTITY_DISTANCE).value = 100.0f32.into();
        assert_eq!((entity_distance(&s), tile_entity_distance(&s)), (0.0, 8.0));
        // Off with "Enable FPS Boost": vanilla, chunks still on threads.
        s.get_mut(MULTITHREADED_CHUNK_LOADING).value = false.into();
        assert!(!multithreaded_chunk_loading(&s));
        s.get_mut(ENABLE_FPS_BOOST).value = false.into();
        assert_eq!(tile_entity_distance(&s), 0.0);
        assert!(multithreaded_chunk_loading(&s) && !lower_animation_ticks(&s));
    }

    #[test]
    fn slow_chunk_loading_updates_one_frame_in_four_by_default() {
        let mut s = settings();
        let mut timer = 0.0;
        let frames: Vec<bool> = (0..9).map(|_| chunk_load_frame(&s, &mut timer)).collect();
        assert_eq!(
            frames,
            [true, false, false, false, true, false, false, false, true]
        );
        s.get_mut(SLOW_CHUNK_LOADING).value = 0.0f32.into();
        assert!((0..5).all(|_| chunk_load_frame(&s, &mut timer)));
        s.get_mut(SLOW_CHUNK_LOADING).value = 70.0f32.into();
        s.get_mut(ENABLE_FPS_BOOST).value = false.into();
        assert!((0..5).all(|_| chunk_load_frame(&s, &mut timer)));
    }
}
