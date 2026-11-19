//! `Potion`, `PotionEffect` and `PotionHelper`, and what `ItemPotion`
//! derives from them for a potion stack: its effects, liquid colour, name,
//! tooltip lines and the creative list.
//!
//! A potion's damage value is a bit field that `PotionHelper` reads with
//! small boolean expressions (`potionRequirements`): bits 0–3 pick the
//! effect, bit 5 (glowstone) strengthens it, bit 6 (redstone) lengthens it,
//! bit 13 marks a drinkable potion and bit 14 a splash potion.

use crate::{ItemStack, Translate};
use mc_nbt::{NbtCompound, NbtTag};

/// `SharedMonsterAttributes`: the attributes potions modify.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Attribute {
    MovementSpeed,
    AttackDamage,
    MaxHealth,
}

impl Attribute {
    /// `getAttributeUnlocalizedName`
    pub fn name(self) -> &'static str {
        match self {
            Attribute::MovementSpeed => "generic.movementSpeed",
            Attribute::AttackDamage => "generic.attackDamage",
            Attribute::MaxHealth => "generic.maxHealth",
        }
    }
}

/// The `AttributeModifier` a potion registers (`func_111184_a`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PotionModifier {
    pub attribute: Attribute,
    pub uuid: &'static str,
    pub amount: f64,
    /// 0 adds, 1 and 2 multiply.
    pub operation: u8,
}

/// One registered potion (`Potion.potionTypes[id]`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Potion {
    pub id: u8,
    /// `getName()`: the translation key, e.g. `potion.moveSpeed`.
    pub name: &'static str,
    /// `isBadEffect`
    pub bad: bool,
    /// `getLiquidColor`
    pub liquid_color: u32,
    /// `getStatusIconIndex`: column + row × 8 in `inventory.png`'s icons,
    /// −1 for none.
    pub icon: i8,
    /// `getEffectiveness`: 0.5 for bad effects unless set.
    pub effectiveness: f64,
    /// `isInstant` (`PotionHealth`).
    pub instant: bool,
    /// `func_111186_k`: the attribute modifier it applies.
    pub modifier: Option<PotionModifier>,
}

pub const SPEED: u8 = 1;
pub const SLOWNESS: u8 = 2;
pub const HASTE: u8 = 3;
pub const MINING_FATIGUE: u8 = 4;
pub const STRENGTH: u8 = 5;
pub const INSTANT_HEALTH: u8 = 6;
pub const INSTANT_DAMAGE: u8 = 7;
pub const JUMP_BOOST: u8 = 8;
pub const NAUSEA: u8 = 9;
pub const REGENERATION: u8 = 10;
pub const RESISTANCE: u8 = 11;
pub const FIRE_RESISTANCE: u8 = 12;
pub const WATER_BREATHING: u8 = 13;
pub const INVISIBILITY: u8 = 14;
pub const BLINDNESS: u8 = 15;
pub const NIGHT_VISION: u8 = 16;
pub const HUNGER: u8 = 17;
pub const WEAKNESS: u8 = 18;
pub const POISON: u8 = 19;
pub const WITHER: u8 = 20;
pub const HEALTH_BOOST: u8 = 21;
pub const ABSORPTION: u8 = 22;
pub const SATURATION: u8 = 23;

/// `new Potion(id, bad, colour)` with the constructor's effectiveness.
const fn potion(id: u8, name: &'static str, bad: bool, liquid_color: u32) -> Potion {
    Potion {
        id,
        name,
        bad,
        liquid_color,
        icon: -1,
        effectiveness: if bad { 0.5 } else { 1.0 },
        instant: false,
        modifier: None,
    }
}

impl Potion {
    /// `setIconIndex(column, row)`
    const fn icon(self, column: i8, row: i8) -> Potion {
        Potion {
            icon: column + row * 8,
            ..self
        }
    }

    /// `setEffectiveness`
    const fn effectiveness(self, effectiveness: f64) -> Potion {
        Potion {
            effectiveness,
            ..self
        }
    }

    /// `PotionHealth`
    const fn instant(self) -> Potion {
        Potion {
            instant: true,
            ..self
        }
    }

    /// `func_111184_a(attribute, uuid, amount, operation)`
    const fn modifier(
        self,
        attribute: Attribute,
        uuid: &'static str,
        amount: f64,
        operation: u8,
    ) -> Potion {
        Potion {
            modifier: Some(PotionModifier {
                attribute,
                uuid,
                amount,
                operation,
            }),
            ..self
        }
    }
}

/// `Potion.potionTypes`, in id order (ids 1–23).
pub static POTIONS: [Potion; 23] = [
    potion(SPEED, "potion.moveSpeed", false, 8171462)
        .icon(0, 0)
        .modifier(
            Attribute::MovementSpeed,
            "91AEAA56-376B-4498-935B-2F7F68070635",
            0.20000000298023224,
            2,
        ),
    potion(SLOWNESS, "potion.moveSlowdown", true, 5926017)
        .icon(1, 0)
        .modifier(
            Attribute::MovementSpeed,
            "7107DE5E-7CE8-4030-940E-514C1F160890",
            -0.15000000596046448,
            2,
        ),
    potion(HASTE, "potion.digSpeed", false, 14270531)
        .icon(2, 0)
        .effectiveness(1.5),
    potion(MINING_FATIGUE, "potion.digSlowDown", true, 4866583).icon(3, 0),
    potion(STRENGTH, "potion.damageBoost", false, 9643043)
        .icon(4, 0)
        .modifier(
            Attribute::AttackDamage,
            "648D7064-6A60-4F59-8ABE-C2C23A6DD7A9",
            3.0,
            2,
        ),
    potion(INSTANT_HEALTH, "potion.heal", false, 16262179).instant(),
    potion(INSTANT_DAMAGE, "potion.harm", true, 4393481).instant(),
    potion(JUMP_BOOST, "potion.jump", false, 7889559).icon(2, 1),
    potion(NAUSEA, "potion.confusion", true, 5578058)
        .icon(3, 1)
        .effectiveness(0.25),
    potion(REGENERATION, "potion.regeneration", false, 13458603)
        .icon(7, 0)
        .effectiveness(0.25),
    potion(RESISTANCE, "potion.resistance", false, 10044730).icon(6, 1),
    potion(FIRE_RESISTANCE, "potion.fireResistance", false, 14981690).icon(7, 1),
    potion(WATER_BREATHING, "potion.waterBreathing", false, 3035801).icon(0, 2),
    potion(INVISIBILITY, "potion.invisibility", false, 8356754).icon(0, 1),
    potion(BLINDNESS, "potion.blindness", true, 2039587)
        .icon(5, 1)
        .effectiveness(0.25),
    potion(NIGHT_VISION, "potion.nightVision", false, 2039713).icon(4, 1),
    potion(HUNGER, "potion.hunger", true, 5797459).icon(1, 1),
    potion(WEAKNESS, "potion.weakness", true, 4738376)
        .icon(5, 0)
        .modifier(
            Attribute::AttackDamage,
            "22653B89-116E-49DC-9B6B-9971489B5BE5",
            2.0,
            0,
        ),
    potion(POISON, "potion.poison", true, 5149489)
        .icon(6, 0)
        .effectiveness(0.25),
    potion(WITHER, "potion.wither", true, 3484199)
        .icon(1, 2)
        .effectiveness(0.25),
    potion(HEALTH_BOOST, "potion.healthBoost", false, 16284963)
        .icon(2, 2)
        .modifier(
            Attribute::MaxHealth,
            "5D6F0BA2-1186-46AC-B896-C61C5CEE99CC",
            4.0,
            0,
        ),
    potion(ABSORPTION, "potion.absorption", false, 2445989).icon(2, 2),
    potion(SATURATION, "potion.saturation", false, 16262179).instant(),
];

/// `Potion.potionTypes[id]`
pub fn by_id(id: i32) -> Option<&'static Potion> {
    usize::try_from(id - 1).ok().and_then(|i| POTIONS.get(i))
}

impl Potion {
    /// `hasStatusIcon`
    pub fn has_status_icon(&self) -> bool {
        self.icon >= 0
    }

    /// `isReady(duration, amplifier)`: whether the effect acts this tick.
    pub fn is_ready(&self, duration: i32, amplifier: i32) -> bool {
        let every = |base: i32| {
            let n = base.wrapping_shr(amplifier as u32);
            n <= 0 || duration % n == 0
        };
        match self.id {
            _ if self.instant => duration >= 1,
            REGENERATION => every(50),
            POISON => every(25),
            WITHER => every(40),
            HUNGER => true,
            _ => false,
        }
    }

    /// `func_111183_a(amplifier, modifier)`: the modifier amount at an
    /// amplifier (`PotionAttackDamage` scales strength and weakness by
    /// fixed steps instead).
    pub fn modifier_amount(&self, amplifier: i32, m: &PotionModifier) -> f64 {
        match self.id {
            WEAKNESS => (-0.5f32 * (amplifier + 1) as f32) as f64,
            STRENGTH => 1.3 * (amplifier + 1) as f64,
            _ => m.amount * (amplifier + 1) as f64,
        }
    }
}

/// `PotionEffect`: an effect with its remaining time and strength.
#[derive(Debug, Clone, Copy)]
pub struct PotionEffect {
    /// `potionID`
    pub id: u8,
    pub duration: i32,
    pub amplifier: i32,
    /// `isSplashPotion`
    pub splash: bool,
    /// `isAmbient`: from a beacon.
    pub ambient: bool,
    /// `isPotionDurationMax`: shown as `**:**`.
    pub duration_max: bool,
}

/// `PotionEffect.equals` leaves `isPotionDurationMax` out.
impl PartialEq for PotionEffect {
    fn eq(&self, o: &Self) -> bool {
        self.id == o.id
            && self.amplifier == o.amplifier
            && self.duration == o.duration
            && self.splash == o.splash
            && self.ambient == o.ambient
    }
}

impl PotionEffect {
    pub fn new(id: u8, duration: i32, amplifier: i32) -> Self {
        PotionEffect {
            id,
            duration,
            amplifier,
            splash: false,
            ambient: false,
            duration_max: false,
        }
    }

    pub fn potion(&self) -> Option<&'static Potion> {
        by_id(self.id as i32)
    }

    /// `getEffectName`: the potion's translation key.
    pub fn effect_name(&self) -> &'static str {
        self.potion().map_or("", |p| p.name)
    }

    /// `combine`: merge a later effect of the same potion.
    pub fn combine(&mut self, o: &PotionEffect) {
        if o.amplifier > self.amplifier {
            self.amplifier = o.amplifier;
            self.duration = o.duration;
        } else if o.amplifier == self.amplifier && self.duration < o.duration {
            self.duration = o.duration;
        } else if !o.ambient && self.ambient {
            self.ambient = o.ambient;
        }
    }

    /// `readCustomPotionEffectFromNBT`: `None` for an unregistered id.
    pub fn from_nbt(c: &NbtCompound) -> Option<Self> {
        let id = java_int(c.get("Id")) as i8;
        let potion = by_id(id as i32)?;
        Some(PotionEffect {
            ambient: java_int(c.get("Ambient")) as i8 != 0,
            ..PotionEffect::new(
                potion.id,
                java_int(c.get("Duration")),
                java_int(c.get("Amplifier")) as i8 as i32,
            )
        })
    }

    /// `writeCustomPotionEffectToNBT`
    pub fn write_nbt(&self, c: &mut NbtCompound) {
        c.put_byte("Id", self.id as i8);
        c.put_byte("Amplifier", self.amplifier as i8);
        c.put_int("Duration", self.duration);
        c.put_bool("Ambient", self.ambient);
    }
}

/// `NBTPrimitive.func_150287_d`: any number tag as a Java `int` (0 when
/// missing or not a number).
fn java_int(tag: Option<&NbtTag>) -> i32 {
    match tag {
        Some(NbtTag::Byte(v)) => *v as i32,
        Some(NbtTag::Short(v)) => *v as i32,
        Some(NbtTag::Int(v)) => *v,
        Some(NbtTag::Long(v)) => *v as i32,
        Some(NbtTag::Float(v)) => v.floor() as i32,
        Some(NbtTag::Double(v)) => v.floor() as i32,
        _ => 0,
    }
}

/// `StringUtils.ticksToElapsedTime`: `m:ss`.
pub fn ticks_to_elapsed_time(ticks: i32) -> String {
    let seconds = ticks / 20;
    let (minutes, seconds) = (seconds / 60, seconds % 60);
    if seconds < 10 {
        format!("{minutes}:0{seconds}")
    } else {
        format!("{minutes}:{seconds}")
    }
}

/// `Potion.getDurationString`
pub fn duration_string(e: &PotionEffect) -> String {
    if e.duration_max {
        "**:**".into()
    } else {
        ticks_to_elapsed_time(e.duration)
    }
}

// --- PotionHelper ---------------------------------------------------------

/// `PotionHelper.sugarEffect` and the other brewing ingredients.
pub const SUGAR: &str = "-0+1-2-3&4-4+13";
pub const GHAST_TEAR: &str = "+0-1-2-3&4-4+13";
pub const SPIDER_EYE: &str = "-0-1+2-3&4-4+13";
pub const FERMENTED_SPIDER_EYE: &str = "-0+3-4+13";
pub const SPECKLED_MELON: &str = "+0-1+2-3&4-4+13";
pub const BLAZE_POWDER: &str = "+0-1-2+3&4-4+13";
pub const MAGMA_CREAM: &str = "+0+1-2-3&4-4+13";
pub const REDSTONE: &str = "-5+6-7";
pub const GLOWSTONE: &str = "+5-6-7";
pub const GUNPOWDER: &str = "+14&13-13";
pub const GOLDEN_CARROT: &str = "-0+1+2-3+13&4-4";
/// `field_151423_m`: the pufferfish.
pub const PUFFERFISH: &str = "+0-1+2+3+13&4-4";

/// `potionRequirements`: the expression a damage value must satisfy for
/// a potion's effect; its value is the duration level.
fn requirement(id: u8) -> Option<&'static str> {
    Some(match id {
        REGENERATION => "0 & !1 & !2 & !3 & 0+6",
        SPEED => "!0 & 1 & !2 & !3 & 1+6",
        FIRE_RESISTANCE => "0 & 1 & !2 & !3 & 0+6",
        INSTANT_HEALTH => "0 & !1 & 2 & !3",
        POISON => "!0 & !1 & 2 & !3 & 2+6",
        WEAKNESS => "!0 & !1 & !2 & 3 & 3+6",
        INSTANT_DAMAGE => "!0 & !1 & 2 & 3",
        SLOWNESS => "!0 & 1 & !2 & 3 & 3+6",
        STRENGTH => "0 & !1 & !2 & 3 & 3+6",
        NIGHT_VISION => "!0 & 1 & 2 & !3 & 2+6",
        INVISIBILITY => "!0 & 1 & 2 & 3 & 2+6",
        WATER_BREATHING => "0 & !1 & 2 & 3 & 2+6",
        _ => return None,
    })
}

/// `potionAmplifiers`: glowstone's bit 5 for the potions it strengthens.
fn amplifier_expr(id: u8) -> Option<&'static str> {
    matches!(
        id,
        SPEED
            | HASTE
            | STRENGTH
            | REGENERATION
            | INSTANT_DAMAGE
            | INSTANT_HEALTH
            | RESISTANCE
            | POISON
    )
    .then_some("5")
}

/// `PotionHelper.potionPrefixes`, indexed by `func_77909_a`.
pub const PREFIXES: [&str; 32] = [
    "potion.prefix.mundane",
    "potion.prefix.uninteresting",
    "potion.prefix.bland",
    "potion.prefix.clear",
    "potion.prefix.milky",
    "potion.prefix.diffuse",
    "potion.prefix.artless",
    "potion.prefix.thin",
    "potion.prefix.awkward",
    "potion.prefix.flat",
    "potion.prefix.bulky",
    "potion.prefix.bungling",
    "potion.prefix.buttered",
    "potion.prefix.smooth",
    "potion.prefix.suave",
    "potion.prefix.debonair",
    "potion.prefix.thick",
    "potion.prefix.elegant",
    "potion.prefix.fancy",
    "potion.prefix.charming",
    "potion.prefix.dashing",
    "potion.prefix.refined",
    "potion.prefix.cordial",
    "potion.prefix.sparkling",
    "potion.prefix.potent",
    "potion.prefix.foul",
    "potion.prefix.odorless",
    "potion.prefix.rank",
    "potion.prefix.harsh",
    "potion.prefix.acrid",
    "potion.prefix.gross",
    "potion.prefix.stinky",
];

/// `checkFlag`: is bit `bit` of `v` set?
pub fn check_flag(v: i32, bit: i32) -> bool {
    v & 1i32.wrapping_shl(bit as u32) != 0
}

/// `countSetFlags` (of a positive value; 0 otherwise).
fn count_set_flags(v: i32) -> i32 {
    if v > 0 { v.count_ones() as i32 } else { 0 }
}

/// `func_77904_a`: one term of a requirement expression.
fn term(not: bool, has_mult: bool, neg: bool, cmp: i8, bit: i32, mult: i32, damage: i32) -> i32 {
    let mut v = if not {
        (!check_flag(damage, bit)) as i32
    } else if cmp != -1 {
        let n = count_set_flags(damage);
        match cmp {
            0 => (n == bit) as i32,
            1 => (n > bit) as i32,
            _ => (n < bit) as i32,
        }
    } else {
        check_flag(damage, bit) as i32
    };
    if has_mult {
        v *= mult;
    }
    if neg {
        v = -v;
    }
    v
}

/// `parsePotionEffects(s, start, end, damage)`: evaluate the expression in
/// `s[start..end]` against a damage value. `|` takes the first positive
/// side, `&` the larger of two positive sides (0 if either is not), and
/// the rest sums `[!|-][=|<|>]bit[*mult]` terms.
fn parse(s: &[u8], start: i32, end: i32, damage: i32) -> i32 {
    if !(start < s.len() as i32 && end >= 0 && start < end) {
        return 0;
    }
    let find = |c: u8| {
        s[start as usize..]
            .iter()
            .position(|&b| b == c)
            .map(|i| i as i32 + start)
    };
    if let Some(bar) = find(b'|').filter(|&i| i < end) {
        let a = parse(s, start, bar - 1, damage);
        if a > 0 {
            return a;
        }
        let b = parse(s, bar + 1, end, damage);
        return b.max(0);
    }
    if let Some(amp) = find(b'&').filter(|&i| i < end) {
        let a = parse(s, start, amp - 1, damage);
        if a <= 0 {
            return 0;
        }
        let b = parse(s, amp + 1, end, damage);
        return if b <= 0 { 0 } else { a.max(b) };
    }
    let mut t = Term::NEW;
    let mut total = 0i32;
    for &c in &s[start as usize..end.min(s.len() as i32) as usize] {
        match c {
            b'0'..=b'9' => {
                let digit = (c - b'0') as i32;
                if t.star {
                    t.mult = digit;
                    t.has_mult = true;
                } else {
                    t.bit = t.bit.wrapping_mul(10).wrapping_add(digit);
                    t.has_num = true;
                }
            }
            b'*' => t.star = true,
            b'!' | b'-' | b'+' | b'=' | b'<' | b'>' => {
                if t.has_num {
                    total = total.wrapping_add(t.value(damage));
                    t = Term::NEW;
                }
                match c {
                    b'!' => t.not = true,
                    b'-' => t.neg = true,
                    b'=' => t.cmp = 0,
                    b'<' => t.cmp = 2,
                    b'>' => t.cmp = 1,
                    _ => {}
                }
            }
            _ => {}
        }
    }
    if t.has_num {
        total = total.wrapping_add(t.value(damage));
    }
    total
}

/// The term `parsePotionEffects` is reading: `var6`–`var13`.
#[derive(Clone, Copy)]
struct Term {
    not: bool,
    neg: bool,
    star: bool,
    has_mult: bool,
    has_num: bool,
    cmp: i8,
    bit: i32,
    mult: i32,
}

impl Term {
    const NEW: Term = Term {
        not: false,
        neg: false,
        star: false,
        has_mult: false,
        has_num: false,
        cmp: -1,
        bit: 0,
        mult: 0,
    };

    fn value(&self, damage: i32) -> i32 {
        term(
            self.not,
            self.has_mult,
            self.neg,
            self.cmp,
            self.bit,
            self.mult,
            damage,
        )
    }
}

fn eval(expr: &str, damage: i32) -> i32 {
    parse(expr.as_bytes(), 0, expr.len() as i32, damage)
}

/// `(int) Math.round(x)`: halves round up.
fn java_round(x: f64) -> i32 {
    (x + 0.5).floor() as i64 as i32
}

/// The splash bit of a potion's damage value.
pub const SPLASH_BIT: i32 = 16384;

/// `PotionHelper.getPotionEffects(damage, false)`: the effects a damage
/// value brews to, in potion id order (empty for none).
pub fn potion_effects(damage: i32) -> Vec<PotionEffect> {
    let mut out = Vec::new();
    for p in &POTIONS {
        let Some(req) = requirement(p.id) else {
            continue;
        };
        let level = eval(req, damage);
        if level <= 0 {
            continue;
        }
        let amplifier = amplifier_expr(p.id).map_or(0, |a| eval(a, damage).max(0));
        let duration = if p.instant {
            1
        } else {
            let mut d = 1200i32.wrapping_mul(level.wrapping_mul(3).wrapping_add((level - 1) * 2));
            d = d.wrapping_shr(amplifier as u32);
            d = java_round(d as f64 * p.effectiveness);
            if damage & SPLASH_BIT != 0 {
                d = java_round(d as f64 * 0.75 + 0.5);
            }
            d
        };
        let mut e = PotionEffect::new(p.id, duration, amplifier);
        e.splash = damage & SPLASH_BIT != 0;
        out.push(e);
    }
    out
}

/// `PotionHelper.calcPotionLiquidColor`: the average liquid colour of the
/// effects, each counted once per amplifier level; water's blue for none.
pub fn liquid_color(effects: &[PotionEffect]) -> u32 {
    if effects.is_empty() {
        return 3694022;
    }
    let (mut r, mut g, mut b, mut n) = (0f32, 0f32, 0f32, 0f32);
    for e in effects {
        let c = e.potion().map_or(0, |p| p.liquid_color);
        for _ in 0..=e.amplifier {
            r += (c >> 16 & 255) as f32 / 255.0;
            g += (c >> 8 & 255) as f32 / 255.0;
            b += (c & 255) as f32 / 255.0;
            n += 1.0;
        }
    }
    if n == 0.0 {
        // Negative amplifiers count no levels: Java divides 0 by 0.
        return 0;
    }
    let r = (r / n * 255.0) as i32;
    let g = (g / n * 255.0) as i32;
    let b = (b / n * 255.0) as i32;
    (r << 16 | g << 8 | b) as u32
}

/// `PotionHelper.func_77915_a(damage, false)`: the liquid colour of a
/// damage value.
pub fn potion_color(damage: i32) -> u32 {
    liquid_color(&potion_effects(damage))
}

/// `func_82817_b`: whether every effect comes from a beacon.
pub fn all_ambient(effects: &[PotionEffect]) -> bool {
    effects.iter().all(|e| e.ambient)
}

/// `func_77908_a(v, a, b, c, d, e)`: five bits of `v` packed high to low.
fn pack_bits(v: i32, bits: [i32; 5]) -> usize {
    bits.iter()
        .fold(0, |acc, &b| acc << 1 | check_flag(v, b) as usize)
}

/// `func_77905_c`: the prefix ("Awkward", "Thick", …) of a potion without
/// effects, from bits 5, 4, 3, 2 and 1.
pub fn prefix_key(damage: i32) -> &'static str {
    PREFIXES[pack_bits(damage, [5, 4, 3, 2, 1])]
}

/// `brewBitOperations`
fn brew_bit(v: i32, bit: i32, remove: bool, toggle: bool, require: bool) -> i32 {
    let mask = 1i32.wrapping_shl(bit as u32);
    if require {
        if !check_flag(v, bit) {
            return 0;
        }
        v
    } else if remove {
        v & !mask
    } else if toggle {
        v ^ mask
    } else {
        v | mask
    }
}

/// `PotionHelper.applyIngredient`: the damage value an ingredient brews a
/// potion into.
pub fn apply_ingredient(damage: i32, ingredient: &str) -> i32 {
    let mut v = damage;
    let (mut has_num, mut toggle, mut remove, mut require) = (false, false, false, false);
    let mut num = 0i32;
    for c in ingredient.bytes() {
        match c {
            b'0'..=b'9' => {
                num = num.wrapping_mul(10).wrapping_add((c - b'0') as i32);
                has_num = true;
            }
            b'!' | b'-' | b'+' | b'&' => {
                if has_num {
                    v = brew_bit(v, num, remove, toggle, require);
                    (require, toggle, remove, has_num, num) = (false, false, false, false, 0);
                }
                match c {
                    b'!' => toggle = true,
                    b'-' => remove = true,
                    b'&' => require = true,
                    _ => {}
                }
            }
            _ => {}
        }
    }
    if has_num {
        v = brew_bit(v, num, remove, toggle, require);
    }
    v & 32767
}

// --- ItemPotion -------------------------------------------------------------

/// `ItemPotion.isSplash`
pub fn is_splash(damage: i32) -> bool {
    damage & SPLASH_BIT != 0
}

/// `ItemPotion.getEffects(stack)`: the `CustomPotionEffects` list when the
/// stack has one, else what its damage value brews to.
pub fn effects(stack: &ItemStack) -> Vec<PotionEffect> {
    let custom = stack
        .tag
        .as_ref()
        .and_then(|t| t.get("CustomPotionEffects"))
        .and_then(NbtTag::as_list);
    match custom {
        // getTagList(.., 10): a list of anything but compounds reads empty.
        Some(list) => list
            .iter()
            .filter_map(NbtTag::as_compound)
            .filter_map(PotionEffect::from_nbt)
            .collect(),
        None => potion_effects(stack.damage),
    }
}

/// `ItemPotion.hasEffect`: brewed potions glint.
pub fn has_effect(stack: &ItemStack) -> bool {
    !effects(stack).is_empty()
}

/// `ItemPotion.isEffectInstant(damage)`
pub fn is_effect_instant(damage: i32) -> bool {
    potion_effects(damage)
        .iter()
        .any(|e| e.potion().is_some_and(|p| p.instant))
}

/// `ItemPotion.getColorFromItemStack(stack, pass)`: pass 0 is the liquid
/// overlay (coloured by the damage value alone), pass 1 the bottle.
pub fn color(stack: &ItemStack, pass: u8) -> u32 {
    if pass > 0 {
        0xFFFFFF
    } else {
        potion_color(stack.damage)
    }
}

/// `ItemPotion.getItemStackDisplayName`
pub fn display_name(stack: &ItemStack, t: &dyn Translate) -> String {
    let d = stack.damage;
    if d == 0 {
        return t.tr("item.emptyPotion.name").trim().to_string();
    }
    let prefix = if is_splash(d) {
        format!("{} ", t.tr("potion.prefix.grenade").trim())
    } else {
        String::new()
    };
    match effects(stack).first() {
        Some(e) => format!(
            "{prefix}{}",
            t.tr(&format!("{}.postfix", e.effect_name())).trim()
        ),
        None => format!(
            "{} {}",
            t.tr(prefix_key(d)).trim(),
            t.tr(&stack.item.translation_key()).trim()
        ),
    }
}

/// `ItemPotion.addInformation`: one line per effect (red for harmful
/// ones), then what the attribute modifiers do once drunk.
pub fn add_information(stack: &ItemStack, t: &dyn Translate, lines: &mut Vec<String>) {
    if stack.damage == 0 {
        return;
    }
    let list = effects(stack);
    let mut modifiers: Vec<(Attribute, f64, u8)> = Vec::new();
    if list.is_empty() {
        lines.push(format!("§7{}", t.tr("potion.empty").trim()));
    }
    for e in &list {
        let Some(p) = e.potion() else { continue };
        let mut line = t.tr(e.effect_name()).trim().to_string();
        if let Some(m) = &p.modifier {
            modifiers.push((m.attribute, p.modifier_amount(e.amplifier, m), m.operation));
        }
        if e.amplifier > 0 {
            line = format!(
                "{line} {}",
                t.tr(&format!("potion.potency.{}", e.amplifier)).trim()
            );
        }
        if e.duration > 20 {
            line = format!("{line} ({})", duration_string(e));
        }
        lines.push(format!("{}{line}", if p.bad { "§c" } else { "§7" }));
    }
    if modifiers.is_empty() {
        return;
    }
    lines.push(String::new());
    lines.push(format!("§5{}", t.tr("potion.effects.whenDrank")));
    for (attribute, amount, op) in crate::java_hash_order(modifiers, |m| m.0.name()) {
        let shown = if op == 1 || op == 2 {
            amount * 100.0
        } else {
            amount
        };
        let name = t.tr(&format!("attribute.name.{}", attribute.name()));
        if amount > 0.0 {
            let n = crate::decimal_format(shown);
            lines.push(format!(
                "§9{}",
                t.tr_format(&format!("attribute.modifier.plus.{op}"), &[&n, &name])
            ));
        } else if amount < 0.0 {
            let n = crate::decimal_format(-shown);
            lines.push(format!(
                "§c{}",
                t.tr_format(&format!("attribute.modifier.take.{op}"), &[&n, &name])
            ));
        }
    }
}

/// `ItemPotion.getSubItems`: the water bottle, then every potion a damage
/// value from 0–15 brews to (drinkable and splash, plain, strengthened and
/// lengthened), once per distinct effect list — at the place of its first
/// damage value, with the last damage value that brews to it.
pub fn sub_damages() -> Vec<i32> {
    let mut seen: Vec<(Vec<PotionEffect>, i32)> = Vec::new();
    for low in 0..=15 {
        for kind in [8192, SPLASH_BIT] {
            for extra in [0, 32, 64] {
                let d = low | kind | extra;
                let list = potion_effects(d);
                if list.is_empty() {
                    continue;
                }
                match seen.iter_mut().find(|(l, _)| *l == list) {
                    Some(e) => e.1 = d,
                    None => seen.push((list, d)),
                }
            }
        }
    }
    std::iter::once(0)
        .chain(seen.into_iter().map(|(_, d)| d))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item_by_name;
    use mc_nbt::NbtList;
    use std::collections::HashMap;

    /// The `en_US.lang` lines potion names and tooltips use.
    struct Lang(HashMap<&'static str, &'static str>);

    impl Lang {
        fn new() -> Self {
            Lang(HashMap::from([
                ("item.potion.name", "Potion"),
                ("item.emptyPotion.name", "Water Bottle"),
                ("potion.prefix.grenade", "Splash"),
                ("potion.prefix.awkward", "Awkward"),
                ("potion.prefix.mundane", "Mundane"),
                ("potion.prefix.thick", "Thick"),
                ("potion.empty", "No Effects"),
                ("potion.effects.whenDrank", "When Applied:"),
                ("potion.moveSpeed", "Speed"),
                ("potion.moveSpeed.postfix", "Potion of Swiftness"),
                ("potion.heal", "Instant Health"),
                ("potion.heal.postfix", "Potion of Healing"),
                ("potion.weakness", "Weakness"),
                ("potion.potency.1", "II"),
                ("attribute.name.generic.movementSpeed", "Speed"),
                ("attribute.name.generic.attackDamage", "Attack Damage"),
                ("attribute.modifier.plus.2", "+%s%% %s"),
                ("attribute.modifier.take.0", "-%s %s"),
            ]))
        }
    }

    impl Translate for Lang {
        fn tr(&self, key: &str) -> String {
            self.0.get(key).map_or(key, |v| v).to_string()
        }
        fn tr_format(&self, key: &str, args: &[&str]) -> String {
            let mut out = self.tr(key).replace("%%", "\u{0}");
            for a in args {
                out = out.replacen("%s", a, 1);
            }
            out.replace('\u{0}', "%")
        }
    }

    fn stack(damage: i32) -> ItemStack {
        ItemStack::new(item_by_name("potion").unwrap(), 1, damage)
    }

    #[test]
    fn the_registry_matches_potion_java() {
        assert_eq!(
            POTIONS.iter().map(|p| p.id).collect::<Vec<_>>(),
            (1..=23).collect::<Vec<_>>()
        );
        let speed = by_id(1).unwrap();
        assert_eq!(
            (speed.liquid_color, speed.icon, speed.bad),
            (8171462, 0, false)
        );
        assert_eq!(by_id(15).unwrap().effectiveness, 0.25);
        assert_eq!(by_id(2).unwrap().effectiveness, 0.5);
        assert!(by_id(6).unwrap().instant && !by_id(6).unwrap().has_status_icon());
        assert_eq!(by_id(16).unwrap().icon, 12);
        assert!(by_id(0).is_none() && by_id(24).is_none());
    }

    #[test]
    fn requirements_pick_the_brewed_effects() {
        // Potion of Swiftness: bit 1 and the drinkable bit.
        assert_eq!(
            potion_effects(8194),
            vec![PotionEffect::new(SPEED, 3600, 0)]
        );
        // Glowstone (bit 5) strengthens it and halves the time.
        assert_eq!(
            potion_effects(8226),
            vec![PotionEffect::new(SPEED, 1800, 1)]
        );
        // Redstone (bit 6) lengthens it.
        assert_eq!(
            potion_effects(8258),
            vec![PotionEffect::new(SPEED, 9600, 0)]
        );
        // Healing is instant; Splash Healing II is 16421.
        let mut heal = PotionEffect::new(INSTANT_HEALTH, 1, 1);
        heal.splash = true;
        assert_eq!(potion_effects(16421), vec![heal]);
        // Splash potions last three quarters as long (plus half a tick,
        // rounded up).
        assert_eq!(potion_effects(16386)[0].duration, 2701);
        // Regeneration and poison take a quarter.
        assert_eq!(potion_effects(8193)[0].duration, 900);
        assert!(potion_effects(0).is_empty() && potion_effects(16).is_empty());
        assert!(potion_effects(8192).is_empty());
    }

    #[test]
    fn liquid_colours_average_the_effects() {
        assert_eq!(potion_color(0), 0x385DC6);
        assert_eq!(potion_color(8194), 8171462);
        assert_eq!(potion_color(16421), 16262179);
        let mixed = [
            PotionEffect::new(SPEED, 100, 0),
            PotionEffect::new(INSTANT_HEALTH, 1, 1),
        ];
        // Healing counts twice for its amplifier.
        let (s, h) = (8171462u32, 16262179u32);
        let avg = |sh: u32| {
            let f = |c: u32| (c >> sh & 255) as f32 / 255.0;
            ((f(s) + f(h) + f(h)) / 3.0 * 255.0) as u32
        };
        assert_eq!(liquid_color(&mixed), avg(16) << 16 | avg(8) << 8 | avg(0));
    }

    #[test]
    fn names_follow_the_first_effect_or_the_prefix() {
        let t = Lang::new();
        assert_eq!(display_name(&stack(0), &t), "Water Bottle");
        assert_eq!(display_name(&stack(8194), &t), "Potion of Swiftness");
        assert_eq!(display_name(&stack(16421), &t), "Splash Potion of Healing");
        assert_eq!(display_name(&stack(16), &t), "Awkward Potion");
        assert_eq!(display_name(&stack(32), &t), "Thick Potion");
        assert_eq!(display_name(&stack(8192), &t), "Mundane Potion");
        assert_eq!(prefix_key(64), "potion.prefix.mundane");
    }

    #[test]
    fn tooltips_list_effects_and_modifiers() {
        let t = Lang::new();
        let mut lines = Vec::new();
        add_information(&stack(8226), &t, &mut lines);
        assert_eq!(
            lines,
            ["§7Speed II (1:30)", "", "§5When Applied:", "§9+40% Speed"]
        );
        let mut lines = Vec::new();
        add_information(&stack(16421), &t, &mut lines);
        assert_eq!(lines, ["§7Instant Health II"]);
        let mut lines = Vec::new();
        add_information(&stack(8200), &t, &mut lines);
        assert_eq!(lines[0], "§cWeakness (1:30)");
        assert_eq!(lines[3], "§c-0.5 Attack Damage");
        let mut lines = Vec::new();
        add_information(&stack(16), &t, &mut lines);
        assert_eq!(lines, ["§7No Effects"]);
        let mut lines = Vec::new();
        add_information(&stack(0), &t, &mut lines);
        assert!(lines.is_empty());
    }

    #[test]
    fn custom_effects_replace_the_damage_value() {
        let mut s = stack(8194);
        let mut list = NbtList::new();
        let mut c = NbtCompound::new();
        PotionEffect::new(NIGHT_VISION, 600, 0).write_nbt(&mut c);
        list.push_compound(c).unwrap();
        let mut tag = NbtCompound::new();
        tag.put_list("CustomPotionEffects", list);
        s.tag = Some(tag);
        assert_eq!(effects(&s), vec![PotionEffect::new(NIGHT_VISION, 600, 0)]);
        // The colour still follows the damage value.
        assert_eq!(color(&s, 0), 8171462);
        assert_eq!(color(&s, 1), 0xFFFFFF);
        let mut bad = NbtCompound::new();
        bad.put_byte("Id", 40);
        assert!(PotionEffect::from_nbt(&bad).is_none());
    }

    #[test]
    fn ingredients_brew_bits() {
        // Nether wart on a water bottle is in the brewing stand; here the
        // awkward potion (16) takes sugar to Swiftness.
        assert_eq!(apply_ingredient(16, SUGAR), 8194);
        assert_eq!(apply_ingredient(8194, GLOWSTONE), 8226);
        assert_eq!(apply_ingredient(8194, GUNPOWDER), 16386);
        assert_eq!(apply_ingredient(0, REDSTONE), 64);
    }

    #[test]
    fn the_creative_list_matches_get_sub_items() {
        let d = sub_damages();
        assert_eq!(d[0], 0);
        assert_eq!(&d[1..4], &[8193, 8225, 8257]);
        // Fire resistance has no strengthened form: the glowstone damage
        // value replaces it in place.
        assert!(d.contains(&8227) && !d.contains(&8195));
        assert!(d.iter().all(|&v| v == 0 || !potion_effects(v).is_empty()));
    }

    #[test]
    fn durations_print_as_minutes_and_seconds() {
        assert_eq!(ticks_to_elapsed_time(3600), "3:00");
        assert_eq!(ticks_to_elapsed_time(900), "0:45");
        assert_eq!(ticks_to_elapsed_time(1220), "1:01");
        let mut e = PotionEffect::new(SPEED, 100, 0);
        e.duration_max = true;
        assert_eq!(duration_string(&e), "**:**");
    }

    #[test]
    fn effects_tick_on_their_own_schedules() {
        let regen = by_id(REGENERATION as i32).unwrap();
        assert!(regen.is_ready(50, 0) && !regen.is_ready(49, 0));
        assert!(regen.is_ready(25, 1));
        assert!(by_id(HUNGER as i32).unwrap().is_ready(7, 0));
        assert!(by_id(INSTANT_HEALTH as i32).unwrap().is_ready(1, 0));
        assert!(!by_id(SPEED as i32).unwrap().is_ready(20, 0));
    }
}
