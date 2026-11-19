//! `GameSettings.Options`: the option enum behind the option buttons and
//! sliders (`getKeyBinding`, `setOptionValue`, `setOptionFloatValue`,
//! `getOptionFloatValue`, `normalizeValue` / `denormalizeValue`).
//!
//! This covers every vanilla option and every OptiFine option of the
//! reference client (ordinals 44–110). The Twitch stream options are
//! omitted: streaming was removed from the client and no screen shows them.

use crate::i18n::I18n;
use crate::of_options::{self, OfVal};
use crate::settings::GameSettings;

/// `GameSettings.Options`. The discriminant is the Java ordinal, which is
/// also the button id the option screens use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Opt {
    InvertMouse = 0,
    Sensitivity = 1,
    Fov = 2,
    Gamma = 3,
    Saturation = 4,
    RenderDistance = 5,
    ViewBobbing = 6,
    Anaglyph = 7,
    AdvancedOpengl = 8,
    FramerateLimit = 9,
    FboEnable = 10,
    Difficulty = 11,
    Graphics = 12,
    AmbientOcclusion = 13,
    GuiScale = 14,
    RenderClouds = 15,
    Particles = 16,
    ChatVisibility = 17,
    ChatColor = 18,
    ChatLinks = 19,
    ChatOpacity = 20,
    ChatLinksPrompt = 21,
    SnooperEnabled = 22,
    UseFullscreen = 23,
    EnableVsync = 24,
    ShowCape = 25,
    Touchscreen = 26,
    ChatScale = 27,
    ChatWidth = 28,
    ChatHeightFocused = 29,
    ChatHeightUnfocused = 30,
    MipmapLevels = 31,
    AnisotropicFiltering = 32,
    ForceUnicodeFont = 33,
    FogFancy = 44,
    FogStart = 45,
    MipmapType = 46,
    LoadFar = 47,
    PreloadedChunks = 48,
    SmoothFps = 49,
    Clouds = 50,
    CloudHeight = 51,
    Trees = 52,
    Grass = 53,
    Rain = 54,
    Water = 55,
    AnimatedWater = 56,
    AnimatedLava = 57,
    AnimatedFire = 58,
    AnimatedPortal = 59,
    AoLevel = 60,
    Lagometer = 61,
    ShowFps = 62,
    AutosaveTicks = 63,
    BetterGrass = 64,
    AnimatedRedstone = 65,
    AnimatedExplosion = 66,
    AnimatedFlame = 67,
    AnimatedSmoke = 68,
    Weather = 69,
    Sky = 70,
    Stars = 71,
    SunMoon = 72,
    Vignette = 73,
    ChunkUpdates = 74,
    ChunkUpdatesDynamic = 75,
    Time = 76,
    ClearWater = 77,
    SmoothWorld = 78,
    DepthFog = 79,
    VoidParticles = 80,
    WaterParticles = 81,
    RainSplash = 82,
    PortalParticles = 83,
    PotionParticles = 84,
    Profiler = 85,
    DrippingWaterLava = 86,
    BetterSnow = 87,
    FullscreenMode = 88,
    AnimatedTerrain = 89,
    AnimatedItems = 90,
    SwampColors = 91,
    RandomMobs = 92,
    SmoothBiomes = 93,
    CustomFonts = 94,
    CustomColors = 95,
    ShowCapes = 96,
    ConnectedTextures = 97,
    AaLevel = 98,
    AnimatedTextures = 99,
    NaturalTextures = 100,
    ChunkLoading = 101,
    HeldItemTooltips = 102,
    DroppedItems = 103,
    LazyChunkLoading = 104,
    CustomSky = 105,
    FastMath = 106,
    FastRender = 107,
    TranslucentBlocks = 108,
    DynamicFov = 109,
    DynamicLights = 110,
}

/// How an option is edited.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// A slider over `min..=max`, snapped to `step` (0 = continuous).
    Float { min: f32, max: f32, step: f32 },
    /// An ON/OFF toggle.
    Bool,
    /// A button that cycles through values.
    Cycle,
}

/// The `RENDER_DISTANCE` maximum (`setValueMax(32)` in the constructor).
pub const RENDER_DISTANCE_MAX: f32 = 32.0;
pub const FRAMERATE_MAX: f32 = 260.0;

const GUISCALES: [&str; 4] = [
    "options.guiScale.auto",
    "options.guiScale.small",
    "options.guiScale.normal",
    "options.guiScale.large",
];
const PARTICLES: [&str; 3] = [
    "options.particles.all",
    "options.particles.decreased",
    "options.particles.minimal",
];
const AMBIENT_OCCLUSIONS: [&str; 3] = ["options.ao.off", "options.ao.min", "options.ao.max"];
const DIFFICULTIES: [&str; 4] = [
    "options.difficulty.peaceful",
    "options.difficulty.easy",
    "options.difficulty.normal",
    "options.difficulty.hard",
];
const CHAT_VISIBILITY: [&str; 3] = [
    "options.chat.visibility.full",
    "options.chat.visibility.system",
    "options.chat.visibility.hidden",
];
/// `OF_DYNAMIC_LIGHTS` / `KEYS_DYNAMIC_LIGHTS`.
const OF_DYNAMIC_LIGHTS: [u32; 3] = [3, 1, 2];
const KEYS_DYNAMIC_LIGHTS: [&str; 3] = [
    "options.off",
    "options.graphics.fast",
    "options.graphics.fancy",
];

/// `Lang.getOn` / `getOff` / `getFast` / `getFancy` / `getDefault`.
const ON: &str = "options.on";
const OFF: &str = "options.off";
const FAST: &str = "options.graphics.fast";
const FANCY: &str = "options.graphics.fancy";
const DEFAULT: &str = "generator.default";

/// `getTranslation`: out-of-range indices use the first entry.
fn translation(i18n: &I18n, keys: &[&str], i: u32) -> String {
    i18n.tr(keys.get(i as usize).unwrap_or(&keys[0]))
}

/// `GuiNewChat.func_146233_a`: chat width in pixels.
pub fn chat_width_px(v: f32) -> i32 {
    (v * (320.0 - 40.0) + 40.0).floor() as i32
}

/// `GuiNewChat.func_146243_b`: chat height in pixels.
pub fn chat_height_px(v: f32) -> i32 {
    (v * (180.0 - 20.0) + 20.0).floor() as i32
}

/// Java `Math.round(float)`: round half up.
fn java_round(x: f32) -> f32 {
    (x + 0.5).floor()
}

impl Opt {
    /// `getEnumString`: the translation key of the label.
    pub fn key(self) -> &'static str {
        use Opt::*;
        match self {
            InvertMouse => "options.invertMouse",
            Sensitivity => "options.sensitivity",
            Fov => "options.fov",
            Gamma => "options.gamma",
            Saturation => "options.saturation",
            RenderDistance => "options.renderDistance",
            ViewBobbing => "options.viewBobbing",
            Anaglyph => "options.anaglyph",
            AdvancedOpengl => "options.advancedOpengl",
            FramerateLimit => "options.framerateLimit",
            FboEnable => "options.fboEnable",
            Difficulty => "options.difficulty",
            Graphics => "options.graphics",
            AmbientOcclusion => "options.ao",
            GuiScale => "options.guiScale",
            RenderClouds => "options.renderClouds",
            Particles => "options.particles",
            ChatVisibility => "options.chat.visibility",
            ChatColor => "options.chat.color",
            ChatLinks => "options.chat.links",
            ChatOpacity => "options.chat.opacity",
            ChatLinksPrompt => "options.chat.links.prompt",
            SnooperEnabled => "options.snooper",
            UseFullscreen => "options.fullscreen",
            EnableVsync => "options.vsync",
            ShowCape => "options.showCape",
            Touchscreen => "options.touchscreen",
            ChatScale => "options.chat.scale",
            ChatWidth => "options.chat.width",
            ChatHeightFocused => "options.chat.height.focused",
            ChatHeightUnfocused => "options.chat.height.unfocused",
            MipmapLevels => "options.mipmapLevels",
            AnisotropicFiltering => "options.anisotropicFiltering",
            ForceUnicodeFont => "options.forceUnicodeFont",
            FogFancy => "of.options.FOG_FANCY",
            FogStart => "of.options.FOG_START",
            MipmapType => "of.options.MIPMAP_TYPE",
            LoadFar => "Load Far",
            PreloadedChunks => "Preloaded Chunks",
            SmoothFps => "of.options.SMOOTH_FPS",
            Clouds => "of.options.CLOUDS",
            CloudHeight => "of.options.CLOUD_HEIGHT",
            Trees => "of.options.TREES",
            Grass => "Grass",
            Rain => "of.options.RAIN",
            Water => "Water",
            AnimatedWater => "of.options.ANIMATED_WATER",
            AnimatedLava => "of.options.ANIMATED_LAVA",
            AnimatedFire => "of.options.ANIMATED_FIRE",
            AnimatedPortal => "of.options.ANIMATED_PORTAL",
            AoLevel => "of.options.AO_LEVEL",
            Lagometer => "of.options.LAGOMETER",
            ShowFps => "of.options.SHOW_FPS",
            AutosaveTicks => "of.options.AUTOSAVE_TICKS",
            BetterGrass => "of.options.BETTER_GRASS",
            AnimatedRedstone => "of.options.ANIMATED_REDSTONE",
            AnimatedExplosion => "of.options.ANIMATED_EXPLOSION",
            AnimatedFlame => "of.options.ANIMATED_FLAME",
            AnimatedSmoke => "of.options.ANIMATED_SMOKE",
            Weather => "of.options.WEATHER",
            Sky => "of.options.SKY",
            Stars => "of.options.STARS",
            SunMoon => "of.options.SUN_MOON",
            Vignette => "of.options.VIGNETTE",
            ChunkUpdates => "of.options.CHUNK_UPDATES",
            ChunkUpdatesDynamic => "of.options.CHUNK_UPDATES_DYNAMIC",
            Time => "of.options.TIME",
            ClearWater => "of.options.CLEAR_WATER",
            SmoothWorld => "of.options.SMOOTH_WORLD",
            DepthFog => "Depth Fog",
            VoidParticles => "of.options.VOID_PARTICLES",
            WaterParticles => "of.options.WATER_PARTICLES",
            RainSplash => "of.options.RAIN_SPLASH",
            PortalParticles => "of.options.PORTAL_PARTICLES",
            PotionParticles => "of.options.POTION_PARTICLES",
            Profiler => "of.options.PROFILER",
            DrippingWaterLava => "of.options.DRIPPING_WATER_LAVA",
            BetterSnow => "of.options.BETTER_SNOW",
            FullscreenMode => "of.options.FULLSCREEN_MODE",
            AnimatedTerrain => "of.options.ANIMATED_TERRAIN",
            AnimatedItems => "Items Animated",
            SwampColors => "of.options.SWAMP_COLORS",
            RandomMobs => "of.options.RANDOM_MOBS",
            SmoothBiomes => "of.options.SMOOTH_BIOMES",
            CustomFonts => "of.options.CUSTOM_FONTS",
            CustomColors => "of.options.CUSTOM_COLORS",
            ShowCapes => "of.options.SHOW_CAPES",
            ConnectedTextures => "of.options.CONNECTED_TEXTURES",
            AaLevel => "of.options.AA_LEVEL",
            AnimatedTextures => "of.options.ANIMATED_TEXTURES",
            NaturalTextures => "of.options.NATURAL_TEXTURES",
            ChunkLoading => "Chunk Loading",
            HeldItemTooltips => "of.options.HELD_ITEM_TOOLTIPS",
            DroppedItems => "of.options.DROPPED_ITEMS",
            LazyChunkLoading => "of.options.LAZY_CHUNK_LOADING",
            CustomSky => "of.options.CUSTOM_SKY",
            FastMath => "of.options.FAST_MATH",
            FastRender => "of.options.FAST_RENDER",
            TranslucentBlocks => "of.options.TRANSLUCENT_BLOCKS",
            DynamicFov => "of.options.DYNAMIC_FOV",
            DynamicLights => "of.options.DYNAMIC_LIGHTS",
        }
    }

    pub fn id(self) -> i32 {
        self as i32
    }

    pub fn from_id(id: i32) -> Option<Opt> {
        ALL.iter().copied().find(|o| o.id() == id)
    }

    pub fn kind(self) -> Kind {
        use Opt::*;
        let unit = Kind::Float {
            min: 0.0,
            max: 1.0,
            step: 0.0,
        };
        match self {
            Sensitivity | Gamma | Saturation | ChatOpacity | ChatScale | ChatWidth
            | ChatHeightFocused | ChatHeightUnfocused | AoLevel | CloudHeight => unit,
            MipmapType => Kind::Float {
                min: 0.0,
                max: 3.0,
                step: 1.0,
            },
            AaLevel => Kind::Float {
                min: 0.0,
                max: 16.0,
                step: 1.0,
            },
            Fov => Kind::Float {
                min: 30.0,
                max: 110.0,
                step: 1.0,
            },
            RenderDistance => Kind::Float {
                min: 2.0,
                max: RENDER_DISTANCE_MAX,
                step: 1.0,
            },
            FramerateLimit => Kind::Float {
                min: 0.0,
                max: FRAMERATE_MAX,
                step: 5.0,
            },
            MipmapLevels => Kind::Float {
                min: 0.0,
                max: 4.0,
                step: 1.0,
            },
            AnisotropicFiltering => Kind::Float {
                min: 1.0,
                max: 16.0,
                step: 0.0,
            },
            InvertMouse | ViewBobbing | Anaglyph | FboEnable | RenderClouds | ChatColor
            | ChatLinks | ChatLinksPrompt | SnooperEnabled | UseFullscreen | EnableVsync
            | ShowCape | Touchscreen | ForceUnicodeFont => Kind::Bool,
            // Every other option, OptiFine's included, is a button whose
            // label `getKeyBinding` builds itself.
            _ => Kind::Cycle,
        }
    }

    pub fn is_float(self) -> bool {
        matches!(self.kind(), Kind::Float { .. })
    }

    fn range(self) -> (f32, f32, f32) {
        match self.kind() {
            Kind::Float { min, max, step } => (min, max, step),
            _ => (0.0, 1.0, 0.0),
        }
    }

    /// `snapToStep`; anisotropic filtering snaps to a power of two.
    fn snap_to_step(self, v: f32) -> f32 {
        if self == Opt::AnisotropicFiltering {
            return ((v as i32).max(1) as u32).next_power_of_two() as f32;
        }
        let (_, _, step) = self.range();
        if step > 0.0 {
            step * java_round(v / step)
        } else {
            v
        }
    }

    /// `snapToStepClamp`.
    pub fn snap_clamp(self, v: f32) -> f32 {
        let (min, max, _) = self.range();
        self.snap_to_step(v).clamp(min, max)
    }

    /// `normalizeValue`: a stored value to slider position 0–1.
    pub fn normalize(self, v: f32) -> f32 {
        let (min, max, _) = self.range();
        ((self.snap_clamp(v) - min) / (max - min)).clamp(0.0, 1.0)
    }

    /// `denormalizeValue`: a slider position to a stored value.
    pub fn denormalize(self, t: f32) -> f32 {
        let (min, max, _) = self.range();
        self.snap_clamp(min + (max - min) * t.clamp(0.0, 1.0))
    }
}

/// Every option, in ordinal order.
pub const ALL: [Opt; 101] = {
    use Opt::*;
    [
        InvertMouse,
        Sensitivity,
        Fov,
        Gamma,
        Saturation,
        RenderDistance,
        ViewBobbing,
        Anaglyph,
        AdvancedOpengl,
        FramerateLimit,
        FboEnable,
        Difficulty,
        Graphics,
        AmbientOcclusion,
        GuiScale,
        RenderClouds,
        Particles,
        ChatVisibility,
        ChatColor,
        ChatLinks,
        ChatOpacity,
        ChatLinksPrompt,
        SnooperEnabled,
        UseFullscreen,
        EnableVsync,
        ShowCape,
        Touchscreen,
        ChatScale,
        ChatWidth,
        ChatHeightFocused,
        ChatHeightUnfocused,
        MipmapLevels,
        AnisotropicFiltering,
        ForceUnicodeFont,
        FogFancy,
        FogStart,
        MipmapType,
        LoadFar,
        PreloadedChunks,
        SmoothFps,
        Clouds,
        CloudHeight,
        Trees,
        Grass,
        Rain,
        Water,
        AnimatedWater,
        AnimatedLava,
        AnimatedFire,
        AnimatedPortal,
        AoLevel,
        Lagometer,
        ShowFps,
        AutosaveTicks,
        BetterGrass,
        AnimatedRedstone,
        AnimatedExplosion,
        AnimatedFlame,
        AnimatedSmoke,
        Weather,
        Sky,
        Stars,
        SunMoon,
        Vignette,
        ChunkUpdates,
        ChunkUpdatesDynamic,
        Time,
        ClearWater,
        SmoothWorld,
        DepthFog,
        VoidParticles,
        WaterParticles,
        RainSplash,
        PortalParticles,
        PotionParticles,
        Profiler,
        DrippingWaterLava,
        BetterSnow,
        FullscreenMode,
        AnimatedTerrain,
        AnimatedItems,
        SwampColors,
        RandomMobs,
        SmoothBiomes,
        CustomFonts,
        CustomColors,
        ShowCapes,
        ConnectedTextures,
        AaLevel,
        AnimatedTextures,
        NaturalTextures,
        ChunkLoading,
        HeldItemTooltips,
        DroppedItems,
        LazyChunkLoading,
        CustomSky,
        FastMath,
        FastRender,
        TranslucentBlocks,
        DynamicFov,
        DynamicLights,
    ]
};

impl GameSettings {
    /// `getOptionFloatValue`.
    pub fn float_value(&self, o: Opt) -> f32 {
        use Opt::*;
        match o {
            CloudHeight => self.of_float("ofCloudsHeight"),
            AoLevel => self.of_float("ofAoLevel"),
            MipmapType => self.of_int("ofMipmapType") as f32,
            FramerateLimit => {
                if self.max_fps as f32 == FRAMERATE_MAX && self.vsync {
                    0.0
                } else {
                    self.max_fps as f32
                }
            }
            Fov => self.fov,
            Gamma => self.gamma,
            Saturation => self.saturation,
            Sensitivity => self.mouse_sensitivity,
            ChatOpacity => self.chat_opacity,
            ChatHeightFocused => self.chat_height_focused,
            ChatHeightUnfocused => self.chat_height_unfocused,
            ChatScale => self.chat_scale,
            ChatWidth => self.chat_width,
            AnisotropicFiltering => self.anisotropic_filtering as f32,
            MipmapLevels => self.mipmap_levels as f32,
            RenderDistance => self.render_distance as f32,
            _ => 0.0,
        }
    }

    /// `setOptionFloatValue`.
    pub fn set_float(&mut self, o: Opt, v: f32) {
        use Opt::*;
        match o {
            CloudHeight => self.set_of("ofCloudsHeight", OfVal::Float(v)),
            AoLevel => self.set_of("ofAoLevel", OfVal::Float(v)),
            MipmapType => self.set_of("ofMipmapType", OfVal::Int((v as i32).clamp(0, 3))),
            Sensitivity => self.mouse_sensitivity = v,
            Fov => self.fov = v,
            Gamma => self.gamma = v,
            Saturation => self.saturation = v,
            FramerateLimit => {
                self.max_fps = v as u32;
                self.vsync = false;
                if v as i32 <= 0 {
                    self.max_fps = FRAMERATE_MAX as u32;
                    self.vsync = true;
                }
            }
            ChatOpacity => self.chat_opacity = v,
            ChatHeightFocused => self.chat_height_focused = v,
            ChatHeightUnfocused => self.chat_height_unfocused = v,
            ChatWidth => self.chat_width = v,
            ChatScale => self.chat_scale = v,
            AnisotropicFiltering => self.anisotropic_filtering = v as u32,
            MipmapLevels => self.mipmap_levels = v as u32,
            RenderDistance => self.render_distance = v as u32,
            _ => {}
        }
    }

    /// `getOptionOrdinalValue`.
    pub fn bool_value(&self, o: Opt) -> bool {
        use Opt::*;
        match o {
            InvertMouse => self.invert_mouse,
            ViewBobbing => self.view_bobbing,
            Anaglyph => self.anaglyph,
            AdvancedOpengl => self.advanced_opengl,
            FboEnable => self.fbo_enable,
            RenderClouds => self.clouds,
            ChatColor => self.chat_colors,
            ChatLinks => self.chat_links,
            ChatLinksPrompt => self.chat_links_prompt,
            SnooperEnabled => self.snooper_enabled,
            UseFullscreen => self.fullscreen,
            EnableVsync => self.vsync,
            ShowCape => self.show_cape,
            Touchscreen => self.touchscreen,
            ForceUnicodeFont => self.force_unicode_font,
            _ => false,
        }
    }

    /// `setOptionValue`: toggle or step a non-float option by `dir`
    /// (1, or −1 for a right click on the GUI scale button).
    pub fn cycle(&mut self, o: Opt, dir: i32) {
        use Opt::*;
        let step = |v: u32, n: u32| (v as i32 + dir).rem_euclid(n as i32) as u32;
        match o {
            InvertMouse => self.invert_mouse ^= true,
            GuiScale => self.gui_scale = (self.gui_scale as i32 + dir) as u32 & 3,
            Particles => self.particles = step(self.particles, 3),
            ViewBobbing => self.view_bobbing ^= true,
            RenderClouds => self.clouds ^= true,
            ForceUnicodeFont => self.force_unicode_font ^= true,
            // Without the OptiFine occlusion query support check, the
            // option behaves as the plain vanilla toggle.
            AdvancedOpengl => self.advanced_opengl ^= true,
            FboEnable => self.fbo_enable ^= true,
            Anaglyph => self.anaglyph ^= true,
            Difficulty => self.difficulty = (self.difficulty as i32 + dir) as u32 & 3,
            Graphics => self.fancy_graphics ^= true,
            AmbientOcclusion => self.ambient_occlusion = step(self.ambient_occlusion, 3),
            ChatVisibility => self.chat_visibility = step(self.chat_visibility, 3),
            ChatColor => self.chat_colors ^= true,
            ChatLinks => self.chat_links ^= true,
            ChatLinksPrompt => self.chat_links_prompt ^= true,
            SnooperEnabled => self.snooper_enabled ^= true,
            ShowCape => self.show_cape ^= true,
            Touchscreen => self.touchscreen ^= true,
            UseFullscreen => self.fullscreen ^= true,
            EnableVsync => self.vsync ^= true,
            LoadFar => self.toggle_of("ofLoadFar"),
            SmoothFps => self.toggle_of("ofSmoothFps"),
            AnimatedFire => self.toggle_of("ofAnimatedFire"),
            AnimatedPortal => self.toggle_of("ofAnimatedPortal"),
            AnimatedRedstone => self.toggle_of("ofAnimatedRedstone"),
            AnimatedExplosion => self.toggle_of("ofAnimatedExplosion"),
            AnimatedFlame => self.toggle_of("ofAnimatedFlame"),
            AnimatedSmoke => self.toggle_of("ofAnimatedSmoke"),
            VoidParticles => self.toggle_of("ofVoidParticles"),
            WaterParticles => self.toggle_of("ofWaterParticles"),
            PortalParticles => self.toggle_of("ofPortalParticles"),
            PotionParticles => self.toggle_of("ofPotionParticles"),
            DrippingWaterLava => self.toggle_of("ofDrippingWaterLava"),
            AnimatedTerrain => self.toggle_of("ofAnimatedTerrain"),
            AnimatedTextures => self.toggle_of("ofAnimatedTextures"),
            AnimatedItems => self.toggle_of("ofAnimatedItems"),
            RainSplash => self.toggle_of("ofRainSplash"),
            Lagometer => self.toggle_of("ofLagometer"),
            ShowFps => self.toggle_of("ofShowFps"),
            Weather => self.toggle_of("ofWeather"),
            Sky => self.toggle_of("ofSky"),
            Stars => self.toggle_of("ofStars"),
            SunMoon => self.toggle_of("ofSunMoon"),
            ChunkUpdatesDynamic => self.toggle_of("ofChunkUpdatesDynamic"),
            ClearWater => self.toggle_of("ofClearWater"),
            DepthFog => self.toggle_of("ofDepthFog"),
            Profiler => self.toggle_of("ofProfiler"),
            BetterSnow => self.toggle_of("ofBetterSnow"),
            SwampColors => self.toggle_of("ofSwampColors"),
            RandomMobs => self.toggle_of("ofRandomMobs"),
            SmoothBiomes => self.toggle_of("ofSmoothBiomes"),
            CustomFonts => self.toggle_of("ofCustomFonts"),
            CustomColors => self.toggle_of("ofCustomColors"),
            CustomSky => self.toggle_of("ofCustomSky"),
            ShowCapes => self.toggle_of("ofShowCapes"),
            NaturalTextures => self.toggle_of("ofNaturalTextures"),
            FastMath => self.toggle_of("ofFastMath"),
            FastRender => self.toggle_of("ofFastRender"),
            DynamicFov => self.toggle_of("ofDynamicFov"),
            // Forced off unless `Config.isSingleProcessor()`.
            SmoothWorld | LazyChunkLoading => {
                let key = if o == SmoothWorld {
                    "ofSmoothWorld"
                } else {
                    "ofLazyChunkLoading"
                };
                let v = !self.of_bool(key) && of_options::single_processor();
                self.set_of(key, OfVal::Bool(v));
            }
            HeldItemTooltips => self.held_item_tooltips ^= true,
            DynamicLights => {
                let cur = self.of_int("ofDynamicLights");
                let i = OF_DYNAMIC_LIGHTS.iter().position(|v| *v as i32 == cur);
                let next = match i {
                    Some(i) if i + 1 < OF_DYNAMIC_LIGHTS.len() => OF_DYNAMIC_LIGHTS[i + 1],
                    _ => OF_DYNAMIC_LIGHTS[0],
                };
                self.set_of("ofDynamicLights", OfVal::Int(next as i32));
            }
            FogFancy => {
                let next = match self.of_int("ofFogType") {
                    // `Config.isFancyFogAvailable()`: the wgpu fog shader can
                    // always do range-based fog, so FANCY is never skipped.
                    1 => 2,
                    2 => 3,
                    _ => 1,
                };
                self.set_of("ofFogType", OfVal::Int(next));
            }
            FogStart => {
                let mut v = self.of_float("ofFogStart") + 0.2;
                if v > 0.81 {
                    v = 0.2;
                }
                self.set_of("ofFogStart", OfVal::Float(v));
            }
            PreloadedChunks => self.step_of("ofPreloadedChunks", 2, 8, 0),
            Clouds => self.step_of("ofClouds", 1, 3, 0),
            Trees => self.step_of("ofTrees", 1, 2, 0),
            Grass => self.step_of("ofGrass", 1, 2, 0),
            DroppedItems => self.step_of("ofDroppedItems", 1, 2, 0),
            Rain => self.step_of("ofRain", 1, 3, 0),
            Water => self.step_of("ofWater", 1, 2, 0),
            Vignette => self.step_of("ofVignette", 1, 2, 0),
            Time => self.step_of("ofTime", 1, 3, 0),
            ChunkUpdates => self.step_of("ofChunkUpdates", 1, 5, 1),
            BetterGrass => self.step_of("ofBetterGrass", 1, 3, 1),
            ConnectedTextures => self.step_of("ofConnectedTextures", 1, 3, 1),
            AnimatedWater | AnimatedLava => {
                let key = if o == AnimatedWater {
                    "ofAnimatedWater"
                } else {
                    "ofAnimatedLava"
                };
                // ON → OFF → ON: "dynamic" (1) is skipped.
                let mut v = self.of_int(key) + 1;
                if v == 1 {
                    v += 1;
                }
                if v > 2 {
                    v = 0;
                }
                self.set_of(key, OfVal::Int(v));
            }
            AutosaveTicks => {
                let mut v = self.of_int("ofAutoSaveTicks") * 10;
                if v > 40000 {
                    v = 40;
                }
                self.set_of("ofAutoSaveTicks", OfVal::Int(v));
            }
            AaLevel => self.set_of("ofAaLevel", OfVal::Int(0)),
            TranslucentBlocks => {
                let v = if self.of_int("ofTranslucentBlocks") == 1 {
                    2
                } else {
                    1
                };
                self.set_of("ofTranslucentBlocks", OfVal::Int(v));
            }
            FullscreenMode => {
                let modes = of_options::display_modes();
                let cur = &self.of_fullscreen_mode;
                self.of_fullscreen_mode = if cur == "Default" {
                    modes.first().cloned().unwrap_or_else(|| "Default".into())
                } else {
                    match modes.iter().position(|m| m == cur) {
                        Some(i) if i + 1 < modes.len() => modes[i + 1].clone(),
                        _ => "Default".into(),
                    }
                };
            }
            // GuiVideoSettings returns before acting on CHUNK_LOADING.
            ChunkLoading => {}
            _ => {}
        }
    }

    fn toggle_of(&mut self, key: &str) {
        let v = !self.of_bool(key);
        self.set_of(key, OfVal::Bool(v));
    }

    /// `++v; if (v > max) v = reset` (with `by` for steps of two).
    fn step_of(&mut self, key: &str, by: i32, max: i32, reset: i32) {
        let mut v = self.of_int(key) + by;
        if v > max {
            v = reset;
        }
        self.set_of(key, OfVal::Int(v));
    }

    /// `getKeyBinding`: the button label, e.g. "FOV: Normal".
    pub fn label(&self, o: Opt, i18n: &I18n) -> String {
        use Opt::*;
        let p = format!("{}: ", i18n.tr(o.key()));
        let tr = |k: &str| i18n.tr(k);
        let on_off = |b: bool| p.clone() + &tr(if b { ON } else { OFF });
        match o {
            RenderDistance => {
                let n = self.float_value(o) as i32;
                let (key, base) = match n {
                    32.. => ("of.options.renderDistance.extreme", 32),
                    16.. => ("options.renderDistance.far", 16),
                    8.. => ("options.renderDistance.normal", 8),
                    4.. => ("options.renderDistance.short", 4),
                    _ => ("options.renderDistance.tiny", 2),
                };
                let mut d = i18n.tr(key);
                if self.render_distance as i32 - base > 0 {
                    d.push('+');
                }
                format!("{p}{n} {d}")
            }
            AdvancedOpengl => {
                // `ofOcclusionFancy` is never set without OptiFine's
                // occlusion support, so ON reads "Fast".
                if self.advanced_opengl {
                    p + &i18n.tr("options.graphics.fast")
                } else {
                    p + &i18n.tr("options.off")
                }
            }
            LoadFar => on_off(self.of_bool("ofLoadFar")),
            SmoothFps => on_off(self.of_bool("ofSmoothFps")),
            AnimatedFire => on_off(self.of_bool("ofAnimatedFire")),
            AnimatedPortal => on_off(self.of_bool("ofAnimatedPortal")),
            AnimatedRedstone => on_off(self.of_bool("ofAnimatedRedstone")),
            AnimatedExplosion => on_off(self.of_bool("ofAnimatedExplosion")),
            AnimatedFlame => on_off(self.of_bool("ofAnimatedFlame")),
            AnimatedSmoke => on_off(self.of_bool("ofAnimatedSmoke")),
            VoidParticles => on_off(self.of_bool("ofVoidParticles")),
            WaterParticles => on_off(self.of_bool("ofWaterParticles")),
            PortalParticles => on_off(self.of_bool("ofPortalParticles")),
            PotionParticles => on_off(self.of_bool("ofPotionParticles")),
            DrippingWaterLava => on_off(self.of_bool("ofDrippingWaterLava")),
            AnimatedTerrain => on_off(self.of_bool("ofAnimatedTerrain")),
            AnimatedTextures => on_off(self.of_bool("ofAnimatedTextures")),
            AnimatedItems => on_off(self.of_bool("ofAnimatedItems")),
            RainSplash => on_off(self.of_bool("ofRainSplash")),
            Lagometer => on_off(self.of_bool("ofLagometer")),
            ShowFps => on_off(self.of_bool("ofShowFps")),
            Weather => on_off(self.of_bool("ofWeather")),
            Sky => on_off(self.of_bool("ofSky")),
            Stars => on_off(self.of_bool("ofStars")),
            SunMoon => on_off(self.of_bool("ofSunMoon")),
            ChunkUpdatesDynamic => on_off(self.of_bool("ofChunkUpdatesDynamic")),
            ClearWater => on_off(self.of_bool("ofClearWater")),
            DepthFog => on_off(self.of_bool("ofDepthFog")),
            Profiler => on_off(self.of_bool("ofProfiler")),
            BetterSnow => on_off(self.of_bool("ofBetterSnow")),
            SwampColors => on_off(self.of_bool("ofSwampColors")),
            RandomMobs => on_off(self.of_bool("ofRandomMobs")),
            SmoothBiomes => on_off(self.of_bool("ofSmoothBiomes")),
            CustomFonts => on_off(self.of_bool("ofCustomFonts")),
            CustomColors => on_off(self.of_bool("ofCustomColors")),
            CustomSky => on_off(self.of_bool("ofCustomSky")),
            ShowCapes => on_off(self.of_bool("ofShowCapes")),
            NaturalTextures => on_off(self.of_bool("ofNaturalTextures")),
            FastMath => on_off(self.of_bool("ofFastMath")),
            FastRender => on_off(self.of_bool("ofFastRender")),
            DynamicFov => on_off(self.of_bool("ofDynamicFov")),
            SmoothWorld => on_off(self.of_bool("ofSmoothWorld")),
            LazyChunkLoading => on_off(self.of_bool("ofLazyChunkLoading")),
            HeldItemTooltips => on_off(self.held_item_tooltips),
            FogFancy => {
                p + &tr(match self.of_int("ofFogType") {
                    1 => FAST,
                    2 => FANCY,
                    _ => OFF,
                })
            }
            FogStart => p + &of_options::java_float(self.of_float("ofFogStart")),
            MipmapType => {
                p + &tr(match self.of_int("ofMipmapType") {
                    1 => "of.options.mipmap.linear",
                    2 => "of.options.mipmap.bilinear",
                    3 => "of.options.mipmap.trilinear",
                    _ => "of.options.mipmap.nearest",
                })
            }
            PreloadedChunks => match self.of_int("ofPreloadedChunks") {
                0 => p + &tr(OFF),
                n => format!("{p}{n}"),
            },
            Clouds | Rain | Water => {
                let key = match o {
                    Clouds => "ofClouds",
                    Rain => "ofRain",
                    _ => "ofWater",
                };
                p + &tr(match self.of_int(key) {
                    1 => FAST,
                    2 => FANCY,
                    3 => OFF,
                    _ => DEFAULT,
                })
            }
            Trees | Grass | DroppedItems | Vignette => {
                let key = match o {
                    Trees => "ofTrees",
                    Grass => "ofGrass",
                    DroppedItems => "ofDroppedItems",
                    _ => "ofVignette",
                };
                p + &tr(match self.of_int(key) {
                    1 => FAST,
                    2 => FANCY,
                    _ => DEFAULT,
                })
            }
            BetterGrass | ConnectedTextures => {
                let key = if o == BetterGrass {
                    "ofBetterGrass"
                } else {
                    "ofConnectedTextures"
                };
                p + &tr(match self.of_int(key) {
                    1 => FAST,
                    2 => FANCY,
                    _ => OFF,
                })
            }
            AnimatedWater | AnimatedLava => {
                let key = if o == AnimatedWater {
                    "ofAnimatedWater"
                } else {
                    "ofAnimatedLava"
                };
                p + &tr(match self.of_int(key) {
                    1 => "of.options.animation.dynamic",
                    2 => OFF,
                    _ => ON,
                })
            }
            AutosaveTicks => {
                let t = self.of_int("ofAutoSaveTicks");
                p + &tr(match t {
                    i32::MIN..=40 => "of.options.save.default",
                    41..=400 => "of.options.save.20s",
                    401..=4000 => "of.options.save.3min",
                    _ => "of.options.save.30min",
                })
            }
            ChunkUpdates => format!("{p}{}", self.of_int("ofChunkUpdates")),
            Time => {
                p + &tr(match self.of_int("ofTime") {
                    1 => "of.options.time.dayOnly",
                    3 => "of.options.time.nightOnly",
                    _ => DEFAULT,
                })
            }
            AaLevel => match self.of_int("ofAaLevel") {
                0 => p + &tr(OFF),
                n => format!("{p}{n}"),
            },
            TranslucentBlocks => {
                p + &tr(if self.of_int("ofTranslucentBlocks") == 1 {
                    FAST
                } else {
                    FANCY
                })
            }
            FullscreenMode => {
                if self.of_fullscreen_mode == "Default" {
                    p + &tr(DEFAULT)
                } else {
                    p + &self.of_fullscreen_mode
                }
            }
            ChunkLoading => {
                p + match self.of_int("ofChunkLoading") {
                    1 => "Smooth",
                    2 => "Multi-Core",
                    _ => "Default",
                }
            }
            DynamicLights => {
                let cur = self.of_int("ofDynamicLights");
                let i = OF_DYNAMIC_LIGHTS
                    .iter()
                    .position(|v| *v as i32 == cur)
                    .map_or(0, |i| i as u32);
                p + &translation(i18n, &KEYS_DYNAMIC_LIGHTS, i)
            }
            FramerateLimit => {
                let v = self.float_value(o);
                if v == 0.0 {
                    p + &i18n.tr("of.options.framerateLimit.vsync")
                } else if v == FRAMERATE_MAX {
                    p + &i18n.tr("options.framerateLimit.max")
                } else {
                    format!("{p}{} fps", v as i32)
                }
            }
            _ if o.is_float() => {
                let v = self.float_value(o);
                let t = o.normalize(v);
                match o {
                    Sensitivity if t == 0.0 => p + &i18n.tr("options.sensitivity.min"),
                    Sensitivity if t == 1.0 => p + &i18n.tr("options.sensitivity.max"),
                    Sensitivity => format!("{p}{}%", (t * 200.0) as i32),
                    Fov if v == 70.0 => p + &i18n.tr("options.fov.min"),
                    Fov if v == 110.0 => p + &i18n.tr("options.fov.max"),
                    Fov => format!("{p}{}", v as i32),
                    Gamma if t == 0.0 => p + &i18n.tr("options.gamma.min"),
                    Gamma if t == 1.0 => p + &i18n.tr("options.gamma.max"),
                    Gamma => format!("{p}+{}%", (t * 100.0) as i32),
                    Saturation => format!("{p}{}%", (t * 400.0) as i32),
                    ChatOpacity => format!("{p}{}%", (t * 90.0 + 10.0) as i32),
                    ChatHeightUnfocused | ChatHeightFocused => {
                        format!("{p}{}px", chat_height_px(t))
                    }
                    ChatWidth => format!("{p}{}px", chat_width_px(t)),
                    AnisotropicFiltering if v == 1.0 => p + &i18n.tr("options.off"),
                    AnisotropicFiltering | MipmapLevels if v != 0.0 => format!("{p}{}", v as i32),
                    MipmapLevels => p + &i18n.tr("options.off"),
                    _ if t == 0.0 => p + &i18n.tr("options.off"),
                    _ => format!("{p}{}%", (t * 100.0) as i32),
                }
            }
            _ if o.kind() == Kind::Bool => on_off(self.bool_value(o)),
            Difficulty => p + &translation(i18n, &DIFFICULTIES, self.difficulty),
            GuiScale => p + &translation(i18n, &GUISCALES, self.gui_scale),
            ChatVisibility => p + &translation(i18n, &CHAT_VISIBILITY, self.chat_visibility),
            Particles => p + &translation(i18n, &PARTICLES, self.particles),
            AmbientOcclusion => p + &translation(i18n, &AMBIENT_OCCLUSIONS, self.ambient_occlusion),
            Graphics => {
                p + &i18n.tr(if self.fancy_graphics {
                    "options.graphics.fancy"
                } else {
                    "options.graphics.fast"
                })
            }
            _ => p,
        }
    }
}

/// `SoundCategory`, in declaration order: (options key, `soundCategory.*`
/// translation suffix).
pub const SOUND_CATEGORIES: [&str; 9] = [
    "master", "music", "record", "weather", "block", "hostile", "neutral", "player", "ambient",
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn en() -> I18n {
        let mut m = HashMap::new();
        crate::i18n::parse_lang(
            "options.fov=FOV\noptions.fov.min=Normal\noptions.fov.max=Quake Pro\noptions.on=ON\noptions.off=OFF\n\
             options.renderDistance=Render Distance\noptions.renderDistance.far=Far\noptions.renderDistance.normal=Normal\n\
             options.difficulty=Difficulty\noptions.difficulty.hard=Hard\noptions.difficulty.peaceful=Peaceful\n\
             options.guiScale=GUI Scale\noptions.guiScale.auto=Auto\noptions.guiScale.large=Large\n\
             options.framerateLimit=Max Framerate\noptions.framerateLimit.max=Unlimited\n\
             options.sensitivity=Sensitivity\noptions.viewBobbing=View Bobbing\n",
            &mut m,
        );
        I18n::from_map(m)
    }

    #[test]
    fn normalisation_matches_java() {
        assert_eq!(Opt::Fov.normalize(70.0), 0.5);
        assert_eq!(Opt::Fov.denormalize(0.5), 70.0);
        assert_eq!(
            Opt::Fov.denormalize(0.503),
            70.0,
            "snapped to whole degrees"
        );
        assert_eq!(Opt::RenderDistance.denormalize(1.0), 32.0);
        assert_eq!(Opt::FramerateLimit.denormalize(0.5), 130.0);
        assert_eq!(
            Opt::AnisotropicFiltering.denormalize(0.2),
            4.0,
            "power of two"
        );
        assert_eq!(Opt::Sensitivity.denormalize(0.3), 0.3);
    }

    #[test]
    fn labels_match_get_key_binding() {
        let i = en();
        let mut s = GameSettings::default();
        assert_eq!(s.label(Opt::Fov, &i), "FOV: Normal");
        s.set_float(Opt::Fov, 110.0);
        assert_eq!(s.label(Opt::Fov, &i), "FOV: Quake Pro");
        s.set_float(Opt::Fov, 90.0);
        assert_eq!(s.label(Opt::Fov, &i), "FOV: 90");
        assert_eq!(
            s.label(Opt::RenderDistance, &i),
            "Render Distance: 12 Normal+"
        );
        s.render_distance = 16;
        assert_eq!(s.label(Opt::RenderDistance, &i), "Render Distance: 16 Far");
        assert_eq!(
            s.label(Opt::Difficulty, &i),
            "Difficulty: options.difficulty.normal"
        );
        s.cycle(Opt::Difficulty, 1);
        assert_eq!(s.label(Opt::Difficulty, &i), "Difficulty: Hard");
        s.cycle(Opt::Difficulty, 1);
        assert_eq!(
            s.label(Opt::Difficulty, &i),
            "Difficulty: Peaceful",
            "wraps with & 3"
        );
        assert_eq!(s.label(Opt::ViewBobbing, &i), "View Bobbing: ON");
        s.cycle(Opt::GuiScale, -1);
        assert_eq!(s.label(Opt::GuiScale, &i), "GUI Scale: Large");
        assert_eq!(s.label(Opt::Sensitivity, &i), "Sensitivity: 100%");
    }

    #[test]
    fn framerate_zero_means_vsync() {
        let mut s = GameSettings::default();
        s.set_float(Opt::FramerateLimit, 0.0);
        assert!(s.vsync);
        assert_eq!(s.max_fps, 260);
        assert_eq!(s.float_value(Opt::FramerateLimit), 0.0);
        s.set_float(Opt::FramerateLimit, 120.0);
        assert!(!s.vsync);
        assert_eq!(
            s.label(Opt::FramerateLimit, &en()),
            "Max Framerate: 120 fps"
        );
    }

    #[test]
    fn optifine_options_cycle_like_game_settings() {
        let i = I18n::from_map(HashMap::new());
        let mut s = GameSettings::default();
        assert_eq!(
            s.label(Opt::Clouds, &i),
            "of.options.CLOUDS: generator.default"
        );
        for want in [1, 2, 3, 0] {
            s.cycle(Opt::Clouds, 1);
            assert_eq!(s.of_int("ofClouds"), want);
        }
        // Water wraps after Fancy even though Off (3) has a label.
        s.cycle(Opt::Water, 1);
        s.cycle(Opt::Water, 1);
        s.cycle(Opt::Water, 1);
        assert_eq!(s.of_int("ofWater"), 0);
        // Animated water skips "dynamic".
        s.cycle(Opt::AnimatedWater, 1);
        assert_eq!(s.of_int("ofAnimatedWater"), 2);
        s.cycle(Opt::AnimatedWater, 1);
        assert_eq!(s.of_int("ofAnimatedWater"), 0);
        // Autosave: ×10, wrapping to 40.
        assert_eq!(
            s.label(Opt::AutosaveTicks, &i),
            "of.options.AUTOSAVE_TICKS: of.options.save.3min"
        );
        s.cycle(Opt::AutosaveTicks, 1);
        s.cycle(Opt::AutosaveTicks, 1);
        assert_eq!(s.of_int("ofAutoSaveTicks"), 40);
        // Fog start: 0.8 → 0.2 → 0.4.
        s.cycle(Opt::FogStart, 1);
        assert_eq!(s.label(Opt::FogStart, &i), "of.options.FOG_START: 0.2");
        s.cycle(Opt::PreloadedChunks, 1);
        assert_eq!(s.label(Opt::PreloadedChunks, &i), "Preloaded Chunks: 2");
        s.cycle(Opt::ShowFps, 1);
        assert!(s.of_bool("ofShowFps"));
        s.cycle(Opt::ChunkUpdates, 1);
        assert_eq!(s.of_int("ofChunkUpdates"), 2);
        s.cycle(Opt::BetterGrass, 1);
        assert_eq!(s.of_int("ofBetterGrass"), 1, "3 wraps to 1");
    }

    #[test]
    fn aa_slider_does_not_store() {
        let mut s = GameSettings::default();
        s.set_float(Opt::AaLevel, 8.0);
        assert_eq!(s.of_int("ofAaLevel"), 0);
        s.set_float(Opt::MipmapType, 2.0);
        assert_eq!(s.of_int("ofMipmapType"), 2);
    }

    #[test]
    fn ids_round_trip() {
        for o in ALL {
            assert_eq!(Opt::from_id(o.id()), Some(o));
        }
    }
}
