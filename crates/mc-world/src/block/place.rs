//! Placing blocks and keeping them in place.
//!
//! Ported from `net.minecraft.item.ItemBlock.onItemUse` (and the other items
//! that place blocks: `ItemSlab`, `ItemSnow`, `ItemReed`, `ItemDoor`,
//! `ItemSeeds`, `ItemRedstone`, `ItemBed`, …), `World.canPlaceEntityOnSide`,
//! and from `net.minecraft.block.Block` (`canPlaceBlockAt`,
//! `canPlaceBlockOnSide`, `canReplace`, `onBlockPlaced`, `onBlockPlacedBy`,
//! `canBlockStay`, `onNeighborBlockChange`) with the overrides of the block
//! classes.
//!
//! Items are numeric ids (`Item.getIdFromItem`): this crate sits below the
//! item registry.
//!
//! # Entry points
//!
//! * [`on_item_use`] is `Item.onItemUse` for every item that sets blocks
//!   there, on a client or a server world, with everything it did.
//!   [`use_item_on_block`] is its server-world form reduced to the blocks.
//! * [`can_place_item_block_on_side`] is `ItemBlock.func_150936_a`, the
//!   check `PlayerControllerMP.onPlayerRightClick` makes before it sends the
//!   placement packet.
//! * [`on_neighbor_change`] is `Block.onNeighborBlockChange` for blocks that
//!   need support ([`falling_tick_rate`] for those that fall),
//!   [`can_block_stay`] is `Block.canBlockStay`.
//! * [`can_place_block_at`], [`can_place_block_on_side`],
//!   [`mushroom_can_stay`], [`does_block_have_solid_top_surface`],
//!   [`is_block_normal_cube`], [`is_block_normal_cube_default`] and
//!   [`can_fall_through`] are the tests these share with the rest of the
//!   game.
//!
//! What stays with the caller: `stackSize == 0` and
//! `EntityPlayer.canPlayerEdit` (which doesn't depend on the position in
//! 1.7.10) before the call, applying the changes with `World.setBlock`
//! afterwards. On a server `World.setBlock` runs `Block.breakBlock`,
//! `Block.onBlockAdded` and — for the blocks [`ItemUse::flags`] says —
//! `notifyBlocksOfNeighborChange`; `onBlockAdded` is not part of this
//! module (see "Not ported").
//!
//! One rule needs more of the world than [`BlockAccess`] holds: mushrooms
//! want dim light. [`on_item_use`] and [`can_place_item_block_on_side`] are
//! handed `World.getFullBlockLightValue` for it; the other functions take
//! the light as dim and leave the test ([`mushroom_can_stay`]) to callers
//! that have it.
//!
//! # The entity test of `World.canPlaceEntityOnSide`
//!
//! Vanilla asks the block being placed for
//! `getCollisionBoundingBoxFromPool(world, x, y, z)` while the world still
//! holds the block that is about to be replaced, and refuses the placement
//! when an entity is inside that box. What the box is depends on the class:
//!
//! * no box (`null`) — plants, torches, rails, levers, buttons, pressure
//!   plates, signs, vines, fire, liquids, portals, cobwebs, tripwire: no
//!   entity test at all;
//! * a box that only depends on fixed numbers, on the neighbours or on the
//!   metadata of the block being replaced (snow layers, cactus, soul sand,
//!   farmland, carpet, cake, fence gates, trapdoors, cocoa, walls, pistons):
//!   ported as is, including the cases where the result looks odd (a snow
//!   layer put into air tests a box without height, a fence gate put into
//!   tall grass with metadata 4 counts as open and tests nothing, a piston
//!   put into falling water is tested as an extended one);
//! * `Block.getCollisionBoundingBoxFromPool` itself — position plus the
//!   bounds fields of the shared `Block` object. Blocks whose bounds change
//!   with their state (fences, panes, chests, anvils, …) leave there
//!   whatever the last block of that class that was rendered, collided with
//!   or ray traced set, which a function of the world cannot know. As
//!   everywhere in this crate (see [`shape`]) the bounds are resolved for
//!   the position at hand instead: what `setBlockBoundsBasedOnState` of the
//!   new block's class assigns there while the old block is still in place
//!   ([`shape::block_bounds`] over the world with only the block id
//!   swapped) — fences, panes and chests as their neighbours shape them.
//!   For blocks that never change their bounds this is exact.
//! * Slabs are tested as lower slabs whichever half they end up in:
//!   `onBlockPlaced` has not even run when the box is asked for, and what is
//!   left in the bounds is the lower half of the constructor, which drawing
//!   the item in the hotbar restores every frame.
//! * Ladders assign bounds only for the four metadata values of a ladder.
//!   When the block being replaced has one of them that is what is tested;
//!   otherwise vanilla tests the bounds of the last ladder it looked at, and
//!   this port those of the ladder as it is going to hang (a full cube would
//!   keep players from putting ladders into the block they stand in, which
//!   vanilla only does until the first ladder has been drawn).
//!
//! # Not ported
//!
//! * `Block.onBlockAdded` (run by `Chunk.func_150807_a` on servers): torches
//!   placed with metadata 0 choosing a wall, rails choosing their shape,
//!   tripwire's suspended bit, chests, furnaces, dispensers and droppers
//!   turning to their surroundings, fire lighting a portal or going out,
//!   falling blocks starting to fall ([`falling_tick_rate`]), golems, and
//!   all redstone. What this module reports is what a client world, which
//!   doesn't run it, ends up with; [`ItemUse::placed_meta`] is there for
//!   worlds that do ([`chest_facing`] and [`furnace_facing`] give the
//!   facing chests and furnaces settle on there).
//! * Redstone: pistons extending when placed next to power, diodes
//!   scheduling ticks, doors and trapdoors opening, the extra notifications
//!   of `BlockRedstoneDiode`.
//! * Tile entity data (sign text, skull type and rotation, custom names),
//!   the click sounds of tripwire hooks and the smoke of ender eyes.
//! * Bone meal (`ItemDye` with damage 15) and items that place through
//!   `onItemRightClick` with their own ray trace (buckets, lily pads on
//!   water, boats).

use super::shape;
use super::{BLOCKS, BlockAccess, BlockDef, block_by_id};
use mc_core::MathHelper;
use mc_physics::AxisAlignedBB;

/// The entity placing a block (`EntityLivingBase` in `onBlockPlacedBy`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placer {
    /// `posX`, `posY` (eye level for the client player), `posZ`.
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// `rotationYaw`, degrees.
    pub yaw: f32,
    /// `rotationPitch`, degrees.
    pub pitch: f32,
    /// `Entity.yOffset` (1.62 for the client player).
    pub y_offset: f32,
    /// `capabilities.isCreativeMode`.
    pub creative: bool,
}

/// One `World.setBlock`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockChange {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub id: u16,
    pub meta: u8,
}

/// A successful `Item.onItemUse` that placed blocks.
#[derive(Debug, Clone, PartialEq)]
pub struct Placement {
    /// The blocks to set, in order.
    pub changes: Vec<BlockChange>,
    /// The block whose `stepSound.func_150496_b()` (place sound) plays at
    /// the centre of the first change. 0 when vanilla plays no place sound
    /// (seeds, redstone, doors, beds, signs, skulls, cocoa beans, ender
    /// eyes; hoes and fire starters play other sounds, see
    /// [`ItemUse::sound`]).
    pub sound_block: u16,
    /// How many items the stack loses (`--stackSize`), before the creative
    /// mode restore.
    pub consumed: i32,
}

/// The sound `Item.onItemUse` plays with `World.playSoundEffect`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UseSoundKind {
    /// `stepSound.func_150496_b()` of this block — its place sound — at
    /// volume `(stepSound.func_150497_c() + 1.0F) / 2.0F` and pitch
    /// `stepSound.func_150494_d() * 0.8F`.
    Place(u16),
    /// `stepSound.func_150498_e()` of this block — its step sound — with the
    /// same volume and pitch (`ItemHoe`).
    Step(u16),
    /// `"fire.ignite"` at volume 1.0 and pitch
    /// `itemRand.nextFloat() * 0.4F + 0.8F` (`ItemFlintAndSteel`,
    /// `ItemFireball`).
    FireIgnite,
}

/// A `World.playSoundEffect` call at the centre of the block `(x, y, z)`.
///
/// On a client world `playSoundEffect` does nothing: the sound reaches the
/// player in a packet from the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UseSound {
    pub kind: UseSoundKind,
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl UseSound {
    /// The position the sound is played at. Place and step sounds use
    /// `(float)x + 0.5F`, which stops being the centre of the block 2²³
    /// blocks from the origin; `fire.ignite` uses `(double)x + 0.5D`.
    pub fn position(&self) -> (f64, f64, f64) {
        match self.kind {
            UseSoundKind::Place(_) | UseSoundKind::Step(_) => (
                (self.x as f32 + 0.5) as f64,
                (self.y as f32 + 0.5) as f64,
                (self.z as f32 + 0.5) as f64,
            ),
            UseSoundKind::FireIgnite => (
                self.x as f64 + 0.5,
                self.y as f64 + 0.5,
                self.z as f64 + 0.5,
            ),
        }
    }
}

/// Everything `Item.onItemUse` did.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemUse {
    /// The return value of `onItemUse`. `true` makes the player swing the
    /// item and keeps `Minecraft.func_147121_ag` from going on to
    /// `onItemRightClick`, also when nothing was placed (`ItemReed` and
    /// `ItemRedstone` answer `true` for a position they cannot use).
    pub result: bool,
    /// The blocks set, in order: the `World.setBlock` and
    /// `setBlockMetadataWithNotify` calls that succeeded, one entry per
    /// position. The block the item places is first, with the metadata
    /// `onBlockPlacedBy` and `onPostBlockPlaced` leave it with. (The chest
    /// a placed chest pairs up with is there whenever `onBlockPlacedBy`
    /// turns it, since a server's `onBlockAdded` may have turned it
    /// otherwise first; on a world where it hadn't, the entry changes
    /// nothing.)
    pub changes: Vec<BlockChange>,
    /// The update flags of each entry of `changes`: those of the
    /// `World.setBlock` and `setBlockMetadataWithNotify` calls behind it,
    /// or-ed together. With 3 a server world tells the six neighbours of
    /// the position as soon as the block is set
    /// (`notifyBlocksOfNeighborChange`, see [`on_neighbor_change`]); with 2
    /// it doesn't. A client world never does.
    pub flags: Vec<u8>,
    /// The positions `World.notifyBlocksOfNeighborChange` is called for on
    /// top of that, in order: both halves of a door (`ItemDoor` sets them
    /// with flags 2 and notifies afterwards), and, when a tripwire hook
    /// finds the hook it faces, that hook and the block it hangs on.
    pub notify: Vec<(i32, i32, i32)>,
    /// The metadata `World.setBlock` is called with for the first entry of
    /// `changes`, where `Block.onBlockPlacedBy` or `onPostBlockPlaced` then
    /// call `setBlockMetadataWithNotify` for that block — its metadata in
    /// `changes` is what they leave it with. `None` where they don't.
    ///
    /// Between the two calls a server world runs `Block.onBlockAdded`, in
    /// which chests, furnaces, dispensers and droppers turn themselves to
    /// their surroundings. A world that does this has to set the block with
    /// this metadata first and with the final one after it, as vanilla
    /// does. (If `onBlockAdded` did away with the block, vanilla skips the
    /// two callbacks and all they do: the final metadata and every further
    /// entry of `changes`.)
    pub placed_meta: Option<u8>,
    /// The sound played, if any.
    pub sound: Option<UseSound>,
    /// `--stackSize`, before the creative mode restore.
    pub consumed: i32,
    /// `ItemStack.damageItem(n, player)` (hoes, flint and steel);
    /// `damageItem` itself spares players in creative mode.
    pub item_damage: i32,
    /// Bone meal used on a server world (`ItemDye.func_150919_a`): the
    /// block that can take it ([`can_fertilize`]). The world then rolls
    /// `IGrowable.func_149852_a` and grows the block (`func_149853_b`) with
    /// `World.rand`, and plays effect 2005 there.
    pub bone_meal: Option<(i32, i32, i32)>,
}

impl ItemUse {
    /// `onItemUse` returned `false`.
    fn pass() -> Self {
        ItemUse {
            result: false,
            changes: Vec::new(),
            flags: Vec::new(),
            notify: Vec::new(),
            placed_meta: None,
            sound: None,
            consumed: 0,
            item_damage: 0,
            bone_meal: None,
        }
    }

    /// `onItemUse` returned `true`.
    fn used() -> Self {
        ItemUse {
            result: true,
            ..Self::pass()
        }
    }
}

/// Numeric block ids (`Block.registerBlocks`); a test checks them against
/// the registry.
mod id {
    pub const AIR: u16 = 0;
    pub const GRASS: u16 = 2;
    pub const DIRT: u16 = 3;
    pub const PLANKS: u16 = 5;
    pub const SAPLING: u16 = 6;
    pub const WATER: u16 = 9;
    pub const SAND: u16 = 12;
    pub const LOG: u16 = 17;
    pub const LEAVES: u16 = 18;
    pub const GLASS: u16 = 20;
    pub const SANDSTONE: u16 = 24;
    pub const BED: u16 = 26;
    pub const STICKY_PISTON: u16 = 29;
    pub const TALLGRASS: u16 = 31;
    pub const DEADBUSH: u16 = 32;
    pub const PISTON: u16 = 33;
    pub const PISTON_HEAD: u16 = 34;
    pub const WOOL: u16 = 35;
    pub const PISTON_EXTENSION: u16 = 36;
    pub const YELLOW_FLOWER: u16 = 37;
    pub const RED_FLOWER: u16 = 38;
    pub const DOUBLE_STONE_SLAB: u16 = 43;
    pub const STONE_SLAB: u16 = 44;
    pub const TNT: u16 = 46;
    pub const BOOKSHELF: u16 = 47;
    pub const OBSIDIAN: u16 = 49;
    pub const FIRE: u16 = 51;
    pub const OAK_STAIRS: u16 = 53;
    pub const REDSTONE_WIRE: u16 = 55;
    pub const WHEAT: u16 = 59;
    pub const FARMLAND: u16 = 60;
    pub const STANDING_SIGN: u16 = 63;
    pub const WOODEN_DOOR: u16 = 64;
    pub const WALL_SIGN: u16 = 68;
    pub const IRON_DOOR: u16 = 71;
    pub const LIT_REDSTONE_ORE: u16 = 74;
    pub const UNLIT_REDSTONE_TORCH: u16 = 75;
    pub const SNOW_LAYER: u16 = 78;
    pub const ICE: u16 = 79;
    pub const CACTUS: u16 = 81;
    pub const REEDS: u16 = 83;
    pub const FENCE: u16 = 85;
    pub const SOUL_SAND: u16 = 88;
    pub const GLOWSTONE: u16 = 89;
    pub const PORTAL: u16 = 90;
    pub const CAKE: u16 = 92;
    pub const UNPOWERED_REPEATER: u16 = 93;
    pub const POWERED_REPEATER: u16 = 94;
    pub const STAINED_GLASS: u16 = 95;
    pub const MONSTER_EGG: u16 = 97;
    pub const STONEBRICK: u16 = 98;
    pub const PUMPKIN_STEM: u16 = 104;
    pub const MELON_STEM: u16 = 105;
    pub const VINE: u16 = 106;
    pub const FENCE_GATE: u16 = 107;
    pub const MYCELIUM: u16 = 110;
    pub const WATERLILY: u16 = 111;
    pub const NETHER_BRICK_FENCE: u16 = 113;
    pub const NETHER_WART: u16 = 115;
    pub const BREWING_STAND: u16 = 117;
    pub const CAULDRON: u16 = 118;
    pub const END_PORTAL: u16 = 119;
    pub const END_PORTAL_FRAME: u16 = 120;
    pub const LIT_REDSTONE_LAMP: u16 = 124;
    pub const DOUBLE_WOODEN_SLAB: u16 = 125;
    pub const WOODEN_SLAB: u16 = 126;
    pub const COCOA: u16 = 127;
    pub const TRIPWIRE_HOOK: u16 = 131;
    pub const TRIPWIRE: u16 = 132;
    pub const SPRUCE_STAIRS: u16 = 134;
    pub const BIRCH_STAIRS: u16 = 135;
    pub const JUNGLE_STAIRS: u16 = 136;
    pub const COBBLESTONE_WALL: u16 = 139;
    pub const FLOWER_POT: u16 = 140;
    pub const CARROTS: u16 = 141;
    pub const POTATOES: u16 = 142;
    pub const SKULL: u16 = 144;
    pub const ANVIL: u16 = 145;
    pub const UNPOWERED_COMPARATOR: u16 = 149;
    pub const POWERED_COMPARATOR: u16 = 150;
    pub const QUARTZ_BLOCK: u16 = 155;
    pub const STAINED_HARDENED_CLAY: u16 = 159;
    pub const STAINED_GLASS_PANE: u16 = 160;
    pub const LEAVES2: u16 = 161;
    pub const LOG2: u16 = 162;
    pub const HAY_BLOCK: u16 = 170;
    pub const CARPET: u16 = 171;
    pub const HARDENED_CLAY: u16 = 172;
    pub const COAL_BLOCK: u16 = 173;
    pub const PACKED_ICE: u16 = 174;
    pub const DOUBLE_PLANT: u16 = 175;
}

/// Numeric item ids of the items in `Item.registerItems` whose `onItemUse`
/// sets blocks (ids below 256 are the `ItemBlock`s of the blocks).
mod item {
    pub const FLINT_AND_STEEL: u16 = 259;
    pub const STRING: u16 = 287;
    pub const WOODEN_HOE: u16 = 290;
    pub const GOLDEN_HOE: u16 = 294;
    pub const WHEAT_SEEDS: u16 = 295;
    pub const SIGN: u16 = 323;
    pub const WOODEN_DOOR: u16 = 324;
    pub const IRON_DOOR: u16 = 330;
    pub const REDSTONE: u16 = 331;
    pub const REEDS: u16 = 338;
    pub const DYE: u16 = 351;
    pub const CAKE: u16 = 354;
    pub const BED: u16 = 355;
    pub const REPEATER: u16 = 356;
    pub const PUMPKIN_SEEDS: u16 = 361;
    pub const MELON_SEEDS: u16 = 362;
    pub const NETHER_WART: u16 = 372;
    pub const BREWING_STAND: u16 = 379;
    pub const CAULDRON: u16 = 380;
    pub const ENDER_EYE: u16 = 381;
    pub const FIRE_CHARGE: u16 = 385;
    pub const FLOWER_POT: u16 = 390;
    pub const CARROT: u16 = 391;
    pub const POTATO: u16 = 392;
    pub const SKULL: u16 = 397;
    pub const COMPARATOR: u16 = 404;
}

/// The blocks `Item.registerItems` gives no `ItemBlock`.
const BLOCKS_WITHOUT_ITEM: [u16; 27] = [
    id::AIR,
    id::BREWING_STAND,
    id::BED,
    id::NETHER_WART,
    id::CAULDRON,
    id::FLOWER_POT,
    id::WHEAT,
    id::REEDS,
    id::CAKE,
    id::SKULL,
    id::PISTON_HEAD,
    id::PISTON_EXTENSION,
    id::LIT_REDSTONE_ORE,
    id::POWERED_REPEATER,
    id::PUMPKIN_STEM,
    id::STANDING_SIGN,
    id::POWERED_COMPARATOR,
    id::TRIPWIRE,
    id::LIT_REDSTONE_LAMP,
    id::MELON_STEM,
    id::UNLIT_REDSTONE_TORCH,
    id::UNPOWERED_COMPARATOR,
    id::REDSTONE_WIRE,
    id::WALL_SIGN,
    id::UNPOWERED_REPEATER,
    id::IRON_DOOR,
    id::WOODEN_DOOR,
];

/// `Direction.offsetX` / `offsetZ`: south, west, north, east.
const DIR_OFFSET_X: [i32; 4] = [0, -1, 0, 1];
const DIR_OFFSET_Z: [i32; 4] = [1, 0, -1, 0];
/// `Direction.rotateOpposite`
const DIR_ROTATE_OPPOSITE: [i32; 4] = [2, 3, 0, 1];
/// `Direction.rotateRight`
const DIR_ROTATE_RIGHT: [usize; 4] = [1, 2, 3, 0];
/// `Direction.facingToDirection` for the four horizontal sides.
const FACING_TO_DIRECTION: [usize; 6] = [0, 0, 2, 0, 1, 3];
/// `Facing.offsetsXForSide`, `offsetsYForSide`, `offsetsZForSide`.
const FACING_OFFSET: [(i32, i32, i32); 6] = [
    (0, -1, 0),
    (0, 1, 0),
    (0, 0, -1),
    (0, 0, 1),
    (-1, 0, 0),
    (1, 0, 0),
];
/// `Facing.oppositeSide`
const FACING_OPPOSITE: [i32; 6] = [1, 0, 3, 2, 5, 4];

// --- reading the world ------------------------------------------------------

/// The registry entry for `id`; unregistered ids are air (`getBlockById`).
fn def(id: u16) -> &'static BlockDef {
    block_by_id(id).unwrap_or(&BLOCKS[0])
}

/// The horizontal limits `World.getBlock` and `World.setBlock` check.
fn in_world(x: i32, z: i32) -> bool {
    (-30_000_000..30_000_000).contains(&x) && (-30_000_000..30_000_000).contains(&z)
}

/// `World.getBlock`: air outside the world.
fn block_at(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> &'static BlockDef {
    if !in_world(x, z) || !(0..256).contains(&y) {
        return &BLOCKS[0];
    }
    def(w.block_id(x, y, z))
}

/// `World.getBlockMetadata`: 0 outside the world.
fn meta_at(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> i32 {
    if !in_world(x, z) || !(0..256).contains(&y) {
        return 0;
    }
    w.block_meta(x, y, z) as i32
}

/// `World.isAirBlock`: only `BlockAir` has `Material.air`.
fn is_air_block(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> bool {
    block_at(w, x, y, z).id == id::AIR
}

fn is_water(d: &BlockDef) -> bool {
    d.material.name == "water"
}

/// The position on the other side of the face `side` of `(x, y, z)`.
fn offset(x: i32, y: i32, z: i32, side: i32) -> (i32, i32, i32) {
    let (dx, dy, dz) = FACING_OFFSET[side as usize];
    (x + dx, y + dy, z + dz)
}

/// `MathHelper.floor_double((double)(yaw * 4.0F / 360.0F) + offset) & 3`:
/// the quadrant an entity faces (0 = south, 1 = west, 2 = north, 3 = east
/// for `offset` 0.5).
fn yaw_quadrant(yaw: f32, offset: f64) -> i32 {
    MathHelper::floor_double((yaw * 4.0 / 360.0) as f64 + offset) & 3
}

/// `Block.func_149730_j`: the `opaque` field, `isOpaqueCube()` as it
/// answered inside the `Block` constructor. Leaves answer `true` there
/// (their graphics flag isn't set yet) whatever the graphics setting is
/// later; the table holds the fancy-graphics value.
fn opaque_at_construction(d: &BlockDef) -> bool {
    d.opaque_cube || matches!(d.class, "BlockOldLeaf" | "BlockNewLeaf")
}

/// The world once a block has been set: `w` with one position replaced.
struct Overlay<'a, W: BlockAccess> {
    w: &'a W,
    pos: (i32, i32, i32),
    id: u16,
    meta: u8,
}

impl<'a, W: BlockAccess> Overlay<'a, W> {
    /// `w` after `setBlock(x, y, z, id, meta)`; the chunk stores the low
    /// four bits of the metadata.
    fn new(w: &'a W, x: i32, y: i32, z: i32, id: u16, meta: i32) -> Self {
        Overlay {
            w,
            pos: (x, y, z),
            id,
            meta: (meta & 15) as u8,
        }
    }
}

impl<W: BlockAccess> BlockAccess for Overlay<'_, W> {
    fn block_id(&self, x: i32, y: i32, z: i32) -> u16 {
        if (x, y, z) == self.pos {
            self.id
        } else {
            self.w.block_id(x, y, z)
        }
    }

    fn block_meta(&self, x: i32, y: i32, z: i32) -> u8 {
        if (x, y, z) == self.pos {
            self.meta
        } else {
            self.w.block_meta(x, y, z)
        }
    }

    fn block_exists(&self, x: i32, z: i32) -> bool {
        self.w.block_exists(x, z)
    }
}

/// `World.doesBlockHaveSolidTopSurface`: full opaque blocks, upside-down
/// stairs, upper slabs, hoppers and eight-layer snow.
pub fn does_block_have_solid_top_surface(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> bool {
    let b = block_at(w, x, y, z);
    let meta = meta_at(w, x, y, z);
    (b.material.opaque && b.render_as_normal)
        || match b.class {
            "BlockStairs" => meta & 4 == 4,
            "BlockStoneSlab" | "BlockWoodSlab" => meta & 8 == 8,
            "BlockHopper" => true,
            "BlockSnow" => meta & 7 == 7,
            _ => false,
        }
}

/// `World.getBlock(x, y, z).isNormalCube()`: an opaque material, rendered as
/// a normal block, and not a power source.
pub fn is_block_normal_cube(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> bool {
    block_at(w, x, y, z).is_normal_cube()
}

/// `World.isBlockNormalCubeDefault(x, y, z, default)`: an opaque material
/// rendered as a normal block (power sources count here), or `default`
/// where the chunk isn't loaded.
pub fn is_block_normal_cube_default(
    w: &impl BlockAccess,
    x: i32,
    y: i32,
    z: i32,
    default: bool,
) -> bool {
    if !in_world(x, z) || !w.block_exists(x, z) {
        return default;
    }
    let b = block_at(w, x, y, z);
    b.material.opaque && b.render_as_normal
}

/// `BlockFalling.func_149831_e`: whether a falling block can fall into the
/// block at `(x, y, z)` — air, fire, water or lava.
pub fn can_fall_through(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> bool {
    let b = block_at(w, x, y, z);
    b.id == id::AIR || b.id == id::FIRE || is_water(b) || b.material.name == "lava"
}

// --- Block.canPlaceBlockAt, canPlaceBlockOnSide, canBlockStay --------------

/// `BlockBush.func_149854_a` with the overrides of its subclasses: whether
/// a plant of class `plant` grows on `soil`.
fn bush_soil(plant: &BlockDef, soil: &BlockDef) -> bool {
    match plant.class {
        "BlockMushroom" => opaque_at_construction(soil),
        "BlockDeadBush" => matches!(
            soil.id,
            id::SAND | id::HARDENED_CLAY | id::STAINED_HARDENED_CLAY | id::DIRT
        ),
        "BlockCrops" | "BlockCarrot" | "BlockPotato" | "BlockStem" => soil.id == id::FARMLAND,
        "BlockNetherWart" => soil.id == id::SOUL_SAND,
        "BlockLilyPad" => soil.id == id::WATER,
        _ => matches!(soil.id, id::GRASS | id::DIRT | id::FARMLAND),
    }
}

/// `BlockMushroom.canBlockStay`: on mycelium and podzol in any light, on
/// other opaque blocks where `World.getFullBlockLightValue(x, y, z)` — which
/// `light` looks up, when vanilla does — is below 13.
fn mushroom_stays(
    w: &impl BlockAccess,
    x: i32,
    y: i32,
    z: i32,
    light: impl FnOnce() -> i32,
) -> bool {
    if !(0..256).contains(&y) {
        return false;
    }
    let below = block_at(w, x, y - 1, z);
    below.id == id::MYCELIUM
        || (below.id == id::DIRT && meta_at(w, x, y - 1, z) == 2)
        || (light() < 13 && opaque_at_construction(below))
}

/// `BlockTorch.func_150107_m`: what a torch can stand on.
fn torch_floor(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> bool {
    does_block_have_solid_top_surface(w, x, y, z)
        || matches!(
            block_at(w, x, y, z).id,
            id::FENCE | id::NETHER_BRICK_FENCE | id::GLASS | id::COBBLESTONE_WALL
        )
}

/// `BlockTorch.canPlaceBlockAt`
fn torch_can_place(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> bool {
    is_block_normal_cube_default(w, x - 1, y, z, true)
        || is_block_normal_cube_default(w, x + 1, y, z, true)
        || is_block_normal_cube_default(w, x, y, z - 1, true)
        || is_block_normal_cube_default(w, x, y, z + 1, true)
        || torch_floor(w, x, y - 1, z)
}

/// A normal cube on one of the four sides: `canPlaceBlockAt` of ladders,
/// buttons and tripwire hooks.
fn normal_cube_beside(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> bool {
    is_block_normal_cube(w, x - 1, y, z)
        || is_block_normal_cube(w, x + 1, y, z)
        || is_block_normal_cube(w, x, y, z - 1)
        || is_block_normal_cube(w, x, y, z + 1)
}

/// `BlockLever.canPlaceBlockAt`
fn lever_can_place(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> bool {
    normal_cube_beside(w, x, y, z)
        || does_block_have_solid_top_surface(w, x, y - 1, z)
        || is_block_normal_cube(w, x, y + 1, z)
}

/// `BlockBasePressurePlate.canPlaceBlockAt`
fn pressure_plate_can_place(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> bool {
    does_block_have_solid_top_surface(w, x, y - 1, z)
        || matches!(
            block_at(w, x, y - 1, z).id,
            id::FENCE | id::NETHER_BRICK_FENCE
        )
}

/// `BlockRedstoneWire.canPlaceBlockAt`
fn redstone_wire_can_place(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> bool {
    does_block_have_solid_top_surface(w, x, y - 1, z)
        || block_at(w, x, y - 1, z).id == id::GLOWSTONE
}

/// `BlockReed.canPlaceBlockAt` (also its `canBlockStay`): on reeds, or on
/// grass, dirt or sand with water beside that block.
fn reed_can_place(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> bool {
    let below = block_at(w, x, y - 1, z).id;
    below == id::REEDS
        || (matches!(below, id::GRASS | id::DIRT | id::SAND)
            && (is_water(block_at(w, x - 1, y - 1, z))
                || is_water(block_at(w, x + 1, y - 1, z))
                || is_water(block_at(w, x, y - 1, z - 1))
                || is_water(block_at(w, x, y - 1, z + 1))))
}

/// `BlockCactus.canBlockStay`
fn cactus_can_stay(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> bool {
    if block_at(w, x - 1, y, z).material.solid
        || block_at(w, x + 1, y, z).material.solid
        || block_at(w, x, y, z - 1).material.solid
        || block_at(w, x, y, z + 1).material.solid
    {
        return false;
    }
    matches!(block_at(w, x, y - 1, z).id, id::CACTUS | id::SAND)
}

/// `BlockSnow.canPlaceBlockAt`
fn snow_can_place(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> bool {
    let below = block_at(w, x, y - 1, z);
    below.id != id::ICE
        && below.id != id::PACKED_ICE
        && (below.material.name == "leaves"
            || (below.id == id::SNOW_LAYER && meta_at(w, x, y - 1, z) & 7 == 7)
            || (below.opaque_cube && below.material.blocks_movement))
}

/// `BlockChest.canPlaceBlockAt`: at most one chest of the same kind beside
/// it, and none that already is half of a double chest.
fn chest_can_place(w: &impl BlockAccess, chest: u16, x: i32, y: i32, z: i32) -> bool {
    let is_chest = |x: i32, z: i32| block_at(w, x, y, z).id == chest;
    // BlockChest.func_149952_n
    let is_double = |x: i32, z: i32| {
        is_chest(x, z)
            && (is_chest(x - 1, z)
                || is_chest(x + 1, z)
                || is_chest(x, z - 1)
                || is_chest(x, z + 1))
    };
    let beside = [(x - 1, z), (x + 1, z), (x, z - 1), (x, z + 1)];
    beside.iter().filter(|&&(x, z)| is_chest(x, z)).count() <= 1
        && !beside.iter().any(|&(x, z)| is_double(x, z))
}

/// `Block.func_149730_j` (`field_149787_q`): `isOpaqueCube` as the block
/// was built, so leaves count whatever the graphics level.
fn opaque_as_built(b: &BlockDef) -> bool {
    b.opaque_cube || b.id == id::LEAVES || b.id == id::LEAVES2
}

/// `BlockFurnace.func_149930_e`: the facing a furnace settles on when it is
/// set (`BlockFurnace.onBlockAdded`, on a server's world only): south,
/// unless an opaque block on one side and none on the other turns its back
/// to it (the last of north, south, west, east to do so wins).
pub fn furnace_facing(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> u8 {
    let op = |x: i32, z: i32| opaque_as_built(block_at(w, x, y, z));
    let (north, south) = (op(x, z - 1), op(x, z + 1));
    let (west, east) = (op(x - 1, z), op(x + 1, z));
    let mut facing = 3;
    if north && !south {
        facing = 3;
    }
    if south && !north {
        facing = 2;
    }
    if west && !east {
        facing = 5;
    }
    if east && !west {
        facing = 4;
    }
    facing
}

/// `BlockChest.func_149954_e`: the facing a chest settles on when it or a
/// chest beside it is placed (`BlockChest.onBlockAdded`, on a server's
/// world only): its back to the opaque blocks around it, or around the
/// pair it is half of, a pair keeping the facing of the other chest where
/// nothing decides.
pub fn chest_facing(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> u8 {
    let chest = w.block_id(x, y, z);
    let at = |x: i32, z: i32| block_at(w, x, y, z);
    let is_chest = |b: &BlockDef| b.id == chest;
    let op = |b: &BlockDef| opaque_as_built(b);
    let (north, south) = (at(x, z - 1), at(x, z + 1));
    let (west, east) = (at(x - 1, z), at(x + 1, z));
    if !is_chest(north) && !is_chest(south) {
        if !is_chest(west) && !is_chest(east) {
            let mut facing = 3;
            if op(north) && !op(south) {
                facing = 3;
            }
            if op(south) && !op(north) {
                facing = 2;
            }
            if op(west) && !op(east) {
                facing = 5;
            }
            if op(east) && !op(west) {
                facing = 4;
            }
            facing
        } else {
            // A pair along X: its two halves' blocks to the north and south.
            let ox = if is_chest(west) { x - 1 } else { x + 1 };
            let (on, os) = (at(ox, z - 1), at(ox, z + 1));
            let mut facing = 3;
            if meta_at(w, ox, y, z) == 2 {
                facing = 2;
            }
            if (op(north) || op(on)) && !op(south) && !op(os) {
                facing = 3;
            }
            if (op(south) || op(os)) && !op(north) && !op(on) {
                facing = 2;
            }
            facing
        }
    } else {
        // A pair along Z: its two halves' blocks to the west and east.
        let oz = if is_chest(north) { z - 1 } else { z + 1 };
        let (ow, oe) = (at(x - 1, oz), at(x + 1, oz));
        let mut facing = 5;
        if meta_at(w, x, y, oz) == 4 {
            facing = 4;
        }
        if (op(west) || op(ow)) && !op(east) && !op(oe) {
            facing = 5;
        }
        if (op(east) || op(oe)) && !op(west) && !op(ow) {
            facing = 4;
        }
        facing
    }
}

/// `BlockFire.func_149843_e`: of a block id, the chance it gives fire to
/// spread into the air beside it (`field_149849_a`) and its flammability,
/// the chance it catches fire itself (`field_149848_b`); 0 and 0 for the
/// blocks it doesn't list (acacia and dark oak stairs among them).
pub fn fire_info(id: u16) -> (i32, i32) {
    match id {
        id::PLANKS
        | id::DOUBLE_WOODEN_SLAB
        | id::WOODEN_SLAB
        | id::FENCE
        | id::OAK_STAIRS
        | id::BIRCH_STAIRS
        | id::SPRUCE_STAIRS
        | id::JUNGLE_STAIRS => (5, 20),
        id::LOG | id::LOG2 => (5, 5),
        id::LEAVES | id::LEAVES2 => (30, 60),
        id::BOOKSHELF => (30, 20),
        id::TNT => (15, 100),
        id::TALLGRASS | id::DOUBLE_PLANT | id::YELLOW_FLOWER | id::RED_FLOWER => (60, 100),
        id::WOOL => (30, 60),
        id::VINE => (15, 100),
        id::COAL_BLOCK => (5, 5),
        id::HAY_BLOCK | id::CARPET => (60, 20),
        _ => (0, 0),
    }
}

/// The blocks `BlockFire.func_149843_e` makes flammable
/// (`BlockFire.field_149849_a[id] > 0`).
fn is_flammable(id: u16) -> bool {
    fire_info(id).0 > 0
}

/// `BlockFire.func_149844_e`: whether the block at `(x, y, z)` can catch
/// fire.
pub fn fire_can_catch(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> bool {
    is_flammable(block_at(w, x, y, z).id)
}

/// `BlockFire.func_149847_e`: a flammable block on one of the six sides.
pub fn fire_can_neighbor_burn(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> bool {
    let burns = |x: i32, y: i32, z: i32| fire_can_catch(w, x, y, z);
    burns(x + 1, y, z)
        || burns(x - 1, y, z)
        || burns(x, y - 1, z)
        || burns(x, y + 1, z)
        || burns(x, y, z - 1)
        || burns(x, y, z + 1)
}

/// `BlockFire.canPlaceBlockAt`: a solid top surface below, or something
/// beside it that burns.
pub fn fire_can_place(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> bool {
    does_block_have_solid_top_surface(w, x, y - 1, z) || fire_can_neighbor_burn(w, x, y, z)
}

/// `BlockVine.func_150093_a`: what a vine can hang on.
pub fn vine_support(b: &BlockDef) -> bool {
    b.render_as_normal && b.material.blocks_movement
}

/// `BlockTrapDoor.func_150119_a`: what a trapdoor can be attached to.
fn trapdoor_support(b: &BlockDef) -> bool {
    (b.material.opaque && b.render_as_normal)
        || b.id == id::GLOWSTONE
        || matches!(b.class, "BlockStoneSlab" | "BlockWoodSlab" | "BlockStairs")
}

/// `Block.canPlaceBlockAt` of `block` for the position `(x, y, z)`.
fn can_place_block_at_def(w: &impl BlockAccess, block: &BlockDef, x: i32, y: i32, z: i32) -> bool {
    // Block.canPlaceBlockAt
    let replaceable = |y: i32| block_at(w, x, y, z).material.replaceable;
    let solid_top_below = || does_block_have_solid_top_surface(w, x, y - 1, z);
    match block.class {
        // BlockBush.canPlaceBlockAt
        "BlockSapling" | "BlockFlower" | "BlockTallGrass" | "BlockDeadBush" | "BlockCrops"
        | "BlockCarrot" | "BlockPotato" | "BlockStem" | "BlockNetherWart" | "BlockLilyPad" => {
            replaceable(y) && bush_soil(block, block_at(w, x, y - 1, z))
        }
        "BlockMushroom" => {
            replaceable(y)
                && bush_soil(block, block_at(w, x, y - 1, z))
                && can_block_stay_def(w, block, x, y, z)
        }
        "BlockDoublePlant" => {
            replaceable(y)
                && bush_soil(block, block_at(w, x, y - 1, z))
                && is_air_block(w, x, y + 1, z)
        }
        "BlockTorch" | "BlockRedstoneTorch" => torch_can_place(w, x, y, z),
        "BlockLadder" | "BlockButtonStone" | "BlockButtonWood" | "BlockTripWireHook" => {
            normal_cube_beside(w, x, y, z)
        }
        "BlockLever" => lever_can_place(w, x, y, z),
        "BlockPressurePlate" | "BlockPressurePlateWeighted" => pressure_plate_can_place(w, x, y, z),
        "BlockCactus" => replaceable(y) && cactus_can_stay(w, x, y, z),
        "BlockCake" => replaceable(y) && block_at(w, x, y - 1, z).material.solid,
        "BlockCarpet" => replaceable(y) && !is_air_block(w, x, y - 1, z),
        "BlockChest" => chest_can_place(w, block.id, x, y, z),
        "BlockDoor" => y < 255 && solid_top_below() && replaceable(y) && replaceable(y + 1),
        "BlockFenceGate" => block_at(w, x, y - 1, z).material.solid && replaceable(y),
        "BlockFire" => fire_can_place(w, x, y, z),
        "BlockFlowerPot" | "BlockPumpkin" => replaceable(y) && solid_top_below(),
        "BlockPistonExtension" | "BlockPistonMoving" => false,
        "BlockRail" | "BlockRailPowered" | "BlockRailDetector" => solid_top_below(),
        "BlockRedstoneRepeater" | "BlockRedstoneComparator" => solid_top_below() && replaceable(y),
        "BlockRedstoneWire" => redstone_wire_can_place(w, x, y, z),
        "BlockReed" => reed_can_place(w, x, y, z),
        "BlockSnow" => snow_can_place(w, x, y, z),
        // BlockStairs asks its model block, which is a plain block for
        // every registered stair.
        _ => replaceable(y),
    }
}

/// `Block.canPlaceBlockOnSide` of `block` for the position `(x, y, z)`,
/// reached through the face `side` of a neighbour.
fn can_place_block_on_side_def(
    w: &impl BlockAccess,
    block: &BlockDef,
    x: i32,
    y: i32,
    z: i32,
    side: i32,
) -> bool {
    let normal = |dx: i32, dy: i32, dz: i32| is_block_normal_cube(w, x + dx, y + dy, z + dz);
    match block.class {
        // 600 Client's floor and ceiling buttons, as 1.8 places them.
        "BlockButtonStone" | "BlockButtonWood" => match side {
            0 => normal(0, 1, 0),
            1 => does_block_have_solid_top_surface(w, x, y - 1, z),
            2 => normal(0, 0, 1),
            3 => normal(0, 0, -1),
            4 => normal(1, 0, 0),
            5 => normal(-1, 0, 0),
            _ => false,
        },
        "BlockTripWireHook" => match side {
            2 => normal(0, 0, 1),
            3 => normal(0, 0, -1),
            4 => normal(1, 0, 0),
            5 => normal(-1, 0, 0),
            _ => false,
        },
        "BlockLever" => match side {
            0 => normal(0, 1, 0),
            1 => does_block_have_solid_top_surface(w, x, y - 1, z),
            2 => normal(0, 0, 1),
            3 => normal(0, 0, -1),
            4 => normal(1, 0, 0),
            5 => normal(-1, 0, 0),
            _ => false,
        },
        "BlockPistonExtension" | "BlockPistonMoving" => false,
        "BlockTrapDoor" => match side {
            2 => trapdoor_support(block_at(w, x, y, z + 1)),
            3 => trapdoor_support(block_at(w, x, y, z - 1)),
            4 => trapdoor_support(block_at(w, x + 1, y, z)),
            5 => trapdoor_support(block_at(w, x - 1, y, z)),
            _ => false,
        },
        "BlockVine" => match side {
            1 => vine_support(block_at(w, x, y + 1, z)),
            2 => vine_support(block_at(w, x, y, z + 1)),
            3 => vine_support(block_at(w, x, y, z - 1)),
            4 => vine_support(block_at(w, x + 1, y, z)),
            5 => vine_support(block_at(w, x - 1, y, z)),
            _ => false,
        },
        _ => can_place_block_at_def(w, block, x, y, z),
    }
}

/// `Block.canBlockStay` of `block` for the position `(x, y, z)`. Like
/// vanilla, double plants and cocoa read the metadata at the position.
fn can_block_stay_def(w: &impl BlockAccess, block: &BlockDef, x: i32, y: i32, z: i32) -> bool {
    let below = block_at(w, x, y - 1, z);
    match block.class {
        // BlockBush.canBlockStay
        "BlockSapling" | "BlockFlower" | "BlockTallGrass" | "BlockDeadBush" | "BlockCrops"
        | "BlockCarrot" | "BlockPotato" | "BlockStem" | "BlockNetherWart" => {
            bush_soil(block, below)
        }
        // Light isn't available through `BlockAccess` and counts as dim
        // here; `mushroom_can_stay` is the test with it.
        "BlockMushroom" => mushroom_stays(w, x, y, z, || 0),
        "BlockLilyPad" => (0..256).contains(&y) && is_water(below) && meta_at(w, x, y - 1, z) == 0,
        "BlockDoublePlant" => {
            if meta_at(w, x, y, z) & 8 != 0 {
                below.id == block.id
            } else {
                block_at(w, x, y + 1, z).id == block.id && bush_soil(block, below)
            }
        }
        "BlockCactus" => cactus_can_stay(w, x, y, z),
        "BlockCake" => below.material.solid,
        "BlockCarpet" => below.id != id::AIR,
        "BlockCocoa" => {
            let dir = (meta_at(w, x, y, z) & 3) as usize;
            let (lx, lz) = (x + DIR_OFFSET_X[dir], z + DIR_OFFSET_Z[dir]);
            block_at(w, lx, y, lz).id == id::LOG && meta_at(w, lx, y, lz) & 3 == 3
        }
        "BlockRedstoneRepeater" | "BlockRedstoneComparator" => {
            does_block_have_solid_top_surface(w, x, y - 1, z)
        }
        "BlockReed" => reed_can_place(w, x, y, z),
        _ => true,
    }
}

/// `IGrowable.func_149851_a`: whether the block at the position takes bone
/// meal — saplings, grass (not mycelium) and mushrooms always, crops and
/// stems until grown (metadata 7), cocoa until ripe, tall grass and ferns
/// (not dead shrubs), double plants other than double tall grass and large
/// ferns (`func_149885_e`: the top half goes by the bottom's kind). Any
/// other block is no `IGrowable`.
pub fn can_fertilize(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> bool {
    let meta = meta_at(w, x, y, z);
    match block_at(w, x, y, z).class {
        "BlockSapling" | "BlockGrass" | "BlockMushroom" => true,
        "BlockCrops" | "BlockCarrot" | "BlockPotato" | "BlockStem" => meta != 7,
        "BlockCocoa" => (meta & 12) >> 2 < 2,
        "BlockTallGrass" => meta != 0,
        "BlockDoublePlant" => {
            let kind = if meta & 8 == 0 {
                meta & 7
            } else {
                meta_at(w, x, y - 1, z) & 7
            };
            kind != 2 && kind != 3
        }
        _ => false,
    }
}

/// `Block.canPlaceBlockAt(world, x, y, z)` of the block `block_id`, with
/// the overrides of the block classes. Most classes that need support don't
/// ask whether the position is free; `World.canPlaceEntityOnSide` does.
///
/// For mushrooms the light counts as dim; see [`mushroom_can_stay`].
pub fn can_place_block_at(w: &impl BlockAccess, block_id: u16, x: i32, y: i32, z: i32) -> bool {
    can_place_block_at_def(w, def(block_id), x, y, z)
}

/// `Block.canPlaceBlockOnSide(world, x, y, z, side)` of the block
/// `block_id`: whether it can go to `(x, y, z)` when placed against the
/// face `side` of the neighbour on the other side (levers, buttons,
/// trapdoors, tripwire hooks and vines care; the others answer
/// [`can_place_block_at`]).
pub fn can_place_block_on_side(
    w: &impl BlockAccess,
    block_id: u16,
    x: i32,
    y: i32,
    z: i32,
    side: u8,
) -> bool {
    can_place_block_on_side_def(w, def(block_id), x, y, z, side as i32)
}

/// `Block.canBlockStay(world, x, y, z)` of the block at `(x, y, z)`:
/// plants (their soil), lily pads, double plants, cactus, reeds, cake,
/// carpet, cocoa, repeaters and comparators. Every other block answers
/// `true`: torches, rails and the like keep their support test in
/// `onNeighborBlockChange` ([`on_neighbor_change`]).
///
/// For mushrooms the light counts as dim; see [`mushroom_can_stay`].
pub fn can_block_stay(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> bool {
    can_block_stay_def(w, block_at(w, x, y, z), x, y, z)
}

/// `Block.canBlockStay(world, x, y, z)` of the block `block_id` for a
/// position that doesn't hold it yet, as world generation and spreading
/// mushrooms ask.
///
/// For mushrooms the light counts as dim; see [`mushroom_can_stay`].
pub fn can_block_stay_as(w: &impl BlockAccess, block_id: u16, x: i32, y: i32, z: i32) -> bool {
    can_block_stay_def(w, def(block_id), x, y, z)
}

/// `BlockMushroom.canBlockStay(world, x, y, z)`, given
/// `World.getFullBlockLightValue(x, y, z)` (the larger of the sky light as
/// stored — not darkened by night or weather — and the block light): a
/// mushroom stays on mycelium and podzol in any light, on any other opaque
/// block only where that light is below 13.
///
/// Light is the one thing the rules of this module need that
/// [`BlockAccess`] doesn't hold. [`on_item_use`] and
/// [`can_place_item_block_on_side`] ask for it; every other function takes
/// it as dim, which for a mushroom (blocks 39 and 40) leaves this test to
/// the caller:
///
/// * [`use_item_on_block`]: when the first change is a mushroom and this
///   answers `false` for its position (in the world as it was), vanilla did
///   not place it — `onItemUse` returned `false`;
/// * [`on_neighbor_change`]: a mushroom for which this answers `false` drops
///   ([`NeighborEffect::Drop`]);
/// * [`can_block_stay`], [`can_block_stay_as`], [`can_place_block_at`] and
///   [`can_place_block_on_side`] answer `false` as well where this does.
pub fn mushroom_can_stay(
    w: &impl BlockAccess,
    x: i32,
    y: i32,
    z: i32,
    full_block_light: i32,
) -> bool {
    mushroom_stays(w, x, y, z, || full_block_light)
}

// --- World.canPlaceEntityOnSide ---------------------------------------------

/// `World.checkNoEntityCollision(box, entity)`; the flag says whether
/// `entity` is the placer (who then doesn't count) or `null`.
type EntityTest<'a> = &'a dyn Fn(&AxisAlignedBB, bool) -> bool;

/// `World.getFullBlockLightValue(x, y, z)`
type LightTest<'a> = &'a dyn Fn(i32, i32, i32) -> i32;

/// The box at `(x, y, z)` for block-local bounds
/// (`Block.getCollisionBoundingBoxFromPool`).
fn bounds_box(x: i32, y: i32, z: i32, b: [f64; 6]) -> AxisAlignedBB {
    let (fx, fy, fz) = (x as f64, y as f64, z as f64);
    AxisAlignedBB::new(
        fx + b[0],
        fy + b[1],
        fz + b[2],
        fx + b[3],
        fy + b[4],
        fz + b[5],
    )
}

/// `setBlockBounds`: the floats widen to the double fields.
fn bounds(b: [f32; 6]) -> [f64; 6] {
    b.map(f64::from)
}

/// `setBlockBounds(0, 0, 0, 1, 1, 1)`, the bounds of the `Block`
/// constructor.
const FULL_CUBE: [f32; 6] = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];

/// `BlockSnow.getCollisionBoundingBoxFromPool` for the metadata at the
/// position.
fn snow_collision_box(x: i32, y: i32, z: i32, meta: i32) -> AxisAlignedBB {
    let layers = meta & 7;
    AxisAlignedBB::new(
        x as f64,
        y as f64,
        z as f64,
        x as f64 + 1.0,
        (y as f32 + layers as f32 * 0.125) as f64,
        z as f64 + 1.0,
    )
}

/// `BlockTrapDoor.func_150117_b`
fn trapdoor_bounds(meta: i32) -> [f32; 6] {
    let f = 0.1875f32;
    let mut b = if meta & 8 != 0 {
        [0.0, 1.0 - f, 0.0, 1.0, 1.0, 1.0]
    } else {
        [0.0, 0.0, 0.0, 1.0, f, 1.0]
    };
    if meta & 4 != 0 {
        b = match meta & 3 {
            0 => [0.0, 0.0, 1.0 - f, 1.0, 1.0, 1.0],
            1 => [0.0, 0.0, 0.0, 1.0, 1.0, f],
            2 => [1.0 - f, 0.0, 0.0, 1.0, 1.0, 1.0],
            _ => [0.0, 0.0, 0.0, f, 1.0, 1.0],
        };
    }
    b
}

/// `BlockCocoa.setBlockBoundsBasedOnState`
fn cocoa_bounds(meta: i32) -> [f32; 6] {
    let age = (meta & 12) >> 2;
    let width = (4 + age * 2) as f32;
    let height = (5 + age * 2) as f32;
    let half = width / 2.0;
    match meta & 3 {
        0 => [
            (8.0 - half) / 16.0,
            (12.0 - height) / 16.0,
            (15.0 - width) / 16.0,
            (8.0 + half) / 16.0,
            0.75,
            0.9375,
        ],
        1 => [
            0.0625,
            (12.0 - height) / 16.0,
            (8.0 - half) / 16.0,
            (1.0 + width) / 16.0,
            0.75,
            (8.0 + half) / 16.0,
        ],
        2 => [
            (8.0 - half) / 16.0,
            (12.0 - height) / 16.0,
            0.0625,
            (8.0 + half) / 16.0,
            0.75,
            (1.0 + width) / 16.0,
        ],
        _ => [
            (15.0 - width) / 16.0,
            (12.0 - height) / 16.0,
            (8.0 - half) / 16.0,
            0.9375,
            0.75,
            (8.0 + half) / 16.0,
        ],
    }
}

/// `BlockLadder.func_149797_b`: the bounds for a ladder's metadata, `None`
/// for values it leaves the bounds alone for.
fn ladder_bounds(meta: i32) -> Option<[f32; 6]> {
    let f = 0.125f32;
    match meta {
        2 => Some([0.0, 0.0, 1.0 - f, 1.0, 1.0, 1.0]),
        3 => Some([0.0, 0.0, 0.0, 1.0, 1.0, f]),
        4 => Some([1.0 - f, 0.0, 0.0, 1.0, 1.0, 1.0]),
        5 => Some([0.0, 0.0, 0.0, f, 1.0, 1.0]),
        _ => None,
    }
}

/// `BlockPistonBase.setBlockBoundsBasedOnState` for a metadata value,
/// `None` where it leaves the bounds alone.
fn piston_base_bounds(meta: i32) -> Option<[f32; 6]> {
    if meta & 8 == 0 {
        return Some(FULL_CUBE);
    }
    match meta & 7 {
        0 => Some([0.0, 0.25, 0.0, 1.0, 1.0, 1.0]),
        1 => Some([0.0, 0.0, 0.0, 1.0, 0.75, 1.0]),
        2 => Some([0.0, 0.0, 0.25, 1.0, 1.0, 1.0]),
        3 => Some([0.0, 0.0, 0.0, 1.0, 1.0, 0.75]),
        4 => Some([0.25, 0.0, 0.0, 1.0, 1.0, 1.0]),
        5 => Some([0.0, 0.0, 0.0, 0.75, 1.0, 1.0]),
        _ => None,
    }
}

/// `BlockWall.getCollisionBoundingBoxFromPool`: the bounds of
/// `setBlockBoundsBasedOnState`, which only looks at the four neighbours,
/// raised to one and a half blocks.
fn wall_collision_bounds(w: &impl BlockAccess, wall: u16, x: i32, y: i32, z: i32) -> [f64; 6] {
    // BlockWall.func_150091_e
    let connects = |x: i32, z: i32| {
        let b = block_at(w, x, y, z);
        b.id == wall
            || b.id == id::FENCE_GATE
            || (b.material.opaque && b.render_as_normal && b.material.name != "field_151572_C")
    };
    let north = connects(x, z - 1);
    let south = connects(x, z + 1);
    let west = connects(x - 1, z);
    let east = connects(x + 1, z);
    let (mut min_x, mut max_x, mut min_z, mut max_z) = (0.25f32, 0.75f32, 0.25f32, 0.75f32);
    if north {
        min_z = 0.0;
    }
    if south {
        max_z = 1.0;
    }
    if west {
        min_x = 0.0;
    }
    if east {
        max_x = 1.0;
    }
    if north && south && !west && !east {
        min_x = 0.3125;
        max_x = 0.6875;
    } else if !north && !south && west && east {
        min_z = 0.3125;
        max_z = 0.6875;
    }
    let mut b = bounds([min_x, 0.0, min_z, max_x, 1.0, max_z]);
    b[4] = 1.5;
    b
}

/// `block.getCollisionBoundingBoxFromPool(world, x, y, z)` as
/// `World.canPlaceEntityOnSide` asks for it: the box of the block being
/// placed, while the world still holds the block it replaces (see the
/// module documentation). `placed_meta` is the metadata the block is going
/// to have; only ladders look at it.
fn placement_collision_box(
    w: &impl BlockAccess,
    block: &BlockDef,
    x: i32,
    y: i32,
    z: i32,
    placed_meta: i32,
) -> Option<AxisAlignedBB> {
    let old_meta = meta_at(w, x, y, z);
    let (fx, fy, fz) = (x as f64, y as f64, z as f64);
    match block.class {
        "BlockAir"
        | "BlockSapling"
        | "BlockFlower"
        | "BlockMushroom"
        | "BlockTallGrass"
        | "BlockDeadBush"
        | "BlockCrops"
        | "BlockCarrot"
        | "BlockPotato"
        | "BlockStem"
        | "BlockNetherWart"
        | "BlockDoublePlant"
        | "BlockButtonStone"
        | "BlockButtonWood"
        | "BlockFire"
        | "BlockLever"
        | "BlockDynamicLiquid"
        | "BlockStaticLiquid"
        | "BlockPortal"
        | "BlockRail"
        | "BlockRailPowered"
        | "BlockRailDetector"
        | "BlockRedstoneWire"
        | "BlockReed"
        | "BlockSign"
        | "BlockTorch"
        | "BlockRedstoneTorch"
        | "BlockTripWire"
        | "BlockTripWireHook"
        | "BlockVine"
        | "BlockWeb"
        | "BlockPressurePlate"
        | "BlockPressurePlateWeighted"
        | "BlockPistonMoving" => None,
        "BlockSnow" => Some(snow_collision_box(x, y, z, old_meta)),
        "BlockCactus" => {
            let f = 0.0625f32;
            Some(AxisAlignedBB::new(
                (x as f32 + f) as f64,
                fy,
                (z as f32 + f) as f64,
                ((x + 1) as f32 - f) as f64,
                ((y + 1) as f32 - f) as f64,
                ((z + 1) as f32 - f) as f64,
            ))
        }
        "BlockSoulSand" => Some(AxisAlignedBB::new(
            fx,
            fy,
            fz,
            fx + 1.0,
            ((y + 1) as f32 - 0.125) as f64,
            fz + 1.0,
        )),
        "BlockFarmland" => Some(AxisAlignedBB::new(fx, fy, fz, fx + 1.0, fy + 1.0, fz + 1.0)),
        // The top is `(float)y + (float)0 * 0.0625F`: a box without height.
        "BlockCarpet" => Some(AxisAlignedBB::new(fx, fy, fz, fx + 1.0, fy, fz + 1.0)),
        "BlockCake" => {
            let inset = 0.0625f32;
            let eaten = (1 + old_meta * 2) as f32 / 16.0;
            Some(AxisAlignedBB::new(
                (x as f32 + eaten) as f64,
                fy,
                (z as f32 + inset) as f64,
                ((x + 1) as f32 - inset) as f64,
                (y as f32 + 0.5 - inset) as f64,
                ((z + 1) as f32 - inset) as f64,
            ))
        }
        "BlockFenceGate" => {
            if old_meta & 4 != 0 {
                None
            } else if old_meta != 2 && old_meta != 0 {
                Some(AxisAlignedBB::new(
                    (x as f32 + 0.375) as f64,
                    fy,
                    fz,
                    (x as f32 + 0.625) as f64,
                    (y as f32 + 1.5) as f64,
                    fz + 1.0,
                ))
            } else {
                Some(AxisAlignedBB::new(
                    fx,
                    fy,
                    (z as f32 + 0.375) as f64,
                    fx + 1.0,
                    (y as f32 + 1.5) as f64,
                    (z as f32 + 0.625) as f64,
                ))
            }
        }
        "BlockTrapDoor" => Some(bounds_box(x, y, z, bounds(trapdoor_bounds(old_meta)))),
        "BlockCocoa" => Some(bounds_box(x, y, z, bounds(cocoa_bounds(old_meta)))),
        "BlockWall" => Some(bounds_box(
            x,
            y,
            z,
            wall_collision_bounds(w, block.id, x, y, z),
        )),
        // The old block's metadata read as a piston's: "extended" (bit 8)
        // shortens the box. With the facings 6 and 7, which no piston has,
        // vanilla keeps the bounds of the last piston; the constructor's
        // stand in.
        "BlockPistonBase" => {
            let b = piston_base_bounds(old_meta).unwrap_or(FULL_CUBE);
            Some(bounds_box(x, y, z, bounds(b)))
        }
        // A ladder only assigns bounds for the metadata of a ladder. For any
        // other old block vanilla is left with those of the last ladder it
        // looked at; the wall the new ladder is going to hang on stands in
        // for that.
        "BlockLadder" => {
            let b = ladder_bounds(old_meta)
                .or_else(|| ladder_bounds(placed_meta & 15))
                .unwrap_or(FULL_CUBE);
            Some(bounds_box(x, y, z, bounds(b)))
        }
        // Nothing recomputes a slab's bounds for this test, and nothing
        // could say which half it will take: `onBlockPlaced` runs later.
        // What is left in them is the lower half of the constructor, which
        // drawing the item restores (`setBlockBoundsForItemRender`).
        "BlockStoneSlab" | "BlockWoodSlab" => {
            let double = block.id == id::DOUBLE_STONE_SLAB || block.id == id::DOUBLE_WOODEN_SLAB;
            let top = if double { 1.0 } else { 0.5 };
            Some(bounds_box(x, y, z, bounds([0.0, 0.0, 0.0, 1.0, top, 1.0])))
        }
        // Block.getCollisionBoundingBoxFromPool: the bounds fields of the
        // block object, resolved as `setBlockBoundsBasedOnState` assigns
        // them here and now — for the new block's class, but with the
        // metadata of the block that is still there.
        _ => {
            let seen = Overlay::new(w, x, y, z, block.id, old_meta);
            Some(bounds_box(x, y, z, shape::block_bounds(&seen, x, y, z)))
        }
    }
}

/// The part of `World.canPlaceEntityOnSide` that doesn't involve entities:
/// an anvil may replace anything with `Material.circuits`, everything else
/// needs a replaceable block and `Block.canReplace`
/// (`canPlaceBlockOnSide`).
fn placement_allowed(
    w: &impl BlockAccess,
    block: &BlockDef,
    x: i32,
    y: i32,
    z: i32,
    side: i32,
) -> bool {
    let old = block_at(w, x, y, z);
    (old.material.name == "circuits" && block.id == id::ANVIL)
        || (old.material.replaceable && can_place_block_on_side_def(w, block, x, y, z, side))
}

/// [`placement_allowed`] with the light test of
/// `BlockMushroom.canBlockStay`, which that function takes as passed.
fn placement_allowed_lit(
    w: &impl BlockAccess,
    block: &BlockDef,
    x: i32,
    y: i32,
    z: i32,
    side: i32,
    light: LightTest,
) -> bool {
    placement_allowed(w, block, x, y, z, side)
        && (block.class != "BlockMushroom" || mushroom_stays(w, x, y, z, || light(x, y, z)))
}

/// Whether `World.setBlock(x, y, z, id, meta, flags)` changes the world
/// (returns `true`): inside the world, and not the block and metadata that
/// are there already (`Chunk.func_150807_a`).
fn set_block_changes(w: &impl BlockAccess, x: i32, y: i32, z: i32, id: u16, meta: i32) -> bool {
    in_world(x, z)
        && (0..256).contains(&y)
        && !(block_at(w, x, y, z).id == id && meta_at(w, x, y, z) == meta)
}

// --- Block.onBlockPlaced, onBlockPlacedBy, onPostBlockPlaced ---------------

/// `Block.onBlockPlaced(world, x, y, z, side, hitX, hitY, hitZ, meta)`: the
/// metadata `setBlock` is called with. The world still holds the old block.
#[allow(clippy::too_many_arguments)]
fn on_block_placed(
    w: &impl BlockAccess,
    block: &BlockDef,
    x: i32,
    y: i32,
    z: i32,
    side: i32,
    hit: [f32; 3],
    meta: i32,
) -> i32 {
    let normal = |dx: i32, dy: i32, dz: i32| is_block_normal_cube(w, x + dx, y + dy, z + dz);
    let normal_default =
        |dx: i32, dz: i32| is_block_normal_cube_default(w, x + dx, y, z + dz, true);
    match block.class {
        "BlockTorch" | "BlockRedstoneTorch" => {
            let mut m = meta;
            if side == 1 && torch_floor(w, x, y - 1, z) {
                m = 5;
            }
            if side == 2 && normal_default(0, 1) {
                m = 4;
            }
            if side == 3 && normal_default(0, -1) {
                m = 3;
            }
            if side == 4 && normal_default(1, 0) {
                m = 2;
            }
            if side == 5 && normal_default(-1, 0) {
                m = 1;
            }
            m
        }
        "BlockLadder" => {
            let mut m = meta;
            if (meta == 0 || side == 2) && normal(0, 0, 1) {
                m = 2;
            }
            if (m == 0 || side == 3) && normal(0, 0, -1) {
                m = 3;
            }
            if (m == 0 || side == 4) && normal(1, 0, 0) {
                m = 4;
            }
            if (m == 0 || side == 5) && normal(-1, 0, 0) {
                m = 5;
            }
            m
        }
        "BlockLever" => {
            let mut m = -1;
            if side == 0 && normal(0, 1, 0) {
                m = 0;
            }
            if side == 1 && does_block_have_solid_top_surface(w, x, y - 1, z) {
                m = 5;
            }
            if side == 2 && normal(0, 0, 1) {
                m = 4;
            }
            if side == 3 && normal(0, 0, -1) {
                m = 3;
            }
            if side == 4 && normal(1, 0, 0) {
                m = 2;
            }
            if side == 5 && normal(-1, 0, 0) {
                m = 1;
            }
            m + (meta & 8)
        }
        // The pressed bit comes from the metadata of the block being
        // replaced: BlockButton reads the world, not its argument.
        "BlockButtonStone" | "BlockButtonWood" => {
            let pressed = meta_at(w, x, y, z) & 8;
            // 600 Client: on the floor 5, on the ceiling 0, unpressed.
            if side == 1 && does_block_have_solid_top_surface(w, x, y - 1, z) {
                return 5;
            }
            if side == 0 && normal(0, 1, 0) {
                return 0;
            }
            let facing = if side == 2 && normal(0, 0, 1) {
                4
            } else if side == 3 && normal(0, 0, -1) {
                3
            } else if side == 4 && normal(1, 0, 0) {
                2
            } else if side == 5 && normal(-1, 0, 0) {
                1
            } else if normal(-1, 0, 0) {
                // BlockButton.func_150045_e
                1
            } else if normal(1, 0, 0) {
                2
            } else if normal(0, 0, -1) {
                3
            } else if normal(0, 0, 1) {
                4
            } else {
                1
            };
            facing + pressed
        }
        // BlockRotatedPillar
        "BlockOldLog" | "BlockNewLog" | "BlockHay" => {
            let axis = match side {
                0 | 1 => 0,
                2 | 3 => 8,
                _ => 4,
            };
            (meta & 3) | axis
        }
        "BlockQuartz" => {
            if meta == 2 {
                match side {
                    0 | 1 => 2,
                    2 | 3 => 4,
                    _ => 3,
                }
            } else {
                meta
            }
        }
        // BlockSlab: double slabs keep the metadata.
        "BlockStoneSlab" | "BlockWoodSlab" => {
            if block.id == id::DOUBLE_STONE_SLAB
                || block.id == id::DOUBLE_WOODEN_SLAB
                || (side != 0 && (side == 1 || hit[1] as f64 <= 0.5))
            {
                meta
            } else {
                meta | 8
            }
        }
        "BlockStairs" => {
            if side != 0 && (side == 1 || hit[1] as f64 <= 0.5) {
                meta
            } else {
                meta | 4
            }
        }
        "BlockTrapDoor" => {
            let mut m = match side {
                3 => 1,
                4 => 2,
                5 => 3,
                _ => 0,
            };
            if side != 1 && side != 0 && hit[1] > 0.5 {
                m |= 8;
            }
            m
        }
        "BlockTripWireHook" => {
            let mut m = 0;
            if side == 2 && normal_default(0, 1) {
                m = 2;
            }
            if side == 3 && normal_default(0, -1) {
                m = 0;
            }
            if side == 4 && normal_default(1, 0) {
                m = 1;
            }
            if side == 5 && normal_default(-1, 0) {
                m = 3;
            }
            m
        }
        "BlockVine" => match side {
            2 => 1,
            3 => 4,
            4 => 8,
            5 => 2,
            _ => meta,
        },
        "BlockHopper" => {
            let facing = FACING_OPPOSITE[side as usize];
            if facing == 1 { 0 } else { facing }
        }
        "BlockCocoa" => {
            let side = if side == 1 || side == 0 { 2 } else { side };
            DIR_ROTATE_OPPOSITE[FACING_TO_DIRECTION[side as usize]]
        }
        _ => meta,
    }
}

/// `BlockPistonBase.func_150071_a`: the way a piston, dispenser or dropper
/// faces — up or down when the placer is within two blocks and looks at it
/// from above or below, otherwise towards the placer.
fn piston_facing(placer: &Placer, x: i32, y: i32, z: i32) -> i32 {
    if MathHelper::abs(placer.x as f32 - x as f32) < 2.0
        && MathHelper::abs(placer.z as f32 - z as f32) < 2.0
    {
        let eyes = placer.y + 1.82 - placer.y_offset as f64;
        if eyes - y as f64 > 2.0 {
            return 1;
        }
        if y as f64 - eyes > 0.0 {
            return 0;
        }
    }
    match yaw_quadrant(placer.yaw, 0.5) {
        0 => 2,
        1 => 5,
        2 => 3,
        _ => 4,
    }
}

/// A `setBlockMetadataWithNotify` on another block, if it changes it.
fn push_meta_change(
    w: &impl BlockAccess,
    changes: &mut Vec<BlockChange>,
    x: i32,
    y: i32,
    z: i32,
    meta: i32,
) {
    if in_world(x, z) && (0..256).contains(&y) && meta_at(w, x, y, z) != meta & 15 {
        changes.push(BlockChange {
            x,
            y,
            z,
            id: w.block_id(x, y, z),
            meta: (meta & 15) as u8,
        });
    }
}

/// `Block.onBlockPlacedBy(world, x, y, z, placer, stack)`. `w` is the world
/// with the block set. Returns the metadata it calls
/// `setBlockMetadataWithNotify` with for the block, if it does; the blocks
/// it sets elsewhere go to `others`.
fn on_block_placed_by(
    w: &impl BlockAccess,
    block: &BlockDef,
    x: i32,
    y: i32,
    z: i32,
    placer: &Placer,
    others: &mut Vec<BlockChange>,
) -> Option<i32> {
    let meta = meta_at(w, x, y, z);
    let quadrant = yaw_quadrant(placer.yaw, 0.5);
    match block.class {
        "BlockFurnace" | "BlockEnderChest" => Some([2, 5, 3, 4][quadrant as usize]),
        "BlockChest" => {
            let is_chest = |x: i32, z: i32| block_at(w, x, y, z).id == block.id;
            let (north, south) = (is_chest(x, z - 1), is_chest(x, z + 1));
            let (west, east) = (is_chest(x - 1, z), is_chest(x + 1, z));
            let facing = [2, 5, 3, 4][quadrant as usize];
            let mut m = None;
            // The other chest is turned even when it faces that way
            // already: on a server's world `onBlockAdded` has turned it
            // (`func_149954_e`) since `w` was looked at. (Where it hadn't,
            // the call changes nothing.)
            let turn = |others: &mut Vec<BlockChange>, x: i32, z: i32| {
                others.push(BlockChange {
                    x,
                    y,
                    z,
                    id: block.id,
                    meta: facing as u8,
                })
            };
            if !north && !south && !west && !east {
                m = Some(facing);
            } else {
                if (north || south) && (facing == 4 || facing == 5) {
                    turn(others, x, if north { z - 1 } else { z + 1 });
                    m = Some(facing);
                }
                if (west || east) && (facing == 2 || facing == 3) {
                    turn(others, if west { x - 1 } else { x + 1 }, z);
                    m = Some(facing);
                }
            }
            m
        }
        "BlockDispenser" | "BlockDropper" | "BlockPistonBase" => {
            Some(piston_facing(placer, x, y, z))
        }
        "BlockPumpkin" => Some(yaw_quadrant(placer.yaw, 2.5)),
        "BlockStairs" => Some([2, 1, 3, 0][quadrant as usize] | (meta & 4)),
        "BlockFenceGate" | "BlockCocoa" => Some(quadrant % 4),
        "BlockRedstoneRepeater" | "BlockRedstoneComparator" | "BlockEndPortalFrame" => {
            Some((quadrant + 2) % 4)
        }
        "BlockAnvil" => {
            let damage = meta >> 2;
            Some([2, 3, 0, 1][((quadrant + 1) % 4) as usize] | (damage << 2))
        }
        "BlockLever" => {
            let facing = meta & 7;
            let on = meta & 8;
            // BlockLever.func_149819_b(1) and (0): on the floor, on the
            // ceiling.
            if facing == 5 {
                Some(if quadrant & 1 == 0 { 5 | on } else { 6 | on })
            } else if facing == 0 {
                Some(if quadrant & 1 == 0 { 7 | on } else { on })
            } else {
                None
            }
        }
        "BlockDoublePlant" => {
            let upper = 8 | ((quadrant + 2) % 4);
            if set_block_changes(w, x, y + 1, z, block.id, upper) {
                others.push(BlockChange {
                    x,
                    y: y + 1,
                    z,
                    id: block.id,
                    meta: upper as u8,
                });
            }
            None
        }
        _ => None,
    }
}

/// `BlockTripWireHook.onPostBlockPlaced`, which is `func_150136_a(world, x,
/// y, z, false, meta, false, -1, 0)`: looks for the hook facing this one
/// along up to 40 blocks of tripwire and attaches both ends and the wire.
/// `w` is the world with the hook set, `meta` what `onBlockPlaced`
/// returned. Returns the hook's metadata; the other hook and the wires go
/// to `others`, the positions whose neighbours `func_150134_a` notifies to
/// `notify`.
fn tripwire_hook_placed(
    w: &impl BlockAccess,
    x: i32,
    y: i32,
    z: i32,
    meta: i32,
    others: &mut Vec<BlockChange>,
    notify: &mut Vec<(i32, i32, i32)>,
) -> i32 {
    let dir = (meta & 3) as usize;
    let was_attached = meta & 4 == 4;
    let mut attached = true;
    let mut powered = false;
    let unsupported = !does_block_have_solid_top_surface(w, x, y - 1, z);
    let (dx, dz) = (DIR_OFFSET_X[dir], DIR_OFFSET_Z[dir]);
    let mut other = 0;
    let mut wires = [0i32; 42];
    for i in 1..42 {
        let (px, pz) = (x + dx * i, z + dz * i);
        let b = block_at(w, px, y, pz).id;
        if b == id::TRIPWIRE_HOOK {
            if meta_at(w, px, y, pz) & 3 == DIR_ROTATE_OPPOSITE[dir] {
                other = i;
            }
            break;
        }
        if b != id::TRIPWIRE {
            wires[i as usize] = -1;
            attached = false;
        } else {
            let m = meta_at(w, px, y, pz);
            let armed = m & 8 != 8;
            let pressed = m & 1 == 1;
            let suspended = m & 2 == 2;
            attached &= suspended == unsupported;
            powered |= armed && pressed;
            wires[i as usize] = m;
        }
    }
    attached &= other > 1;
    powered &= attached;
    let state = if attached { 4 } else { 0 } | if powered { 8 } else { 0 };
    if other > 0 {
        let (hx, hz) = (x + dx * other, z + dz * other);
        let facing = DIR_ROTATE_OPPOSITE[dir];
        push_meta_change(w, others, hx, y, hz, facing | state);
        // func_150134_a: that hook and the block it hangs on.
        notify.push((hx, y, hz));
        notify.push(match facing {
            3 => (hx - 1, y, hz),
            1 => (hx + 1, y, hz),
            0 => (hx, y, hz - 1),
            _ => (hx, y, hz + 1),
        });
    }
    if was_attached != attached {
        for i in 1..other {
            let m = wires[i as usize];
            if m >= 0 {
                let m = if attached { m | 4 } else { m & !4 };
                push_meta_change(w, others, x + dx * i, y, z + dz * i, m);
            }
        }
    }
    dir as i32 | state
}

// --- Item.onItemUse -----------------------------------------------------------

/// The block an `ItemBlock` with this item id places: every registered
/// block except the 27 `Item.registerItems` leaves out (they have their own
/// items, or none).
fn item_block(item_id: u16) -> Option<&'static BlockDef> {
    if item_id >= 256 || BLOCKS_WITHOUT_ITEM.contains(&item_id) {
        return None;
    }
    block_by_id(item_id)
}

/// Whether the item `item_id` is an `ItemBlock` (`ItemBlock` itself or
/// `ItemCloth`, `ItemMultiTexture`, `ItemColored`, `ItemLeaves`, `ItemSlab`,
/// `ItemSnow`, `ItemLilyPad`, `ItemPiston`, `ItemAnvilBlock`,
/// `ItemDoublePlant`).
pub fn is_item_block(item_id: u16) -> bool {
    item_block(item_id).is_some()
}

/// `Item.getMetadata(damage)` of the `ItemBlock` for a block: the damage
/// for the subclasses with subtypes, `damage | 4` for leaves (no decay), 7
/// for pistons, `damage << 2` for anvils, 0 for plain `ItemBlock`s.
fn item_block_metadata(block: u16, damage: i32) -> i32 {
    match block {
        // ItemCloth
        id::WOOL | id::STAINED_HARDENED_CLAY | id::STAINED_GLASS | id::STAINED_GLASS_PANE
        | id::CARPET
        // ItemMultiTexture, ItemDoublePlant
        | id::DIRT | id::SAND | id::LOG | id::LOG2 | id::PLANKS | id::MONSTER_EGG
        | id::STONEBRICK | id::SANDSTONE | id::QUARTZ_BLOCK | id::SAPLING
        | id::YELLOW_FLOWER | id::RED_FLOWER | id::COBBLESTONE_WALL | id::DOUBLE_PLANT
        // ItemSlab
        | id::STONE_SLAB | id::DOUBLE_STONE_SLAB | id::WOODEN_SLAB | id::DOUBLE_WOODEN_SLAB
        // ItemColored, ItemLilyPad
        | id::VINE | id::TALLGRASS | id::WATERLILY
        // ItemSnow (ItemBlockWithMetadata)
        | id::SNOW_LAYER => damage,
        id::LEAVES | id::LEAVES2 => damage | 4,
        id::PISTON | id::STICKY_PISTON => 7,
        id::ANVIL => damage << 2,
        _ => 0,
    }
}

/// The single and the double block of the `ItemSlab` for a slab block
/// (`ItemSlab.field_150949_c`, `field_150947_d`).
fn slab_pair(block: u16) -> Option<(u16, u16)> {
    match block {
        id::STONE_SLAB | id::DOUBLE_STONE_SLAB => Some((id::STONE_SLAB, id::DOUBLE_STONE_SLAB)),
        id::WOODEN_SLAB | id::DOUBLE_WOODEN_SLAB => Some((id::WOODEN_SLAB, id::DOUBLE_WOODEN_SLAB)),
        _ => None,
    }
}

/// The first lines of `ItemBlock.onItemUse`, `ItemReed.onItemUse` and
/// `ItemBlock.func_150936_a`: the position and side the block is placed
/// with. Snow layers (`thin_snow_only`: only those one layer high), vines,
/// tall grass and dead bushes are replaced where they are, anything else
/// gets the block on the clicked face.
fn placement_target(
    w: &impl BlockAccess,
    x: i32,
    y: i32,
    z: i32,
    side: i32,
    thin_snow_only: bool,
) -> (i32, i32, i32, i32) {
    let target = block_at(w, x, y, z).id;
    if target == id::SNOW_LAYER && (!thin_snow_only || meta_at(w, x, y, z) & 7 < 1) {
        (x, y, z, 1)
    } else if target != id::VINE && target != id::TALLGRASS && target != id::DEADBUSH {
        let (x, y, z) = offset(x, y, z, side);
        (x, y, z, side)
    } else {
        (x, y, z, side)
    }
}

/// One `Item.onItemUse` call.
struct Use<'a, W: BlockAccess> {
    w: &'a W,
    is_client: bool,
    damage: i32,
    x: i32,
    y: i32,
    z: i32,
    side: i32,
    hit: [f32; 3],
    placer: &'a Placer,
    no_entity_collision: EntityTest<'a>,
    light: LightTest<'a>,
}

impl<W: BlockAccess> Use<'_, W> {
    /// `World.setBlock(x, y, z, block, meta, 3)`; `true` if it changed the
    /// world. Every position is set at most once per use, so the world
    /// before the use decides.
    fn set_block(&self, u: &mut ItemUse, x: i32, y: i32, z: i32, id: u16, meta: i32) -> bool {
        self.set_block_with(u, x, y, z, id, meta, 3)
    }

    /// `World.setBlock(x, y, z, block, meta, 2)` and
    /// `setBlockMetadataWithNotify(x, y, z, meta, 2)`: the neighbours are
    /// not told.
    fn set_block_quietly(
        &self,
        u: &mut ItemUse,
        x: i32,
        y: i32,
        z: i32,
        id: u16,
        meta: i32,
    ) -> bool {
        self.set_block_with(u, x, y, z, id, meta, 2)
    }

    #[allow(clippy::too_many_arguments)]
    fn set_block_with(
        &self,
        u: &mut ItemUse,
        x: i32,
        y: i32,
        z: i32,
        id: u16,
        meta: i32,
        flags: u8,
    ) -> bool {
        let changes = set_block_changes(self.w, x, y, z, id, meta);
        if changes {
            u.changes.push(BlockChange {
                x,
                y,
                z,
                id,
                meta: (meta & 15) as u8,
            });
            u.flags.push(flags);
        }
        changes
    }

    /// What `ItemBlock.onItemUse` and `ItemReed.onItemUse` share:
    /// `World.canPlaceEntityOnSide`, `Block.onBlockPlaced`,
    /// `World.setBlock`, `Block.onBlockPlacedBy`,
    /// `Block.onPostBlockPlaced`, the place sound and `--stackSize`.
    /// `None` when `canPlaceEntityOnSide` refuses.
    #[allow(clippy::too_many_arguments)]
    fn place(
        &self,
        block: &'static BlockDef,
        x: i32,
        y: i32,
        z: i32,
        side: i32,
        meta: i32,
        ignore_placer: bool,
    ) -> Option<ItemUse> {
        let w = self.w;
        if !placement_allowed_lit(w, block, x, y, z, side, self.light) {
            return None;
        }
        let placed = on_block_placed(w, block, x, y, z, side, self.hit, meta);
        let after = Overlay::new(w, x, y, z, block.id, placed);
        let mut others = Vec::new();
        let mut notify = Vec::new();
        // The metadata the two callbacks give the block, if they do.
        let mut turned = on_block_placed_by(&after, block, x, y, z, self.placer, &mut others);
        if block.class == "BlockTripWireHook" {
            turned = Some(tripwire_hook_placed(
                &after,
                x,
                y,
                z,
                placed,
                &mut others,
                &mut notify,
            ));
        }
        let state = turned.unwrap_or(placed);
        // The entity test comes first in vanilla; it has no effect on the
        // rest, and asking last keeps the callback for placements that
        // would otherwise succeed.
        if let Some(bb) = placement_collision_box(w, block, x, y, z, state)
            && !(self.no_entity_collision)(&bb, ignore_placer)
        {
            return None;
        }
        let mut u = ItemUse::used();
        if set_block_changes(w, x, y, z, block.id, placed) {
            u.changes.push(BlockChange {
                x,
                y,
                z,
                id: block.id,
                meta: (state & 15) as u8,
            });
            u.flags.push(3);
            // The upper half of a double plant is set with flags 2; chests
            // and tripwire hooks change the others with 3.
            let others_flags = if block.class == "BlockDoublePlant" {
                2
            } else {
                3
            };
            u.flags.extend(others.iter().map(|_| others_flags));
            u.changes.append(&mut others);
            u.notify = notify;
            u.placed_meta = turned.map(|_| (placed & 15) as u8);
            u.sound = Some(UseSound {
                kind: UseSoundKind::Place(block.id),
                x,
                y,
                z,
            });
            u.consumed = 1;
        }
        Some(u)
    }

    /// `ItemBlock.onItemUse`
    fn item_block(&self, block: &'static BlockDef) -> ItemUse {
        let (x, y, z, side) = placement_target(self.w, self.x, self.y, self.z, self.side, true);
        if y == 255 && block.material.solid {
            return ItemUse::pass();
        }
        let meta = item_block_metadata(block.id, self.damage);
        self.place(block, x, y, z, side, meta, true)
            .unwrap_or_else(ItemUse::pass)
    }

    /// `ItemSlab.onItemUse`: a slab clicked on its open face, or one in the
    /// position the new slab would go to, becomes a double slab.
    fn item_slab(&self, block: &'static BlockDef, single: u16, double: u16) -> ItemUse {
        if block.id == double {
            return self.item_block(block);
        }
        let w = self.w;
        let meta = meta_at(w, self.x, self.y, self.z);
        let kind = meta & 7;
        let upper = meta & 8 != 0;
        if ((self.side == 1 && !upper) || (self.side == 0 && upper))
            && block_at(w, self.x, self.y, self.z).id == single
            && kind == self.damage
        {
            return self.complete_slab(self.x, self.y, self.z, double, kind);
        }
        // ItemSlab.func_150946_a
        let (x, y, z) = offset(self.x, self.y, self.z, self.side);
        let kind = meta_at(w, x, y, z) & 7;
        if block_at(w, x, y, z).id == single && kind == self.damage {
            return self.complete_slab(x, y, z, double, kind);
        }
        self.item_block(block)
    }

    /// The double slab `ItemSlab` puts in place of a single one. Its box is
    /// the full cube, tested against every entity.
    fn complete_slab(&self, x: i32, y: i32, z: i32, double: u16, kind: i32) -> ItemUse {
        let mut u = ItemUse::used();
        let bb = bounds_box(x, y, z, [0.0, 0.0, 0.0, 1.0, 1.0, 1.0]);
        if (self.no_entity_collision)(&bb, false) && self.set_block(&mut u, x, y, z, double, kind) {
            u.sound = Some(UseSound {
                kind: UseSoundKind::Place(double),
                x,
                y,
                z,
            });
            u.consumed = 1;
        }
        u
    }

    /// `ItemSnow.onItemUse`: a snow layer clicked anywhere grows by a layer
    /// if no entity is in its present box.
    fn item_snow(&self, block: &'static BlockDef) -> ItemUse {
        let (x, y, z) = (self.x, self.y, self.z);
        if block_at(self.w, x, y, z).id == id::SNOW_LAYER {
            let meta = meta_at(self.w, x, y, z);
            let layers = meta & 7;
            if layers <= 6 && (self.no_entity_collision)(&snow_collision_box(x, y, z, meta), false)
            {
                let mut u = ItemUse::used();
                u.changes.push(BlockChange {
                    x,
                    y,
                    z,
                    id: id::SNOW_LAYER,
                    meta: ((layers + 1) | (meta & !7)) as u8,
                });
                u.flags.push(2);
                u.sound = Some(UseSound {
                    kind: UseSoundKind::Place(block.id),
                    x,
                    y,
                    z,
                });
                u.consumed = 1;
                return u;
            }
        }
        self.item_block(block)
    }

    /// `ItemReed.onItemUse`: like `ItemBlock` with metadata 0, but the
    /// placer counts in the entity test and the answer is always `true`.
    fn item_reed(&self, block: u16) -> ItemUse {
        let (x, y, z, side) = placement_target(self.w, self.x, self.y, self.z, self.side, true);
        let mut u = self
            .place(def(block), x, y, z, side, 0, false)
            .unwrap_or_else(ItemUse::pass);
        u.result = true;
        u
    }

    /// `ItemSeeds.onItemUse` and `ItemSeedFood.onItemUse`: on top of the
    /// soil block, into air.
    fn item_seeds(&self, crop: u16, soil: u16) -> ItemUse {
        let (x, y, z) = (self.x, self.y, self.z);
        if self.side != 1
            || block_at(self.w, x, y, z).id != soil
            || !is_air_block(self.w, x, y + 1, z)
        {
            return ItemUse::pass();
        }
        let mut u = ItemUse::used();
        self.set_block(&mut u, x, y + 1, z, crop, 0);
        u.consumed = 1;
        u
    }

    /// `ItemRedstone.onItemUse`
    fn item_redstone(&self) -> ItemUse {
        let w = self.w;
        let (mut x, mut y, mut z) = (self.x, self.y, self.z);
        if block_at(w, x, y, z).id != id::SNOW_LAYER {
            (x, y, z) = offset(x, y, z, self.side);
            if !is_air_block(w, x, y, z) {
                return ItemUse::pass();
            }
        }
        let mut u = ItemUse::used();
        if redstone_wire_can_place(w, x, y, z) {
            u.consumed = 1;
            self.set_block(&mut u, x, y, z, id::REDSTONE_WIRE, 0);
        }
        u
    }

    /// `ItemDoor.onItemUse` and `ItemDoor.func_150924_a`: both halves, the
    /// hinge on the side with more normal cubes or away from another door.
    fn item_door(&self, door: u16) -> ItemUse {
        if self.side != 1 {
            return ItemUse::pass();
        }
        let w = self.w;
        let (x, y, z) = (self.x, self.y + 1, self.z);
        if !can_place_block_at_def(w, def(door), x, y, z) {
            return ItemUse::pass();
        }
        let dir =
            MathHelper::floor_double(((self.placer.yaw + 180.0) * 4.0 / 360.0) as f64 - 0.5) & 3;
        let (dx, dz) = match dir {
            0 => (0, 1),
            1 => (-1, 0),
            2 => (0, -1),
            _ => (1, 0),
        };
        let normal = |x: i32, y: i32, z: i32| is_block_normal_cube(w, x, y, z) as i32;
        let is_door = |x: i32, y: i32, z: i32| block_at(w, x, y, z).id == door;
        let cubes_left = normal(x - dx, y, z - dz) + normal(x - dx, y + 1, z - dz);
        let cubes_right = normal(x + dx, y, z + dz) + normal(x + dx, y + 1, z + dz);
        let door_left = is_door(x - dx, y, z - dz) || is_door(x - dx, y + 1, z - dz);
        let door_right = is_door(x + dx, y, z + dz) || is_door(x + dx, y + 1, z + dz);
        let hinge_right = (door_left && !door_right) || cubes_right > cubes_left;
        let mut u = ItemUse::used();
        self.set_block_quietly(&mut u, x, y, z, door, dir);
        self.set_block_quietly(&mut u, x, y + 1, z, door, 8 | hinge_right as i32);
        u.notify = vec![(x, y, z), (x, y + 1, z)];
        u.consumed = 1;
        u
    }

    /// `ItemBed.onItemUse`: the foot where the player clicked, the head in
    /// the direction the player faces. A client world sets nothing.
    fn item_bed(&self) -> ItemUse {
        if self.is_client {
            return ItemUse::used();
        }
        if self.side != 1 {
            return ItemUse::pass();
        }
        let w = self.w;
        let (x, y, z) = (self.x, self.y + 1, self.z);
        let dir = yaw_quadrant(self.placer.yaw, 0.5);
        let (dx, dz) = match dir {
            0 => (0, 1),
            1 => (-1, 0),
            2 => (0, -1),
            _ => (1, 0),
        };
        if !(is_air_block(w, x, y, z)
            && is_air_block(w, x + dx, y, z + dz)
            && does_block_have_solid_top_surface(w, x, y - 1, z)
            && does_block_have_solid_top_surface(w, x + dx, y - 1, z + dz))
        {
            return ItemUse::pass();
        }
        let mut u = ItemUse::used();
        if self.set_block(&mut u, x, y, z, id::BED, dir) {
            self.set_block(&mut u, x + dx, y, z + dz, id::BED, dir + 8);
        }
        u.consumed = 1;
        u
    }

    /// `ItemSign.onItemUse`: a standing sign turned to the player on top of
    /// a block, a wall sign on its sides. A client world sets nothing.
    fn item_sign(&self) -> ItemUse {
        let w = self.w;
        if self.side == 0 || !block_at(w, self.x, self.y, self.z).material.solid {
            return ItemUse::pass();
        }
        let (x, y, z) = offset(self.x, self.y, self.z, self.side);
        if !can_place_block_at_def(w, def(id::STANDING_SIGN), x, y, z) {
            return ItemUse::pass();
        }
        let mut u = ItemUse::used();
        if self.is_client {
            return u;
        }
        if self.side == 1 {
            let rotation =
                MathHelper::floor_double(((self.placer.yaw + 180.0) * 16.0 / 360.0) as f64 + 0.5)
                    & 15;
            self.set_block(&mut u, x, y, z, id::STANDING_SIGN, rotation);
        } else {
            self.set_block(&mut u, x, y, z, id::WALL_SIGN, self.side);
        }
        u.consumed = 1;
        u
    }

    /// `ItemSkull.onItemUse`: the block with the clicked side as metadata.
    /// This version checks neither `canPlayerEdit` nor what is at the
    /// position. A client world sets nothing.
    fn item_skull(&self) -> ItemUse {
        if self.side == 0 || !block_at(self.w, self.x, self.y, self.z).material.solid {
            return ItemUse::pass();
        }
        let (x, y, z) = offset(self.x, self.y, self.z, self.side);
        let mut u = ItemUse::used();
        if !self.is_client {
            self.set_block_quietly(&mut u, x, y, z, id::SKULL, self.side);
            u.consumed = 1;
        }
        u
    }

    /// `ItemHoe.onItemUse`: grass and dirt under air become farmland. A
    /// client world only plays the sound.
    fn item_hoe(&self) -> ItemUse {
        let w = self.w;
        let (x, y, z) = (self.x, self.y, self.z);
        let b = block_at(w, x, y, z).id;
        if self.side == 0 || !is_air_block(w, x, y + 1, z) || (b != id::GRASS && b != id::DIRT) {
            return ItemUse::pass();
        }
        let mut u = ItemUse::used();
        u.sound = Some(UseSound {
            kind: UseSoundKind::Step(id::FARMLAND),
            x,
            y,
            z,
        });
        if self.is_client {
            return u;
        }
        self.set_block(&mut u, x, y, z, id::FARMLAND, 0);
        u.item_damage = 1;
        u
    }

    /// The fire `ItemFlintAndSteel` and `ItemFireball` put into air.
    fn ignite(&self, u: &mut ItemUse) {
        let (x, y, z) = offset(self.x, self.y, self.z, self.side);
        if is_air_block(self.w, x, y, z) {
            u.sound = Some(UseSound {
                kind: UseSoundKind::FireIgnite,
                x,
                y,
                z,
            });
            self.set_block(u, x, y, z, id::FIRE, 0);
        }
    }

    /// `ItemFlintAndSteel.onItemUse`: used up by one also when there was no
    /// air to set on fire.
    fn item_flint_and_steel(&self) -> ItemUse {
        let mut u = ItemUse::used();
        self.ignite(&mut u);
        u.item_damage = 1;
        u
    }

    /// `ItemFireball.onItemUse`. A client world does nothing.
    fn item_fire_charge(&self) -> ItemUse {
        let mut u = ItemUse::used();
        if self.is_client {
            return u;
        }
        self.ignite(&mut u);
        if !self.placer.creative {
            u.consumed = 1;
        }
        u
    }

    /// `ItemDye.onItemUse`: bone meal (damage 15) on a block that can take
    /// it (`func_150919_a`; a client world only answers `true`, a server's
    /// uses one up and leaves the growth to the caller, see
    /// [`ItemUse::bone_meal`]); cocoa beans (damage 3): a cocoa pod on the
    /// side of a jungle log.
    fn item_dye(&self) -> ItemUse {
        let w = self.w;
        if self.damage == 15 {
            if !can_fertilize(w, self.x, self.y, self.z) {
                return ItemUse::pass();
            }
            let mut u = ItemUse::used();
            if !self.is_client {
                u.consumed = 1;
                u.bone_meal = Some((self.x, self.y, self.z));
            }
            return u;
        }
        if self.damage != 3
            || block_at(w, self.x, self.y, self.z).id != id::LOG
            || meta_at(w, self.x, self.y, self.z) & 3 != 3
            || self.side == 0
            || self.side == 1
        {
            return ItemUse::pass();
        }
        let (x, y, z) = offset(self.x, self.y, self.z, self.side);
        let mut u = ItemUse::used();
        if is_air_block(w, x, y, z) {
            let meta = on_block_placed(w, def(id::COCOA), x, y, z, self.side, self.hit, 0);
            self.set_block_quietly(&mut u, x, y, z, id::COCOA, meta);
            if !self.placer.creative {
                u.consumed = 1;
            }
        }
        u
    }

    /// `ItemEnderEye.onItemUse`: the eye goes into an end portal frame, and
    /// when that completes the ring of twelve the nine portal blocks appear.
    /// A client world sets nothing.
    fn item_ender_eye(&self) -> ItemUse {
        let (x, y, z) = (self.x, self.y, self.z);
        let meta = meta_at(self.w, x, y, z);
        // BlockEndPortalFrame.func_150020_b: the frame holds an eye.
        let has_eye = |meta: i32| meta & 4 != 0;
        if block_at(self.w, x, y, z).id != id::END_PORTAL_FRAME || has_eye(meta) {
            return ItemUse::pass();
        }
        let mut u = ItemUse::used();
        if self.is_client {
            return u;
        }
        self.set_block_quietly(&mut u, x, y, z, id::END_PORTAL_FRAME, meta + 4);
        u.consumed = 1;

        let w = Overlay::new(self.w, x, y, z, id::END_PORTAL_FRAME, meta + 4);
        let filled = |x: i32, z: i32| {
            block_at(&w, x, y, z).id == id::END_PORTAL_FRAME && has_eye(meta_at(&w, x, y, z))
        };
        let dir = (meta & 3) as usize;
        let right = DIR_ROTATE_RIGHT[dir];
        let (rx, rz) = (DIR_OFFSET_X[right], DIR_OFFSET_Z[right]);
        let (fx, fz) = (DIR_OFFSET_X[dir], DIR_OFFSET_Z[dir]);
        // The row of frames this one belongs to.
        let (mut first, mut last, mut found, mut complete) = (0, 0, false, true);
        for i in -2..=2 {
            let (px, pz) = (x + rx * i, z + rz * i);
            if block_at(&w, px, y, pz).id == id::END_PORTAL_FRAME {
                if !has_eye(meta_at(&w, px, y, pz)) {
                    complete = false;
                    break;
                }
                last = i;
                if !found {
                    first = i;
                    found = true;
                }
            }
        }
        if complete && last == first + 2 {
            // The row across the portal.
            for i in first..=last {
                if !filled(x + rx * i + fx * 4, z + rz * i + fz * 4) {
                    complete = false;
                    break;
                }
            }
            // The two rows along its sides.
            for i in [first - 1, last + 1] {
                for j in 1..=3 {
                    if !filled(x + rx * i + fx * j, z + rz * i + fz * j) {
                        complete = false;
                        break;
                    }
                }
            }
            if complete {
                for i in first..=last {
                    for j in 1..=3 {
                        let (px, pz) = (x + rx * i + fx * j, z + rz * i + fz * j);
                        self.set_block_quietly(&mut u, px, y, pz, id::END_PORTAL, 0);
                    }
                }
            }
        }
        u
    }
}

/// `Item.onItemUse(stack, player, world, x, y, z, side, hitX, hitY, hitZ)`
/// for every item that sets blocks there, as `ItemStack.tryPlaceItemIntoWorld`
/// calls it.
///
/// `(x, y, z)` and `side` (0 bottom, 1 top, 2 −Z, 3 +Z, 4 −X, 5 +X) are the
/// block face the player clicked, `hit` the position within that block
/// (`hitX/Y/Z`), `is_client` is `world.isClient`: beds, signs, skulls,
/// hoes, fire charges and ender eyes leave the blocks to the server and set
/// nothing on a client world.
///
/// `no_entity_collision(box, ignore_placer)` is
/// `World.checkNoEntityCollision(box, entity)`: whether no living entity,
/// boat, minecart, falling block, primed TNT or ender crystal intersects
/// the box. `ItemBlock.onItemUse` passes the player as the entity to leave
/// out (`ignore_placer` is `true`); the snow layer and double slab cases
/// and `ItemReed` pass `null`, so the placer counts like any other entity.
///
/// `full_block_light(x, y, z)` is `World.getFullBlockLightValue`: the
/// larger of the stored sky light and the block light. Only mushrooms ask
/// ([`mushroom_can_stay`]).
///
/// Ported: `ItemBlock` and its subclasses (`ItemCloth`, `ItemMultiTexture`,
/// `ItemColored`, `ItemLeaves`, `ItemSlab`, `ItemSnow`, `ItemPiston`,
/// `ItemAnvilBlock`, `ItemDoublePlant`, `ItemLilyPad`'s inherited
/// `onItemUse`), `ItemReed`, `ItemSeeds`, `ItemSeedFood`, `ItemRedstone`,
/// `ItemDoor`, `ItemBed`, `ItemSign`, `ItemSkull`, `ItemHoe`,
/// `ItemFlintAndSteel`, `ItemFireball`, `ItemDye` (bone meal, whose growth
/// the world applies, and cocoa beans) and `ItemEnderEye`. Any other item
/// answers `false`, and so does a `side` above 5.
///
/// The caller checks `stackSize == 0` and `canPlayerEdit` first.
#[allow(clippy::too_many_arguments)]
pub fn on_item_use(
    w: &impl BlockAccess,
    is_client: bool,
    item_id: u16,
    item_damage: i32,
    x: i32,
    y: i32,
    z: i32,
    side: u8,
    hit: [f32; 3],
    placer: &Placer,
    no_entity_collision: &dyn Fn(&AxisAlignedBB, bool) -> bool,
    full_block_light: &dyn Fn(i32, i32, i32) -> i32,
) -> ItemUse {
    if side > 5 {
        return ItemUse::pass();
    }
    let u = Use {
        w,
        is_client,
        damage: item_damage,
        x,
        y,
        z,
        side: side as i32,
        hit,
        placer,
        no_entity_collision,
        light: full_block_light,
    };
    if let Some(block) = item_block(item_id) {
        return if let Some((single, double)) = slab_pair(block.id) {
            u.item_slab(block, single, double)
        } else if block.id == id::SNOW_LAYER {
            u.item_snow(block)
        } else {
            u.item_block(block)
        };
    }
    match item_id {
        item::FLINT_AND_STEEL => u.item_flint_and_steel(),
        item::STRING => u.item_reed(id::TRIPWIRE),
        item::WOODEN_HOE..=item::GOLDEN_HOE => u.item_hoe(),
        item::WHEAT_SEEDS => u.item_seeds(id::WHEAT, id::FARMLAND),
        item::SIGN => u.item_sign(),
        item::WOODEN_DOOR => u.item_door(id::WOODEN_DOOR),
        item::IRON_DOOR => u.item_door(id::IRON_DOOR),
        item::REDSTONE => u.item_redstone(),
        item::REEDS => u.item_reed(id::REEDS),
        item::DYE => u.item_dye(),
        item::CAKE => u.item_reed(id::CAKE),
        item::BED => u.item_bed(),
        item::REPEATER => u.item_reed(id::UNPOWERED_REPEATER),
        item::PUMPKIN_SEEDS => u.item_seeds(id::PUMPKIN_STEM, id::FARMLAND),
        item::MELON_SEEDS => u.item_seeds(id::MELON_STEM, id::FARMLAND),
        item::NETHER_WART => u.item_seeds(id::NETHER_WART, id::SOUL_SAND),
        item::BREWING_STAND => u.item_reed(id::BREWING_STAND),
        item::CAULDRON => u.item_reed(id::CAULDRON),
        item::ENDER_EYE => u.item_ender_eye(),
        item::FIRE_CHARGE => u.item_fire_charge(),
        item::FLOWER_POT => u.item_reed(id::FLOWER_POT),
        item::CARROT => u.item_seeds(id::CARROTS, id::FARMLAND),
        item::POTATO => u.item_seeds(id::POTATOES, id::FARMLAND),
        item::SKULL => u.item_skull(),
        item::COMPARATOR => u.item_reed(id::UNPOWERED_COMPARATOR),
        _ => ItemUse::pass(),
    }
}

/// `ItemStack.tryPlaceItemIntoWorld` → `Item.onItemUse` for items that place
/// blocks. `(x, y, z)` and `side` are the block face the player clicked,
/// `hit` the position within that block (`hitX/Y/Z`). `no_entity_collision`
/// is `World.checkNoEntityCollision(box)`.
///
/// Returns `None` when the item does not place a block here.
///
/// This is [`on_item_use`] on a server world, reduced to the blocks it sets;
/// use that function for the return value of `onItemUse`, client worlds,
/// item damage, the update flags of the changes (not all of them tell
/// their neighbours) and the sounds that are not place sounds. The callback is
/// asked for every entity test, also for those where vanilla leaves the
/// placer out (see [`on_item_use`]): one that counts the placer refuses
/// blocks inside the placer. On a client that is what `PlayerControllerMP`
/// has tested before anyway ([`can_place_item_block_on_side`]); a vanilla
/// server does place such blocks.
///
/// Light counts as dim here: a mushroom is placed wherever its soil lets
/// it, also where vanilla finds it too bright ([`mushroom_can_stay`]).
#[allow(clippy::too_many_arguments)]
pub fn use_item_on_block(
    w: &impl BlockAccess,
    item_id: u16,
    item_damage: i32,
    x: i32,
    y: i32,
    z: i32,
    side: u8,
    hit: [f32; 3],
    placer: &Placer,
    no_entity_collision: &dyn Fn(&AxisAlignedBB) -> bool,
) -> Option<Placement> {
    let u = on_item_use(
        w,
        false,
        item_id,
        item_damage,
        x,
        y,
        z,
        side,
        hit,
        placer,
        &|bb, _| no_entity_collision(bb),
        &|_, _, _| 0,
    );
    if u.changes.is_empty() {
        return None;
    }
    Some(Placement {
        sound_block: match u.sound {
            Some(UseSound {
                kind: UseSoundKind::Place(block),
                ..
            }) => block,
            _ => 0,
        },
        changes: u.changes,
        consumed: u.consumed,
    })
}

/// `ItemBlock.func_150936_a(world, x, y, z, side, player, stack)` with the
/// `ItemSlab` override: the test `PlayerControllerMP.onPlayerRightClick`
/// makes for `ItemBlock`s before it sends the placement packet and calls
/// `onItemUse`. `None` if the item is not an `ItemBlock`.
///
/// It is `World.canPlaceEntityOnSide` for the position `onItemUse` would
/// use — except that a snow layer of any height is taken as replaced in
/// place — with `null` as the entity: `no_entity_collision` is
/// `World.checkNoEntityCollision(box)`, the placer included.
/// `full_block_light` is `World.getFullBlockLightValue`, as for
/// [`on_item_use`].
#[allow(clippy::too_many_arguments)]
pub fn can_place_item_block_on_side(
    w: &impl BlockAccess,
    item_id: u16,
    item_damage: i32,
    x: i32,
    y: i32,
    z: i32,
    side: u8,
    no_entity_collision: &dyn Fn(&AxisAlignedBB) -> bool,
    full_block_light: &dyn Fn(i32, i32, i32) -> i32,
) -> Option<bool> {
    let block = item_block(item_id)?;
    if side > 5 {
        return Some(false);
    }
    let side = side as i32;
    // ItemSlab.func_150936_a
    if let Some((single, _)) = slab_pair(block.id) {
        let meta = meta_at(w, x, y, z);
        let upper = meta & 8 != 0;
        if ((side == 1 && !upper) || (side == 0 && upper))
            && block_at(w, x, y, z).id == single
            && meta & 7 == item_damage
        {
            return Some(true);
        }
        let (ox, oy, oz) = offset(x, y, z, side);
        if block_at(w, ox, oy, oz).id == single && meta_at(w, ox, oy, oz) & 7 == item_damage {
            return Some(true);
        }
    }
    let (x, y, z, side) = placement_target(w, x, y, z, side, false);
    // The wall a ladder would hang on, for its box; no block that the box
    // depends on takes its metadata from where the face was hit.
    let meta = item_block_metadata(block.id, item_damage);
    let placed_meta = on_block_placed(w, block, x, y, z, side, [0.5; 3], meta);
    if let Some(bb) = placement_collision_box(w, block, x, y, z, placed_meta)
        && !no_entity_collision(&bb)
    {
        return Some(false);
    }
    Some(placement_allowed_lit(
        w,
        block,
        x,
        y,
        z,
        side,
        full_block_light,
    ))
}

// --- Block.onNeighborBlockChange --------------------------------------------

/// What `Block.onNeighborBlockChange` does to a block when a neighbour
/// changed (the non-redstone part: blocks losing their support).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NeighborEffect {
    /// Nothing changes.
    None,
    /// `dropBlockAsItem` then `setBlockToAir`.
    Drop,
    /// `setBlockToAir` without drops.
    Remove,
    /// `setBlock(x, y, z, id, meta)` (e.g. farmland turning to dirt).
    Set(u16, u8),
    /// `BlockFalling`, `BlockDragonEgg`: the block starts falling
    /// (`EntityFallingBlock`) — nothing below would hold it
    /// (`func_149830_m`). Vanilla doesn't make that test at once:
    /// `onNeighborBlockChange` schedules a block update
    /// ([`falling_tick_rate`]), and the update makes it and lets the block
    /// fall.
    Fall,
    /// `World.func_147480_a(x, y, z, true)` (`BlockCactus`): the break
    /// effect (`playAuxSFX(2001, x, y, z, id + (meta << 12))`),
    /// `dropBlockAsItem`, `setBlockToAir`.
    Destroy,
    /// `dropBlockAsItem` for this block, then this block and the one above
    /// it are set to air: the lower half of a double plant
    /// (`BlockDoublePlant.func_149855_e`) or of a door that lost the block
    /// under it. The upper half drops nothing.
    DropWithAbove,
}

impl NeighborEffect {
    /// The `World.setBlock` flags vanilla applies the effect of the block
    /// `block_id` with: 2 — the neighbours are not notified in turn — for
    /// plants (`BlockBush.func_149855_e`), cocoa and a vine losing sides
    /// (`setBlockMetadataWithNotify`), 3 for everything else.
    pub fn update_flags(self, block_id: u16) -> u8 {
        let b = def(block_id);
        if is_bush(b) || b.class == "BlockCocoa" {
            return 2;
        }
        match self {
            NeighborEffect::Set(..) if b.class == "BlockVine" => 2,
            _ => 3,
        }
    }
}

/// `Block.tickRate(world)` (`func_149738_a`) of the blocks that fall: 2 for
/// sand, gravel and anvils (`BlockFalling`), 5 for the dragon egg, `None`
/// for every other block.
///
/// `onBlockAdded` and `onNeighborBlockChange` of these blocks are
/// `World.scheduleBlockUpdate(x, y, z, block, tickRate)`, whatever is below
/// the block. The block update lets it fall if [`on_neighbor_change`]
/// answers [`NeighborEffect::Fall`] by then.
pub fn falling_tick_rate(block_id: u16) -> Option<i32> {
    match def(block_id).class {
        "BlockSand" | "BlockGravel" | "BlockAnvil" => Some(2),
        "BlockDragonEgg" => Some(5),
        _ => None,
    }
}

/// `instanceof BlockBush`
fn is_bush(b: &BlockDef) -> bool {
    matches!(
        b.class,
        "BlockSapling"
            | "BlockFlower"
            | "BlockMushroom"
            | "BlockTallGrass"
            | "BlockDeadBush"
            | "BlockCrops"
            | "BlockCarrot"
            | "BlockPotato"
            | "BlockStem"
            | "BlockNetherWart"
            | "BlockLilyPad"
            | "BlockDoublePlant"
    )
}

/// `BlockPortal.Size`: the obsidian frame around a position, seen along one
/// horizontal axis (1 = the portal lies along X, 2 = along Z).
struct PortalSize {
    /// `field_150861_f`: the lowest corner of the inside, if there is a
    /// frame.
    corner: Option<(i32, i32, i32)>,
    /// `field_150868_h`
    width: i32,
    /// `field_150862_g`
    height: i32,
    /// `field_150864_e`: portal blocks inside.
    portals: i32,
}

impl PortalSize {
    /// `BlockPortal.Size.func_150857_a`: what the inside of a frame may
    /// hold.
    fn is_empty(b: &BlockDef) -> bool {
        b.id == id::AIR || b.id == id::FIRE || b.id == id::PORTAL
    }

    /// `BlockPortal.Size.func_150853_a`: the distance from a position to
    /// the obsidian at the end of its row, over an obsidian floor.
    fn distance_to_edge(w: &impl BlockAccess, x: i32, y: i32, z: i32, dir: usize) -> i32 {
        let (dx, dz) = (DIR_OFFSET_X[dir], DIR_OFFSET_Z[dir]);
        let mut i = 0;
        while i < 22 {
            if !Self::is_empty(block_at(w, x + dx * i, y, z + dz * i))
                || block_at(w, x + dx * i, y - 1, z + dz * i).id != id::OBSIDIAN
            {
                break;
            }
            i += 1;
        }
        if block_at(w, x + dx * i, y, z + dz * i).id == id::OBSIDIAN {
            i
        } else {
            0
        }
    }

    fn new(w: &impl BlockAccess, x: i32, y: i32, z: i32, axis: i32) -> Self {
        // BlockPortal.field_150001_a
        let (back, along) = if axis == 1 { (3, 1) } else { (2, 0) };
        let mut size = PortalSize {
            corner: None,
            width: 0,
            height: 0,
            portals: 0,
        };
        let start = y;
        let mut y = y;
        while y > start - 21 && y > 0 && Self::is_empty(block_at(w, x, y - 1, z)) {
            y -= 1;
        }
        let n = Self::distance_to_edge(w, x, y, z, back) - 1;
        if n >= 0 {
            let corner = (x + n * DIR_OFFSET_X[back], y, z + n * DIR_OFFSET_Z[back]);
            size.width = Self::distance_to_edge(w, corner.0, corner.1, corner.2, along);
            if size.width < 2 || size.width > 21 {
                size.width = 0;
            } else {
                size.corner = Some(corner);
            }
        }
        if let Some(corner) = size.corner {
            size.measure_height(w, corner, back, along);
        }
        size
    }

    /// `BlockPortal.Size.func_150858_a`
    fn measure_height(
        &mut self,
        w: &impl BlockAccess,
        corner: (i32, i32, i32),
        back: usize,
        along: usize,
    ) {
        let (ax, az) = (DIR_OFFSET_X[along], DIR_OFFSET_Z[along]);
        self.height = 0;
        'rows: while self.height < 21 {
            let y = corner.1 + self.height;
            for i in 0..self.width {
                let (x, z) = (corner.0 + i * ax, corner.2 + i * az);
                let b = block_at(w, x, y, z);
                if !Self::is_empty(b) {
                    break 'rows;
                }
                if b.id == id::PORTAL {
                    self.portals += 1;
                }
                if i == 0 {
                    let side = block_at(w, x + DIR_OFFSET_X[back], y, z + DIR_OFFSET_Z[back]);
                    if side.id != id::OBSIDIAN {
                        break 'rows;
                    }
                } else if i == self.width - 1 && block_at(w, x + ax, y, z + az).id != id::OBSIDIAN {
                    break 'rows;
                }
            }
            self.height += 1;
        }
        for i in 0..self.width {
            let (x, z) = (corner.0 + i * ax, corner.2 + i * az);
            if block_at(w, x, corner.1 + self.height, z).id != id::OBSIDIAN {
                self.height = 0;
                break;
            }
        }
        if !(3..=21).contains(&self.height) {
            self.corner = None;
            self.width = 0;
            self.height = 0;
        }
    }

    /// `BlockPortal.Size.func_150860_b`
    fn is_valid(&self) -> bool {
        self.corner.is_some() && (2..=21).contains(&self.width) && (3..=21).contains(&self.height)
    }
}

/// `BlockPortal.func_150000_e`, which fire tries as it is added: an
/// obsidian frame around `(x, y, z)` with no portal in it yet — along X
/// first, then along Z — fills with portal blocks (`Size.func_150859_c`:
/// the columns from the inside's lowest corner, metadata the axis, set
/// with flags 2). The blocks, or `None` where there is no such frame.
pub fn light_portal(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> Option<Vec<BlockChange>> {
    for axis in [1, 2] {
        let size = PortalSize::new(w, x, y, z, axis);
        let Some(corner) = size.corner.filter(|_| size.is_valid() && size.portals == 0) else {
            continue;
        };
        // BlockPortal.field_150001_a[axis][1]
        let along = if axis == 1 { 1 } else { 0 };
        let mut blocks = Vec::new();
        for i in 0..size.width {
            let (px, pz) = (
                corner.0 + DIR_OFFSET_X[along] * i,
                corner.2 + DIR_OFFSET_Z[along] * i,
            );
            for j in 0..size.height {
                blocks.push(BlockChange {
                    x: px,
                    y: corner.1 + j,
                    z: pz,
                    id: id::PORTAL,
                    meta: axis as u8,
                });
            }
        }
        return Some(blocks);
    }
    None
}

/// `Block.onNeighborBlockChange(world, x, y, z, neighbour)` for the block
/// at `(x, y, z)`: what a changed neighbour does to blocks that need
/// support (plants, torches, ladders, rails, doors, redstone components,
/// signs, …), to farmland, fire, portals and falling blocks. Redstone and
/// liquids are not handled here and answer [`NeighborEffect::None`].
///
/// The caller applies the effect and, as `setBlockToAir` does, notifies the
/// neighbours of the position in turn ([`NeighborEffect::update_flags`]
/// tells the cases where vanilla doesn't).
///
/// Light counts as dim: a mushroom stays wherever its soil lets it. A
/// caller that has the light drops the mushrooms for which
/// [`mushroom_can_stay`] answers `false`.
///
/// Vanilla hands the method the kind of block that changed. Outside
/// redstone that matters in two places, and both are taken as the usual
/// case of a change that came from another kind of block: a tripwire hook
/// skips its test when the change came from a hook, and the upper half of a
/// door hands the call on to the block below it unless the change came from
/// a door. With its lower half below, that is ported as the upper half
/// going when the lower half is about to (applying it notifies the lower
/// half, which then drops the door). With anything else below, vanilla runs
/// the lower half's code on that block — sets it to air and drops a door —
/// which is not reproduced: the orphaned upper half just goes.
pub fn on_neighbor_change(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> NeighborEffect {
    use NeighborEffect::{Destroy, Drop, DropWithAbove, Fall, Remove, Set};
    let b = block_at(w, x, y, z);
    let meta = meta_at(w, x, y, z);
    let normal = |dx: i32, dy: i32, dz: i32| is_block_normal_cube(w, x + dx, y + dy, z + dz);
    let solid = |dx: i32, dy: i32, dz: i32| block_at(w, x + dx, y + dy, z + dz).material.solid;
    let solid_top =
        |dx: i32, dy: i32, dz: i32| does_block_have_solid_top_surface(w, x + dx, y + dy, z + dz);
    let drop_unless = |stays: bool| {
        if stays { NeighborEffect::None } else { Drop }
    };
    match b.class {
        // BlockBush.func_149855_e
        "BlockSapling" | "BlockFlower" | "BlockMushroom" | "BlockTallGrass" | "BlockDeadBush"
        | "BlockCrops" | "BlockCarrot" | "BlockPotato" | "BlockStem" | "BlockNetherWart"
        | "BlockLilyPad" => drop_unless(can_block_stay_def(w, b, x, y, z)),
        // BlockDoublePlant.func_149855_e
        "BlockDoublePlant" => {
            if can_block_stay_def(w, b, x, y, z) {
                NeighborEffect::None
            } else if meta & 8 != 0 {
                Remove
            } else if block_at(w, x, y + 1, z).id == b.id {
                DropWithAbove
            } else {
                Drop
            }
        }
        // BlockTorch.func_150108_b; BlockRedstoneTorch runs it first.
        "BlockTorch" | "BlockRedstoneTorch" => {
            let supported = torch_can_place(w, x, y, z)
                && match meta {
                    1 => is_block_normal_cube_default(w, x - 1, y, z, true),
                    2 => is_block_normal_cube_default(w, x + 1, y, z, true),
                    3 => is_block_normal_cube_default(w, x, y, z - 1, true),
                    4 => is_block_normal_cube_default(w, x, y, z + 1, true),
                    5 => torch_floor(w, x, y - 1, z),
                    _ => true,
                };
            drop_unless(supported)
        }
        "BlockLadder" => drop_unless(match meta {
            2 => normal(0, 0, 1),
            3 => normal(0, 0, -1),
            4 => normal(1, 0, 0),
            5 => normal(-1, 0, 0),
            _ => false,
        }),
        // BlockSnow.func_150155_m
        "BlockSnow" => drop_unless(snow_can_place(w, x, y, z)),
        // BlockRailBase: the powered kinds keep their shape in three bits.
        "BlockRail" | "BlockRailPowered" | "BlockRailDetector" => {
            let shape = if b.class == "BlockRail" {
                meta
            } else {
                meta & 7
            };
            let supported = solid_top(0, -1, 0)
                && match shape {
                    2 => solid_top(1, 0, 0),
                    3 => solid_top(-1, 0, 0),
                    4 => solid_top(0, 0, -1),
                    5 => solid_top(0, 0, 1),
                    _ => true,
                };
            drop_unless(supported)
        }
        "BlockDoor" => {
            if meta & 8 == 0 {
                let upper_present = block_at(w, x, y + 1, z).id == b.id;
                if !solid_top(0, -1, 0) {
                    if upper_present { DropWithAbove } else { Drop }
                } else {
                    drop_unless(upper_present)
                }
            } else if block_at(w, x, y - 1, z).id != b.id {
                Remove
            } else if meta_at(w, x, y - 1, z) & 8 == 0 && !solid_top(0, -2, 0) {
                // Handed on to the lower half, which is about to go.
                Remove
            } else {
                NeighborEffect::None
            }
        }
        // BlockReed.func_150170_e
        "BlockReed" => drop_unless(reed_can_place(w, x, y, z)),
        "BlockCactus" => {
            if cactus_can_stay(w, x, y, z) {
                NeighborEffect::None
            } else {
                Destroy
            }
        }
        // BlockVine.func_150094_e: sides without a block behind them go,
        // unless the vine above has that side; a vine without sides needs a
        // block above it.
        "BlockVine" => {
            let mut sides = meta;
            if meta > 0 {
                for d in 0..4 {
                    let bit = 1 << d;
                    if meta & bit != 0
                        && !vine_support(block_at(w, x + DIR_OFFSET_X[d], y, z + DIR_OFFSET_Z[d]))
                        && (block_at(w, x, y + 1, z).id != id::VINE
                            || meta_at(w, x, y + 1, z) & bit == 0)
                    {
                        sides &= !bit;
                    }
                }
            }
            if sides == 0 && !vine_support(block_at(w, x, y + 1, z)) {
                Drop
            } else if sides != meta {
                Set(b.id, sides as u8)
            } else {
                NeighborEffect::None
            }
        }
        "BlockLever" => {
            let supported = lever_can_place(w, x, y, z)
                && match meta & 7 {
                    1 => normal(-1, 0, 0),
                    2 => normal(1, 0, 0),
                    3 => normal(0, 0, -1),
                    4 => normal(0, 0, 1),
                    5 | 6 => solid_top(0, -1, 0),
                    _ => normal(0, 1, 0),
                };
            drop_unless(supported)
        }
        "BlockButtonStone" | "BlockButtonWood" if meta & 7 == 5 => {
            drop_unless(solid_top(0, -1, 0))
        }
        "BlockButtonStone" | "BlockButtonWood" if meta & 7 == 0 => drop_unless(normal(0, 1, 0)),
        "BlockButtonStone" | "BlockButtonWood" => {
            let supported = normal_cube_beside(w, x, y, z)
                && match meta & 7 {
                    1 => normal(-1, 0, 0),
                    2 => normal(1, 0, 0),
                    3 => normal(0, 0, -1),
                    4 => normal(0, 0, 1),
                    _ => true,
                };
            drop_unless(supported)
        }
        "BlockPressurePlate" | "BlockPressurePlateWeighted" => {
            drop_unless(pressure_plate_can_place(w, x, y, z))
        }
        "BlockRedstoneWire" => drop_unless(redstone_wire_can_place(w, x, y, z)),
        "BlockRedstoneRepeater" | "BlockRedstoneComparator" => {
            drop_unless(can_block_stay_def(w, b, x, y, z))
        }
        "BlockSign" => {
            let supported = if b.id == id::STANDING_SIGN {
                solid(0, -1, 0)
            } else {
                match meta {
                    2 => solid(0, 0, 1),
                    3 => solid(0, 0, -1),
                    4 => solid(1, 0, 0),
                    5 => solid(-1, 0, 0),
                    _ => false,
                }
            };
            drop_unless(supported)
        }
        "BlockTrapDoor" => {
            let (dx, dz) = match meta & 3 {
                0 => (0, 1),
                1 => (0, -1),
                2 => (1, 0),
                _ => (-1, 0),
            };
            drop_unless(trapdoor_support(block_at(w, x + dx, y, z + dz)))
        }
        // BlockCarpet.func_150090_e, BlockCocoa
        "BlockCarpet" | "BlockCocoa" => drop_unless(can_block_stay_def(w, b, x, y, z)),
        "BlockCake" => {
            if can_block_stay_def(w, b, x, y, z) {
                NeighborEffect::None
            } else {
                Remove
            }
        }
        "BlockTripWireHook" => {
            let supported = normal_cube_beside(w, x, y, z)
                && match meta & 3 {
                    3 => normal(-1, 0, 0),
                    1 => normal(1, 0, 0),
                    0 => normal(0, 0, -1),
                    _ => normal(0, 0, 1),
                };
            drop_unless(supported)
        }
        // The suspended bit has to agree with what is below.
        "BlockTripWire" => drop_unless((meta & 2 == 2) == !solid_top(0, -1, 0)),
        "BlockFlowerPot" => drop_unless(solid_top(0, -1, 0)),
        "BlockBed" => {
            // BlockBed.field_149981_a
            let dir = (meta & 3) as usize;
            let (dx, dz) = (DIR_OFFSET_X[dir], DIR_OFFSET_Z[dir]);
            if meta & 8 != 0 {
                if block_at(w, x - dx, y, z - dz).id != b.id {
                    Remove
                } else {
                    NeighborEffect::None
                }
            } else {
                drop_unless(block_at(w, x + dx, y, z + dz).id == b.id)
            }
        }
        "BlockFarmland" => {
            if solid(0, 1, 0) {
                Set(id::DIRT, 0)
            } else {
                NeighborEffect::None
            }
        }
        "BlockFire" => {
            if fire_can_place(w, x, y, z) {
                NeighborEffect::None
            } else {
                Remove
            }
        }
        // BlockFalling.func_149830_m, BlockDragonEgg.func_150018_e
        "BlockSand" | "BlockGravel" | "BlockAnvil" | "BlockDragonEgg" => {
            if can_fall_through(w, x, y - 1, z) && y >= 0 {
                Fall
            } else {
                NeighborEffect::None
            }
        }
        // A piston head without its base; with one the call goes on to the
        // base (redstone).
        "BlockPistonExtension" => {
            let (dx, dy, dz) = FACING_OFFSET[MathHelper::clamp_int(meta & 7, 0, 5) as usize];
            match block_at(w, x - dx, y - dy, z - dz).id {
                id::PISTON | id::STICKY_PISTON => NeighborEffect::None,
                _ => Remove,
            }
        }
        // A portal block goes when its frame is broken or not filled.
        "BlockPortal" => {
            let along_x = PortalSize::new(w, x, y, z, 1);
            let along_z = PortalSize::new(w, x, y, z, 2);
            let broken = |s: &PortalSize| !s.is_valid() || s.portals < s.width * s.height;
            let gone = match meta & 3 {
                1 => broken(&along_x),
                2 => broken(&along_z),
                0 => !along_x.is_valid() && !along_z.is_valid(),
                _ => false,
            };
            if gone { Remove } else { NeighborEffect::None }
        }
        _ => NeighborEffect::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::access::MapBlocks;
    use crate::block::block_by_name;
    use std::cell::RefCell;

    const MIDDLE: [f32; 3] = [0.5, 0.5, 0.5];

    fn block(name: &str) -> u16 {
        block_by_name(name)
            .unwrap_or_else(|| panic!("unknown block `{name}`"))
            .id
    }

    /// A placer standing eight blocks from the origin, where the tests
    /// build, looking along `yaw`.
    /// `World.getFullBlockLightValue` of a dark world.
    fn dim(_x: i32, _y: i32, _z: i32) -> i32 {
        0
    }

    fn placer(yaw: f32) -> Placer {
        Placer {
            x: 8.5,
            y: 66.62,
            z: 8.5,
            yaw,
            pitch: 0.0,
            y_offset: 1.62,
            creative: false,
        }
    }

    fn world(blocks: &[(i32, i32, i32, &str, u8)]) -> MapBlocks {
        let mut w = MapBlocks::new();
        for &(x, y, z, name, meta) in blocks {
            w.set_named(x, y, z, name, meta);
        }
        w
    }

    /// `use_item_on_block` on the face `side` of `pos`, hit in its middle,
    /// with no entity in the way.
    fn use_item(
        w: &MapBlocks,
        item: u16,
        damage: i32,
        pos: (i32, i32, i32),
        side: u8,
        yaw: f32,
    ) -> Option<Placement> {
        use_item_on_block(
            w,
            item,
            damage,
            pos.0,
            pos.1,
            pos.2,
            side,
            MIDDLE,
            &placer(yaw),
            &|_| true,
        )
    }

    /// `on_item_use` with the same arguments, on a server or client world.
    fn item_use(
        w: &MapBlocks,
        is_client: bool,
        item: u16,
        damage: i32,
        pos: (i32, i32, i32),
        side: u8,
    ) -> ItemUse {
        on_item_use(
            w,
            is_client,
            item,
            damage,
            pos.0,
            pos.1,
            pos.2,
            side,
            MIDDLE,
            &placer(0.0),
            &|_, _| true,
            &dim,
        )
    }

    fn change(x: i32, y: i32, z: i32, name: &str, meta: u8) -> BlockChange {
        BlockChange {
            x,
            y,
            z,
            id: block(name),
            meta,
        }
    }

    /// The one block a use set.
    fn placed(p: Option<Placement>) -> BlockChange {
        let p = p.expect("a placement");
        assert_eq!(p.changes.len(), 1, "{p:?}");
        p.changes[0]
    }

    #[test]
    fn block_ids_match_the_registry() {
        let ids = [
            (id::AIR, "air"),
            (id::GRASS, "grass"),
            (id::DIRT, "dirt"),
            (id::PLANKS, "planks"),
            (id::SAPLING, "sapling"),
            (id::WATER, "water"),
            (id::SAND, "sand"),
            (id::LOG, "log"),
            (id::LEAVES, "leaves"),
            (id::GLASS, "glass"),
            (id::SANDSTONE, "sandstone"),
            (id::BED, "bed"),
            (id::STICKY_PISTON, "sticky_piston"),
            (id::TALLGRASS, "tallgrass"),
            (id::DEADBUSH, "deadbush"),
            (id::PISTON, "piston"),
            (id::PISTON_HEAD, "piston_head"),
            (id::WOOL, "wool"),
            (id::PISTON_EXTENSION, "piston_extension"),
            (id::YELLOW_FLOWER, "yellow_flower"),
            (id::RED_FLOWER, "red_flower"),
            (id::DOUBLE_STONE_SLAB, "double_stone_slab"),
            (id::STONE_SLAB, "stone_slab"),
            (id::TNT, "tnt"),
            (id::BOOKSHELF, "bookshelf"),
            (id::OBSIDIAN, "obsidian"),
            (id::FIRE, "fire"),
            (id::OAK_STAIRS, "oak_stairs"),
            (id::REDSTONE_WIRE, "redstone_wire"),
            (id::WHEAT, "wheat"),
            (id::FARMLAND, "farmland"),
            (id::STANDING_SIGN, "standing_sign"),
            (id::WOODEN_DOOR, "wooden_door"),
            (id::WALL_SIGN, "wall_sign"),
            (id::IRON_DOOR, "iron_door"),
            (id::LIT_REDSTONE_ORE, "lit_redstone_ore"),
            (id::UNLIT_REDSTONE_TORCH, "unlit_redstone_torch"),
            (id::SNOW_LAYER, "snow_layer"),
            (id::ICE, "ice"),
            (id::CACTUS, "cactus"),
            (id::REEDS, "reeds"),
            (id::FENCE, "fence"),
            (id::SOUL_SAND, "soul_sand"),
            (id::GLOWSTONE, "glowstone"),
            (id::PORTAL, "portal"),
            (id::CAKE, "cake"),
            (id::UNPOWERED_REPEATER, "unpowered_repeater"),
            (id::POWERED_REPEATER, "powered_repeater"),
            (id::STAINED_GLASS, "stained_glass"),
            (id::MONSTER_EGG, "monster_egg"),
            (id::STONEBRICK, "stonebrick"),
            (id::PUMPKIN_STEM, "pumpkin_stem"),
            (id::MELON_STEM, "melon_stem"),
            (id::VINE, "vine"),
            (id::FENCE_GATE, "fence_gate"),
            (id::MYCELIUM, "mycelium"),
            (id::WATERLILY, "waterlily"),
            (id::NETHER_BRICK_FENCE, "nether_brick_fence"),
            (id::NETHER_WART, "nether_wart"),
            (id::BREWING_STAND, "brewing_stand"),
            (id::CAULDRON, "cauldron"),
            (id::END_PORTAL, "end_portal"),
            (id::END_PORTAL_FRAME, "end_portal_frame"),
            (id::LIT_REDSTONE_LAMP, "lit_redstone_lamp"),
            (id::DOUBLE_WOODEN_SLAB, "double_wooden_slab"),
            (id::WOODEN_SLAB, "wooden_slab"),
            (id::COCOA, "cocoa"),
            (id::TRIPWIRE_HOOK, "tripwire_hook"),
            (id::TRIPWIRE, "tripwire"),
            (id::SPRUCE_STAIRS, "spruce_stairs"),
            (id::BIRCH_STAIRS, "birch_stairs"),
            (id::JUNGLE_STAIRS, "jungle_stairs"),
            (id::COBBLESTONE_WALL, "cobblestone_wall"),
            (id::FLOWER_POT, "flower_pot"),
            (id::CARROTS, "carrots"),
            (id::POTATOES, "potatoes"),
            (id::SKULL, "skull"),
            (id::ANVIL, "anvil"),
            (id::UNPOWERED_COMPARATOR, "unpowered_comparator"),
            (id::POWERED_COMPARATOR, "powered_comparator"),
            (id::QUARTZ_BLOCK, "quartz_block"),
            (id::STAINED_HARDENED_CLAY, "stained_hardened_clay"),
            (id::STAINED_GLASS_PANE, "stained_glass_pane"),
            (id::LEAVES2, "leaves2"),
            (id::LOG2, "log2"),
            (id::HAY_BLOCK, "hay_block"),
            (id::CARPET, "carpet"),
            (id::HARDENED_CLAY, "hardened_clay"),
            (id::COAL_BLOCK, "coal_block"),
            (id::PACKED_ICE, "packed_ice"),
            (id::DOUBLE_PLANT, "double_plant"),
        ];
        for (id, name) in ids {
            assert_eq!(id, block(name), "{name}");
        }
    }

    #[test]
    fn every_block_but_27_has_an_item_block() {
        let with_item = BLOCKS.iter().filter(|b| is_item_block(b.id)).count();
        assert_eq!(with_item, BLOCKS.len() - 27);
        for name in ["stone", "torch", "waterlily", "fire", "water", "cocoa"] {
            assert!(is_item_block(block(name)), "{name}");
        }
        for name in ["air", "bed", "wooden_door", "reeds", "redstone_wire"] {
            assert!(!is_item_block(block(name)), "{name}");
        }
        // Item ids of unregistered blocks and of real items.
        assert!(!is_item_block(166));
        assert!(!is_item_block(item::REDSTONE));
    }

    #[test]
    fn a_block_goes_on_the_clicked_face() {
        let w = world(&[(0, 64, 0, "stone", 0)]);
        let targets = [
            (0, 63, 0),
            (0, 65, 0),
            (0, 64, -1),
            (0, 64, 1),
            (-1, 64, 0),
            (1, 64, 0),
        ];
        for (side, &(x, y, z)) in targets.iter().enumerate() {
            let p = use_item(&w, 1, 0, (0, 64, 0), side as u8, 0.0).expect("a placement");
            assert_eq!(p.changes, vec![change(x, y, z, "stone", 0)], "side {side}");
            assert_eq!((p.sound_block, p.consumed), (1, 1));
        }
        // Not into a block that can't be replaced, not with air, not with a
        // side that doesn't exist.
        let blocked = world(&[(0, 64, 0, "stone", 0), (0, 65, 0, "dirt", 0)]);
        assert_eq!(use_item(&blocked, 1, 0, (0, 64, 0), 1, 0.0), None);
        assert_eq!(use_item(&w, 0, 0, (0, 64, 0), 1, 0.0), None);
        assert_eq!(use_item(&w, 1, 0, (0, 64, 0), 6, 0.0), None);
        // Water is replaced.
        let wet = world(&[(0, 64, 0, "stone", 0), (0, 65, 0, "water", 0)]);
        assert_eq!(
            placed(use_item(&wet, 1, 0, (0, 64, 0), 1, 0.0)),
            change(0, 65, 0, "stone", 0)
        );
    }

    #[test]
    fn item_metadata_follows_the_item_class() {
        let w = world(&[(0, 64, 0, "stone", 0)]);
        let on_top =
            |item: u16, damage: i32| placed(use_item(&w, item, damage, (0, 64, 0), 1, 0.0));
        // ItemCloth and ItemMultiTexture keep the damage.
        assert_eq!(on_top(id::WOOL, 14), change(0, 65, 0, "wool", 14));
        assert_eq!(on_top(id::PLANKS, 3), change(0, 65, 0, "planks", 3));
        // ItemLeaves sets the bit that keeps placed leaves from decaying.
        assert_eq!(on_top(id::LEAVES, 1), change(0, 65, 0, "leaves", 5));
        assert_eq!(on_top(id::LEAVES2, 0), change(0, 65, 0, "leaves2", 4));
        // A plain ItemBlock ignores the damage.
        assert_eq!(on_top(1, 9), change(0, 65, 0, "stone", 0));
    }

    #[test]
    fn an_entity_in_the_way_refuses_the_block() {
        let w = world(&[(0, 64, 0, "stone", 0)]);
        let asked = RefCell::new(Vec::new());
        let p = use_item_on_block(&w, 1, 0, 0, 64, 0, 1, MIDDLE, &placer(0.0), &|bb| {
            asked.borrow_mut().push(*bb);
            false
        });
        assert_eq!(p, None);
        assert_eq!(
            *asked.borrow(),
            vec![AxisAlignedBB::new(0.0, 65.0, 0.0, 1.0, 66.0, 1.0)]
        );
        // Blocks without a collision box don't ask.
        let torch = block("torch");
        let p = use_item_on_block(&w, torch, 0, 0, 64, 0, 1, MIDDLE, &placer(0.0), &|_| {
            panic!("a torch has no collision box")
        });
        assert_eq!(placed(p), change(0, 65, 0, "torch", 5));
    }

    #[test]
    fn item_blocks_leave_the_placer_out_of_the_entity_test() {
        let w = world(&[(0, 64, 0, "stone", 0)]);
        let flags = RefCell::new(Vec::new());
        let record = |_: &AxisAlignedBB, ignore_placer: bool| {
            flags.borrow_mut().push(ignore_placer);
            true
        };
        // Stone is an ItemBlock, a cake an ItemReed.
        let p = placer(0.0);
        on_item_use(&w, false, 1, 0, 0, 64, 0, 1, MIDDLE, &p, &record, &dim);
        on_item_use(
            &w,
            false,
            item::CAKE,
            0,
            0,
            64,
            0,
            1,
            MIDDLE,
            &p,
            &record,
            &dim,
        );
        assert_eq!(*flags.borrow(), vec![true, false]);
    }

    #[test]
    fn replaceable_plants_and_thin_snow_are_replaced_in_place() {
        for (name, meta) in [
            ("tallgrass", 1),
            ("deadbush", 0),
            ("vine", 1),
            ("snow_layer", 0),
        ] {
            let w = world(&[(0, 64, 0, "grass", 0), (0, 65, 0, name, meta)]);
            for side in 0..6 {
                assert_eq!(
                    placed(use_item(&w, 1, 0, (0, 65, 0), side, 0.0)),
                    change(0, 65, 0, "stone", 0),
                    "{name}, side {side}"
                );
            }
        }
        // Snow of two or more layers is built against like any block.
        let w = world(&[(0, 64, 0, "grass", 0), (0, 65, 0, "snow_layer", 1)]);
        assert_eq!(
            placed(use_item(&w, 1, 0, (0, 65, 0), 5, 0.0)),
            change(1, 65, 0, "stone", 0)
        );
        // Setting the block that is there already changes nothing: no
        // sound, nothing used up, but onItemUse answers true.
        let w = world(&[(0, 64, 0, "grass", 0), (0, 65, 0, "tallgrass", 1)]);
        let grass = id::TALLGRASS;
        assert_eq!(use_item(&w, grass, 1, (0, 65, 0), 1, 0.0), None);
        let u = item_use(&w, false, grass, 1, (0, 65, 0), 1);
        assert!(u.result && u.changes.is_empty() && u.sound.is_none() && u.consumed == 0);
        assert_eq!(
            placed(use_item(&w, grass, 2, (0, 65, 0), 1, 0.0)),
            change(0, 65, 0, "tallgrass", 2)
        );
    }

    #[test]
    fn snow_layers_stack() {
        let snow = id::SNOW_LAYER;
        let w = world(&[(0, 64, 0, "stone", 0), (0, 65, 0, "snow_layer", 0)]);
        for side in 0..6 {
            let p = use_item(&w, snow, 0, (0, 65, 0), side, 0.0).expect("a layer");
            assert_eq!(p.changes, vec![change(0, 65, 0, "snow_layer", 1)]);
            assert_eq!((p.sound_block, p.consumed), (snow, 1));
        }
        let w = world(&[(0, 64, 0, "stone", 0), (0, 65, 0, "snow_layer", 6)]);
        assert_eq!(
            placed(use_item(&w, snow, 0, (0, 65, 0), 1, 0.0)),
            change(0, 65, 0, "snow_layer", 7)
        );
        // Eight layers are full; the next layer starts a new block on top.
        let w = world(&[(0, 64, 0, "stone", 0), (0, 65, 0, "snow_layer", 7)]);
        assert_eq!(
            placed(use_item(&w, snow, 0, (0, 65, 0), 1, 0.0)),
            change(0, 66, 0, "snow_layer", 0)
        );
        // The entity test uses the box of the layers that are there, and
        // counts the placer. Three layers collide two layers high.
        let w = world(&[(0, 64, 0, "stone", 0), (0, 65, 0, "snow_layer", 2)]);
        let asked = RefCell::new(Vec::new());
        let u = on_item_use(
            &w,
            false,
            snow,
            0,
            0,
            65,
            0,
            1,
            MIDDLE,
            &placer(0.0),
            &|bb, ignore_placer| {
                asked.borrow_mut().push((*bb, ignore_placer));
                false
            },
            &dim,
        );
        assert!(!u.result && u.changes.is_empty());
        assert_eq!(
            *asked.borrow(),
            vec![(AxisAlignedBB::new(0.0, 65.0, 0.0, 1.0, 65.25, 1.0), false)]
        );
    }

    #[test]
    fn snow_needs_a_full_block_or_leaves_below() {
        let snow = id::SNOW_LAYER;
        let on = |ground: &str| {
            let w = world(&[(0, 64, 0, ground, 0)]);
            use_item(&w, snow, 0, (0, 64, 0), 1, 0.0)
        };
        assert_eq!(placed(on("stone")), change(0, 65, 0, "snow_layer", 0));
        assert_eq!(placed(on("leaves")), change(0, 65, 0, "snow_layer", 0));
        assert_eq!(on("ice"), None);
        assert_eq!(on("packed_ice"), None);
        assert_eq!(on("glass"), None);
        // A snow layer put into air tests a box without height.
        let w = world(&[(0, 64, 0, "stone", 0)]);
        let asked = RefCell::new(Vec::new());
        use_item_on_block(&w, snow, 0, 0, 64, 0, 1, MIDDLE, &placer(0.0), &|bb| {
            asked.borrow_mut().push(*bb);
            true
        });
        assert_eq!(
            *asked.borrow(),
            vec![AxisAlignedBB::new(0.0, 65.0, 0.0, 1.0, 65.0, 1.0)]
        );
    }

    #[test]
    fn slabs_take_their_half_from_the_hit() {
        let slab = id::STONE_SLAB;
        let w = world(&[(0, 64, 0, "stone", 0)]);
        let at = |side: u8, hit_y: f32, damage: i32| {
            let hit = [0.5, hit_y, 0.5];
            let p = placer(0.0);
            placed(use_item_on_block(
                &w,
                slab,
                damage,
                0,
                64,
                0,
                side,
                hit,
                &p,
                &|_| true,
            ))
        };
        // On top of a block: the lower half. Under a block: the upper half.
        assert_eq!(at(1, 1.0, 3), change(0, 65, 0, "stone_slab", 3));
        assert_eq!(at(0, 0.0, 3), change(0, 63, 0, "stone_slab", 11));
        // On a side the half of the face that was hit decides.
        assert_eq!(at(2, 0.25, 0), change(0, 64, -1, "stone_slab", 0));
        assert_eq!(at(2, 0.5, 0), change(0, 64, -1, "stone_slab", 0));
        assert_eq!(at(2, 0.75, 0), change(0, 64, -1, "stone_slab", 8));
        assert_eq!(at(5, 0.75, 1), change(1, 64, 0, "stone_slab", 9));
        // The double slab item places the double block.
        assert_eq!(
            placed(use_item(&w, id::DOUBLE_STONE_SLAB, 5, (0, 64, 0), 1, 0.0)),
            change(0, 65, 0, "double_stone_slab", 5)
        );
    }

    #[test]
    fn a_second_slab_makes_a_double_slab() {
        let slab = id::STONE_SLAB;
        // A lower slab clicked on top.
        let w = world(&[(0, 64, 0, "stone", 0), (0, 65, 0, "stone_slab", 3)]);
        let p = use_item(&w, slab, 3, (0, 65, 0), 1, 0.0).expect("a double slab");
        assert_eq!(p.changes, vec![change(0, 65, 0, "double_stone_slab", 3)]);
        assert_eq!((p.sound_block, p.consumed), (id::DOUBLE_STONE_SLAB, 1));
        // Another kind of slab goes on top instead.
        assert_eq!(
            placed(use_item(&w, slab, 1, (0, 65, 0), 1, 0.0)),
            change(0, 66, 0, "stone_slab", 1)
        );
        // An upper slab clicked from below.
        let w = world(&[(0, 66, 0, "stone", 0), (0, 65, 0, "stone_slab", 11)]);
        assert_eq!(
            placed(use_item(&w, slab, 3, (0, 65, 0), 0, 0.0)),
            change(0, 65, 0, "double_stone_slab", 3)
        );
        // A slab in the place the new one would go to: clicking the block
        // beside it fills it up, whichever half it is.
        for half in [0, 8] {
            let w = world(&[(0, 64, 0, "stone", 0), (1, 64, 0, "stone_slab", 3 | half)]);
            assert_eq!(
                placed(use_item(&w, slab, 3, (0, 64, 0), 5, 0.0)),
                change(1, 64, 0, "double_stone_slab", 3)
            );
        }
        // Wooden slabs have their own double block.
        let w = world(&[(0, 64, 0, "stone", 0), (0, 65, 0, "wooden_slab", 2)]);
        assert_eq!(
            placed(use_item(&w, id::WOODEN_SLAB, 2, (0, 65, 0), 1, 0.0)),
            change(0, 65, 0, "double_wooden_slab", 2)
        );
        // An entity in the full cube: nothing happens, but the use counts.
        let asked = RefCell::new(Vec::new());
        let u = on_item_use(
            &w,
            false,
            id::WOODEN_SLAB,
            2,
            0,
            65,
            0,
            1,
            MIDDLE,
            &placer(0.0),
            &|bb, ignore_placer| {
                asked.borrow_mut().push((*bb, ignore_placer));
                false
            },
            &dim,
        );
        assert!(u.result && u.changes.is_empty() && u.consumed == 0);
        assert_eq!(
            *asked.borrow(),
            vec![(AxisAlignedBB::new(0.0, 65.0, 0.0, 1.0, 66.0, 1.0), false)]
        );
    }

    #[test]
    fn pillars_take_their_axis_from_the_clicked_side() {
        let w = world(&[(0, 64, 0, "stone", 0)]);
        let meta = |item: u16, damage: i32, side: u8| {
            placed(use_item(&w, item, damage, (0, 64, 0), side, 0.0)).meta
        };
        // Spruce log: upright, along Z, along X.
        assert_eq!(meta(id::LOG, 1, 0), 1);
        assert_eq!(meta(id::LOG, 1, 1), 1);
        assert_eq!(meta(id::LOG, 1, 2), 9);
        assert_eq!(meta(id::LOG, 1, 3), 9);
        assert_eq!(meta(id::LOG, 1, 4), 5);
        assert_eq!(meta(id::LOG, 1, 5), 5);
        assert_eq!(meta(id::LOG2, 1, 4), 5);
        assert_eq!(meta(id::HAY_BLOCK, 0, 3), 8);
        // Only the quartz pillar turns; it has a metadata value per axis.
        assert_eq!(meta(id::QUARTZ_BLOCK, 2, 1), 2);
        assert_eq!(meta(id::QUARTZ_BLOCK, 2, 2), 4);
        assert_eq!(meta(id::QUARTZ_BLOCK, 2, 5), 3);
        assert_eq!(meta(id::QUARTZ_BLOCK, 1, 5), 1);
    }

    #[test]
    fn torches_lean_on_the_clicked_block() {
        let torch = block("torch");
        let w = world(&[(0, 64, 0, "stone", 0)]);
        let at = |side: u8| placed(use_item(&w, torch, 0, (0, 64, 0), side, 0.0));
        assert_eq!(at(1), change(0, 65, 0, "torch", 5));
        assert_eq!(at(2), change(0, 64, -1, "torch", 4));
        assert_eq!(at(3), change(0, 64, 1, "torch", 3));
        assert_eq!(at(4), change(-1, 64, 0, "torch", 2));
        assert_eq!(at(5), change(1, 64, 0, "torch", 1));
        // Under a block there is nothing to hold it.
        assert_eq!(use_item(&w, torch, 0, (0, 64, 0), 0, 0.0), None);
        // With a floor two blocks down it stands there; onBlockPlaced
        // leaves the metadata 0 for onBlockAdded to settle.
        let w = world(&[(0, 64, 0, "stone", 0), (0, 62, 0, "stone", 0)]);
        assert_eq!(
            placed(use_item(&w, torch, 0, (0, 64, 0), 0, 0.0)),
            change(0, 63, 0, "torch", 0)
        );
        // Glass holds a torch on top but not on its sides.
        let w = world(&[(0, 64, 0, "glass", 0)]);
        assert_eq!(
            placed(use_item(&w, torch, 0, (0, 64, 0), 1, 0.0)),
            change(0, 65, 0, "torch", 5)
        );
        assert_eq!(use_item(&w, torch, 0, (0, 64, 0), 2, 0.0), None);
        // The redstone torch is a torch.
        let w = world(&[(0, 64, 0, "stone", 0)]);
        assert_eq!(
            placed(use_item(&w, block("redstone_torch"), 0, (0, 64, 0), 4, 0.0)),
            change(-1, 64, 0, "redstone_torch", 2)
        );
    }

    #[test]
    fn stairs_face_the_placer_and_hang_from_ceilings() {
        let stairs = id::OAK_STAIRS;
        let w = world(&[(0, 64, 0, "stone", 0)]);
        let meta = |side: u8, hit_y: f32, yaw: f32| {
            let p = placer(yaw);
            let hit = [0.5, hit_y, 0.5];
            placed(use_item_on_block(
                &w,
                stairs,
                0,
                0,
                64,
                0,
                side,
                hit,
                &p,
                &|_| true,
            ))
            .meta
        };
        // Looking south, west, north, east.
        assert_eq!(meta(1, 1.0, 0.0), 2);
        assert_eq!(meta(1, 1.0, 90.0), 1);
        assert_eq!(meta(1, 1.0, 180.0), 3);
        assert_eq!(meta(1, 1.0, 270.0), 0);
        assert_eq!(meta(1, 1.0, -90.0), 0);
        // Upside down under a block and on the upper half of a side.
        assert_eq!(meta(0, 0.0, 0.0), 6);
        assert_eq!(meta(2, 0.75, 90.0), 5);
        assert_eq!(meta(2, 0.5, 90.0), 1);
    }

    #[test]
    fn furnaces_and_pistons_face_the_placer() {
        let w = world(&[(0, 63, 0, "stone", 0)]);
        let meta = |item: u16, placer: &Placer| {
            placed(use_item_on_block(
                &w,
                item,
                0,
                0,
                63,
                0,
                1,
                MIDDLE,
                placer,
                &|_| true,
            ))
            .meta
        };
        for (yaw, facing) in [(0.0, 2), (90.0, 5), (180.0, 3), (270.0, 4)] {
            assert_eq!(meta(block("furnace"), &placer(yaw)), facing, "yaw {yaw}");
            assert_eq!(meta(block("ender_chest"), &placer(yaw)), facing);
            // From more than two blocks away pistons and dispensers turn
            // the same way.
            assert_eq!(meta(id::PISTON, &placer(yaw)), facing);
            assert_eq!(meta(id::STICKY_PISTON, &placer(yaw)), facing);
            assert_eq!(meta(block("dispenser"), &placer(yaw)), facing);
            assert_eq!(meta(block("dropper"), &placer(yaw)), facing);
        }
        // Close by, the height of the placer's eyes decides: from above the
        // piston faces up, from below down, level it faces the placer.
        let near = |eye_y: f64| Placer {
            x: 0.5,
            y: eye_y,
            z: 1.5,
            ..placer(180.0)
        };
        assert_eq!(meta(id::PISTON, &near(66.62)), 1);
        assert_eq!(meta(id::PISTON, &near(62.0)), 0);
        assert_eq!(meta(id::PISTON, &near(65.0)), 3);
        assert_eq!(meta(block("dispenser"), &near(66.62)), 1);
        // A pumpkin looks at the placer.
        for (yaw, facing) in [(0.0, 2), (90.0, 3), (180.0, 0), (270.0, 1)] {
            assert_eq!(meta(block("pumpkin"), &placer(yaw)), facing, "yaw {yaw}");
        }
    }

    #[test]
    fn doors_have_two_halves_and_a_hinge() {
        let door = item::WOODEN_DOOR;
        let w = world(&[(0, 64, 0, "stone", 0)]);
        // Looking south the door faces 1; the placer's left is +X.
        let p = use_item(&w, door, 0, (0, 64, 0), 1, 0.0).expect("a door");
        assert_eq!(
            p.changes,
            vec![
                change(0, 65, 0, "wooden_door", 1),
                change(0, 66, 0, "wooden_door", 8)
            ]
        );
        assert_eq!((p.sound_block, p.consumed), (0, 1));
        let lower = |yaw: f32| use_item(&w, door, 0, (0, 64, 0), 1, yaw).unwrap().changes[0].meta;
        assert_eq!(lower(90.0), 2);
        assert_eq!(lower(180.0), 3);
        assert_eq!(lower(270.0), 0);
        // The hinge moves to the right when there are more normal cubes on
        // that side, or a door on the left only.
        let upper = |beside: (i32, i32, i32, &str, u8)| {
            let w = world(&[(0, 64, 0, "stone", 0), beside]);
            use_item(&w, door, 0, (0, 64, 0), 1, 0.0).unwrap().changes[1].meta
        };
        assert_eq!(upper((-1, 65, 0, "stone", 0)), 9);
        assert_eq!(upper((-1, 66, 0, "stone", 0)), 9);
        assert_eq!(upper((1, 65, 0, "stone", 0)), 8);
        assert_eq!(upper((1, 65, 0, "wooden_door", 1)), 9);
        assert_eq!(upper((1, 65, 0, "iron_door", 1)), 8);
        // Only on top of a block with a solid top, with two free blocks.
        assert_eq!(use_item(&w, door, 0, (0, 64, 0), 2, 0.0), None);
        let glass = world(&[(0, 64, 0, "glass", 0)]);
        assert_eq!(use_item(&glass, door, 0, (0, 64, 0), 1, 0.0), None);
        let low = world(&[(0, 64, 0, "stone", 0), (0, 66, 0, "stone", 0)]);
        assert_eq!(use_item(&low, door, 0, (0, 64, 0), 1, 0.0), None);
        // The iron door item places the iron door block.
        let p = use_item(&w, item::IRON_DOOR, 0, (0, 64, 0), 1, 0.0).unwrap();
        assert_eq!(p.changes[0], change(0, 65, 0, "iron_door", 1));
    }

    #[test]
    fn seeds_go_on_their_soil_only() {
        let farm = world(&[(0, 64, 0, "farmland", 7)]);
        let p = use_item(&farm, item::WHEAT_SEEDS, 0, (0, 64, 0), 1, 0.0).expect("wheat");
        assert_eq!(p.changes, vec![change(0, 65, 0, "wheat", 0)]);
        assert_eq!((p.sound_block, p.consumed), (0, 1));
        for (seed, crop) in [
            (item::PUMPKIN_SEEDS, "pumpkin_stem"),
            (item::MELON_SEEDS, "melon_stem"),
            (item::CARROT, "carrots"),
            (item::POTATO, "potatoes"),
        ] {
            assert_eq!(
                placed(use_item(&farm, seed, 0, (0, 64, 0), 1, 0.0)),
                change(0, 65, 0, crop, 0)
            );
        }
        // Not on the side of farmland, not on other ground, not into a
        // block.
        let seeds = item::WHEAT_SEEDS;
        assert_eq!(use_item(&farm, seeds, 0, (0, 64, 0), 2, 0.0), None);
        let dirt = world(&[(0, 64, 0, "dirt", 0)]);
        assert_eq!(use_item(&dirt, seeds, 0, (0, 64, 0), 1, 0.0), None);
        let covered = world(&[(0, 64, 0, "farmland", 7), (0, 65, 0, "tallgrass", 1)]);
        assert_eq!(use_item(&covered, seeds, 0, (0, 64, 0), 1, 0.0), None);
        // Nether wart wants soul sand.
        let sand = world(&[(0, 64, 0, "soul_sand", 0)]);
        assert_eq!(
            placed(use_item(&sand, item::NETHER_WART, 0, (0, 64, 0), 1, 0.0)),
            change(0, 65, 0, "nether_wart", 0)
        );
        assert_eq!(
            use_item(&farm, item::NETHER_WART, 0, (0, 64, 0), 1, 0.0),
            None
        );
        assert_eq!(use_item(&sand, seeds, 0, (0, 64, 0), 1, 0.0), None);
    }

    #[test]
    fn reeds_need_water_beside_the_block_they_stand_on() {
        let reeds = item::REEDS;
        for water in [(1, 64, 0), (-1, 64, 0), (0, 64, 1), (0, 64, -1)] {
            for ground in ["sand", "grass", "dirt"] {
                let w = world(&[
                    (0, 64, 0, ground, 0),
                    (water.0, water.1, water.2, "flowing_water", 3),
                ]);
                let p = use_item(&w, reeds, 0, (0, 64, 0), 1, 0.0).expect("reeds");
                assert_eq!(p.changes, vec![change(0, 65, 0, "reeds", 0)]);
                assert_eq!((p.sound_block, p.consumed), (id::REEDS, 1));
            }
        }
        // No water, water a level up, or the wrong ground.
        let dry = world(&[(0, 64, 0, "sand", 0)]);
        assert_eq!(use_item(&dry, reeds, 0, (0, 64, 0), 1, 0.0), None);
        let high = world(&[(0, 64, 0, "sand", 0), (1, 65, 0, "water", 0)]);
        assert_eq!(use_item(&high, reeds, 0, (0, 64, 0), 1, 0.0), None);
        let stone = world(&[(0, 64, 0, "stone", 0), (1, 64, 0, "water", 0)]);
        assert_eq!(use_item(&stone, reeds, 0, (0, 64, 0), 1, 0.0), None);
        // ItemReed answers true all the same.
        assert!(item_use(&dry, false, reeds, 0, (0, 64, 0), 1).result);
        // Reeds grow on reeds.
        let grown = world(&[(0, 64, 0, "sand", 0), (0, 65, 0, "reeds", 0)]);
        assert_eq!(
            placed(use_item(&grown, reeds, 0, (0, 65, 0), 1, 0.0)),
            change(0, 66, 0, "reeds", 0)
        );
    }

    #[test]
    fn levers_buttons_ladders_and_trapdoors_attach_to_the_clicked_block() {
        let w = world(&[(0, 64, 0, "stone", 0)]);
        let at = |item: u16, side: u8, yaw: f32| use_item(&w, item, 0, (0, 64, 0), side, yaw);
        let lever = block("lever");
        // On the floor and the ceiling a lever turns with the placer.
        assert_eq!(placed(at(lever, 1, 0.0)), change(0, 65, 0, "lever", 5));
        assert_eq!(placed(at(lever, 1, 90.0)), change(0, 65, 0, "lever", 6));
        assert_eq!(placed(at(lever, 0, 0.0)), change(0, 63, 0, "lever", 7));
        assert_eq!(placed(at(lever, 0, 90.0)), change(0, 63, 0, "lever", 0));
        assert_eq!(placed(at(lever, 2, 0.0)), change(0, 64, -1, "lever", 4));
        assert_eq!(placed(at(lever, 3, 0.0)), change(0, 64, 1, "lever", 3));
        assert_eq!(placed(at(lever, 4, 0.0)), change(-1, 64, 0, "lever", 2));
        assert_eq!(placed(at(lever, 5, 0.0)), change(1, 64, 0, "lever", 1));
        // Buttons go on sides and (600 Client, as in 1.8) on the floor and
        // the ceiling.
        let button = block("stone_button");
        assert_eq!(
            placed(at(button, 2, 0.0)),
            change(0, 64, -1, "stone_button", 4)
        );
        assert_eq!(
            placed(at(button, 5, 0.0)),
            change(1, 64, 0, "stone_button", 1)
        );
        assert_eq!(
            placed(at(button, 1, 0.0)),
            change(0, 65, 0, "stone_button", 5)
        );
        assert_eq!(
            placed(at(button, 0, 0.0)),
            change(0, 63, 0, "stone_button", 0)
        );
        assert_eq!(
            placed(at(block("wooden_button"), 3, 0.0)),
            change(0, 64, 1, "wooden_button", 3)
        );
        // Ladders.
        let ladder = block("ladder");
        assert_eq!(placed(at(ladder, 2, 0.0)), change(0, 64, -1, "ladder", 2));
        assert_eq!(placed(at(ladder, 3, 0.0)), change(0, 64, 1, "ladder", 3));
        assert_eq!(placed(at(ladder, 4, 0.0)), change(-1, 64, 0, "ladder", 4));
        assert_eq!(placed(at(ladder, 5, 0.0)), change(1, 64, 0, "ladder", 5));
        assert_eq!(at(ladder, 1, 0.0), None);
        // Trapdoors: the lower or upper half of the block, by the hit.
        let trapdoor = block("trapdoor");
        assert_eq!(
            placed(at(trapdoor, 2, 0.0)),
            change(0, 64, -1, "trapdoor", 0)
        );
        assert_eq!(
            placed(at(trapdoor, 3, 0.0)),
            change(0, 64, 1, "trapdoor", 1)
        );
        assert_eq!(
            placed(at(trapdoor, 4, 0.0)),
            change(-1, 64, 0, "trapdoor", 2)
        );
        assert_eq!(
            placed(at(trapdoor, 5, 0.0)),
            change(1, 64, 0, "trapdoor", 3)
        );
        assert_eq!(at(trapdoor, 1, 0.0), None);
        assert_eq!(at(trapdoor, 0, 0.0), None);
        let p = placer(0.0);
        let high = use_item_on_block(&w, trapdoor, 0, 0, 64, 0, 5, [1.0, 0.75, 0.5], &p, &|_| {
            true
        });
        assert_eq!(placed(high), change(1, 64, 0, "trapdoor", 11));
        // A hopper points at the block it was placed against, or down.
        let hopper = block("hopper");
        assert_eq!(placed(at(hopper, 1, 0.0)).meta, 0);
        assert_eq!(placed(at(hopper, 0, 0.0)).meta, 0);
        assert_eq!(placed(at(hopper, 2, 0.0)).meta, 3);
        assert_eq!(placed(at(hopper, 5, 0.0)).meta, 4);
    }

    #[test]
    fn a_button_keeps_the_pressed_bit_of_what_it_replaces() {
        // Falling water has metadata 8 and up.
        let w = world(&[(0, 64, 0, "stone", 0), (1, 64, 0, "flowing_water", 8)]);
        assert_eq!(
            placed(use_item(&w, block("stone_button"), 0, (0, 64, 0), 5, 0.0)),
            change(1, 64, 0, "stone_button", 9)
        );
    }

    #[test]
    fn vines_hang_on_the_block_behind_them() {
        let vine = id::VINE;
        let w = world(&[(0, 64, 0, "stone", 0)]);
        let at = |side: u8| use_item(&w, vine, 0, (0, 64, 0), side, 0.0);
        assert_eq!(placed(at(2)), change(0, 64, -1, "vine", 1));
        assert_eq!(placed(at(3)), change(0, 64, 1, "vine", 4));
        assert_eq!(placed(at(4)), change(-1, 64, 0, "vine", 8));
        assert_eq!(placed(at(5)), change(1, 64, 0, "vine", 2));
        // On top of a block a vine needs a block above itself; under a
        // block it can't be placed.
        assert_eq!(at(1), None);
        assert_eq!(at(0), None);
        let roofed = world(&[(0, 64, 0, "stone", 0), (0, 66, 0, "stone", 0)]);
        assert_eq!(
            placed(use_item(&roofed, vine, 0, (0, 64, 0), 1, 0.0)),
            change(0, 65, 0, "vine", 0)
        );
        // Glass doesn't hold vines.
        let glass = world(&[(0, 64, 0, "glass", 0)]);
        assert_eq!(use_item(&glass, vine, 0, (0, 64, 0), 2, 0.0), None);
    }

    #[test]
    fn chests_turn_to_the_placer_and_pair_up() {
        let chest = block("chest");
        let w = world(&[(0, 64, 0, "stone", 0)]);
        for (yaw, facing) in [(0.0, 2), (90.0, 5), (180.0, 3), (270.0, 4)] {
            assert_eq!(
                placed(use_item(&w, chest, 0, (0, 64, 0), 1, yaw)),
                change(0, 65, 0, "chest", facing)
            );
        }
        // Beside a chest to the north, facing west or east turns both.
        let pair = world(&[(0, 64, 0, "stone", 0), (0, 65, -1, "chest", 2)]);
        let p = use_item(&pair, chest, 0, (0, 64, 0), 1, 90.0).expect("a chest");
        assert_eq!(
            p.changes,
            vec![change(0, 65, 0, "chest", 5), change(0, 65, -1, "chest", 5)]
        );
        // Facing along the pair leaves both to onBlockAdded.
        assert_eq!(
            placed(use_item(&pair, chest, 0, (0, 64, 0), 1, 0.0)),
            change(0, 65, 0, "chest", 0)
        );
        // A pair along X turns when facing north or south (the other chest
        // too, though it faces that way already here).
        let pair = world(&[(0, 64, 0, "stone", 0), (1, 65, 0, "chest", 3)]);
        let p = use_item(&pair, chest, 0, (0, 64, 0), 1, 180.0).expect("a chest");
        assert_eq!(
            p.changes,
            vec![change(0, 65, 0, "chest", 3), change(1, 65, 0, "chest", 3)]
        );
        // No third chest, and none beside a double chest.
        let two = world(&[
            (0, 64, 0, "stone", 0),
            (0, 65, -1, "chest", 2),
            (0, 65, 1, "chest", 2),
        ]);
        assert_eq!(use_item(&two, chest, 0, (0, 64, 0), 1, 0.0), None);
        let double = world(&[
            (0, 64, 0, "stone", 0),
            (1, 65, 0, "chest", 2),
            (2, 65, 0, "chest", 2),
        ]);
        assert_eq!(use_item(&double, chest, 0, (0, 64, 0), 1, 0.0), None);
        // A trapped chest is another kind of chest.
        let trapped = block("trapped_chest");
        assert_eq!(
            placed(use_item(&double, trapped, 0, (0, 64, 0), 1, 0.0)),
            change(0, 65, 0, "trapped_chest", 2)
        );
        // The chest a placed chest pairs up with is turned even when it
        // faces that way already (a server's onBlockAdded may have turned
        // it in between).
        let facing_east = world(&[(0, 64, 0, "stone", 0), (0, 65, -1, "chest", 5)]);
        let p = use_item(&facing_east, chest, 0, (0, 64, 0), 1, 90.0).expect("a chest");
        assert_eq!(
            p.changes,
            vec![change(0, 65, 0, "chest", 5), change(0, 65, -1, "chest", 5)]
        );
    }

    #[test]
    fn chests_turn_their_backs_to_opaque_blocks() {
        // BlockChest.func_149954_e: alone, south unless one side is walled.
        let alone = world(&[(0, 64, 0, "chest", 0)]);
        assert_eq!(chest_facing(&alone, 0, 64, 0), 3);
        let south = world(&[(0, 64, 0, "chest", 0), (0, 64, 1, "stone", 0)]);
        assert_eq!(chest_facing(&south, 0, 64, 0), 2);
        let west = world(&[(0, 64, 0, "chest", 0), (-1, 64, 0, "stone", 0)]);
        assert_eq!(chest_facing(&west, 0, 64, 0), 5);
        // Leaves are opaque as built, glass is not.
        let leaves = world(&[(0, 64, 0, "chest", 0), (1, 64, 0, "leaves", 0)]);
        assert_eq!(chest_facing(&leaves, 0, 64, 0), 4);
        let glass = world(&[(0, 64, 0, "chest", 0), (1, 64, 0, "glass", 0)]);
        assert_eq!(chest_facing(&glass, 0, 64, 0), 3);
        // A pair along X keeps the other half's north, unless a wall on
        // either half's north side turns it south.
        let pair = world(&[(0, 64, 0, "chest", 0), (1, 64, 0, "chest", 2)]);
        assert_eq!(chest_facing(&pair, 0, 64, 0), 2);
        let walled = world(&[
            (0, 64, 0, "chest", 0),
            (1, 64, 0, "chest", 2),
            (1, 64, -1, "stone", 0),
        ]);
        assert_eq!(chest_facing(&walled, 0, 64, 0), 3);
        // A pair along Z faces east unless the other half faces west.
        let pair = world(&[(0, 64, 0, "chest", 0), (0, 64, 1, "chest", 4)]);
        assert_eq!(chest_facing(&pair, 0, 64, 0), 4);
        let pair = world(&[(0, 64, 0, "chest", 0), (0, 64, 1, "chest", 3)]);
        assert_eq!(chest_facing(&pair, 0, 64, 0), 5);
        // A trapped chest doesn't pair with a chest.
        let mixed = world(&[(0, 64, 0, "chest", 0), (0, 64, 1, "trapped_chest", 4)]);
        assert_eq!(chest_facing(&mixed, 0, 64, 0), 3);
    }

    #[test]
    fn furnaces_turn_their_backs_to_opaque_blocks() {
        // BlockFurnace.func_149930_e: south unless one side is walled, the
        // west and east walls deciding over north and south.
        let at = |walls: &[(i32, i32)]| {
            let mut blocks = vec![(0, 64, 0, "furnace", 0)];
            blocks.extend(walls.iter().map(|&(x, z)| (x, 64, z, "stone", 0)));
            furnace_facing(&world(&blocks), 0, 64, 0)
        };
        assert_eq!(at(&[]), 3);
        assert_eq!(at(&[(0, -1)]), 3);
        assert_eq!(at(&[(0, 1)]), 2);
        assert_eq!(at(&[(-1, 0)]), 5);
        assert_eq!(at(&[(1, 0)]), 4);
        assert_eq!(at(&[(0, 1), (1, 0)]), 4);
        assert_eq!(at(&[(0, 1), (0, -1)]), 3, "walled on both sides");
        assert_eq!(at(&[(-1, 0), (1, 0), (0, 1)]), 2);
        // Leaves are opaque as built, glass is not; nor is another furnace
        // anything but a block.
        let leaves = world(&[(0, 64, 0, "furnace", 0), (0, 64, 1, "leaves", 0)]);
        assert_eq!(furnace_facing(&leaves, 0, 64, 0), 2);
        let glass = world(&[(0, 64, 0, "furnace", 0), (0, 64, 1, "glass", 0)]);
        assert_eq!(furnace_facing(&glass, 0, 64, 0), 3);
        let pair = world(&[(0, 64, 0, "furnace", 0), (1, 64, 0, "lit_furnace", 2)]);
        assert_eq!(furnace_facing(&pair, 0, 64, 0), 4);
    }

    #[test]
    fn anvils_keep_their_damage_and_replace_circuits() {
        let anvil = id::ANVIL;
        let w = world(&[(0, 64, 0, "stone", 0)]);
        // The item damage (0 to 2) moves to the upper bits; the lower two
        // turn with the placer.
        assert_eq!(placed(use_item(&w, anvil, 0, (0, 64, 0), 1, 0.0)).meta, 3);
        assert_eq!(placed(use_item(&w, anvil, 1, (0, 64, 0), 1, 0.0)).meta, 7);
        assert_eq!(placed(use_item(&w, anvil, 1, (0, 64, 0), 1, 90.0)).meta, 4);
        assert_eq!(placed(use_item(&w, anvil, 2, (0, 64, 0), 1, 180.0)).meta, 9);
        assert_eq!(placed(use_item(&w, anvil, 0, (0, 64, 0), 1, 270.0)).meta, 2);
        // An anvil squashes torches, rails and the like; a stone doesn't.
        for circuit in ["torch", "rail", "lever", "redstone_wire", "ladder"] {
            let w = world(&[(0, 64, 0, "stone", 0), (0, 65, 0, circuit, 0)]);
            assert_eq!(
                placed(use_item(&w, anvil, 0, (0, 64, 0), 1, 0.0)),
                change(0, 65, 0, "anvil", 3),
                "{circuit}"
            );
            assert_eq!(use_item(&w, 1, 0, (0, 64, 0), 1, 0.0), None, "{circuit}");
        }
    }

    #[test]
    fn plants_need_their_soil() {
        let at = |item: u16, damage: i32, ground: &str, ground_meta: u8| {
            let w = world(&[(0, 64, 0, ground, ground_meta)]);
            use_item(&w, item, damage, (0, 64, 0), 1, 0.0)
        };
        let flower = id::RED_FLOWER;
        assert_eq!(
            placed(at(flower, 3, "grass", 0)),
            change(0, 65, 0, "red_flower", 3)
        );
        assert_eq!(placed(at(flower, 0, "dirt", 0)).meta, 0);
        assert_eq!(placed(at(flower, 0, "farmland", 0)).meta, 0);
        assert_eq!(at(flower, 0, "stone", 0), None);
        assert_eq!(at(flower, 0, "sand", 0), None);
        assert_eq!(placed(at(id::SAPLING, 2, "grass", 0)).meta, 2);
        // Dead bushes grow on sand and clay, cactus on sand.
        assert_eq!(placed(at(id::DEADBUSH, 0, "sand", 0)).id, id::DEADBUSH);
        assert_eq!(
            placed(at(id::DEADBUSH, 0, "hardened_clay", 0)).id,
            id::DEADBUSH
        );
        assert_eq!(at(id::DEADBUSH, 0, "grass", 0), None);
        assert_eq!(placed(at(id::CACTUS, 0, "sand", 0)).id, id::CACTUS);
        assert_eq!(at(id::CACTUS, 0, "dirt", 0), None);
        // Mushrooms take any opaque block (in the dim light this function
        // goes by), leaves included.
        let mushroom = block("brown_mushroom");
        assert_eq!(placed(at(mushroom, 0, "stone", 0)).id, mushroom);
        assert_eq!(placed(at(mushroom, 0, "leaves", 0)).id, mushroom);
        assert_eq!(placed(at(mushroom, 0, "mycelium", 0)).id, mushroom);
        assert_eq!(placed(at(mushroom, 0, "dirt", 2)).id, mushroom);
        assert_eq!(at(mushroom, 0, "glass", 0), None);
        // A lily pad used on a block face goes where still water is below.
        let pond = world(&[(0, 65, 0, "stone", 0), (1, 64, 0, "water", 0)]);
        assert_eq!(
            placed(use_item(&pond, id::WATERLILY, 0, (0, 65, 0), 5, 0.0)),
            change(1, 65, 0, "waterlily", 0)
        );
        assert_eq!(use_item(&pond, id::WATERLILY, 0, (0, 65, 0), 1, 0.0), None);
        // A cactus with a block beside it can't be placed.
        let tight = world(&[(0, 64, 0, "sand", 0), (1, 65, 0, "stone", 0)]);
        assert_eq!(use_item(&tight, id::CACTUS, 0, (0, 64, 0), 1, 0.0), None);
    }

    #[test]
    fn mushrooms_want_dim_light_except_on_mycelium_and_podzol() {
        let mushroom = block("red_mushroom");
        // Used on top of a block of `ground` at (0, 64, 0): whether the
        // mushroom was placed, and where the light was looked up.
        let placed_in = |ground: &str, ground_meta: u8, light: i32| {
            let w = world(&[(0, 64, 0, ground, ground_meta)]);
            let asked = RefCell::new(Vec::new());
            let look_up = |x: i32, y: i32, z: i32| {
                asked.borrow_mut().push((x, y, z));
                light
            };
            let u = on_item_use(
                &w,
                false,
                mushroom,
                0,
                0,
                64,
                0,
                1,
                MIDDLE,
                &placer(0.0),
                &|_, _| panic!("mushrooms have no box"),
                &look_up,
            );
            assert_eq!(u.result, !u.changes.is_empty());
            let pre = can_place_item_block_on_side(
                &w,
                mushroom,
                0,
                0,
                64,
                0,
                1,
                &|_| true,
                &|_, _, _| light,
            );
            assert_eq!(pre, Some(u.result), "{ground} in light {light}");
            (u.result, asked.into_inner())
        };
        assert_eq!(placed_in("stone", 0, 0), (true, vec![(0, 65, 0)]));
        assert_eq!(placed_in("stone", 0, 12), (true, vec![(0, 65, 0)]));
        assert_eq!(placed_in("stone", 0, 13), (false, vec![(0, 65, 0)]));
        assert_eq!(placed_in("stone", 0, 15), (false, vec![(0, 65, 0)]));
        assert_eq!(placed_in("dirt", 0, 13), (false, vec![(0, 65, 0)]));
        assert_eq!(placed_in("dirt", 1, 13), (false, vec![(0, 65, 0)]));
        // Mycelium and podzol hold them in any light; nobody looks.
        assert_eq!(placed_in("mycelium", 0, 15), (true, vec![]));
        assert_eq!(placed_in("dirt", 2, 15), (true, vec![]));
        // Nor does anybody where the block below is no soil at all.
        assert_eq!(placed_in("glass", 0, 0), (false, vec![]));

        // The light is that of the position the mushroom goes to: the tall
        // grass it replaces.
        let w = world(&[(0, 64, 0, "stone", 0), (0, 65, 0, "tallgrass", 1)]);
        let bright_at = |pos: (i32, i32, i32)| {
            move |x: i32, y: i32, z: i32| if (x, y, z) == pos { 15 } else { 0 }
        };
        let use_in = |light: &dyn Fn(i32, i32, i32) -> i32| {
            let free = |_: &AxisAlignedBB, _: bool| true;
            on_item_use(
                &w,
                false,
                mushroom,
                0,
                0,
                65,
                0,
                3,
                MIDDLE,
                &placer(0.0),
                &free,
                light,
            )
        };
        assert!(use_in(&bright_at((0, 65, 1))).result);
        assert!(!use_in(&bright_at((0, 65, 0))).result);

        // The client's test takes a thick snow layer as replaced in place
        // and so looks at another position than the use that follows.
        let snowy = world(&[(0, 64, 0, "stone", 0), (0, 65, 0, "snow_layer", 3)]);
        let pre = |light: &dyn Fn(i32, i32, i32) -> i32| {
            can_place_item_block_on_side(&snowy, mushroom, 0, 0, 65, 0, 5, &|_| true, light)
        };
        assert_eq!(pre(&dim), Some(true));
        assert_eq!(pre(&bright_at((1, 65, 0))), Some(true));
        assert_eq!(pre(&bright_at((0, 65, 0))), Some(false));

        // The functions without light go by dim light; `mushroom_can_stay`
        // is the test with it.
        let w = world(&[(0, 64, 0, "stone", 0), (0, 65, 0, "red_mushroom", 0)]);
        assert!(can_block_stay(&w, 0, 65, 0));
        assert_eq!(on_neighbor_change(&w, 0, 65, 0), NeighborEffect::None);
        assert!(mushroom_can_stay(&w, 0, 65, 0, 0));
        assert!(mushroom_can_stay(&w, 0, 65, 0, 12));
        assert!(!mushroom_can_stay(&w, 0, 65, 0, 13));
        let placement = use_item(
            &world(&[(0, 64, 0, "stone", 0)]),
            mushroom,
            0,
            (0, 64, 0),
            1,
            0.0,
        );
        assert_eq!(placed(placement), change(0, 65, 0, "red_mushroom", 0));
        for (ground, meta) in [("mycelium", 0), ("dirt", 2)] {
            let w = world(&[(0, 64, 0, ground, meta)]);
            assert!(mushroom_can_stay(&w, 0, 65, 0, 15), "{ground}");
        }
        // Never on glass, in the air or outside the world's height.
        let w = world(&[(0, 64, 0, "glass", 0), (0, 255, 0, "mycelium", 0)]);
        assert!(!mushroom_can_stay(&w, 0, 65, 0, 0));
        assert!(!mushroom_can_stay(&w, 0, 70, 0, 0));
        assert!(!mushroom_can_stay(&w, 0, 256, 0, 0));
        assert!(!mushroom_can_stay(&w, 0, -1, 0, 0));
    }

    #[test]
    fn double_plants_get_their_upper_half() {
        let plant = id::DOUBLE_PLANT;
        let w = world(&[(0, 64, 0, "grass", 0)]);
        let p = use_item(&w, plant, 4, (0, 64, 0), 1, 0.0).expect("a plant");
        assert_eq!(
            p.changes,
            vec![
                change(0, 65, 0, "double_plant", 4),
                change(0, 66, 0, "double_plant", 10)
            ]
        );
        assert_eq!((p.sound_block, p.consumed), (plant, 1));
        let p = use_item(&w, plant, 1, (0, 64, 0), 1, 90.0).unwrap();
        assert_eq!(p.changes[1], change(0, 66, 0, "double_plant", 11));
        // It needs air above.
        let low = world(&[(0, 64, 0, "grass", 0), (0, 66, 0, "tallgrass", 1)]);
        assert_eq!(use_item(&low, plant, 4, (0, 64, 0), 1, 0.0), None);
    }

    #[test]
    fn item_reed_blocks() {
        let w = world(&[(0, 64, 0, "stone", 0)]);
        let on_top = |item: u16, yaw: f32| use_item(&w, item, 0, (0, 64, 0), 1, yaw);
        // Repeaters and comparators point away from the placer.
        for (yaw, facing) in [(0.0, 2), (90.0, 3), (180.0, 0), (270.0, 1)] {
            let p = on_top(item::REPEATER, yaw).expect("a repeater");
            assert_eq!(
                p.changes,
                vec![change(0, 65, 0, "unpowered_repeater", facing)]
            );
            assert_eq!((p.sound_block, p.consumed), (id::UNPOWERED_REPEATER, 1));
            assert_eq!(
                placed(on_top(item::COMPARATOR, yaw)),
                change(0, 65, 0, "unpowered_comparator", facing)
            );
        }
        assert_eq!(placed(on_top(item::CAKE, 0.0)), change(0, 65, 0, "cake", 0));
        assert_eq!(
            placed(on_top(item::FLOWER_POT, 0.0)),
            change(0, 65, 0, "flower_pot", 0)
        );
        assert_eq!(
            placed(on_top(item::CAULDRON, 0.0)),
            change(0, 65, 0, "cauldron", 0)
        );
        assert_eq!(
            placed(on_top(item::BREWING_STAND, 0.0)),
            change(0, 65, 0, "brewing_stand", 0)
        );
        // String becomes tripwire anywhere, also in mid-air.
        assert_eq!(
            placed(use_item(&w, item::STRING, 0, (0, 64, 0), 3, 0.0)),
            change(0, 64, 1, "tripwire", 0)
        );
        // Repeaters, comparators and pots need a solid top to stand on.
        let glass = world(&[(0, 64, 0, "glass", 0)]);
        for item in [item::REPEATER, item::COMPARATOR, item::FLOWER_POT] {
            assert_eq!(use_item(&glass, item, 0, (0, 64, 0), 1, 0.0), None);
            assert_eq!(use_item(&w, item, 0, (0, 64, 0), 2, 0.0), None);
        }
        // Glass is solid enough for a cake.
        assert_eq!(
            placed(use_item(&glass, item::CAKE, 0, (0, 64, 0), 1, 0.0)),
            change(0, 65, 0, "cake", 0)
        );
        assert_eq!(use_item(&w, item::CAKE, 0, (0, 64, 0), 2, 0.0), None);
    }

    #[test]
    fn other_facing_blocks() {
        let w = world(&[(0, 64, 0, "stone", 0)]);
        let meta =
            |name: &str, yaw: f32| placed(use_item(&w, block(name), 0, (0, 64, 0), 1, yaw)).meta;
        for (yaw, gate, frame) in [(0.0, 0, 2), (90.0, 1, 3), (180.0, 2, 0), (270.0, 3, 1)] {
            assert_eq!(meta("fence_gate", yaw), gate, "yaw {yaw}");
            assert_eq!(meta("end_portal_frame", yaw), frame, "yaw {yaw}");
        }
        // A fence gate needs a solid material below (glass will do), a
        // pumpkin a solid top.
        let glass = world(&[(0, 64, 0, "glass", 0)]);
        let gate = block("fence_gate");
        assert!(use_item(&glass, gate, 0, (0, 64, 0), 1, 0.0).is_some());
        assert_eq!(
            use_item(&glass, block("pumpkin"), 0, (0, 64, 0), 1, 0.0),
            None
        );
        assert_eq!(use_item(&w, gate, 0, (0, 64, 0), 2, 0.0), None);
        // Rails, pressure plates and carpets.
        let rail = block("rail");
        assert_eq!(placed(use_item(&w, rail, 0, (0, 64, 0), 1, 0.0)).meta, 0);
        assert_eq!(use_item(&w, rail, 0, (0, 64, 0), 2, 0.0), None);
        let fence = world(&[(0, 64, 0, "fence", 0)]);
        let plate = block("stone_pressure_plate");
        assert!(use_item(&fence, plate, 0, (0, 64, 0), 1, 0.0).is_some());
        assert_eq!(use_item(&fence, rail, 0, (0, 64, 0), 1, 0.0), None);
        assert_eq!(
            placed(use_item(&glass, id::CARPET, 14, (0, 64, 0), 1, 0.0)),
            change(0, 65, 0, "carpet", 14)
        );
        assert_eq!(use_item(&w, id::CARPET, 14, (0, 64, 0), 2, 0.0), None);
    }

    #[test]
    fn beds_signs_and_skulls() {
        let floor = world(&[
            (0, 64, 0, "stone", 0),
            (0, 64, 1, "stone", 0),
            (-1, 64, 0, "stone", 0),
        ]);
        // The head lies in the direction the placer looks.
        let p = use_item(&floor, item::BED, 0, (0, 64, 0), 1, 0.0).expect("a bed");
        assert_eq!(
            p.changes,
            vec![change(0, 65, 0, "bed", 0), change(0, 65, 1, "bed", 8)]
        );
        assert_eq!((p.sound_block, p.consumed), (0, 1));
        let p = use_item(&floor, item::BED, 0, (0, 64, 0), 1, 90.0).unwrap();
        assert_eq!(
            p.changes,
            vec![change(0, 65, 0, "bed", 1), change(-1, 65, 0, "bed", 9)]
        );
        // No floor under the head, or not on top of a block.
        assert_eq!(use_item(&floor, item::BED, 0, (0, 64, 0), 1, 180.0), None);
        assert_eq!(use_item(&floor, item::BED, 0, (0, 64, 0), 2, 0.0), None);
        // A client world leaves the bed to the server and answers true.
        let u = item_use(&floor, true, item::BED, 0, (0, 64, 0), 1);
        assert!(u.result && u.changes.is_empty() && u.consumed == 0);
        assert!(item_use(&floor, true, item::BED, 0, (0, 64, 0), 2).result);

        // Signs: sixteen directions standing, the side on a wall.
        let w = world(&[(0, 64, 0, "stone", 0)]);
        let sign = |side: u8, yaw: f32| placed(use_item(&w, item::SIGN, 0, (0, 64, 0), side, yaw));
        assert_eq!(sign(1, 0.0), change(0, 65, 0, "standing_sign", 8));
        assert_eq!(sign(1, 90.0), change(0, 65, 0, "standing_sign", 12));
        assert_eq!(sign(1, -22.5), change(0, 65, 0, "standing_sign", 7));
        assert_eq!(sign(2, 0.0), change(0, 64, -1, "wall_sign", 2));
        assert_eq!(sign(5, 0.0), change(1, 64, 0, "wall_sign", 5));
        assert_eq!(use_item(&w, item::SIGN, 0, (0, 64, 0), 0, 0.0), None);
        let u = item_use(&w, true, item::SIGN, 0, (0, 64, 0), 1);
        assert!(u.result && u.changes.is_empty() && u.consumed == 0);
        // Not against a block that isn't solid.
        let torch = world(&[(0, 64, 0, "torch", 5)]);
        assert_eq!(use_item(&torch, item::SIGN, 0, (0, 64, 0), 1, 0.0), None);

        // Skulls keep the clicked side as metadata and replace whatever
        // is there.
        assert_eq!(
            placed(use_item(&w, item::SKULL, 3, (0, 64, 0), 1, 0.0)),
            change(0, 65, 0, "skull", 1)
        );
        assert_eq!(
            placed(use_item(&w, item::SKULL, 0, (0, 64, 0), 4, 0.0)),
            change(-1, 64, 0, "skull", 4)
        );
        assert_eq!(use_item(&w, item::SKULL, 0, (0, 64, 0), 0, 0.0), None);
        let full = world(&[(0, 64, 0, "stone", 0), (0, 65, 0, "dirt", 0)]);
        assert_eq!(
            placed(use_item(&full, item::SKULL, 0, (0, 64, 0), 1, 0.0)),
            change(0, 65, 0, "skull", 1)
        );
        let u = item_use(&w, true, item::SKULL, 0, (0, 64, 0), 1);
        assert!(u.result && u.changes.is_empty() && u.consumed == 0);
    }

    #[test]
    fn hoes_and_fire_starters_are_not_used_up() {
        let hoe = item::WOODEN_HOE;
        for ground in ["grass", "dirt"] {
            let w = world(&[(0, 64, 0, ground, 0)]);
            for hoe in item::WOODEN_HOE..=item::GOLDEN_HOE {
                let p = use_item(&w, hoe, 0, (0, 64, 0), 1, 0.0).expect("farmland");
                assert_eq!(p.changes, vec![change(0, 64, 0, "farmland", 0)]);
                assert_eq!((p.sound_block, p.consumed), (0, 0));
            }
            // The side of the block works too, the underside doesn't.
            assert!(use_item(&w, hoe, 0, (0, 64, 0), 3, 0.0).is_some());
            assert_eq!(use_item(&w, hoe, 0, (0, 64, 0), 0, 0.0), None);
            let u = item_use(&w, false, hoe, 0, (0, 64, 0), 1);
            let step = UseSound {
                kind: UseSoundKind::Step(id::FARMLAND),
                x: 0,
                y: 64,
                z: 0,
            };
            assert_eq!((u.result, u.sound, u.item_damage), (true, Some(step), 1));
            // A client world plays the sound and waits for the server.
            let u = item_use(&w, true, hoe, 0, (0, 64, 0), 1);
            assert!(u.result && u.changes.is_empty() && u.item_damage == 0);
            assert_eq!(u.sound, Some(step));
        }
        let covered = world(&[(0, 64, 0, "grass", 0), (0, 65, 0, "tallgrass", 1)]);
        assert_eq!(use_item(&covered, hoe, 0, (0, 64, 0), 1, 0.0), None);
        let stone = world(&[(0, 64, 0, "stone", 0)]);
        assert_eq!(use_item(&stone, hoe, 0, (0, 64, 0), 1, 0.0), None);

        // Flint and steel: fire into air, one use either way.
        let flint = item::FLINT_AND_STEEL;
        let p = use_item(&stone, flint, 0, (0, 64, 0), 1, 0.0).expect("fire");
        assert_eq!(p.changes, vec![change(0, 65, 0, "fire", 0)]);
        assert_eq!((p.sound_block, p.consumed), (0, 0));
        let u = item_use(&stone, false, flint, 0, (0, 64, 0), 1);
        let ignite = UseSound {
            kind: UseSoundKind::FireIgnite,
            x: 0,
            y: 65,
            z: 0,
        };
        assert_eq!((u.sound, u.item_damage, u.consumed), (Some(ignite), 1, 0));
        let full = world(&[(0, 64, 0, "stone", 0), (0, 65, 0, "tallgrass", 1)]);
        let u = item_use(&full, false, flint, 0, (0, 64, 0), 1);
        assert!(u.result && u.changes.is_empty() && u.sound.is_none());
        assert_eq!(u.item_damage, 1);
        // The client lights the fire as well.
        let u = item_use(&stone, true, flint, 0, (0, 64, 0), 1);
        assert_eq!(u.changes, vec![change(0, 65, 0, "fire", 0)]);

        // Fire charges are used up, except in creative mode, and only the
        // server lights the fire.
        let charge = item::FIRE_CHARGE;
        let p = use_item(&stone, charge, 0, (0, 64, 0), 5, 0.0).expect("fire");
        assert_eq!(p.changes, vec![change(1, 64, 0, "fire", 0)]);
        assert_eq!(p.consumed, 1);
        let creative = Placer {
            creative: true,
            ..placer(0.0)
        };
        let p = use_item_on_block(&stone, charge, 0, 0, 64, 0, 5, MIDDLE, &creative, &|_| true);
        assert_eq!(p.unwrap().consumed, 0);
        let u = item_use(&stone, true, charge, 0, (0, 64, 0), 5);
        assert!(u.result && u.changes.is_empty() && u.consumed == 0);
    }

    #[test]
    fn redstone_dust_and_cocoa_beans() {
        let dust = item::REDSTONE;
        let w = world(&[(0, 64, 0, "stone", 0)]);
        let p = use_item(&w, dust, 0, (0, 64, 0), 1, 0.0).expect("wire");
        assert_eq!(p.changes, vec![change(0, 65, 0, "redstone_wire", 0)]);
        assert_eq!((p.sound_block, p.consumed), (0, 1));
        // Into air without a floor: true, but nothing placed or used up.
        let u = item_use(&w, false, dust, 0, (0, 64, 0), 2);
        assert!(u.result && u.changes.is_empty() && u.consumed == 0);
        // Not into anything but air — except a snow layer, which the wire
        // replaces whatever its height.
        let grass = world(&[(0, 64, 0, "stone", 0), (0, 65, 0, "tallgrass", 1)]);
        assert!(!item_use(&grass, false, dust, 0, (0, 64, 0), 1).result);
        let snow = world(&[(0, 64, 0, "stone", 0), (0, 65, 0, "snow_layer", 3)]);
        assert_eq!(
            placed(use_item(&snow, dust, 0, (0, 65, 0), 2, 0.0)),
            change(0, 65, 0, "redstone_wire", 0)
        );
        // Glowstone holds wire, glass doesn't.
        let glow = world(&[(0, 64, 0, "glowstone", 0)]);
        assert!(use_item(&glow, dust, 0, (0, 64, 0), 1, 0.0).is_some());
        let glass = world(&[(0, 64, 0, "glass", 0)]);
        assert_eq!(use_item(&glass, dust, 0, (0, 64, 0), 1, 0.0), None);

        // Cocoa beans are dye 3 and go on the sides of jungle logs.
        let log = world(&[(0, 64, 0, "log", 3)]);
        let cocoa = |side: u8| use_item(&log, item::DYE, 3, (0, 64, 0), side, 0.0);
        let p = cocoa(2).expect("cocoa");
        assert_eq!(p.changes, vec![change(0, 64, -1, "cocoa", 0)]);
        assert_eq!((p.sound_block, p.consumed), (0, 1));
        assert_eq!(placed(cocoa(3)), change(0, 64, 1, "cocoa", 2));
        assert_eq!(placed(cocoa(4)), change(-1, 64, 0, "cocoa", 3));
        assert_eq!(placed(cocoa(5)), change(1, 64, 0, "cocoa", 1));
        assert_eq!(cocoa(0), None);
        assert_eq!(cocoa(1), None);
        // The pod hangs on the log it was put on.
        for side in 2..6 {
            let mut w = log.clone();
            let c = placed(cocoa(side));
            w.set(c.x, c.y, c.z, c.id, c.meta);
            assert!(can_block_stay(&w, c.x, c.y, c.z), "side {side}");
        }
        // Other dyes and other logs do nothing.
        assert_eq!(use_item(&log, item::DYE, 4, (0, 64, 0), 2, 0.0), None);
        let oak = world(&[(0, 64, 0, "log", 0)]);
        assert_eq!(use_item(&oak, item::DYE, 3, (0, 64, 0), 2, 0.0), None);
        let sideways = world(&[(0, 64, 0, "log", 7)]);
        assert!(use_item(&sideways, item::DYE, 3, (0, 64, 0), 2, 0.0).is_some());
    }

    #[test]
    fn bone_meal_takes_to_the_growable_blocks() {
        let takes =
            |blocks: &[(i32, i32, i32, &str, u8)], y: i32| can_fertilize(&world(blocks), 0, y, 0);
        for (name, meta) in [
            ("sapling", 0),
            ("sapling", 13),
            ("grass", 0),
            ("brown_mushroom", 0),
            ("red_mushroom", 0),
        ] {
            assert!(takes(&[(0, 64, 0, name, meta)], 64), "{name}");
        }
        for name in ["wheat", "carrots", "potatoes", "pumpkin_stem", "melon_stem"] {
            assert!(takes(&[(0, 64, 0, name, 6)], 64), "{name}");
            assert!(!takes(&[(0, 64, 0, name, 7)], 64), "{name}, grown");
        }
        // Cocoa until its age (metadata bits 4 and 8) reaches 2.
        assert!(takes(&[(0, 64, 0, "cocoa", 7)], 64));
        assert!(!takes(&[(0, 64, 0, "cocoa", 11)], 64));
        // Grass and ferns, not the shrub.
        assert!(takes(&[(0, 64, 0, "tallgrass", 1)], 64));
        assert!(takes(&[(0, 64, 0, "tallgrass", 2)], 64));
        assert!(!takes(&[(0, 64, 0, "tallgrass", 0)], 64));
        // Double plants by the kind of the bottom half: the flowers, not
        // double tall grass or large ferns.
        for (kind, grows) in [
            (0, true),
            (1, true),
            (2, false),
            (3, false),
            (4, true),
            (5, true),
        ] {
            let plant = [
                (0, 64, 0, "double_plant", kind),
                (0, 65, 0, "double_plant", 8),
            ];
            assert_eq!(takes(&plant, 64), grows, "kind {kind}");
            assert_eq!(takes(&plant, 65), grows, "kind {kind}, top half");
        }
        for name in [
            "mycelium",
            "dirt",
            "nether_wart",
            "cactus",
            "reeds",
            "deadbush",
            "stone",
        ] {
            assert!(!takes(&[(0, 64, 0, name, 0)], 64), "{name}");
        }

        // ItemDye.func_150919_a: the server's use takes one and leaves the
        // growth to the world; the client's only answers true.
        let wheat = world(&[(0, 63, 0, "farmland", 7), (0, 64, 0, "wheat", 0)]);
        let server = item_use(&wheat, false, item::DYE, 15, (0, 64, 0), 1);
        assert!(server.result && server.changes.is_empty());
        assert_eq!((server.consumed, server.bone_meal), (1, Some((0, 64, 0))));
        let client = item_use(&wheat, true, item::DYE, 15, (0, 64, 0), 1);
        assert!(client.result);
        assert_eq!((client.consumed, client.bone_meal), (0, None));
        // Nothing to grow: the use passes.
        let grown = world(&[(0, 63, 0, "farmland", 7), (0, 64, 0, "wheat", 7)]);
        assert!(!item_use(&grown, false, item::DYE, 15, (0, 64, 0), 1).result);
        let stone = world(&[(0, 64, 0, "stone", 0)]);
        let u = item_use(&stone, false, item::DYE, 15, (0, 64, 0), 1);
        assert!(!u.result && u.consumed == 0 && u.bone_meal.is_none());
    }

    #[test]
    fn tripwire_hooks_attach_across_the_wire() {
        let hook = id::TRIPWIRE_HOOK;
        // From north to south: stone, the new hook, three wires hanging in
        // the air, a hook facing north, stone.
        let mut w = world(&[
            (0, 64, 0, "stone", 0),
            (0, 64, 2, "tripwire", 2),
            (0, 64, 3, "tripwire", 2),
            (0, 64, 4, "tripwire", 2),
            (0, 64, 5, "tripwire_hook", 2),
            (0, 64, 6, "stone", 0),
        ]);
        let p = use_item(&w, hook, 0, (0, 64, 0), 3, 0.0).expect("a hook");
        assert_eq!(
            p.changes,
            vec![
                change(0, 64, 1, "tripwire_hook", 4),
                change(0, 64, 5, "tripwire_hook", 6),
                change(0, 64, 2, "tripwire", 6),
                change(0, 64, 3, "tripwire", 6),
                change(0, 64, 4, "tripwire", 6),
            ]
        );
        assert_eq!((p.sound_block, p.consumed), (hook, 1));
        // A gap in the wire, or wire lying on the ground while the hook
        // hangs free: not attached.
        w.set(0, 64, 3, 0, 0);
        assert_eq!(
            placed(use_item(&w, hook, 0, (0, 64, 0), 3, 0.0)),
            change(0, 64, 1, "tripwire_hook", 0)
        );
        w.set_named(0, 64, 3, "tripwire", 0);
        assert_eq!(
            placed(use_item(&w, hook, 0, (0, 64, 0), 3, 0.0)),
            change(0, 64, 1, "tripwire_hook", 0)
        );
        // Hooks face away from their block: 0 south, 1 west, 2 north, 3
        // east.
        let w = world(&[(0, 64, 0, "stone", 0)]);
        let at = |side: u8| placed(use_item(&w, hook, 0, (0, 64, 0), side, 0.0));
        assert_eq!(at(2), change(0, 64, -1, "tripwire_hook", 2));
        assert_eq!(at(4), change(-1, 64, 0, "tripwire_hook", 1));
        assert_eq!(at(5), change(1, 64, 0, "tripwire_hook", 3));
        assert_eq!(use_item(&w, hook, 0, (0, 64, 0), 1, 0.0), None);
    }

    #[test]
    fn the_last_ender_eye_opens_the_portal() {
        let eye = item::ENDER_EYE;
        // Twelve frames around a 3×3 hole, each facing the hole, all with
        // an eye.
        let mut w = MapBlocks::new();
        for i in 1..=3 {
            w.set_named(i, 64, 0, "end_portal_frame", 4);
            w.set_named(i, 64, 4, "end_portal_frame", 2 | 4);
            w.set_named(0, 64, i, "end_portal_frame", 3 | 4);
            w.set_named(4, 64, i, "end_portal_frame", 1 | 4);
        }
        // A frame that has its eye takes no other.
        assert_eq!(use_item(&w, eye, 0, (2, 64, 0), 1, 0.0), None);
        // Two frames are empty: filling the first opens nothing.
        w.set_named(2, 64, 0, "end_portal_frame", 0);
        w.set_named(4, 64, 3, "end_portal_frame", 1);
        let p = use_item(&w, eye, 0, (2, 64, 0), 1, 0.0).expect("an eye");
        assert_eq!(p.changes, vec![change(2, 64, 0, "end_portal_frame", 4)]);
        assert_eq!((p.sound_block, p.consumed), (0, 1));
        // Filling the last one opens the portal.
        w.set_named(4, 64, 3, "end_portal_frame", 1 | 4);
        let p = use_item(&w, eye, 0, (2, 64, 0), 1, 0.0).expect("a portal");
        assert_eq!(p.changes.len(), 10);
        assert_eq!(p.changes[0], change(2, 64, 0, "end_portal_frame", 4));
        let mut portal: Vec<(i32, i32)> = p.changes[1..]
            .iter()
            .map(|c| {
                assert_eq!((c.y, c.id, c.meta), (64, id::END_PORTAL, 0));
                (c.x, c.z)
            })
            .collect();
        portal.sort_unstable();
        let inside: Vec<(i32, i32)> = (1..=3).flat_map(|x| (1..=3).map(move |z| (x, z))).collect();
        assert_eq!(portal, inside);
        // From a frame of a side column too.
        w.set_named(2, 64, 0, "end_portal_frame", 4);
        w.set_named(0, 64, 1, "end_portal_frame", 3);
        let p = use_item(&w, eye, 0, (0, 64, 1), 1, 0.0).unwrap();
        assert_eq!(p.changes.len(), 10);
        assert_eq!(p.changes[0], change(0, 64, 1, "end_portal_frame", 7));
        // A client world waits for the server.
        let u = item_use(&w, true, eye, 0, (0, 64, 1), 1);
        assert!(u.result && u.changes.is_empty());
    }

    #[test]
    fn neighbours_are_told_as_the_flags_say() {
        // The flags of the blocks a use on top of (0, 64, 0) sets, and the
        // positions it notifies explicitly.
        let told = |w: &MapBlocks, item: u16, damage: i32, side: u8| {
            let u = item_use(w, false, item, damage, (0, 64, 0), side);
            assert!(!u.changes.is_empty(), "item {item}");
            assert_eq!(u.flags.len(), u.changes.len(), "item {item}");
            (u.flags, u.notify)
        };
        let quiet = |flags: Vec<u8>| (flags, vec![]);
        let floor = world(&[(0, 64, 0, "grass", 0), (0, 64, 1, "grass", 0)]);
        // Flags 3: the neighbours hear of the block.
        assert_eq!(told(&floor, 1, 0, 1), quiet(vec![3]));
        assert_eq!(told(&floor, item::REDSTONE, 0, 1), quiet(vec![3]));
        assert_eq!(told(&floor, item::SIGN, 0, 1), quiet(vec![3]));
        assert_eq!(told(&floor, item::WOODEN_HOE, 0, 1), quiet(vec![3]));
        assert_eq!(told(&floor, item::FLINT_AND_STEEL, 0, 1), quiet(vec![3]));
        assert_eq!(told(&floor, item::BED, 0, 1), quiet(vec![3, 3]));
        let field = world(&[(0, 64, 0, "farmland", 0)]);
        assert_eq!(told(&field, item::WHEAT_SEEDS, 0, 1), quiet(vec![3]));
        // Flags 2: they don't.
        assert_eq!(told(&floor, item::SKULL, 0, 1), quiet(vec![2]));
        let jungle = world(&[(0, 64, 0, "log", 3)]);
        assert_eq!(told(&jungle, item::DYE, 3, 2), quiet(vec![2]));
        let frame = world(&[(0, 64, 0, "end_portal_frame", 0)]);
        assert_eq!(told(&frame, item::ENDER_EYE, 0, 1), quiet(vec![2]));
        let snowy = world(&[(0, 63, 0, "grass", 0), (0, 64, 0, "snow_layer", 0)]);
        let u = item_use(&snowy, false, id::SNOW_LAYER, 0, (0, 64, 0), 1);
        assert_eq!(u.changes, vec![change(0, 64, 0, "snow_layer", 1)]);
        assert_eq!((u.flags, u.notify), quiet(vec![2]));
        // The upper half of a double plant is set quietly, a chest turns
        // the chest beside it with flags 3.
        assert_eq!(told(&floor, id::DOUBLE_PLANT, 0, 1), quiet(vec![3, 2]));
        let chest = block("chest");
        let chests = world(&[(0, 64, 0, "stone", 0), (1, 65, 0, "chest", 3)]);
        assert_eq!(told(&chests, chest, 0, 1), quiet(vec![3, 3]));
        // A door is set quietly, then the neighbours of both halves hear
        // of it.
        assert_eq!(
            told(&floor, item::WOODEN_DOOR, 0, 1),
            (vec![2, 2], vec![(0, 65, 0), (0, 66, 0)])
        );
        // A tripwire hook tells the neighbours of the hook it found and of
        // the block that hook hangs on.
        let wire = world(&[
            (0, 64, 0, "stone", 0),
            (0, 64, 2, "tripwire", 2),
            (0, 64, 5, "tripwire_hook", 2),
            (0, 64, 6, "stone", 0),
        ]);
        assert_eq!(
            told(&wire, id::TRIPWIRE_HOOK, 0, 3),
            (vec![3], vec![(0, 64, 5), (0, 64, 6)])
        );
        // The calls are the same on a client world, where they tell nobody.
        let u = item_use(&floor, true, item::WOODEN_DOOR, 0, (0, 64, 0), 1);
        assert_eq!(u.flags, vec![2, 2]);
        assert_eq!(u.notify, vec![(0, 65, 0), (0, 66, 0)]);
    }

    #[test]
    fn the_metadata_a_block_is_set_with_before_it_is_turned() {
        // What the block is set with if a callback turns it afterwards, and
        // what it ends up with.
        let turned = |w: &MapBlocks, item: u16, side: u8| {
            let u = item_use(w, false, item, 0, (0, 64, 0), side);
            (u.placed_meta, u.changes[0].meta)
        };
        let floor = world(&[(0, 64, 0, "stone", 0)]);
        // Nothing turns stone, a torch or a lever on a wall.
        assert_eq!(turned(&floor, 1, 1), (None, 0));
        assert_eq!(turned(&floor, block("torch"), 1), (None, 5));
        assert_eq!(turned(&floor, block("lever"), 2), (None, 4));
        // A furnace is set with 0 and turned to the placer, a lever on the
        // floor is set with 5 and turned along the placer's view, pistons
        // start out with 7.
        assert_eq!(turned(&floor, block("furnace"), 1), (Some(0), 2));
        assert_eq!(turned(&floor, block("lever"), 1), (Some(5), 5));
        assert_eq!(turned(&floor, id::PISTON, 1).0, Some(7));
        assert_eq!(turned(&floor, id::OAK_STAIRS, 1), (Some(0), 2));
        // A chest on its own is turned to the placer; beside a chest that
        // it cannot share that facing with it is left for `onBlockAdded`.
        let chest = block("chest");
        assert_eq!(turned(&floor, chest, 1), (Some(0), 2));
        let row = world(&[(0, 64, 0, "stone", 0), (0, 65, 1, "chest", 2)]);
        assert_eq!(turned(&row, chest, 1), (None, 0));
        // `onPostBlockPlaced` of a tripwire hook sets its metadata again.
        assert_eq!(turned(&floor, id::TRIPWIRE_HOOK, 3), (Some(0), 0));
        // Items that set their blocks themselves have no such step.
        let u = item_use(&floor, false, item::WOODEN_DOOR, 0, (0, 64, 0), 1);
        assert_eq!((u.changes.len(), u.placed_meta), (2, None));
    }

    #[test]
    fn the_world_ends_at_the_build_limit() {
        // Solid blocks can't go into the top layer; a torch can.
        let w = world(&[(0, 254, 0, "stone", 0)]);
        assert_eq!(use_item(&w, 1, 0, (0, 254, 0), 1, 0.0), None);
        assert!(!item_use(&w, false, 1, 0, (0, 254, 0), 1).result);
        let torch = block("torch");
        assert_eq!(
            placed(use_item(&w, torch, 0, (0, 254, 0), 1, 0.0)),
            change(0, 255, 0, "torch", 5)
        );
        // Above the world setBlock fails: nothing placed, nothing used up,
        // but onItemUse answers true.
        let w = world(&[(0, 255, 0, "stone", 0)]);
        let u = item_use(&w, false, torch, 0, (0, 255, 0), 1);
        assert!(u.result && u.changes.is_empty() && u.consumed == 0 && u.sound.is_none());
        // Doors need the layer above them.
        let w = world(&[(0, 253, 0, "stone", 0)]);
        assert!(use_item(&w, item::WOODEN_DOOR, 0, (0, 253, 0), 1, 0.0).is_some());
        let w = world(&[(0, 254, 0, "stone", 0)]);
        assert_eq!(
            use_item(&w, item::WOODEN_DOOR, 0, (0, 254, 0), 1, 0.0),
            None
        );
    }

    #[test]
    fn the_client_checks_item_blocks_before_using_them() {
        let w = world(&[(0, 64, 0, "stone", 0)]);
        let check =
            |w: &MapBlocks, item: u16, damage: i32, pos: (i32, i32, i32), side: u8, free| {
                can_place_item_block_on_side(
                    w,
                    item,
                    damage,
                    pos.0,
                    pos.1,
                    pos.2,
                    side,
                    &|_| free,
                    &dim,
                )
            };
        assert_eq!(check(&w, 1, 0, (0, 64, 0), 1, true), Some(true));
        assert_eq!(check(&w, 1, 0, (0, 64, 0), 1, false), Some(false));
        // Only ItemBlocks are checked.
        assert_eq!(check(&w, item::REDSTONE, 0, (0, 64, 0), 1, true), None);
        assert_eq!(check(&w, item::WOODEN_DOOR, 0, (0, 64, 0), 1, true), None);
        // The block's own rules apply.
        let torch = block("torch");
        assert_eq!(check(&w, torch, 0, (0, 64, 0), 1, false), Some(true));
        assert_eq!(check(&w, torch, 0, (0, 64, 0), 0, true), Some(false));
        // A slab that completes a double slab passes without an entity
        // test.
        let slab = world(&[(0, 64, 0, "stone", 0), (0, 65, 0, "stone_slab", 3)]);
        let item = id::STONE_SLAB;
        assert_eq!(check(&slab, item, 3, (0, 65, 0), 1, false), Some(true));
        assert_eq!(check(&slab, item, 3, (0, 64, 0), 1, false), Some(true));
        assert_eq!(check(&slab, item, 1, (0, 65, 0), 1, false), Some(false));
        assert_eq!(check(&slab, item, 1, (0, 65, 0), 1, true), Some(true));
        // A snow layer of any height counts as replaced in place here,
        // unlike in onItemUse: the test is made at the layer's position.
        let snow = world(&[(0, 64, 0, "stone", 0), (0, 65, 0, "snow_layer", 3)]);
        let asked = RefCell::new(Vec::new());
        let record = |bb: &AxisAlignedBB| {
            asked.borrow_mut().push(*bb);
            true
        };
        let ok = can_place_item_block_on_side(&snow, 1, 0, 0, 65, 0, 5, &record, &dim);
        assert_eq!(ok, Some(true));
        assert_eq!(
            *asked.borrow(),
            vec![AxisAlignedBB::new(0.0, 65.0, 0.0, 1.0, 66.0, 1.0)]
        );
    }

    #[test]
    fn exact_collision_boxes_of_placed_blocks() {
        // The box the entity test gets for blocks whose
        // getCollisionBoundingBoxFromPool doesn't depend on leftovers.
        let boxed = |w: &MapBlocks, item: u16, pos: (i32, i32, i32), side: u8| {
            let asked = RefCell::new(Vec::new());
            let u = on_item_use(
                w,
                false,
                item,
                0,
                pos.0,
                pos.1,
                pos.2,
                side,
                MIDDLE,
                &placer(0.0),
                &|bb, _| {
                    asked.borrow_mut().push(*bb);
                    true
                },
                &dim,
            );
            assert!(!u.changes.is_empty(), "item {item}");
            let boxes = asked.into_inner();
            assert_eq!(boxes.len(), 1, "item {item}");
            boxes[0]
        };
        let sand = world(&[(0, 64, 0, "sand", 0)]);
        assert_eq!(
            boxed(&sand, id::CACTUS, (0, 64, 0), 1),
            AxisAlignedBB::new(0.0625, 65.0, 0.0625, 0.9375, 65.9375, 0.9375)
        );
        let stone = world(&[(0, 64, 0, "stone", 0)]);
        assert_eq!(
            boxed(&stone, id::SOUL_SAND, (0, 64, 0), 1),
            AxisAlignedBB::new(0.0, 65.0, 0.0, 1.0, 65.875, 1.0)
        );
        assert_eq!(
            boxed(&stone, id::FARMLAND, (0, 64, 0), 1),
            AxisAlignedBB::new(0.0, 65.0, 0.0, 1.0, 66.0, 1.0)
        );
        assert_eq!(
            boxed(&stone, id::CARPET, (0, 64, 0), 1),
            AxisAlignedBB::new(0.0, 65.0, 0.0, 1.0, 65.0, 1.0)
        );
        assert_eq!(
            boxed(&stone, item::CAKE, (0, 64, 0), 1),
            AxisAlignedBB::new(0.0625, 65.0, 0.0625, 0.9375, 65.4375, 0.9375)
        );
        // A fence gate put into air is tested as a closed gate along X, a
        // trapdoor as closed on the floor, a wall as a post 1.5 high.
        assert_eq!(
            boxed(&stone, id::FENCE_GATE, (0, 64, 0), 1),
            AxisAlignedBB::new(0.0, 65.0, 0.375, 1.0, 66.5, 0.625)
        );
        assert_eq!(
            boxed(&stone, block("trapdoor"), (0, 64, 0), 3),
            AxisAlignedBB::new(0.0, 64.0, 1.0, 1.0, 64.1875, 2.0)
        );
        assert_eq!(
            boxed(&stone, id::COBBLESTONE_WALL, (0, 64, 0), 1),
            AxisAlignedBB::new(0.25, 65.0, 0.25, 0.75, 66.5, 0.75)
        );
        // Beside a block the wall reaches out to it.
        assert_eq!(
            boxed(&stone, id::COBBLESTONE_WALL, (0, 64, 0), 5),
            AxisAlignedBB::new(1.0, 64.0, 0.25, 1.75, 65.5, 0.75)
        );
        // A ladder is tested where it will hang.
        assert_eq!(
            boxed(&stone, block("ladder"), (0, 64, 0), 5),
            AxisAlignedBB::new(1.0, 64.0, 0.0, 1.125, 65.0, 1.0)
        );
        // Pistons are full cubes, whatever ItemPiston's metadata 7 says.
        assert_eq!(
            boxed(&stone, id::PISTON, (0, 64, 0), 1),
            AxisAlignedBB::new(0.0, 65.0, 0.0, 1.0, 66.0, 1.0)
        );
        // Tall grass with metadata 4 in the way reads as an open gate: no
        // box, no test.
        let open = world(&[(0, 64, 0, "stone", 0), (0, 65, 0, "tallgrass", 4)]);
        let u = on_item_use(
            &open,
            false,
            id::FENCE_GATE,
            0,
            0,
            65,
            0,
            1,
            MIDDLE,
            &placer(0.0),
            &|_, _| panic!("no entity test"),
            &dim,
        );
        assert_eq!(u.changes, vec![change(0, 65, 0, "fence_gate", 0)]);
    }

    #[test]
    fn slabs_are_tested_as_lower_slabs_and_ladders_on_their_wall() {
        let w = world(&[(0, 64, 0, "stone", 0)]);
        // An upper slab (the upper half of the east face was hit) is still
        // tested with the lower half of its block.
        let asked = RefCell::new(Vec::new());
        let hit = [1.0, 0.75, 0.5];
        let p = use_item_on_block(
            &w,
            id::STONE_SLAB,
            0,
            0,
            64,
            0,
            5,
            hit,
            &placer(0.0),
            &|bb| {
                asked.borrow_mut().push(*bb);
                true
            },
        );
        assert_eq!(placed(p), change(1, 64, 0, "stone_slab", 8));
        assert_eq!(
            *asked.borrow(),
            vec![AxisAlignedBB::new(1.0, 64.0, 0.0, 2.0, 64.5, 1.0)]
        );
        // So is the client's check, and a double slab is a full cube.
        let boxed = |item: u16, side: u8| {
            let asked = RefCell::new(Vec::new());
            let record = |bb: &AxisAlignedBB| {
                asked.borrow_mut().push(*bb);
                true
            };
            let ok = can_place_item_block_on_side(&w, item, 0, 0, 64, 0, side, &record, &dim);
            assert_eq!(ok, Some(true));
            let boxes = asked.into_inner();
            assert_eq!(boxes.len(), 1);
            boxes[0]
        };
        assert_eq!(
            boxed(id::STONE_SLAB, 0),
            AxisAlignedBB::new(0.0, 63.0, 0.0, 1.0, 63.5, 1.0)
        );
        assert_eq!(
            boxed(id::DOUBLE_STONE_SLAB, 1),
            AxisAlignedBB::new(0.0, 65.0, 0.0, 1.0, 66.0, 1.0)
        );
        // The check knows the wall a ladder will hang on: a player standing
        // in that block is not in its way.
        assert_eq!(
            boxed(block("ladder"), 2),
            AxisAlignedBB::new(0.0, 64.0, -0.125, 1.0, 65.0, 0.0)
        );
        // A ladder that replaces a block with a ladder's metadata is tested
        // with the bounds for that metadata instead, as in vanilla: tall
        // grass 2 reads as a ladder on the south side of its block.
        let grassy = world(&[(0, 64, 0, "stone", 0), (1, 64, 0, "tallgrass", 2)]);
        let asked = RefCell::new(Vec::new());
        let ladder = block("ladder");
        let record = |bb: &AxisAlignedBB| {
            asked.borrow_mut().push(*bb);
            true
        };
        let ok = can_place_item_block_on_side(&grassy, ladder, 0, 0, 64, 0, 5, &record, &dim);
        assert_eq!(ok, Some(true));
        assert_eq!(
            *asked.borrow(),
            vec![AxisAlignedBB::new(1.0, 64.0, 0.875, 2.0, 65.0, 1.0)]
        );
    }

    #[test]
    fn sounds_play_where_float_arithmetic_puts_them() {
        let sound = |kind: UseSoundKind, x: i32, z: i32| UseSound { kind, x, y: 64, z }.position();
        let place = UseSoundKind::Place(1);
        assert_eq!(sound(place, 3, -2), (3.5, 64.5, -1.5));
        assert_eq!(sound(UseSoundKind::FireIgnite, 3, -2), (3.5, 64.5, -1.5));
        // Past 2²³ a float has no halves: `(float)x + 0.5F` rounds to the
        // even neighbour, a block edge. Doubles still have them.
        let far = sound(place, 12_345_679, -9_876_543);
        assert_eq!(far, (12_345_680.0, 64.5, -9_876_542.0));
        let far = sound(UseSoundKind::Step(60), 12_345_678, -9_876_544);
        assert_eq!(far, (12_345_678.0, 64.5, -9_876_544.0));
        let far = sound(UseSoundKind::FireIgnite, 12_345_679, -9_876_543);
        assert_eq!(far, (12_345_679.5, 64.5, -9_876_542.5));
    }

    #[test]
    fn solid_tops_and_normal_cubes() {
        let w = world(&[
            (0, 0, 0, "stone", 0),
            (1, 0, 0, "glass", 0),
            (2, 0, 0, "oak_stairs", 4),
            (3, 0, 0, "oak_stairs", 0),
            (4, 0, 0, "stone_slab", 8),
            (5, 0, 0, "stone_slab", 0),
            (6, 0, 0, "double_stone_slab", 0),
            (7, 0, 0, "hopper", 0),
            (8, 0, 0, "snow_layer", 7),
            (9, 0, 0, "snow_layer", 6),
            (10, 0, 0, "redstone_block", 0),
            (11, 0, 0, "leaves", 0),
            (12, 0, 0, "glowstone", 0),
        ]);
        let tops: Vec<bool> = (0..14)
            .map(|x| does_block_have_solid_top_surface(&w, x, 0, 0))
            .collect();
        assert_eq!(
            tops,
            [
                true, false, true, false, true, false, true, true, true, false, true, false, false,
                false
            ]
        );
        assert!(is_block_normal_cube(&w, 0, 0, 0));
        assert!(!is_block_normal_cube(&w, 1, 0, 0));
        assert!(!is_block_normal_cube(&w, 5, 0, 0));
        assert!(is_block_normal_cube(&w, 6, 0, 0));
        // A redstone block is a power source: not a normal cube for
        // Block.isNormalCube, but one for World.isBlockNormalCubeDefault.
        assert!(!is_block_normal_cube(&w, 10, 0, 0));
        assert!(is_block_normal_cube_default(&w, 10, 0, 0, false));
        assert!(!is_block_normal_cube_default(&w, 13, 0, 0, true));

        // Where the chunk isn't loaded the default answers.
        struct Unloaded;
        impl BlockAccess for Unloaded {
            fn block_id(&self, _: i32, _: i32, _: i32) -> u16 {
                0
            }
            fn block_meta(&self, _: i32, _: i32, _: i32) -> u8 {
                0
            }
            fn block_exists(&self, _: i32, _: i32) -> bool {
                false
            }
        }
        assert!(is_block_normal_cube_default(&Unloaded, 0, 0, 0, true));
        assert!(!is_block_normal_cube_default(&Unloaded, 0, 0, 0, false));
        // Falling blocks fall through air, fire and liquids.
        let w = world(&[
            (0, 0, 0, "fire", 0),
            (1, 0, 0, "water", 0),
            (2, 0, 0, "flowing_lava", 2),
            (3, 0, 0, "tallgrass", 1),
            (4, 0, 0, "torch", 5),
        ]);
        let through: Vec<bool> = (0..6).map(|x| can_fall_through(&w, x, 0, 0)).collect();
        assert_eq!(through, [true, true, true, false, false, true]);
    }

    #[test]
    fn a_torch_drops_when_its_support_goes() {
        use NeighborEffect::{Drop, None};
        // On the east face of a block: metadata 1, held from the west.
        let mut w = world(&[(0, 64, 0, "stone", 0), (1, 64, 0, "torch", 1)]);
        assert_eq!(on_neighbor_change(&w, 1, 64, 0), None);
        w.set(0, 64, 0, 0, 0);
        assert_eq!(on_neighbor_change(&w, 1, 64, 0), Drop);
        // A floor doesn't hold a torch that leans on a wall.
        w.set_named(1, 63, 0, "stone", 0);
        assert_eq!(on_neighbor_change(&w, 1, 64, 0), Drop);
        // Every facing: a normal cube holds, glass only holds from below,
        // air never.
        for (meta, (dx, dy, dz)) in [
            (1, (-1, 0, 0)),
            (2, (1, 0, 0)),
            (3, (0, 0, -1)),
            (4, (0, 0, 1)),
            (5, (0, -1, 0)),
        ] {
            for torch in ["torch", "redstone_torch", "unlit_redstone_torch"] {
                let mut w = world(&[(dx, 64 + dy, dz, "stone", 0), (0, 64, 0, torch, meta)]);
                assert_eq!(on_neighbor_change(&w, 0, 64, 0), None, "{torch} {meta}");
                w.set_named(dx, 64 + dy, dz, "glass", 0);
                let expected = if meta == 5 { None } else { Drop };
                assert_eq!(on_neighbor_change(&w, 0, 64, 0), expected, "{torch} {meta}");
                w.set(dx, 64 + dy, dz, 0, 0);
                assert_eq!(on_neighbor_change(&w, 0, 64, 0), Drop, "{torch} {meta}");
            }
        }
        // A torch still waiting for onBlockAdded (metadata 0) stays while
        // anything could hold it.
        let w = world(&[(0, 63, 0, "fence", 0), (0, 64, 0, "torch", 0)]);
        assert_eq!(on_neighbor_change(&w, 0, 64, 0), None);
        assert_eq!(Drop.update_flags(block("torch")), 3);
    }

    #[test]
    fn plants_drop_without_their_soil() {
        use NeighborEffect::{Drop, None};
        let mut w = world(&[(0, 64, 0, "grass", 0), (0, 65, 0, "yellow_flower", 0)]);
        assert!(can_block_stay(&w, 0, 65, 0));
        assert_eq!(on_neighbor_change(&w, 0, 65, 0), None);
        w.set_named(0, 64, 0, "stone", 0);
        assert!(!can_block_stay(&w, 0, 65, 0));
        assert_eq!(on_neighbor_change(&w, 0, 65, 0), Drop);
        w.set(0, 64, 0, 0, 0);
        assert_eq!(on_neighbor_change(&w, 0, 65, 0), Drop);
        // Plants go without telling their neighbours.
        assert_eq!(Drop.update_flags(block("yellow_flower")), 2);

        let stays = |plant: &str, plant_meta: u8, ground: &str, ground_meta: u8| {
            let w = world(&[
                (0, 64, 0, ground, ground_meta),
                (0, 65, 0, plant, plant_meta),
            ]);
            let stay = can_block_stay(&w, 0, 65, 0);
            let effect = on_neighbor_change(&w, 0, 65, 0);
            assert_eq!(effect == None, stay, "{plant} on {ground}");
            stay
        };
        assert!(stays("sapling", 3, "dirt", 0));
        assert!(stays("tallgrass", 1, "farmland", 0));
        assert!(!stays("tallgrass", 1, "sand", 0));
        assert!(stays("deadbush", 0, "sand", 0));
        assert!(stays("deadbush", 0, "stained_hardened_clay", 4));
        assert!(!stays("deadbush", 0, "grass", 0));
        for crop in ["wheat", "carrots", "potatoes", "pumpkin_stem", "melon_stem"] {
            assert!(stays(crop, 3, "farmland", 0));
            assert!(!stays(crop, 3, "dirt", 0));
        }
        assert!(stays("nether_wart", 0, "soul_sand", 0));
        assert!(!stays("nether_wart", 0, "farmland", 0));
        assert!(stays("red_mushroom", 0, "stone", 0));
        assert!(stays("red_mushroom", 0, "mycelium", 0));
        assert!(!stays("red_mushroom", 0, "glass", 0));
        // Lily pads sit on water sources of either kind of water block.
        assert!(stays("waterlily", 0, "water", 0));
        assert!(stays("waterlily", 0, "flowing_water", 0));
        assert!(!stays("waterlily", 0, "water", 1));
        assert!(!stays("waterlily", 0, "ice", 0));
        // Reeds, cactus, carpet.
        assert!(stays("reeds", 0, "reeds", 0));
        assert!(!stays("reeds", 0, "sand", 0));
        assert!(stays("carpet", 0, "glass", 0));
        // The classes without a rule of their own always can.
        assert!(can_block_stay(&world(&[(0, 65, 0, "torch", 5)]), 0, 65, 0));
        // For a block that isn't there yet.
        let grass = world(&[(0, 64, 0, "grass", 0)]);
        assert!(can_block_stay_as(&grass, id::RED_FLOWER, 0, 65, 0));
        assert!(!can_block_stay_as(&grass, id::NETHER_WART, 0, 65, 0));
    }

    #[test]
    fn double_plants_go_together() {
        use NeighborEffect::{Drop, DropWithAbove, None, Remove};
        let mut w = world(&[
            (0, 64, 0, "grass", 0),
            (0, 65, 0, "double_plant", 2),
            (0, 66, 0, "double_plant", 8),
        ]);
        assert_eq!(on_neighbor_change(&w, 0, 65, 0), None);
        assert_eq!(on_neighbor_change(&w, 0, 66, 0), None);
        // Without soil the lower half drops and takes the upper half along.
        w.set_named(0, 64, 0, "stone", 0);
        assert_eq!(on_neighbor_change(&w, 0, 65, 0), DropWithAbove);
        assert_eq!(on_neighbor_change(&w, 0, 66, 0), None);
        assert_eq!(DropWithAbove.update_flags(id::DOUBLE_PLANT), 2);
        // Either half goes without the other; only the lower half drops.
        let mut w = world(&[(0, 64, 0, "grass", 0), (0, 66, 0, "double_plant", 8)]);
        assert_eq!(on_neighbor_change(&w, 0, 66, 0), Remove);
        w.set(0, 66, 0, 0, 0);
        w.set_named(0, 65, 0, "double_plant", 2);
        assert_eq!(on_neighbor_change(&w, 0, 65, 0), Drop);
    }

    #[test]
    fn falling_blocks_fall_when_nothing_is_below() {
        use NeighborEffect::{Fall, None};
        for name in ["sand", "gravel", "anvil", "dragon_egg"] {
            let mut w = world(&[(0, 64, 0, name, 0)]);
            assert_eq!(on_neighbor_change(&w, 0, 64, 0), Fall, "{name}");
            for below in ["water", "flowing_lava", "fire"] {
                w.set_named(0, 63, 0, below, 0);
                assert_eq!(
                    on_neighbor_change(&w, 0, 64, 0),
                    Fall,
                    "{name} over {below}"
                );
            }
            // A torch or a flower holds sand up.
            for below in ["stone", "torch", "yellow_flower", "snow_layer"] {
                w.set_named(0, 63, 0, below, 0);
                assert_eq!(on_neighbor_change(&w, 0, 64, 0), None, "{name} on {below}");
            }
        }
        // Into the void as well.
        let w = world(&[(0, 0, 0, "sand", 0)]);
        assert_eq!(on_neighbor_change(&w, 0, 0, 0), Fall);
        // The delay of the block update that lets them fall.
        for name in ["sand", "gravel", "anvil"] {
            assert_eq!(falling_tick_rate(block(name)), Some(2), "{name}");
        }
        assert_eq!(falling_tick_rate(block("dragon_egg")), Some(5));
        assert_eq!(falling_tick_rate(block("stone")), Option::None);
        assert_eq!(falling_tick_rate(0), Option::None);
    }

    #[test]
    fn farmland_turns_to_dirt_under_a_solid_block() {
        use NeighborEffect::{None, Set};
        let mut w = world(&[(0, 64, 0, "farmland", 7)]);
        assert_eq!(on_neighbor_change(&w, 0, 64, 0), None);
        w.set_named(0, 65, 0, "wheat", 3);
        assert_eq!(on_neighbor_change(&w, 0, 64, 0), None);
        w.set_named(0, 65, 0, "stone", 0);
        assert_eq!(on_neighbor_change(&w, 0, 64, 0), Set(id::DIRT, 0));
        assert_eq!(Set(id::DIRT, 0).update_flags(id::FARMLAND), 3);
        // Glass is a solid material too.
        w.set_named(0, 65, 0, "glass", 0);
        assert_eq!(on_neighbor_change(&w, 0, 64, 0), Set(id::DIRT, 0));
    }

    #[test]
    fn door_halves_need_each_other_and_a_floor() {
        use NeighborEffect::{Drop, DropWithAbove, None, Remove};
        for door in ["wooden_door", "iron_door"] {
            let whole = world(&[
                (0, 64, 0, "stone", 0),
                (0, 65, 0, door, 1),
                (0, 66, 0, door, 8),
            ]);
            assert_eq!(on_neighbor_change(&whole, 0, 65, 0), None);
            assert_eq!(on_neighbor_change(&whole, 0, 66, 0), None);
            // The bottom half is gone: the top half goes without a drop.
            let mut w = whole.clone();
            w.set(0, 65, 0, 0, 0);
            assert_eq!(on_neighbor_change(&w, 0, 66, 0), Remove);
            // The top half is gone: the bottom half drops the door.
            let mut w = whole.clone();
            w.set(0, 66, 0, 0, 0);
            assert_eq!(on_neighbor_change(&w, 0, 65, 0), Drop);
            // The floor is gone: both go, one door drops.
            let mut w = whole.clone();
            w.set(0, 64, 0, 0, 0);
            assert_eq!(on_neighbor_change(&w, 0, 65, 0), DropWithAbove);
            assert_eq!(on_neighbor_change(&w, 0, 66, 0), Remove);
            // Glass is no floor for a door.
            w.set_named(0, 64, 0, "glass", 0);
            assert_eq!(on_neighbor_change(&w, 0, 65, 0), DropWithAbove);
            // A door of the other kind doesn't count as the other half.
            let other = if door == "wooden_door" {
                "iron_door"
            } else {
                "wooden_door"
            };
            let mut w = whole.clone();
            w.set_named(0, 66, 0, other, 8);
            assert_eq!(on_neighbor_change(&w, 0, 65, 0), Drop);
            assert_eq!(on_neighbor_change(&w, 0, 66, 0), Remove);
        }
    }

    #[test]
    fn attached_blocks_drop_without_their_block() {
        use NeighborEffect::{Drop, None};
        // (block, metadata, where its support is)
        let cases = [
            ("ladder", 2, (0, 0, 1)),
            ("ladder", 3, (0, 0, -1)),
            ("ladder", 4, (1, 0, 0)),
            ("ladder", 5, (-1, 0, 0)),
            ("lever", 1, (-1, 0, 0)),
            ("lever", 2 | 8, (1, 0, 0)),
            ("lever", 3, (0, 0, -1)),
            ("lever", 4, (0, 0, 1)),
            ("lever", 5, (0, -1, 0)),
            ("lever", 6 | 8, (0, -1, 0)),
            ("lever", 0, (0, 1, 0)),
            ("lever", 7, (0, 1, 0)),
            ("stone_button", 1, (-1, 0, 0)),
            ("stone_button", 2 | 8, (1, 0, 0)),
            ("wooden_button", 3, (0, 0, -1)),
            ("wooden_button", 4, (0, 0, 1)),
            ("wall_sign", 2, (0, 0, 1)),
            ("wall_sign", 3, (0, 0, -1)),
            ("wall_sign", 4, (1, 0, 0)),
            ("wall_sign", 5, (-1, 0, 0)),
            ("standing_sign", 9, (0, -1, 0)),
            ("trapdoor", 0, (0, 0, 1)),
            ("trapdoor", 1 | 8, (0, 0, -1)),
            ("trapdoor", 2 | 4, (1, 0, 0)),
            ("trapdoor", 3, (-1, 0, 0)),
            ("tripwire_hook", 0, (0, 0, -1)),
            ("tripwire_hook", 1 | 4, (1, 0, 0)),
            ("tripwire_hook", 2, (0, 0, 1)),
            ("tripwire_hook", 3, (-1, 0, 0)),
            ("rail", 0, (0, -1, 0)),
            ("golden_rail", 9, (0, -1, 0)),
            ("detector_rail", 1, (0, -1, 0)),
            ("activator_rail", 0, (0, -1, 0)),
            ("stone_pressure_plate", 0, (0, -1, 0)),
            ("light_weighted_pressure_plate", 3, (0, -1, 0)),
            ("redstone_wire", 9, (0, -1, 0)),
            ("unpowered_repeater", 5, (0, -1, 0)),
            ("powered_comparator", 2, (0, -1, 0)),
            ("flower_pot", 0, (0, -1, 0)),
            ("carpet", 3, (0, -1, 0)),
            ("snow_layer", 2, (0, -1, 0)),
        ];
        for (name, meta, (dx, dy, dz)) in cases {
            let mut w = world(&[(dx, 64 + dy, dz, "stone", 0), (0, 64, 0, name, meta)]);
            assert_eq!(on_neighbor_change(&w, 0, 64, 0), None, "{name} {meta}");
            w.set(dx, 64 + dy, dz, 0, 0);
            assert_eq!(on_neighbor_change(&w, 0, 64, 0), Drop, "{name} {meta}");
            // Support on some other side doesn't help.
            let (ox, oy, oz) = if dy != 0 { (1, 0, 0) } else { (-dx, 0, -dz) };
            w.set_named(ox, 64 + oy, oz, "stone", 0);
            assert_eq!(on_neighbor_change(&w, 0, 64, 0), Drop, "{name} {meta}");
        }
        // A ladder with a metadata it can't have drops.
        let w = world(&[(1, 64, 0, "stone", 0), (0, 64, 0, "ladder", 0)]);
        assert_eq!(on_neighbor_change(&w, 0, 64, 0), Drop);
        // Sloped rails need the block they climb to.
        for (meta, (dx, dz)) in [(2, (1, 0)), (3, (-1, 0)), (4, (0, -1)), (5, (0, 1))] {
            let mut w = world(&[
                (0, 63, 0, "stone", 0),
                (dx, 64, dz, "stone", 0),
                (0, 64, 0, "rail", meta),
            ]);
            assert_eq!(on_neighbor_change(&w, 0, 64, 0), None, "rail {meta}");
            w.set(dx, 64, dz, 0, 0);
            assert_eq!(on_neighbor_change(&w, 0, 64, 0), Drop, "rail {meta}");
            // Powered rails keep the shape under the power bit; plain rails
            // have curves at 8 and 9.
            w.set_named(0, 64, 0, "golden_rail", meta | 8);
            assert_eq!(on_neighbor_change(&w, 0, 64, 0), Drop, "golden rail {meta}");
            w.set_named(0, 64, 0, "rail", 8);
            assert_eq!(on_neighbor_change(&w, 0, 64, 0), None);
        }
        // What counts as support differs: signs want a solid material,
        // plates take fences, wire takes glowstone, trapdoors take slabs.
        let on = |name: &str, meta: u8, ground: &str| {
            let w = world(&[(0, 63, 0, ground, 0), (0, 64, 0, name, meta)]);
            on_neighbor_change(&w, 0, 64, 0)
        };
        assert_eq!(on("standing_sign", 0, "glass"), None);
        assert_eq!(on("standing_sign", 0, "torch"), Drop);
        assert_eq!(on("wooden_pressure_plate", 0, "fence"), None);
        assert_eq!(on("wooden_pressure_plate", 0, "nether_brick_fence"), None);
        assert_eq!(on("wooden_pressure_plate", 0, "glass"), Drop);
        assert_eq!(on("redstone_wire", 0, "glowstone"), None);
        assert_eq!(on("redstone_wire", 0, "glass"), Drop);
        assert_eq!(on("carpet", 0, "torch"), None);
        assert_eq!(on("snow_layer", 0, "leaves"), None);
        assert_eq!(on("snow_layer", 0, "ice"), Drop);
        let w = world(&[(0, 64, 1, "stone_slab", 0), (0, 64, 0, "trapdoor", 0)]);
        assert_eq!(on_neighbor_change(&w, 0, 64, 0), None);
        let w = world(&[(0, 64, 1, "glass", 0), (0, 64, 0, "trapdoor", 0)]);
        assert_eq!(on_neighbor_change(&w, 0, 64, 0), Drop);
    }

    #[test]
    fn tripwire_cactus_cake_and_reeds() {
        use NeighborEffect::{Destroy, Drop, None, Remove};
        // Tripwire: the suspended bit has to match what is below.
        let on_ground = world(&[(0, 63, 0, "stone", 0), (0, 64, 0, "tripwire", 0)]);
        assert_eq!(on_neighbor_change(&on_ground, 0, 64, 0), None);
        let hanging = world(&[(0, 64, 0, "tripwire", 2)]);
        assert_eq!(on_neighbor_change(&hanging, 0, 64, 0), None);
        let fell = world(&[(0, 64, 0, "tripwire", 0)]);
        assert_eq!(on_neighbor_change(&fell, 0, 64, 0), Drop);
        let buried = world(&[(0, 63, 0, "stone", 0), (0, 64, 0, "tripwire", 2)]);
        assert_eq!(on_neighbor_change(&buried, 0, 64, 0), Drop);
        // A cactus breaks beside a solid block and off its sand.
        let mut w = world(&[(0, 63, 0, "sand", 0), (0, 64, 0, "cactus", 0)]);
        assert_eq!(on_neighbor_change(&w, 0, 64, 0), None);
        w.set_named(1, 64, 0, "torch", 5);
        assert_eq!(on_neighbor_change(&w, 0, 64, 0), None);
        w.set_named(1, 64, 0, "glass", 0);
        assert_eq!(on_neighbor_change(&w, 0, 64, 0), Destroy);
        w.set(1, 64, 0, 0, 0);
        w.set_named(0, 63, 0, "dirt", 0);
        assert_eq!(on_neighbor_change(&w, 0, 64, 0), Destroy);
        assert_eq!(Destroy.update_flags(id::CACTUS), 3);
        // A cake just disappears.
        let mut w = world(&[(0, 63, 0, "stone", 0), (0, 64, 0, "cake", 2)]);
        assert_eq!(on_neighbor_change(&w, 0, 64, 0), None);
        w.set_named(0, 63, 0, "torch", 5);
        assert_eq!(on_neighbor_change(&w, 0, 64, 0), Remove);
        // Reeds drop when the water goes.
        let mut w = world(&[
            (0, 63, 0, "sand", 0),
            (1, 63, 0, "water", 0),
            (0, 64, 0, "reeds", 0),
            (0, 65, 0, "reeds", 0),
        ]);
        assert_eq!(on_neighbor_change(&w, 0, 64, 0), None);
        assert_eq!(on_neighbor_change(&w, 0, 65, 0), None);
        w.set(1, 63, 0, 0, 0);
        assert_eq!(on_neighbor_change(&w, 0, 64, 0), Drop);
        assert_eq!(on_neighbor_change(&w, 0, 65, 0), None);
        // Cocoa needs its jungle log.
        let mut w = world(&[(0, 64, 1, "log", 3), (0, 64, 0, "cocoa", 8)]);
        assert_eq!(on_neighbor_change(&w, 0, 64, 0), None);
        w.set_named(0, 64, 1, "log", 0);
        assert_eq!(on_neighbor_change(&w, 0, 64, 0), Drop);
        assert_eq!(Drop.update_flags(id::COCOA), 2);
    }

    #[test]
    fn vines_lose_unsupported_sides() {
        use NeighborEffect::{Drop, None, Set};
        let vine = id::VINE;
        // South (bit 1) and west (bit 2), both backed.
        let mut w = world(&[
            (0, 64, 1, "stone", 0),
            (-1, 64, 0, "stone", 0),
            (0, 64, 0, "vine", 3),
        ]);
        assert_eq!(on_neighbor_change(&w, 0, 64, 0), None);
        w.set(-1, 64, 0, 0, 0);
        assert_eq!(on_neighbor_change(&w, 0, 64, 0), Set(vine, 1));
        assert_eq!(Set(vine, 1).update_flags(vine), 2);
        w.set(0, 64, 1, 0, 0);
        assert_eq!(on_neighbor_change(&w, 0, 64, 0), Drop);
        assert_eq!(Drop.update_flags(vine), 3);
        // A vine above with the same side keeps the side hanging.
        w.set_named(0, 65, 0, "vine", 1);
        assert_eq!(on_neighbor_change(&w, 0, 64, 0), Set(vine, 1));
        // A block above keeps a vine that has lost all its sides.
        w.set_named(0, 65, 0, "stone", 0);
        assert_eq!(on_neighbor_change(&w, 0, 64, 0), Set(vine, 0));
        w.set_named(0, 64, 0, "vine", 0);
        assert_eq!(on_neighbor_change(&w, 0, 64, 0), None);
        w.set(0, 65, 0, 0, 0);
        assert_eq!(on_neighbor_change(&w, 0, 64, 0), Drop);
    }

    #[test]
    fn beds_pistons_and_fire() {
        use NeighborEffect::{Drop, None, Remove};
        // Foot at the origin, head to the south (direction 0).
        let bed = world(&[(0, 64, 0, "bed", 0), (0, 64, 1, "bed", 8)]);
        assert_eq!(on_neighbor_change(&bed, 0, 64, 0), None);
        assert_eq!(on_neighbor_change(&bed, 0, 64, 1), None);
        // The foot drops the bed, the head just goes.
        let mut w = bed.clone();
        w.set(0, 64, 1, 0, 0);
        assert_eq!(on_neighbor_change(&w, 0, 64, 0), Drop);
        let mut w = bed.clone();
        w.set(0, 64, 0, 0, 0);
        assert_eq!(on_neighbor_change(&w, 0, 64, 1), Remove);
        // A bed towards the west (direction 1).
        let w = world(&[(0, 64, 0, "bed", 1), (-1, 64, 0, "bed", 9)]);
        assert_eq!(on_neighbor_change(&w, 0, 64, 0), None);
        assert_eq!(on_neighbor_change(&w, -1, 64, 0), None);

        // A piston head facing up needs the piston below it.
        let mut w = world(&[(0, 64, 0, "sticky_piston", 9), (0, 65, 0, "piston_head", 9)]);
        assert_eq!(on_neighbor_change(&w, 0, 65, 0), None);
        w.set_named(0, 64, 0, "stone", 0);
        assert_eq!(on_neighbor_change(&w, 0, 65, 0), Remove);
        // Facing east (5) the base is to the west.
        let w = world(&[(-1, 64, 0, "piston", 13), (0, 64, 0, "piston_head", 5)]);
        assert_eq!(on_neighbor_change(&w, 0, 64, 0), None);

        // Fire stays on a solid top or beside something flammable.
        let mut w = world(&[(0, 63, 0, "stone", 0), (0, 64, 0, "fire", 0)]);
        assert_eq!(on_neighbor_change(&w, 0, 64, 0), None);
        w.set(0, 63, 0, 0, 0);
        assert_eq!(on_neighbor_change(&w, 0, 64, 0), Remove);
        // Acacia stairs don't burn in 1.7.10; planks do.
        w.set_named(0, 65, 0, "acacia_stairs", 0);
        assert_eq!(on_neighbor_change(&w, 0, 64, 0), Remove);
        w.set_named(0, 65, 0, "planks", 0);
        assert_eq!(on_neighbor_change(&w, 0, 64, 0), None);
        // Fire can be placed by the same rule.
        assert!(can_place_block_at(&w, id::FIRE, 0, 66, 0));
        assert!(!can_place_block_at(&w, id::FIRE, 5, 66, 0));
    }

    /// An obsidian frame around a 2×3 portal in the plane `z = 0`, with its
    /// inside at `x` 1..=2 and `y` 65..=67.
    fn portal_frame() -> MapBlocks {
        let mut w = MapBlocks::new();
        for x in 0..=3 {
            w.set_named(x, 64, 0, "obsidian", 0);
            w.set_named(x, 68, 0, "obsidian", 0);
        }
        for y in 65..=67 {
            w.set_named(0, y, 0, "obsidian", 0);
            w.set_named(3, y, 0, "obsidian", 0);
            w.set_named(1, y, 0, "portal", 1);
            w.set_named(2, y, 0, "portal", 1);
        }
        w
    }

    #[test]
    fn portal_blocks_need_their_frame() {
        use NeighborEffect::{None, Remove};
        let w = portal_frame();
        for x in 1..=2 {
            for y in 65..=67 {
                assert_eq!(on_neighbor_change(&w, x, y, 0), None, "{x} {y}");
            }
        }
        // The corners of the frame don't matter.
        let mut cornerless = w.clone();
        for (x, y) in [(0, 64), (3, 64), (0, 68), (3, 68)] {
            cornerless.set(x, y, 0, 0, 0);
        }
        assert_eq!(on_neighbor_change(&cornerless, 1, 66, 0), None);
        // A missing frame block or a missing portal block takes the rest.
        let mut broken = w.clone();
        broken.set(3, 66, 0, 0, 0);
        assert_eq!(on_neighbor_change(&broken, 2, 66, 0), Remove);
        assert_eq!(on_neighbor_change(&broken, 1, 65, 0), Remove);
        let mut holed = w.clone();
        holed.set(1, 65, 0, 0, 0);
        assert_eq!(on_neighbor_change(&holed, 2, 67, 0), Remove);
        // Portal blocks that say they lie along Z don't fit this frame.
        let mut turned = w.clone();
        turned.set_named(1, 66, 0, "portal", 2);
        assert_eq!(on_neighbor_change(&turned, 1, 66, 0), Remove);
        // Without an axis any frame will do.
        let mut plain = w.clone();
        plain.set_named(1, 66, 0, "portal", 0);
        assert_eq!(on_neighbor_change(&plain, 1, 66, 0), None);
        // A portal block on its own.
        let alone = world(&[(0, 64, 0, "portal", 1)]);
        assert_eq!(on_neighbor_change(&alone, 0, 64, 0), Remove);
        // The same frame along Z.
        let mut along_z = MapBlocks::new();
        for z in 0..=3 {
            along_z.set_named(0, 64, z, "obsidian", 0);
            along_z.set_named(0, 68, z, "obsidian", 0);
        }
        for y in 65..=67 {
            along_z.set_named(0, y, 0, "obsidian", 0);
            along_z.set_named(0, y, 3, "obsidian", 0);
            along_z.set_named(0, y, 1, "portal", 2);
            along_z.set_named(0, y, 2, "portal", 2);
        }
        assert_eq!(on_neighbor_change(&along_z, 0, 66, 1), None);
        assert_eq!(on_neighbor_change(&along_z, 0, 67, 2), None);
    }

    #[test]
    fn fire_in_an_empty_frame_lights_a_portal() {
        // The frame emptied, fire in its bottom corner.
        let mut w = portal_frame();
        for y in 65..=67 {
            w.set(1, y, 0, 0, 0);
            w.set(2, y, 0, 0, 0);
        }
        w.set_named(1, 65, 0, "fire", 0);
        let portal = |w: &MapBlocks, x: i32, y: i32, z: i32| {
            light_portal(w, x, y, z).map(|blocks| {
                let mut at: Vec<_> = blocks
                    .iter()
                    .map(|b| (b.x, b.y, b.z, b.id, b.meta))
                    .collect();
                at.sort();
                at
            })
        };
        let along_x: Vec<_> = (1..=2)
            .flat_map(|x| (65..=67).map(move |y| (x, y, 0, id::PORTAL, 1)))
            .collect();
        assert_eq!(portal(&w, 1, 65, 0), Some(along_x.clone()));
        // From any block inside it.
        assert_eq!(portal(&w, 2, 67, 0), Some(along_x));
        // A portal block already inside: nothing to light.
        let mut holding = w.clone();
        holding.set_named(2, 66, 0, "portal", 1);
        assert_eq!(portal(&holding, 1, 65, 0), None);
        // A gap in the frame, or none above.
        let mut gap = w.clone();
        gap.set(3, 66, 0, 0, 0);
        assert_eq!(portal(&gap, 1, 65, 0), None);
        let mut open = w.clone();
        for x in 1..=2 {
            open.set(x, 68, 0, 0, 0);
        }
        assert_eq!(portal(&open, 1, 65, 0), None);
        // Along Z the portal blocks say 2.
        let mut along_z = MapBlocks::new();
        for z in 0..=3 {
            along_z.set_named(0, 64, z, "obsidian", 0);
            along_z.set_named(0, 68, z, "obsidian", 0);
        }
        for y in 65..=67 {
            along_z.set_named(0, y, 0, "obsidian", 0);
            along_z.set_named(0, y, 3, "obsidian", 0);
        }
        along_z.set_named(0, 66, 2, "fire", 0);
        let mut want: Vec<_> = (1..=2)
            .flat_map(|z| (65..=67).map(move |y| (0, y, z, id::PORTAL, 2)))
            .collect();
        want.sort();
        assert_eq!(portal(&along_z, 0, 66, 2), Some(want));
    }

    #[test]
    fn what_burns_and_how_well() {
        let info = |name: &str| fire_info(block(name));
        for name in [
            "planks",
            "double_wooden_slab",
            "wooden_slab",
            "fence",
            "oak_stairs",
            "birch_stairs",
            "spruce_stairs",
            "jungle_stairs",
        ] {
            assert_eq!(info(name), (5, 20), "{name}");
        }
        assert_eq!(info("log"), (5, 5));
        assert_eq!(info("log2"), (5, 5));
        assert_eq!(info("leaves"), (30, 60));
        assert_eq!(info("leaves2"), (30, 60));
        assert_eq!(info("bookshelf"), (30, 20));
        assert_eq!(info("tnt"), (15, 100));
        for name in ["tallgrass", "double_plant", "yellow_flower", "red_flower"] {
            assert_eq!(info(name), (60, 100), "{name}");
        }
        assert_eq!(info("wool"), (30, 60));
        assert_eq!(info("vine"), (15, 100));
        assert_eq!(info("coal_block"), (5, 5));
        assert_eq!(info("hay_block"), (60, 20));
        assert_eq!(info("carpet"), (60, 20));
        // Left out of the 1.7.10 list.
        for name in [
            "acacia_stairs",
            "dark_oak_stairs",
            "deadbush",
            "netherrack",
            "stone",
        ] {
            assert_eq!(info(name), (0, 0), "{name}");
        }
    }

    #[test]
    fn blocks_without_support_rules_are_left_alone() {
        let names = [
            "stone",
            "glass",
            "chest",
            "furnace",
            "oak_stairs",
            "stone_slab",
            "fence",
            "water",
            "lava",
            "tnt",
            "piston",
            "hopper",
            "dispenser",
            "fence_gate",
            "leaves",
            "skull",
        ];
        for name in names {
            let w = world(&[(0, 64, 0, name, 0)]);
            assert_eq!(
                on_neighbor_change(&w, 0, 64, 0),
                NeighborEffect::None,
                "{name}"
            );
        }
        let w = MapBlocks::new();
        assert_eq!(on_neighbor_change(&w, 0, 64, 0), NeighborEffect::None);
        assert!(can_block_stay(&w, 0, 64, 0));
    }

    #[test]
    fn can_place_block_helpers() {
        let w = world(&[(0, 64, 0, "stone", 0), (0, 65, 0, "tallgrass", 1)]);
        // Block.canPlaceBlockAt: a replaceable block at the position.
        assert!(can_place_block_at(&w, 1, 0, 65, 0));
        assert!(can_place_block_at(&w, 1, 0, 66, 0));
        assert!(!can_place_block_at(&w, 1, 0, 64, 0));
        // Unregistered ids behave like air.
        assert!(can_place_block_at(&w, 200, 0, 66, 0));
        // Torches only ask for support, whatever is at the position.
        let torch = block("torch");
        assert!(can_place_block_at(&w, torch, 0, 65, 0));
        assert!(can_place_block_at(&w, torch, 1, 64, 0));
        assert!(!can_place_block_at(&w, torch, 1, 66, 0));
        // canPlaceBlockOnSide: a lever on the west face of the stone.
        let lever = block("lever");
        assert!(can_place_block_on_side(&w, lever, -1, 64, 0, 4));
        assert!(!can_place_block_on_side(&w, lever, -1, 64, 0, 5));
        assert!(can_place_block_on_side(&w, 1, -1, 64, 0, 5));
        // Piston heads can't be placed.
        assert!(!can_place_block_at(&w, id::PISTON_HEAD, 0, 66, 0));
        assert!(!can_place_block_on_side(
            &w,
            id::PISTON_EXTENSION,
            0,
            66,
            0,
            1
        ));
    }
}
