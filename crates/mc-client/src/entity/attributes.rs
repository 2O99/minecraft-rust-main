//! `net.minecraft.entity.ai.attributes`: a living entity's attributes
//! (`ServersideAttributeMap` of `ModifiableAttributeInstance`s, which both
//! sides use) and how `SharedMonsterAttributes` saves them.
//!
//! The modifiers of one operation sit in a Java `HashSet`, whose iteration
//! order (by `UUID.hashCode` bucket, then insertion) decides the order the
//! value is computed in — which matters for the last bits of a double when
//! several modifiers multiply. The sets here keep their modifiers in the
//! order they went in and replay that order.

use mc_item::{java_hash_bucket, java_hash_capacity, java_string_hash};
use mc_nbt::{NbtCompound, NbtList, NbtTag};

/// `AttributeModifier`. Its identity (`equals`, `hashCode`) is the UUID.
#[derive(Debug, Clone, PartialEq)]
pub struct AttributeModifier {
    pub uuid: u128,
    pub name: String,
    pub amount: f64,
    /// 0 adds to the base, 1 adds a multiple of that sum, 2 multiplies.
    pub operation: u8,
    /// `isSaved`: written to NBT (the sprint boost is not).
    pub saved: bool,
}

impl AttributeModifier {
    /// `new AttributeModifier(uuid, name, amount, operation)`: `None` where
    /// Java's constructor throws (an empty name, an operation past 2).
    pub fn new(uuid: u128, name: impl Into<String>, amount: f64, operation: i32) -> Option<Self> {
        let name = name.into();
        if name.is_empty() || !(0..=2).contains(&operation) {
            return None;
        }
        Some(AttributeModifier {
            uuid,
            name,
            amount,
            operation: operation as u8,
            saved: true,
        })
    }

    /// `UUID.hashCode`
    pub fn hash(&self) -> i32 {
        java_uuid_hash(self.uuid)
    }
}

/// `UUID.fromString` for a UUID in its canonical form.
pub fn parse_uuid(s: &str) -> u128 {
    u128::from_str_radix(&s.replace('-', ""), 16).unwrap_or(0)
}

/// `new UUID(most, least)`
pub fn uuid_from_longs(most: i64, least: i64) -> u128 {
    ((most as u64 as u128) << 64) | least as u64 as u128
}

/// `UUID.hashCode`: the two halves of `most ^ least` folded together.
pub fn java_uuid_hash(uuid: u128) -> i32 {
    let hilo = ((uuid >> 64) as u64) ^ (uuid as u64);
    ((hilo >> 32) as i32) ^ (hilo as i32)
}

/// The `HashSet` of one operation's modifiers: what it holds in the order
/// it went in, and the most it has held (which sized its table).
#[derive(Debug, Clone, Default, PartialEq)]
struct ModifierSet {
    items: Vec<AttributeModifier>,
    max_len: usize,
}

impl ModifierSet {
    fn insert(&mut self, m: AttributeModifier) {
        if !self.items.iter().any(|o| o.uuid == m.uuid) {
            self.items.push(m);
            self.max_len = self.max_len.max(self.items.len());
        }
    }

    fn remove(&mut self, uuid: u128) {
        self.items.retain(|m| m.uuid != uuid);
    }

    /// The set's iteration order.
    fn ordered(&self) -> Vec<&AttributeModifier> {
        let cap = java_hash_capacity(self.max_len);
        let mut v: Vec<&AttributeModifier> = self.items.iter().collect();
        v.sort_by_key(|m| java_hash_bucket(m.hash(), cap));
        v
    }
}

/// `RangedAttribute`: an attribute's name, default and bounds.
#[derive(Debug, Clone, PartialEq)]
pub struct RangedAttribute {
    /// `getAttributeUnlocalizedName`
    pub name: String,
    pub default: f64,
    pub min: f64,
    pub max: f64,
    /// `getDescription`, which `ServersideAttributeMap` also finds it by.
    pub description: Option<&'static str>,
    /// `getShouldWatch`: a server sends it to the client.
    pub watch: bool,
}

impl RangedAttribute {
    /// `clampValue`
    pub fn clamp(&self, v: f64) -> f64 {
        let mut v = v;
        if v < self.min {
            v = self.min;
        }
        if v > self.max {
            v = self.max;
        }
        v
    }
}

pub const MAX_HEALTH: &str = "generic.maxHealth";
pub const KNOCKBACK_RESISTANCE: &str = "generic.knockbackResistance";
pub const MOVEMENT_SPEED: &str = "generic.movementSpeed";
pub const ATTACK_DAMAGE: &str = "generic.attackDamage";

/// `SharedMonsterAttributes.maxHealth`
pub fn max_health() -> RangedAttribute {
    RangedAttribute {
        name: MAX_HEALTH.into(),
        default: 20.0,
        min: 0.0,
        max: f64::MAX,
        description: Some("Max Health"),
        watch: true,
    }
}

/// `SharedMonsterAttributes.knockbackResistance`
pub fn knockback_resistance() -> RangedAttribute {
    RangedAttribute {
        name: KNOCKBACK_RESISTANCE.into(),
        default: 0.0,
        min: 0.0,
        max: 1.0,
        description: Some("Knockback Resistance"),
        watch: false,
    }
}

/// `SharedMonsterAttributes.movementSpeed`
pub fn movement_speed() -> RangedAttribute {
    RangedAttribute {
        name: MOVEMENT_SPEED.into(),
        default: 0.699_999_988_079_071,
        min: 0.0,
        max: f64::MAX,
        description: Some("Movement Speed"),
        watch: true,
    }
}

/// `SharedMonsterAttributes.attackDamage`
pub fn attack_damage() -> RangedAttribute {
    RangedAttribute {
        name: ATTACK_DAMAGE.into(),
        default: 2.0,
        min: 0.0,
        max: f64::MAX,
        description: None,
        watch: false,
    }
}

/// `ModifiableAttributeInstance`
#[derive(Debug, Clone, PartialEq)]
pub struct AttributeInstance {
    pub attribute: RangedAttribute,
    base: f64,
    /// `mapByOperation`
    by_operation: [ModifierSet; 3],
}

impl AttributeInstance {
    pub fn new(attribute: RangedAttribute) -> Self {
        AttributeInstance {
            base: attribute.default,
            attribute,
            by_operation: Default::default(),
        }
    }

    pub fn base(&self) -> f64 {
        self.base
    }

    /// `setBaseValue`
    pub fn set_base(&mut self, v: f64) {
        self.base = v;
    }

    /// `getModifier(uuid)`
    pub fn modifier(&self, uuid: u128) -> Option<&AttributeModifier> {
        self.by_operation
            .iter()
            .flat_map(|s| s.items.iter())
            .find(|m| m.uuid == uuid)
    }

    /// `applyModifier`: Java throws for a modifier whose UUID is already
    /// applied; here it is left out.
    pub fn apply(&mut self, m: AttributeModifier) {
        if self.modifier(m.uuid).is_some() {
            return;
        }
        let op = m.operation.min(2) as usize;
        self.by_operation[op].insert(m);
    }

    /// `removeModifier`
    pub fn remove(&mut self, uuid: u128) {
        for s in &mut self.by_operation {
            s.remove(uuid);
        }
    }

    /// `removeAllModifiers`
    pub fn remove_all(&mut self) {
        let all: Vec<u128> = self.all_modifiers().iter().map(|m| m.uuid).collect();
        for uuid in all {
            self.remove(uuid);
        }
    }

    /// `func_111122_c`: every modifier, in the order of the `HashSet` it
    /// gathers them in (each operation's in turn).
    pub fn all_modifiers(&self) -> Vec<&AttributeModifier> {
        let gathered: Vec<&AttributeModifier> =
            self.by_operation.iter().flat_map(|s| s.ordered()).collect();
        let cap = java_hash_capacity(gathered.len());
        let mut v = gathered;
        v.sort_by_key(|m| java_hash_bucket(m.hash(), cap));
        v
    }

    /// `getAttributeValue` (`computeValue`)
    pub fn value(&self) -> f64 {
        let mut sum = self.base;
        for m in self.by_operation[0].ordered() {
            sum += m.amount;
        }
        let mut v = sum;
        for m in self.by_operation[1].ordered() {
            v += sum * m.amount;
        }
        for m in self.by_operation[2].ordered() {
            v *= 1.0 + m.amount;
        }
        self.attribute.clamp(v)
    }
}

/// `ServersideAttributeMap`: the attributes, in the order they were
/// registered; `attributesByName` (a `LowerStringMap`) finds them by name
/// whatever the case, or by description.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AttributeMap {
    instances: Vec<AttributeInstance>,
}

impl AttributeMap {
    /// `EntityLivingBase.applyEntityAttributes` and
    /// `EntityPlayer.applyEntityAttributes`: a player's attributes.
    pub fn player() -> Self {
        let mut m = AttributeMap::default();
        m.register(max_health());
        m.register(knockback_resistance());
        // !isAIEnabled()
        m.register(movement_speed())
            .set_base(0.100_000_001_490_116_12);
        m.register(attack_damage()).set_base(1.0);
        m
    }

    /// `registerAttribute`: Java throws for a name already registered;
    /// the existing instance is handed back instead.
    pub fn register(&mut self, a: RangedAttribute) -> &mut AttributeInstance {
        let at = match self.position(&a.name) {
            Some(i) => i,
            None => {
                self.instances.push(AttributeInstance::new(a));
                self.instances.len() - 1
            }
        };
        &mut self.instances[at]
    }

    fn position(&self, name: &str) -> Option<usize> {
        let lower = name.to_lowercase();
        self.instances
            .iter()
            .position(|i| i.attribute.name.to_lowercase() == lower)
            .or_else(|| {
                self.instances.iter().position(|i| {
                    i.attribute
                        .description
                        .is_some_and(|d| d.to_lowercase() == lower)
                })
            })
    }

    /// `getAttributeInstanceByName`
    pub fn get(&self, name: &str) -> Option<&AttributeInstance> {
        self.position(name).map(|i| &self.instances[i])
    }

    pub fn get_mut(&mut self, name: &str) -> Option<&mut AttributeInstance> {
        self.position(name).map(move |i| &mut self.instances[i])
    }

    /// `getAttributeValue` of a registered attribute (its default if not).
    pub fn value(&self, name: &str) -> f64 {
        self.get(name).map_or(0.0, AttributeInstance::value)
    }

    /// `getAllAttributes`: the `LowerStringMap`'s order.
    pub fn all(&self) -> Vec<&AttributeInstance> {
        let cap = java_hash_capacity(self.instances.len());
        let mut v: Vec<&AttributeInstance> = self.instances.iter().collect();
        v.sort_by_key(|i| {
            java_hash_bucket(java_string_hash(&i.attribute.name.to_lowercase()), cap)
        });
        v
    }

    /// `SharedMonsterAttributes.writeBaseAttributeMapToNBT`
    pub fn write_nbt(&self) -> NbtList {
        let mut list = NbtList::new();
        for i in self.all() {
            let mut c = NbtCompound::new();
            c.put_string("Name", i.attribute.name.clone());
            c.put_double("Base", i.base());
            let mods = i.all_modifiers();
            if !mods.is_empty() {
                let mut ml = NbtList::new();
                for m in mods.into_iter().filter(|m| m.saved) {
                    let mut mc = NbtCompound::new();
                    mc.put_string("Name", m.name.clone());
                    mc.put_double("Amount", m.amount);
                    mc.put_int("Operation", m.operation as i32);
                    mc.put_long("UUIDMost", (m.uuid >> 64) as u64 as i64);
                    mc.put_long("UUIDLeast", m.uuid as u64 as i64);
                    let _ = ml.push_compound(mc);
                }
                c.put_list("Modifiers", ml);
            }
            let _ = list.push_compound(c);
        }
        list
    }

    /// `SharedMonsterAttributes.func_151475_a`: the saved base values and
    /// modifiers of the attributes registered (others are ignored).
    pub fn read_nbt(&mut self, list: &NbtList) {
        for t in list.iter() {
            let NbtTag::Compound(c) = t else { continue };
            let name = c.get_string("Name").unwrap_or("");
            let Some(inst) = self.get_mut(name) else {
                continue;
            };
            inst.set_base(java_double(c.get("Base")));
            let Some(NbtTag::List(mods)) = c.get("Modifiers") else {
                continue;
            };
            for m in mods.iter() {
                let NbtTag::Compound(m) = m else { continue };
                let uuid =
                    uuid_from_longs(java_long(m.get("UUIDMost")), java_long(m.get("UUIDLeast")));
                let Some(modifier) = AttributeModifier::new(
                    uuid,
                    m.get_string("Name").unwrap_or(""),
                    java_double(m.get("Amount")),
                    java_long(m.get("Operation")) as i32,
                ) else {
                    continue;
                };
                inst.remove(uuid);
                inst.apply(modifier);
            }
        }
    }
}

/// `NBTTagCompound.getDouble`: any number tag (0 when missing).
fn java_double(tag: Option<&NbtTag>) -> f64 {
    match tag {
        Some(NbtTag::Byte(v)) => *v as f64,
        Some(NbtTag::Short(v)) => *v as f64,
        Some(NbtTag::Int(v)) => *v as f64,
        Some(NbtTag::Long(v)) => *v as f64,
        Some(NbtTag::Float(v)) => *v as f64,
        Some(NbtTag::Double(v)) => *v,
        _ => 0.0,
    }
}

/// `NBTTagCompound.getLong`: any number tag (0 when missing).
fn java_long(tag: Option<&NbtTag>) -> i64 {
    match tag {
        Some(NbtTag::Byte(v)) => *v as i64,
        Some(NbtTag::Short(v)) => *v as i64,
        Some(NbtTag::Int(v)) => *v as i64,
        Some(NbtTag::Long(v)) => *v,
        Some(NbtTag::Float(v)) => v.floor() as i64,
        Some(NbtTag::Double(v)) => v.floor() as i64,
        _ => 0,
    }
}

/// `EntityLivingBase.sprintingSpeedBoostModifier`
pub fn sprint_modifier() -> AttributeModifier {
    AttributeModifier {
        uuid: parse_uuid("662A6B8D-DA3E-4C1C-8813-96EA6097278D"),
        name: "Sprinting speed boost".into(),
        amount: 0.300_000_011_920_928_96,
        operation: 2,
        saved: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuids_hash_as_java_does() {
        // UUID.fromString("662A6B8D-DA3E-4C1C-8813-96EA6097278D").hashCode()
        let sprint = parse_uuid("662A6B8D-DA3E-4C1C-8813-96EA6097278D");
        let most = (sprint >> 64) as u64 as i64;
        let least = sprint as u64 as i64;
        assert_eq!(most, 0x662A6B8DDA3E4C1Cu64 as i64);
        assert_eq!(least, 0x881396EA6097278Du64 as i64);
        let hilo = most ^ least;
        assert_eq!(
            java_uuid_hash(sprint),
            ((hilo >> 32) as i32) ^ (hilo as i32)
        );
        assert_eq!(uuid_from_longs(most, least), sprint);
    }

    #[test]
    fn sprinting_and_swiftness_multiply_the_walk_speed() {
        let mut map = AttributeMap::player();
        let speed = map.get_mut(MOVEMENT_SPEED).unwrap();
        assert_eq!(speed.value(), 0.100_000_001_490_116_12);
        speed.apply(sprint_modifier());
        // 0.1f × (1 + 0.3f) in doubles, as getAIMoveSpeed's float.
        let sprint = speed.value();
        assert_eq!(sprint as f32, 0.130_000_01);
        // Swiftness II: 0.2 × 2 on operation 2.
        let swift = AttributeModifier::new(
            parse_uuid("91AEAA56-376B-4498-935B-2F7F68070635"),
            "potion.moveSpeed 1",
            0.200_000_002_980_232_24 * 2.0,
            2,
        )
        .unwrap();
        speed.apply(swift);
        assert!((speed.value() - 0.1 * 1.3 * 1.4).abs() < 1e-7);
        speed.remove(sprint_modifier().uuid);
        assert!((speed.value() - 0.14).abs() < 1e-7);
        // Found whatever the case, or by description.
        assert!(map.get("GENERIC.MOVEMENTSPEED").is_some());
        assert!(map.get("Movement Speed").is_some());
        assert!(map.get("generic.followRange").is_none());
    }

    #[test]
    fn attributes_save_their_base_and_saved_modifiers() {
        let mut map = AttributeMap::player();
        let speed = map.get_mut(MOVEMENT_SPEED).unwrap();
        speed.apply(sprint_modifier());
        speed.apply(
            AttributeModifier::new(
                parse_uuid("7107DE5E-7CE8-4030-940E-514C1F160890"),
                "potion.moveSlowdown 0",
                -0.150_000_005_960_464_48,
                2,
            )
            .unwrap(),
        );
        let list = map.write_nbt();
        assert_eq!(list.len(), 4);
        let speed_tag = list
            .iter()
            .filter_map(NbtTag::as_compound)
            .find(|c| c.get_string("Name") == Some(MOVEMENT_SPEED))
            .unwrap();
        // The sprint boost is not saved.
        assert_eq!(speed_tag.get_list("Modifiers").unwrap().len(), 1);
        let mut back = AttributeMap::player();
        back.read_nbt(&list);
        let v = back.value(MOVEMENT_SPEED);
        assert!((v - 0.1 * 0.85).abs() < 1e-9, "{v}");
        assert_eq!(back.value(ATTACK_DAMAGE), 1.0);
        assert_eq!(back.value(MAX_HEALTH), 20.0);
    }

    #[test]
    fn values_stay_in_range() {
        let mut kb = AttributeInstance::new(knockback_resistance());
        kb.apply(AttributeModifier::new(1, "x", 5.0, 0).unwrap());
        assert_eq!(kb.value(), 1.0);
        assert!(AttributeModifier::new(1, "", 1.0, 0).is_none());
        assert!(AttributeModifier::new(1, "x", 1.0, 3).is_none());
    }
}
