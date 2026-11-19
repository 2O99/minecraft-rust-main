//! Port of `net.minecraft.block.Block`'s registry and static properties,
//! and `net.minecraft.block.material.Material`.
//!
//! [`generated`] is produced by `tools/gen_blocks.py`, which reads
//! `Block.registerBlocks`, follows every block class's constructor chain and
//! method overrides, and records the values the Java objects end up with.
//! Ids are part of the Anvil and wire formats, so this table is the registry,
//! not an approximation of it.
//!
//! Per-instance behaviour that depends on world state (bounds that change
//! with metadata, connected textures, `shouldSideBeRendered` overrides, tick
//! logic) lives with the systems that need it, keyed by [`BlockDef::class`].
//!
//! # Graphics-dependent values
//!
//! `BlockLeaves.isOpaqueCube` returns `!fancyGraphics`. The table records the
//! fancy value (vanilla's default): leaves are not opaque cubes.
//!
//! # CheatBreaker
//!
//! The CheatBreaker build replaces `Block.getRenderBlockPass` with a hook for
//! its X-ray staff module. That module is anti-cheat evasion and is not
//! ported, so the table records vanilla's value (0).

pub mod access;
pub mod drops;
/// Generated tables: every [`Material`] constant and [`BLOCKS`].
pub mod generated;
pub mod liquid;
pub mod place;
pub mod shape;

pub use access::BlockAccess;
pub use generated::BLOCKS;

use crate::section::BlockProperties;

/// `net.minecraft.block.material.Material`.
#[derive(Debug, PartialEq, Eq)]
pub struct Material {
    /// Field name in `Material` (several are still SRG names, e.g. `field_151597_y`
    /// is snow layers and `field_151569_G` is cobweb).
    pub name: &'static str,
    /// `isLiquid`
    pub liquid: bool,
    /// `isSolid`
    pub solid: bool,
    /// `blocksMovement`
    pub blocks_movement: bool,
    /// `getCanBlockGrass`
    pub can_block_grass: bool,
    /// `setTranslucent` was called.
    pub translucent: bool,
    /// `getCanBurn`
    pub burning: bool,
    /// `isReplaceable`
    pub replaceable: bool,
    /// `!isToolNotRequired`
    pub requires_tool: bool,
    /// `isOpaque` — `!translucent && blocksMovement`.
    pub opaque: bool,
    /// `getMaterialMobility`: 0 normal, 1 no push (destroyed), 2 immovable.
    pub mobility: u8,
}

/// One registered block.
#[derive(Debug, PartialEq)]
pub struct BlockDef {
    /// Numeric id used on the wire and in Anvil files.
    pub id: u16,
    /// Registry name, e.g. `"cobblestone"`.
    pub name: &'static str,
    /// The Java class, e.g. `"BlockStairs"` — selects behaviour and rendering.
    pub class: &'static str,
    /// `setBlockTextureName`, falling back to the registry name.
    pub texture: &'static str,
    /// `setBlockName` (the translation key suffix, `tile.<name>.name`).
    pub unlocalized: &'static str,
    pub material: &'static Material,
    /// `blockHardness`; −1 is unbreakable.
    pub hardness: f32,
    /// `blockResistance` (already multiplied by 3, as `setResistance` does).
    pub resistance: f32,
    /// `lightOpacity`, 0–255.
    pub light_opacity: u8,
    /// `lightValue`, 0–15.
    pub light_value: u8,
    /// `isOpaqueCube`
    pub opaque_cube: bool,
    /// `renderAsNormalBlock`
    pub render_as_normal: bool,
    /// `getRenderType`: 0 standard cube, 1 cross, 4 liquid, −1 not rendered
    /// by `RenderBlocks` (air, signs, skulls, moving pistons, end portal).
    pub render_type: i8,
    /// `getRenderBlockPass`: 0 opaque/cutout, 1 translucent.
    pub render_pass: u8,
    /// `getTickRandomly`
    pub ticks_randomly: bool,
    /// `instanceof ITileEntityProvider`
    pub tile_entity: bool,
    /// `getCreativeTabToDisplayOn`: the `CreativeTabs` index, if any.
    pub creative_tab: Option<u8>,
    /// `stepSound`: the sounds for walking on, breaking and placing it.
    pub step_sound: &'static SoundType,
    /// `slipperiness`: 0.6 for everything but ice (0.98).
    pub slipperiness: f32,
}

/// `Block.SoundType`.
#[derive(Debug, PartialEq)]
pub struct SoundType {
    /// `field_150501_a`: the name the sound events derive from.
    pub name: &'static str,
    /// `func_150497_c`: volume.
    pub volume: f32,
    /// `func_150494_d`: pitch.
    pub pitch: f32,
    /// `func_150495_a`: the break sound event (`dig.<name>`).
    pub break_sound: &'static str,
    /// `func_150498_e`: the step sound event (`step.<name>`).
    pub step: &'static str,
    /// `func_150496_b`: the place sound event (the break sound, except for
    /// glass and anvils).
    pub place_sound: &'static str,
}

macro_rules! sound_type {
    ($ident:ident, $name:literal, $volume:literal, $pitch:literal) => {
        sound_type!(
            $ident,
            $name,
            $volume,
            $pitch,
            concat!("dig.", $name),
            concat!("dig.", $name)
        );
    };
    ($ident:ident, $name:literal, $volume:literal, $pitch:literal, $break:expr, $place:expr) => {
        pub static $ident: SoundType = SoundType {
            name: $name,
            volume: $volume,
            pitch: $pitch,
            break_sound: $break,
            step: concat!("step.", $name),
            place_sound: $place,
        };
    };
}

// The `Block.soundType*` constants.
sound_type!(SOUND_TYPE_STONE, "stone", 1.0, 1.0);
sound_type!(SOUND_TYPE_WOOD, "wood", 1.0, 1.0);
sound_type!(SOUND_TYPE_GRAVEL, "gravel", 1.0, 1.0);
sound_type!(SOUND_TYPE_GRASS, "grass", 1.0, 1.0);
sound_type!(SOUND_TYPE_PISTON, "stone", 1.0, 1.0);
sound_type!(SOUND_TYPE_METAL, "stone", 1.0, 1.5);
// Glass breaks with its own sound and is placed with the stone step sound.
sound_type!(
    SOUND_TYPE_GLASS,
    "stone",
    1.0,
    1.0,
    "dig.glass",
    "step.stone"
);
sound_type!(SOUND_TYPE_CLOTH, "cloth", 1.0, 1.0);
// `field_149776_m`
sound_type!(SOUND_TYPE_SAND, "sand", 1.0, 1.0);
sound_type!(SOUND_TYPE_SNOW, "snow", 1.0, 1.0);
sound_type!(
    SOUND_TYPE_LADDER,
    "ladder",
    1.0,
    1.0,
    "dig.wood",
    "dig.wood"
);
sound_type!(
    SOUND_TYPE_ANVIL,
    "anvil",
    0.3,
    1.0,
    "dig.stone",
    "random.anvil_land"
);

impl BlockDef {
    /// `Block.isNormalCube` — opaque material, rendered as a normal block,
    /// and not a power source. Only the first two are table data; redstone
    /// blocks are the one power source that is also a full cube.
    pub fn is_normal_cube(&self) -> bool {
        self.material.opaque && self.render_as_normal && self.name != "redstone_block"
    }

    /// `Block.isBlockNormalCube` — a material that blocks movement, rendered
    /// as a normal block. Unlike [`is_normal_cube`](Self::is_normal_cube)
    /// this takes translucent materials (leaves, ice, glowstone, TNT) and
    /// power sources.
    pub fn is_block_normal_cube(&self) -> bool {
        self.material.blocks_movement && self.render_as_normal
    }
}

/// Number of registered blocks.
pub const BLOCK_COUNT: usize = BLOCKS.len();

/// Highest registered block id.
pub const MAX_BLOCK_ID: u16 = 175;

/// Look up a block by numeric id.
///
/// Ids outside the registry (165–169, 176+, and anything a modded save might
/// contain) return `None`; vanilla's `Block.getBlockById` returns air for
/// those, which [`VanillaBlocks`] reproduces.
pub fn block_by_id(id: u16) -> Option<&'static BlockDef> {
    BLOCKS
        .binary_search_by_key(&id, |b| b.id)
        .ok()
        .map(|i| &BLOCKS[i])
}

/// Look up a block by registry name.
pub fn block_by_name(name: &str) -> Option<&'static BlockDef> {
    BLOCKS.iter().find(|b| b.name == name)
}

/// [`BlockProperties`] backed by the vanilla registry.
///
/// Unknown ids behave as air, matching `Block.getBlockById`.
#[derive(Debug, Default, Clone, Copy)]
pub struct VanillaBlocks;

impl VanillaBlocks {
    #[inline]
    fn def(id: u32) -> Option<&'static BlockDef> {
        if id == 0 || id > MAX_BLOCK_ID as u32 {
            return None;
        }
        block_by_id(id as u16)
    }
}

impl BlockProperties for VanillaBlocks {
    #[inline]
    fn is_air(&self, id: u32) -> bool {
        Self::def(id).is_none()
    }

    #[inline]
    fn ticks_randomly(&self, id: u32) -> bool {
        Self::def(id).map(|b| b.ticks_randomly).unwrap_or(false)
    }

    #[inline]
    fn light_opacity(&self, id: u32) -> u8 {
        Self::def(id).map(|b| b.light_opacity).unwrap_or(0)
    }

    #[inline]
    fn stops_precipitation(&self, id: u32) -> bool {
        Self::def(id)
            .map(|b| b.material.blocks_movement || b.material.liquid)
            .unwrap_or(false)
    }

    #[inline]
    fn has_tile_entity(&self, id: u32) -> bool {
        Self::def(id).map(|b| b.tile_entity).unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_strictly_increasing() {
        // The table is binary-searched, so ordering is a correctness requirement.
        for w in BLOCKS.windows(2) {
            assert!(w[0].id < w[1].id, "{} >= {}", w[0].id, w[1].id);
        }
    }

    #[test]
    fn well_known_ids_match_vanilla() {
        let names = [
            (0, "air"),
            (1, "stone"),
            (2, "grass"),
            (3, "dirt"),
            (7, "bedrock"),
            (12, "sand"),
            (35, "wool"),
            (49, "obsidian"),
            (56, "diamond_ore"),
            (79, "ice"),
            (95, "stained_glass"),
            (175, "double_plant"),
        ];
        for (id, name) in names {
            assert_eq!(block_by_id(id).unwrap().name, name);
        }
    }

    #[test]
    fn lookup_by_id_and_name_agree() {
        for b in BLOCKS {
            assert_eq!(block_by_name(b.name).unwrap().id, b.id);
        }
    }

    #[test]
    fn unregistered_ids_return_none() {
        for id in [165u16, 166, 167, 168, 169, 200, 4095] {
            assert!(block_by_id(id).is_none(), "id {id} should be unregistered");
        }
    }

    #[test]
    fn table_size_matches_register_blocks() {
        assert_eq!(BLOCKS.last().unwrap().id, MAX_BLOCK_ID);
        assert_eq!(BLOCK_COUNT, 171);
    }

    fn b(name: &str) -> &'static BlockDef {
        block_by_name(name).unwrap()
    }

    #[test]
    fn opaque_cubes_match_is_opaque_cube_overrides() {
        for n in [
            "stone",
            "grass",
            "dirt",
            "planks",
            "log",
            "double_stone_slab",
            "glowstone",
            "furnace",
        ] {
            assert!(b(n).opaque_cube, "{n}");
        }
        for n in [
            "air",
            "water",
            "glass",
            "leaves",
            "stone_slab",
            "oak_stairs",
            "torch",
            "tallgrass",
            "chest",
            "fence",
            "glass_pane",
            "ice",
            "snow_layer",
            "carpet",
            "web",
            "wooden_door",
        ] {
            assert!(!b(n).opaque_cube, "{n}");
        }
    }

    #[test]
    fn light_opacity_follows_constructor_order() {
        // Block(Material): opaque ? 255 : 0; then explicit setters.
        assert_eq!(b("stone").light_opacity, 255);
        assert_eq!(b("glass").light_opacity, 0);
        assert_eq!(b("water").light_opacity, 3); // setLightOpacity(3) in registerBlocks
        assert_eq!(b("ice").light_opacity, 3);
        assert_eq!(b("leaves").light_opacity, 1); // BlockLeaves()
        assert_eq!(b("web").light_opacity, 1);
        assert_eq!(b("stone_slab").light_opacity, 255); // BlockSlab()
        assert_eq!(b("oak_stairs").light_opacity, 255); // BlockStairs()
        assert_eq!(b("farmland").light_opacity, 255);
        assert_eq!(b("snow_layer").light_opacity, 0);
        assert_eq!(b("anvil").light_opacity, 0);
    }

    #[test]
    fn light_values_are_truncated_like_java() {
        // (int)(15.0F * level)
        assert_eq!(b("torch").light_value, 14); // 0.9375
        assert_eq!(b("glowstone").light_value, 15);
        assert_eq!(b("lava").light_value, 15);
        assert_eq!(b("brown_mushroom").light_value, 1); // 0.125
        assert_eq!(b("redstone_torch").light_value, 7); // 0.5
        assert_eq!(b("portal").light_value, 11); // 0.75
        assert_eq!(b("lit_furnace").light_value, 13); // 0.875
        assert_eq!(b("stone").light_value, 0);
    }

    #[test]
    fn hardness_and_resistance_follow_setters() {
        // setResistance multiplies by 3; setHardness raises resistance to 5×.
        assert_eq!(b("stone").hardness, 1.5);
        assert_eq!(b("stone").resistance, 30.0);
        assert_eq!(b("dirt").resistance, 2.5);
        assert_eq!(b("bedrock").hardness, -1.0);
        assert_eq!(b("obsidian").resistance, 6000.0);
        // Stairs copy their model block.
        assert_eq!(b("stone_stairs").hardness, b("cobblestone").hardness);
        assert_eq!(b("stone_stairs").resistance, b("cobblestone").resistance);
    }

    #[test]
    fn render_types_and_passes() {
        assert_eq!(b("stone").render_type, 0);
        assert_eq!(b("tallgrass").render_type, 1);
        assert_eq!(b("torch").render_type, 2);
        assert_eq!(b("water").render_type, 4);
        assert_eq!(b("oak_stairs").render_type, 10);
        assert_eq!(b("glass_pane").render_type, 41);
        assert_eq!(b("iron_bars").render_type, 18);
        assert_eq!(b("air").render_type, -1);
        assert_eq!(b("water").render_pass, 1);
        assert_eq!(b("lava").render_pass, 0);
        assert_eq!(b("ice").render_pass, 1);
        assert_eq!(b("stained_glass").render_pass, 1);
        assert_eq!(b("glass").render_pass, 0);
    }

    #[test]
    fn materials_match_material_java() {
        assert!(b("water").material.liquid);
        assert!(!b("water").material.blocks_movement);
        assert!(b("stone").material.opaque);
        assert!(!b("glass").material.opaque, "glass is translucent");
        assert!(!b("leaves").material.opaque);
        assert!(!b("web").material.blocks_movement);
        assert!(b("snow_layer").material.replaceable);
        // MaterialTransparent / MaterialLiquid constructors.
        assert!(b("air").material.replaceable);
        assert!(b("water").material.replaceable);
        assert!(!b("stone").material.replaceable);
        assert_eq!(b("stone").material.name, "rock");
        assert_eq!(b("oak_stairs").material.name, "wood");
    }

    #[test]
    fn step_sounds_and_slipperiness_follow_register_blocks() {
        assert_eq!(b("grass").step_sound.step, "step.grass");
        assert_eq!(b("sand").step_sound.name, "sand");
        assert_eq!(b("leaves").step_sound.name, "grass", "BlockLeaves()");
        assert_eq!(b("log").step_sound.name, "wood", "BlockLog()");
        // Stairs and walls copy their model block's sound.
        assert_eq!(b("oak_stairs").step_sound.name, "wood");
        assert_eq!(b("cobblestone_wall").step_sound, &SOUND_TYPE_PISTON);
        // Glass: `dig.glass` to break, `step.stone` to place.
        assert_eq!(b("glass").step_sound.break_sound, "dig.glass");
        assert_eq!(b("glass").step_sound.place_sound, "step.stone");
        assert_eq!(b("ladder").step_sound.break_sound, "dig.wood");
        assert_eq!(b("ladder").step_sound.step, "step.ladder");
        assert_eq!(b("anvil").step_sound.place_sound, "random.anvil_land");
        assert_eq!(b("iron_block").step_sound.pitch, 1.5);
        assert_eq!(b("ice").slipperiness, 0.98);
        assert_eq!(b("packed_ice").slipperiness, 0.98);
        assert_eq!(b("stone").slipperiness, 0.6);
    }

    #[test]
    fn ticking_and_tile_entities() {
        assert!(b("grass").ticks_randomly);
        assert!(b("lava").ticks_randomly);
        assert!(!b("water").ticks_randomly, "BlockStaticLiquid: lava only");
        assert!(b("lit_redstone_ore").ticks_randomly);
        assert!(!b("redstone_ore").ticks_randomly);
        for n in [
            "chest",
            "furnace",
            "mob_spawner",
            "standing_sign",
            "beacon",
            "hopper",
            "skull",
        ] {
            assert!(b(n).tile_entity, "{n}");
        }
        assert!(!b("stone").tile_entity);
    }

    #[test]
    fn vanilla_blocks_properties() {
        let p = VanillaBlocks;
        assert!(p.is_air(0));
        assert!(p.is_air(166), "unregistered ids are air");
        assert!(p.is_air(4000));
        assert!(!p.is_air(1));
        assert_eq!(p.light_opacity(20), 0);
        assert_eq!(p.light_opacity(9), 3);
        assert!(p.stops_precipitation(9));
        assert!(!p.stops_precipitation(31), "tall grass does not block rain");
        assert!(p.has_tile_entity(54));
    }
}
