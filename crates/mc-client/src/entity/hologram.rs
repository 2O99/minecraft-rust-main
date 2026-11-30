//! Holograms: the armor stands 1.8 servers hang floating text on.
//!
//! 1.7.10 has no armor stand. A 1.8 server's are spawned as mob 30 by the
//! protocol 47 translator, with the stand's flags at metadata index 20, and
//! kept here only as what they show: a name tag at the stand's position.

use mc_protocol::play::{MetaValue, WatchedObject};

/// `EntityArmorStand` flag bits (1.8 index 10).
const SMALL: u8 = 0x01;
const MARKER: u8 = 0x10;

/// The mob type the translator gives armor stands.
pub const KIND: u8 = 30;

#[derive(Debug, Clone, PartialEq)]
pub struct Hologram {
    pub entity_id: i32,
    /// The position ×32, as the server tracks it.
    pub server_pos: [i32; 3],
    /// The custom name, `§` codes and all.
    pub name: String,
    /// The custom name is shown (`getAlwaysRenderNameTag`).
    pub name_visible: bool,
    pub flags: u8,
}

impl Hologram {
    pub fn new(entity_id: i32, server_pos: [i32; 3], metadata: &[WatchedObject]) -> Self {
        let mut h = Hologram {
            entity_id,
            server_pos,
            name: String::new(),
            name_visible: false,
            flags: 0,
        };
        h.update(metadata);
        h
    }

    pub fn update(&mut self, metadata: &[WatchedObject]) {
        for w in metadata {
            match (w.index, &w.value) {
                (10, MetaValue::String(s)) => self.name = s.clone(),
                (11, MetaValue::Byte(b)) => self.name_visible = *b != 0,
                (20, MetaValue::Byte(b)) => self.flags = *b as u8,
                _ => {}
            }
        }
    }

    pub fn pos(&self) -> [f64; 3] {
        self.server_pos.map(|v| v as f64 / 32.0)
    }

    /// The stand's height, which the name sits half a block above: none
    /// for a marker, half for a small stand.
    pub fn height(&self) -> f32 {
        if self.flags & MARKER != 0 {
            0.0
        } else if self.flags & SMALL != 0 {
            0.9875
        } else {
            1.975
        }
    }

    /// Whether there is a name to draw.
    pub fn shows_name(&self) -> bool {
        self.name_visible && !self.name.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_flags_come_from_the_metadata() {
        let meta = |index, value| WatchedObject { index, value };
        let mut h = Hologram::new(
            1,
            [32, 64, 0],
            &[
                meta(10, MetaValue::String("§aHi".into())),
                meta(11, MetaValue::Byte(1)),
            ],
        );
        assert!(h.shows_name());
        assert_eq!(h.height(), 1.975);
        h.update(&[meta(20, MetaValue::Byte(0x10))]);
        assert_eq!(h.height(), 0.0);
        assert_eq!(h.pos(), [1.0, 2.0, 0.0]);
    }
}
