//! Sound playback (`net.minecraft.client.audio.SoundHandler` /
//! `SoundManager`).
//!
//! Sound events are the names of `sounds.json` (`dig.stone`, `step.grass`,
//! `random.click`, `game.player.hurt`, …). Each event lists one or more
//! `.ogg` files with weights; the files ship outside the jar, in the
//! launcher's asset index.
//!
//! The original hands every sound to paulscode's `SoundSystem`, which loads
//! the file on a thread of its own and plays it through OpenAL. The same
//! three layers are here:
//!
//! * [`Audio`] is `SoundHandler` and `SoundManager`: the sound registry,
//!   the volume and pitch rules, the listener and the channels. Playing a
//!   sound touches neither a file nor the device, so it cannot stall the
//!   game.
//! * The "Sound Library Loader" thread is the `SoundSystem`: it owns the
//!   output device, decodes each `.ogg` the first time it is played and
//!   keeps the result in memory.
//! * A `Voice`, mixed by `rodio`, is one OpenAL source: paulscode's linear
//!   distance attenuation and OpenAL's stereo panning.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::f32::consts::{FRAC_1_SQRT_2, FRAC_PI_2, PI, TAU};
use std::fmt;
use std::io::{self, Cursor};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use mc_core::{JavaRandom, MathHelper};
use rodio::cpal;
use rodio::cpal::traits::HostTrait;
use rodio::{
    ChannelCount, Decoder, OutputStream, OutputStreamBuilder, SampleRate, Source, StreamError,
};
use serde_json::Value;

use crate::assets::{Assets, ResourceLocation};

/// `SoundSystemConfig.numberNormalChannels`: how many sounds loaded into
/// memory play at once. `SoundManager` keeps paulscode's default.
const NORMAL_CHANNELS: usize = 28;

/// `SoundSystemConfig.numberStreamingChannels`: the same for streaming
/// sounds (music, records).
const STREAMING_CHANNELS: usize = 4;

/// How deep `"type": "event"` entries may refer to one another. The
/// original follows them until the stack overflows.
const MAX_EVENT_DEPTH: u32 = 8;

/// Output frames between two looks of a [`Voice`] at its [`VoiceControl`]
/// (about a millisecond).
const CONTROL_PERIOD: u32 = 64;

/// The time a gain change is spread over, so that a turning listener, a
/// stolen channel or [`Audio::stop_all`] do not click.
const GAIN_RAMP_SECONDS: f32 = 0.005;

/// The pause between two attempts to open the output device again after it
/// disappeared.
const REOPEN_INTERVAL: Duration = Duration::from_secs(2);

/// `SoundCategory`: the volume slider a sound belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SoundCategory {
    Master,
    Music,
    Records,
    Weather,
    Blocks,
    Mobs,
    Animals,
    Players,
    Ambient,
}

impl SoundCategory {
    /// Every category, in declaration (`getCategoryId`) order.
    pub const ALL: [SoundCategory; 9] = [
        SoundCategory::Master,
        SoundCategory::Music,
        SoundCategory::Records,
        SoundCategory::Weather,
        SoundCategory::Blocks,
        SoundCategory::Mobs,
        SoundCategory::Animals,
        SoundCategory::Players,
        SoundCategory::Ambient,
    ];

    /// `getCategoryName`: the name `sounds.json` and the
    /// `soundCategory_<name>` options use.
    pub fn name(self) -> &'static str {
        match self {
            SoundCategory::Master => "master",
            SoundCategory::Music => "music",
            SoundCategory::Records => "record",
            SoundCategory::Weather => "weather",
            SoundCategory::Blocks => "block",
            SoundCategory::Mobs => "hostile",
            SoundCategory::Animals => "neutral",
            SoundCategory::Players => "player",
            SoundCategory::Ambient => "ambient",
        }
    }

    /// `getCategoryId`.
    pub fn id(self) -> usize {
        self as usize
    }

    /// `SoundCategory.func_147154_a`: the category with this name.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.name() == name)
    }
}

/// `SoundList.SoundEntry.Type`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EntryType {
    /// `"file"`: `sounds/<name>.ogg`.
    File,
    /// `"event"`: another sound event.
    SoundEvent,
}

impl EntryType {
    /// `Type.func_148580_a`.
    fn from_name(name: &str) -> Option<Self> {
        match name {
            "file" => Some(EntryType::File),
            "event" => Some(EntryType::SoundEvent),
            _ => None,
        }
    }
}

/// `SoundList.SoundEntry`: one element of an event's `sounds` array.
#[derive(Debug, Clone, PartialEq)]
struct SoundEntry {
    name: String,
    volume: f32,
    pitch: f32,
    weight: i32,
    kind: EntryType,
    streaming: bool,
}

/// `SoundList`: one event of a `sounds.json`.
#[derive(Debug, Clone, PartialEq)]
struct SoundList {
    entries: Vec<SoundEntry>,
    replace: bool,
    category: SoundCategory,
}

/// `JsonUtils.getJsonElementTypeDescription`.
fn json_description(value: &Value) -> String {
    match value {
        Value::Null => "null (json)".to_string(),
        Value::Array(_) => "an array".to_string(),
        Value::Object(_) => "an object".to_string(),
        Value::Number(n) => format!("a number ({n})"),
        Value::Bool(b) => format!("a boolean ({b})"),
        Value::String(s) => s.clone(),
    }
}

/// `JsonUtils.getJsonElementStringValue`: any primitive, as Gson's
/// `getAsString` renders it.
fn json_string(value: &Value, name: &str) -> Result<String, String> {
    match value {
        Value::String(s) => Ok(s.clone()),
        Value::Number(n) => Ok(n.to_string()),
        Value::Bool(b) => Ok(b.to_string()),
        other => Err(format!(
            "Expected {name} to be a string, was {}",
            json_description(other)
        )),
    }
}

/// `JsonUtils.getJsonElementBooleanValue`: any primitive, as Gson's
/// `getAsBoolean` reads it (`Boolean.parseBoolean` of whatever is not a
/// boolean).
fn json_bool(value: &Value, name: &str) -> Result<bool, String> {
    match value {
        Value::Bool(b) => Ok(*b),
        Value::String(s) => Ok(s.eq_ignore_ascii_case("true")),
        Value::Number(_) => Ok(false),
        other => Err(format!(
            "Expected {name} to be a Boolean, was {}",
            json_description(other)
        )),
    }
}

/// `JsonUtils.getJsonElementFloatValue`.
fn json_float(value: &Value, name: &str) -> Result<f32, String> {
    match value.as_f64() {
        Some(f) => Ok(f as f32),
        None => Err(format!(
            "Expected {name} to be a Float, was {}",
            json_description(value)
        )),
    }
}

/// `JsonUtils.getJsonElementIntegerValue`: Gson's `getAsInt` drops the
/// fraction of a number.
fn json_int(value: &Value, name: &str) -> Result<i32, String> {
    let number = match value {
        Value::Number(n) => n,
        other => {
            return Err(format!(
                "Expected {name} to be a Int, was {}",
                json_description(other)
            ));
        }
    };
    Ok(match (number.as_i64(), number.as_u64(), number.as_f64()) {
        (Some(i), _, _) => i as i32,
        (_, Some(u), _) => u as i32,
        (_, _, f) => f.unwrap_or(0.0).trunc() as i64 as i32,
    })
}

/// `SoundListSerializer.deserialize`.
fn parse_sound_list(value: &Value) -> Result<SoundList, String> {
    let object = value.as_object().ok_or_else(|| {
        format!(
            "Expected entry to be a JsonObject, was {}",
            json_description(value)
        )
    })?;
    let replace = match object.get("replace") {
        Some(replace) => json_bool(replace, "replace")?,
        None => false,
    };
    let category = match object.get("category") {
        Some(category) => json_string(category, "category")?,
        None => SoundCategory::Master.name().to_string(),
    };
    let category = SoundCategory::from_name(&category).ok_or("Invalid category")?;

    let mut entries = Vec::new();
    if let Some(sounds) = object.get("sounds") {
        let sounds = sounds.as_array().ok_or_else(|| {
            format!(
                "Expected sounds to be a JsonArray, was {}",
                json_description(sounds)
            )
        })?;
        for element in sounds {
            let mut entry = SoundEntry {
                name: String::new(),
                volume: 1.0,
                pitch: 1.0,
                weight: 1,
                kind: EntryType::File,
                streaming: false,
            };
            if let Value::String(name) = element {
                entry.name.clone_from(name);
            } else {
                let sound = element.as_object().ok_or_else(|| {
                    format!(
                        "Expected sound to be a JsonObject, was {}",
                        json_description(element)
                    )
                })?;
                let name = sound
                    .get("name")
                    .ok_or("Missing name, expected to find a string")?;
                entry.name = json_string(name, "name")?;
                if let Some(kind) = sound.get("type") {
                    entry.kind =
                        EntryType::from_name(&json_string(kind, "type")?).ok_or("Invalid type")?;
                }
                if let Some(volume) = sound.get("volume") {
                    entry.volume = json_float(volume, "volume")?;
                    if !positive(entry.volume) {
                        return Err("Invalid volume".to_string());
                    }
                }
                if let Some(pitch) = sound.get("pitch") {
                    entry.pitch = json_float(pitch, "pitch")?;
                    if !positive(entry.pitch) {
                        return Err("Invalid pitch".to_string());
                    }
                }
                if let Some(weight) = sound.get("weight") {
                    entry.weight = json_int(weight, "weight")?;
                    if entry.weight <= 0 {
                        return Err("Invalid weight".to_string());
                    }
                }
                if let Some(stream) = sound.get("stream") {
                    entry.streaming = json_bool(stream, "stream")?;
                }
            }
            entries.push(entry);
        }
    }
    Ok(SoundList {
        entries,
        replace,
        category,
    })
}

/// The `Map<String, SoundList>` Gson reads out of a `sounds.json`. One bad
/// event rejects the whole file, as its exception does in
/// `SoundHandler.onResourceManagerReload`.
fn parse_sounds_json(text: &str) -> Result<Vec<(String, SoundList)>, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let value: Value = serde_json::from_str(text).map_err(|err| err.to_string())?;
    let object = value.as_object().ok_or_else(|| {
        format!(
            "Expected a JsonObject of sound events, was {}",
            json_description(&value)
        )
    })?;
    object
        .iter()
        .map(|(name, list)| Ok((name.clone(), parse_sound_list(list)?)))
        .collect()
}

/// `SoundPoolEntry`: one `.ogg` of an event with its volume and pitch
/// factors.
#[derive(Debug, Clone, PartialEq)]
struct SoundPoolEntry {
    /// `sounds/<name>.ogg` in the entry's resource domain.
    location: ResourceLocation,
    pitch: f64,
    volume: f64,
    /// `stream`: decoded while it plays (music, records) instead of being
    /// loaded into memory.
    streaming: bool,
}

/// `ISoundEventAccessor`: something an event can pick a sound from.
#[derive(Debug, Clone, PartialEq)]
enum Accessor {
    /// `SoundEventAccessor`: a file with its weight.
    File { entry: SoundPoolEntry, weight: i32 },
    /// The anonymous accessor of `SoundHandler.func_147693_a`: another
    /// event, weighing as much as all of its sounds.
    Event(ResourceLocation),
}

/// `SoundEventAccessorComposite`: a sound event.
#[derive(Debug, Clone, PartialEq)]
struct SoundEvent {
    location: ResourceLocation,
    category: SoundCategory,
    /// `field_148733_e` and `field_148731_f`, the factors the event applies
    /// to the sound it picks. `SoundHandler` only ever passes 1.
    pitch: f64,
    volume: f64,
    accessors: Vec<Accessor>,
}

impl SoundEvent {
    fn new(location: ResourceLocation, category: SoundCategory) -> Self {
        SoundEvent {
            location,
            category,
            pitch: 1.0,
            volume: 1.0,
            accessors: Vec::new(),
        }
    }
}

/// `SoundRegistry`: the sound events of the loaded resources.
#[derive(Debug, Default)]
struct SoundRegistry {
    events: HashMap<ResourceLocation, SoundEvent>,
    /// Files a `sounds.json` lists that do not exist.
    missing: usize,
}

impl SoundRegistry {
    /// `SoundHandler.onResourceManagerReload`: every `sounds.json` of every
    /// resource domain, the default resources first.
    fn load(assets: &Assets) -> Self {
        let mut registry = SoundRegistry::default();
        let exists = |file: &ResourceLocation| resource_exists(assets, &file.resource());
        for domain in resource_domains(assets) {
            let files = all_resources(assets, &format!("{domain}/sounds.json"));
            if files.is_empty() && domain == "minecraft" {
                tracing::warn!("No minecraft/sounds.json: the launcher's sounds were not found");
            }
            for bytes in files {
                let text = String::from_utf8_lossy(&bytes);
                if let Err(err) = registry.load_json(&domain, &text, &exists) {
                    tracing::warn!("Invalid sounds.json: {err}");
                }
            }
        }
        if registry.missing > 0 {
            tracing::warn!(
                "{} sound files listed in sounds.json do not exist",
                registry.missing
            );
        }
        tracing::debug!("{} sound events registered", registry.events.len());
        registry
    }

    /// One `sounds.json` of a resource domain. `exists` is
    /// `IResourceManager.getResource` succeeding.
    fn load_json(
        &mut self,
        domain: &str,
        text: &str,
        exists: &dyn Fn(&ResourceLocation) -> bool,
    ) -> Result<(), String> {
        for (name, list) in parse_sounds_json(text)? {
            self.register(ResourceLocation::new(domain, &name), &list, exists);
        }
        Ok(())
    }

    /// `SoundHandler.func_147693_a`: add the sounds of one `sounds.json`
    /// event to the event of that name, or start it anew (`replace`).
    fn register(
        &mut self,
        location: ResourceLocation,
        list: &SoundList,
        exists: &dyn Fn(&ResourceLocation) -> bool,
    ) {
        let event = match self.events.entry(location.clone()) {
            Entry::Occupied(slot) if !list.replace => slot.into_mut(),
            Entry::Occupied(mut slot) => {
                slot.insert(SoundEvent::new(location.clone(), list.category));
                slot.into_mut()
            }
            Entry::Vacant(slot) => slot.insert(SoundEvent::new(location.clone(), list.category)),
        };
        for entry in &list.entries {
            let name = ResourceLocation::parse(&entry.name);
            let domain = if entry.name.contains(':') {
                name.domain.as_str()
            } else {
                location.domain.as_str()
            };
            let accessor = match entry.kind {
                EntryType::File => {
                    let file = ResourceLocation::new(domain, &format!("sounds/{}.ogg", name.path));
                    if !exists(&file) {
                        tracing::debug!(
                            "File {file} does not exist, cannot add it to event {location}"
                        );
                        self.missing += 1;
                        continue;
                    }
                    Accessor::File {
                        entry: SoundPoolEntry {
                            location: file,
                            pitch: f64::from(entry.pitch),
                            volume: f64::from(entry.volume),
                            streaming: entry.streaming,
                        },
                        weight: entry.weight,
                    }
                }
                // As in the original, the whole name becomes the path: an
                // event is only found when it is named without a domain.
                EntryType::SoundEvent => {
                    Accessor::Event(ResourceLocation::new(domain, &entry.name))
                }
            };
            event.accessors.push(accessor);
        }
    }

    /// `ISoundEventAccessor.func_148721_a` of one accessor: its weight.
    fn accessor_weight(&self, accessor: &Accessor, depth: u32) -> i32 {
        match accessor {
            Accessor::File { weight, .. } => *weight,
            Accessor::Event(location) => match self.events.get(location) {
                Some(event) if depth < MAX_EVENT_DEPTH => self.weight(event, depth + 1),
                _ => 0,
            },
        }
    }

    /// `SoundEventAccessorComposite.func_148721_a`: the summed weights of
    /// an event's sounds.
    fn weight(&self, event: &SoundEvent, depth: u32) -> i32 {
        event.accessors.iter().fold(0i32, |sum, accessor| {
            sum.wrapping_add(self.accessor_weight(accessor, depth))
        })
    }

    /// `SoundEventAccessorComposite.func_148720_g`: a sound of the event,
    /// picked by weight. `None` is `SoundHandler.field_147700_a`
    /// (`meta:missing_sound`).
    ///
    /// Every composite of the original rolls its own `java.util.Random`;
    /// one generator for all of them gives the same distribution.
    fn pick(
        &self,
        event: &SoundEvent,
        random: &mut JavaRandom,
        depth: u32,
    ) -> Option<SoundPoolEntry> {
        let total = self.weight(event, depth);
        if total <= 0 {
            return None;
        }
        let mut roll = random.next_int_bounded(total);
        for accessor in &event.accessors {
            roll = roll.wrapping_sub(self.accessor_weight(accessor, depth));
            if roll < 0 {
                let mut entry = match accessor {
                    Accessor::File { entry, .. } => entry.clone(),
                    Accessor::Event(location) => {
                        self.pick(self.events.get(location)?, random, depth + 1)?
                    }
                };
                entry.pitch *= event.pitch;
                entry.volume *= event.volume;
                return Some(entry);
            }
        }
        None
    }
}

/// `IResourceManager.getResourceDomains`, as far as [`Assets`] can tell:
/// the domains of the default resources.
fn resource_domains(assets: &Assets) -> Vec<String> {
    let mut domains = vec!["minecraft".to_string()];
    if let Ok(dir) = std::fs::read_dir(assets.root()) {
        let mut others: Vec<String> = dir
            .flatten()
            .filter(|entry| entry.path().is_dir())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|domain| domain != "minecraft")
            .collect();
        others.sort();
        domains.extend(others);
    }
    domains
}

/// The object file of the launcher's asset index for a resource.
fn index_path(assets: &Assets, resource: &str) -> Option<std::path::PathBuf> {
    assets.index()?.path(resource)
}

/// `IResourceManager.getResource`: the resource of the highest resource
/// pack that has it, else the default one, which for sounds is an object of
/// the launcher's asset index.
fn read_resource(assets: &Assets, resource: &str) -> io::Result<Vec<u8>> {
    assets
        .read(resource)
        .or_else(|err| match index_path(assets, resource) {
            Some(path) => std::fs::read(path),
            None => Err(err),
        })
}

/// Whether [`read_resource`] would find the resource. The asset index is
/// asked first: that is where nearly every sound is.
fn resource_exists(assets: &Assets, resource: &str) -> bool {
    index_path(assets, resource).is_some_and(|path| path.is_file()) || assets.exists(resource)
}

/// `IResourceManager.getAllResources`: the file of the default resources,
/// then the one of the resource packs. [`Assets`] only hands out the copy
/// of the highest pack that has the file, so a `sounds.json` of a pack
/// below another one that has it too is not seen.
fn all_resources(assets: &Assets, resource: &str) -> Vec<Vec<u8>> {
    let default = assets
        .read_default(resource)
        .ok()
        .or_else(|| std::fs::read(index_path(assets, resource)?).ok());
    let top = read_resource(assets, resource)
        .ok()
        .filter(|top| Some(top) != default.as_ref());
    default.into_iter().chain(top).collect()
}

/// Whether a volume, pitch or gain is above zero (and a number at all).
fn positive(value: f32) -> bool {
    value > 0.0
}

/// `ISound.AttenuationType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Attenuation {
    /// `NONE`: as loud at any distance.
    None,
    /// `LINEAR`: fading out over the attenuation distance.
    Linear,
}

/// `PositionedSoundRecord`, the `ISound` behind every sound played here.
/// (It never repeats, so `canRepeat` and `getRepeatDelay` have no
/// counterpart.)
#[derive(Debug, Clone, PartialEq)]
struct PositionedSound {
    location: ResourceLocation,
    volume: f32,
    pitch: f32,
    pos: [f32; 3],
    attenuation: Attenuation,
}

impl PositionedSound {
    /// `new PositionedSoundRecord(new ResourceLocation(name), volume,
    /// pitch, x, y, z)`.
    fn at(name: &str, volume: f32, pitch: f32, pos: [f32; 3]) -> Self {
        PositionedSound {
            location: ResourceLocation::parse(name),
            volume,
            pitch,
            pos,
            attenuation: Attenuation::Linear,
        }
    }

    /// `PositionedSoundRecord.func_147674_a(new ResourceLocation(name),
    /// pitch)`.
    fn master(name: &str, pitch: f32) -> Self {
        PositionedSound {
            location: ResourceLocation::parse(name),
            volume: 0.25,
            pitch,
            pos: [0.0; 3],
            attenuation: Attenuation::None,
        }
    }
}

/// `SoundManager.func_148606_a` (getNormalizedPitch).
fn normalized_pitch(sound_pitch: f32, entry_pitch: f64) -> f32 {
    MathHelper::clamp_double(f64::from(sound_pitch) * entry_pitch, 0.5, 2.0) as f32
}

/// `SoundManager.func_148594_a` (getNormalizedVolume). `category_level` is
/// `func_148595_a`: the slider of the event's category, or 1 for the master
/// category.
fn normalized_volume(sound_volume: f32, entry_volume: f64, category_level: f32) -> f32 {
    MathHelper::clamp_double(
        f64::from(sound_volume) * entry_volume * f64::from(category_level),
        0.0,
        1.0,
    ) as f32
}

/// `SourceLWJGLOpenAL.calculateDistance`.
fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let [dx, dy, dz] = [a[0] - b[0], a[1] - b[1], a[2] - b[2]].map(f64::from);
    (dx * dx + dy * dy + dz * dz).sqrt() as f32
}

/// `SourceLWJGLOpenAL.calculateGain`: paulscode attenuates by itself and
/// leaves OpenAL's own distance model switched off. `dist_or_roll` is the
/// distance at which a linearly attenuated sound has faded out.
fn attenuation_gain(attenuation: Attenuation, distance: f32, dist_or_roll: f32) -> f32 {
    match attenuation {
        Attenuation::Linear if distance <= 0.0 => 1.0,
        Attenuation::Linear if distance >= dist_or_roll => 0.0,
        Attenuation::Linear => {
            let gain = 1.0 - distance / dist_or_roll;
            if positive(gain) { gain.min(1.0) } else { 0.0 }
        }
        Attenuation::None => 1.0,
    }
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// `aluNormalize`: a vector of no length stays as it is.
fn normalize(v: [f32; 3]) -> [f32; 3] {
    let length = dot(v, v).sqrt();
    if length > 0.0 {
        v.map(|c| c / length)
    } else {
        v
    }
}

/// paulscode's `ListenerData`: where the listener is and how it is turned.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Listener {
    pos: [f32; 3],
    /// The "at" and "up" vectors of `AL_ORIENTATION`.
    look: [f32; 3],
    up: [f32; 3],
}

impl Default for Listener {
    /// A new `ListenerData`: at the origin, looking down −Z.
    fn default() -> Self {
        Listener {
            pos: [0.0; 3],
            look: [0.0, 0.0, -1.0],
            up: [0.0, 1.0, 0.0],
        }
    }
}

impl Listener {
    /// `SoundManager.func_148615_a` (setListener): the orientation of a
    /// player's yaw and pitch.
    fn facing(pos: [f32; 3], yaw: f32, pitch: f32) -> Self {
        let rad = MathHelper::DEG_TO_RAD;
        let var11 = MathHelper::cos((yaw + 90.0) * rad);
        let var12 = MathHelper::sin((yaw + 90.0) * rad);
        let var13 = MathHelper::cos(-pitch * rad);
        let var14 = MathHelper::sin(-pitch * rad);
        let var15 = MathHelper::cos((-pitch + 90.0) * rad);
        let var16 = MathHelper::sin((-pitch + 90.0) * rad);
        Listener {
            pos,
            look: [var11 * var13, var14, var12 * var13],
            up: [var11 * var15, var16, var12 * var15],
        }
    }
}

/// How OpenAL spreads a mono source at `pos` over the left and the right
/// speaker.
///
/// This is the stereo output of OpenAL Soft 1.15.1, the `OpenAL32.dll` of
/// the game's LWJGL 2.9.1 (`CalcSourceParams` in `ALu.c` and
/// `ComputeAngleGains` in `panning.c`): the speakers stand at ±90°, a
/// source between two speakers is shared between them at constant power,
/// and a source above or below the listener turns "ambient", equally loud
/// on both sides. Only the direction counts, so a sound without
/// attenuation is panned just like any other.
fn pan(listener: &Listener, pos: [f32; 3]) -> (f32, f32) {
    // The source in listener space (`CalcListenerParams`): +X to the
    // right, +Y up, −Z ahead.
    let at = normalize(listener.look);
    let up = normalize(listener.up);
    let right = normalize(cross(at, up));
    let offset = [
        pos[0] - listener.pos[0],
        pos[1] - listener.pos[1],
        pos[2] - listener.pos[2],
    ];
    let (x, y, z) = (dot(offset, right), dot(offset, up), -dot(offset, at));
    let length = (x * x + y * y + z * z).sqrt();

    let (mut left_gain, mut right_gain, mut dir_gain) = (0.0, 0.0, 0.0);
    if length > f32::EPSILON {
        let (x, z) = (x / length, z / length);
        dir_gain = (x * x + z * z).sqrt();
        let angle = x.atan2(-z);
        if (-FRAC_PI_2..FRAC_PI_2).contains(&angle) {
            // Between the left and the right speaker, in front.
            let a = ((angle + FRAC_PI_2) / PI).clamp(0.0, 1.0);
            left_gain = (1.0 - a).sqrt() * dir_gain;
            right_gain = a.sqrt() * dir_gain;
        } else {
            // Between the right and the left speaker, around the back.
            let angle = if angle < -FRAC_PI_2 {
                angle + TAU
            } else {
                angle
            };
            let a = ((angle - FRAC_PI_2) / PI).clamp(0.0, 1.0);
            right_gain = (1.0 - a).sqrt() * dir_gain;
            left_gain = a.sqrt() * dir_gain;
        }
    }
    // "Adjustment for vertical offsets."
    let ambient = FRAC_1_SQRT_2 * (1.0 - dir_gain);
    (left_gain.max(ambient), right_gain.max(ambient))
}

/// What the game thread and the mixer share about one playing sound: the
/// gains OpenAL would give the source, and its play state.
#[derive(Debug, Default)]
struct VoiceControl {
    /// `AL_GAIN` of the source times the listener's (master) gain: what a
    /// stereo file is played at, as OpenAL does not pan it.
    gain: AtomicU32,
    /// The same, panned to the left and to the right speaker: what a mono
    /// file is played at.
    left: AtomicU32,
    right: AtomicU32,
    /// `SoundSystem.stop`.
    stop: AtomicBool,
    /// `SoundSystem.pause`.
    paused: AtomicBool,
    /// The source played to its end, was stopped or could not be loaded.
    done: AtomicBool,
}

impl VoiceControl {
    fn set_gains(&self, gain: f32, left: f32, right: f32) {
        for (slot, value) in [(&self.gain, gain), (&self.left, left), (&self.right, right)] {
            let value = if value.is_finite() { value } else { 0.0 };
            slot.store(value.to_bits(), Ordering::Relaxed);
        }
    }

    fn gains(&self) -> (f32, f32, f32) {
        let load = |slot: &AtomicU32| f32::from_bits(slot.load(Ordering::Relaxed));
        (load(&self.gain), load(&self.left), load(&self.right))
    }

    fn stop(&self) {
        self.stop.store(true, Ordering::Release);
    }

    fn finish(&self) {
        self.done.store(true, Ordering::Release);
    }

    /// `Source.playing`, where a source that still waits to be loaded
    /// counts as playing (`SoundSystemStarterThread.playing`).
    fn is_playing(&self) -> bool {
        !self.done.load(Ordering::Acquire) && !self.stop.load(Ordering::Acquire)
    }
}

/// A decoded sound (paulscode's `SoundBuffer`): interleaved 16-bit PCM, as
/// `CodecJOrbis` hands it to OpenAL.
#[derive(Debug, PartialEq)]
struct SoundBuffer {
    samples: Vec<i16>,
    channels: ChannelCount,
    sample_rate: SampleRate,
}

impl SoundBuffer {
    /// One frame as left and right; a mono sound is the same on both.
    fn frame(&self, index: usize) -> Option<[f32; 2]> {
        const SCALE: f32 = 1.0 / 32767.0;
        if self.channels == 2 {
            let frame = self.samples.get(index * 2..index * 2 + 2)?;
            Some([f32::from(frame[0]) * SCALE, f32::from(frame[1]) * SCALE])
        } else {
            let sample = f32::from(*self.samples.get(index)?) * SCALE;
            Some([sample, sample])
        }
    }
}

/// `CodecJOrbis` behind `Library.loadSound`: a whole Ogg Vorbis file as
/// 16-bit PCM.
fn decode(bytes: Vec<u8>) -> Result<SoundBuffer, String> {
    let decoder = open_vorbis(bytes)?;
    let (channels, sample_rate) = (decoder.channels(), decoder.sample_rate());
    let mut samples: Vec<i16> = decoder.map(|sample| (sample * 32767.0) as i16).collect();
    samples.truncate(samples.len() - samples.len() % usize::from(channels));
    samples.shrink_to_fit();
    Ok(SoundBuffer {
        samples,
        channels,
        sample_rate,
    })
}

/// An Ogg Vorbis decoder for a file held in memory.
fn open_vorbis(bytes: Vec<u8>) -> Result<Decoder<Cursor<Vec<u8>>>, String> {
    let decoder = Decoder::new_vorbis(Cursor::new(bytes)).map_err(|err| err.to_string())?;
    // `LibraryLWJGLOpenAL.loadSound`.
    if !(1..=2).contains(&decoder.channels()) {
        return Err("File neither mono nor stereo".to_string());
    }
    if decoder.sample_rate() == 0 {
        return Err("File without a sample rate".to_string());
    }
    Ok(decoder)
}

/// Where a [`Voice`] takes its frames from.
enum Samples {
    /// A sound loaded into memory (`SoundSystem.newSource`).
    Buffer {
        buffer: Arc<SoundBuffer>,
        frame: usize,
    },
    /// A sound decoded while it plays (`SoundSystem.newStreamingSource`).
    Stream {
        decoder: Box<Decoder<Cursor<Vec<u8>>>>,
        stereo: bool,
        sample_rate: SampleRate,
    },
}

impl Samples {
    fn buffer(buffer: Arc<SoundBuffer>) -> Self {
        Samples::Buffer { buffer, frame: 0 }
    }

    fn stream(bytes: Vec<u8>) -> Result<Self, String> {
        let decoder = open_vorbis(bytes)?;
        Ok(Samples::Stream {
            stereo: decoder.channels() == 2,
            sample_rate: decoder.sample_rate(),
            decoder: Box::new(decoder),
        })
    }

    fn stereo(&self) -> bool {
        match self {
            Samples::Buffer { buffer, .. } => buffer.channels == 2,
            Samples::Stream { stereo, .. } => *stereo,
        }
    }

    fn sample_rate(&self) -> SampleRate {
        match self {
            Samples::Buffer { buffer, .. } => buffer.sample_rate,
            Samples::Stream { sample_rate, .. } => *sample_rate,
        }
    }

    fn next_frame(&mut self) -> Option<[f32; 2]> {
        match self {
            Samples::Buffer { buffer, frame } => {
                let next = buffer.frame(*frame)?;
                *frame += 1;
                Some(next)
            }
            Samples::Stream {
                decoder, stereo, ..
            } => {
                let left = decoder.next()?;
                let right = if *stereo {
                    decoder.next().unwrap_or(0.0)
                } else {
                    left
                };
                Some([left, right])
            }
        }
    }
}

/// One OpenAL source on its channel, as `rodio` mixes it: a sound at its
/// pitch and at the gains of its [`VoiceControl`].
///
/// It produces frames at the rate of the output device itself: `AL_PITCH`
/// is the speed at which it walks through the sound, interpolating
/// linearly like OpenAL Soft's default resampler.
struct Voice {
    samples: Samples,
    control: Arc<VoiceControl>,
    /// A stereo file, which OpenAL plays as it is instead of panning it.
    stereo: bool,
    /// The output device has a single channel.
    mono_output: bool,
    sample_rate: SampleRate,
    /// Frames of the sound per output frame.
    step: f64,
    /// Where the next output frame lies between `current` and `following`.
    position: f64,
    current: Option<[f32; 2]>,
    following: Option<[f32; 2]>,
    /// The left and right gain in use, on their way to `targets`.
    gains: [f32; 2],
    targets: [f32; 2],
    /// The most a gain changes from one frame to the next.
    ramp: f32,
    stopping: bool,
    paused: bool,
    until_refresh: u32,
    /// The right sample of the frame whose left sample went out last.
    pending: Option<f32>,
    finished: bool,
}

impl Voice {
    fn new(
        mut samples: Samples,
        control: Arc<VoiceControl>,
        pitch: f32,
        output_channels: ChannelCount,
        output_rate: SampleRate,
    ) -> Voice {
        let sample_rate = output_rate.max(1);
        // `Library.setPitch` keeps `AL_PITCH` within 0.5–2.
        let pitch = if pitch.is_finite() {
            pitch.clamp(0.5, 2.0)
        } else {
            1.0
        };
        let current = samples.next_frame();
        let following = current.and_then(|_| samples.next_frame());
        let mut voice = Voice {
            stereo: samples.stereo(),
            mono_output: output_channels < 2,
            step: f64::from(pitch) * f64::from(samples.sample_rate()) / f64::from(sample_rate),
            samples,
            control,
            sample_rate,
            position: 0.0,
            current,
            following,
            gains: [0.0; 2],
            targets: [0.0; 2],
            ramp: 1.0 / (GAIN_RAMP_SECONDS * sample_rate as f32),
            stopping: false,
            paused: false,
            until_refresh: 0,
            pending: None,
            finished: false,
        };
        voice.refresh();
        // A sound sets in at its full gain; only later changes are ramps.
        voice.gains = voice.targets;
        voice
    }

    /// Take over what the game thread asked for last.
    fn refresh(&mut self) {
        self.until_refresh = CONTROL_PERIOD;
        self.stopping = self.control.stop.load(Ordering::Acquire);
        self.paused = self.control.paused.load(Ordering::Acquire);
        let (gain, left, right) = self.control.gains();
        self.targets = if self.stopping || self.paused {
            [0.0; 2]
        } else if self.stereo {
            [gain; 2]
        } else {
            [left, right]
        };
    }

    fn finish(&mut self) -> Option<f32> {
        self.finished = true;
        self.control.finish();
        None
    }

    /// The frame at the current position, and the step to the next one.
    fn advance(&mut self) -> Option<[f32; 2]> {
        let current = self.current?;
        // Past its last frame a sound is silent.
        let following = self.following.unwrap_or([0.0; 2]);
        let t = self.position as f32;
        let frame = [
            current[0] + (following[0] - current[0]) * t,
            current[1] + (following[1] - current[1]) * t,
        ];
        self.position += self.step;
        while self.position >= 1.0 {
            self.position -= 1.0;
            self.current = self.following.take();
            if self.current.is_none() {
                break;
            }
            self.following = self.samples.next_frame();
        }
        Some(frame)
    }
}

impl Iterator for Voice {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if let Some(sample) = self.pending.take() {
            return Some(sample);
        }
        if self.finished {
            return None;
        }
        if self.until_refresh == 0 {
            self.refresh();
        }
        self.until_refresh -= 1;
        for (gain, target) in self.gains.iter_mut().zip(self.targets) {
            *gain += (target - *gain).clamp(-self.ramp, self.ramp);
        }
        let silent = self.gains == [0.0; 2];
        if self.stopping && silent {
            return self.finish();
        }
        let frame = if self.paused && silent {
            // `AL_PAUSED`: the source stays where it is.
            [0.0; 2]
        } else {
            match self.advance() {
                Some(frame) => frame,
                None => return self.finish(),
            }
        };
        let [left, right] = self.gains;
        if !self.mono_output {
            self.pending = Some(frame[1] * right);
            Some(frame[0] * left)
        } else if self.stereo {
            // A single speaker gets both channels of a stereo sound…
            Some(frame[0] * left + frame[1] * right)
        } else {
            // …and all the power of a mono one.
            Some(frame[0] * left.hypot(right))
        }
    }
}

impl Source for Voice {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        if self.mono_output { 1 } else { 2 }
    }

    fn sample_rate(&self) -> SampleRate {
        self.sample_rate
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

impl Drop for Voice {
    /// Also when the output device goes away under a playing sound.
    fn drop(&mut self) {
        self.control.finish();
    }
}

/// A sound for the sound thread to load and play.
struct PlayRequest {
    /// The `.ogg` as [`Assets`] names it.
    resource: String,
    streaming: bool,
    /// `AL_PITCH`.
    pitch: f32,
    control: Arc<VoiceControl>,
}

/// paulscode's `CommandObject`: what the game asks of the sound thread.
enum Command {
    Play(PlayRequest),
    /// The resources changed: forget every decoded sound.
    Reload(Assets),
}

/// What the sound thread tells the game.
#[derive(Debug, Default)]
struct EngineShared {
    /// `SoundManager.field_148617_f`: the sound system has started.
    loaded: AtomicBool,
}

/// The game's end of the sound thread (`SoundManager.field_148620_e`).
struct Engine {
    commands: mpsc::Sender<Command>,
    shared: Arc<EngineShared>,
}

impl Engine {
    /// `SoundManager.func_148608_i` (loadSoundSystem): start the sound
    /// system on its "Sound Library Loader" thread. Until it runs, sounds
    /// are dropped.
    fn start(assets: Assets) -> Option<Engine> {
        let (commands, receiver) = mpsc::channel();
        let shared = Arc::new(EngineShared::default());
        let thread_shared = shared.clone();
        let spawned = std::thread::Builder::new()
            .name("Sound Library Loader".to_string())
            .spawn(move || SoundSystem::run(assets, receiver, thread_shared));
        match spawned {
            Ok(_) => Some(Engine { commands, shared }),
            Err(err) => {
                tracing::warn!("Error starting SoundSystem. Turning off sounds & music: {err}");
                None
            }
        }
    }
}

/// The default output device, or the next best one that opens. `lost` is
/// set when the device disappears later on.
fn open_output(lost: &Arc<AtomicBool>) -> Result<OutputStream, StreamError> {
    let lost = lost.clone();
    let on_error = move |err: cpal::StreamError| {
        // A WASAPI stream ends with its first error, whatever it is. The
        // other hosts survive all but this one (an ALSA underrun, say).
        if cfg!(windows) || matches!(err, cpal::StreamError::DeviceNotAvailable) {
            tracing::warn!("The sound output stopped: {err}");
            lost.store(true, Ordering::Release);
        } else {
            tracing::debug!("Sound output stream error: {err}");
        }
    };
    let mut stream = OutputStreamBuilder::from_default_device()
        .and_then(|builder| builder.with_error_callback(on_error.clone()).open_stream())
        .or_else(|original| {
            let Ok(mut devices) = cpal::default_host().output_devices() else {
                return Err(original);
            };
            devices
                .find_map(|device| {
                    OutputStreamBuilder::from_device(device)
                        .and_then(|builder| {
                            builder
                                .with_error_callback(on_error.clone())
                                .open_stream_or_fallback()
                        })
                        .ok()
                })
                .ok_or(original)
        })?;
    stream.log_on_drop(false);
    Ok(stream)
}

/// The state of the sound thread: paulscode's `SoundSystem` and its
/// `Library`, as far as the game uses them.
struct SoundSystem {
    assets: Assets,
    /// The open output device; `None` after it disappeared, until one can
    /// be opened again. (A `cpal` stream has to stay on its thread.)
    stream: Option<OutputStream>,
    lost: Arc<AtomicBool>,
    /// When the output was opened last, or when that was last tried.
    opened: Instant,
    /// `Library.bufferMap`: every sound decoded so far, by resource.
    buffers: HashMap<String, Arc<SoundBuffer>>,
    /// The resources that could not be read or decoded.
    failed: HashSet<String>,
}

impl SoundSystem {
    /// Open the output device.
    fn open(assets: Assets) -> Result<Self, StreamError> {
        let lost = Arc::new(AtomicBool::new(false));
        let stream = open_output(&lost)?;
        tracing::info!(
            "Sound engine started ({} Hz, {} channels)",
            stream.config().sample_rate(),
            stream.config().channel_count()
        );
        Ok(SoundSystem {
            assets,
            stream: Some(stream),
            lost,
            opened: Instant::now(),
            buffers: HashMap::new(),
            failed: HashSet::new(),
        })
    }

    /// The "Sound Library Loader" thread: open the output, then serve the
    /// game's commands until [`Audio`] is dropped.
    fn run(assets: Assets, commands: mpsc::Receiver<Command>, shared: Arc<EngineShared>) {
        let mut system = match SoundSystem::open(assets) {
            Ok(system) => system,
            Err(err) => {
                tracing::warn!("Error starting SoundSystem. Turning off sounds & music: {err}");
                return;
            }
        };
        shared.loaded.store(true, Ordering::Release);
        while let Ok(command) = commands.recv() {
            match command {
                Command::Play(request) => system.play(request),
                Command::Reload(assets) => {
                    system.assets = assets;
                    system.buffers.clear();
                    system.failed.clear();
                }
            }
        }
    }

    /// `SoundSystem.newSource` / `newStreamingSource` and `play`, as the
    /// command thread runs them: load the sound and put it on the mixer.
    fn play(&mut self, request: PlayRequest) {
        let PlayRequest {
            resource,
            streaming,
            pitch,
            control,
        } = request;
        // Stopped while it waited here.
        if control.stop.load(Ordering::Acquire) {
            control.finish();
            return;
        }
        let voice = self.output_format().and_then(|(channels, sample_rate)| {
            let samples = self.samples(&resource, streaming)?;
            Some(Voice::new(
                samples,
                control.clone(),
                pitch,
                channels,
                sample_rate,
            ))
        });
        match (voice, &self.stream) {
            (Some(voice), Some(stream)) => stream.mixer().add(voice),
            _ => control.finish(),
        }
    }

    /// The channel count and sample rate of the output device. A device
    /// that disappeared (unplugged headphones…) is replaced by the new
    /// default one first.
    fn output_format(&mut self) -> Option<(ChannelCount, SampleRate)> {
        if self.lost.swap(false, Ordering::AcqRel) {
            // The voices go with their stream, which frees their channels.
            self.stream = None;
        }
        if self.stream.is_none() && self.opened.elapsed() >= REOPEN_INTERVAL {
            self.opened = Instant::now();
            match open_output(&self.lost) {
                Ok(stream) => {
                    tracing::info!("Sound engine restarted");
                    self.stream = Some(stream);
                }
                Err(err) => tracing::debug!("Could not reopen the sound output: {err}"),
            }
        }
        let config = self.stream.as_ref()?.config();
        Some((config.channel_count(), config.sample_rate()))
    }

    /// The frames of a sound: out of memory, else out of its file, which is
    /// decoded at once (`Library.loadSound`) or opened for streaming.
    fn samples(&mut self, resource: &str, streaming: bool) -> Option<Samples> {
        if let Some(buffer) = self.buffers.get(resource) {
            return Some(Samples::buffer(buffer.clone()));
        }
        if self.failed.contains(resource) {
            return None;
        }
        let bytes = read_resource(&self.assets, resource).map_err(|err| err.to_string());
        let loaded = bytes.and_then(|bytes| {
            if streaming {
                Samples::stream(bytes)
            } else {
                let buffer = Arc::new(decode(bytes)?);
                self.buffers.insert(resource.to_string(), buffer.clone());
                Ok(Samples::buffer(buffer))
            }
        });
        match loaded {
            Ok(samples) => Some(samples),
            Err(err) => {
                tracing::warn!("Could not load sound file {resource}: {err}");
                self.failed.insert(resource.to_string());
                None
            }
        }
    }
}

/// A sound that plays: an entry of `SoundManager.field_148629_h`
/// (playingSounds) with the paulscode `Source` behind it.
struct Playing {
    control: Arc<VoiceControl>,
    sound: PositionedSound,
    /// The volume factor of the `SoundPoolEntry` that plays
    /// (`field_148627_j`).
    entry_volume: f64,
    /// The category of the event (`field_148628_k`).
    category: SoundCategory,
    /// `Source.distOrRoll`.
    dist_or_roll: f32,
    /// `Source.sourceVolume`.
    source_volume: f32,
    /// Whether the `SoundManager` knows the sound. It does not for the
    /// client's own sounds ([`Audio::play_client`]), which no category
    /// slider, pause or `stopAllSounds` reaches.
    managed: bool,
}

impl Playing {
    /// `Source.positionChanged`: the gain paulscode sets on the OpenAL
    /// source, and what OpenAL makes of it for the listener.
    fn refresh(&self, listener: &Listener, master: f32) {
        let distance = distance(self.sound.pos, listener.pos);
        let gain = attenuation_gain(self.sound.attenuation, distance, self.dist_or_roll)
            * self.source_volume
            * master;
        let (left, right) = pan(listener, self.sound.pos);
        self.control.set_gains(gain, gain * left, gain * right);
    }
}

/// One kind of paulscode `Channel`s (`Library.normalChannels` or
/// `streamingChannels`) with the sources that play on them.
struct ChannelPool {
    channels: Vec<Option<Playing>>,
    /// `Library.nextNormalChannel` / `nextStreamingChannel`.
    next: usize,
}

impl ChannelPool {
    fn new(size: usize) -> Self {
        ChannelPool {
            channels: (0..size).map(|_| None).collect(),
            next: 0,
        }
    }

    /// `Library.getNextChannel`, then `Source.play` on that channel: the
    /// next channel that plays nothing, else simply the next one, as no
    /// source of the game has priority. The sound it played ends.
    fn attach(&mut self, playing: Playing) {
        let count = self.channels.len();
        if count == 0 {
            playing.control.finish();
            return;
        }
        let channel = (0..count)
            .map(|offset| (self.next + offset) % count)
            .find(|&channel| self.is_free(channel))
            .unwrap_or(self.next);
        if let Some(old) = self.channels[channel].replace(playing) {
            old.control.stop();
        }
        self.next = (channel + 1) % count;
    }

    fn is_free(&self, channel: usize) -> bool {
        match &self.channels[channel] {
            Some(playing) => !playing.control.is_playing(),
            None => true,
        }
    }

    /// Forget the sounds that have ended.
    fn reap(&mut self) {
        for channel in 0..self.channels.len() {
            if self.is_free(channel) {
                self.channels[channel] = None;
            }
        }
    }

    fn playing(&self) -> impl Iterator<Item = &Playing> {
        self.channels.iter().flatten()
    }

    fn playing_mut(&mut self) -> impl Iterator<Item = &mut Playing> {
        self.channels.iter_mut().flatten()
    }
}

/// What `SoundManager.playSound` settles before it starts a sound.
#[derive(Debug, Clone, PartialEq)]
struct Prepared {
    entry: SoundPoolEntry,
    category: SoundCategory,
    /// The attenuation distance.
    dist_or_roll: f32,
    volume: f32,
    pitch: f32,
}

fn warn_once(warned: &mut HashSet<String>, message: String) {
    if !warned.contains(&message) {
        tracing::warn!("{message}");
        warned.insert(message);
    }
}

/// The sound engine. Silent (but fully usable) when there is no audio
/// device or the sound assets are missing.
///
/// The game loop calls [`Audio::set_listener`] once a frame while a world
/// is shown (`Minecraft.runGameLoop`) and [`Audio::tick`] once a tick while
/// the game is not paused (`Minecraft.runTick`).
pub struct Audio {
    /// `SoundHandler.field_147697_e`.
    registry: SoundRegistry,
    /// The running sound system; `None` for a silent engine.
    engine: Option<Engine>,
    listener: Listener,
    /// `GameSettings.mapSoundLevels`, by `getCategoryId`.
    levels: [f32; 9],
    normal: ChannelPool,
    streaming: ChannelPool,
    /// `SoundManager.field_148618_g`: the ticks so far.
    ticks: i32,
    /// `SoundManager.field_148626_m`: sounds to play at a later tick.
    delayed: Vec<(i32, PositionedSound)>,
    random: JavaRandom,
    /// The warnings given so far; each is given once.
    warned: HashSet<String>,
}

impl Default for Audio {
    /// A silent engine: no sounds, no device.
    fn default() -> Self {
        // `new Random()`.
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos() as i64);
        Audio {
            registry: SoundRegistry::default(),
            engine: None,
            listener: Listener::default(),
            levels: [1.0; 9],
            normal: ChannelPool::new(NORMAL_CHANNELS),
            streaming: ChannelPool::new(STREAMING_CHANNELS),
            ticks: 0,
            delayed: Vec::new(),
            random: JavaRandom::new(seed),
            warned: HashSet::new(),
        }
    }
}

impl fmt::Debug for Audio {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Audio")
            .field("events", &self.registry.events.len())
            .field("active", &self.is_active())
            .field("levels", &self.levels)
            .finish_non_exhaustive()
    }
}

impl Audio {
    /// `SoundHandler` + `SoundManager.loadSoundSystem`: read the sound
    /// events of `sounds.json` and start the sound system.
    ///
    /// As in the original the output device is opened on a thread of its
    /// own, and sounds played before that is done are dropped. Without
    /// assets, or when no device opens, the engine stays silent.
    pub fn new(assets: Option<&Assets>) -> Self {
        let mut audio = Audio::default();
        if let Some(assets) = assets {
            audio.registry = SoundRegistry::load(assets);
            audio.engine = Engine::start(assets.clone());
        }
        audio
    }

    /// `SoundHandler.onResourceManagerReload`, after the resource packs
    /// changed: stop every sound, read `sounds.json` again and forget the
    /// decoded sounds. The output device stays open.
    pub fn reload(&mut self, assets: Option<&Assets>) {
        self.stop_all();
        self.warned.clear();
        self.registry = assets.map(SoundRegistry::load).unwrap_or_default();
        let Some(assets) = assets else { return };
        let running = self.engine.as_ref().is_some_and(|engine| {
            engine
                .commands
                .send(Command::Reload(assets.clone()))
                .is_ok()
        });
        if !running {
            self.engine = Engine::start(assets.clone());
        }
    }

    /// Whether sounds can be heard: the sound system has started
    /// (`SoundManager.field_148617_f`). It does so shortly after
    /// [`Audio::new`], on its own thread.
    pub fn is_active(&self) -> bool {
        self.engine
            .as_ref()
            .is_some_and(|engine| engine.shared.loaded.load(Ordering::Acquire))
    }

    /// `SoundHandler.func_147680_a(name) != null`: whether `sounds.json`
    /// has this event.
    pub fn has_event(&self, name: &str) -> bool {
        self.registry
            .events
            .contains_key(&ResourceLocation::parse(name))
    }

    /// How many sound events `sounds.json` registered.
    pub fn event_count(&self) -> usize {
        self.registry.events.len()
    }

    /// `SoundManager.setListener`: the listener's position and facing
    /// (vanilla yaw/pitch in degrees).
    ///
    /// `Minecraft.runGameLoop` passes the player's position and angles of
    /// the frame, which for the client's own player is at the eyes. Every
    /// sound that plays is attenuated and panned anew.
    pub fn set_listener(&mut self, pos: [f32; 3], yaw: f32, pitch: f32) {
        self.listener = Listener::facing(pos, yaw, pitch);
        self.refresh_voices();
    }

    /// `GameSettings.getSoundLevel` for a category (0–1).
    ///
    /// Like `GameSettings.setSoundLevel` it reaches the sounds that play:
    /// they follow the slider of their category and stop when it is turned
    /// down to zero (`SoundManager.func_148601_a`), and the master volume
    /// is the gain of everything, which stops all sounds at zero
    /// (`SoundHandler.setSoundLevel`). The original stores a category's new
    /// level only after it has applied the previous one to the playing
    /// sounds; here they get the new one.
    pub fn set_volume(&mut self, category: SoundCategory, volume: f32) {
        if self.levels[category.id()] == volume {
            return;
        }
        if category == SoundCategory::Master && volume <= 0.0 {
            self.stop_all();
        }
        self.levels[category.id()] = volume;
        if category == SoundCategory::Master {
            // `SoundSystem.setMasterVolume`: the listener's gain.
            self.refresh_voices();
            return;
        }
        let (listener, master) = (self.listener, self.master());
        let pools = [&mut self.normal, &mut self.streaming];
        for playing in pools.into_iter().flat_map(ChannelPool::playing_mut) {
            if !playing.managed || playing.category != category {
                continue;
            }
            let level = normalized_volume(playing.sound.volume, playing.entry_volume, volume);
            if level <= 0.0 {
                playing.control.stop();
            } else {
                // `SoundSystem.setVolume`.
                playing.source_volume = level;
                playing.refresh(&listener, master);
            }
        }
    }

    /// `World.playSound(x, y, z, name, volume, pitch, false)`: a positioned
    /// sound with linear attenuation.
    ///
    /// It fades out over `16 * max(volume, 1)` blocks. A sound that starts
    /// farther away than that is not started at all: paulscode would play
    /// it at a gain of zero, and a server does not even send it
    /// (`WorldManager.playSound`).
    pub fn play_at(&mut self, name: &str, pos: [f32; 3], volume: f32, pitch: f32) {
        self.play_sound(PositionedSound::at(name, volume, pitch, pos));
    }

    /// `SoundHandler.playDelayedSound`: [`Audio::play_at`], `delay` ticks
    /// from now. `WorldClient.playSound` with `distanceDelay` uses it for
    /// sounds more than 10 blocks away, at 2 blocks a tick.
    pub fn play_delayed(&mut self, name: &str, pos: [f32; 3], volume: f32, pitch: f32, delay: i32) {
        let sound = PositionedSound::at(name, volume, pitch, pos);
        self.delayed.push((self.ticks.wrapping_add(delay), sound));
    }

    /// `PositionedSoundRecord.func_147674_a(name, pitch)`: an unpositioned
    /// (GUI) sound at volume 0.25.
    ///
    /// For the original that is a sound without attenuation at the world's
    /// origin. The files it plays this way (`random/click.ogg`,
    /// `portal/trigger.ogg`) are stereo, which OpenAL plays as they are; a
    /// mono file of a resource pack would be panned to where the origin
    /// lies for the listener, here as there.
    pub fn play_ui(&mut self, name: &str, pitch: f32) {
        self.play_sound(PositionedSound::master(name, pitch));
    }

    /// `SoundManager.playSound(name, volume)`, the client's own addition
    /// behind `AudioManager.playSound`: `client/sound/<name>.ogg` as a
    /// streaming sound outside every category, at the master volume only.
    pub fn play_client(&mut self, name: &str, volume: f32) {
        if !self.is_active() || self.master() <= 0.0 {
            return;
        }
        let file = ResourceLocation::parse(&format!("client/sound/{name}.ogg"));
        let playing = Playing {
            control: Arc::default(),
            sound: PositionedSound {
                location: file.clone(),
                volume,
                pitch: 1.0,
                pos: [0.0; 3],
                attenuation: Attenuation::None,
            },
            entry_volume: 1.0,
            category: SoundCategory::Master,
            // `SoundSystemConfig.getDefaultRolloff`, of no use without
            // attenuation.
            dist_or_roll: 0.03,
            // `Library.setVolume` keeps a volume within 0–1.
            source_volume: if positive(volume) {
                volume.min(1.0)
            } else {
                0.0
            },
            managed: false,
        };
        self.start(playing, &file, true, 1.0);
    }

    /// `SoundManager.updateAllSounds`, once per tick: forget the sounds that
    /// have ended and start the delayed ones that are due.
    pub fn tick(&mut self) {
        self.ticks = self.ticks.wrapping_add(1);
        self.normal.reap();
        self.streaming.reap();
        if self.delayed.is_empty() {
            return;
        }
        let ticks = self.ticks;
        let (due, later) = std::mem::take(&mut self.delayed)
            .into_iter()
            .partition(|(tick, _)| ticks >= *tick);
        self.delayed = later;
        for (_, sound) in due {
            self.play_sound(sound);
        }
    }

    /// `SoundManager.stopAllSounds`
    pub fn stop_all(&mut self) {
        for pool in [&mut self.normal, &mut self.streaming] {
            for channel in &mut pool.channels {
                if channel.as_ref().is_some_and(|playing| playing.managed)
                    && let Some(playing) = channel.take()
                {
                    playing.control.stop();
                }
            }
        }
        self.delayed.clear();
    }

    /// `SoundManager.pauseAllSounds`: hold every sound that plays, as
    /// `Minecraft.displayInGameMenu` does for a single-player game. Sounds
    /// started afterwards (the buttons of the menu) play.
    pub fn pause_all(&mut self) {
        self.set_paused(true);
    }

    /// `SoundManager.resumeAllSounds`: let the paused sounds go on, as
    /// `Minecraft.displayGuiScreen(null)` does.
    pub fn resume_all(&mut self) {
        self.set_paused(false);
    }

    fn set_paused(&mut self, paused: bool) {
        for playing in self.normal.playing().chain(self.streaming.playing()) {
            if playing.managed {
                playing.control.paused.store(paused, Ordering::Release);
            }
        }
    }

    /// `SoundSystem.getMasterVolume`: the listener's gain.
    fn master(&self) -> f32 {
        let level = self.levels[SoundCategory::Master.id()];
        if positive(level) { level } else { 0.0 }
    }

    /// `SoundManager.func_148595_a`: the slider of a category. The master
    /// volume is not one of them; it is the listener's gain.
    fn category_level(&self, category: SoundCategory) -> f32 {
        if category == SoundCategory::Master {
            1.0
        } else {
            self.levels[category.id()]
        }
    }

    /// `Library.listenerMoved`: every source's gain, for the listener and
    /// the master volume as they are now.
    fn refresh_voices(&self) {
        let master = self.master();
        for playing in self.normal.playing().chain(self.streaming.playing()) {
            playing.refresh(&self.listener, master);
        }
    }

    /// The decisions of `SoundManager.playSound` (func_148611_c): which
    /// file of the event plays, how loud and at what pitch, or `None` when
    /// nothing is to be played.
    fn prepare(&mut self, sound: &PositionedSound) -> Option<Prepared> {
        if self.master() <= 0.0 {
            tracing::debug!(
                "Skipped playing soundEvent: {}, master volume was zero",
                sound.location
            );
            return None;
        }
        let Some(event) = self.registry.events.get(&sound.location) else {
            warn_once(
                &mut self.warned,
                format!("Unable to play unknown soundEvent: {}", sound.location),
            );
            return None;
        };
        let Some(entry) = self.registry.pick(event, &mut self.random, 0) else {
            warn_once(
                &mut self.warned,
                format!("Unable to play empty soundEvent: {}", event.location),
            );
            return None;
        };
        let mut dist_or_roll = 16.0;
        if sound.volume > 1.0 {
            dist_or_roll *= sound.volume;
        }
        let category = event.category;
        let volume = normalized_volume(sound.volume, entry.volume, self.category_level(category));
        let pitch = normalized_pitch(sound.pitch, entry.pitch);
        if !positive(volume) {
            tracing::debug!("Skipped playing sound {}, volume was zero.", entry.location);
            return None;
        }
        let distance = distance(sound.pos, self.listener.pos);
        if !positive(attenuation_gain(sound.attenuation, distance, dist_or_roll)) {
            tracing::debug!("Skipped playing sound {}, out of range.", entry.location);
            return None;
        }
        Some(Prepared {
            entry,
            category,
            dist_or_roll,
            volume,
            pitch,
        })
    }

    /// `SoundManager.playSound` (func_148611_c).
    fn play_sound(&mut self, sound: PositionedSound) {
        // Nothing plays before the sound system has started.
        if !self.is_active() {
            return;
        }
        let Some(prepared) = self.prepare(&sound) else {
            return;
        };
        tracing::debug!(
            "Playing sound {} for event {}",
            prepared.entry.location,
            sound.location
        );
        let playing = Playing {
            control: Arc::default(),
            sound,
            entry_volume: prepared.entry.volume,
            category: prepared.category,
            dist_or_roll: prepared.dist_or_roll,
            source_volume: prepared.volume,
            managed: true,
        };
        self.start(
            playing,
            &prepared.entry.location,
            prepared.entry.streaming,
            prepared.pitch,
        );
    }

    /// Hand a sound to the sound thread and put it on a channel.
    fn start(&mut self, playing: Playing, file: &ResourceLocation, streaming: bool, pitch: f32) {
        let Some(engine) = &self.engine else { return };
        playing.refresh(&self.listener, self.master());
        let request = PlayRequest {
            resource: file.resource(),
            streaming,
            pitch,
            control: playing.control.clone(),
        };
        if engine.commands.send(Command::Play(request)).is_err() {
            // The sound thread is gone.
            engine.shared.loaded.store(false, Ordering::Release);
            return;
        }
        let pool = if streaming {
            &mut self.streaming
        } else {
            &mut self.normal
        };
        pool.attach(playing);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::AssetIndex;
    use crate::resource_packs::PackSource;

    const SOUNDS: &str = r#"{
        "dig.stone": {
            "category": "block",
            "sounds": ["dig/stone1", "dig/stone2", "dig/stone3", "dig/stone4"]
        },
        "gui.button.press": {"category": "master", "sounds": ["random/click"]},
        "random.bow": {
            "category": "neutral",
            "sounds": [{"name": "random/bow", "volume": 0.5, "pitch": 1.5, "weight": 3}]
        },
        "records.cat": {
            "category": "record",
            "sounds": [{"name": "records/cat", "stream": true}]
        },
        "music.game": {
            "category": "music",
            "sounds": [
                {"name": "music/game/calm1", "stream": true},
                {"name": "music/game/calm2", "stream": true}
            ]
        },
        "music.game.creative": {
            "category": "music",
            "sounds": [
                {"name": "music.game", "type": "event"},
                {"name": "music/game/creative/creative1", "stream": true}
            ]
        }
    }"#;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    fn registry(json: &str) -> SoundRegistry {
        let mut registry = SoundRegistry::default();
        registry.load_json("minecraft", json, &|_| true).unwrap();
        registry
    }

    fn event<'a>(registry: &'a SoundRegistry, name: &str) -> &'a SoundEvent {
        &registry.events[&ResourceLocation::parse(name)]
    }

    fn files(event: &SoundEvent) -> Vec<String> {
        event
            .accessors
            .iter()
            .map(|accessor| match accessor {
                Accessor::File { entry, .. } => entry.location.to_string(),
                Accessor::Event(location) => format!("event {location}"),
            })
            .collect()
    }

    /// An engine with a registry but no device or sound thread.
    fn silent(json: &str) -> Audio {
        Audio {
            registry: registry(json),
            ..Audio::default()
        }
    }

    /// An engine whose "sound thread" is the test.
    fn engine(json: &str) -> (Audio, mpsc::Receiver<Command>) {
        let (commands, receiver) = mpsc::channel();
        let shared = Arc::new(EngineShared {
            loaded: AtomicBool::new(true),
        });
        let audio = Audio {
            engine: Some(Engine { commands, shared }),
            ..silent(json)
        };
        (audio, receiver)
    }

    /// The sounds handed to the sound thread since the last call.
    fn played(receiver: &mpsc::Receiver<Command>) -> Vec<PlayRequest> {
        receiver
            .try_iter()
            .filter_map(|command| match command {
                Command::Play(request) => Some(request),
                Command::Reload(_) => None,
            })
            .collect()
    }

    fn occupied(pool: &ChannelPool) -> usize {
        pool.playing().count()
    }

    #[test]
    fn resource_locations_split_at_the_colon() {
        let plain = ResourceLocation::parse("dig.stone");
        assert_eq!(
            (plain.domain.as_str(), plain.path.as_str()),
            ("minecraft", "dig.stone")
        );
        let other = ResourceLocation::parse("MyMod:thing");
        assert_eq!(
            (other.domain.as_str(), other.path.as_str()),
            ("mymod", "thing")
        );
        // A domain needs two letters, and only the first colon splits.
        assert_eq!(
            ResourceLocation::parse("a:b:c").to_string(),
            "minecraft:b:c"
        );
        assert_eq!(ResourceLocation::parse(":b").to_string(), "minecraft:b");
        assert_eq!(ResourceLocation::new("", "x").to_string(), "minecraft:x");
        assert_eq!(
            ResourceLocation::new("minecraft", "sounds/dig/stone1.ogg").resource(),
            "minecraft/sounds/dig/stone1.ogg"
        );
    }

    #[test]
    fn categories_have_their_names() {
        for (id, category) in SoundCategory::ALL.into_iter().enumerate() {
            assert_eq!(category.id(), id);
            assert_eq!(SoundCategory::from_name(category.name()), Some(category));
        }
        assert_eq!(
            SoundCategory::from_name("record"),
            Some(SoundCategory::Records)
        );
        assert_eq!(
            SoundCategory::from_name("hostile"),
            Some(SoundCategory::Mobs)
        );
        assert_eq!(
            SoundCategory::from_name("neutral"),
            Some(SoundCategory::Animals)
        );
        assert_eq!(SoundCategory::from_name("records"), None);
    }

    #[test]
    fn sounds_json_has_string_and_object_entries() {
        let lists: HashMap<String, SoundList> =
            parse_sounds_json(SOUNDS).unwrap().into_iter().collect();
        assert_eq!(lists.len(), 6);

        let stone = &lists["dig.stone"];
        assert_eq!(stone.category, SoundCategory::Blocks);
        assert!(!stone.replace);
        assert_eq!(stone.entries.len(), 4);
        assert_eq!(
            stone.entries[0],
            SoundEntry {
                name: "dig/stone1".to_string(),
                volume: 1.0,
                pitch: 1.0,
                weight: 1,
                kind: EntryType::File,
                streaming: false,
            }
        );

        let bow = &lists["random.bow"].entries[0];
        assert_eq!((bow.volume, bow.pitch, bow.weight), (0.5, 1.5, 3));
        assert!(lists["records.cat"].entries[0].streaming);
        let creative = &lists["music.game.creative"].entries;
        assert_eq!(creative[0].kind, EntryType::SoundEvent);
        assert_eq!(creative[0].name, "music.game");
        assert_eq!(creative[1].kind, EntryType::File);

        // No category is the master category, no sounds is an empty event.
        let lists = parse_sounds_json(r#"{"x": {"replace": true}}"#).unwrap();
        assert_eq!(lists[0].1.category, SoundCategory::Master);
        assert!(lists[0].1.replace && lists[0].1.entries.is_empty());
    }

    #[test]
    fn sounds_json_is_read_as_leniently_as_gson_does() {
        let lists = parse_sounds_json(
            "\u{feff}{\"x\": {\"replace\": \"TRUE\", \"sounds\": [
                {\"name\": 12, \"stream\": \"true\", \"weight\": 2.9, \"type\": \"file\"},
                {\"name\": \"y\", \"stream\": 1}
            ]}}",
        )
        .unwrap();
        let list = &lists[0].1;
        assert!(list.replace);
        assert_eq!(list.entries[0].name, "12");
        assert!(list.entries[0].streaming);
        assert_eq!(list.entries[0].weight, 2);
        assert!(!list.entries[1].streaming);
    }

    #[test]
    fn one_bad_event_rejects_the_whole_file() {
        for bad in [
            r#"{"x": {"category": "blocks"}}"#,
            r#"{"x": {"category": null}}"#,
            r#"{"x": {"replace": []}}"#,
            r#"{"x": {"sounds": "dig/stone1"}}"#,
            r#"{"x": {"sounds": [7]}}"#,
            r#"{"x": {"sounds": [{"volume": 1}]}}"#,
            r#"{"x": {"sounds": [{"name": "a", "type": "sound"}]}}"#,
            r#"{"x": {"sounds": [{"name": "a", "volume": 0}]}}"#,
            r#"{"x": {"sounds": [{"name": "a", "volume": "1"}]}}"#,
            r#"{"x": {"sounds": [{"name": "a", "pitch": -1}]}}"#,
            r#"{"x": {"sounds": [{"name": "a", "weight": 0}]}}"#,
            r#"{"x": {"sounds": [{"name": "a", "weight": 0.5}]}}"#,
            r#"{"x": {"sounds": [{"name": "a", "stream": {}}]}}"#,
            r#"{"x": []}"#,
            r#"{"x": {"#,
        ] {
            assert!(parse_sounds_json(bad).is_err(), "{bad}");
            // The good events of the file are lost with it.
            let good = r#""ok": {"sounds": ["a"]}"#;
            let both = bad.replacen('{', &format!("{{{good}, "), 1);
            let mut registry = SoundRegistry::default();
            assert!(
                registry.load_json("minecraft", &both, &|_| true).is_err(),
                "{both}"
            );
            assert!(registry.events.is_empty());
        }
        assert!(parse_sounds_json("[]").is_err());
        assert!(parse_sounds_json("").is_err());
    }

    #[test]
    fn events_are_registered_with_their_files() {
        let registry = registry(SOUNDS);
        let stone = event(&registry, "dig.stone");
        assert_eq!(stone.category, SoundCategory::Blocks);
        assert_eq!(
            files(stone),
            [
                "minecraft:sounds/dig/stone1.ogg",
                "minecraft:sounds/dig/stone2.ogg",
                "minecraft:sounds/dig/stone3.ogg",
                "minecraft:sounds/dig/stone4.ogg",
            ]
        );
        assert_eq!(
            event(&registry, "random.bow").accessors,
            [Accessor::File {
                entry: SoundPoolEntry {
                    location: ResourceLocation::new("minecraft", "sounds/random/bow.ogg"),
                    pitch: 1.5,
                    volume: 0.5,
                    streaming: false,
                },
                weight: 3,
            }]
        );
        assert_eq!(
            files(event(&registry, "music.game.creative")),
            [
                "event minecraft:music.game",
                "minecraft:sounds/music/game/creative/creative1.ogg",
            ]
        );
        assert_eq!(registry.missing, 0);
    }

    #[test]
    fn a_later_sounds_json_adds_to_an_event_or_replaces_it() {
        let mut registry = registry(SOUNDS);
        let pack = r#"{
            "dig.stone": {"category": "master", "sounds": ["dig/custom"]},
            "gui.button.press": {
                "replace": true,
                "category": "block",
                "sounds": ["custom/click1", "custom/click2"]
            },
            "new.event": {"sounds": ["new"]}
        }"#;
        registry.load_json("minecraft", pack, &|_| true).unwrap();

        // Added to: the event keeps its category.
        let stone = event(&registry, "dig.stone");
        assert_eq!(stone.accessors.len(), 5);
        assert_eq!(files(stone)[4], "minecraft:sounds/dig/custom.ogg");
        assert_eq!(stone.category, SoundCategory::Blocks);
        // Replaced: a new event.
        let press = event(&registry, "gui.button.press");
        assert_eq!(
            files(press),
            [
                "minecraft:sounds/custom/click1.ogg",
                "minecraft:sounds/custom/click2.ogg"
            ]
        );
        assert_eq!(press.category, SoundCategory::Blocks);
        assert_eq!(
            event(&registry, "new.event").category,
            SoundCategory::Master
        );
        assert_eq!(registry.events.len(), 7);
    }

    #[test]
    fn files_that_do_not_exist_are_left_out() {
        let mut registry = SoundRegistry::default();
        let exists = |file: &ResourceLocation| !file.path.ends_with("stone2.ogg");
        registry.load_json("minecraft", SOUNDS, &exists).unwrap();
        assert_eq!(
            files(event(&registry, "dig.stone")),
            [
                "minecraft:sounds/dig/stone1.ogg",
                "minecraft:sounds/dig/stone3.ogg",
                "minecraft:sounds/dig/stone4.ogg",
            ]
        );
        assert_eq!(registry.missing, 1);
    }

    #[test]
    fn entries_are_in_the_domain_of_their_event_unless_they_name_one() {
        let mut registry = SoundRegistry::default();
        let json = r#"{"a": {"sounds": [
            "x",
            "minecraft:y",
            {"name": "b", "type": "event"},
            {"name": "minecraft:b", "type": "event"}
        ]}}"#;
        registry.load_json("mymod", json, &|_| true).unwrap();
        assert_eq!(
            files(&registry.events[&ResourceLocation::new("mymod", "a")]),
            [
                "mymod:sounds/x.ogg",
                "minecraft:sounds/y.ogg",
                "event mymod:b",
                // The original's slip: the whole name is the path.
                "event minecraft:minecraft:b",
            ]
        );
    }

    #[test]
    fn events_can_refer_to_other_events() {
        let registry = registry(SOUNDS);
        let creative = event(&registry, "music.game.creative");
        // Both sounds of music.game and the event's own.
        assert_eq!(registry.weight(creative, 0), 3);
        let mut random = JavaRandom::new(7);
        let mut counts: HashMap<String, u32> = HashMap::new();
        for _ in 0..3000 {
            let entry = registry.pick(creative, &mut random, 0).unwrap();
            assert!(entry.streaming);
            *counts.entry(entry.location.path).or_default() += 1;
        }
        assert_eq!(counts.len(), 3);
        for name in ["calm1", "calm2", "creative/creative1"] {
            let count = counts[&format!("sounds/music/game/{name}.ogg")];
            assert!((900..1100).contains(&count), "{name}: {count}");
        }
    }

    #[test]
    fn missing_and_circular_references_weigh_nothing() {
        let registry = registry(
            r#"{
                "empty": {},
                "lost": {"sounds": [{"name": "nowhere", "type": "event"}]},
                "half": {"sounds": [{"name": "nowhere", "type": "event"}, "a"]},
                "self": {"sounds": [{"name": "self", "type": "event"}]},
                "ping": {"sounds": [{"name": "pong", "type": "event"}]},
                "pong": {"sounds": [{"name": "ping", "type": "event"}]}
            }"#,
        );
        let mut random = JavaRandom::new(1);
        for name in ["empty", "lost", "self", "ping", "pong"] {
            let event = event(&registry, name);
            assert_eq!(registry.weight(event, 0), 0, "{name}");
            assert_eq!(registry.pick(event, &mut random, 0), None, "{name}");
        }
        let half = event(&registry, "half");
        assert_eq!(registry.weight(half, 0), 1);
        for _ in 0..20 {
            let entry = registry.pick(half, &mut random, 0).unwrap();
            assert_eq!(entry.location.path, "sounds/a.ogg");
        }
    }

    #[test]
    fn sounds_are_picked_by_weight() {
        let registry = registry(
            r#"{"e": {"sounds": [
                {"name": "a", "weight": 1},
                {"name": "b", "weight": 3},
                {"name": "c", "weight": 6}
            ]}}"#,
        );
        let event = event(&registry, "e");
        assert_eq!(registry.weight(event, 0), 10);
        let mut random = JavaRandom::new(1234);
        let mut counts = [0u32; 3];
        for _ in 0..10_000 {
            let entry = registry.pick(event, &mut random, 0).unwrap();
            let index = ["sounds/a.ogg", "sounds/b.ogg", "sounds/c.ogg"]
                .iter()
                .position(|path| *path == entry.location.path)
                .unwrap();
            counts[index] += 1;
        }
        assert!((850..1150).contains(&counts[0]), "{counts:?}");
        assert!((2800..3200).contains(&counts[1]), "{counts:?}");
        assert!((5800..6200).contains(&counts[2]), "{counts:?}");

        // The roll walks down the list as the original's does: a roll of
        // `nextInt(10)` below 1 is "a", below 4 "b", else "c".
        let mut rolls = JavaRandom::new(99);
        let mut picks = JavaRandom::new(99);
        for _ in 0..200 {
            let expected = match rolls.next_int_bounded(10) {
                0 => "sounds/a.ogg",
                1..=3 => "sounds/b.ogg",
                _ => "sounds/c.ogg",
            };
            let entry = registry.pick(event, &mut picks, 0).unwrap();
            assert_eq!(entry.location.path, expected);
        }
    }

    #[test]
    fn volume_and_pitch_are_clamped() {
        // getNormalizedVolume: sound × entry × category, within 0–1.
        assert_eq!(normalized_volume(1.0, 1.0, 1.0), 1.0);
        assert_eq!(normalized_volume(0.5, 0.5, 0.5), 0.125);
        assert_eq!(normalized_volume(4.0, 1.0, 1.0), 1.0);
        assert_eq!(normalized_volume(4.0, 1.0, 0.125), 0.5);
        assert_eq!(normalized_volume(1.0, 3.0, 1.0), 1.0);
        assert_eq!(normalized_volume(-1.0, 1.0, 1.0), 0.0);
        assert_eq!(normalized_volume(1.0, 1.0, 0.0), 0.0);
        // getNormalizedPitch: sound × entry, within 0.5–2.
        assert_eq!(normalized_pitch(1.0, 1.0), 1.0);
        assert_eq!(normalized_pitch(1.0, 1.5), 1.5);
        assert_eq!(normalized_pitch(0.8, 0.5), 0.5);
        assert_eq!(normalized_pitch(0.1, 1.0), 0.5);
        assert_eq!(normalized_pitch(3.0, 1.0), 2.0);
        assert_eq!(normalized_pitch(1.5, 1.5), 2.0);
        assert_eq!(normalized_pitch(0.0, 1.0), 0.5);
    }

    #[test]
    fn attenuation_is_linear_up_to_the_attenuation_distance() {
        let linear = |distance| attenuation_gain(Attenuation::Linear, distance, 16.0);
        assert_eq!(linear(0.0), 1.0);
        assert_eq!(linear(4.0), 0.75);
        assert_eq!(linear(8.0), 0.5);
        assert_eq!(linear(12.0), 0.25);
        assert_eq!(linear(16.0), 0.0);
        assert_eq!(linear(100.0), 0.0);
        assert_eq!(linear(f32::NAN), 0.0);
        // A louder sound carries farther.
        assert_eq!(attenuation_gain(Attenuation::Linear, 32.0, 64.0), 0.5);
        assert_eq!(attenuation_gain(Attenuation::None, 1000.0, 16.0), 1.0);

        assert_eq!(distance([1.0, 2.0, 3.0], [1.0, 2.0, 3.0]), 0.0);
        assert_eq!(distance([3.0, 0.0, 0.0], [0.0, 4.0, 0.0]), 5.0);
        assert_eq!(distance([0.0, 64.0, 0.0], [2.0, 62.0, -1.0]), 3.0);
    }

    #[test]
    fn the_listener_faces_where_the_player_looks() {
        let look = |yaw, pitch| Listener::facing([0.0; 3], yaw, pitch).look;
        // As close as the sine table of `MathHelper` gets.
        let same = |a: [f32; 3], b: [f32; 3]| (0..3).all(|i| (a[i] - b[i]).abs() < 0.01);
        // Yaw 0 is south (+Z), 90 west (−X), 180 north, 270 east.
        assert!(same(look(0.0, 0.0), [0.0, 0.0, 1.0]));
        assert!(same(look(90.0, 0.0), [-1.0, 0.0, 0.0]));
        assert!(same(look(180.0, 0.0), [0.0, 0.0, -1.0]));
        assert!(same(look(270.0, 0.0), [1.0, 0.0, 0.0]));
        assert!(same(look(-90.0, 0.0), [1.0, 0.0, 0.0]));
        // A positive pitch looks down.
        assert!(same(look(0.0, 90.0), [0.0, -1.0, 0.0]));
        assert!(same(look(0.0, -90.0), [0.0, 1.0, 0.0]));
        assert!(same(look(0.0, 45.0), [0.0, -FRAC_1_SQRT_2, FRAC_1_SQRT_2]));

        let level = Listener::facing([1.0, 2.0, 3.0], 37.0, 0.0);
        assert_eq!(level.pos, [1.0, 2.0, 3.0]);
        assert!(same(level.up, [0.0, 1.0, 0.0]));
        // Looking down, the top of the head points ahead.
        assert!(same(
            Listener::facing([0.0; 3], 0.0, 90.0).up,
            [0.0, 0.0, 1.0]
        ));
        assert!(same(Listener::default().look, look(180.0, 0.0)));
    }

    #[test]
    fn mono_sounds_are_panned_to_their_side() {
        let pos = [10.0, 64.0, 10.0];
        let sides = |listener: &Listener, right: [f32; 3], left: [f32; 3]| {
            let (l, r) = pan(listener, right);
            assert!(r > 0.95 && l < 0.2, "{right:?}: {l} {r}");
            let (l, r) = pan(listener, left);
            assert!(l > 0.95 && r < 0.2, "{left:?}: {l} {r}");
        };
        // Yaw 0 looks along +Z: −X is to the right, +X to the left.
        let south = Listener::facing(pos, 0.0, 0.0);
        sides(&south, [5.0, 64.0, 10.0], [15.0, 64.0, 10.0]);
        // Yaw 90 looks along −X: −Z is to the right, +Z to the left.
        let west = Listener::facing(pos, 90.0, 0.0);
        sides(&west, [10.0, 64.0, 5.0], [10.0, 64.0, 15.0]);
        // And so on around the compass.
        let north = Listener::facing(pos, 180.0, 0.0);
        sides(&north, [15.0, 64.0, 10.0], [5.0, 64.0, 10.0]);
        let east = Listener::facing(pos, -90.0, 0.0);
        sides(&east, [10.0, 64.0, 15.0], [10.0, 64.0, 5.0]);
        // Looking down turns nothing round.
        let down = Listener::facing(pos, 0.0, 60.0);
        sides(&down, [5.0, 64.0, 10.0], [15.0, 64.0, 10.0]);

        // The law itself, for a listener that looks along +Z exactly.
        let south = Listener {
            pos,
            look: [0.0, 0.0, 1.0],
            up: [0.0, 1.0, 0.0],
        };
        let both = |at: [f32; 3], l: f32, r: f32| {
            let (left, right) = pan(&south, at);
            assert!(close(left, l) && close(right, r), "{at:?}: {left} {right}");
        };
        let half = FRAC_1_SQRT_2;
        both([5.0, 64.0, 10.0], 0.0, 1.0);
        both([15.0, 64.0, 10.0], 1.0, 0.0);
        // Ahead and behind are in the middle.
        both([10.0, 64.0, 30.0], half, half);
        both([10.0, 64.0, -30.0], half, half);
        // Half right, in front and behind, and half left.
        both([5.0, 64.0, 15.0], 0.5, 0.75f32.sqrt());
        both([5.0, 64.0, 5.0], 0.5, 0.75f32.sqrt());
        both([15.0, 64.0, 5.0], 0.75f32.sqrt(), 0.5);
        // The distance does not matter, only the direction.
        both([9.0, 64.0, 11.0], 0.5, 0.75f32.sqrt());
        both([-90.0, 64.0, 110.0], 0.5, 0.75f32.sqrt());
        // In the listener's plane the power is constant.
        for angle in 0..36 {
            let (sin, cos) = (angle as f32 * 10.0).to_radians().sin_cos();
            let (left, right) = pan(&south, [10.0 + sin * 3.0, 64.0, 10.0 + cos * 3.0]);
            assert!(close(left * left + right * right, 1.0), "{angle}");
        }
        // Above, below and inside the head a sound is "ambient".
        both([10.0, 80.0, 10.0], half, half);
        both([10.0, 0.0, 10.0], half, half);
        both([10.0, 64.0, 10.0], half, half);
        // On its way up it is the louder of panned and ambient: 45° and 60°
        // up ahead, and 45° up to the right.
        both([10.0, 74.0, 20.0], 0.5, 0.5);
        both([10.0, 64.0 + 75.0f32.sqrt(), 15.0], 0.5 * half, 0.5 * half);
        both([0.0, 74.0, 10.0], half * (1.0 - half), half);
    }

    #[test]
    fn a_sound_is_prepared_as_sound_manager_plays_it() {
        let mut audio = silent(SOUNDS);
        let sound = PositionedSound::at("dig.stone", 1.0, 0.8, [0.0, 0.0, 8.0]);
        let prepared = audio.prepare(&sound).unwrap();
        assert_eq!(prepared.category, SoundCategory::Blocks);
        assert_eq!(prepared.dist_or_roll, 16.0);
        assert_eq!((prepared.volume, prepared.pitch), (1.0, 0.8));
        assert!(prepared.entry.location.path.starts_with("sounds/dig/stone"));
        assert!(!prepared.entry.streaming);

        // The entry's own volume and pitch are factors.
        let bow = PositionedSound::at("random.bow", 1.0, 1.0, [0.0; 3]);
        let prepared = audio.prepare(&bow).unwrap();
        assert_eq!((prepared.volume, prepared.pitch), (0.5, 1.5));
        let bow = PositionedSound::at("random.bow", 4.0, 2.0, [0.0; 3]);
        let prepared = audio.prepare(&bow).unwrap();
        assert_eq!((prepared.volume, prepared.pitch), (1.0, 2.0));
        // A volume above 1 makes the sound carry farther.
        assert_eq!(prepared.dist_or_roll, 64.0);

        // The category's slider is a factor too, the master volume is not.
        audio.set_volume(SoundCategory::Blocks, 0.5);
        audio.set_volume(SoundCategory::Master, 0.25);
        assert_eq!(audio.prepare(&sound).unwrap().volume, 0.5);
        audio.set_volume(SoundCategory::Blocks, 0.0);
        assert_eq!(audio.prepare(&sound), None);
        assert!(audio.prepare(&bow).is_some());
        audio.set_volume(SoundCategory::Master, 0.0);
        assert_eq!(audio.prepare(&bow), None);
    }

    #[test]
    fn ui_sounds_are_quiet_and_in_the_master_category() {
        let mut audio = silent(SOUNDS);
        let click = PositionedSound::master("gui.button.press", 1.0);
        assert_eq!(click.attenuation, Attenuation::None);
        // Every other slider at zero, and far from the origin.
        for category in SoundCategory::ALL {
            audio.set_volume(category, 0.0);
        }
        audio.set_volume(SoundCategory::Master, 1.0);
        audio.set_listener([5000.0, 64.0, -5000.0], 0.0, 0.0);
        let prepared = audio.prepare(&click).unwrap();
        assert_eq!(prepared.category, SoundCategory::Master);
        assert_eq!((prepared.volume, prepared.pitch), (0.25, 1.0));
        assert_eq!(prepared.entry.location.path, "sounds/random/click.ogg");
    }

    #[test]
    fn sounds_out_of_range_are_not_played() {
        let mut audio = silent(SOUNDS);
        audio.set_listener([100.0, 64.0, 100.0], 0.0, 0.0);
        let at = |distance: f32, volume: f32| {
            PositionedSound::at("dig.stone", volume, 1.0, [100.0, 64.0, 100.0 + distance])
        };
        assert!(audio.prepare(&at(0.0, 1.0)).is_some());
        assert!(audio.prepare(&at(15.9, 1.0)).is_some());
        assert_eq!(audio.prepare(&at(16.0, 1.0)), None);
        assert_eq!(audio.prepare(&at(40.0, 1.0)), None);
        // 16 × volume blocks for a volume above 1, still 16 below.
        assert!(audio.prepare(&at(40.0, 4.0)).is_some());
        assert_eq!(audio.prepare(&at(64.0, 4.0)), None);
        assert_eq!(audio.prepare(&at(16.0, 0.5)), None);
        assert!(audio.prepare(&at(15.0, 0.5)).is_some());
    }

    #[test]
    fn unknown_and_empty_events_are_ignored_with_one_warning() {
        let mut audio = silent(r#"{"empty": {"category": "block"}}"#);
        assert!(audio.has_event("empty"));
        assert!(audio.has_event("minecraft:empty"));
        assert!(!audio.has_event("dig.stone"));
        assert_eq!(audio.event_count(), 1);
        for _ in 0..3 {
            let unknown = PositionedSound::at("dig.stone", 1.0, 1.0, [0.0; 3]);
            assert_eq!(audio.prepare(&unknown), None);
            let empty = PositionedSound::at("empty", 1.0, 1.0, [0.0; 3]);
            assert_eq!(audio.prepare(&empty), None);
        }
        assert_eq!(audio.warned.len(), 2);
    }

    #[test]
    fn a_silent_engine_takes_every_call() {
        for mut audio in [Audio::default(), Audio::new(None), silent(SOUNDS)] {
            assert!(!audio.is_active());
            audio.set_listener([1.0, 2.0, 3.0], 45.0, 10.0);
            audio.set_volume(SoundCategory::Master, 0.5);
            audio.set_volume(SoundCategory::Blocks, 0.0);
            audio.play_at("dig.stone", [1.0, 2.0, 3.0], 1.0, 1.0);
            audio.play_at("no.such.sound", [1.0, 2.0, 3.0], 1.0, 1.0);
            audio.play_delayed("dig.stone", [1.0, 2.0, 3.0], 1.0, 1.0, 1);
            audio.play_ui("gui.button.press", 1.0);
            audio.play_client("message", 1.0);
            audio.pause_all();
            audio.resume_all();
            for _ in 0..3 {
                audio.tick();
            }
            audio.stop_all();
            audio.reload(None);
            assert_eq!(occupied(&audio.normal) + occupied(&audio.streaming), 0);
            assert_eq!(audio.event_count(), 0);
            assert!(!format!("{audio:?}").is_empty());
        }
    }

    #[test]
    fn audio_can_move_between_threads() {
        fn send_and_sync<T: Send + Sync>() {}
        send_and_sync::<Audio>();
        fn send<T: Send>() {}
        send::<Voice>();
        send::<Command>();
    }

    #[test]
    fn a_sound_goes_to_the_sound_thread_with_its_gains() {
        let (mut audio, receiver) = engine(SOUNDS);
        assert!(audio.is_active());
        audio.set_listener([0.0; 3], 0.0, 0.0);
        // Half the attenuation distance ahead.
        audio.play_at("dig.stone", [0.0, 0.0, 8.0], 1.0, 1.2);
        let requests = played(&receiver);
        assert_eq!(requests.len(), 1);
        let request = &requests[0];
        assert!(request.resource.starts_with("minecraft/sounds/dig/stone"));
        assert!(request.resource.ends_with(".ogg"));
        assert!(!request.streaming);
        assert_eq!(request.pitch, 1.2);
        let (gain, left, right) = request.control.gains();
        assert_eq!(gain, 0.5);
        assert!(close(left, 0.5 * FRAC_1_SQRT_2) && close(right, 0.5 * FRAC_1_SQRT_2));
        assert!(request.control.is_playing());
        assert_eq!(
            (occupied(&audio.normal), occupied(&audio.streaming)),
            (1, 0)
        );

        // To the right (−X) of a listener that looks along +Z.
        audio.play_at("dig.stone", [-4.0, 0.0, 0.0], 1.0, 1.0);
        let (gain, left, right) = played(&receiver)[0].control.gains();
        assert_eq!(gain, 0.75);
        assert!(left < 0.1 && right > 0.7, "{left} {right}");

        // Out of range, unknown, or silent: nothing is sent.
        audio.play_at("dig.stone", [0.0, 0.0, 16.0], 1.0, 1.0);
        audio.play_at("dig.dirt", [0.0; 3], 1.0, 1.0);
        audio.play_at("dig.stone", [0.0; 3], 0.0, 1.0);
        assert!(played(&receiver).is_empty());
        assert_eq!(occupied(&audio.normal), 2);
    }

    #[test]
    fn ui_sounds_have_no_attenuation() {
        let (mut audio, receiver) = engine(SOUNDS);
        // No world yet: the listener is at the origin, where the sound is.
        audio.play_ui("gui.button.press", 1.0);
        let request = played(&receiver).remove(0);
        assert_eq!(request.resource, "minecraft/sounds/random/click.ogg");
        let (gain, left, right) = request.control.gains();
        assert_eq!(gain, 0.25);
        assert!(close(left, 0.25 * FRAC_1_SQRT_2) && close(right, 0.25 * FRAC_1_SQRT_2));

        // In a world the origin is somewhere, here far to the right. The
        // stereo click plays at its gain wherever that is; a mono file
        // would come from there.
        audio.set_listener([1000.0, 0.0, 0.0], 0.0, 0.0);
        let (gain, left, right) = request.control.gains();
        assert_eq!(gain, 0.25);
        assert!(left < 0.03 && right > 0.24, "{left} {right}");
        audio.play_ui("gui.button.press", 0.5);
        let request = played(&receiver).remove(0);
        assert_eq!(request.pitch, 0.5);
        assert_eq!(request.control.gains().0, 0.25);
    }

    #[test]
    fn the_listener_and_the_sliders_reach_playing_sounds() {
        let (mut audio, receiver) = engine(SOUNDS);
        audio.play_at("dig.stone", [0.0, 0.0, 8.0], 1.0, 1.0);
        audio.play_at("random.bow", [0.0, 0.0, 8.0], 1.0, 1.0);
        let requests = played(&receiver);
        let (stone, bow) = (&requests[0].control, &requests[1].control);
        assert_eq!((stone.gains().0, bow.gains().0), (0.5, 0.25));

        audio.set_listener([0.0, 0.0, 4.0], 0.0, 0.0);
        assert_eq!((stone.gains().0, bow.gains().0), (0.75, 0.375));
        audio.set_listener([0.0, 0.0, 30.0], 0.0, 0.0);
        assert_eq!((stone.gains(), bow.gains().0), ((0.0, 0.0, 0.0), 0.0));
        audio.set_listener([0.0, 0.0, 8.0], 0.0, 0.0);
        assert_eq!((stone.gains().0, bow.gains().0), (1.0, 0.5));

        // A category's slider reaches its own sounds only.
        audio.set_volume(SoundCategory::Blocks, 0.5);
        assert_eq!((stone.gains().0, bow.gains().0), (0.5, 0.5));
        // The master volume reaches all of them.
        audio.set_volume(SoundCategory::Master, 0.5);
        assert_eq!((stone.gains().0, bow.gains().0), (0.25, 0.25));
        audio.set_volume(SoundCategory::Blocks, 1.0);
        assert_eq!((stone.gains().0, bow.gains().0), (0.5, 0.25));
        // A category turned down to zero stops its sounds.
        audio.set_volume(SoundCategory::Animals, 0.0);
        assert!(stone.is_playing() && !bow.is_playing());
        // And the master volume all of them.
        audio.set_volume(SoundCategory::Master, 0.0);
        assert!(!stone.is_playing());
        assert_eq!(occupied(&audio.normal), 0);
        audio.play_at("dig.stone", [0.0, 0.0, 8.0], 1.0, 1.0);
        audio.play_ui("gui.button.press", 1.0);
        assert!(played(&receiver).is_empty());
    }

    #[test]
    fn channels_are_handed_out_in_turn_and_stolen_when_all_play() {
        let (mut audio, receiver) = engine(SOUNDS);
        for _ in 0..NORMAL_CHANNELS {
            audio.play_at("dig.stone", [0.0; 3], 1.0, 1.0);
        }
        let first = played(&receiver);
        assert_eq!(first.len(), NORMAL_CHANNELS);
        assert_eq!(occupied(&audio.normal), NORMAL_CHANNELS);
        assert!(first.iter().all(|request| request.control.is_playing()));
        assert_eq!(audio.normal.next, 0);

        // All channels play: the next ones in turn are taken over.
        audio.play_at("dig.stone", [0.0; 3], 1.0, 1.0);
        audio.play_at("dig.stone", [0.0; 3], 1.0, 1.0);
        let stealing = played(&receiver);
        assert!(!first[0].control.is_playing() && !first[1].control.is_playing());
        assert!(
            first[2..]
                .iter()
                .all(|request| request.control.is_playing())
        );
        assert!(stealing.iter().all(|request| request.control.is_playing()));
        assert_eq!(occupied(&audio.normal), NORMAL_CHANNELS);
        assert_eq!(audio.normal.next, 2);

        // A channel whose sound has ended is taken before any other.
        first[9].control.finish();
        audio.play_at("dig.stone", [0.0; 3], 1.0, 1.0);
        let reusing = played(&receiver);
        assert!(
            first[2..9]
                .iter()
                .all(|request| request.control.is_playing())
        );
        assert_eq!(audio.normal.next, 10);
        let on_channel = audio.normal.channels[9].as_ref().unwrap();
        assert!(Arc::ptr_eq(&on_channel.control, &reusing[0].control));

        // A tick forgets the sounds that have ended.
        for request in &first[10..20] {
            request.control.finish();
        }
        audio.tick();
        assert_eq!(occupied(&audio.normal), NORMAL_CHANNELS - 10);
        // The streaming channels were never touched.
        assert_eq!(occupied(&audio.streaming), 0);
    }

    #[test]
    fn streaming_sounds_have_channels_of_their_own() {
        let (mut audio, receiver) = engine(SOUNDS);
        for _ in 0..STREAMING_CHANNELS + 1 {
            audio.play_at("records.cat", [0.0; 3], 4.0, 1.0);
        }
        let requests = played(&receiver);
        assert_eq!(requests.len(), STREAMING_CHANNELS + 1);
        assert!(requests.iter().all(|request| request.streaming));
        assert_eq!(requests[0].resource, "minecraft/sounds/records/cat.ogg");
        assert_eq!(
            (occupied(&audio.normal), occupied(&audio.streaming)),
            (0, STREAMING_CHANNELS)
        );
        assert!(!requests[0].control.is_playing());
        assert!(
            requests[1..]
                .iter()
                .all(|request| request.control.is_playing())
        );
    }

    #[test]
    fn stop_all_ends_every_sound_and_forgets_the_delayed_ones() {
        let (mut audio, receiver) = engine(SOUNDS);
        audio.play_at("dig.stone", [0.0; 3], 1.0, 1.0);
        audio.play_at("records.cat", [0.0; 3], 1.0, 1.0);
        audio.play_ui("gui.button.press", 1.0);
        audio.play_delayed("dig.stone", [0.0; 3], 1.0, 1.0, 5);
        let requests = played(&receiver);
        assert_eq!(requests.len(), 3);
        audio.stop_all();
        assert!(requests.iter().all(|request| !request.control.is_playing()));
        assert_eq!(occupied(&audio.normal) + occupied(&audio.streaming), 0);
        for _ in 0..10 {
            audio.tick();
        }
        assert!(played(&receiver).is_empty());
    }

    #[test]
    fn delayed_sounds_wait_for_their_tick() {
        let (mut audio, receiver) = engine(SOUNDS);
        audio.tick();
        audio.play_delayed("dig.stone", [0.0, 0.0, 4.0], 1.0, 1.0, 3);
        audio.play_delayed("random.bow", [0.0; 3], 1.0, 1.0, 1);
        assert!(played(&receiver).is_empty());
        audio.tick();
        let requests = played(&receiver);
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].resource, "minecraft/sounds/random/bow.ogg");
        audio.tick();
        assert!(played(&receiver).is_empty());
        audio.tick();
        let requests = played(&receiver);
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].control.gains().0, 0.75);
        audio.tick();
        assert!(played(&receiver).is_empty());
    }

    #[test]
    fn pausing_holds_the_sounds_that_play() {
        let (mut audio, receiver) = engine(SOUNDS);
        audio.play_at("dig.stone", [0.0; 3], 1.0, 1.0);
        audio.play_at("records.cat", [0.0; 3], 1.0, 1.0);
        let before = played(&receiver);
        audio.pause_all();
        // The pause menu's buttons still click.
        audio.play_ui("gui.button.press", 1.0);
        let after = played(&receiver);
        let paused = |request: &PlayRequest| request.control.paused.load(Ordering::Acquire);
        assert!(before.iter().all(paused));
        assert!(!paused(&after[0]));
        // A paused sound keeps its channel.
        audio.tick();
        assert_eq!(
            (occupied(&audio.normal), occupied(&audio.streaming)),
            (2, 1)
        );
        audio.resume_all();
        assert!(!before.iter().any(paused));
    }

    #[test]
    fn client_sounds_are_outside_the_sound_manager() {
        let (mut audio, receiver) = engine(SOUNDS);
        audio.set_listener([0.0; 3], 0.0, 0.0);
        audio.play_client("message", 1.0);
        audio.play_client("voice_up", 3.0);
        audio.play_client("voice_down", 0.5);
        let requests = played(&receiver);
        assert_eq!(requests[0].resource, "minecraft/client/sound/message.ogg");
        assert!(requests.iter().all(|request| request.streaming));
        assert!(requests.iter().all(|request| request.pitch == 1.0));
        let gains: Vec<f32> = requests.iter().map(|r| r.control.gains().0).collect();
        assert_eq!(gains, [1.0, 1.0, 0.5]);
        assert_eq!(occupied(&audio.streaming), 3);

        // No slider but the master volume, no pause and no stopAllSounds.
        for category in SoundCategory::ALL {
            audio.set_volume(category, 0.5);
        }
        assert_eq!(requests[0].control.gains().0, 0.5);
        audio.pause_all();
        audio.stop_all();
        assert!(requests.iter().all(|request| request.control.is_playing()));
        assert!(!requests[0].control.paused.load(Ordering::Acquire));
        assert_eq!(occupied(&audio.streaming), 3);
    }

    #[test]
    fn nothing_plays_before_the_sound_system_has_started() {
        let (mut audio, receiver) = engine(SOUNDS);
        let shared = audio.engine.as_ref().unwrap().shared.clone();
        shared.loaded.store(false, Ordering::Release);
        assert!(!audio.is_active());
        audio.play_at("dig.stone", [0.0; 3], 1.0, 1.0);
        audio.play_ui("gui.button.press", 1.0);
        audio.play_client("message", 1.0);
        assert!(played(&receiver).is_empty());
        shared.loaded.store(true, Ordering::Release);
        audio.play_at("dig.stone", [0.0; 3], 1.0, 1.0);
        assert_eq!(played(&receiver).len(), 1);

        // A sound thread that died leaves a silent engine.
        drop(receiver);
        audio.play_at("dig.stone", [0.0; 3], 1.0, 1.0);
        assert!(!audio.is_active());
        assert_eq!(occupied(&audio.normal), 1);
    }

    /// An assets directory with a `sounds.json` and empty sound files.
    fn fixture(name: &str, sounds_json: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("mc-audio-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("minecraft/sounds/dig")).unwrap();
        std::fs::write(dir.join("minecraft/sounds.json"), sounds_json).unwrap();
        for file in ["dig/dirt", "dig/stone1", "dig/stone2"] {
            std::fs::write(dir.join(format!("minecraft/sounds/{file}.ogg")), b"").unwrap();
        }
        dir
    }

    #[test]
    fn reloading_stops_the_sounds_and_tells_the_sound_thread() {
        let dir = fixture(
            "reload",
            r#"{"dig.dirt": {"category": "block", "sounds": ["dig/dirt"]}}"#,
        );
        let assets = Assets::new(&dir).unwrap();
        let (mut audio, receiver) = engine(SOUNDS);
        audio.play_at("dig.stone", [0.0; 3], 1.0, 1.0);
        let request = played(&receiver).remove(0);
        audio.reload(Some(&assets));
        assert!(!request.control.is_playing());
        assert!(audio.has_event("dig.dirt") && !audio.has_event("dig.stone"));
        assert!(matches!(receiver.try_recv(), Ok(Command::Reload(_))));
        audio.reload(None);
        assert_eq!(audio.event_count(), 0);
        assert!(receiver.try_recv().is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_registry_is_read_from_the_assets_and_their_packs() {
        let dir = fixture(
            "registry",
            r#"{
                "dig.stone": {
                    "category": "block",
                    "sounds": ["dig/stone1", "dig/stone2", "dig/stone3"]
                },
                "dig.dirt": {"category": "block", "sounds": ["dig/dirt"]}
            }"#,
        );
        // A second domain of the default resources.
        std::fs::create_dir_all(dir.join("other/sounds")).unwrap();
        std::fs::write(dir.join("other/sounds/beep.ogg"), b"").unwrap();
        std::fs::write(
            dir.join("other/sounds.json"),
            r#"{"beep": {"sounds": ["beep", "minecraft:dig/dirt"]}}"#,
        )
        .unwrap();
        let mut assets = Assets::new(&dir).unwrap();

        let registry = SoundRegistry::load(&assets);
        assert_eq!(registry.events.len(), 3);
        // stone3.ogg is not there.
        assert_eq!(event(&registry, "dig.stone").accessors.len(), 2);
        assert_eq!(registry.missing, 1);
        assert_eq!(
            files(&registry.events[&ResourceLocation::new("other", "beep")]),
            ["other:sounds/beep.ogg", "minecraft:sounds/dig/dirt.ogg"]
        );

        // A resource pack adds to one event, replaces another and brings
        // files of its own.
        let pack = dir.join("pack");
        std::fs::create_dir_all(pack.join("assets/minecraft/sounds/dig")).unwrap();
        std::fs::write(pack.join("assets/minecraft/sounds/dig/stone3.ogg"), b"").unwrap();
        std::fs::write(pack.join("assets/minecraft/sounds/dig/mud.ogg"), b"pack").unwrap();
        std::fs::write(
            pack.join("assets/minecraft/sounds.json"),
            r#"{
                "dig.stone": {"sounds": ["dig/stone3"]},
                "dig.dirt": {"replace": true, "category": "neutral", "sounds": ["dig/mud"]}
            }"#,
        )
        .unwrap();
        assets.set_packs(vec![PackSource::Folder(pack)]);
        let registry = SoundRegistry::load(&assets);
        assert_eq!(
            files(event(&registry, "dig.stone")),
            [
                "minecraft:sounds/dig/stone1.ogg",
                "minecraft:sounds/dig/stone2.ogg",
                // Once for the default sounds.json, which now finds the
                // pack's file, and once for the pack's own.
                "minecraft:sounds/dig/stone3.ogg",
                "minecraft:sounds/dig/stone3.ogg",
            ]
        );
        let dirt = event(&registry, "dig.dirt");
        assert_eq!(files(dirt), ["minecraft:sounds/dig/mud.ogg"]);
        assert_eq!(dirt.category, SoundCategory::Animals);
        assert_eq!(registry.missing, 0);
        let mud = read_resource(&assets, "minecraft/sounds/dig/mud.ogg");
        assert_eq!(mud.unwrap(), b"pack");
        assert!(read_resource(&assets, "minecraft/sounds/dig/none.ogg").is_err());

        // An unreadable sounds.json leaves no events at all.
        std::fs::write(dir.join("minecraft/sounds.json"), "{").unwrap();
        std::fs::remove_file(dir.join("other/sounds.json")).unwrap();
        assets.set_packs(Vec::new());
        assert!(SoundRegistry::load(&assets).events.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sounds_outside_the_jar_come_from_the_asset_index() {
        let dir = fixture("index", "{}");
        std::fs::remove_file(dir.join("minecraft/sounds.json")).unwrap();
        std::fs::create_dir_all(dir.join("launcher/indexes")).unwrap();
        std::fs::create_dir_all(dir.join("launcher/objects/ab")).unwrap();
        std::fs::create_dir_all(dir.join("launcher/objects/cd")).unwrap();
        std::fs::write(
            dir.join("launcher/indexes/test.json"),
            r#"{"objects": {
                "minecraft/sounds.json": {"hash": "ab01", "size": 1},
                "minecraft/sounds/random/click.ogg": {"hash": "cd02", "size": 1},
                "minecraft/sounds/random/gone.ogg": {"hash": "ef03", "size": 1}
            }}"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("launcher/objects/ab/ab01"),
            r#"{"random.click": {"sounds": ["random/click", "random/gone", "dig/dirt"]}}"#,
        )
        .unwrap();
        std::fs::write(dir.join("launcher/objects/cd/cd02"), b"ogg").unwrap();
        let index = AssetIndex::load(&dir.join("launcher"), "test");
        assert!(index.is_some());
        let assets = Assets::new(&dir).unwrap().with_index(index);

        let registry = SoundRegistry::load(&assets);
        // The index's click and the jar's dirt; gone.ogg has no object.
        assert_eq!(
            files(event(&registry, "random.click")),
            [
                "minecraft:sounds/random/click.ogg",
                "minecraft:sounds/dig/dirt.ogg"
            ]
        );
        assert_eq!(registry.missing, 1);
        let click = read_resource(&assets, "minecraft/sounds/random/click.ogg");
        assert_eq!(click.unwrap(), b"ogg");
        assert!(resource_exists(
            &assets,
            "minecraft/sounds/random/click.ogg"
        ));
        assert!(!resource_exists(
            &assets,
            "minecraft/sounds/random/gone.ogg"
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn buffer(channels: ChannelCount, sample_rate: SampleRate, samples: Vec<i16>) -> Samples {
        Samples::buffer(Arc::new(SoundBuffer {
            samples,
            channels,
            sample_rate,
        }))
    }

    fn control(gain: f32, left: f32, right: f32) -> Arc<VoiceControl> {
        let control = Arc::new(VoiceControl::default());
        control.set_gains(gain, left, right);
        control
    }

    /// Half of full scale.
    const HALF: i16 = 16384;
    const HALF_F: f32 = 16384.0 / 32767.0;

    #[test]
    fn a_voice_plays_its_sound_once_at_its_gains() {
        let gains = control(1.0, 0.5, 0.25);
        let sound = buffer(1, 44100, vec![HALF; 100]);
        let voice = Voice::new(sound, gains.clone(), 1.0, 2, 44100);
        assert_eq!((voice.channels(), voice.sample_rate()), (2, 44100));
        assert_eq!(voice.current_span_len(), None);
        assert!(!gains.done.load(Ordering::Acquire));
        let output: Vec<f32> = voice.collect();
        assert_eq!(output.len(), 200);
        for frame in output.chunks(2) {
            assert!(close(frame[0], HALF_F * 0.5) && close(frame[1], HALF_F * 0.25));
        }
        assert!(gains.done.load(Ordering::Acquire));

        // A stereo sound is not panned: both sides at the source's gain.
        let stereo: Vec<i16> = (0..100).flat_map(|_| [HALF, -HALF]).collect();
        let voice = Voice::new(buffer(2, 44100, stereo), gains, 1.0, 2, 44100);
        let output: Vec<f32> = voice.collect();
        assert_eq!(output.len(), 200);
        for frame in output.chunks(2) {
            assert!(close(frame[0], HALF_F) && close(frame[1], -HALF_F));
        }

        // Nothing to play ends at once, and stays ended.
        let gains = control(1.0, 1.0, 1.0);
        let mut voice = Voice::new(buffer(1, 44100, Vec::new()), gains.clone(), 1.0, 2, 44100);
        assert_eq!((voice.next(), voice.next()), (None, None));
        assert!(gains.done.load(Ordering::Acquire));
    }

    #[test]
    fn the_pitch_is_the_speed_of_a_voice() {
        let frames = |pitch: f32, sound_rate: SampleRate, output_rate: SampleRate| {
            let sound = buffer(1, sound_rate, vec![HALF; 1000]);
            Voice::new(sound, control(1.0, 1.0, 1.0), pitch, 2, output_rate).count() / 2
        };
        assert_eq!(frames(1.0, 44100, 44100), 1000);
        assert_eq!(frames(2.0, 44100, 44100), 500);
        assert_eq!(frames(0.5, 44100, 44100), 2000);
        // `AL_PITCH` stays within 0.5–2.
        assert_eq!(frames(8.0, 44100, 44100), 500);
        assert_eq!(frames(0.01, 44100, 44100), 2000);
        assert_eq!(frames(f32::NAN, 44100, 44100), 1000);
        // The device's own rate is met by resampling.
        assert_eq!(frames(1.0, 22050, 44100), 2000);
        assert_eq!(frames(1.0, 48000, 24000), 500);
        let odd = frames(1.3, 44100, 48000) as f32;
        assert!(
            (odd - 1000.0 * 48000.0 / 44100.0 / 1.3).abs() < 2.0,
            "{odd}"
        );

        // Between two frames the sound is interpolated.
        let ramp = buffer(1, 22050, vec![0, 8000, 16000, 24000]);
        let voice = Voice::new(ramp, control(1.0, 1.0, 1.0), 1.0, 2, 44100);
        let left: Vec<i32> = voice
            .step_by(2)
            .map(|sample| (sample * 32767.0).round() as i32)
            .collect();
        // Past its end the sound is silent.
        assert_eq!(left, [0, 4000, 8000, 12000, 16000, 20000, 24000, 12000]);
    }

    #[test]
    fn a_stopped_voice_fades_out_and_ends() {
        let gains = control(1.0, 1.0, 1.0);
        let sound = buffer(1, 44100, vec![HALF; 44100]);
        let mut voice = Voice::new(sound, gains.clone(), 1.0, 2, 44100);
        for _ in 0..2000 {
            assert!(close(voice.next().unwrap(), HALF_F));
        }
        gains.stop();
        let tail: Vec<f32> = voice.by_ref().collect();
        // Within the control period and the ramp, not at the sound's end.
        let ramp = (GAIN_RAMP_SECONDS * 44100.0) as usize + 1;
        let frames = tail.len() / 2;
        assert!(frames <= CONTROL_PERIOD as usize + ramp, "{frames}");
        assert!(frames >= ramp - 2, "{frames}");
        assert!(tail.windows(3).all(|w| w[2] <= w[0]), "not a fade");
        assert!(tail[tail.len() - 1] < 0.01);
        assert!(gains.done.load(Ordering::Acquire));
        assert_eq!(voice.next(), None);

        // A voice stopped before it set in never sounds.
        let stopped = control(1.0, 1.0, 1.0);
        stopped.stop();
        let sound = buffer(1, 44100, vec![HALF; 100]);
        let mut voice = Voice::new(sound, stopped, 1.0, 2, 44100);
        assert_eq!(voice.next(), None);
    }

    #[test]
    fn a_paused_voice_keeps_its_place() {
        let gains = control(1.0, 1.0, 1.0);
        let sound = buffer(1, 44100, vec![HALF; 10_000]);
        let mut voice = Voice::new(sound, gains.clone(), 1.0, 2, 44100);
        let mut pull =
            |frames: usize| -> Vec<f32> { (0..frames * 2).map_while(|_| voice.next()).collect() };
        assert_eq!(pull(1000).len(), 2000);
        gains.paused.store(true, Ordering::Release);
        let held = pull(3000);
        assert_eq!(held.len(), 6000);
        // Faded out, then silent for as long as the pause lasts.
        assert!(held[1000..].iter().all(|sample| *sample == 0.0));
        assert!(!gains.done.load(Ordering::Acquire));
        gains.paused.store(false, Ordering::Release);
        let rest = pull(20_000);
        assert!(close(rest[1000], HALF_F));
        assert!(gains.done.load(Ordering::Acquire));
        // The frames of the fade were played, those of the silence not.
        let fade = (GAIN_RAMP_SECONDS * 44100.0) as usize + 1 + CONTROL_PERIOD as usize;
        let played = 1000 + rest.len() / 2;
        assert!((10_000 - fade..=10_000).contains(&played), "{played}");
    }

    #[test]
    fn gain_changes_are_ramps() {
        let gains = control(1.0, 1.0, 1.0);
        let sound = buffer(1, 44100, vec![HALF; 44100]);
        let mut voice = Voice::new(sound, gains.clone(), 1.0, 2, 44100);
        // The sound sets in at its gain.
        assert!(close(voice.next().unwrap(), HALF_F));
        gains.set_gains(1.0, 0.0, 0.5);
        let after: Vec<f32> = (0..2001).map(|_| voice.next().unwrap()).collect();
        let step = HALF_F / (GAIN_RAMP_SECONDS * 44100.0);
        assert!(after.windows(3).all(|w| (w[2] - w[0]).abs() <= step * 1.01));
        assert!(close(after[1999], 0.0) && close(after[2000], HALF_F * 0.5));
        // Gains that are no numbers are silence.
        gains.set_gains(f32::NAN, f32::INFINITY, f32::NAN);
        assert_eq!(gains.gains(), (0.0, 0.0, 0.0));
    }

    #[test]
    fn a_single_speaker_gets_the_whole_sound() {
        let panned = control(1.0, FRAC_1_SQRT_2, FRAC_1_SQRT_2);
        let voice = Voice::new(buffer(1, 44100, vec![HALF; 50]), panned, 1.0, 1, 44100);
        assert_eq!(voice.channels(), 1);
        let output: Vec<f32> = voice.collect();
        assert_eq!(output.len(), 50);
        assert!(output.iter().all(|sample| close(*sample, HALF_F)));

        let stereo: Vec<i16> = (0..50).flat_map(|_| [HALF, HALF / 2]).collect();
        let gains = control(0.5, 0.0, 0.0);
        let voice = Voice::new(buffer(2, 44100, stereo), gains, 1.0, 1, 44100);
        let output: Vec<f32> = voice.collect();
        assert_eq!(output.len(), 50);
        assert!(output.iter().all(|sample| close(*sample, HALF_F * 0.75)));
    }

    #[test]
    fn rodio_mixes_a_voice_into_the_device_format() {
        // Six channels at 48 kHz, as a surround device would ask for.
        let (mixer, mut output) = rodio::mixer::mixer(6, 48000);
        let gains = control(1.0, 0.25, 0.75);
        let sound = buffer(1, 24000, vec![HALF; 240]);
        mixer.add(Voice::new(sound, gains.clone(), 1.0, 6, 48000));
        let mixed: Vec<f32> = output.by_ref().collect();
        // Twice the frames for twice the rate, on the front pair only.
        assert_eq!(mixed.len(), 480 * 6);
        for frame in mixed.chunks(6).take(479) {
            assert!(close(frame[0], HALF_F * 0.25) && close(frame[1], HALF_F * 0.75));
            assert_eq!(frame[2..], [0.0; 4]);
        }
        assert!(gains.done.load(Ordering::Acquire));
        assert_eq!(output.next(), None);

        // Dropping the mixer with its stream ends the voices on it.
        let (mixer, output) = rodio::mixer::mixer(2, 44100);
        let gains = control(1.0, 1.0, 1.0);
        let sound = buffer(1, 44100, vec![HALF; 100]);
        mixer.add(Voice::new(sound, gains.clone(), 1.0, 2, 44100));
        drop((mixer, output));
        assert!(gains.done.load(Ordering::Acquire));
    }

    #[test]
    fn what_is_no_ogg_vorbis_is_an_error() {
        assert!(decode(Vec::new()).is_err());
        assert!(decode(b"RIFF....WAVEfmt ".to_vec()).is_err());
        assert!(Samples::stream(b"OggS, but not really".to_vec()).is_err());
    }

    /// The game's resources with the launcher's 1.7.10 asset index, where
    /// the vanilla sounds are.
    fn vanilla_assets() -> Assets {
        let assets = Assets::discover().expect("the game's assets");
        let index = AssetIndex::discover("1.7.10").expect("the launcher's 1.7.10 asset index");
        assets.with_index(Some(index))
    }

    /// Every sound file of the registry, with its `stream` flag.
    fn sound_files(registry: &SoundRegistry) -> Vec<(ResourceLocation, bool)> {
        let mut files: Vec<(ResourceLocation, bool)> = registry
            .events
            .values()
            .flat_map(|event| &event.accessors)
            .filter_map(|accessor| match accessor {
                Accessor::File { entry, .. } => Some((entry.location.clone(), entry.streaming)),
                Accessor::Event(_) => None,
            })
            .collect();
        files.sort_by_key(|(location, _)| location.to_string());
        files.dedup();
        files
    }

    #[test]
    #[ignore = "needs the launcher's 1.7.10 assets"]
    fn the_vanilla_dig_stone_sound_decodes() {
        let assets = vanilla_assets();
        let started = Instant::now();
        let registry = SoundRegistry::load(&assets);
        println!(
            "{} sound events and {} files registered in {:?}, {} files missing",
            registry.events.len(),
            sound_files(&registry).len(),
            started.elapsed(),
            registry.missing
        );
        assert!(registry.events.len() > 200);
        assert_eq!(registry.missing, 0);

        let stone = event(&registry, "dig.stone");
        assert_eq!(stone.category, SoundCategory::Blocks);
        assert_eq!(registry.weight(stone, 0), 4);
        let mut random = JavaRandom::new(0);
        let entry = registry.pick(stone, &mut random, 0).unwrap();
        assert!(entry.location.path.starts_with("sounds/dig/stone"));
        let bytes = read_resource(&assets, &entry.location.resource()).unwrap();
        let size = bytes.len();
        let started = Instant::now();
        let sound = decode(bytes).unwrap();
        let frames = sound.samples.len() / usize::from(sound.channels);
        println!(
            "{}: {size} bytes, {} channel(s), {} Hz, {frames} frames ({:.3} s), decoded in {:?}",
            entry.location,
            sound.channels,
            sound.sample_rate,
            frames as f32 / sound.sample_rate as f32,
            started.elapsed()
        );
        assert_eq!(sound.channels, 1);
        assert!(sound.sample_rate >= 22050);
        assert!(frames > sound.sample_rate as usize / 20, "under 50 ms");
        let loudest = sound.samples.iter().map(|s| s.unsigned_abs()).max();
        assert!(loudest > Some(1000), "silent: {loudest:?}");

        // It plays to its end as a voice, at the rate of the device.
        let rate = sound.sample_rate;
        let gains = control(1.0, 1.0, 1.0);
        let voice = Voice::new(
            Samples::buffer(Arc::new(sound)),
            gains.clone(),
            1.0,
            2,
            48000,
        );
        let played = voice.count() / 2;
        let expected = frames as f64 * 48000.0 / f64::from(rate);
        assert!(
            (played as f64 - expected).abs() < 2.0,
            "{played} {expected}"
        );
        assert!(gains.done.load(Ordering::Acquire));

        // The button click, for what OpenAL does with it: mono is panned.
        let click = &event(&registry, "gui.button.press").accessors[0];
        let Accessor::File { entry, .. } = click else {
            panic!("{click:?}")
        };
        let click = decode(read_resource(&assets, &entry.location.resource()).unwrap()).unwrap();
        println!(
            "{}: {} channel(s), {} Hz",
            entry.location, click.channels, click.sample_rate
        );
    }

    #[test]
    #[ignore = "needs the launcher's 1.7.10 assets"]
    fn every_vanilla_sound_decodes() {
        let assets = vanilla_assets();
        let registry = SoundRegistry::load(&assets);
        let mut files = sound_files(&registry);
        // The client's own sounds, in the jar.
        for name in assets.list("minecraft/client/sound/") {
            if let Some(path) = name.strip_prefix("minecraft/") {
                files.push((ResourceLocation::new("minecraft", path), true));
            }
        }
        let started = Instant::now();
        let (mut loaded, mut streamed, mut seconds, mut bytes) = (0, 0, 0.0, 0);
        let (mut stereo, mut unusual) = (Vec::new(), Vec::new());
        let mut failures = Vec::new();
        for (location, streaming) in &files {
            let data = match read_resource(&assets, &location.resource()) {
                Ok(data) => data,
                Err(err) => {
                    failures.push(format!("{location}: {err}"));
                    continue;
                }
            };
            if *streaming {
                // The first second of it.
                match Samples::stream(data) {
                    Ok(mut samples) => {
                        let rate = samples.sample_rate();
                        if (0..rate).map_while(|_| samples.next_frame()).count() == 0 {
                            failures.push(format!("{location}: empty"));
                        }
                        streamed += 1;
                    }
                    Err(err) => failures.push(format!("{location}: {err}")),
                }
            } else {
                match decode(data) {
                    Ok(sound) => {
                        let frames = sound.samples.len() / usize::from(sound.channels);
                        if frames == 0 {
                            failures.push(format!("{location}: empty"));
                        }
                        loaded += 1;
                        seconds += frames as f64 / f64::from(sound.sample_rate);
                        bytes += sound.samples.len() * 2;
                        if sound.channels == 2 {
                            stereo.push(location.path.clone());
                        }
                        if sound.sample_rate != 44100 {
                            unusual.push(format!("{} ({} Hz)", location.path, sound.sample_rate));
                        }
                    }
                    Err(err) => failures.push(format!("{location}: {err}")),
                }
            }
        }
        println!(
            "{loaded} sounds decoded ({seconds:.0} s, {} MiB of PCM) and {streamed} streams \
             opened in {:?}",
            bytes >> 20,
            started.elapsed()
        );
        println!("stereo, so not panned: {stereo:?}");
        println!("not at 44100 Hz: {unusual:?}");
        assert!(failures.is_empty(), "{failures:#?}");
        assert!(loaded > 400 && streamed > 30);
    }

    #[test]
    #[ignore = "needs the launcher's 1.7.10 assets; plays, all but inaudibly, on the audio device"]
    fn vanilla_sounds_play_on_the_default_device() {
        let wait = |until: &mut dyn FnMut() -> bool| {
            let started = Instant::now();
            while !until() && started.elapsed() < Duration::from_secs(15) {
                std::thread::sleep(Duration::from_millis(5));
            }
            started.elapsed()
        };
        let assets = vanilla_assets();
        let started = Instant::now();
        let mut audio = Audio::new(Some(&assets));
        println!("Audio::new took {:?}", started.elapsed());
        assert!(audio.has_event("dig.stone") && audio.has_event("gui.button.press"));
        let opening = wait(&mut || audio.is_active());
        if !audio.is_active() {
            println!("no audio device: nothing to play on");
            return;
        }
        println!("the sound system started after {opening:?}");

        // 60 dB down: through the device, but not into anyone's ears.
        audio.set_volume(SoundCategory::Master, 0.001);
        audio.set_listener([0.5, 65.62, 0.5], 0.0, 0.0);
        audio.play_at("dig.stone", [2.5, 64.5, 0.5], 1.0, 0.8);
        audio.play_at("dig.stone", [-2.5, 64.5, 3.5], 1.0, 1.0);
        audio.play_at("random.levelup", [0.5, 64.0, 0.5], 0.75, 1.0);
        audio.play_ui("gui.button.press", 1.0);
        audio.play_client("message", 1.0);
        audio.play_at("no.such.sound", [0.5, 64.0, 0.5], 1.0, 1.0);
        assert_eq!(
            (occupied(&audio.normal), occupied(&audio.streaming)),
            (4, 1)
        );
        // They are short and end by themselves, once the device has
        // pulled every frame of them.
        let playing = wait(&mut || {
            audio.tick();
            audio.set_listener([0.5, 65.62, 0.5], 0.0, 0.0);
            occupied(&audio.normal) + occupied(&audio.streaming) == 0
        });
        println!("five sounds played to their end in {playing:?}");
        assert_eq!(occupied(&audio.normal) + occupied(&audio.streaming), 0);
        assert!(playing > Duration::from_millis(100), "too fast to be heard");

        // A long one, stopped: a record on a streaming channel.
        audio.play_at("records.cat", [0.5, 64.0, 0.5], 4.0, 1.0);
        assert_eq!(occupied(&audio.streaming), 1);
        std::thread::sleep(Duration::from_millis(300));
        let control = audio.streaming.playing().next().unwrap().control.clone();
        assert!(control.is_playing());
        audio.stop_all();
        let stopping = wait(&mut || control.done.load(Ordering::Acquire));
        println!("a record stopped in {stopping:?}");
        assert!(control.done.load(Ordering::Acquire));

        // More clicks at once than there are channels, out of memory, and
        // once more after the resources were reloaded.
        for round in 0..2 {
            for _ in 0..NORMAL_CHANNELS + 12 {
                audio.play_ui("gui.button.press", 1.0);
            }
            assert_eq!(occupied(&audio.normal), NORMAL_CHANNELS);
            let clicking = wait(&mut || {
                audio.tick();
                occupied(&audio.normal) == 0
            });
            println!("40 clicks on 28 channels played to their end in {clicking:?}");
            assert_eq!(occupied(&audio.normal), 0);
            if round == 0 {
                audio.reload(Some(&assets));
                assert!(audio.has_event("gui.button.press"));
            }
        }
        assert!(audio.is_active());
    }

    #[test]
    #[ignore = "needs the launcher's 1.7.10 assets; plays, all but inaudibly, on the audio device"]
    fn a_lost_output_device_is_opened_again() {
        let Ok(mut system) = SoundSystem::open(vanilla_assets()) else {
            println!("no audio device: nothing to lose");
            return;
        };
        let request = |name: &str| {
            let gains = control(0.001, 0.001, 0.001);
            let request = PlayRequest {
                resource: format!("minecraft/sounds/{name}.ogg"),
                streaming: false,
                pitch: 1.0,
                control: gains.clone(),
            };
            (request, gains)
        };
        let done = |gains: &VoiceControl| gains.done.load(Ordering::Acquire);
        let wait = |gains: &VoiceControl| {
            let started = Instant::now();
            while !done(gains) && started.elapsed() < Duration::from_secs(15) {
                std::thread::sleep(Duration::from_millis(5));
            }
            started.elapsed()
        };

        let (levelup, first) = request("random/levelup");
        system.play(levelup);
        std::thread::sleep(Duration::from_millis(100));
        assert!(!done(&first));
        assert_eq!(system.buffers.len(), 1);

        // The device goes away, as the stream's error callback reports it.
        // It was opened a moment ago, so it is not opened again yet.
        system.lost.store(true, Ordering::Release);
        let (levelup, dropped) = request("random/levelup");
        system.play(levelup);
        assert!(done(&first), "the lost stream's sound has ended");
        assert!(done(&dropped) && system.stream.is_none());

        // Later it is, and plays again, out of memory.
        system.opened = Instant::now()
            .checked_sub(REOPEN_INTERVAL)
            .expect("a clock older than two seconds");
        let (levelup, second) = request("random/levelup");
        system.play(levelup);
        assert!(system.stream.is_some() && !done(&second));
        assert_eq!(system.buffers.len(), 1);
        println!("played again on the reopened output in {:?}", wait(&second));
        assert!(done(&second));

        // A file that is not there is asked for once.
        for _ in 0..2 {
            let (missing, never) = request("no/such/sound");
            system.play(missing);
            assert!(done(&never));
        }
        assert!(system.failed.contains("minecraft/sounds/no/such/sound.ogg"));
        assert_eq!(system.buffers.len(), 1);
    }
}
