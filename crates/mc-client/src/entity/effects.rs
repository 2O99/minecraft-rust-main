//! `EntityLivingBase.activePotionsMap`: the potion effects on a living
//! entity, a Java `HashMap<Integer, PotionEffect>`.
//!
//! The map's iteration order (bucket `id & (capacity − 1)`, then the order
//! the effects went in) is the order effects act in each tick, are saved
//! in, and are listed in by the inventory, so it is replayed here.

use mc_item::potion::PotionEffect;
use mc_item::{java_hash_bucket, java_hash_capacity};
use mc_nbt::{NbtList, NbtTag};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ActiveEffects {
    /// The effects in the order they went in.
    effects: Vec<PotionEffect>,
    /// The most the map has held, which sized its table.
    max_len: usize,
}

impl ActiveEffects {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.effects.is_empty()
    }

    pub fn len(&self) -> usize {
        self.effects.len()
    }

    /// `isPotionActive(id)`
    pub fn is_active(&self, id: u8) -> bool {
        self.get(id).is_some()
    }

    /// `getActivePotionEffect`
    pub fn get(&self, id: u8) -> Option<&PotionEffect> {
        self.effects.iter().find(|e| e.id == id)
    }

    pub fn get_mut(&mut self, id: u8) -> Option<&mut PotionEffect> {
        self.effects.iter_mut().find(|e| e.id == id)
    }

    /// `activePotionsMap.put(id, effect)`: an effect of a potion already in
    /// the map takes its place.
    pub fn put(&mut self, effect: PotionEffect) {
        match self.get_mut(effect.id) {
            Some(e) => *e = effect,
            None => {
                self.effects.push(effect);
                self.max_len = self.max_len.max(self.effects.len());
            }
        }
    }

    /// `activePotionsMap.remove(id)`
    pub fn remove(&mut self, id: u8) -> Option<PotionEffect> {
        let at = self.effects.iter().position(|e| e.id == id)?;
        Some(self.effects.remove(at))
    }

    /// `getActivePotionEffects`, in the map's order.
    pub fn ordered(&self) -> Vec<PotionEffect> {
        let cap = java_hash_capacity(self.max_len);
        let mut v = self.effects.clone();
        v.sort_by_key(|e| java_hash_bucket(e.id as i32, cap));
        v
    }

    /// The potion ids in the map's order (`keySet().iterator()`).
    pub fn ids(&self) -> Vec<u8> {
        self.ordered().iter().map(|e| e.id).collect()
    }

    /// `readEntityFromNBT`'s `ActiveEffects`: each effect of a registered
    /// potion goes into the map (without `onNewPotionEffect`).
    pub fn read_nbt(list: &NbtList) -> Self {
        let mut m = ActiveEffects::new();
        for t in list.iter() {
            if let NbtTag::Compound(c) = t
                && let Some(e) = PotionEffect::from_nbt(c)
            {
                m.put(e);
            }
        }
        m
    }

    /// `writeEntityToNBT`'s `ActiveEffects` (written only when not empty).
    pub fn write_nbt(&self) -> NbtList {
        let mut list = NbtList::new();
        for e in self.ordered() {
            let mut c = mc_nbt::NbtCompound::new();
            e.write_nbt(&mut c);
            let _ = list.push_compound(c);
        }
        list
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_item::potion::{FIRE_RESISTANCE, NIGHT_VISION, SPEED, WEAKNESS};

    #[test]
    fn effects_iterate_in_hash_map_order() {
        let mut m = ActiveEffects::new();
        for id in [WEAKNESS, FIRE_RESISTANCE, SPEED, NIGHT_VISION] {
            m.put(PotionEffect::new(id, 100, 0));
        }
        // Buckets id & 15: night vision (16) in 0, speed (1) in 1, weakness
        // (18) in 2, fire resistance (12) in 12.
        assert_eq!(
            m.ids(),
            vec![NIGHT_VISION, SPEED, WEAKNESS, FIRE_RESISTANCE]
        );
        // Replacing keeps the place; removing and adding again goes last
        // in the bucket.
        m.put(PotionEffect::new(SPEED, 50, 1));
        assert_eq!(m.get(SPEED).unwrap().amplifier, 1);
        assert_eq!(m.remove(FIRE_RESISTANCE).unwrap().id, FIRE_RESISTANCE);
        assert!(!m.is_active(FIRE_RESISTANCE));
        let back = ActiveEffects::read_nbt(&m.write_nbt());
        assert_eq!(back.ordered(), m.ordered());
    }
}
