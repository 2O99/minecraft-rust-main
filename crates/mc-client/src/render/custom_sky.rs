//! OptiFine's custom sky (`CustomSky`, `CustomSkyLayer`, `Blender`): the
//! layers resource packs put in `mcpatcher/sky/world<N>/sky<M>.properties`,
//! numbered from 1 with no gap. Each layer is a box 70 out whose six faces
//! are cut from one texture (three across, two down); it fades in and out
//! by the time of day, may turn with the sun about an axis of its own and
//! is blended with the sky under it in one of `Blender`'s ways. They are
//! drawn between the sunrise glow and the sun (`RenderGlobal.renderSky`),
//! and a world with any has no stars.

use super::RenderCtx;
use crate::assets::{Assets, ResourceLocation};
use crate::cb::setting::{parse_java_float, parse_java_int};
use crate::game::Game;
use crate::world_view::WorldId;
use glam::Vec3;
use mc_render::tess::{AlphaTest, TessBlend, TessState};
use mc_render::{Tess, TextureId};
use mc_world::biome::{biome_by_id, biome_or_default, registered_ids};
use mc_world::celestial;
use std::collections::HashMap;
use std::io;

/// `CustomSky.readCustomSkies` looks in `world0` to `world9` …
const WORLDS: usize = 10;
/// … for `sky1` to `sky999` in each.
const LAYERS: u32 = 1000;

/// `CustomSky.worldSkyLayers`: each world's layers (`world0` to the last
/// with any), nothing while Custom Sky is off or no pack has a layer.
#[derive(Debug, Clone, Default)]
pub struct CustomSky {
    worlds: Vec<Vec<SkyLayer>>,
}

impl CustomSky {
    /// `CustomSky.update` with Custom Sky on (`readCustomSkies`): the
    /// layers of the selected packs, a world's stopping at the first number
    /// with no properties file. A layer whose properties are wrong, or
    /// whose texture is in no pack, is left out (with a warning).
    pub fn load(assets: &Assets) -> CustomSky {
        let mut worlds = Vec::new();
        let mut last = None;
        for world in 0..WORLDS {
            let mut layers = Vec::new();
            for n in 1..LAYERS {
                let path = format!("mcpatcher/sky/world{world}/sky{n}.properties");
                let bytes = match assets.read(&format!("minecraft/{path}")) {
                    Ok(bytes) => bytes,
                    Err(e) if e.kind() == io::ErrorKind::NotFound => break,
                    Err(e) => {
                        tracing::warn!("CustomSky: {path}: {e}");
                        continue;
                    }
                };
                // Properties.load(InputStream) reads ISO 8859-1.
                let text: String = bytes.iter().map(|&b| char::from(b)).collect();
                let props: HashMap<String, String> = crate::shaders::parse_properties(&text)
                    .into_iter()
                    .collect();
                let Some(layer) = SkyLayer::read(&props, &path) else {
                    continue;
                };
                if !assets.exists(&layer.texture) {
                    tracing::warn!("CustomSky: Texture not found: {}", layer.texture);
                    continue;
                }
                layers.push(layer);
            }
            if !layers.is_empty() {
                last = Some(world);
            }
            worlds.push(layers);
        }
        match last {
            Some(last) => {
                worlds.truncate(last + 1);
                CustomSky { worlds }
            }
            None => CustomSky::default(),
        }
    }

    /// `CustomSky.getWorldSkyLayers() != null`: some world has layers.
    pub fn is_loaded(&self) -> bool {
        !self.worlds.is_empty()
    }

    /// `CustomSky.hasSkyLayers(world)` for a dimension id.
    pub fn has_layers(&self, dimension: i32) -> bool {
        usize::try_from(dimension)
            .ok()
            .and_then(|d| self.worlds.get(d))
            .is_some_and(|layers| !layers.is_empty())
    }

    /// The textures the layers are drawn with, as [`Assets`] names them,
    /// for loading with the layers (`TextureUtils.getTexture`).
    pub fn textures(&self) -> impl Iterator<Item = &str> {
        self.worlds.iter().flatten().map(|l| l.texture.as_str())
    }

    /// `CustomSky.renderSky`: the layers of `dimension` in their order,
    /// each under its own blend. `t` holds `renderSky`'s matrix (turned
    /// −90° about y); the caller puts back the state the sun is drawn with
    /// (`Blender.clearBlend`).
    pub fn render(
        &mut self,
        t: &mut Tess,
        rc: &mut RenderCtx,
        game: &Game,
        partial: f32,
        dimension: i32,
        base: TessState,
    ) {
        let Some(layers) = usize::try_from(dimension)
            .ok()
            .and_then(|d| self.worlds.get_mut(d))
        else {
            return;
        };
        let rain = game.weather.rain();
        let mut thunder = game.weather.thunder();
        if rain > 0.0 {
            thunder /= rain;
        }
        let e = &game.entity.e;
        let frame = SkyFrame {
            world: game.world.id(),
            world_time: game.sky_time(),
            time_of_day: (game.sky_time() % 24000) as i32,
            celestial_angle: celestial::celestial_angle(game.sky_time(), partial),
            rain,
            thunder,
            biome: biome_or_default(game.world.biome_id(e.pos_x as i32, e.pos_z as i32)).id,
            height: e.pos_y as i32,
            now_ms: rc.now_ms,
        };
        for layer in layers.iter_mut() {
            if !layer.is_active(frame.world, frame.world_time, frame.time_of_day) {
                continue;
            }
            let brightness = layer.brightness(&frame);
            if brightness >= 1.0e-4 {
                let texture = rc.texture(&layer.texture).0;
                layer.draw(t, texture, base, brightness, &frame);
            }
        }
    }
}

/// What a layer is drawn by in one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
struct SkyFrame {
    world: WorldId,
    /// `World.getWorldTime`
    world_time: i64,
    /// `getWorldTime() % 24000`
    time_of_day: i32,
    /// `World.getCelestialAngle(partial)`
    celestial_angle: f32,
    /// `World.getRainStrength(partial)`
    rain: f32,
    /// `getWeightedThunderStrength(partial)` divided by the rain.
    thunder: f32,
    /// The biome at the view entity (`getBiomeGenForCoords((int) posX,
    /// (int) posZ)`), as its id.
    biome: u8,
    /// `(int) posY` of the view entity.
    height: i32,
    /// `System.currentTimeMillis`
    now_ms: i64,
}

/// `Blender`'s ways of putting a layer over the sky.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blend {
    Alpha,
    Add,
    Subtract,
    Multiply,
    Dodge,
    Burn,
    Screen,
    Overlay,
    Replace,
}

impl Blend {
    /// `Blender.parseBlend`: `add` when missing or unknown.
    pub fn parse(s: Option<&str>) -> Blend {
        let Some(s) = s else {
            return Blend::Add;
        };
        match java_trim(&s.to_lowercase()) {
            "alpha" => Blend::Alpha,
            "add" => Blend::Add,
            "subtract" => Blend::Subtract,
            "multiply" => Blend::Multiply,
            "dodge" => Blend::Dodge,
            "burn" => Blend::Burn,
            "screen" => Blend::Screen,
            "overlay" => Blend::Overlay,
            "replace" => Blend::Replace,
            other => {
                tracing::warn!("Unknown blend: {other}");
                Blend::Add
            }
        }
    }

    /// `Blender.setupBlend(blend, brightness)`: the state over `base` and
    /// the colour (`glColor4f`) a layer is drawn with.
    pub fn setup(self, base: TessState, b: f32) -> (TessState, [f32; 4]) {
        let blended = |blend| TessState {
            blend,
            alpha_test: AlphaTest::Off,
            ..base
        };
        match self {
            Blend::Alpha => (blended(TessBlend::Alpha), [1.0, 1.0, 1.0, b]),
            Blend::Add => (blended(TessBlend::Additive), [1.0, 1.0, 1.0, b]),
            Blend::Subtract => (blended(TessBlend::Subtract), [b, b, b, 1.0]),
            Blend::Multiply => (blended(TessBlend::Multiply), [b, b, b, b]),
            Blend::Dodge => (blended(TessBlend::Dodge), [b, b, b, 1.0]),
            Blend::Burn => (blended(TessBlend::Burn), [b, b, b, 1.0]),
            Blend::Screen => (blended(TessBlend::Screen), [b, b, b, 1.0]),
            Blend::Overlay => (blended(TessBlend::Crack), [b, b, b, 1.0]),
            // No blending, and the alpha test on at renderWorld's 0.1.
            Blend::Replace => (
                TessState {
                    blend: TessBlend::None,
                    alpha_test: AlphaTest::Default,
                    ..base
                },
                [1.0, 1.0, 1.0, b],
            ),
        }
    }
}

/// `CustomSkyLayer`
#[derive(Debug, Clone)]
pub struct SkyLayer {
    /// `source`, as [`Assets`] names it.
    pub texture: String,
    /// The fades, as world time (`parseTime`).
    start_fade_in: i32,
    end_fade_in: i32,
    start_fade_out: i32,
    end_fade_out: i32,
    blend: Blend,
    rotate: bool,
    /// Turns per day.
    speed: f32,
    /// The axis it turns about, in `glRotatef`'s order.
    axis: [f32; 3],
    /// The days of each `days_loop` it shows on.
    days: Option<RangeList>,
    days_loop: i32,
    weather_clear: bool,
    weather_rain: bool,
    weather_thunder: bool,
    /// The biomes it shows in, by id.
    biomes: Option<Vec<u8>>,
    /// The heights it shows at.
    heights: Option<RangeList>,
    /// Seconds to fade in or out when the biome or height changes.
    transition: f32,
    smooth_position_brightness: Option<SmoothFloat>,
    last_world: Option<WorldId>,
}

/// `CustomSkyLayer.DEFAULT_AXIS`
const DEFAULT_AXIS: [f32; 3] = [1.0, 0.0, 0.0];

impl SkyLayer {
    /// `new CustomSkyLayer(props, defSource)` then `isValid(path)`: the
    /// layer of the properties file at `path`
    /// (`mcpatcher/sky/world0/sky1.properties`), or `None` (with a
    /// warning) when its fade times do not make a day or its speed or
    /// `daysLoop` is out of range.
    pub fn read(props: &HashMap<String, String>, path: &str) -> Option<SkyLayer> {
        let get = |key: &str| props.get(key).map(String::as_str);
        let default_source = format!("{}.png", path.strip_suffix(".properties").unwrap_or(path));
        let source = get("source").map_or(default_source, str::to_string);
        let (weather_clear, weather_rain, weather_thunder) =
            parse_weather(get("weather").unwrap_or("clear"));
        let mut layer = SkyLayer {
            texture: ResourceLocation::parse(&fix_resource_path(&source, base_path(path)))
                .resource(),
            start_fade_in: parse_time(get("startFadeIn")),
            end_fade_in: parse_time(get("endFadeIn")),
            start_fade_out: parse_time(get("startFadeOut")),
            end_fade_out: parse_time(get("endFadeOut")),
            blend: Blend::parse(get("blend")),
            rotate: parse_boolean(get("rotate"), true),
            speed: parse_float_or(get("speed"), 1.0),
            axis: parse_axis(get("axis")),
            days: RangeList::parse(get("days")),
            days_loop: parse_count(get("daysLoop"), 8),
            weather_clear,
            weather_rain,
            weather_thunder,
            biomes: parse_biomes(get("biomes")),
            heights: RangeList::parse(get("heights")),
            transition: parse_float_or(get("transition"), 1.0),
            smooth_position_brightness: None,
            last_world: None,
        };
        layer.validate().then_some(layer)
    }

    /// `isValid`: the three times it needs (the fade out starting as long
    /// before its end as the fade in takes, when not given) going once
    /// round the day.
    fn validate(&mut self) -> bool {
        if self.start_fade_in < 0 || self.end_fade_in < 0 || self.end_fade_out < 0 {
            tracing::warn!("Invalid times, required are: startFadeIn, endFadeIn and endFadeOut.");
            return false;
        }
        let fade_in = normalize_time(self.end_fade_in - self.start_fade_in);
        if self.start_fade_out < 0 {
            self.start_fade_out = normalize_time(self.end_fade_out - fade_in);
            if time_between(self.start_fade_out, self.start_fade_in, self.end_fade_in) {
                self.start_fade_out = self.end_fade_in;
            }
        }
        let on = normalize_time(self.start_fade_out - self.end_fade_in);
        let fade_out = normalize_time(self.end_fade_out - self.start_fade_out);
        let off = normalize_time(self.start_fade_in - self.end_fade_out);
        let sum = fade_in + on + fade_out + off;
        if sum != 24000 {
            tracing::warn!("Invalid fadeIn/fadeOut times, sum is not 24h: {sum}");
            false
        } else if self.speed < 0.0 {
            tracing::warn!("Invalid speed: {}", self.speed);
            false
        } else if self.days_loop <= 0 {
            tracing::warn!("Invalid daysLoop: {}", self.days_loop);
            false
        } else {
            true
        }
    }

    /// `isActive`: not in its time off, and on one of its days. A new world
    /// starts the position brightness over.
    fn is_active(&mut self, world: WorldId, world_time: i64, time_of_day: i32) -> bool {
        if self.last_world != Some(world) {
            self.last_world = Some(world);
            self.smooth_position_brightness = None;
        }
        if time_between(time_of_day, self.end_fade_out, self.start_fade_in) {
            return false;
        }
        if let Some(days) = &self.days {
            // timeShift is brought up to 0 a loop of days at a time; a loop
            // whose length overflows an int (which Java would add forever)
            // leaves it below 0, on no day.
            let loop_ticks = 24000i32.wrapping_mul(self.days_loop) as i64;
            let mut shift = world_time - self.start_fade_in as i64;
            if shift < 0 && loop_ticks > 0 {
                shift = shift.rem_euclid(loop_ticks);
            }
            let day = (shift / 24000) as i32;
            if !days.contains(day % self.days_loop) {
                return false;
            }
        }
        true
    }

    /// `render`'s brightness: where the view is, the weather and the fades
    /// together, between 0 and 1.
    fn brightness(&mut self, frame: &SkyFrame) -> f32 {
        let position = self.position_brightness(frame);
        let weather = self.weather_brightness(frame.rain, frame.thunder);
        let fade = self.fade_brightness(frame.time_of_day);
        // Config.limit
        (position * weather * fade).clamp(0.0, 1.0)
    }

    /// `getPositionBrightness`: 1 without biomes or heights, else whether
    /// the view is in them, eased over `transition` seconds.
    fn position_brightness(&mut self, frame: &SkyFrame) -> f32 {
        if self.biomes.is_none() && self.heights.is_none() {
            return 1.0;
        }
        let raw = self.position_brightness_raw(frame);
        let transition = self.transition;
        self.smooth_position_brightness
            .get_or_insert_with(|| SmoothFloat::new(raw, transition, frame.now_ms))
            .get(raw, frame.now_ms)
    }

    /// `getPositionBrightnessRaw`
    fn position_brightness_raw(&self, frame: &SkyFrame) -> f32 {
        if self
            .biomes
            .as_ref()
            .is_some_and(|b| !b.contains(&frame.biome))
        {
            return 0.0;
        }
        match &self.heights {
            Some(h) if !h.contains(frame.height) => 0.0,
            _ => 1.0,
        }
    }

    /// `getWeatherBrightness`: the share of the sky's weather the layer
    /// shows in (`rain` is the rain without thunder).
    fn weather_brightness(&self, rain: f32, thunder: f32) -> f32 {
        let mut b = 0.0;
        if self.weather_clear {
            b += 1.0 - rain;
        }
        if self.weather_rain {
            b += rain - thunder;
        }
        if self.weather_thunder {
            b += thunder;
        }
        // NumUtils.limit
        b.clamp(0.0, 1.0)
    }

    /// `getFadeBrightness`: rising through the fade in, 1 until the fade
    /// out, falling through it.
    fn fade_brightness(&self, time_of_day: i32) -> f32 {
        if time_between(time_of_day, self.start_fade_in, self.end_fade_in) {
            let fade = normalize_time(self.end_fade_in - self.start_fade_in);
            let into = normalize_time(time_of_day - self.start_fade_in);
            into as f32 / fade as f32
        } else if time_between(time_of_day, self.end_fade_in, self.start_fade_out) {
            1.0
        } else if time_between(time_of_day, self.start_fade_out, self.end_fade_out) {
            let fade = normalize_time(self.end_fade_out - self.start_fade_out);
            let into = normalize_time(time_of_day - self.start_fade_out);
            1.0 - into as f32 / fade as f32
        } else {
            0.0
        }
    }

    /// How far round a layer whose speed is not whole has turned on the
    /// days before this one.
    fn day_turn(&self, world_time: i64) -> f32 {
        if self.speed == java_round(self.speed) as f32 {
            return 0.0;
        }
        let world_day = (world_time + 18000) / 24000;
        let per_day = (self.speed % 1.0) as f64;
        ((world_day as f64 * per_day) % 1.0) as f32
    }

    /// `render` once the layer is bright enough: the box, turned with the
    /// sun when the layer turns.
    fn draw(
        &self,
        t: &mut Tess,
        texture: TextureId,
        base: TessState,
        brightness: f32,
        frame: &SkyFrame,
    ) {
        t.bind(texture);
        let (state, [r, g, b, a]) = self.blend.setup(base, brightness);
        t.state = state;
        t.set_color(r, g, b, a);
        t.push();
        if self.rotate {
            let turns = self.day_turn(frame.world_time) + frame.celestial_angle * self.speed;
            let [x, y, z] = self.axis;
            t.rotate(360.0 * turns, x, y, z);
        }
        t.rotate(90.0, 1.0, 0.0, 0.0);
        t.rotate(-90.0, 0.0, 0.0, 1.0);
        render_side(t, 4);
        t.push();
        t.rotate(90.0, 1.0, 0.0, 0.0);
        render_side(t, 1);
        t.pop();
        t.push();
        t.rotate(-90.0, 1.0, 0.0, 0.0);
        render_side(t, 0);
        t.pop();
        t.rotate(90.0, 0.0, 0.0, 1.0);
        render_side(t, 5);
        t.rotate(90.0, 0.0, 0.0, 1.0);
        render_side(t, 2);
        t.rotate(90.0, 0.0, 0.0, 1.0);
        render_side(t, 3);
        t.pop();
    }
}

/// `CustomSkyLayer.renderSide`: a face 70 below, showing the `side`th
/// sixth of the texture (three across, two down).
fn render_side(t: &mut Tess, side: i32) {
    let tx = (side % 3) as f64 / 3.0;
    let ty = (side / 3) as f64 / 2.0;
    let (u0, v0) = (tx as f32, ty as f32);
    let (u1, v1) = ((tx + 0.333_333_333_333_333_3) as f32, (ty + 0.5) as f32);
    t.quad(
        [
            Vec3::new(-70.0, -70.0, -70.0),
            Vec3::new(-70.0, -70.0, 70.0),
            Vec3::new(70.0, -70.0, 70.0),
            Vec3::new(70.0, -70.0, -70.0),
        ],
        [[u0, v0], [u0, v1], [u1, v1], [u1, v0]],
    );
}

/// `RangeListInt`: whole numbers in any of some inclusive ranges.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RangeList(Vec<(i32, i32)>);

impl RangeList {
    /// `ConnectedParser.parseRangeListInt`: numbers and `min-max` ranges
    /// split by spaces and commas; `None` when there is no text, or when a
    /// part is not one (with a warning).
    pub fn parse(s: Option<&str>) -> Option<RangeList> {
        let mut ranges = Vec::new();
        for part in tokenize(s?, " ,") {
            ranges.push(parse_range(part)?);
        }
        Some(RangeList(ranges))
    }

    /// `isInRange`
    pub fn contains(&self, v: i32) -> bool {
        self.0.iter().any(|&(lo, hi)| v >= lo && v <= hi)
    }
}

/// `ConnectedParser.parseRangeInt`
fn parse_range(s: &str) -> Option<(i32, i32)> {
    if s.contains('-') {
        let parts: Vec<&str> = tokenize(s, "-").collect();
        let (lo, hi) = match parts[..] {
            [a, b] => (parse_int(a), parse_int(b)),
            _ => (-1, -1),
        };
        if lo < 0 || hi < 0 {
            tracing::warn!("CustomSky: Invalid range: {s}");
            return None;
        }
        Some((lo.min(hi), lo.max(hi)))
    } else {
        let v = parse_int(s);
        if v < 0 {
            tracing::warn!("CustomSky: Invalid integer: {s}");
            return None;
        }
        Some((v, v))
    }
}

/// `SmoothFloat`: a value that follows another, taking `fade_secs` to
/// catch up.
#[derive(Debug, Clone, Copy, PartialEq)]
struct SmoothFloat {
    last: f32,
    fade_secs: f32,
    last_ms: i64,
}

impl SmoothFloat {
    fn new(value: f32, fade_secs: f32, now_ms: i64) -> Self {
        SmoothFloat {
            last: value,
            fade_secs,
            last_ms: now_ms,
        }
    }

    /// `getSmoothValue(value)`
    fn get(&mut self, value: f32, now_ms: i64) -> f32 {
        let secs = (now_ms - self.last_ms) as f32 / 1000.0;
        self.last = smooth(self.last, value, secs, self.fade_secs);
        self.last_ms = now_ms;
        self.last
    }
}

/// `SmoothFloat.getSmoothValue(valPrev, value, timeDeltaSec, timeFadeSec)`
fn smooth(prev: f32, value: f32, secs: f32, fade_secs: f32) -> f32 {
    if secs <= 0.0 {
        return prev;
    }
    let delta = value - prev;
    if fade_secs > 0.0 && secs < fade_secs && delta.abs() > 1.0e-6 {
        let updates = fade_secs / secs;
        let k_corr = 4.61 - 1.0 / (0.13 + updates / 10.0);
        let k = (secs / fade_secs * k_corr).clamp(0.0, 1.0);
        prev + delta * k
    } else {
        value
    }
}

/// `String.trim`: Java counts every character up to the space as blank.
pub(crate) fn java_trim(s: &str) -> &str {
    s.trim_matches(|c: char| c <= ' ')
}

/// `Config.tokenize`: `StringTokenizer`'s tokens, so no empty ones.
fn tokenize<'a>(s: &'a str, delims: &'a str) -> impl Iterator<Item = &'a str> + 'a {
    s.split(move |c: char| delims.contains(c))
        .filter(|t| !t.is_empty())
}

/// `Config.parseInt(s, -1)`
fn parse_int(s: &str) -> i32 {
    parse_java_int(java_trim(s)).unwrap_or(-1)
}

/// `Config.parseFloat(s, Float.MIN_VALUE)` as OptiFine reads it: `None`
/// for text that is not a float, or is `Float.MIN_VALUE` itself.
fn parse_float(s: &str) -> Option<f32> {
    parse_java_float(s).filter(|&v| v != f32::from_bits(1))
}

/// `Math.round(float)`: the nearest `int`, halves up.
fn java_round(v: f32) -> i32 {
    (v as f64 + 0.5).floor() as i32
}

/// `CustomSkyLayer.parseTime`: `hh:mm` on the clock as world time (6:00
/// is 0), or -1.
fn parse_time(s: Option<&str>) -> i32 {
    let Some(s) = s else {
        return -1;
    };
    let parts: Vec<&str> = tokenize(s, ":").collect();
    let [hour, min] = parts[..] else {
        tracing::warn!("Invalid time: {s}");
        return -1;
    };
    let (hour, min) = (parse_int(hour), parse_int(min));
    if !(0..=23).contains(&hour) || !(0..=59).contains(&min) {
        tracing::warn!("Invalid time: {s}");
        return -1;
    }
    let hour = (hour - 6).rem_euclid(24);
    hour * 1000 + (min as f64 / 60.0 * 1000.0) as i32
}

/// `CustomSkyLayer.parseBoolean`: `true` or `false` in any case.
fn parse_boolean(s: Option<&str>, default: bool) -> bool {
    match s.map(str::to_lowercase).as_deref() {
        None => default,
        Some("true") => true,
        Some("false") => false,
        Some(other) => {
            tracing::warn!("Unknown boolean: {other}");
            default
        }
    }
}

/// `CustomSkyLayer.parseFloat`
fn parse_float_or(s: Option<&str>, default: f32) -> f32 {
    let Some(s) = s else {
        return default;
    };
    parse_float(s).unwrap_or_else(|| {
        tracing::warn!("Invalid value: {s}");
        default
    })
}

/// `ConnectedParser.parseInt(s, default)`: a count, the default when it is
/// not one.
fn parse_count(s: Option<&str>, default: i32) -> i32 {
    let Some(s) = s else {
        return default;
    };
    let n = parse_int(s);
    if n < 0 {
        tracing::warn!("CustomSky: Invalid number: {s}");
        return default;
    }
    n
}

/// `CustomSkyLayer.parseAxis`: three numbers from -1 to 1, not all near 0,
/// turned into `glRotatef`'s order (`z, y, -x`); otherwise the default x
/// axis, which is used as it is.
fn parse_axis(s: Option<&str>) -> [f32; 3] {
    let Some(s) = s else {
        return DEFAULT_AXIS;
    };
    let parts: Vec<&str> = tokenize(s, " ").collect();
    if parts.len() != 3 {
        tracing::warn!("Invalid axis: {s}");
        return DEFAULT_AXIS;
    }
    let mut v = [0.0f32; 3];
    for (slot, part) in v.iter_mut().zip(&parts) {
        let Some(f) = parse_float(part) else {
            tracing::warn!("Invalid axis: {s}");
            return DEFAULT_AXIS;
        };
        if !(-1.0..=1.0).contains(&f) {
            tracing::warn!("Invalid axis values: {s}");
            return DEFAULT_AXIS;
        }
        *slot = f;
    }
    let [x, y, z] = v;
    if x * x + y * y + z * z < 1.0e-5 {
        tracing::warn!("Invalid axis values: {s}");
        return DEFAULT_AXIS;
    }
    [z, y, -x]
}

/// `CustomSkyLayer.parseWeatherList`: which of `clear`, `rain` and
/// `thunder` are listed.
fn parse_weather(s: &str) -> (bool, bool, bool) {
    let (mut clear, mut rain, mut thunder) = (false, false, false);
    for token in tokenize(s, " ") {
        match token {
            "clear" => clear = true,
            "rain" => rain = true,
            "thunder" => thunder = true,
            other => tracing::warn!("Unknown weather: {other}"),
        }
    }
    (clear, rain, thunder)
}

/// `ConnectedParser.parseBiomes`: biome names (`biomeName` without its
/// spaces, in any case; `nether` for Hell), or every biome but those after
/// a `!`. The biomes are kept as their ids.
fn parse_biomes(s: Option<&str>) -> Option<Vec<u8>> {
    let s = java_trim(s?);
    let (negative, s) = match s.strip_prefix('!') {
        Some(rest) => (true, rest),
        None => (false, s),
    };
    let mut list = Vec::new();
    for name in tokenize(s, " ") {
        match find_biome(name) {
            Some(id) => list.push(id),
            None => tracing::warn!("CustomSky: Biome not found: {name}"),
        }
    }
    if negative {
        list = registered_ids()
            .map(|i| biome_or_default(i).id)
            .filter(|id| !list.contains(id))
            .collect();
    }
    Some(list)
}

/// `ConnectedParser.findBiome`
fn find_biome(name: &str) -> Option<u8> {
    let name = name.to_lowercase();
    if name == "nether" {
        // BiomeGenBase.hell
        return Some(8);
    }
    registered_ids()
        .filter_map(biome_by_id)
        .find(|b| b.name.replace(' ', "").to_lowercase() == name)
        .map(|b| b.id)
}

/// `CustomSkyLayer.normalizeTime`: into `0..24000`.
fn normalize_time(t: i32) -> i32 {
    t.rem_euclid(24000)
}

/// `CustomSkyLayer.timeBetween`: from `start` to `end` inclusive, round
/// midnight when `end` comes first.
fn time_between(t: i32, start: i32, end: i32) -> bool {
    if start <= end {
        t >= start && t <= end
    } else {
        t >= start || t <= end
    }
}

/// `TextureUtils.fixResourcePath`: `./` is the properties file's folder,
/// `~/` (or a leading `/`) is `mcpatcher/`, and `assets/minecraft/` is
/// dropped.
pub fn fix_resource_path(path: &str, base: &str) -> String {
    if let Some(rest) = path.strip_prefix("assets/minecraft/") {
        return rest.to_string();
    }
    if let Some(rest) = path.strip_prefix("./") {
        let sep = if base.ends_with('/') { "" } else { "/" };
        return format!("{base}{sep}{rest}");
    }
    let path = match path.strip_prefix('/') {
        Some(rest) if rest.starts_with('~') => rest,
        _ => path,
    };
    if let Some(rest) = path.strip_prefix("~/") {
        return format!("mcpatcher/{rest}");
    }
    if let Some(rest) = path.strip_prefix('/') {
        return format!("mcpatcher/{rest}");
    }
    path.to_string()
}

/// `TextureUtils.getBasePath`: the path up to its last `/`.
pub fn base_path(path: &str) -> &str {
    path.rfind('/').map_or("", |i| &path[..i])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resource_packs::PackSource;

    fn props(text: &str) -> HashMap<String, String> {
        crate::shaders::parse_properties(text).into_iter().collect()
    }

    const PATH: &str = "mcpatcher/sky/world0/sky3.properties";

    /// FaZe's starfield: in from 18:30 to 18:45, out until 5:25.
    const STARS: &str = "startFadeIn=18:30\nendFadeIn=18:45\nendFadeOut=5:25\n\
                         blend=add\nrotate=true\naxis=0.0 -0.2 0.0\nsource=./starfield03.png\n";

    #[test]
    fn times_are_read_as_optifine_reads_them() {
        assert_eq!(parse_time(Some("6:00")), 0);
        assert_eq!(parse_time(Some("18:00")), 12000);
        assert_eq!(parse_time(Some("18:45")), 12750);
        // (int) (25 / 60.0 * 1000): the minutes are cut, not rounded.
        assert_eq!(parse_time(Some("5:25")), 23416);
        assert_eq!(parse_time(Some("0:10")), 18166);
        // StringTokenizer skips empty tokens; the parts are trimmed.
        assert_eq!(parse_time(Some("18::00")), 12000);
        assert_eq!(parse_time(Some(" 7 : 30 ")), 1500);
        for bad in ["24:00", "6:60", "6", "6:00:00", "-1:00", "six:00", ""] {
            assert_eq!(parse_time(Some(bad)), -1, "{bad}");
        }
        assert_eq!(parse_time(None), -1);
        // A properties file's \: is a plain colon.
        let p = props("startFadeIn=19\\:20\n");
        assert_eq!(parse_time(p.get("startFadeIn").map(String::as_str)), 13333);
    }

    #[test]
    fn a_layer_fades_in_stays_and_fades_out() {
        let mut l = SkyLayer::read(&props(STARS), PATH).expect("valid");
        assert_eq!(l.texture, "minecraft/mcpatcher/sky/world0/starfield03.png");
        assert_eq!(l.blend, Blend::Add);
        assert!(l.rotate);
        assert_eq!(l.axis, [0.0, -0.2, -0.0]);
        // No startFadeOut: the fade out takes as long as the fade in.
        assert_eq!(
            (
                l.start_fade_in,
                l.end_fade_in,
                l.start_fade_out,
                l.end_fade_out
            ),
            (12500, 12750, 23166, 23416)
        );
        assert_eq!(l.fade_brightness(12500), 0.0);
        assert_eq!(l.fade_brightness(12625), 0.5);
        assert_eq!(l.fade_brightness(18000), 1.0);
        assert_eq!(l.fade_brightness(23291), 0.5);
        assert_eq!(l.fade_brightness(6000), 0.0);
        // Off from the end of the fade out to the start of the fade in.
        let w = WorldId::default();
        assert!(!l.is_active(w, 6000, 6000));
        assert!(!l.is_active(w, 23416, 23416));
        assert!(l.is_active(w, 23415, 23415));
        assert!(l.is_active(w, 24000 * 3 + 18000, 18000));
    }

    #[test]
    fn times_that_do_not_make_a_day_are_refused() {
        // The fade out starts before the fade in ends: twice round.
        let twice = "startFadeIn=6:00\nendFadeIn=18:00\nstartFadeOut=12:00\nendFadeOut=20:00\n";
        assert!(SkyLayer::read(&props(twice), PATH).is_none());
        // endFadeOut is needed.
        assert!(SkyLayer::read(&props("startFadeIn=6:00\nendFadeIn=7:00\n"), PATH).is_none());
        let ok = "startFadeIn=6:00\nendFadeIn=7:00\nendFadeOut=20:00\n";
        assert!(SkyLayer::read(&props(ok), PATH).is_some());
        assert!(SkyLayer::read(&props(&format!("{ok}speed=-1\n")), PATH).is_none());
        assert!(SkyLayer::read(&props(&format!("{ok}daysLoop=0\n")), PATH).is_none());
        // A daysLoop that is not a number is the default 8.
        let l = SkyLayer::read(&props(&format!("{ok}daysLoop=x\n")), PATH).unwrap();
        assert_eq!(l.days_loop, 8);
        // The texture defaults to the properties file's own name.
        assert_eq!(
            SkyLayer::read(&props(ok), PATH).unwrap().texture,
            "minecraft/mcpatcher/sky/world0/sky3.png"
        );
    }

    #[test]
    fn blends_read_and_set_up_as_blender_does() {
        assert_eq!(Blend::parse(None), Blend::Add);
        assert_eq!(Blend::parse(Some(" MULTIPLY ")), Blend::Multiply);
        assert_eq!(Blend::parse(Some("lighten")), Blend::Add);
        assert_eq!(Blend::parse(Some("replace")), Blend::Replace);
        let base = TessState {
            depth_write: false,
            alpha_test: AlphaTest::Off,
            ..TessState::default()
        };
        let (s, c) = Blend::Multiply.setup(base, 0.5);
        assert_eq!(
            (s.blend, s.alpha_test, s.depth_write),
            (TessBlend::Multiply, AlphaTest::Off, false)
        );
        assert_eq!(c, [0.5; 4]);
        let (s, c) = Blend::Add.setup(base, 0.25);
        assert_eq!(s.blend, TessBlend::Additive);
        assert_eq!(c, [1.0, 1.0, 1.0, 0.25]);
        let (s, c) = Blend::Burn.setup(base, 0.25);
        assert_eq!(s.blend, TessBlend::Burn);
        assert_eq!(c, [0.25, 0.25, 0.25, 1.0]);
        assert_eq!(Blend::Overlay.setup(base, 1.0).0.blend, TessBlend::Crack);
        // Replace draws without blending, through the alpha test.
        let (s, c) = Blend::Replace.setup(base, 0.75);
        assert_eq!(
            (s.blend, s.alpha_test),
            (TessBlend::None, AlphaTest::Default)
        );
        assert_eq!(c, [1.0, 1.0, 1.0, 0.75]);
    }

    #[test]
    fn axes_are_turned_into_gl_order() {
        assert_eq!(parse_axis(None), DEFAULT_AXIS);
        assert_eq!(parse_axis(Some("1 0 0")), [0.0, 0.0, -1.0]);
        assert_eq!(parse_axis(Some("-1.0 0.0 -1.0")), [-1.0, 0.0, 1.0]);
        for bad in ["2 0 0", "0 0", "0 0 0", "a b c", "0 0 0.001"] {
            assert_eq!(parse_axis(Some(bad)), DEFAULT_AXIS, "{bad}");
        }
    }

    #[test]
    fn the_weather_takes_its_share() {
        let mut l = SkyLayer::read(&props(STARS), PATH).unwrap();
        // Clear only by default.
        assert_eq!(l.weather_brightness(0.25, 0.0), 0.75);
        l.weather_rain = true;
        assert_eq!(l.weather_brightness(0.5, 0.25), 0.75);
        l.weather_clear = false;
        l.weather_thunder = true;
        assert_eq!(l.weather_brightness(1.0, 1.0), 1.0);
        assert_eq!(parse_weather("rain thunder fog"), (false, true, true));
    }

    #[test]
    fn days_pick_days_of_the_loop() {
        let text = "startFadeIn=6:00\nendFadeIn=7:00\nendFadeOut=20:00\ndays=0,2-3\ndaysLoop=4\n";
        let mut l = SkyLayer::read(&props(text), PATH).unwrap();
        let w = WorldId::default();
        let on = |l: &mut SkyLayer, day: i64| l.is_active(w, day * 24000 + 6000, 6000);
        assert!(on(&mut l, 0));
        assert!(!on(&mut l, 1));
        assert!(on(&mut l, 2));
        assert!(on(&mut l, 3));
        assert!(on(&mut l, 4));
        assert!(!on(&mut l, 5));
        // A range written backwards, and a part that is not a range, which
        // spoils the whole list.
        assert_eq!(RangeList::parse(Some("5-2")), Some(RangeList(vec![(2, 5)])));
        assert_eq!(RangeList::parse(Some("1 x")), None);
        assert_eq!(RangeList::parse(None), None);
    }

    #[test]
    fn biomes_and_heights_ease_the_layer_in_and_out() {
        assert_eq!(find_biome("Plains"), Some(1));
        assert_eq!(find_biome("extremehills"), Some(3));
        assert_eq!(find_biome("NETHER"), Some(8));
        assert_eq!(find_biome("nowhere"), None);
        let all_but_plains = parse_biomes(Some("!plains")).unwrap();
        assert!(!all_but_plains.contains(&1) && all_but_plains.contains(&2));
        let text = "startFadeIn=6:00\nendFadeIn=7:00\nendFadeOut=20:00\n\
                    biomes=plains\nheights=60-80\ntransition=2\n";
        let mut l = SkyLayer::read(&props(text), PATH).unwrap();
        let mut frame = SkyFrame {
            world: WorldId::default(),
            world_time: 12000,
            time_of_day: 12000,
            celestial_angle: 0.5,
            rain: 0.0,
            thunder: 0.0,
            biome: 1,
            height: 70,
            now_ms: 1_000,
        };
        assert_eq!(l.brightness(&frame), 1.0);
        // Out of its heights it eases off over the 2 s transition.
        frame.height = 90;
        frame.now_ms += 100;
        let b = l.brightness(&frame);
        assert!(b > 0.5 && b < 1.0, "{b}");
        frame.now_ms += 3_000;
        assert_eq!(l.brightness(&frame), 0.0);
        // A new world starts over at the raw value.
        frame.world = WorldId::default();
        frame.height = 70;
        assert!(l.is_active(frame.world, 12000, 12000));
        assert_eq!(l.brightness(&frame), 1.0);
    }

    #[test]
    fn smoothing_follows_smooth_float() {
        assert_eq!(smooth(0.0, 1.0, 0.0, 1.0), 0.0);
        assert_eq!(smooth(0.0, 1.0, 2.0, 1.0), 1.0);
        // 10 updates a fade: 0.1 × (4.61 − 1 / (0.13 + 1)).
        let v = smooth(0.0, 1.0, 0.1, 1.0);
        assert!((v - 0.372_504_4).abs() < 1e-6, "{v}");
    }

    #[test]
    fn a_fractional_speed_turns_further_each_day() {
        let text = "startFadeIn=6:00\nendFadeIn=7:00\nendFadeOut=20:00\nspeed=1.25\n";
        let l = SkyLayer::read(&props(text), PATH).unwrap();
        // (worldTime + 18000) / 24000 days, a quarter turn each.
        assert_eq!(l.day_turn(0), 0.0);
        assert_eq!(l.day_turn(6000), 0.25);
        assert_eq!(l.day_turn(6000 + 24000 * 2), 0.75);
        let whole = SkyLayer::read(&props(&text.replace("1.25", "200.0")), PATH).unwrap();
        assert_eq!(whole.day_turn(6000), 0.0);
        assert_eq!(java_round(2.5), 3);
        assert_eq!(java_round(-2.5), -2);
    }

    #[test]
    fn paths_resolve_as_texture_utils_does() {
        let base = "mcpatcher/sky/world0";
        assert_eq!(
            fix_resource_path("./cloud2.png", base),
            "mcpatcher/sky/world0/cloud2.png"
        );
        assert_eq!(fix_resource_path("./a.png", "x/"), "x/a.png");
        assert_eq!(
            fix_resource_path("~/sky/b.png", base),
            "mcpatcher/sky/b.png"
        );
        assert_eq!(fix_resource_path("/~/c.png", base), "mcpatcher/c.png");
        assert_eq!(fix_resource_path("/d.png", base), "mcpatcher/d.png");
        assert_eq!(
            fix_resource_path("assets/minecraft/textures/e.png", base),
            "textures/e.png"
        );
        assert_eq!(fix_resource_path("textures/f.png", base), "textures/f.png");
        assert_eq!(base_path(PATH), base);
        assert_eq!(base_path("sky.properties"), "");
    }

    #[test]
    fn the_box_has_six_faces_cut_from_the_texture() {
        let mut l = SkyLayer::read(&props(STARS), PATH).unwrap();
        l.rotate = false;
        let mut t = Tess::new(854, 480);
        let base = TessState {
            depth_write: false,
            alpha_test: AlphaTest::Off,
            ..TessState::default()
        };
        let frame = SkyFrame {
            world: WorldId::default(),
            world_time: 18000,
            time_of_day: 18000,
            celestial_angle: 0.5,
            rain: 0.0,
            thunder: 0.0,
            biome: 1,
            height: 70,
            now_ms: 0,
        };
        l.draw(&mut t, TextureId::WHITE, base, 1.0, &frame);
        assert_eq!(t.vertices.len(), 6 * 6);
        assert!(
            t.commands
                .iter()
                .all(|c| c.state.blend == TessBlend::Additive && !c.state.depth_write)
        );
        // Every sixth of the texture once: corners at thirds and halves.
        let mut tiles: Vec<(i32, i32)> = t
            .vertices
            .chunks(6)
            .map(|q| {
                let u = q.iter().map(|v| v.uv[0]).fold(f32::MAX, f32::min);
                let v = q.iter().map(|v| v.uv[1]).fold(f32::MAX, f32::min);
                ((u * 3.0).round() as i32, (v * 2.0).round() as i32)
            })
            .collect();
        tiles.sort();
        assert_eq!(tiles, [(0, 0), (0, 1), (1, 0), (1, 1), (2, 0), (2, 1)]);
    }

    fn pack_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("mc-sky-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("minecraft")).unwrap();
        dir
    }

    #[test]
    fn packs_bring_their_layers() {
        let dir = pack_dir("load");
        let mut assets = Assets::new(&dir).unwrap();
        assert!(!CustomSky::load(&assets).is_loaded());
        let pack = dir.join("pack");
        let sky = pack.join("assets/minecraft/mcpatcher/sky/world0");
        std::fs::create_dir_all(&sky).unwrap();
        let day = "startFadeIn=5:00\nendFadeIn=6:00\nendFadeOut=18:00\n";
        // 1: its own sky1.png. 2: bad times. 3: a texture no pack has.
        // 5: after the gap at 4, never read.
        std::fs::write(sky.join("sky1.properties"), day).unwrap();
        std::fs::write(sky.join("sky1.png"), b"png").unwrap();
        std::fs::write(sky.join("sky2.properties"), "startFadeIn=5:00\n").unwrap();
        std::fs::write(
            sky.join("sky3.properties"),
            format!("{day}source=./none.png\n"),
        )
        .unwrap();
        std::fs::write(sky.join("sky5.properties"), day).unwrap();
        std::fs::write(sky.join("sky5.png"), b"png").unwrap();
        assets.set_packs(vec![PackSource::Folder(pack)]);
        let sky = CustomSky::load(&assets);
        assert!(sky.is_loaded());
        assert!(sky.has_layers(0));
        assert!(!sky.has_layers(1) && !sky.has_layers(-1));
        assert_eq!(
            sky.textures().collect::<Vec<_>>(),
            ["minecraft/mcpatcher/sky/world0/sky1.png"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
