//! OptiFine's `optionsof.txt` fields (`GameSettings.of*`), as a table:
//! the key written by `saveOfOptions`, the field's initial value, and the
//! `Config.limit` range `loadOfOptions` clamps it to.
//!
//! The table is in `saveOfOptions` order, so writing it back produces the
//! same file layout as the reference client. `ofRenderDistanceChunks`
//! (stored in `renderDistanceChunks`) and `ofFullscreenMode` (a string) are
//! handled by `GameSettings` itself.

/// A typed `optionsof.txt` value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OfVal {
    Int(i32),
    Bool(bool),
    Float(f32),
}

/// One `optionsof.txt` field.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OfField {
    pub key: &'static str,
    pub default: OfVal,
    /// `Config.limit` bounds on load (infinite when the field is not
    /// clamped).
    pub min: f32,
    pub max: f32,
}

const NO: f32 = f32::INFINITY;

const fn int(key: &'static str, d: i32, min: f32, max: f32) -> OfField {
    OfField {
        key,
        default: OfVal::Int(d),
        min,
        max,
    }
}

const fn boolean(key: &'static str, d: bool) -> OfField {
    OfField {
        key,
        default: OfVal::Bool(d),
        min: -NO,
        max: NO,
    }
}

const fn float(key: &'static str, d: f32, min: f32, max: f32) -> OfField {
    OfField {
        key,
        default: OfVal::Float(d),
        min,
        max,
    }
}

/// The fields in `saveOfOptions` order. `ofSmoothWorld` and
/// `ofLazyChunkLoading` default to `Config.isSingleProcessor()`; see
/// [`default_value`].
pub const FIELDS: [OfField; 66] = [
    int("ofFogType", 1, 1.0, 3.0),
    float("ofFogStart", 0.8, -NO, NO),
    int("ofMipmapType", 0, 0.0, 3.0),
    boolean("ofLoadFar", false),
    int("ofPreloadedChunks", 0, -NO, NO),
    boolean("ofOcclusionFancy", false),
    boolean("ofSmoothFps", false),
    boolean("ofSmoothWorld", false),
    float("ofAoLevel", 1.0, 0.0, 1.0),
    int("ofClouds", 0, 0.0, 3.0),
    float("ofCloudsHeight", 0.0, 0.0, 1.0),
    int("ofTrees", 0, 0.0, 2.0),
    int("ofGrass", 0, 0.0, 2.0),
    int("ofDroppedItems", 0, 0.0, 2.0),
    int("ofRain", 0, 0.0, 3.0),
    int("ofWater", 0, 0.0, 3.0),
    int("ofAnimatedWater", 0, 0.0, 2.0),
    int("ofAnimatedLava", 0, 0.0, 2.0),
    boolean("ofAnimatedFire", true),
    boolean("ofAnimatedPortal", true),
    boolean("ofAnimatedRedstone", true),
    boolean("ofAnimatedExplosion", true),
    boolean("ofAnimatedFlame", true),
    boolean("ofAnimatedSmoke", true),
    boolean("ofVoidParticles", true),
    boolean("ofWaterParticles", true),
    boolean("ofPortalParticles", true),
    boolean("ofPotionParticles", true),
    boolean("ofDrippingWaterLava", true),
    boolean("ofAnimatedTerrain", true),
    boolean("ofAnimatedTextures", true),
    boolean("ofAnimatedItems", true),
    boolean("ofRainSplash", true),
    boolean("ofLagometer", false),
    boolean("ofShowFps", false),
    int("ofAutoSaveTicks", 4000, 40.0, 40000.0),
    int("ofBetterGrass", 3, 1.0, 3.0),
    int("ofConnectedTextures", 2, 1.0, 3.0),
    boolean("ofWeather", true),
    boolean("ofSky", true),
    boolean("ofStars", true),
    boolean("ofSunMoon", true),
    int("ofVignette", 0, 0.0, 2.0),
    int("ofChunkUpdates", 1, 1.0, 5.0),
    int("ofChunkLoading", 0, 0.0, 2.0),
    boolean("ofChunkUpdatesDynamic", false),
    int("ofTime", 0, 0.0, 3.0),
    boolean("ofClearWater", false),
    boolean("ofDepthFog", true),
    int("ofAaLevel", 0, 0.0, 16.0),
    boolean("ofProfiler", false),
    boolean("ofBetterSnow", false),
    boolean("ofSwampColors", true),
    boolean("ofRandomMobs", true),
    boolean("ofSmoothBiomes", true),
    boolean("ofCustomFonts", true),
    boolean("ofCustomColors", true),
    boolean("ofCustomSky", true),
    boolean("ofShowCapes", true),
    boolean("ofNaturalTextures", false),
    boolean("ofLazyChunkLoading", false),
    boolean("ofDynamicFov", true),
    int("ofDynamicLights", 3, 1.0, 3.0),
    boolean("ofFastMath", false),
    boolean("ofFastRender", false),
    int("ofTranslucentBlocks", 2, 1.0, 2.0),
];

/// `Config.isSingleProcessor()`.
pub fn single_processor() -> bool {
    std::thread::available_parallelism().map_or(1, |n| n.get()) <= 1
}

static DISPLAY_MODES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();

/// Record the monitor's modes as `Config.getDisplayModeNames` lists them
/// ("WxH", distinct sizes, smallest first, as `DisplayModeComparator`
/// sorts them). Called once at start-up.
pub fn set_display_modes(mut sizes: Vec<(u32, u32)>) {
    sizes.sort_unstable();
    sizes.dedup();
    let _ = DISPLAY_MODES.set(sizes.iter().map(|(w, h)| format!("{w}x{h}")).collect());
}

/// The modes the FULLSCREEN_MODE button cycles through.
pub fn display_modes() -> &'static [String] {
    DISPLAY_MODES.get().map_or(&[], Vec::as_slice)
}

/// An LWJGL `DisplayMode`: a size in pixels, the bits per pixel and the
/// refresh rate (in millihertz, as the window system reports it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DisplayMode {
    pub width: u32,
    pub height: u32,
    pub bpp: u16,
    pub refresh_mhz: u32,
}

/// `DisplayModeComparator`: by width, height, bits per pixel, then
/// refresh rate.
fn compare_modes(a: &DisplayMode, b: &DisplayMode) -> std::cmp::Ordering {
    (a.width, a.height, a.bpp, a.refresh_mhz).cmp(&(b.width, b.height, b.bpp, b.refresh_mhz))
}

/// `Config.getDisplayModes`: for each size the display offers, its mode
/// with the desktop's bits per pixel and refresh rate (the largest mode of
/// that size otherwise), smallest size first.
pub fn fullscreen_modes(available: &[DisplayMode], desktop: DisplayMode) -> Vec<DisplayMode> {
    let mut sizes: Vec<(u32, u32)> = available.iter().map(|m| (m.width, m.height)).collect();
    sizes.sort_unstable();
    sizes.dedup();
    let mut modes: Vec<DisplayMode> = sizes
        .into_iter()
        .filter_map(|(w, h)| {
            let mut same: Vec<DisplayMode> = available
                .iter()
                .copied()
                .filter(|m| m.width == w && m.height == h)
                .collect();
            same.iter()
                .copied()
                .find(|m| m.bpp == desktop.bpp && m.refresh_mhz == desktop.refresh_mhz)
                .or_else(|| {
                    same.sort_by(compare_modes);
                    same.last().copied()
                })
        })
        .collect();
    modes.sort_by(compare_modes);
    modes
}

/// `Config.getFullscreenDimension`: the size `ofFullscreenMode` names
/// (tokens split on spaces and `x`), the desktop's for "Default" or a name
/// with fewer than two tokens; a token that is not a number is -1.
pub fn fullscreen_dimension(of_fullscreen_mode: &str, desktop: DisplayMode) -> (i32, i32) {
    let desktop_size = (desktop.width as i32, desktop.height as i32);
    if of_fullscreen_mode == "Default" {
        return desktop_size;
    }
    let tokens: Vec<&str> = of_fullscreen_mode
        .split([' ', 'x'])
        .filter(|t| !t.is_empty())
        .collect();
    if tokens.len() < 2 {
        return desktop_size;
    }
    let int = |t: &str| t.trim().parse::<i32>().unwrap_or(-1);
    (int(tokens[0]), int(tokens[1]))
}

/// The mode a fullscreen display ends up in: `Minecraft.updateDisplayMode`
/// sets the desktop's, then OptiFine's `Config.checkDisplayMode` switches
/// to `getDisplayMode(getFullscreenDimension())` when the size differs:
/// the listed mode of that size, else the desktop's.
pub fn fullscreen_mode(
    available: &[DisplayMode],
    desktop: DisplayMode,
    of_fullscreen_mode: &str,
) -> DisplayMode {
    let (w, h) = fullscreen_dimension(of_fullscreen_mode, desktop);
    if (w, h) == (desktop.width as i32, desktop.height as i32) {
        return desktop;
    }
    fullscreen_modes(available, desktop)
        .into_iter()
        .find(|m| (m.width as i32, m.height as i32) == (w, h))
        .unwrap_or(desktop)
}

pub fn field(key: &str) -> Option<&'static OfField> {
    FIELDS.iter().find(|f| f.key == key)
}

/// The value a fresh `GameSettings` (and `resetSettings`) gives a field.
pub fn default_value(f: &OfField) -> OfVal {
    match f.key {
        "ofSmoothWorld" | "ofLazyChunkLoading" => OfVal::Bool(single_processor()),
        _ => f.default,
    }
}

/// Parse one `optionsof.txt` value as `loadOfOptions` does: integers and
/// floats must parse (a bad line is skipped), booleans use
/// `Boolean.valueOf` (anything but "true" is false), then clamp.
pub fn parse(f: &OfField, v: &str) -> Option<OfVal> {
    Some(match f.default {
        OfVal::Int(_) => {
            let x: i32 = v.trim().parse().ok()?;
            OfVal::Int((x as f32).clamp(f.min, f.max) as i32)
        }
        OfVal::Float(_) => {
            let x: f32 = v.trim().parse().ok()?;
            OfVal::Float(x.clamp(f.min, f.max))
        }
        OfVal::Bool(_) => OfVal::Bool(v.trim().eq_ignore_ascii_case("true")),
    })
}

/// Java's `Float.toString` for the values these options hold: always a
/// decimal point (`1.0`, not `1`).
pub fn java_float(v: f32) -> String {
    let s = format!("{v}");
    if s.contains('.') || s.contains('e') || !v.is_finite() {
        s
    } else {
        s + ".0"
    }
}

/// How a value is written back.
pub fn format(v: OfVal) -> String {
    match v {
        OfVal::Int(i) => i.to_string(),
        OfVal::Bool(b) => b.to_string(),
        OfVal::Float(x) => java_float(x),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_unique_and_parse_clamps() {
        let mut keys: Vec<_> = FIELDS.iter().map(|f| f.key).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), FIELDS.len());
        let fog = field("ofFogType").unwrap();
        assert_eq!(parse(fog, "7"), Some(OfVal::Int(3)));
        assert_eq!(
            parse(fog, "x"),
            None,
            "Integer.valueOf throws; line skipped"
        );
        let fps = field("ofShowFps").unwrap();
        assert_eq!(parse(fps, "TRUE"), Some(OfVal::Bool(true)));
        assert_eq!(parse(fps, "yes"), Some(OfVal::Bool(false)));
        let pre = field("ofPreloadedChunks").unwrap();
        assert_eq!(parse(pre, "99"), Some(OfVal::Int(99)), "not clamped");
    }

    #[test]
    fn floats_print_like_java() {
        assert_eq!(java_float(1.0), "1.0");
        assert_eq!(java_float(0.8), "0.8");
        assert_eq!(format(OfVal::Float(0.0)), "0.0");
    }

    #[test]
    fn fullscreen_mode_follows_config_check_display_mode() {
        let m = |width, height, bpp, hz: u32| DisplayMode {
            width,
            height,
            bpp,
            refresh_mhz: hz * 1000,
        };
        let desktop = m(1920, 1080, 32, 144);
        let available = [
            m(1920, 1080, 32, 60),
            m(1920, 1080, 32, 144),
            m(1280, 720, 32, 60),
            m(1280, 720, 16, 144),
            m(1280, 720, 32, 144),
            m(800, 600, 16, 60),
            m(800, 600, 32, 75),
        ];
        // Per size: the desktop's depth and rate, else the largest mode.
        assert_eq!(
            fullscreen_modes(&available, desktop),
            vec![
                m(800, 600, 32, 75),
                m(1280, 720, 32, 144),
                m(1920, 1080, 32, 144)
            ]
        );
        assert_eq!(fullscreen_mode(&available, desktop, "Default"), desktop);
        assert_eq!(
            fullscreen_mode(&available, desktop, "1280x720"),
            m(1280, 720, 32, 144)
        );
        assert_eq!(
            fullscreen_mode(&available, desktop, "800 x 600"),
            m(800, 600, 32, 75)
        );
        // A size the display does not offer, or a name that does not
        // parse: the desktop's mode stays.
        assert_eq!(fullscreen_mode(&available, desktop, "1024x768"), desktop);
        assert_eq!(fullscreen_dimension("axb", desktop), (-1, -1));
        assert_eq!(fullscreen_mode(&available, desktop, "axb"), desktop);
        assert_eq!(fullscreen_dimension("1280", desktop), (1920, 1080));
    }
}
