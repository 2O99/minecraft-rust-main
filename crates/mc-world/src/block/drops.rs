//! What blocks drop when they are broken.
//!
//! Ported from `net.minecraft.block.Block` (`harvestBlock`,
//! `dropBlockAsItemWithChance`, `dropBlockAsItem_do`, `getItemDropped`,
//! `quantityDropped`, `quantityDroppedWithBonus`, `damageDropped`,
//! `dropXpOnBlockBreak`, `canSilkHarvest`, `createStackedBlock`, `getItem`,
//! `getDamageValue`, `onBlockHarvested`, `breakBlock`,
//! `onBlockDestroyedByPlayer`) with the overrides of every block class, and
//! from `Minecraft.func_147112_ai` (the pick-block key).
//!
//! Items are numeric ids (`Item.getIdFromItem`): this crate sits below the
//! item registry.
//!
//! # Random numbers
//!
//! Everything here is the server side (`!world.isClient`) and rolls on
//! `World.rand`, in exactly the order the Java methods do. That includes
//! `dropBlockAsItem_do`, which draws three `nextFloat` for the position of
//! every `EntityItem` it spawns, in between the rolls that decide the next
//! stack: **the drops returned here have already consumed those floats**, so
//! a caller must not draw them again. [`drop_block_as_item_with_chance`],
//! [`harvest_block_in_world`] and [`break_side_effect_drops`] return the
//! positions next to the stacks; [`drop_block_as_item`] and
//! [`harvest_block`] discard them. (The constructors of `EntityItem` and
//! `EntityXPOrb` use `Math.random()`, not `World.rand`.)
//!
//! Fortune levels are used as they come, with Java's `int` arithmetic. A
//! negative level, which only an edited item carries, makes `Random.nextInt`
//! throw in the rolls of redstone ore, glowstone, melons and tall grass;
//! [`JavaRandom::next_int_bounded`] panics there.
//!
//! # A player breaking a block
//!
//! `ItemInWorldManager.tryHarvestBlock` runs, in this order:
//!
//! 1. `onBlockHarvested`, with the block still in the world:
//!    [`break_side_effect_drops`], then [`break_side_effects`] applied with
//!    `World.setBlockToAir` (neighbours are notified).
//! 2. `World.setBlockToAir` on the block itself (`Chunk.func_150807_a` calls
//!    `breakBlock` in there, which the two functions of step 1 include),
//!    then `onBlockDestroyedByPlayer`.
//! 3. Outside creative mode the held item takes its damage and may break
//!    (`ItemStack.func_150999_a`). Then, if step 2 did remove the block (a
//!    neighbour update of step 1 can get there first, and vanilla then skips
//!    this) and `EntityPlayer.canHarvestBlock` allows it, `harvestBlock`:
//!    [`harvest_block`] and [`harvest_exhaustion`].
//!
//! A [`HarvestContext`] describes the hand at the time of the call: before
//! the item is damaged in step 1, after it in step 3.
//!
//! # Not here
//!
//! This module returns item stacks, experience and `World.setBlock` calls.
//! What the same Java methods do besides is left to the systems that own it:
//!
//! * Entities. `BlockSilverfish.dropBlockAsItemWithChance` drops nothing but
//!   spawns an `EntitySilverfish` at `(x + 0.5, y, z + 0.5)`, and so does
//!   `BlockSilverfish.onBlockDestroyedByPlayer` (a survival player without
//!   silk touch releases two). `BlockTNT.onBlockDestroyedByPlayer` spawns an
//!   `EntityTNTPrimed` when metadata bit 1 is set.
//! * Tile entities. `BlockSkull` drops from `breakBlock` with the skull type
//!   of its tile entity ([`skull_break_drop`]); `BlockFlowerPot.breakBlock`
//!   drops the potted plant (`TileEntityFlowerPot.func_145965_a` and
//!   `func_145966_b`, one item, not in creative mode: `onBlockHarvested`
//!   empties the pot first); both spawn through `dropBlockAsItem_do`
//!   ([`drop_position`]). `BlockJukebox.breakBlock` ejects the record
//!   (`func_149925_e`, three `World.rand` floats for the position);
//!   `BlockChest`, `BlockFurnace`, `BlockDispenser`, `BlockHopper` and
//!   `BlockBrewingStand` scatter their inventories with a `Random` of their
//!   own; `BlockPistonMoving.dropBlockAsItemWithChance` drops the block its
//!   `TileEntityPiston` carries ([`drop_block_as_item`] of that block with
//!   fortune 0) and its `breakBlock` finishes the move;
//!   `BlockContainer.breakBlock` removes the tile entity.
//! * Metadata flags and redstone. `BlockLeaves.breakBlock` and
//!   `BlockLog.breakBlock` set the check-decay bit (8) on the leaves around
//!   them. `BlockSkull.onBlockHarvested` (creative mode) and
//!   `BlockTripWire.onBlockHarvested` (shears) set bit 8 on the block being
//!   broken. `BlockButton`, `BlockLever`, `BlockBasePressurePlate`,
//!   `BlockRailBase`, `BlockRedstoneTorch`, `BlockRedstoneWire`,
//!   `BlockRedstoneDiode` and its subclasses, `BlockTripWire` and
//!   `BlockTripWireHook` notify neighbours and update their circuit
//!   (`BlockTripWireHook.func_150136_a` rewrites the metadata of the other
//!   hook and of the wire, and draws a `World.rand` float for the pitch of
//!   the `random.bowhit` sound when an attached hook comes off).
//! * Statistics (`EntityPlayer.addStat`) and the 2001 break effect.

use super::place::BlockChange;
use super::{BlockAccess, BlockDef, block_by_id};
use mc_core::{JavaRandom, MathHelper};

/// One dropped `ItemStack`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockDrop {
    /// `Item.getIdFromItem`.
    pub item: u16,
    /// `stackSize`.
    pub count: i32,
    /// `itemDamage`.
    pub damage: i32,
}

/// What the harvesting player brings to `Block.harvestBlock`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HarvestContext {
    /// The id of the item in the player's hand. Shears (359) take leaves,
    /// tall grass, double grass, vines and dead bushes whole. (A cobweb has
    /// no such rule in 1.7.10: it gives string, or itself with silk touch.)
    pub held_item: Option<u16>,
    /// `EnchantmentHelper.getSilkTouchModifier`.
    pub silk_touch: bool,
    /// `EnchantmentHelper.getFortuneModifier`.
    pub fortune: i32,
}

/// The outcome of `Block.harvestBlock`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Harvest {
    /// The stacks `dropBlockAsItem_do` spawns as `EntityItem`s (with
    /// `delayBeforeCanPickup = 10`), in order; each is an entity of its own.
    /// Their position rolls are already drawn from the random.
    pub drops: Vec<BlockDrop>,
    /// Experience to spawn as orbs at the centre of the block
    /// (`dropXpOnBlockBreak`, split with `EntityXPOrb.getXPSplit`).
    pub xp: i32,
    /// A block the harvest leaves behind (`BlockIce` → flowing water), set
    /// with `World.setBlock` flags 3.
    pub replacement: Option<(u16, u8)>,
}

/// Item ids (`Item.registerItems`), named like the fields of `init/Items`.
mod items {
    pub(super) const APPLE: u16 = 260;
    pub(super) const COAL: u16 = 263;
    pub(super) const DIAMOND: u16 = 264;
    pub(super) const STRING: u16 = 287;
    pub(super) const WHEAT_SEEDS: u16 = 295;
    pub(super) const WHEAT: u16 = 296;
    pub(super) const FLINT: u16 = 318;
    pub(super) const SIGN: u16 = 323;
    pub(super) const WOODEN_DOOR: u16 = 324;
    pub(super) const IRON_DOOR: u16 = 330;
    pub(super) const REDSTONE: u16 = 331;
    pub(super) const SNOWBALL: u16 = 332;
    pub(super) const CLAY_BALL: u16 = 337;
    pub(super) const REEDS: u16 = 338;
    pub(super) const BOOK: u16 = 340;
    pub(super) const GLOWSTONE_DUST: u16 = 348;
    pub(super) const DYE: u16 = 351;
    pub(super) const CAKE: u16 = 354;
    pub(super) const BED: u16 = 355;
    pub(super) const REPEATER: u16 = 356;
    pub(super) const SHEARS: u16 = 359;
    pub(super) const MELON: u16 = 360;
    pub(super) const PUMPKIN_SEEDS: u16 = 361;
    pub(super) const MELON_SEEDS: u16 = 362;
    pub(super) const NETHER_WART: u16 = 372;
    pub(super) const BREWING_STAND: u16 = 379;
    pub(super) const CAULDRON: u16 = 380;
    pub(super) const EMERALD: u16 = 388;
    pub(super) const FLOWER_POT: u16 = 390;
    pub(super) const CARROT: u16 = 391;
    pub(super) const POTATO: u16 = 392;
    pub(super) const POISONOUS_POTATO: u16 = 394;
    pub(super) const SKULL: u16 = 397;
    pub(super) const COMPARATOR: u16 = 404;
    pub(super) const QUARTZ: u16 = 406;
}

/// Block ids (`Block.registerBlocks`), named like the fields of
/// `init/Blocks`; the `ItemBlock` of a block has the same id.
mod blocks {
    pub(super) const STONE: u16 = 1;
    pub(super) const DIRT: u16 = 3;
    pub(super) const COBBLESTONE: u16 = 4;
    pub(super) const SAPLING: u16 = 6;
    pub(super) const FLOWING_WATER: u16 = 8;
    pub(super) const STICKY_PISTON: u16 = 29;
    pub(super) const TALLGRASS: u16 = 31;
    pub(super) const DEADBUSH: u16 = 32;
    pub(super) const PISTON: u16 = 33;
    pub(super) const BROWN_MUSHROOM: u16 = 39;
    pub(super) const STONE_SLAB: u16 = 44;
    pub(super) const OBSIDIAN: u16 = 49;
    pub(super) const FURNACE: u16 = 61;
    pub(super) const REDSTONE_ORE: u16 = 73;
    pub(super) const REDSTONE_TORCH: u16 = 76;
    pub(super) const STONEBRICK: u16 = 98;
    pub(super) const VINE: u16 = 106;
    pub(super) const REDSTONE_LAMP: u16 = 123;
    pub(super) const WOODEN_SLAB: u16 = 126;
}

/// `Facing.offsetsXForSide`, `offsetsYForSide` and `offsetsZForSide`.
const FACING_OFFSETS: [[i32; 3]; 6] = [
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
    [-1, 0, 0],
    [1, 0, 0],
];

/// `BlockBed.field_149981_a`: from the foot of a bed to its head, by
/// direction (`BlockDirectional.func_149895_l`).
const BED_HEAD_OFFSETS: [[i32; 2]; 4] = [[0, 1], [-1, 0], [0, -1], [1, 0]];

// --- the items of blocks ---------------------------------------------------

/// `Item.getItemFromBlock(block)` as an item id. `Item.registerItems` makes
/// no `ItemBlock` for the blocks that only exist placed, so those have no
/// item (`null`).
fn item_from_block(def: &BlockDef) -> Option<u16> {
    match def.name {
        "air"
        | "brewing_stand"
        | "bed"
        | "nether_wart"
        | "cauldron"
        | "flower_pot"
        | "wheat"
        | "reeds"
        | "cake"
        | "skull"
        | "piston_head"
        | "piston_extension"
        | "lit_redstone_ore"
        | "powered_repeater"
        | "pumpkin_stem"
        | "standing_sign"
        | "powered_comparator"
        | "tripwire"
        | "lit_redstone_lamp"
        | "melon_stem"
        | "unlit_redstone_torch"
        | "unpowered_comparator"
        | "redstone_wire"
        | "wall_sign"
        | "unpowered_repeater"
        | "iron_door"
        | "wooden_door" => None,
        _ => Some(def.id),
    }
}

/// `Item.getHasSubtypes()` of the `ItemBlock` of a block: the subclasses
/// `Item.registerItems` picks that call `setHasSubtypes(true)`.
fn block_item_has_subtypes(def: &BlockDef) -> bool {
    matches!(
        def.name,
        // ItemCloth
        "wool" | "stained_hardened_clay" | "stained_glass" | "stained_glass_pane" | "carpet"
        // ItemMultiTexture (ItemAnvilBlock and ItemDoublePlant extend it)
        | "dirt" | "sand" | "log" | "log2" | "planks" | "monster_egg" | "stonebrick"
        | "sandstone" | "quartz_block" | "sapling" | "yellow_flower" | "red_flower"
        | "cobblestone_wall" | "anvil" | "double_plant"
        // ItemSlab
        | "stone_slab" | "double_stone_slab" | "wooden_slab" | "double_wooden_slab"
        // ItemLeaves
        | "leaves" | "leaves2"
        // ItemColored(block, true)
        | "tallgrass"
        // ItemSnow (an ItemBlockWithMetadata)
        | "snow_layer"
    )
}

/// `BlockSlab.field_150004_a`: a double slab.
fn is_double_slab(def: &BlockDef) -> bool {
    matches!(def.name, "double_stone_slab" | "double_wooden_slab")
}

/// `BlockCrops.func_149866_i` (the seed) and `func_149865_P` (the crop).
fn crop_items(def: &BlockDef) -> (u16, u16) {
    match def.class {
        "BlockCarrot" => (items::CARROT, items::CARROT),
        "BlockPotato" => (items::POTATO, items::POTATO),
        _ => (items::WHEAT_SEEDS, items::WHEAT),
    }
}

/// The seeds of the fruit a `BlockStem` grows (`field_149877_a`).
fn stem_seeds(def: &BlockDef) -> Option<u16> {
    match def.name {
        "pumpkin_stem" => Some(items::PUMPKIN_SEEDS),
        "melon_stem" => Some(items::MELON_SEEDS),
        _ => None,
    }
}

/// The door item of a `BlockDoor`, chosen by its material.
fn door_item(def: &BlockDef) -> u16 {
    if def.material.name == "iron" {
        items::IRON_DOOR
    } else {
        items::WOODEN_DOOR
    }
}

/// The small mushroom of a `BlockHugeMushroom`:
/// `Item.getItemById(Block.getIdFromBlock(Blocks.brown_mushroom) + field_149792_b)`.
fn huge_mushroom_item(def: &BlockDef) -> u16 {
    blocks::BROWN_MUSHROOM + u16::from(def.name == "red_mushroom_block")
}

/// `BlockDoublePlant.func_149890_d(meta)` is 2 (grass) or 3 (fern).
fn is_double_grass(meta: i32) -> bool {
    matches!(meta & 7, 2 | 3)
}

// --- Block.dropBlockAsItem_do, Block.dropXpOnBlockBreak --------------------

/// The world a block drops into: `World.rand`, the `doTileDrops` game rule
/// and what has been spawned so far.
struct Dropper<'a> {
    rand: &'a mut JavaRandom,
    do_tile_drops: bool,
    harvest: Harvest,
    /// `posX`, `posY`, `posZ` of the `EntityItem` of each drop.
    positions: Vec<[f64; 3]>,
}

impl<'a> Dropper<'a> {
    fn new(rand: &'a mut JavaRandom, do_tile_drops: bool) -> Self {
        Self {
            rand,
            do_tile_drops,
            harvest: Harvest::default(),
            positions: Vec::new(),
        }
    }

    /// `Block.dropBlockAsItem_do(world, x, y, z, stack)`: spawns the stack
    /// as an `EntityItem` at a random spot in the block, unless the
    /// `doTileDrops` game rule is off.
    fn spawn(&mut self, at: [i32; 3], item: u16, count: i32, damage: i32) {
        if !self.do_tile_drops {
            return;
        }
        let position = spawn_position(at, self.rand);
        self.harvest.drops.push(BlockDrop {
            item,
            count,
            damage,
        });
        self.positions.push(position);
    }

    /// `Block.dropXpOnBlockBreak(world, x, y, z, amount)`.
    fn xp(&mut self, amount: i32) {
        if amount > 0 {
            self.harvest.xp += amount;
        }
    }

    fn finish(self) -> (Harvest, Vec<[f64; 3]>) {
        (self.harvest, self.positions)
    }
}

/// The `EntityItem` position `Block.dropBlockAsItem_do` rolls: on each axis
/// `nextFloat() * 0.7F + (1.0F - 0.7F) * 0.5D` into the block.
fn spawn_position(at: [i32; 3], rand: &mut JavaRandom) -> [f64; 3] {
    const SPREAD: f32 = 0.7;
    let mut roll = |block: i32| {
        let offset = f64::from(rand.next_float() * SPREAD) + f64::from(1.0 - SPREAD) * 0.5;
        f64::from(block) + offset
    };
    [roll(at[0]), roll(at[1]), roll(at[2])]
}

// --- Block.quantityDropped, getItemDropped, damageDropped ------------------

/// `Block.quantityDropped(rand)`.
fn quantity_dropped(def: &BlockDef, rand: &mut JavaRandom) -> i32 {
    match def.class {
        "BlockBookshelf" => 3,
        "BlockClay" | "BlockSnowBlock" => 4,
        "BlockEnderChest" => 8,
        "BlockCake"
        | "BlockCommandBlock"
        | "BlockDynamicLiquid"
        | "BlockEndPortal"
        | "BlockFire"
        | "BlockGlass"
        | "BlockIce"
        | "BlockMobSpawner"
        | "BlockNetherWart"
        | "BlockPackedIce"
        | "BlockPistonExtension"
        | "BlockPortal"
        | "BlockSilverfish"
        | "BlockSnow"
        | "BlockStainedGlass"
        | "BlockStaticLiquid"
        | "BlockVine" => 0,
        "BlockGlowstone" => 2 + rand.next_int_bounded(3),
        "BlockHugeMushroom" => (rand.next_int_bounded(10) - 7).max(0),
        // BlockLeaves, whose dropBlockAsItemWithChance never asks.
        "BlockNewLeaf" | "BlockOldLeaf" => i32::from(rand.next_int_bounded(20) == 0),
        "BlockMelon" => 3 + rand.next_int_bounded(5),
        "BlockOre" if def.name == "lapis_ore" => 4 + rand.next_int_bounded(5),
        "BlockRedstoneOre" => 4 + rand.next_int_bounded(2),
        // BlockSlab
        "BlockStoneSlab" | "BlockWoodSlab" if is_double_slab(def) => 2,
        _ => 1,
    }
}

/// `Block.quantityDroppedWithBonus(fortune, rand)`.
fn quantity_dropped_with_bonus(def: &BlockDef, fortune: i32, rand: &mut JavaRandom) -> i32 {
    match def.class {
        "BlockGlowstone" => {
            let quantity = quantity_dropped(def, rand);
            let bonus = rand.next_int_bounded(fortune.wrapping_add(1));
            MathHelper::clamp_int(quantity.wrapping_add(bonus), 1, 4)
        }
        "BlockMelon" => {
            let quantity = quantity_dropped(def, rand);
            let bonus = rand.next_int_bounded(fortune.wrapping_add(1));
            quantity.wrapping_add(bonus).min(9)
        }
        "BlockOre" => {
            if fortune > 0 && item_from_block(def) != item_dropped(def, 0, rand, fortune) {
                let bonus = (rand.next_int_bounded(fortune.wrapping_add(2)) - 1).max(0);
                quantity_dropped(def, rand).wrapping_mul(bonus + 1)
            } else {
                quantity_dropped(def, rand)
            }
        }
        "BlockRedstoneOre" => {
            let quantity = quantity_dropped(def, rand);
            let bonus = rand.next_int_bounded(fortune.wrapping_add(1));
            quantity.wrapping_add(bonus)
        }
        "BlockTallGrass" => 1 + rand.next_int_bounded(fortune.wrapping_mul(2).wrapping_add(1)),
        _ => quantity_dropped(def, rand),
    }
}

/// `Block.getItemDropped(meta, rand, fortune)`; `None` is Java's `null`.
fn item_dropped(def: &BlockDef, meta: i32, rand: &mut JavaRandom, fortune: i32) -> Option<u16> {
    match def.class {
        // The head of a bed is Item.getItemById(0).
        "BlockBed" => (meta & 8 == 0).then_some(items::BED),
        "BlockBookshelf" => Some(items::BOOK),
        "BlockBrewingStand" => Some(items::BREWING_STAND),
        "BlockCauldron" => Some(items::CAULDRON),
        "BlockClay" => Some(items::CLAY_BALL),
        // BlockCrops
        "BlockCarrot" | "BlockCrops" | "BlockPotato" => {
            let (seed, crop) = crop_items(def);
            Some(if meta == 7 { crop } else { seed })
        }
        // Only the lower half is the door.
        "BlockDoor" => (meta & 8 == 0).then(|| door_item(def)),
        // The lower half of a flower; double grass and ferns give nothing.
        "BlockDoublePlant" => {
            if meta & 8 != 0 || is_double_grass(meta) {
                None
            } else {
                item_from_block(def)
            }
        }
        "BlockEnderChest" | "BlockObsidian" => Some(blocks::OBSIDIAN),
        // Blocks.dirt.getItemDropped(0, rand, fortune)
        "BlockFarmland" | "BlockGrass" | "BlockMycelium" => Some(blocks::DIRT),
        "BlockFlowerPot" => Some(items::FLOWER_POT),
        "BlockFurnace" => Some(blocks::FURNACE),
        "BlockGlowstone" => Some(items::GLOWSTONE_DUST),
        "BlockGravel" => {
            let fortune = fortune.min(3);
            let bound = 10i32.wrapping_sub(fortune.wrapping_mul(3));
            if rand.next_int_bounded(bound) == 0 {
                Some(items::FLINT)
            } else {
                item_from_block(def)
            }
        }
        "BlockHugeMushroom" => Some(huge_mushroom_item(def)),
        // BlockLeaves
        "BlockNewLeaf" | "BlockOldLeaf" => Some(blocks::SAPLING),
        "BlockMelon" => Some(items::MELON),
        "BlockOre" => match def.name {
            "coal_ore" => Some(items::COAL),
            "diamond_ore" => Some(items::DIAMOND),
            "lapis_ore" => Some(items::DYE),
            "emerald_ore" => Some(items::EMERALD),
            "quartz_ore" => Some(items::QUARTZ),
            _ => item_from_block(def),
        },
        // BlockPane.field_150099_b: only iron bars drop themselves.
        "BlockPane" | "BlockStainedGlassPane" => {
            if def.name == "iron_bars" {
                item_from_block(def)
            } else {
                None
            }
        }
        "BlockRedstoneComparator" => Some(items::COMPARATOR),
        "BlockRedstoneLight" => Some(blocks::REDSTONE_LAMP),
        "BlockRedstoneOre" | "BlockRedstoneWire" => Some(items::REDSTONE),
        "BlockRedstoneRepeater" => Some(items::REPEATER),
        "BlockRedstoneTorch" => Some(blocks::REDSTONE_TORCH),
        "BlockReed" => Some(items::REEDS),
        "BlockSign" => Some(items::SIGN),
        "BlockSkull" => Some(items::SKULL),
        "BlockSnow" | "BlockSnowBlock" => Some(items::SNOWBALL),
        "BlockStone" => Some(blocks::COBBLESTONE),
        "BlockStoneSlab" => Some(blocks::STONE_SLAB),
        "BlockTallGrass" => (rand.next_int_bounded(8) == 0).then_some(items::WHEAT_SEEDS),
        "BlockTripWire" | "BlockWeb" => Some(items::STRING),
        "BlockWoodSlab" => Some(blocks::WOODEN_SLAB),
        "BlockCake"
        | "BlockDeadBush"
        | "BlockDynamicLiquid"
        | "BlockEndPortalFrame"
        | "BlockMobSpawner"
        | "BlockNetherWart"
        | "BlockPistonMoving"
        | "BlockStaticLiquid"
        | "BlockStem"
        | "BlockVine" => None,
        _ => item_from_block(def),
    }
}

/// `Block.damageDropped(meta)`.
fn damage_dropped(def: &BlockDef, meta: i32) -> i32 {
    match def.class {
        "BlockAnvil" => meta >> 2,
        "BlockCarpet"
        | "BlockColored"
        | "BlockFlower"
        | "BlockSand"
        | "BlockSandStone"
        | "BlockSkull"
        | "BlockStainedGlass"
        | "BlockStainedGlassPane"
        | "BlockStoneBrick"
        | "BlockWall"
        | "BlockWood" => meta,
        "BlockDoublePlant" => {
            if meta & 8 != 0 {
                0
            } else {
                meta & 7
            }
        }
        // BlockRotatedPillar and BlockLeaves
        "BlockHay" | "BlockNewLog" | "BlockOldLeaf" | "BlockOldLog" => meta & 3,
        "BlockNewLeaf" => (meta & 3) + 4,
        "BlockOre" if def.name == "lapis_ore" => 4,
        "BlockQuartz" => {
            if meta != 3 && meta != 4 {
                meta
            } else {
                2
            }
        }
        "BlockSapling" => MathHelper::clamp_int(meta & 7, 0, 5),
        // BlockSlab
        "BlockStoneSlab" | "BlockWoodSlab" => meta & 7,
        _ => 0,
    }
}

// --- Block.dropBlockAsItemWithChance ---------------------------------------

/// `Block.dropBlockAsItemWithChance(world, x, y, z, meta, chance, fortune)`
/// with the overrides of the block classes.
fn drop_with_chance(
    def: &BlockDef,
    at: [i32; 3],
    meta: i32,
    chance: f32,
    fortune: i32,
    out: &mut Dropper,
) {
    match def.class {
        // BlockSilverfish spawns an EntitySilverfish instead, BlockSkull
        // drops from breakBlock and BlockPistonMoving drops the block of
        // its tile entity.
        "BlockAir" | "BlockPistonMoving" | "BlockSilverfish" | "BlockSkull" => {}
        // Only the foot of a bed drops.
        "BlockBed" => {
            if meta & 8 == 0 {
                block_drop(def, at, meta, chance, 0, out);
            }
        }
        // One bean, three from a grown pod (func_149987_c).
        "BlockCocoa" => {
            let beans = if (meta & 12) >> 2 >= 2 { 3 } else { 1 };
            for _ in 0..beans {
                out.spawn(at, items::DYE, 1, 3);
            }
        }
        "BlockCarrot" | "BlockCrops" => crops_drop(def, at, meta, chance, fortune, out),
        "BlockJukebox" => block_drop(def, at, meta, chance, 0, out),
        "BlockMobSpawner" => {
            block_drop(def, at, meta, chance, fortune, out);
            let first = out.rand.next_int_bounded(15);
            let second = out.rand.next_int_bounded(15);
            out.xp(15 + first + second);
        }
        "BlockNetherWart" => {
            let mut count = 1i32;
            if meta >= 3 {
                count = 2 + out.rand.next_int_bounded(3);
                if fortune > 0 {
                    let bonus = out.rand.next_int_bounded(fortune.wrapping_add(1));
                    count = count.wrapping_add(bonus);
                }
            }
            for _ in 0..count {
                out.spawn(at, items::NETHER_WART, 1, 0);
            }
        }
        "BlockNewLeaf" | "BlockOldLeaf" => leaves_drop(def, at, meta, fortune, out),
        "BlockOre" => {
            block_drop(def, at, meta, chance, fortune, out);
            if item_dropped(def, meta, out.rand, fortune) != item_from_block(def) {
                // MathHelper.getRandomIntegerInRange
                let (min, max) = match def.name {
                    "coal_ore" => (0, 2),
                    "diamond_ore" | "emerald_ore" => (3, 7),
                    "lapis_ore" | "quartz_ore" => (2, 5),
                    _ => (0, 0),
                };
                let xp = if min >= max {
                    min
                } else {
                    out.rand.next_int_bounded(max - min + 1) + min
                };
                out.xp(xp);
            }
        }
        "BlockPotato" => {
            crops_drop(def, at, meta, chance, fortune, out);
            if meta >= 7 && out.rand.next_int_bounded(50) == 0 {
                out.spawn(at, items::POISONOUS_POTATO, 1, 0);
            }
        }
        "BlockRedstoneOre" => {
            block_drop(def, at, meta, chance, fortune, out);
            if item_dropped(def, meta, out.rand, fortune) != item_from_block(def) {
                let xp = 1 + out.rand.next_int_bounded(5);
                out.xp(xp);
            }
        }
        "BlockStem" => {
            block_drop(def, at, meta, chance, fortune, out);
            for _ in 0..3 {
                if out.rand.next_int_bounded(15) <= meta
                    && let Some(seeds) = stem_seeds(def)
                {
                    out.spawn(at, seeds, 1, 0);
                }
            }
        }
        _ => block_drop(def, at, meta, chance, fortune, out),
    }
}

/// `Block.dropBlockAsItemWithChance` itself: `quantityDroppedWithBonus`
/// stacks of one `getItemDropped`, each surviving with `chance`.
fn block_drop(
    def: &BlockDef,
    at: [i32; 3],
    meta: i32,
    chance: f32,
    fortune: i32,
    out: &mut Dropper,
) {
    let quantity = quantity_dropped_with_bonus(def, fortune, out.rand);
    for _ in 0..quantity {
        if out.rand.next_float() <= chance
            && let Some(item) = item_dropped(def, meta, out.rand, fortune)
        {
            out.spawn(at, item, 1, damage_dropped(def, meta));
        }
    }
}

/// `BlockCrops.dropBlockAsItemWithChance`: the crop (or a seed while it
/// grows), then from a grown plant up to `3 + fortune` seeds.
fn crops_drop(
    def: &BlockDef,
    at: [i32; 3],
    meta: i32,
    chance: f32,
    fortune: i32,
    out: &mut Dropper,
) {
    block_drop(def, at, meta, chance, 0, out);
    if meta >= 7 {
        let (seed, _) = crop_items(def);
        for _ in 0..fortune.wrapping_add(3) {
            if out.rand.next_int_bounded(15) <= meta {
                out.spawn(at, seed, 1, 0);
            }
        }
    }
}

/// `BlockLeaves.dropBlockAsItemWithChance`: a sapling one time in
/// `func_150123_b` (20, jungle 40), then `func_150124_c`, an apple one time
/// in 200 from oak (`BlockOldLeaf`) and dark oak (`BlockNewLeaf`). Fortune
/// shortens both odds.
fn leaves_drop(def: &BlockDef, at: [i32; 3], meta: i32, fortune: i32, out: &mut Dropper) {
    let old = def.class == "BlockOldLeaf";
    let mut chance: i32 = if old && meta & 3 == 3 { 40 } else { 20 };
    if fortune > 0 {
        chance = chance.wrapping_sub(2i32.wrapping_shl(fortune as u32));
        if chance < 10 {
            chance = 10;
        }
    }
    if out.rand.next_int_bounded(chance) == 0
        && let Some(sapling) = item_dropped(def, meta, out.rand, fortune)
    {
        out.spawn(at, sapling, 1, damage_dropped(def, meta));
    }
    let mut chance = 200i32;
    if fortune > 0 {
        chance = chance.wrapping_sub(10i32.wrapping_shl(fortune as u32));
        if chance < 40 {
            chance = 40;
        }
    }
    let apple_tree = if old { 0 } else { 1 };
    if meta & 3 == apple_tree && out.rand.next_int_bounded(chance) == 0 {
        out.spawn(at, items::APPLE, 1, 0);
    }
}

// --- Block.canSilkHarvest, createStackedBlock, harvestBlock ----------------

/// `Block.canSilkHarvest()`: a normal cube that is not a container, unless
/// the class says otherwise.
fn can_silk_harvest(def: &BlockDef) -> bool {
    match def.class {
        "BlockEnderChest"
        | "BlockGlass"
        | "BlockPane"
        | "BlockStainedGlass"
        | "BlockStainedGlassPane"
        | "BlockWeb" => true,
        // renderAsNormalBlock() && !isBlockContainer
        _ => def.render_as_normal && !def.tile_entity,
    }
}

/// `Block.createStackedBlock(meta)` as `(item, count, damage)`. `None` for a
/// block without an item, which among the blocks silk touch harvests is air
/// alone (vanilla would build a stack of a `null` item).
fn create_stacked_block(def: &BlockDef, meta: i32) -> Option<(u16, i32, i32)> {
    // Block.createStackedBlock: the metadata only if the item has subtypes.
    let stacked = |meta: i32| {
        let damage = if block_item_has_subtypes(def) {
            meta
        } else {
            0
        };
        item_from_block(def).map(|item| (item, 1, damage))
    };
    let own = |damage: i32| item_from_block(def).map(|item| (item, 1, damage));
    match def.class {
        "BlockDirt" => stacked(if meta == 1 { 0 } else { meta }),
        // BlockRotatedPillar (func_150162_k) and BlockLeaves
        "BlockHay" | "BlockNewLeaf" | "BlockNewLog" | "BlockOldLeaf" | "BlockOldLog" => {
            own(meta & 3)
        }
        "BlockPane" | "BlockStainedGlassPane" => own(meta),
        "BlockQuartz" => {
            if meta != 3 && meta != 4 {
                stacked(meta)
            } else {
                own(2)
            }
        }
        "BlockRedstoneLight" => Some((blocks::REDSTONE_LAMP, 1, 0)),
        "BlockRedstoneOre" => Some((blocks::REDSTONE_ORE, 1, 0)),
        // The block the silverfish hides in.
        "BlockSilverfish" => Some(match meta {
            1 => (blocks::COBBLESTONE, 1, 0),
            2 => (blocks::STONEBRICK, 1, 0),
            3 => (blocks::STONEBRICK, 1, 1),
            4 => (blocks::STONEBRICK, 1, 2),
            5 => (blocks::STONEBRICK, 1, 3),
            _ => (blocks::STONE, 1, 0),
        }),
        // A stack of two; only the double slab is a normal cube.
        "BlockStoneSlab" => Some((blocks::STONE_SLAB, 2, meta & 7)),
        "BlockWoodSlab" => Some((blocks::WOODEN_SLAB, 2, meta & 7)),
        _ => stacked(meta),
    }
}

/// `BlockDoublePlant.func_149886_b` for double grass and ferns
/// ([`is_double_grass`]): shears take them as a stack of two tall grass
/// (damage 1) or ferns (damage 2).
fn shear_double_plant(at: [i32; 3], meta: i32, out: &mut Dropper) {
    let damage = if meta & 7 == 3 { 2 } else { 1 };
    out.spawn(at, blocks::TALLGRASS, 2, damage);
}

/// Whether `harvestBlock` of this block ends in `Block.harvestBlock` (the
/// silk touch or fortune drops, and the exhaustion) rather than in what a
/// class does on its own: snow layers always, shears on leaves, tall grass,
/// dead bushes, vines and the lower half of double grass.
fn harvests_normally(def: &BlockDef, meta: i32, ctx: &HarvestContext) -> bool {
    let shears = ctx.held_item == Some(items::SHEARS);
    match def.class {
        "BlockSnow" => false,
        "BlockDeadBush" | "BlockNewLeaf" | "BlockOldLeaf" | "BlockTallGrass" | "BlockVine" => {
            !shears
        }
        "BlockDoublePlant" => !(shears && meta & 8 == 0 && is_double_grass(meta)),
        _ => true,
    }
}

/// `Block.harvestBlock(world, player, x, y, z, meta)` with the overrides of
/// the block classes.
fn harvest(
    w: &impl BlockAccess,
    def: &BlockDef,
    at: [i32; 3],
    meta: i32,
    ctx: &HarvestContext,
    hell_world: bool,
    out: &mut Dropper,
) {
    if !harvests_normally(def, meta, ctx) {
        match def.class {
            "BlockDeadBush" => out.spawn(at, blocks::DEADBUSH, 1, meta),
            "BlockDoublePlant" => shear_double_plant(at, meta, out),
            // BlockLeaves
            "BlockNewLeaf" | "BlockOldLeaf" => {
                if let Some(leaves) = item_from_block(def) {
                    out.spawn(at, leaves, 1, meta & 3);
                }
            }
            // One stack with a snowball per layer.
            "BlockSnow" => out.spawn(at, items::SNOWBALL, (meta & 7) + 1, 0),
            "BlockTallGrass" => out.spawn(at, blocks::TALLGRASS, 1, meta),
            "BlockVine" => out.spawn(at, blocks::VINE, 1, 0),
            _ => {}
        }
        return;
    }
    // Block.harvestBlock (BlockIce repeats it)
    if can_silk_harvest(def) && ctx.silk_touch {
        if let Some((item, count, damage)) = create_stacked_block(def, meta) {
            out.spawn(at, item, count, damage);
        }
        return;
    }
    if def.class == "BlockIce" {
        // In the Nether the ice is gone without a trace.
        if hell_world {
            return;
        }
        drop_with_chance(def, at, meta, 1.0, ctx.fortune, out);
        let [x, y, z] = at;
        let below = w.block_def(x, y - 1, z).map(|below| below.material);
        if below.is_some_and(|material| material.blocks_movement || material.liquid) {
            out.harvest.replacement = Some((blocks::FLOWING_WATER, 0));
        }
        return;
    }
    drop_with_chance(def, at, meta, 1.0, ctx.fortune, out);
}

/// `Block.dropBlockAsItemWithChance(world, x, y, z, meta, 1.0, fortune)`:
/// the stacks (and experience) a block drops, without a harvesting player.
/// With fortune 0 this is `Block.dropBlockAsItem(world, x, y, z, meta, 0)`,
/// what every block drops that loses its support, is washed away or is
/// pushed by a piston; no class drops anything else in those cases.
///
/// `rand` is `World.rand`; the position rolls of the stacks are drawn from
/// it and discarded (see [`drop_block_as_item_with_chance`]).
pub fn drop_block_as_item(id: u16, meta: u8, fortune: i32, rand: &mut JavaRandom) -> Harvest {
    drop_block_as_item_with_chance(0, 0, 0, id, meta, 1.0, fortune, true, rand).0
}

/// `Block.dropBlockAsItemWithChance(world, x, y, z, meta, chance, fortune)`
/// in full. Every stack survives with `chance`, though the classes that
/// roll on their own ignore it; an explosion passes `1 / explosionSize` and
/// fortune 0, and skips TNT (`canDropFromExplosion`). `do_tile_drops` is
/// the `doTileDrops` game rule: without it nothing is spawned and no
/// position is rolled, but experience still drops.
///
/// Also returns the `EntityItem` position (`posX`, `posY`, `posZ`) of each
/// stack of [`Harvest::drops`], as `dropBlockAsItem_do` rolls it.
#[allow(clippy::too_many_arguments)]
pub fn drop_block_as_item_with_chance(
    x: i32,
    y: i32,
    z: i32,
    id: u16,
    meta: u8,
    chance: f32,
    fortune: i32,
    do_tile_drops: bool,
    rand: &mut JavaRandom,
) -> (Harvest, Vec<[f64; 3]>) {
    let mut out = Dropper::new(rand, do_tile_drops);
    if let Some(def) = block_by_id(id) {
        drop_with_chance(def, [x, y, z], i32::from(meta), chance, fortune, &mut out);
    }
    out.finish()
}

/// `Block.harvestBlock(world, player, x, y, z, meta)`, called after the
/// block was removed from the world (`w` no longer contains it) and only
/// when `EntityPlayer.canHarvestBlock` allows it: the silk touch stack
/// (`canSilkHarvest`, `createStackedBlock`) or the fortune drops, and what
/// shears take whole.
///
/// `rand` is `World.rand`; the position rolls of the stacks are drawn from
/// it and discarded. This is [`harvest_block_in_world`] outside the Nether
/// with the `doTileDrops` game rule on.
#[allow(clippy::too_many_arguments)]
pub fn harvest_block(
    w: &impl BlockAccess,
    x: i32,
    y: i32,
    z: i32,
    id: u16,
    meta: u8,
    ctx: &HarvestContext,
    rand: &mut JavaRandom,
) -> Harvest {
    harvest_block_in_world(w, x, y, z, id, meta, ctx, false, true, rand).0
}

/// [`harvest_block`] with the state of the world its signature leaves out:
/// `hell_world` is `world.provider.isHellWorld` (ice leaves no water in the
/// Nether) and `do_tile_drops` the `doTileDrops` game rule.
///
/// Also returns the `EntityItem` position (`posX`, `posY`, `posZ`) of each
/// stack of [`Harvest::drops`], as `dropBlockAsItem_do` rolls it.
#[allow(clippy::too_many_arguments)]
pub fn harvest_block_in_world(
    w: &impl BlockAccess,
    x: i32,
    y: i32,
    z: i32,
    id: u16,
    meta: u8,
    ctx: &HarvestContext,
    hell_world: bool,
    do_tile_drops: bool,
    rand: &mut JavaRandom,
) -> (Harvest, Vec<[f64; 3]>) {
    let mut out = Dropper::new(rand, do_tile_drops);
    if let Some(def) = block_by_id(id) {
        let meta = i32::from(meta);
        harvest(w, def, [x, y, z], meta, ctx, hell_world, &mut out);
    }
    out.finish()
}

/// The `EntityPlayer.addExhaustion` of `Block.harvestBlock`: 0.025, except
/// where a class harvests without it (a snow layer, and what shears take
/// whole).
pub fn harvest_exhaustion(id: u16, meta: u8, ctx: &HarvestContext) -> f32 {
    match block_by_id(id) {
        Some(def) if harvests_normally(def, i32::from(meta), ctx) => 0.025,
        _ => 0.0,
    }
}

/// The `EntityItem` position `Block.dropBlockAsItem_do(world, x, y, z, stack)`
/// rolls on `World.rand` (three `nextFloat`), for the stacks a caller spawns
/// that way itself: a skull ([`skull_break_drop`]), the plant of a flower
/// pot. Like the spawn, it is skipped when the `doTileDrops` game rule is
/// off.
pub fn drop_position(x: i32, y: i32, z: i32, rand: &mut JavaRandom) -> [f64; 3] {
    spawn_position([x, y, z], rand)
}

// --- Block.getItem, Block.getDamageValue -----------------------------------

/// `Block.getItem(world, x, y, z)`; `None` is Java's `null`.
fn pick_item(def: &BlockDef, meta: i32) -> Option<u16> {
    match def.class {
        "BlockBed" => Some(items::BED),
        "BlockBrewingStand" => Some(items::BREWING_STAND),
        "BlockCake" => Some(items::CAKE),
        "BlockCauldron" => Some(items::CAULDRON),
        "BlockCocoa" => Some(items::DYE),
        // BlockCrops: the seed
        "BlockCarrot" | "BlockCrops" | "BlockPotato" => Some(crop_items(def).0),
        "BlockDoor" => Some(door_item(def)),
        // Item.getItemById(0)
        "BlockDragonEgg" | "BlockEndPortal" | "BlockMobSpawner" | "BlockPistonMoving"
        | "BlockPortal" => None,
        "BlockFarmland" => Some(blocks::DIRT),
        // An empty pot; the plant is in the tile entity.
        "BlockFlowerPot" => Some(items::FLOWER_POT),
        "BlockFurnace" => Some(blocks::FURNACE),
        "BlockHugeMushroom" => Some(huge_mushroom_item(def)),
        "BlockNetherWart" => Some(items::NETHER_WART),
        "BlockPistonExtension" => Some(if meta & 8 != 0 {
            blocks::STICKY_PISTON
        } else {
            blocks::PISTON
        }),
        "BlockRedstoneComparator" => Some(items::COMPARATOR),
        "BlockRedstoneLight" => Some(blocks::REDSTONE_LAMP),
        "BlockRedstoneRepeater" => Some(items::REPEATER),
        "BlockRedstoneTorch" => Some(blocks::REDSTONE_TORCH),
        "BlockRedstoneWire" => Some(items::REDSTONE),
        "BlockReed" => Some(items::REEDS),
        "BlockSign" => Some(items::SIGN),
        "BlockSkull" => Some(items::SKULL),
        "BlockStem" => stem_seeds(def),
        // BlockSlab: the single slab
        "BlockStoneSlab" => Some(blocks::STONE_SLAB),
        "BlockWoodSlab" => Some(blocks::WOODEN_SLAB),
        "BlockTripWire" => Some(items::STRING),
        _ => item_from_block(def),
    }
}

/// `def.getDamageValue(world, x, y, z)`; `def` need not be the block at the
/// position (see [`pick_block`]).
fn damage_value(w: &impl BlockAccess, x: i32, y: i32, z: i32, def: &BlockDef) -> i32 {
    let meta = i32::from(w.block_meta(x, y, z));
    match def.class {
        "BlockCocoa" => 3,
        "BlockDirt" => {
            if meta == 1 {
                0
            } else {
                meta
            }
        }
        // The kind of plant is in the lower half.
        "BlockDoublePlant" => {
            if meta & 8 != 0 {
                i32::from(w.block_meta(x, y - 1, z)) & 7
            } else {
                meta & 7
            }
        }
        // The data of the plant, which is in the tile entity.
        "BlockFlowerPot" => 0,
        "BlockNewLeaf" => meta & 3,
        "BlockSilverfish" | "BlockTallGrass" => meta,
        // BlockSlab
        "BlockStoneSlab" | "BlockWoodSlab" => damage_dropped(def, meta) & 7,
        // A BlockSkull without its tile entity ends up here as well.
        _ => damage_dropped(def, meta),
    }
}

/// `Block.getItem` and `Block.getDamageValue` as the pick-block key uses
/// them (`Minecraft.func_147112_ai`): the item id and damage for the block
/// at a position, `None` when it has no item. When the item is the
/// `ItemBlock` of another block, vanilla asks that block for the damage
/// (farmland picks dirt with the farmland's metadata as damage); and lapis
/// ore picks itself with damage 4, its `damageDropped`.
///
/// Tile entities are not visible here: a skull gives its metadata instead
/// of `TileEntitySkull.func_145904_a` (the skull type) and a flower pot the
/// empty pot instead of `TileEntityFlowerPot.func_145965_a` and
/// `func_145966_b` (the plant), which is what vanilla does when the tile
/// entity is missing. A caller that has them substitutes those values.
pub fn pick_block(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> Option<(u16, i32)> {
    let def = w.block_def(x, y, z)?;
    let item = pick_item(def, i32::from(w.block_meta(x, y, z)))?;
    // `item instanceof ItemBlock && !block.isFlowerPot()`: block items are
    // the items with block ids.
    let source = match block_by_id(item) {
        Some(block) if def.class != "BlockFlowerPot" => block,
        _ => def,
    };
    Some((item, damage_value(w, x, y, z, source)))
}

// --- Block.onBlockHarvested, breakBlock, onBlockDestroyedByPlayer ----------

/// What `Block.onBlockHarvested` or `Block.breakBlock` of a broken block
/// does to another block.
enum Hook {
    /// `World.setBlock(x, y, z, Blocks.air, 0, flags)`.
    SetAir([i32; 3], u8),
    /// `Block.dropBlockAsItem(world, x, y, z, meta, 0)` of the block there.
    Drop(&'static BlockDef, [i32; 3], i32),
    /// `BlockDoublePlant.func_149886_b`: the stack shears take of the double
    /// grass with this metadata, spawned in the block at the position.
    Shear([i32; 3], i32),
}

/// `Block.onBlockHarvested` followed by the `Block.breakBlock` that
/// `World.setBlockToAir` runs, for a block a player breaks, as far as they
/// reach other blocks. (`Block.onBlockDestroyedByPlayer` sets no block in
/// any class, and `BlockStairs` hands it and `breakBlock` on to the block
/// the stairs are made of, which does nothing.)
fn break_hooks(
    w: &impl BlockAccess,
    at: [i32; 3],
    def: &BlockDef,
    meta: i32,
    shears: bool,
    creative: bool,
) -> Vec<Hook> {
    let [x, y, z] = at;
    let mut hooks = Vec::new();
    match def.class {
        // BlockBed.onBlockHarvested: in creative mode the head takes the
        // foot along before the foot can drop the bed.
        "BlockBed" => {
            if creative && meta & 8 != 0 {
                let [dx, dz] = BED_HEAD_OFFSETS[(meta & 3) as usize];
                if w.block_id(x - dx, y, z - dz) == def.id {
                    hooks.push(Hook::SetAir([x - dx, y, z - dz], 3));
                }
            }
        }
        // BlockDoor.onBlockHarvested: likewise the upper half the lower.
        "BlockDoor" => {
            if creative && meta & 8 != 0 && w.block_id(x, y - 1, z) == def.id {
                hooks.push(Hook::SetAir([x, y - 1, z], 3));
            }
        }
        // BlockDoublePlant.onBlockHarvested
        "BlockDoublePlant" => {
            if meta & 8 != 0 {
                if let Some(lower_def) = w.block_def(x, y - 1, z).filter(|b| b.id == def.id) {
                    let lower = i32::from(w.block_meta(x, y - 1, z));
                    if !creative {
                        if !is_double_grass(lower) {
                            // World.func_147480_a(x, y - 1, z, true)
                            hooks.push(Hook::Drop(lower_def, [x, y - 1, z], lower));
                        } else if shears {
                            hooks.push(Hook::Shear(at, lower));
                        }
                    }
                    hooks.push(Hook::SetAir([x, y - 1, z], 3));
                }
            } else if creative && w.block_id(x, y + 1, z) == def.id {
                // Without a block update, or the lower half would drop.
                hooks.push(Hook::SetAir([x, y + 1, z], 2));
            }
        }
        // BlockPistonExtension.onBlockHarvested removes the base in
        // creative mode; otherwise its breakBlock drops an extended base.
        "BlockPistonExtension" => {
            let [dx, dy, dz] = FACING_OFFSETS[MathHelper::clamp_int(meta & 7, 0, 5) as usize];
            let base_at = [x - dx, y - dy, z - dz];
            let base = w
                .block_def(base_at[0], base_at[1], base_at[2])
                .filter(|base| matches!(base.id, blocks::PISTON | blocks::STICKY_PISTON));
            if let Some(base) = base {
                let base_meta = i32::from(w.block_meta(base_at[0], base_at[1], base_at[2]));
                if creative {
                    hooks.push(Hook::SetAir(base_at, 3));
                } else if base_meta & 8 != 0 {
                    hooks.push(Hook::Drop(base, base_at, base_meta));
                    hooks.push(Hook::SetAir(base_at, 3));
                }
            }
        }
        _ => {}
    }
    hooks
}

/// The `World.setBlock` calls `Block.onBlockHarvested` and `Block.breakBlock`
/// make on *other* blocks when a player breaks the block `id`/`meta` at
/// `(x, y, z)` (`w` still contains it), each with its flags (1 notifies the
/// neighbours, 2 sends the change). All of them set air: the foot of a bed
/// and the lower half of a door (creative mode, so that they cannot drop),
/// the other half of a double plant, the base of a piston head.
///
/// Vanilla makes the ones of `onBlockHarvested` before it removes the block
/// and the one of `breakBlock` (the piston base) while it does, between
/// replacing the head and notifying its neighbours.
pub fn break_side_effects_with_flags(
    w: &impl BlockAccess,
    x: i32,
    y: i32,
    z: i32,
    id: u16,
    meta: u8,
    creative: bool,
) -> Vec<(BlockChange, u8)> {
    let Some(def) = block_by_id(id) else {
        return Vec::new();
    };
    break_hooks(w, [x, y, z], def, i32::from(meta), false, creative)
        .into_iter()
        .filter_map(|hook| match hook {
            Hook::SetAir([x, y, z], flags) => {
                let change = BlockChange {
                    x,
                    y,
                    z,
                    id: 0,
                    meta: 0,
                };
                Some((change, flags))
            }
            Hook::Drop(..) | Hook::Shear(..) => None,
        })
        .collect()
}

/// [`break_side_effects_with_flags`] reduced to the changes vanilla makes
/// with `World.setBlockToAir` (flags 3: neighbours are notified), which is
/// how a caller applies them, in order, before it sets the broken block
/// itself to air.
///
/// A piston head whose base goes first is then removed by its own
/// `onNeighborBlockChange` before the caller gets to it. It drops nothing
/// either way; but vanilla, which removes the base from within the removal
/// of the head, goes on to call `harvestBlock` for the head, for its
/// exhaustion.
///
/// One change is left out: in creative mode the lower half of a double
/// plant removes its upper half with flags 2. Applied with a block update it
/// would make the lower half drop its flower; left alone, the upper half's
/// own `onNeighborBlockChange` removes it the same way once the lower half
/// is gone.
///
/// `BlockPistonExtension.breakBlock` also runs when something other than a
/// player removes a piston head: that is this function, and
/// [`break_side_effect_drops`], with `creative` false. The other classes act
/// in `onBlockHarvested`, for players only.
pub fn break_side_effects(
    w: &impl BlockAccess,
    x: i32,
    y: i32,
    z: i32,
    id: u16,
    meta: u8,
    creative: bool,
) -> Vec<BlockChange> {
    break_side_effects_with_flags(w, x, y, z, id, meta, creative)
        .into_iter()
        .filter(|(_, flags)| flags & 1 != 0)
        .map(|(change, _)| change)
        .collect()
}

/// The stacks `Block.onBlockHarvested` and `Block.breakBlock` drop when a
/// player breaks the block `id`/`meta` at `(x, y, z)` (`w` still contains
/// it and none of [`break_side_effects`] is applied yet): the lower half of
/// a double plant whose upper half was broken (`World.func_147480_a`, or
/// what shears take of double grass) and the extended base of a broken
/// piston head (`BlockPistonExtension.breakBlock`). In creative mode there
/// are none.
///
/// `ctx` is the hand before the held item takes damage, `rand` is
/// `World.rand` and `do_tile_drops` the `doTileDrops` game rule. Also
/// returns the `EntityItem` position (`posX`, `posY`, `posZ`) of each stack
/// of [`Harvest::drops`]: the flower and the piston spawn in their own
/// block, the sheared grass in the broken one.
#[allow(clippy::too_many_arguments)]
pub fn break_side_effect_drops(
    w: &impl BlockAccess,
    x: i32,
    y: i32,
    z: i32,
    id: u16,
    meta: u8,
    ctx: &HarvestContext,
    creative: bool,
    do_tile_drops: bool,
    rand: &mut JavaRandom,
) -> (Harvest, Vec<[f64; 3]>) {
    let mut out = Dropper::new(rand, do_tile_drops);
    if let Some(def) = block_by_id(id) {
        let shears = ctx.held_item == Some(items::SHEARS);
        for hook in break_hooks(w, [x, y, z], def, i32::from(meta), shears, creative) {
            match hook {
                Hook::Drop(block, at, meta) => drop_with_chance(block, at, meta, 1.0, 0, &mut out),
                Hook::Shear(at, meta) => shear_double_plant(at, meta, &mut out),
                Hook::SetAir(..) => {}
            }
        }
    }
    out.finish()
}

/// `BlockSkull.breakBlock`: the skull a skull block drops whenever it is
/// removed from the world, unless metadata bit 8 is set, which
/// `BlockSkull.onBlockHarvested` does for a player in creative mode.
/// `skull_type` is `TileEntitySkull.func_145904_a`; the head of a player
/// (type 3) also carries the `SkullOwner` of the tile entity.
///
/// The stack is spawned with `dropBlockAsItem_do` ([`drop_position`]);
/// `BlockSkull.dropBlockAsItemWithChance` itself drops nothing.
pub fn skull_break_drop(meta: u8, creative: bool, skull_type: i32) -> Option<BlockDrop> {
    (!creative && meta & 8 == 0).then_some(BlockDrop {
        item: items::SKULL,
        count: 1,
        damage: skull_type,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::access::MapBlocks;
    use crate::block::{BLOCKS, block_by_name};
    use std::collections::BTreeSet;

    const SHEARS: Option<u16> = Some(items::SHEARS);
    /// A diamond pickaxe: any tool that is not a pair of shears.
    const PICKAXE: Option<u16> = Some(278);

    fn id(name: &str) -> u16 {
        block_by_name(name)
            .unwrap_or_else(|| panic!("unknown block `{name}`"))
            .id
    }

    fn hand(held_item: Option<u16>, silk_touch: bool, fortune: i32) -> HarvestContext {
        HarvestContext {
            held_item,
            silk_touch,
            fortune,
        }
    }

    /// `(item, count, damage)` of each stack.
    fn stacks(harvest: &Harvest) -> Vec<(u16, i32, i32)> {
        let stack = |d: &BlockDrop| (d.item, d.count, d.damage);
        harvest.drops.iter().map(stack).collect()
    }

    fn dropped(name: &str, meta: u8, fortune: i32, seed: i64) -> Harvest {
        drop_block_as_item(id(name), meta, fortune, &mut JavaRandom::new(seed))
    }

    /// `harvest_block` over a void.
    fn harvested(name: &str, meta: u8, ctx: &HarvestContext, seed: i64) -> Harvest {
        let w = MapBlocks::new();
        harvest_block(
            &w,
            0,
            64,
            0,
            id(name),
            meta,
            ctx,
            &mut JavaRandom::new(seed),
        )
    }

    fn air(x: i32, y: i32, z: i32) -> BlockChange {
        BlockChange {
            x,
            y,
            z,
            id: 0,
            meta: 0,
        }
    }

    /// `dropBlockAsItem_do`'s position roll, written out.
    fn java_position(at: [i32; 3], java: &mut JavaRandom) -> [f64; 3] {
        at.map(|block| {
            let offset = f64::from(java.next_float() * 0.7f32) + f64::from(1.0f32 - 0.7f32) * 0.5;
            f64::from(block) + offset
        })
    }

    #[test]
    fn block_ids_are_those_of_the_registry() {
        for (constant, name) in [
            (blocks::STONE, "stone"),
            (blocks::DIRT, "dirt"),
            (blocks::COBBLESTONE, "cobblestone"),
            (blocks::SAPLING, "sapling"),
            (blocks::FLOWING_WATER, "flowing_water"),
            (blocks::STICKY_PISTON, "sticky_piston"),
            (blocks::TALLGRASS, "tallgrass"),
            (blocks::DEADBUSH, "deadbush"),
            (blocks::PISTON, "piston"),
            (blocks::BROWN_MUSHROOM, "brown_mushroom"),
            (blocks::BROWN_MUSHROOM + 1, "red_mushroom"),
            (blocks::STONE_SLAB, "stone_slab"),
            (blocks::OBSIDIAN, "obsidian"),
            (blocks::FURNACE, "furnace"),
            (blocks::REDSTONE_ORE, "redstone_ore"),
            (blocks::REDSTONE_TORCH, "redstone_torch"),
            (blocks::STONEBRICK, "stonebrick"),
            (blocks::VINE, "vine"),
            (blocks::REDSTONE_LAMP, "redstone_lamp"),
            (blocks::WOODEN_SLAB, "wooden_slab"),
        ] {
            assert_eq!(constant, id(name), "{name}");
        }
    }

    #[test]
    fn blocks_drop_their_item() {
        for (name, meta, expected) in [
            ("stone", 0, (4, 1, 0)),
            ("cobblestone", 0, (4, 1, 0)),
            ("grass", 0, (3, 1, 0)),
            ("mycelium", 0, (3, 1, 0)),
            ("farmland", 7, (3, 1, 0)),
            ("dirt", 2, (3, 1, 0)), // podzol
            ("obsidian", 0, (49, 1, 0)),
            ("lit_furnace", 3, (61, 1, 0)),
            ("lit_redstone_lamp", 0, (123, 1, 0)),
            ("unlit_redstone_torch", 5, (76, 1, 0)),
            ("redstone_torch", 1, (76, 1, 0)),
            ("torch", 3, (50, 1, 0)),
            ("redstone_wire", 15, (331, 1, 0)),
            ("powered_repeater", 6, (356, 1, 0)),
            ("unpowered_comparator", 2, (404, 1, 0)),
            ("standing_sign", 3, (323, 1, 0)),
            ("wall_sign", 2, (323, 1, 0)),
            ("reeds", 0, (338, 1, 0)),
            ("cauldron", 3, (380, 1, 0)),
            ("brewing_stand", 0, (379, 1, 0)),
            ("flower_pot", 0, (390, 1, 0)),
            ("tripwire", 0, (287, 1, 0)),
            ("web", 0, (287, 1, 0)),
            ("sticky_piston", 9, (29, 1, 0)),
            ("jukebox", 1, (84, 1, 0)),
            ("chest", 3, (54, 1, 0)),
            ("dragon_egg", 0, (122, 1, 0)),
            ("lit_pumpkin", 2, (91, 1, 0)),
            ("stone_stairs", 5, (67, 1, 0)),
            ("rail", 9, (66, 1, 0)),
            ("gold_ore", 0, (14, 1, 0)),
            ("iron_ore", 0, (15, 1, 0)),
            ("iron_bars", 0, (101, 1, 0)),
            // Half of a door, the foot of a bed.
            ("wooden_door", 3, (324, 1, 0)),
            ("iron_door", 0, (330, 1, 0)),
            ("bed", 2, (355, 1, 0)),
            // damageDropped
            ("wool", 14, (35, 1, 14)),
            ("planks", 3, (5, 1, 3)),
            ("log", 13, (17, 1, 1)),
            ("log2", 9, (162, 1, 1)),
            ("sapling", 10, (6, 1, 2)),
            ("sapling", 13, (6, 1, 5)),
            ("sapling", 15, (6, 1, 5)),
            ("sand", 1, (12, 1, 1)),
            ("sandstone", 2, (24, 1, 2)),
            ("stonebrick", 3, (98, 1, 3)),
            ("quartz_block", 1, (155, 1, 1)),
            ("quartz_block", 3, (155, 1, 2)),
            ("quartz_block", 4, (155, 1, 2)),
            ("anvil", 9, (145, 1, 2)),
            ("carpet", 7, (171, 1, 7)),
            ("stained_hardened_clay", 11, (159, 1, 11)),
            ("red_flower", 8, (38, 1, 8)),
            ("cobblestone_wall", 1, (139, 1, 1)),
            ("stone_slab", 13, (44, 1, 5)),
            ("wooden_slab", 10, (126, 1, 2)),
            ("hay_block", 4, (170, 1, 0)),
            ("double_plant", 5, (175, 1, 5)),
            // Crops that are not ripe.
            ("wheat", 3, (295, 1, 0)),
            ("carrots", 3, (391, 1, 0)),
            ("potatoes", 0, (392, 1, 0)),
        ] {
            let harvest = dropped(name, meta, 0, 1);
            assert_eq!(stacks(&harvest), [expected], "{name}:{meta}");
            assert_eq!(harvest.xp, 0, "{name}:{meta}");
        }
    }

    #[test]
    fn some_blocks_drop_several_stacks() {
        for (name, meta, count, stack) in [
            ("bookshelf", 0, 3, (340, 1, 0)),
            ("clay", 0, 4, (337, 1, 0)),
            ("snow", 0, 4, (332, 1, 0)),
            ("ender_chest", 2, 8, (49, 1, 0)),
            ("double_stone_slab", 11, 2, (44, 1, 3)),
            ("double_wooden_slab", 5, 2, (126, 1, 5)),
        ] {
            assert_eq!(
                stacks(&dropped(name, meta, 0, 1)),
                vec![stack; count],
                "{name}"
            );
        }
    }

    #[test]
    fn some_blocks_drop_nothing() {
        for (name, meta) in [
            ("air", 0),
            ("glass", 0),
            ("stained_glass", 4),
            ("glass_pane", 0),
            ("stained_glass_pane", 4),
            ("ice", 0),
            ("packed_ice", 0),
            ("cake", 2),
            ("fire", 0),
            ("portal", 0),
            ("end_portal", 0),
            ("end_portal_frame", 0),
            ("command_block", 0),
            ("monster_egg", 2),
            ("piston_head", 3),
            ("piston_extension", 3),
            ("skull", 1),
            ("snow_layer", 3),
            ("vine", 5),
            ("deadbush", 0),
            ("water", 0),
            ("flowing_lava", 3),
            // The head of a bed, the upper half of a door.
            ("bed", 8),
            ("wooden_door", 8),
            ("iron_door", 9),
            // The upper half of a double plant; double grass and ferns.
            ("double_plant", 8),
            ("double_plant", 2),
            ("double_plant", 3),
        ] {
            for fortune in [0, 3] {
                let harvest = dropped(name, meta, fortune, 9);
                assert_eq!(harvest, Harvest::default(), "{name}:{meta}");
            }
        }
        // How many times `World.rand` was drawn from (at most four).
        let draws = |name: &str| {
            let mut rand = JavaRandom::new(9);
            drop_block_as_item(id(name), 0, 0, &mut rand);
            let mut java = JavaRandom::new(9);
            (0..=4).find(|_| {
                let same = java.state() == rand.state();
                java.next_float();
                same
            })
        };
        // A block without a quantity draws nothing.
        assert_eq!(draws("glass"), Some(0));
        assert_eq!(draws("skull"), Some(0));
        // One without an item still rolls whether its stack survives.
        assert_eq!(draws("deadbush"), Some(1));
        assert_eq!(draws("glass_pane"), Some(1));
        // And a stack rolls its position.
        assert_eq!(draws("stone"), Some(4));
    }

    #[test]
    fn ores_drop_their_mineral_and_experience() {
        for (name, item, xp) in [
            ("coal_ore", 263, 0..=2),
            ("diamond_ore", 264, 3..=7),
            ("emerald_ore", 388, 3..=7),
            ("quartz_ore", 406, 2..=5),
        ] {
            let mut seen = BTreeSet::new();
            for seed in 0..200 {
                let harvest = dropped(name, 0, 0, seed);
                assert_eq!(stacks(&harvest), [(item, 1, 0)], "{name}");
                assert!(xp.contains(&harvest.xp), "{name}: {} xp", harvest.xp);
                seen.insert(harvest.xp);
            }
            assert_eq!(seen.len(), xp.count(), "{name}");
        }
        for name in ["iron_ore", "gold_ore"] {
            for fortune in [0, 3] {
                let harvest = dropped(name, 0, fortune, 7);
                assert_eq!(stacks(&harvest), [(id(name), 1, 0)]);
                assert_eq!(harvest.xp, 0);
            }
        }
    }

    #[test]
    fn lapis_ore_drops_four_to_eight_blue_dye() {
        let mut counts = BTreeSet::new();
        for seed in 0..200 {
            let harvest = dropped("lapis_ore", 0, 0, seed);
            assert!(stacks(&harvest).iter().all(|stack| *stack == (351, 1, 4)));
            assert!((2..=5).contains(&harvest.xp));
            counts.insert(harvest.drops.len());
        }
        assert_eq!(counts, BTreeSet::from([4, 5, 6, 7, 8]));
    }

    #[test]
    fn fortune_multiplies_what_ores_drop() {
        let diamonds = |fortune: i32| -> BTreeSet<usize> {
            (0..400)
                .map(|seed| dropped("diamond_ore", 0, fortune, seed).drops.len())
                .collect()
        };
        assert_eq!(diamonds(0), BTreeSet::from([1]));
        assert_eq!(diamonds(1), BTreeSet::from([1, 2]));
        assert_eq!(diamonds(3), BTreeSet::from([1, 2, 3, 4]));
        let lapis = (0..400).map(|seed| dropped("lapis_ore", 0, 3, seed).drops.len());
        assert_eq!(lapis.max(), Some(32));
    }

    #[test]
    fn redstone_ore_drops_redstone_lit_or_not() {
        for name in ["redstone_ore", "lit_redstone_ore"] {
            for seed in 0..100 {
                let harvest = dropped(name, 0, 0, seed);
                assert!((4..=5).contains(&harvest.drops.len()));
                assert!(stacks(&harvest).iter().all(|stack| *stack == (331, 1, 0)));
                assert!((1..=5).contains(&harvest.xp));
                assert!((4..=8).contains(&dropped(name, 0, 3, seed).drops.len()));
            }
            let silk = harvested(name, 0, &hand(PICKAXE, true, 0), 1);
            assert_eq!(stacks(&silk), [(73, 1, 0)], "{name}");
            assert_eq!(silk.xp, 0);
        }
    }

    #[test]
    fn gravel_turns_to_flint_one_time_in_ten() {
        let gravel = id("gravel");
        let flint_in = |fortune: i32, trials: i32| {
            let mut rand = JavaRandom::new(1234);
            let mut flint = 0;
            for _ in 0..trials {
                let stacks = stacks(&drop_block_as_item(gravel, 0, fortune, &mut rand));
                if stacks == [(318, 1, 0)] {
                    flint += 1;
                } else {
                    assert_eq!(stacks, [(gravel, 1, 0)]);
                }
            }
            flint
        };
        let flint = flint_in(0, 20_000);
        assert!((1_800..=2_200).contains(&flint), "{flint} of 20000");
        // Fortune I: one in 7; II: one in 4; III and more: always.
        let flint = flint_in(1, 21_000);
        assert!((2_700..=3_300).contains(&flint), "{flint} of 21000");
        let flint = flint_in(2, 20_000);
        assert!((4_700..=5_300).contains(&flint), "{flint} of 20000");
        assert_eq!(flint_in(3, 500), 500);
        assert_eq!(flint_in(10, 500), 500);
    }

    #[test]
    fn leaves_drop_saplings_and_apples() {
        const TRIALS: i32 = 40_000;
        // (leaves, metadata, sapling, one sapling in, apples)
        for (name, meta, sapling, one_in, apples) in [
            ("leaves", 0, 0, 20, true),      // oak
            ("leaves", 1, 1, 20, false),     // spruce
            ("leaves", 2 | 8, 2, 20, false), // birch, waiting to decay
            ("leaves", 3, 3, 40, false),     // jungle
            ("leaves2", 0, 4, 20, false),    // acacia
            ("leaves2", 1 | 4, 5, 20, true), // dark oak, placed by a player
        ] {
            let mut rand = JavaRandom::new(99);
            let (mut saplings, mut apple_count) = (0, 0);
            for _ in 0..TRIALS {
                for stack in stacks(&drop_block_as_item(id(name), meta, 0, &mut rand)) {
                    if stack == (260, 1, 0) {
                        apple_count += 1;
                    } else {
                        assert_eq!(stack, (6, 1, sapling), "{name}:{meta}");
                        saplings += 1;
                    }
                }
            }
            let expected = TRIALS / one_in;
            assert!(
                (expected * 85 / 100..=expected * 115 / 100).contains(&saplings),
                "{name}:{meta}: {saplings} saplings"
            );
            if apples {
                assert!((150..=250).contains(&apple_count), "{name}:{meta}");
            } else {
                assert_eq!(apple_count, 0, "{name}:{meta}");
            }
        }
        // Fortune III: a sapling one time in 10.
        let mut rand = JavaRandom::new(99);
        let saplings: usize = (0..TRIALS)
            .map(|_| {
                drop_block_as_item(id("leaves"), 1, 3, &mut rand)
                    .drops
                    .len()
            })
            .sum();
        assert!((3_600..=4_400).contains(&saplings), "{saplings}");
    }

    #[test]
    fn leaves_decide_their_quantity_elsewhere() {
        // BlockLeaves.quantityDropped exists, but its own drop method never
        // calls it.
        let leaves = block_by_name("leaves").unwrap();
        let mut rand = JavaRandom::new(3);
        let total: i32 = (0..2_000)
            .map(|_| quantity_dropped(leaves, &mut rand))
            .sum();
        assert!((70..=130).contains(&total), "{total}");
    }

    #[test]
    fn shears_take_plants_whole() {
        let shears = hand(SHEARS, false, 0);
        let bare = hand(None, false, 0);
        for (name, meta, sheared) in [
            ("leaves", 3 | 8, (18, 1, 3)),
            ("leaves2", 1 | 4, (161, 1, 1)),
            ("tallgrass", 2, (31, 1, 2)),
            ("deadbush", 0, (32, 1, 0)),
            ("vine", 5, (106, 1, 0)),
            ("double_plant", 2, (31, 2, 1)),
            ("double_plant", 3, (31, 2, 2)),
            // A flower is harvested as ever.
            ("double_plant", 4, (175, 1, 4)),
            ("red_flower", 2, (38, 1, 2)),
            // So is a cobweb: string.
            ("web", 0, (287, 1, 0)),
        ] {
            assert_eq!(
                stacks(&harvested(name, meta, &shears, 4)),
                [sheared],
                "{name}:{meta}"
            );
        }
        // The upper half of double grass gives nothing, shears or not.
        assert!(harvested("double_plant", 10, &shears, 4).drops.is_empty());
        for (name, meta) in [("deadbush", 0), ("vine", 5), ("double_plant", 2)] {
            assert!(harvested(name, meta, &bare, 4).drops.is_empty(), "{name}");
        }
    }

    #[test]
    fn tall_grass_hides_seeds() {
        let tallgrass = id("tallgrass");
        let mut rand = JavaRandom::new(5);
        let mut seeds = 0;
        for _ in 0..16_000 {
            let stacks = stacks(&drop_block_as_item(tallgrass, 1, 0, &mut rand));
            assert!(stacks.iter().all(|stack| *stack == (295, 1, 0)));
            assert!(stacks.len() <= 1);
            seeds += stacks.len();
        }
        assert!((1_700..=2_300).contains(&seeds), "{seeds} of 16000");
        // Fortune III rolls up to seven times.
        let most = (0..2_000).map(|seed| dropped("tallgrass", 1, 3, seed).drops.len());
        assert!(matches!(most.max(), Some(3..=7)));
    }

    #[test]
    fn crops_drop_seeds_until_they_are_ripe() {
        for (name, seed_item, crop) in [
            ("wheat", 295, 296),
            ("carrots", 391, 391),
            ("potatoes", 392, 392),
        ] {
            for meta in 0..7 {
                assert_eq!(
                    stacks(&dropped(name, meta, 3, 3)),
                    [(seed_item, 1, 0)],
                    "{name}"
                );
            }
            let mut extra = BTreeSet::new();
            let mut poisonous = 0;
            for seed in 0..2_000 {
                let mut stacks = stacks(&dropped(name, 7, 0, seed));
                assert_eq!(stacks.remove(0), (crop, 1, 0), "{name}");
                if stacks.last() == Some(&(394, 1, 0)) {
                    stacks.pop();
                    poisonous += 1;
                }
                assert!(stacks.iter().all(|stack| *stack == (seed_item, 1, 0)));
                extra.insert(stacks.len());
            }
            assert_eq!(extra, BTreeSet::from([0, 1, 2, 3]), "{name}");
            if name == "potatoes" {
                assert!((20..=60).contains(&poisonous), "{poisonous} of 2000");
            } else {
                assert_eq!(poisonous, 0, "{name}");
            }
            // Fortune adds rolls for seeds.
            let most = (0..200).map(|seed| dropped(name, 7, 3, seed).drops.len());
            assert!(matches!(most.max(), Some(6..=8)), "{name}");
        }
    }

    #[test]
    fn nether_wart_stems_and_cocoa() {
        for seed in 0..200 {
            assert_eq!(stacks(&dropped("nether_wart", 2, 3, seed)), [(372, 1, 0)]);
            let ripe = dropped("nether_wart", 3, 0, seed);
            assert!((2..=4).contains(&ripe.drops.len()));
            assert!(stacks(&ripe).iter().all(|stack| *stack == (372, 1, 0)));
            assert!((2..=7).contains(&dropped("nether_wart", 3, 3, seed).drops.len()));

            for (stem, seeds) in [("pumpkin_stem", 361), ("melon_stem", 362)] {
                let harvest = dropped(stem, 7, 0, seed);
                assert!(harvest.drops.len() <= 3);
                assert!(stacks(&harvest).iter().all(|stack| *stack == (seeds, 1, 0)));
            }
        }
        let seeds = |meta: u8| -> usize {
            (0..3_000)
                .map(|seed| dropped("melon_stem", meta, 0, seed).drops.len())
                .sum()
        };
        // Three rolls of `nextInt(15) <= meta`.
        assert!((500..=700).contains(&seeds(0)));
        assert!((4_600..=5_000).contains(&seeds(7)));

        assert_eq!(stacks(&dropped("cocoa", 0, 0, 1)), [(351, 1, 3)]);
        assert_eq!(stacks(&dropped("cocoa", 4 | 1, 0, 1)), [(351, 1, 3)]);
        assert_eq!(stacks(&dropped("cocoa", 8 | 2, 0, 1)), [(351, 1, 3); 3]);
    }

    #[test]
    fn melons_glowstone_and_huge_mushrooms() {
        let counts = |name: &str, fortune: i32| -> BTreeSet<usize> {
            (0..600)
                .map(|seed| dropped(name, 0, fortune, seed).drops.len())
                .collect()
        };
        assert_eq!(counts("melon_block", 0), BTreeSet::from([3, 4, 5, 6, 7]));
        assert_eq!(counts("melon_block", 3).last(), Some(&9));
        assert_eq!(counts("glowstone", 0), BTreeSet::from([2, 3, 4]));
        assert_eq!(counts("glowstone", 3), BTreeSet::from([2, 3, 4]));
        assert_eq!(counts("brown_mushroom_block", 0), BTreeSet::from([0, 1, 2]));
        for seed in 0..100 {
            let all = |name: &str, stack: (u16, i32, i32)| {
                let harvest = dropped(name, 0, 0, seed);
                assert!(stacks(&harvest).iter().all(|s| *s == stack), "{name}");
            };
            all("melon_block", (360, 1, 0));
            all("glowstone", (348, 1, 0));
            all("brown_mushroom_block", (39, 1, 0));
            all("red_mushroom_block", (40, 1, 0));
        }
    }

    #[test]
    fn a_mob_spawner_drops_experience_only() {
        let mut seen = BTreeSet::new();
        for seed in 0..2_000 {
            let harvest = dropped("mob_spawner", 0, 0, seed);
            assert!(harvest.drops.is_empty());
            seen.insert(harvest.xp);
        }
        assert_eq!(seen.first(), Some(&15));
        assert_eq!(seen.last(), Some(&43));
    }

    #[test]
    fn silk_touch_takes_the_block_itself() {
        // Silk touch goes first, whatever the fortune.
        let silk = hand(PICKAXE, true, 3);
        for (name, meta, expected) in [
            ("stone", 0, (1, 1, 0)),
            ("grass", 0, (2, 1, 0)),
            ("mycelium", 0, (110, 1, 0)),
            ("dirt", 1, (3, 1, 0)),
            ("dirt", 2, (3, 1, 2)), // podzol stays podzol
            ("glass", 0, (20, 1, 0)),
            ("stained_glass", 5, (95, 1, 5)),
            ("glass_pane", 0, (102, 1, 0)),
            ("stained_glass_pane", 9, (160, 1, 9)),
            ("ice", 0, (79, 1, 0)),
            ("packed_ice", 0, (174, 1, 0)),
            ("snow", 0, (80, 1, 0)),
            ("glowstone", 0, (89, 1, 0)),
            ("clay", 0, (82, 1, 0)),
            ("bookshelf", 0, (47, 1, 0)),
            ("melon_block", 0, (103, 1, 0)),
            ("brown_mushroom_block", 10, (99, 1, 0)),
            ("ender_chest", 2, (130, 1, 0)),
            ("web", 0, (30, 1, 0)),
            ("coal_ore", 0, (16, 1, 0)),
            ("diamond_ore", 0, (56, 1, 0)),
            ("lapis_ore", 0, (21, 1, 0)),
            ("log", 9, (17, 1, 1)),
            ("log2", 4, (162, 1, 0)),
            ("leaves", 2 | 8, (18, 1, 2)),
            ("leaves2", 1, (161, 1, 1)),
            ("hay_block", 8, (170, 1, 0)),
            ("wool", 6, (35, 1, 6)),
            ("planks", 2, (5, 1, 2)),
            ("sandstone", 1, (24, 1, 1)),
            ("stonebrick", 2, (98, 1, 2)),
            ("quartz_block", 1, (155, 1, 1)),
            ("quartz_block", 3, (155, 1, 2)),
            // One stack of two slabs.
            ("double_stone_slab", 9, (44, 2, 1)),
            ("double_wooden_slab", 3, (126, 2, 3)),
            ("lit_redstone_lamp", 0, (123, 1, 0)),
            // The block the silverfish is in.
            ("monster_egg", 0, (1, 1, 0)),
            ("monster_egg", 1, (4, 1, 0)),
            ("monster_egg", 2, (98, 1, 0)),
            ("monster_egg", 5, (98, 1, 3)),
        ] {
            let harvest = harvested(name, meta, &silk, 11);
            assert_eq!(stacks(&harvest), [expected], "{name}:{meta}");
            assert_eq!(harvest.xp, 0, "{name}:{meta}");
            assert_eq!(harvest.replacement, None, "{name}:{meta}");
        }
        // Not normal cubes, or containers: silk touch changes nothing.
        for (name, meta, expected) in [
            ("farmland", 0, (3, 1, 0)),
            ("chest", 2, (54, 1, 0)),
            ("lit_furnace", 2, (61, 1, 0)),
            ("stone_slab", 3, (44, 1, 3)),
            ("torch", 1, (50, 1, 0)),
        ] {
            assert_eq!(
                stacks(&harvested(name, meta, &silk, 11)),
                [expected],
                "{name}"
            );
        }
        let spawner = harvested("mob_spawner", 0, &silk, 11);
        assert!(spawner.drops.is_empty() && spawner.xp >= 15);
    }

    #[test]
    fn ice_leaves_water_where_something_holds_it() {
        let ice = id("ice");
        let bare = hand(None, false, 0);
        let silk = hand(PICKAXE, true, 0);
        for (below, water) in [
            (None, false),
            (Some("stone"), true),
            (Some("glass"), true),
            (Some("leaves"), true),
            (Some("water"), true),
            (Some("flowing_lava"), true),
            (Some("torch"), false),
            (Some("tallgrass"), false),
        ] {
            let mut w = MapBlocks::new();
            if let Some(name) = below {
                w.set_named(0, 63, 0, name, 0);
            }
            let mut rand = JavaRandom::new(1);
            let harvest = harvest_block(&w, 0, 64, 0, ice, 0, &bare, &mut rand);
            assert!(harvest.drops.is_empty());
            assert_eq!(harvest.replacement, water.then_some((8, 0)), "{below:?}");
            // Silk touch keeps the ice.
            let harvest = harvest_block(&w, 0, 64, 0, ice, 0, &silk, &mut rand);
            assert_eq!(stacks(&harvest), [(79, 1, 0)]);
            assert_eq!(harvest.replacement, None, "{below:?}");
            // In the Nether it just goes.
            let (harvest, _) =
                harvest_block_in_world(&w, 0, 64, 0, ice, 0, &bare, true, true, &mut rand);
            assert_eq!(harvest, Harvest::default(), "{below:?}");
        }
        let mut w = MapBlocks::new();
        w.set_named(0, 63, 0, "stone", 0);
        let packed = id("packed_ice");
        let harvest = harvest_block(&w, 0, 64, 0, packed, 0, &bare, &mut JavaRandom::new(1));
        assert_eq!(harvest, Harvest::default());
    }

    #[test]
    fn a_snow_layer_gives_a_snowball_per_layer() {
        // Whatever the shovel is enchanted with.
        let shovel = hand(Some(277), true, 3);
        for meta in 0..16u8 {
            let layers = i32::from(meta & 7) + 1;
            let harvest = harvested("snow_layer", meta, &shovel, 2);
            assert_eq!(stacks(&harvest), [(332, layers, 0)], "{meta}");
            // Without a player (no support, melting) there is nothing.
            assert_eq!(dropped("snow_layer", meta, 0, 2), Harvest::default());
        }
    }

    #[test]
    fn harvest_exhaustion_is_that_of_block_harvest_block() {
        let shears = hand(SHEARS, false, 0);
        let bare = hand(None, false, 0);
        for (name, meta, ctx, exhaustion) in [
            ("stone", 0, &bare, 0.025),
            ("ice", 0, &bare, 0.025),
            ("snow_layer", 2, &bare, 0.0),
            ("leaves", 0, &bare, 0.025),
            ("leaves", 0, &shears, 0.0),
            ("leaves2", 1, &shears, 0.0),
            ("tallgrass", 1, &shears, 0.0),
            ("deadbush", 0, &shears, 0.0),
            ("vine", 1, &shears, 0.0),
            ("web", 0, &shears, 0.025),
            ("double_plant", 2, &shears, 0.0),
            ("double_plant", 2, &bare, 0.025),
            ("double_plant", 10, &shears, 0.025),
            ("double_plant", 1, &shears, 0.025),
        ] {
            assert_eq!(
                harvest_exhaustion(id(name), meta, ctx),
                exhaustion,
                "{name}:{meta}"
            );
        }
        assert_eq!(harvest_exhaustion(200, 0, &bare), 0.0);
    }

    #[test]
    fn rolls_follow_the_java_order() {
        // BlockRedstoneOre with fortune II: quantityDropped, the bonus, then
        // for each stack its chance and its position, then the experience.
        let mut rand = JavaRandom::new(42);
        let ore = id("redstone_ore");
        let (harvest, positions) =
            drop_block_as_item_with_chance(3, 70, -5, ore, 0, 1.0, 2, true, &mut rand);
        let mut java = JavaRandom::new(42);
        let quantity = 4 + java.next_int_bounded(2) + java.next_int_bounded(3);
        let mut expected = Vec::new();
        for _ in 0..quantity {
            java.next_float();
            expected.push(java_position([3, 70, -5], &mut java));
        }
        let xp = 1 + java.next_int_bounded(5);
        assert_eq!(stacks(&harvest), vec![(331, 1, 0); quantity as usize]);
        assert_eq!(positions, expected);
        assert_eq!(harvest.xp, xp);
        assert_eq!(rand.state(), java.state());

        // Ripe wheat with fortune I: the wheat, then four rolls for seeds,
        // each seed spawned before the next roll.
        let mut rand = JavaRandom::new(43);
        let harvest = drop_block_as_item(id("wheat"), 7, 1, &mut rand);
        let mut java = JavaRandom::new(43);
        java.next_float();
        java_position([0, 0, 0], &mut java);
        let mut expected = vec![(296, 1, 0)];
        for _ in 0..4 {
            if java.next_int_bounded(15) <= 7 {
                java_position([0, 0, 0], &mut java);
                expected.push((295, 1, 0));
            }
        }
        assert_eq!(stacks(&harvest), expected);
        assert_eq!(rand.state(), java.state());
    }

    #[test]
    fn fortune_levels_are_java_ints() {
        // `2 << fortune` shifts like Java, by the low five bits of the level:
        // fortune III makes it a sapling in 10, a level of 32 one in 18.
        let saplings = |fortune: i32| -> usize {
            let mut rand = JavaRandom::new(17);
            (0..20_000)
                .map(|_| {
                    let harvest = drop_block_as_item(id("leaves"), 1, fortune, &mut rand);
                    harvest.drops.len()
                })
                .sum()
        };
        assert!((1_800..=2_200).contains(&saplings(3)));
        assert!((1_000..=1_220).contains(&saplings(32)));
        // A level of 100 multiplies an ore by up to 101.
        let most = (0..300).map(|seed| dropped("diamond_ore", 0, 100, seed).drops.len());
        assert!(matches!(most.max(), Some(90..=101)));
        // Negative levels pass where Java would not throw.
        assert_eq!(stacks(&dropped("diamond_ore", 0, -1, 1)), [(264, 1, 0)]);
        assert_eq!(dropped("wheat", 7, -5, 1).drops.len(), 1);
    }

    #[test]
    #[should_panic(expected = "bound must be positive")]
    fn a_negative_fortune_throws_where_java_does() {
        dropped("glowstone", 0, -1, 1);
    }

    #[test]
    fn stacks_spawn_inside_their_block() {
        let mut rand = JavaRandom::new(8);
        for _ in 0..200 {
            let (harvest, positions) = drop_block_as_item_with_chance(
                -3,
                70,
                12,
                id("ender_chest"),
                0,
                1.0,
                0,
                true,
                &mut rand,
            );
            assert_eq!(harvest.drops.len(), 8);
            assert_eq!(positions.len(), 8);
            for [x, y, z] in positions {
                assert!((-2.85..-2.15).contains(&x), "{x}");
                assert!((70.15..70.85).contains(&y), "{y}");
                assert!((12.15..12.85).contains(&z), "{z}");
            }
        }
        let mut rand = JavaRandom::new(8);
        let mut java = JavaRandom::new(8);
        assert_eq!(
            drop_position(1, 2, 3, &mut rand),
            java_position([1, 2, 3], &mut java)
        );
        assert_eq!(rand.state(), java.state());
    }

    #[test]
    fn without_tile_drops_only_experience_is_left() {
        let mut rand = JavaRandom::new(77);
        let ore = id("diamond_ore");
        let (harvest, positions) =
            drop_block_as_item_with_chance(0, 0, 0, ore, 0, 1.0, 0, false, &mut rand);
        // The chance of the stack is rolled, its position is not.
        let mut java = JavaRandom::new(77);
        java.next_float();
        let xp = java.next_int_bounded(5) + 3;
        assert!(harvest.drops.is_empty() && positions.is_empty());
        assert_eq!(harvest.xp, xp);
        assert_eq!(rand.state(), java.state());
    }

    #[test]
    fn the_chance_is_for_stacks_the_block_does_not_roll_itself() {
        let count = |name: &str, meta: u8, chance: f32| -> usize {
            let mut rand = JavaRandom::new(21);
            (0..1_000)
                .map(|_| {
                    let block = id(name);
                    drop_block_as_item_with_chance(0, 0, 0, block, meta, chance, 0, true, &mut rand)
                        .0
                        .drops
                        .len()
                })
                .sum()
        };
        assert_eq!(count("stone", 0, 1.0), 1_000);
        assert!((200..=300).contains(&count("stone", 0, 0.25)));
        assert_eq!(count("stone", 0, 0.0), 0);
        // BlockCocoa and BlockNetherWart ignore it.
        assert_eq!(count("cocoa", 8, 0.0), 3_000);
        assert_eq!(count("nether_wart", 0, 0.0), 1_000);
    }

    #[test]
    fn pick_block_gives_the_item_that_places_the_block() {
        let pick = |name: &str, meta: u8| {
            let mut w = MapBlocks::new();
            w.set_named(0, 64, 0, name, meta);
            pick_block(&w, 0, 64, 0)
        };
        for (name, meta, expected) in [
            ("stone", 0, Some((1, 0))),
            ("wool", 11, Some((35, 11))),
            ("log", 13, Some((17, 1))),
            ("leaves", 9, Some((18, 1))),
            ("leaves2", 9, Some((161, 1))),
            ("sapling", 9, Some((6, 1))),
            ("quartz_block", 4, Some((155, 2))),
            ("anvil", 6, Some((145, 1))),
            ("snow_layer", 5, Some((78, 0))),
            ("dirt", 1, Some((3, 0))),
            ("dirt", 2, Some((3, 2))),
            // Dirt, which is asked about the metadata of the farmland.
            ("farmland", 7, Some((3, 7))),
            // damageDropped, though the ore has no subtypes.
            ("lapis_ore", 0, Some((21, 4))),
            ("wheat", 5, Some((295, 0))),
            ("carrots", 7, Some((391, 0))),
            ("potatoes", 2, Some((392, 0))),
            ("pumpkin_stem", 3, Some((361, 0))),
            ("melon_stem", 3, Some((362, 0))),
            ("nether_wart", 3, Some((372, 0))),
            ("cocoa", 9, Some((351, 3))),
            ("bed", 10, Some((355, 0))),
            ("wooden_door", 9, Some((324, 0))),
            ("iron_door", 1, Some((330, 0))),
            ("cake", 3, Some((354, 0))),
            ("reeds", 4, Some((338, 0))),
            ("standing_sign", 5, Some((323, 0))),
            ("tripwire", 4, Some((287, 0))),
            ("brewing_stand", 0, Some((379, 0))),
            ("cauldron", 2, Some((380, 0))),
            ("redstone_wire", 9, Some((331, 0))),
            ("powered_repeater", 5, Some((356, 0))),
            ("unpowered_comparator", 5, Some((404, 0))),
            ("unlit_redstone_torch", 1, Some((76, 0))),
            ("lit_redstone_lamp", 0, Some((123, 0))),
            ("lit_furnace", 4, Some((61, 0))),
            ("redstone_ore", 0, Some((73, 0))),
            // No item and no getItem of its own.
            ("lit_redstone_ore", 0, None),
            ("double_stone_slab", 11, Some((44, 3))),
            ("double_wooden_slab", 2, Some((126, 2))),
            ("stone_slab", 13, Some((44, 5))),
            ("piston_head", 3, Some((33, 0))),
            ("piston_head", 11, Some((29, 0))),
            ("piston_extension", 0, None),
            ("brown_mushroom_block", 10, Some((39, 0))),
            ("red_mushroom_block", 5, Some((40, 0))),
            ("monster_egg", 3, Some((97, 3))),
            ("tallgrass", 2, Some((31, 2))),
            // Without their tile entities.
            ("skull", 1, Some((397, 1))),
            ("flower_pot", 5, Some((390, 0))),
            ("dragon_egg", 0, None),
            ("mob_spawner", 0, None),
            ("portal", 0, None),
            ("end_portal", 0, None),
        ] {
            assert_eq!(pick(name, meta), expected, "{name}:{meta}");
        }
        assert_eq!(pick_block(&MapBlocks::new(), 0, 64, 0), None);

        // The upper half of a double plant asks the lower one what it is.
        let mut w = MapBlocks::new();
        w.set_named(0, 64, 0, "double_plant", 4);
        w.set_named(0, 65, 0, "double_plant", 8);
        assert_eq!(pick_block(&w, 0, 64, 0), Some((175, 4)));
        assert_eq!(pick_block(&w, 0, 65, 0), Some((175, 4)));
    }

    #[test]
    fn creative_mode_removes_the_other_half_of_beds_and_doors() {
        let bed = id("bed");
        for (direction, [dx, dz]) in BED_HEAD_OFFSETS.into_iter().enumerate() {
            let foot = direction as u8;
            let head = foot | 8;
            let mut w = MapBlocks::new();
            w.set(0, 64, 0, bed, foot).set(dx, 64, dz, bed, head);
            let changes = break_side_effects(&w, dx, 64, dz, bed, head, true);
            assert_eq!(changes, [air(0, 64, 0)], "{direction}");
            // In survival the foot notices by itself, and drops the bed.
            assert!(break_side_effects(&w, dx, 64, dz, bed, head, false).is_empty());
            // The foot takes nothing along.
            assert!(break_side_effects(&w, 0, 64, 0, bed, foot, true).is_empty());
        }

        for door in [id("wooden_door"), id("iron_door")] {
            let mut w = MapBlocks::new();
            w.set(0, 64, 0, door, 1).set(0, 65, 0, door, 8);
            assert_eq!(
                break_side_effects(&w, 0, 65, 0, door, 8, true),
                [air(0, 64, 0)]
            );
            assert!(break_side_effects(&w, 0, 65, 0, door, 8, false).is_empty());
            assert!(break_side_effects(&w, 0, 64, 0, door, 1, true).is_empty());
        }
        // The other kind of door below is not the same block.
        let mut w = MapBlocks::new();
        w.set_named(0, 64, 0, "iron_door", 1);
        w.set_named(0, 65, 0, "wooden_door", 8);
        assert!(break_side_effects(&w, 0, 65, 0, id("wooden_door"), 8, true).is_empty());
    }

    #[test]
    fn the_upper_half_of_a_double_plant_takes_the_lower_one_along() {
        let plant = id("double_plant");
        let bare = hand(None, false, 0);
        let shears = hand(SHEARS, false, 0);
        // (lower half, the hand, what drops, in the block at y)
        for (lower, ctx, expected, y) in [
            (0, &bare, Some((175, 1, 0)), 64),
            (5, &shears, Some((175, 1, 5)), 64),
            (2, &bare, None, 64),
            (2, &shears, Some((31, 2, 1)), 65),
            (3, &shears, Some((31, 2, 2)), 65),
        ] {
            let mut w = MapBlocks::new();
            w.set(0, 64, 0, plant, lower).set(0, 65, 0, plant, 8);
            for creative in [false, true] {
                let changes = break_side_effects(&w, 0, 65, 0, plant, 8, creative);
                assert_eq!(changes, [air(0, 64, 0)], "{lower}");
                let mut rand = JavaRandom::new(6);
                let (harvest, positions) =
                    break_side_effect_drops(&w, 0, 65, 0, plant, 8, ctx, creative, true, &mut rand);
                let expected = expected.filter(|_| !creative);
                assert_eq!(stacks(&harvest), Vec::from_iter(expected), "{lower}");
                for [_, py, _] in positions {
                    assert_eq!(py.floor(), f64::from(y), "{lower}");
                }
            }
            // The lower half takes the upper one along in creative mode
            // only, and without a block update.
            let with_flags = break_side_effects_with_flags(&w, 0, 64, 0, plant, lower, true);
            assert_eq!(with_flags, [(air(0, 65, 0), 2)]);
            assert!(break_side_effects(&w, 0, 64, 0, plant, lower, true).is_empty());
            assert!(break_side_effects_with_flags(&w, 0, 64, 0, plant, lower, false).is_empty());
        }
        // A lone upper half has nothing below it to take.
        let mut w = MapBlocks::new();
        w.set(0, 65, 0, plant, 8);
        assert!(break_side_effects(&w, 0, 65, 0, plant, 8, false).is_empty());
    }

    #[test]
    fn a_piston_head_takes_its_base_along() {
        let head = id("piston_head");
        let bare = hand(None, false, 0);
        for (facing, [dx, dy, dz]) in FACING_OFFSETS.into_iter().enumerate() {
            for (base, sticky) in [(id("piston"), 0), (id("sticky_piston"), 8)] {
                let facing = facing as u8;
                let mut w = MapBlocks::new();
                w.set(0, 64, 0, base, facing | 8);
                w.set(dx, 64 + dy, dz, head, facing | sticky);
                let broken = |w: &MapBlocks, creative: bool| {
                    let changes =
                        break_side_effects(w, dx, 64 + dy, dz, head, facing | sticky, creative);
                    let mut rand = JavaRandom::new(1);
                    let (harvest, positions) = break_side_effect_drops(
                        w,
                        dx,
                        64 + dy,
                        dz,
                        head,
                        facing | sticky,
                        &bare,
                        creative,
                        true,
                        &mut rand,
                    );
                    (changes, stacks(&harvest), positions)
                };
                // BlockPistonExtension.breakBlock drops the extended base.
                let (changes, dropped, positions) = broken(&w, false);
                assert_eq!(changes, [air(0, 64, 0)]);
                assert_eq!(dropped, [(base, 1, 0)]);
                assert_eq!(positions[0].map(f64::floor), [0.0, 64.0, 0.0]);
                // In creative mode onBlockHarvested removes it first.
                let (changes, dropped, _) = broken(&w, true);
                assert_eq!(changes, [air(0, 64, 0)]);
                assert!(dropped.is_empty());
                // A base that is not extended stays, except in creative mode.
                w.set(0, 64, 0, base, facing);
                let (changes, dropped, _) = broken(&w, false);
                assert!(changes.is_empty() && dropped.is_empty());
                assert_eq!(broken(&w, true).0, [air(0, 64, 0)]);
            }
        }
        // The head itself drops nothing.
        assert_eq!(dropped("piston_head", 9, 0, 1), Harvest::default());
    }

    #[test]
    fn most_blocks_have_no_side_effects() {
        let ctx = hand(SHEARS, false, 0);
        for def in BLOCKS {
            if matches!(
                def.class,
                "BlockBed" | "BlockDoor" | "BlockDoublePlant" | "BlockPistonExtension"
            ) {
                continue;
            }
            // Surrounded by its own kind.
            let mut w = MapBlocks::new();
            for (x, y, z) in [
                (0, 0, 0),
                (-1, 0, 0),
                (1, 0, 0),
                (0, -1, 0),
                (0, 1, 0),
                (0, 0, -1),
                (0, 0, 1),
            ] {
                w.set(x, y, z, def.id, 8);
            }
            for meta in 0..16 {
                for creative in [false, true] {
                    let changes =
                        break_side_effects_with_flags(&w, 0, 0, 0, def.id, meta, creative);
                    assert!(changes.is_empty(), "{}", def.name);
                    let mut rand = JavaRandom::new(1);
                    let (harvest, _) = break_side_effect_drops(
                        &w, 0, 0, 0, def.id, meta, &ctx, creative, true, &mut rand,
                    );
                    assert_eq!(harvest, Harvest::default(), "{}", def.name);
                    assert_eq!(rand.state(), JavaRandom::new(1).state(), "{}", def.name);
                }
            }
        }
    }

    #[test]
    fn a_skull_drops_from_break_block() {
        assert_eq!(dropped("skull", 1, 0, 1), Harvest::default());
        let skull = |skull_type| BlockDrop {
            item: 397,
            count: 1,
            damage: skull_type,
        };
        assert_eq!(skull_break_drop(1, false, 0), Some(skull(0)));
        assert_eq!(skull_break_drop(3, false, 4), Some(skull(4)));
        // Creative mode, or the bit it sets.
        assert_eq!(skull_break_drop(1, true, 0), None);
        assert_eq!(skull_break_drop(1 | 8, false, 0), None);
    }

    #[test]
    fn every_drop_is_an_item() {
        let known = [
            260, 263, 264, 287, 295, 296, 318, 323, 324, 330, 331, 332, 337, 338, 340, 348, 351,
            354, 355, 356, 360, 361, 362, 372, 379, 380, 388, 390, 391, 392, 394, 397, 404, 406,
        ];
        let is_item = |item: u16| match block_by_id(item) {
            Some(block) => item_from_block(block).is_some(),
            None => known.contains(&item),
        };
        let w = MapBlocks::new();
        for def in BLOCKS {
            let mut rand = JavaRandom::new(i64::from(def.id));
            for meta in 0..16 {
                for ctx in [
                    hand(None, false, 0),
                    hand(PICKAXE, false, 3),
                    hand(PICKAXE, true, 0),
                    hand(SHEARS, false, 0),
                ] {
                    let harvest = harvest_block(&w, 0, 64, 0, def.id, meta, &ctx, &mut rand);
                    for stack in &harvest.drops {
                        assert!(is_item(stack.item), "{} drops {stack:?}", def.name);
                        assert!(stack.count >= 1 && stack.damage >= 0, "{}", def.name);
                    }
                    assert!((0..=43).contains(&harvest.xp), "{}", def.name);
                }
                let mut placed = MapBlocks::new();
                placed.set(0, 64, 0, def.id, meta);
                if let Some((item, damage)) = pick_block(&placed, 0, 64, 0) {
                    assert!(is_item(item) && damage >= 0, "{} picks {item}", def.name);
                }
            }
        }
        // Ids outside the registry are air.
        let mut rand = JavaRandom::new(1);
        assert_eq!(drop_block_as_item(200, 3, 0, &mut rand), Harvest::default());
        let ctx = hand(PICKAXE, true, 0);
        let harvest = harvest_block(&w, 0, 64, 0, 200, 3, &ctx, &mut rand);
        assert_eq!(harvest, Harvest::default());
        assert!(break_side_effects(&w, 0, 64, 0, 200, 3, true).is_empty());
        assert_eq!(rand.state(), JavaRandom::new(1).state());
    }

    // --- the vanilla classes as an oracle ------------------------------------

    /// One FNV-1a digest per block of [`BLOCKS`], in order, of what the
    /// vanilla 1.7.10 classes do in the cases [`oracle_cases`] walks through.
    ///
    /// They come from a JDK test oracle like the one of the world generator
    /// (`tests/data/gen`): the block classes of the game run against a
    /// `World` whose blocks are a map, whose `spawnEntityInWorld` records
    /// the item entities and experience orbs, and whose `setBlock` records
    /// the change and calls `breakBlock` of the replaced block the way
    /// `Chunk.func_150807_a` does, but notifies no neighbour; the player is
    /// an `EntityPlayer` holding the tool of the case. For every case the
    /// oracle printed the numbers the functions below collect, and the
    /// cases of each block were hashed as [`fnv`] does.
    const ORACLE_DIGESTS: &str = "
        7f868cf2772c18bc f09155616e649a19 30d32990b999b694 97caf241a4e1596c ac9fb6f9a568957b
        2221cb0a461d83a6 6ef421792ed8f1c2 c053992e332c33f0 62515bfa529e925b f9bc9c08e44db14f
        c99f56bb3fa6b498 be5ed760bf07000a 86f490702863dc1b a3ff9e43901b413f a94c71049e31555a
        e1c881fa6403d212 b4ac0c1f65425794 09f3b568b4c47fd3 a33b9169a2a0c1cf 691fefd48a6db8b7
        a2156e4f82a4d9f4 e39176a274dc58c4 e677b5c6e4719cb6 6e55d51a644b2460 a5725e906fba09a6
        0153c4bd1c341c9c ebdf654548d94a72 d1b1293a7669e1c0 b200839c2448a030 5e80a00092b1b5d1
        b7b48943e5364fb0 7d41986b6c7537f3 cdf796079b45e5c1 f4a9d343281adc12 78c7a61c1c23f8f0
        d87d7ef8d4e09bca 6414190e13a32135 9ef3163b3fb6b524 9f375b82e0b02229 61e801ccafebd1f7
        9f0a1d5c58e009d9 0b26c01893ffd440 d8501ec41e14e302 484735e2fce4a1ab c8283f3d62b9422f
        71bf280ff06a5895 e31f53148c10ea8f c5d476eb48141eb1 456a1887332e2219 61765bd9d699f5c7
        47840de90385f1e5 20f879c365196303 c4f4adb9e1c71e50 6d5d19bc0f1a068a 6473074a26edfb46
        da6ec10aa0a6b9aa 721997f23dd594fa fade5a8cdb3c8791 ed02ce1b122b94ac 94b6ef7ecf33e4f4
        2a1d5cc340512dc6 33e0b5873a4ce5b5 c42e5fce2882a476 6c00e8b28ab3b107 49dfed9710425d7b
        7243843a5b8d9ae8 057d9d03b0cafa10 1561524854add73e b5d7e7644cd72e5a 456d8230ac1d2538
        b8ee2dca1ffdacdf 870667b4a686e7b9 fd4a45f1e0d804ba 7c26b15bcc26af01 90270bf75b37a2f1
        59e87c87012bf01c 93f09e78c3dff924 5107fa6f0878d534 ebe505b874791a24 d2f1504958cc0200
        3201b6370e3faf33 9df3d2691b219244 7768b7957e8a568d 8759faf29f461b8d 3c8e8b19fa6e2d74
        4050a06cbff91cd2 dd6a94e4f6afe6c1 caf013d9c675fe0f 4c39be083045cc4c cef92e444c4f81c9
        e3a25d799e8a8070 8abbcafd121cdda2 a444ecff553001a9 1657fbb4af0ef67e b97d635196a6bdbe
        bcf2b0fc7eba544b 60c20f8419580397 c3adf30375afa06e ede405e3788764a0 4d703b4639186d90
        cf527e26d45a2cec 35ecca2a314703ae 07dea7c76a4d2b6b a8a7341592460214 8cf0d9257e3ddf1c
        930cc10ef6d09a5f 0c91857c63728083 235945b868358e13 549e7262c0c27dbd 3fc940c82514e2a9
        09089ff0499b5dd4 de38834f95d6db65 01159ee6330d6adf f5083fda0ae1b074 8905a4735465e188
        f82adf46d2b68cb1 b420a7d6940c5efa 937e0af2a953a9f5 078d29ad735883ec ce27e4bd169b2405
        7d4a7d4a6433b7a2 70ff20167a83f566 26cfa16b20c1a502 ae5fb771aca2477c ac69532f035db6f7
        62d73d1dd36de7af 39e808b0b5af77cc 224319e15d58f0cb 402827847bc731dd 693868d5b4fdf975
        925405bf89ec350c 1e8d230bd9b091bd 0bcf8627280b9624 a077ca4a9d9f6507 05655f35e890137d
        ee3efc9e10a57fd6 5a2a82319a0e3f24 37edee1cb67463a7 527bb2e063fa8471 32653c04f46c6ef6
        d032fc806a3c94e8 ff347dbba48eea4e 247b3bed92905dc5 fe6d1f3594e29f69 2e3a150a0b3ab84b
        1ce1f78cff9dde1a cf45fb09416c975b a6546b7fd3451bb2 247aef5530310ed1 e81519e907234ab7
        369cb8a387346be7 ee469f4e5f11ca7d be397eb3ba4c9c68 312c329b0e3ab7ea bbe6a30b61c80e58
        558cde011be81702 ff6e35be28834266 1fd7304049730654 6f50fdadf9a789fa 355f84df6a091b84
        b570a714178aec1d a09672be231fdd32 403bf6b902eed1b1 71a5981f665afa20 a64d7cd96586b016
        ed7362abc645d08a 255de6e4991dbaa3 fc0a74e06573a331 99b5f3601a1ae7c0 2a933749575d03ca
        0d1765e83f3db466
    ";

    /// Where the oracle breaks its block.
    const AT: [i32; 3] = [10, 64, -7];

    fn fnv(mut hash: u64, values: &[i64]) -> u64 {
        let len = values.len() as i64;
        for value in std::iter::once(&len).chain(values) {
            for byte in value.to_le_bytes() {
                hash ^= u64::from(byte);
                hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        hash
    }

    /// The `World.rand` seed of a case.
    fn oracle_seed(scenario: i64, case: [i64; 5]) -> i64 {
        case.iter().fold(scenario, |seed, value| {
            seed.wrapping_mul(1_000_003).wrapping_add(*value)
        })
    }

    /// The hands of the oracle's player: empty, shears, a diamond pickaxe
    /// with silk touch, with fortune III, shears with silk touch, a pickaxe
    /// with fortune I.
    fn oracle_hand(tool: i64) -> HarvestContext {
        match tool {
            1 => hand(SHEARS, false, 0),
            2 => hand(PICKAXE, true, 0),
            3 => hand(PICKAXE, false, 3),
            4 => hand(SHEARS, true, 0),
            5 => hand(PICKAXE, false, 1),
            _ => hand(None, false, 0),
        }
    }

    /// What surrounds the block whose break hooks run, on all six sides.
    fn oracle_neighbour(configuration: i64, id: u16, meta: u8) -> (u16, u8) {
        match configuration {
            // The other half, as it is, as double grass, as a fern.
            1 => (id, meta ^ 8),
            2 => (id, ((meta ^ 8) & 8) | 2),
            3 => (id, ((meta ^ 8) & 8) | 3),
            // Pistons: extended, sticky and extended, retracted.
            4 => (33, (meta & 7) | 8),
            5 => (29, (meta & 7) | 8),
            6 => (33, meta & 7),
            7 => (id, meta),
            _ => (0, 0),
        }
    }

    /// The spawned stacks with their positions, then the experience.
    fn oracle_drops(values: &mut Vec<i64>, harvest: &Harvest, positions: &[[f64; 3]]) {
        assert_eq!(harvest.drops.len(), positions.len());
        values.push(harvest.drops.len() as i64);
        for (drop, position) in harvest.drops.iter().zip(positions) {
            let stack = [i32::from(drop.item), drop.count, drop.damage];
            values.extend(stack.map(i64::from));
            values.extend(position.iter().map(|axis| axis.to_bits() as i64));
        }
        values.push(harvest.xp.into());
    }

    /// Every case of the oracle for one block, in its order; each is the
    /// list of numbers the oracle printed for it.
    fn oracle_cases(def: &BlockDef, mut case: impl FnMut(&[i64])) {
        let [x, y, z] = AT;
        let id = def.id;

        // Block.dropBlockAsItemWithChance: every stack, a chance of 0.3,
        // and the doTileDrops game rule off.
        for meta in 0..16u8 {
            for fortune in 0..4 {
                for mode in 0..3 {
                    for k in 0..(if mode == 0 { 3 } else { 1 }) {
                        let chance = if mode == 1 { 0.3 } else { 1.0 };
                        let params = [id.into(), meta.into(), fortune.into(), mode, k];
                        let mut rand = JavaRandom::new(oracle_seed(1, params));
                        let (harvest, positions) = drop_block_as_item_with_chance(
                            x,
                            y,
                            z,
                            id,
                            meta,
                            chance,
                            fortune,
                            mode != 2,
                            &mut rand,
                        );
                        let mut values = Vec::new();
                        oracle_drops(&mut values, &harvest, &positions);
                        values.push(rand.state());
                        case(&values);
                    }
                }
            }
        }

        // The same with fortune levels only commands give.
        for meta in 0..16u8 {
            for (index, fortune) in [10, 30, 31, 32, 100].into_iter().enumerate() {
                let params = [id.into(), meta.into(), index as i64, 0, 0];
                let mut rand = JavaRandom::new(oracle_seed(4, params));
                let (harvest, positions) = drop_block_as_item_with_chance(
                    x, y, z, id, meta, 1.0, fortune, true, &mut rand,
                );
                let mut values = Vec::new();
                oracle_drops(&mut values, &harvest, &positions);
                values.push(rand.state());
                case(&values);
            }
        }

        // Block.harvestBlock after the block was removed, over stone; for
        // ice also over air, water and a torch, and over stone in the Nether.
        let below = [1, 0, 9, 50, 1];
        let variants = if def.name == "ice" { below.len() } else { 1 };
        for meta in 0..16u8 {
            for tool in 0..6 {
                for (variant, below) in below.into_iter().enumerate().take(variants) {
                    for k in 0..2 {
                        let ctx = oracle_hand(tool);
                        // Vanilla builds a stack of a null item out of air.
                        if id == 0 && ctx.silk_touch {
                            continue;
                        }
                        let mut w = MapBlocks::new();
                        w.set(x, y - 1, z, below, 0);
                        let params = [id.into(), meta.into(), tool, variant as i64, k];
                        let mut rand = JavaRandom::new(oracle_seed(2, params));
                        let (harvest, positions) = harvest_block_in_world(
                            &w,
                            x,
                            y,
                            z,
                            id,
                            meta,
                            &ctx,
                            variant == 4,
                            true,
                            &mut rand,
                        );
                        let mut values = Vec::new();
                        oracle_drops(&mut values, &harvest, &positions);
                        // The World.setBlock calls that changed a block.
                        match harvest.replacement {
                            Some((block, meta)) => {
                                let set = [1, x, y, z, block.into(), meta.into(), 3];
                                values.extend(set.map(i64::from));
                            }
                            None => values.push(0),
                        }
                        // FoodStats.foodExhaustionLevel
                        values.push(harvest_exhaustion(id, meta, &ctx).to_bits().into());
                        values.push(rand.state());
                        case(&values);
                    }
                }
            }
        }

        // ItemInWorldManager.removeBlock: onBlockHarvested, setBlockToAir
        // (breakBlock) and onBlockDestroyedByPlayer, with neighbour updates
        // off. A skull has its tile entity, a flower pot a plant in every
        // other configuration.
        for meta in 0..16u8 {
            for configuration in 0..8 {
                for creative in [false, true] {
                    for tool in 0..2 {
                        let mut w = MapBlocks::new();
                        w.set(x, y, z, id, meta);
                        let (near, near_meta) = oracle_neighbour(configuration, id, meta);
                        for [dx, dy, dz] in FACING_OFFSETS {
                            w.set(x + dx, y + dy, z + dz, near, near_meta);
                        }
                        let ctx = oracle_hand(tool);
                        let params = [id.into(), meta.into(), configuration, creative.into(), tool];
                        let mut rand = JavaRandom::new(oracle_seed(3, params));
                        let (mut harvest, mut positions) = break_side_effect_drops(
                            &w, x, y, z, id, meta, &ctx, creative, true, &mut rand,
                        );
                        let tile_drop = match def.name {
                            "skull" => {
                                let skull_type = (i64::from(meta) * 7 + configuration) % 5;
                                skull_break_drop(meta, creative, skull_type as i32)
                            }
                            "flower_pot" if configuration & 1 == 1 && !creative => {
                                Some(BlockDrop {
                                    item: 38,
                                    count: 1,
                                    damage: i32::from(meta & 7),
                                })
                            }
                            _ => None,
                        };
                        if let Some(drop) = tile_drop {
                            harvest.drops.push(drop);
                            positions.push(drop_position(x, y, z, &mut rand));
                        }
                        let mut values = Vec::new();
                        oracle_drops(&mut values, &harvest, &positions);
                        let changes =
                            break_side_effects_with_flags(&w, x, y, z, id, meta, creative);
                        values.push(changes.len() as i64);
                        for (change, flags) in changes {
                            let block = [change.id.into(), change.meta.into(), flags.into()];
                            let set = [[change.x, change.y, change.z], block];
                            values.extend(set.concat().into_iter().map(i64::from));
                        }
                        // A tripwire hook that comes off draws a float for
                        // the pitch of its sound.
                        if def.name != "tripwire_hook" {
                            values.push(rand.state());
                        }
                        case(&values);
                    }
                }
            }
        }

        // The block branch of Minecraft.func_147112_ai, with the same block
        // below as an oak, a jungle and a peony kind of whatever it is.
        for meta in 0..16u8 {
            for below in [0, 3, 5] {
                let mut w = MapBlocks::new();
                w.set(x, y, z, id, meta).set(x, y - 1, z, id, below);
                match pick_block(&w, x, y, z) {
                    Some((item, damage)) => case(&[item.into(), damage.into()]),
                    None => case(&[-1, 0]),
                }
            }
        }
    }

    #[test]
    fn everything_matches_the_vanilla_classes() {
        let expected: Vec<u64> = ORACLE_DIGESTS
            .split_whitespace()
            .map(|digest| u64::from_str_radix(digest, 16).unwrap())
            .collect();
        assert_eq!(expected.len(), BLOCKS.len());
        let mut differing = Vec::new();
        for (def, expected) in BLOCKS.iter().zip(expected) {
            let mut digest = 0xcbf2_9ce4_8422_2325;
            oracle_cases(def, |values| digest = fnv(digest, values));
            if digest != expected {
                differing.push(format!("{} ({digest:016x})", def.name));
            }
        }
        assert!(differing.is_empty(), "not what vanilla does: {differing:?}");
    }
}
