//! `level.dat` — the fields of `WorldInfo` the client needs to open a save.

use mc_nbt::{NbtCompound, NbtTag};
use std::path::Path;

/// `net.minecraft.world.storage.WorldInfo` (read side).
#[derive(Debug, Clone, PartialEq)]
pub struct LevelInfo {
    pub name: String,
    pub seed: i64,
    pub generator: String,
    /// `generatorVersion` (`default` version 0 is `default_1_1`).
    pub generator_version: i32,
    pub generator_options: String,
    pub map_features: bool,
    pub spawn: (i32, i32, i32),
    pub total_time: i64,
    pub day_time: i64,
    pub last_played: i64,
    pub game_type: i32,
    pub hardcore: bool,
    pub raining: bool,
    /// `rainTime`: ticks until `raining` flips.
    pub rain_time: i32,
    pub thundering: bool,
    /// `thunderTime`: ticks until `thundering` flips.
    pub thunder_time: i32,
    pub allow_commands: bool,
    pub size_on_disk: i64,
    /// `version` (19133 for Anvil; anything else needs conversion).
    pub version: i32,
    /// The single-player `Player` compound's position and rotation, if any.
    pub player: Option<PlayerPos>,
    /// The whole `Player` compound (inventory, health, abilities, …).
    pub player_nbt: Option<NbtCompound>,
    /// `GameRules`, as the strings they are saved as.
    pub game_rules: std::collections::BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerPos {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f32,
    pub pitch: f32,
    pub dimension: i32,
}

#[derive(Debug, thiserror::Error)]
pub enum LevelError {
    #[error("cannot read level.dat: {0}")]
    Io(#[from] std::io::Error),
    #[error("level.dat is not valid NBT: {0}")]
    Nbt(#[from] mc_nbt::NbtError),
    #[error("level.dat has no Data compound")]
    NoData,
}

fn int(c: &NbtCompound, k: &str) -> i32 {
    c.get(k).and_then(NbtTag::as_int).unwrap_or(0)
}
fn long(c: &NbtCompound, k: &str) -> i64 {
    c.get(k).and_then(NbtTag::as_long).unwrap_or(0)
}
fn flag(c: &NbtCompound, k: &str) -> bool {
    c.get(k).and_then(NbtTag::as_byte).unwrap_or(0) != 0
}

impl LevelInfo {
    /// `GameRules.getGameRuleBooleanValue`: absent rules take their default.
    pub fn game_rule(&self, name: &str) -> bool {
        match self.game_rules.get(name) {
            Some(v) => v == "true",
            None => GAME_RULES.iter().any(|&(k, v)| k == name && v == "true"),
        }
    }

    /// Read `<world>/level.dat` (gzip NBT).
    pub fn read(world_dir: &Path) -> Result<Self, LevelError> {
        let bytes = std::fs::read(world_dir.join("level.dat"))?;
        let root = mc_nbt::read_compressed(&mut std::io::BufReader::new(&bytes[..]))?;
        Self::from_nbt(&root)
    }

    pub fn from_nbt(root: &NbtCompound) -> Result<Self, LevelError> {
        let data = root
            .get("Data")
            .and_then(NbtTag::as_compound)
            .ok_or(LevelError::NoData)?;
        let player = data
            .get("Player")
            .and_then(NbtTag::as_compound)
            .and_then(|p| {
                let pos = p.get("Pos")?.as_list()?;
                let rot = p.get("Rotation")?.as_list()?;
                Some(PlayerPos {
                    x: pos.get(0)?.as_double()?,
                    y: pos.get(1)?.as_double()?,
                    z: pos.get(2)?.as_double()?,
                    yaw: rot.get(0)?.as_float()?,
                    pitch: rot.get(1)?.as_float()?,
                    dimension: int(p, "Dimension"),
                })
            });
        Ok(Self {
            name: data
                .get("LevelName")
                .and_then(NbtTag::as_str)
                .unwrap_or("")
                .to_string(),
            seed: long(data, "RandomSeed"),
            generator: data
                .get("generatorName")
                .and_then(NbtTag::as_str)
                .unwrap_or("default")
                .to_string(),
            generator_version: int(data, "generatorVersion"),
            generator_options: data
                .get("generatorOptions")
                .and_then(NbtTag::as_str)
                .unwrap_or("")
                .to_string(),
            // WorldInfo defaults MapFeatures to true when the tag is absent.
            map_features: data.get("MapFeatures").is_none() || flag(data, "MapFeatures"),
            spawn: (
                int(data, "SpawnX"),
                int(data, "SpawnY"),
                int(data, "SpawnZ"),
            ),
            total_time: long(data, "Time"),
            day_time: data
                .get("DayTime")
                .and_then(NbtTag::as_long)
                .unwrap_or_else(|| long(data, "Time")),
            last_played: long(data, "LastPlayed"),
            game_type: int(data, "GameType"),
            hardcore: flag(data, "hardcore"),
            raining: flag(data, "raining"),
            rain_time: int(data, "rainTime"),
            thundering: flag(data, "thundering"),
            thunder_time: int(data, "thunderTime"),
            allow_commands: flag(data, "allowCommands"),
            size_on_disk: long(data, "SizeOnDisk"),
            version: int(data, "version"),
            player,
            player_nbt: data.get("Player").and_then(NbtTag::as_compound).cloned(),
            game_rules: data
                .get("GameRules")
                .and_then(NbtTag::as_compound)
                .map(|r| {
                    r.iter()
                        .filter_map(|(k, v)| Some((k.to_string(), v.as_str()?.to_string())))
                        .collect()
                })
                .unwrap_or_default(),
        })
    }
}

/// The settings of a new world (`WorldSettings`, from `GuiCreateWorld`).
#[derive(Debug, Clone, PartialEq)]
pub struct NewWorld {
    /// Save folder name (already made unique).
    pub folder: String,
    pub name: String,
    pub seed: i64,
    /// `WorldSettings.GameType` id (0 survival, 1 creative, 2 adventure).
    pub game_type: i32,
    pub hardcore: bool,
    pub map_features: bool,
    pub allow_commands: bool,
    pub bonus_chest: bool,
    /// `WorldType.getWorldTypeName` (`default`, `flat`, `largeBiomes`,
    /// `amplified`).
    pub generator: String,
    pub generator_options: String,
}

impl NewWorld {
    /// `WorldType.getGeneratorVersion`.
    pub fn generator_version(&self) -> i32 {
        if self.generator == "default" { 1 } else { 0 }
    }
}

/// `String.hashCode`.
pub fn java_string_hash(s: &str) -> i32 {
    s.encode_utf16()
        .fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(c as i32))
}

/// `GuiCreateWorld`'s seed rule: a non-zero number is used as is, other
/// text hashes, and an empty field (or `0`) keeps the random seed.
pub fn parse_seed(text: &str, random: i64) -> i64 {
    if text.is_empty() {
        return random;
    }
    match text.parse::<i64>() {
        Ok(0) => random,
        Ok(v) => v,
        Err(_) => java_string_hash(text) as i64,
    }
}

/// `GameRules` defaults, stored as strings.
const GAME_RULES: [(&str, &str); 9] = [
    ("doFireTick", "true"),
    ("mobGriefing", "true"),
    ("keepInventory", "false"),
    ("doMobSpawning", "true"),
    ("doMobLoot", "true"),
    ("doTileDrops", "true"),
    ("commandBlockOutput", "true"),
    ("naturalRegeneration", "true"),
    ("doDaylightCycle", "true"),
];

/// `WorldInfo(WorldSettings, name).updateTagCompound` for a new world
/// whose spawn has been chosen.
pub fn new_world_nbt(w: &NewWorld, spawn: (i32, i32, i32), now_ms: i64) -> NbtCompound {
    let mut d = NbtCompound::new();
    d.put_long("RandomSeed", w.seed);
    d.put_string("generatorName", w.generator.clone());
    d.put_int("generatorVersion", w.generator_version());
    d.put_string("generatorOptions", w.generator_options.clone());
    d.put_int("GameType", w.game_type);
    d.put_bool("MapFeatures", w.map_features);
    d.put_int("SpawnX", spawn.0);
    d.put_int("SpawnY", spawn.1);
    d.put_int("SpawnZ", spawn.2);
    d.put_long("Time", 0);
    d.put_long("DayTime", 0);
    d.put_long("SizeOnDisk", 0);
    d.put_long("LastPlayed", now_ms);
    d.put_string("LevelName", w.name.clone());
    d.put_int("version", 19133);
    d.put_int("rainTime", 0);
    d.put_bool("raining", false);
    d.put_int("thunderTime", 0);
    d.put_bool("thundering", false);
    d.put_bool("hardcore", w.hardcore);
    d.put_bool("allowCommands", w.allow_commands);
    d.put_bool("initialized", true);
    let mut rules = NbtCompound::new();
    for (k, v) in GAME_RULES {
        rules.put_string(k, v);
    }
    d.put_compound("GameRules", rules);
    let mut root = NbtCompound::new();
    root.put_compound("Data", d);
    root
}

fn write_gzip(path: &Path, root: &NbtCompound) -> std::io::Result<()> {
    let mut out = Vec::new();
    mc_nbt::write_compressed(root, &mut out).map_err(std::io::Error::other)?;
    std::fs::write(path, out)
}

/// `SaveHandler.saveWorldInfoWithPlayer`: write `level.dat_new`, keep the
/// previous file as `level.dat_old`, then move the new one in place.
pub fn write_level(world_dir: &Path, root: &NbtCompound) -> std::io::Result<()> {
    let new = world_dir.join("level.dat_new");
    let cur = world_dir.join("level.dat");
    let old = world_dir.join("level.dat_old");
    write_gzip(&new, root)?;
    if cur.exists() {
        if old.exists() {
            std::fs::remove_file(&old)?;
        }
        std::fs::rename(&cur, &old)?;
    }
    std::fs::rename(&new, &cur)
}

/// Create a save folder for `w`: `level.dat`, `session.lock`, `region/`
/// and `data/` (`SaveHandler`'s constructor and first save).
pub fn create_world(
    saves_dir: &Path,
    w: &NewWorld,
    spawn: (i32, i32, i32),
    now_ms: i64,
) -> std::io::Result<std::path::PathBuf> {
    let dir = saves_dir.join(&w.folder);
    std::fs::create_dir_all(dir.join("region"))?;
    std::fs::create_dir_all(dir.join("data"))?;
    std::fs::write(dir.join("session.lock"), now_ms.to_be_bytes())?;
    write_level(&dir, &new_world_nbt(w, spawn, now_ms))?;
    Ok(dir)
}

/// The progress the client saves on leaving a world.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Progress<'a> {
    pub player: PlayerPos,
    /// Health, food, experience, abilities and the inventory.
    pub state: Option<&'a crate::player::PlayerState>,
    pub total_time: i64,
    pub day_time: i64,
    pub now_ms: i64,
    /// `Entity.writeToNBT`'s movement state: `Motion`, `OnGround`,
    /// `FallDistance` and `Fire`. `None` keeps what the save had.
    pub motion: Option<EntityMotion>,
    /// `raining`, `rainTime`, `thundering`, `thunderTime`. `None` keeps
    /// what the save had.
    pub weather: Option<WeatherClock>,
}

/// The weather fields of `WorldInfo`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WeatherClock {
    pub raining: bool,
    pub rain_time: i32,
    pub thundering: bool,
    pub thunder_time: i32,
}

/// The entity fields of the player besides its position.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EntityMotion {
    pub motion: [f64; 3],
    pub on_ground: bool,
    pub fall_distance: f32,
    pub fire: i16,
}

fn double_list(v: &[f64]) -> mc_nbt::NbtList {
    let mut l = mc_nbt::NbtList::new();
    for &x in v {
        let _ = l.push_double(x);
    }
    l
}

fn float_list(v: &[f32]) -> mc_nbt::NbtList {
    let mut l = mc_nbt::NbtList::new();
    for &x in v {
        let _ = l.push_float(x);
    }
    l
}

/// Update `level.dat` with the player's position and the world clock,
/// keeping every other field (and the rest of the `Player` compound).
pub fn save_progress(world_dir: &Path, p: &Progress<'_>) -> Result<(), LevelError> {
    let bytes = std::fs::read(world_dir.join("level.dat"))?;
    let mut root = mc_nbt::read_compressed(&mut std::io::BufReader::new(&bytes[..]))?;
    let Some(NbtTag::Compound(data)) = root.get_mut("Data") else {
        return Err(LevelError::NoData);
    };
    data.put_long("Time", p.total_time);
    data.put_long("DayTime", p.day_time);
    data.put_long("LastPlayed", p.now_ms);
    if let Some(w) = p.weather {
        data.put_int("rainTime", w.rain_time);
        data.put_bool("raining", w.raining);
        data.put_int("thunderTime", w.thunder_time);
        data.put_bool("thundering", w.thundering);
    }
    let game_type = int(data, "GameType");
    let mut player = match data.remove("Player") {
        Some(NbtTag::Compound(c)) => c,
        _ => {
            let mut c = NbtCompound::new();
            c.put_list("Motion", double_list(&[0.0, 0.0, 0.0]));
            c.put_bool("OnGround", false);
            c.put_short("Health", 20);
            c.put_int("playerGameType", game_type);
            c
        }
    };
    player.put_list("Pos", double_list(&[p.player.x, p.player.y, p.player.z]));
    player.put_list("Rotation", float_list(&[p.player.yaw, p.player.pitch]));
    player.put_int("Dimension", p.player.dimension);
    if let Some(m) = p.motion {
        player.put_list("Motion", double_list(&m.motion));
        player.put_bool("OnGround", m.on_ground);
        player.put_float("FallDistance", m.fall_distance);
        player.put_short("Fire", m.fire);
    }
    if let Some(state) = p.state {
        state.write_nbt(&mut player);
    }
    data.put_compound("Player", player);
    write_level(world_dir, &root)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_nbt::NbtList;

    #[test]
    fn reads_world_info_fields() {
        let mut data = NbtCompound::new();
        data.put("LevelName", NbtTag::String("Duels".into()));
        data.put("SpawnX", NbtTag::Int(10));
        data.put("SpawnY", NbtTag::Int(64));
        data.put("SpawnZ", NbtTag::Int(-5));
        data.put("RandomSeed", NbtTag::Long(42));
        data.put("DayTime", NbtTag::Long(6000));
        data.put("raining", NbtTag::Byte(1));
        let mut player = NbtCompound::new();
        let mut pos = NbtList::new();
        for v in [1.5, 70.0, -2.5] {
            pos.push_double(v).unwrap();
        }
        let mut rot = NbtList::new();
        rot.push_float(90.0).unwrap();
        rot.push_float(-10.0).unwrap();
        player.put("Pos", NbtTag::List(pos));
        player.put("Rotation", NbtTag::List(rot));
        data.put("Player", NbtTag::Compound(player));
        let mut root = NbtCompound::new();
        root.put("Data", NbtTag::Compound(data));

        let info = LevelInfo::from_nbt(&root).unwrap();
        assert_eq!(info.name, "Duels");
        assert_eq!(info.spawn, (10, 64, -5));
        assert_eq!(info.seed, 42);
        assert_eq!(info.day_time, 6000);
        assert!(info.raining);
        let p = info.player.unwrap();
        assert_eq!(
            (p.x, p.y, p.z, p.yaw, p.pitch),
            (1.5, 70.0, -2.5, 90.0, -10.0)
        );
    }

    #[test]
    fn seed_rules_match_gui_create_world() {
        assert_eq!(parse_seed("", 7), 7);
        assert_eq!(parse_seed("0", 7), 7);
        assert_eq!(parse_seed("-42", 7), -42);
        assert_eq!(parse_seed("hello", 7), 99_162_322); // "hello".hashCode()
    }

    #[test]
    fn new_world_round_trips_and_saves_progress() {
        let dir = std::env::temp_dir().join(format!("mcrs-level-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let w = NewWorld {
            folder: "Test".into(),
            name: "Test World".into(),
            seed: -5,
            game_type: 1,
            hardcore: false,
            map_features: true,
            allow_commands: true,
            bonus_chest: false,
            generator: "largeBiomes".into(),
            generator_options: String::new(),
        };
        let world = create_world(&dir, &w, (10, 64, -3), 1000).unwrap();
        assert!(world.join("region").is_dir());
        let info = LevelInfo::read(&world).unwrap();
        assert_eq!(info.name, "Test World");
        assert_eq!(info.seed, -5);
        assert_eq!(info.generator, "largeBiomes");
        assert_eq!(info.spawn, (10, 64, -3));
        assert_eq!(info.game_type, 1);
        assert!(info.allow_commands);
        assert_eq!(info.version, 19133);
        assert!(info.player.is_none());

        let player = PlayerPos {
            x: 1.5,
            y: 80.0,
            z: -2.5,
            yaw: 45.0,
            pitch: 10.0,
            dimension: 0,
        };
        let mut state = crate::player::PlayerState::new(crate::player::GameType::Creative);
        state.inventory.main[0] = Some(mc_item::ItemStack::new(
            mc_item::item_by_name("diamond").unwrap(),
            3,
            0,
        ));
        state.xp_level = 4;
        save_progress(
            &world,
            &Progress {
                player,
                state: Some(&state),
                total_time: 500,
                day_time: 1500,
                now_ms: 2000,
                motion: Some(EntityMotion {
                    motion: [0.0, -0.0784, 0.0],
                    on_ground: true,
                    fall_distance: 0.0,
                    fire: -20,
                }),
                weather: Some(WeatherClock {
                    raining: true,
                    rain_time: 1234,
                    thundering: false,
                    thunder_time: 99,
                }),
            },
        )
        .unwrap();
        let info = LevelInfo::read(&world).unwrap();
        assert_eq!(info.player, Some(player));
        assert_eq!(
            (
                info.raining,
                info.rain_time,
                info.thundering,
                info.thunder_time
            ),
            (true, 1234, false, 99)
        );
        let back = crate::player::PlayerState::read_nbt(
            info.player_nbt.as_ref().unwrap(),
            crate::player::GameType::Survival,
        );
        assert_eq!(back, state);
        assert_eq!(
            (info.total_time, info.day_time, info.last_played),
            (500, 1500, 2000)
        );
        assert!(world.join("level.dat_old").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_data_is_an_error() {
        assert!(matches!(
            LevelInfo::from_nbt(&NbtCompound::new()),
            Err(LevelError::NoData)
        ));
    }
}
