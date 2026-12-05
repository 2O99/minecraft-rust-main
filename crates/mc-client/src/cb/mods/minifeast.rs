//! MiniFeast, from the 600 Client (`module.impl.minifeast`): when the
//! server announces in the chat where a mini-feast spawned (one point, or
//! the two corners of the area it is in), it predicts the spot from where
//! past mini-feasts were inside their announced areas, points to it on the
//! HUD and prints the prediction in the chat.
//!
//! The prediction is `HybridKnnPredictionModel`: the announced area is
//! compared (its size, diagonal and orientation, normalised) with the past
//! ones, and the spot is the area's centre moved as the nearest past ones
//! were moved from theirs. The past mini-feasts are the 600 Client's four
//! (`SeedData`); it never adds others.

use super::simple::{self, Java, Kind, View};
use crate::cb::anchor::GuiAnchor;
use crate::cb::module::Module;
use crate::cb::setting::{Level, Setting, Settings};
use std::any::Any;
use std::sync::Mutex;

pub const LIST_MODE: &str = "List Mode";
pub const VERTICAL: &str = "Vertical";
pub const HORIZONTAL: &str = "Horizontal";
pub const SHOW_DIRECTION: &str = "Show Direction";
pub const CHAT_MESSAGE: &str = "Chat Message";

// --- The announcement ---------------------------------------------------------

/// `SpawnRegion`: the area announced, by two corners (the same point twice
/// for one announced point).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpawnRegion {
    pub x1: f64,
    pub z1: f64,
    pub x2: f64,
    pub z2: f64,
}

impl SpawnRegion {
    pub fn new(x1: f64, z1: f64, x2: f64, z2: f64) -> Self {
        SpawnRegion { x1, z1, x2, z2 }
    }

    pub fn center(&self) -> (f64, f64) {
        ((self.x1 + self.x2) / 2.0, (self.z1 + self.z2) / 2.0)
    }

    fn width(&self) -> f64 {
        (self.x2 - self.x1).abs()
    }

    fn depth(&self) -> f64 {
        (self.z2 - self.z1).abs()
    }

    fn segment_length(&self) -> f64 {
        (self.x2 - self.x1).hypot(self.z2 - self.z1)
    }

    /// The diagonal's direction, folded into [0, π).
    fn orientation(&self) -> f64 {
        let mut o = (self.z2 - self.z1).atan2(self.x2 - self.x1);
        if o < 0.0 {
            o += std::f64::consts::PI;
        }
        if o >= std::f64::consts::PI {
            o -= std::f64::consts::PI;
        }
        o
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// `MiniFeastChatParser.normalize`: no `§` codes, plain hyphens, single
/// spaces.
fn normalize(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '§'
            && let Some(&n) = chars.peek()
            && "0123456789abcdefklmnorABCDEFKLMNOR".contains(n)
        {
            chars.next();
            continue;
        }
        let c = match c {
            '\u{2010}' | '\u{2011}' | '\u{2012}' | '\u{2013}' | '\u{2014}' | '\u{2212}' => '-',
            c => c,
        };
        out.push(c);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether `chars[i..]` starts with `word` (ASCII, any case).
fn starts_with_ci(chars: &[char], i: usize, word: &str) -> bool {
    let w: Vec<char> = word.chars().collect();
    chars.len() >= i + w.len()
        && chars[i..i + w.len()]
            .iter()
            .zip(&w)
            .all(|(a, b)| a.to_ascii_lowercase() == *b)
}

fn boundary_before(chars: &[char], i: usize) -> bool {
    i == 0 || !is_word(chars[i - 1])
}

fn boundary_after(chars: &[char], i: usize) -> bool {
    i >= chars.len() || !is_word(chars[i])
}

fn skip_spaces(chars: &[char], mut i: usize) -> usize {
    while i < chars.len() && chars[i].is_whitespace() {
        i += 1;
    }
    i
}

/// `\bmini\s*-?\s*(?:feast|festa)\b`, any case.
fn mentions_mini_feast(chars: &[char]) -> bool {
    (0..chars.len()).any(|i| {
        if !boundary_before(chars, i) || !starts_with_ci(chars, i, "mini") {
            return false;
        }
        let mut j = skip_spaces(chars, i + 4);
        if j < chars.len() && chars[j] == '-' {
            j = skip_spaces(chars, j + 1);
        }
        ["feast", "festa"]
            .iter()
            .any(|w| starts_with_ci(chars, j, w) && boundary_after(chars, j + 5))
    })
}

/// Where the first `\b(?:entre|between)\b` ends.
fn after_between(chars: &[char]) -> Option<usize> {
    (0..chars.len()).find_map(|i| {
        if !boundary_before(chars, i) {
            return None;
        }
        ["entre", "between"].iter().find_map(|w| {
            let end = i + w.len();
            (starts_with_ci(chars, i, w) && boundary_after(chars, end)).then_some(end)
        })
    })
}

/// `[+-]?\d+(?:\.\d+)?` at `i`: the number and where it ends.
fn number_at(chars: &[char], i: usize) -> Option<(f64, usize)> {
    let mut j = i;
    if j < chars.len() && (chars[j] == '+' || chars[j] == '-') {
        j += 1;
    }
    let digits = j;
    while j < chars.len() && chars[j].is_ascii_digit() {
        j += 1;
    }
    if j == digits {
        return None;
    }
    if j + 1 < chars.len() && chars[j] == '.' && chars[j + 1].is_ascii_digit() {
        j += 1;
        while j < chars.len() && chars[j].is_ascii_digit() {
            j += 1;
        }
    }
    let text: String = chars[i..j].iter().collect();
    text.parse().ok().map(|v| (v, j))
}

/// `\bX\s*[:=]?\s*(num)\s*[,;/]?\s*Z\s*[:=]?\s*(num)` at `i`, any case.
fn pair_at(chars: &[char], i: usize) -> Option<(f64, f64, usize)> {
    if !boundary_before(chars, i) || !chars[i].eq_ignore_ascii_case(&'x') {
        return None;
    }
    let mut j = skip_spaces(chars, i + 1);
    if j < chars.len() && (chars[j] == ':' || chars[j] == '=') {
        j += 1;
    }
    let (x, end) = number_at(chars, skip_spaces(chars, j))?;
    j = skip_spaces(chars, end);
    if j < chars.len() && matches!(chars[j], ',' | ';' | '/') {
        j += 1;
    }
    j = skip_spaces(chars, j);
    if j >= chars.len() || !chars[j].eq_ignore_ascii_case(&'z') {
        return None;
    }
    j = skip_spaces(chars, j + 1);
    if j < chars.len() && (chars[j] == ':' || chars[j] == '=') {
        j += 1;
    }
    let (z, end) = number_at(chars, skip_spaces(chars, j))?;
    Some((x, z, end))
}

/// `collectPairs`: up to two X/Z pairs, in order.
fn pairs(chars: &[char]) -> Vec<(f64, f64)> {
    let mut found = Vec::new();
    let mut i = 0;
    while found.len() < 2 && i < chars.len() {
        match pair_at(chars, i) {
            Some((x, z, end)) => {
                found.push((x, z));
                i = end;
            }
            None => i += 1,
        }
    }
    found
}

/// `MiniFeastChatParser.parse`: the area a chat line announces a
/// mini-feast in, or `None` for any other line.
pub fn parse(raw: &str) -> Option<SpawnRegion> {
    let chars: Vec<char> = normalize(raw).chars().collect();
    if !mentions_mini_feast(&chars) {
        return None;
    }
    // The pairs after "entre"/"between" first (the area's corners).
    let start = after_between(&chars).unwrap_or(0);
    let mut found = pairs(&chars[start..]);
    if found.is_empty() && start > 0 {
        found = pairs(&chars);
    }
    match found.as_slice() {
        [] => None,
        [(x, z)] => Some(SpawnRegion::new(*x, *z, *x, *z)),
        [(x1, z1), (x2, z2), ..] => Some(SpawnRegion::new(*x1, *z1, *x2, *z2)),
    }
}

// --- The prediction -----------------------------------------------------------

/// `TrainingSample`: a past announced area and where the mini-feast was.
#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    pub id: &'static str,
    pub region: SpawnRegion,
    pub actual_x: f64,
    pub actual_z: f64,
}

impl Sample {
    fn delta(&self) -> (f64, f64) {
        let (cx, cz) = self.region.center();
        (self.actual_x - cx, self.actual_z - cz)
    }

    fn radius(&self) -> f64 {
        let (dx, dz) = self.delta();
        dx.hypot(dz)
    }
}

/// `SeedData.createSamples`.
pub fn seed_samples() -> Vec<Sample> {
    let s = |id, x1, z1, x2, z2, ax, az| Sample {
        id,
        region: SpawnRegion::new(x1, z1, x2, z2),
        actual_x: ax,
        actual_z: az,
    };
    vec![
        s("imported-001", -279.0, -116.0, 97.0, 167.0, -116.0, 29.0),
        s("imported-002", -393.0, -131.0, 46.0, 280.0, -160.0, 55.0),
        s("imported-003", -269.0, 3.0, 38.0, 190.0, -99.0, 123.0),
        s("imported-004", -67.0, -105.0, 252.0, 84.0, 107.0, 8.0),
    ]
}

/// `FeatureNormalizer`'s features: the size, the diagonal and its
/// orientation (doubled, so opposite diagonals agree), and with
/// `include_center` the centre.
fn raw_features(r: &SpawnRegion, include_center: bool) -> Vec<f64> {
    let o = r.orientation();
    let mut v = vec![
        r.width().ln_1p(),
        r.depth().ln_1p(),
        r.segment_length().ln_1p(),
        (2.0 * o).sin(),
        (2.0 * o).cos(),
    ];
    if include_center {
        let (cx, cz) = r.center();
        v.extend([cx, cz]);
    }
    v
}

/// `FeatureNormalizer`: each feature centred on the samples' mean and
/// divided by their standard deviation.
struct Normalizer {
    include_center: bool,
    means: Vec<f64>,
    scales: Vec<f64>,
}

impl Normalizer {
    fn new(samples: &[Sample], include_center: bool) -> Self {
        let n = if include_center { 7 } else { 5 };
        let mut means = vec![0.0; n];
        let mut scales = vec![0.0; n];
        for s in samples {
            for (m, v) in means
                .iter_mut()
                .zip(raw_features(&s.region, include_center))
            {
                *m += v;
            }
        }
        if !samples.is_empty() {
            for m in &mut means {
                *m /= samples.len() as f64;
            }
        }
        for s in samples {
            for (i, v) in raw_features(&s.region, include_center)
                .into_iter()
                .enumerate()
            {
                scales[i] += (v - means[i]).powi(2);
            }
        }
        for sc in &mut scales {
            *sc = if samples.is_empty() {
                1.0
            } else {
                (*sc / samples.len() as f64).sqrt()
            };
            if *sc < 1.0e-6 {
                *sc = 1.0;
            }
        }
        Normalizer {
            include_center,
            means,
            scales,
        }
    }

    fn normalized(&self, r: &SpawnRegion) -> Vec<f64> {
        raw_features(r, self.include_center)
            .into_iter()
            .enumerate()
            .map(|(i, v)| (v - self.means[i]) / self.scales[i])
            .collect()
    }

    /// The centre counts a fifth as much as the shape.
    fn distance(&self, a: &SpawnRegion, b: &SpawnRegion) -> f64 {
        let (a, b) = (self.normalized(a), self.normalized(b));
        a.iter()
            .zip(&b)
            .enumerate()
            .map(|(i, (x, y))| {
                let d = if self.include_center && i >= 5 {
                    (x - y) * 0.2
                } else {
                    x - y
                };
                d * d
            })
            .sum::<f64>()
            .sqrt()
    }
}

fn weight(distance: f64) -> f64 {
    1.0 / (0.05 + distance * distance)
}

fn median(mut v: Vec<f64>) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f64::total_cmp);
    let m = v.len() / 2;
    if v.len() % 2 == 0 {
        (v[m - 1] + v[m]) / 2.0
    } else {
        v[m]
    }
}

fn median_radius(samples: &[Sample]) -> f64 {
    median(samples.iter().map(Sample::radius).collect())
}

fn median_delta(samples: &[Sample], x_axis: bool) -> f64 {
    median(
        samples
            .iter()
            .map(|s| if x_axis { s.delta().0 } else { s.delta().1 })
            .collect(),
    )
}

/// `CorePrediction`: how far from the area's centre, and how much the
/// nearest past ones disagree.
struct Core {
    delta_x: f64,
    delta_z: f64,
    dispersion: f64,
    nearest: f64,
}

/// `HybridKnnPredictionModel.predictCore`.
fn predict_core(query: &SpawnRegion, samples: &[Sample], use_center: bool) -> Core {
    if samples.is_empty() {
        return Core {
            delta_x: 0.0,
            delta_z: 0.0,
            dispersion: 0.0,
            nearest: f64::INFINITY,
        };
    }
    let norm = Normalizer::new(samples, use_center);
    let mut candidates: Vec<(&Sample, f64)> = samples
        .iter()
        .map(|s| (s, norm.distance(query, &s.region)))
        .collect();
    candidates.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.id.cmp(b.0.id)));
    let k = if samples.len() < 8 {
        samples.len().min(3)
    } else {
        ((samples.len() as f64).sqrt().round() as usize).clamp(3, 7)
    };
    let selected = &candidates[..k];
    let (delta_x, delta_z) = if samples.len() < 8 {
        // Few samples: the nearest ones' direction, at the usual distance.
        let (mut ux, mut uz, mut uw) = (0.0, 0.0, 0.0);
        for (s, d) in selected {
            let r = s.radius();
            if r > 1.0e-9 {
                let w = weight(*d);
                let (dx, dz) = s.delta();
                ux += w * dx / r;
                uz += w * dz / r;
                uw += w;
            }
        }
        let len = ux.hypot(uz);
        let coherence = if uw == 0.0 { 0.0 } else { len / uw };
        if coherence >= 0.25 && len > 1.0e-9 {
            let r = median_radius(samples);
            (ux / len * r, uz / len * r)
        } else {
            (median_delta(samples, true), median_delta(samples, false))
        }
    } else {
        let (mut lx, mut lz, mut tw) = (0.0, 0.0, 0.0);
        for (s, d) in selected {
            let w = weight(*d);
            let (dx, dz) = s.delta();
            lx += w * dx;
            lz += w * dz;
            tw += w;
        }
        (
            0.85 * (lx / tw) + 0.15 * median_delta(samples, true),
            0.85 * (lz / tw) + 0.15 * median_delta(samples, false),
        )
    };
    let (mut sum, mut tw) = (0.0, 0.0);
    for (s, d) in selected {
        let w = weight(*d);
        let (dx, dz) = s.delta();
        sum += w * ((dx - delta_x).powi(2) + (dz - delta_z).powi(2));
        tw += w;
    }
    Core {
        delta_x,
        delta_z,
        dispersion: (sum / tw).sqrt(),
        nearest: candidates[0].1,
    }
}

/// Leave-one-out mean error of [`predict_core`] on `samples`.
fn cross_validated_error(samples: &[Sample], use_center: bool) -> f64 {
    if samples.len() < 2 {
        return f64::NAN;
    }
    let mut total = 0.0;
    for held in 0..samples.len() {
        let mut training = samples.to_vec();
        let actual = training.remove(held);
        let p = predict_core(&actual.region, &training, use_center);
        let (cx, cz) = actual.region.center();
        total += (actual.actual_x - (cx + p.delta_x)).hypot(actual.actual_z - (cz + p.delta_z));
    }
    total / samples.len() as f64
}

/// Where the mini-feast is predicted, and how sure (5–95 %).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Prediction {
    pub x: f64,
    pub z: f64,
    pub delta_x: f64,
    pub delta_z: f64,
    pub confidence: f64,
}

/// `Confidence.fromPercent`'s level, as the 600 Client words it.
pub fn confidence_level(percent: f64) -> &'static str {
    if percent < 40.0 {
        "baixa"
    } else if percent < 70.0 {
        "média"
    } else {
        "alta"
    }
}

/// `HybridKnnPredictionModel.predict`.
pub fn predict(region: &SpawnRegion, samples: &[Sample]) -> Prediction {
    let (cx, cz) = region.center();
    if samples.is_empty() {
        return Prediction {
            x: cx,
            z: cz,
            delta_x: 0.0,
            delta_z: 0.0,
            confidence: 5.0,
        };
    }
    // CenterFeaturePolicy: the centre is a feature only with 30 samples
    // or more, and only when it predicts better.
    let geometry_error = cross_validated_error(samples, false);
    let center_error = if samples.len() >= 30 {
        cross_validated_error(samples, true)
    } else {
        f64::NAN
    };
    let use_center = samples.len() >= 30
        && geometry_error.is_finite()
        && center_error.is_finite()
        && center_error <= geometry_error * 0.95;
    let selected_error = if use_center {
        center_error
    } else {
        geometry_error
    };
    let core = predict_core(region, samples, use_center);
    let radius = median_radius(samples).max(1.0);
    let quantity = ((samples.len() as f64).ln_1p() / 51f64.ln()).min(1.0);
    let similarity = (-core.nearest).exp();
    let consistency = 1.0 / (1.0 + core.dispersion / radius);
    let calibration = if selected_error.is_finite() {
        1.0 / (1.0 + selected_error / radius)
    } else {
        0.5
    };
    let percent =
        100.0 * (0.4 * quantity + 0.25 * similarity + 0.2 * consistency + 0.15 * calibration);
    Prediction {
        x: cx + core.delta_x,
        z: cz + core.delta_z,
        delta_x: core.delta_x,
        delta_z: core.delta_z,
        confidence: percent.clamp(5.0, 95.0),
    }
}

// --- The mod --------------------------------------------------------------------

/// The last prediction, for the HUD (kept, as the 600 Client keeps it,
/// until the next announcement).
static PREDICTION: Mutex<Option<Prediction>> = Mutex::new(None);

/// `MiniFeastModule.onChatMessage`: for a chat line announcing a
/// mini-feast while the mod is on, predict the spot, and give the line to
/// print in the chat when "Chat Message" is on.
pub fn on_chat(modules: &[Module], text: &str) -> Option<String> {
    let m = modules
        .iter()
        .find(|m| m.name == super::MINIFEAST && m.enabled)?;
    let region = parse(text)?;
    let p = predict(&region, &seed_samples());
    *PREDICTION.lock().unwrap_or_else(|e| e.into_inner()) = Some(p);
    if !m.settings.bool(CHAT_MESSAGE) {
        return None;
    }
    let from_center = p.delta_x.hypot(p.delta_z);
    Some(format!(
        "§6[MiniFeast] §fPrevisão: §eX {} Z {} §7(~{}m do centro | {}% | confiança {})",
        p.x.round() as i64,
        p.z.round() as i64,
        from_center.round() as i64,
        p.confidence.round() as i64,
        confidence_level(p.confidence),
    ))
}

/// `MiniFeastModule.arrow`: the arrow pointing from where the player looks
/// to the spot.
pub fn arrow(dx: f64, dz: f64, yaw: f32) -> &'static str {
    const ARROWS: [&str; 8] = [
        "\u{2191}", "\u{2197}", "\u{2192}", "\u{2198}", "\u{2193}", "\u{2199}", "\u{2190}",
        "\u{2196}",
    ];
    let bearing = (-dx).atan2(dz).to_degrees() as f32;
    let relative = (bearing - yaw).rem_euclid(360.0);
    ARROWS[((relative / 45.0).round() as usize) % 8]
}

/// `getHudLines`: "--" until a mini-feast is announced.
pub fn lines(s: &Settings, p: Option<Prediction>, pos: [f64; 3], yaw: f32) -> String {
    let (x, z, confidence, direction) = match p {
        Some(p) => {
            let (dx, dz) = (p.x - pos[0], p.z - pos[2]);
            let direction = s
                .bool(SHOW_DIRECTION)
                .then(|| format!("{} {}m", arrow(dx, dz, yaw), dx.hypot(dz).round() as i64));
            (
                (p.x.round() as i64).to_string(),
                (p.z.round() as i64).to_string(),
                format!("{}%", p.confidence.round() as i64),
                direction,
            )
        }
        None => ("--".into(), "--".into(), "--".into(), None),
    };
    if s.str(LIST_MODE) == HORIZONTAL {
        let line = format!("MiniFeast X: {x} Z: {z} ({confidence})");
        return match direction {
            Some(d) => format!("{line} {d}"),
            None => line,
        };
    }
    let mut out = vec![
        "MiniFeast".to_string(),
        format!("X: {x}"),
        format!("Z: {z}"),
        format!("Confiança: {confidence}"),
    ];
    out.extend(direction);
    out.join("\n")
}

/// The MiniFeast mod's own state: none (the prediction is shared).
pub struct MiniFeast;

impl Kind for MiniFeast {
    fn extra_format_settings(&self, m: &mut Module) {
        m.push(
            Setting::choice(LIST_MODE, VERTICAL, &[VERTICAL, HORIZONTAL])
                .desc("Shows the HUD on one line or one value per line.")
                .level(Level::Simple),
        );
        m.push(
            Setting::new(SHOW_DIRECTION, true)
                .desc("Shows an arrow and the distance to the predicted spawn.")
                .level(Level::Simple),
        );
        m.push(
            Setting::new(CHAT_MESSAGE, true)
                .desc("Prints the prediction in chat when a mini-feast is announced.")
                .level(Level::Simple),
        );
    }

    fn default_format(&self) -> &'static str {
        "%VALUE%"
    }

    fn brackets(&self) -> bool {
        false
    }

    fn value(&mut self, s: &Settings, v: &View<'_>) -> Java<Option<String>> {
        if v.player.is_none() {
            return Ok(None);
        }
        let p = *PREDICTION.lock().unwrap_or_else(|e| e.into_inner());
        Ok(Some(lines(s, p, v.info.pos, v.info.yaw)))
    }

    fn label(&mut self, _s: &Settings, _v: &View<'_>) -> Java<String> {
        Ok(String::new())
    }

    fn preview_string(&mut self, s: &Settings, _v: &View<'_>) -> String {
        lines(s, None, [0.0; 3], 0.0)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// The MiniFeast mod: off until turned on, at the left under the
/// coordinates.
pub fn module() -> Module {
    let mut m = simple::module_with_preview(super::MINIFEAST, "MiniFeast", MiniFeast);
    m.description = "Predicts where the announced mini-feast spawned and points to it on the HUD.";
    m.creators = vec!["600 Client"];
    m.set_default_anchor(GuiAnchor::LeftTop);
    m.set_default_translations(2.0, 60.0);
    m.set_default_state(false);
    m.settings.get_mut(simple::STATIC_BACKGROUND_WIDTH).value = false.into();
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn announcements_give_their_area() {
        assert_eq!(
            parse("§6[HG] §fO §eMini Feast §fspawnou entre X: -279 Z: -116 e X: 97 Z: 167"),
            Some(SpawnRegion::new(-279.0, -116.0, 97.0, 167.0))
        );
        assert_eq!(
            parse("A minifeast spawned between X=10, Z=-5 and X=20, Z=5"),
            Some(SpawnRegion::new(10.0, -5.0, 20.0, 5.0))
        );
        assert_eq!(
            parse("mini-festa em x 12.5 z −40"),
            Some(SpawnRegion::new(12.5, -40.0, 12.5, -40.0))
        );
        // Not a mini-feast, or no coordinates.
        assert_eq!(parse("Feast spawned at X: 0 Z: 0"), None);
        assert_eq!(parse("O mini feast vai nascer em breve"), None);
        assert_eq!(parse("minifeasts X: 1 Z: 2"), None);
    }

    #[test]
    fn a_seed_area_predicts_near_its_mini_feast() {
        let samples = seed_samples();
        for s in &samples {
            let p = predict(&s.region, &samples);
            let (cx, cz) = s.region.center();
            // Moved off the centre, towards the side the past ones were.
            assert!(p.delta_x.hypot(p.delta_z) > 1.0, "{}", s.id);
            assert!((5.0..=95.0).contains(&p.confidence));
            assert!(((p.x - cx) - p.delta_x).abs() < 1e-9 && ((p.z - cz) - p.delta_z).abs() < 1e-9);
        }
        let p = predict(&SpawnRegion::new(0.0, 0.0, 0.0, 0.0), &[]);
        assert_eq!((p.x, p.z, p.confidence), (0.0, 0.0, 5.0));
    }

    #[test]
    fn the_arrow_points_from_the_view() {
        // Looking south (yaw 0) at a spot to the south: ahead.
        assert_eq!(arrow(0.0, 10.0, 0.0), "\u{2191}");
        // Facing south, -X (east) is to the right.
        assert_eq!(arrow(-10.0, 0.0, 0.0), "\u{2192}");
        assert_eq!(arrow(0.0, -10.0, 0.0), "\u{2193}");
        assert_eq!(arrow(0.0, 10.0, 180.0), "\u{2193}");
    }

    #[test]
    fn the_hud_lines() {
        let m = module();
        assert!(!m.default_state);
        let s = &m.settings;
        assert_eq!(
            lines(s, None, [0.0; 3], 0.0),
            "MiniFeast\nX: --\nZ: --\nConfiança: --"
        );
        let p = Prediction {
            x: 100.4,
            z: -20.6,
            delta_x: 0.0,
            delta_z: 0.0,
            confidence: 61.6,
        };
        assert_eq!(
            lines(s, Some(p), [100.0, 64.0, 0.0], 0.0),
            "MiniFeast\nX: 100\nZ: -21\nConfiança: 62%\n\u{2193} 21m"
        );
    }
}
