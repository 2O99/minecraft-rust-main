//! Block shapes: bounds, collision boxes and ray tracing.
//!
//! Ported from `net.minecraft.block.Block` (`setBlockBoundsBasedOnState`,
//! `getSelectedBoundingBoxFromPool`, `getCollisionBoundingBoxFromPool`,
//! `addCollisionBoxesToList`, `collisionRayTrace`, `canCollideCheck`) with
//! the overrides of the block classes, and from `net.minecraft.world.World`
//! (`getCollidingBoundingBoxes`, `func_147447_a` — the block ray trace).
//!
//! # Shared mutable bounds
//!
//! Vanilla keeps one set of bounds per block *type* (`field_149759_B` …
//! `field_149757_G`) and rewrites it from many methods, so what the default
//! `getCollisionBoundingBoxFromPool` or `getSelectedBoundingBoxFromPool`
//! reads depends on which block of that type was touched last (an anvil's
//! collision box is the box of the anvil that was last ray traced or
//! rendered). This port has no such state. Bounds are resolved per position:
//!
//! * a class with `setBlockBoundsBasedOnState` uses what that method assigns
//!   for the position;
//! * a class that never assigns bounds after its constructor uses the
//!   constructor's;
//! * a class that assigns bounds only as a side effect of another method
//!   uses what that method leaves behind in normal play: torches keep the
//!   bounds of their `collisionRayTrace`, brewing stands, cauldrons and end
//!   portal frames the `setBlockBoundsForItemRender` bounds that end their
//!   `addCollisionBoxesToList`;
//! * where a method assigns nothing for a metadata value that cannot occur
//!   in normal play (ladders, buttons, extended pistons facing 6 or 7) the
//!   constructor's bounds are used.
//!
//! Stairs keep extra state of their own, see [`block_bounds`] and
//! [`bounds_after_ray_trace`], and a moving piston block takes its shape
//! from a tile entity, see [`moving_piston_bounds`].
//!
//! # Float arithmetic
//!
//! `setBlockBounds` takes floats and widens them into double fields, and
//! several classes build their boxes from `(float)x + 0.0625F`-style
//! expressions. Both are reproduced with `f32` arithmetic that is widened
//! afterwards, so `0.4F` is `0.4000000059604645` here as it is in vanilla.
//!
//! # CheatBreaker
//!
//! This build's `Block.addCollisionBoxesToList` posts a cancelable
//! `CollisionEvent` (list, x, y, z) before it adds a box; the world border
//! adds boxes through it. [`add_collision_boxes_with_event`] and
//! [`colliding_boxes_with_event`] take that listener as a closure; the plain
//! functions behave as if nothing were subscribed.

use super::{BLOCKS, BlockAccess, BlockDef, MAX_BLOCK_ID, Material, block_by_id};
use mc_core::{MathHelper, Vec3};
use mc_physics::AxisAlignedBB;
use mc_physics::movement::CollidingBoxes;
use std::sync::OnceLock;

/// Block-local bounds: `[minX, minY, minZ, maxX, maxY, maxZ]`
/// (`Block.field_149759_B` … `field_149757_G`).
pub type Bounds = [f64; 6];

/// `setBlockBounds(0, 0, 0, 1, 1, 1)`
pub const FULL: Bounds = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];

/// `MovingObjectPosition` of type `BLOCK`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlockHit {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    /// `sideHit`: 0 = bottom (−Y), 1 = top (+Y), 2 = −Z, 3 = +Z, 4 = −X,
    /// 5 = +X.
    pub side: u8,
    /// `hitVec`, in world coordinates.
    pub pos: Vec3,
}

/// `MovingObjectPosition.typeOfHit` of a block ray trace result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitType {
    /// `MovingObjectType.MISS`: nothing was hit; the position is the last
    /// block on the ray whose `canCollideCheck` failed (the air or liquid
    /// the ray ended in, usually).
    Miss,
    /// `MovingObjectType.BLOCK`.
    Block,
}

/// `Blocks.glass`
const GLASS: u16 = 20;
/// `Blocks.piston_extension` (`BlockPistonMoving`)
const PISTON_EXTENSION: u16 = 36;
/// `Blocks.stained_glass`
const STAINED_GLASS: u16 = 95;
/// `Blocks.fence_gate`
const FENCE_GATE: u16 = 107;
/// `Blocks.stained_glass_pane`
const STAINED_GLASS_PANE: u16 = 160;

/// `Facing.offsetsXForSide`
const OFFSETS_X_FOR_SIDE: [i32; 6] = [0, 0, 0, 0, -1, 1];
/// `Facing.offsetsYForSide`
const OFFSETS_Y_FOR_SIDE: [i32; 6] = [-1, 1, 0, 0, 0, 0];
/// `Facing.offsetsZForSide`
const OFFSETS_Z_FOR_SIDE: [i32; 6] = [0, 0, -1, 1, 0, 0];

/// The classes of `net.minecraft.block`, grouped by the shape methods they
/// share.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// `Block` and every class that inherits its shape methods unchanged
    /// and keeps the constructor's full-cube bounds.
    Block,
    /// `BlockLeaves`: a plain cube whose `opaque` field differs from
    /// `isOpaqueCube` (see [`is_opaque_field`]).
    Leaves,
    Air,
    Anvil,
    PressurePlate,
    PressurePlateWeighted,
    Bed,
    BrewingStand,
    /// `BlockBush` with its own constructor bounds: `BlockFlower`.
    Bush,
    Mushroom,
    Sapling,
    /// `BlockTallGrass` and `BlockDeadBush`.
    TallGrass,
    /// `BlockCrops` (with `BlockCarrot` and `BlockPotato`) and
    /// `BlockNetherWart`, whose constructors set the same bounds.
    Crops,
    Stem,
    DoublePlant,
    LilyPad,
    Button,
    Cactus,
    Cake,
    Carpet,
    Cauldron,
    Chest,
    EnderChest,
    Cocoa,
    DaylightDetector,
    Door,
    DragonEgg,
    EnchantmentTable,
    EndPortal,
    EndPortalFrame,
    Farmland,
    Fence,
    FenceGate,
    Fire,
    FlowerPot,
    Hopper,
    Ladder,
    Lever,
    Liquid,
    Pane,
    PistonBase,
    PistonExtension,
    PistonMoving,
    Portal,
    Rail,
    RedstoneDiode,
    RedstoneWire,
    Reed,
    /// `BlockSign` with `field_149967_b` set: the standing sign.
    StandingSign,
    WallSign,
    Skull,
    /// `BlockSlab` with `field_150004_a` clear: a single slab.
    Slab,
    Snow,
    SoulSand,
    Stairs,
    Torch,
    TrapDoor,
    TripWire,
    TripWireHook,
    Vine,
    Wall,
    Web,
}

/// The [`Kind`] of a registered block, `None` for a class this file does not
/// know.
fn classify(d: &BlockDef) -> Option<Kind> {
    Some(match d.class {
        "Block"
        | "BlockStone"
        | "BlockGrass"
        | "BlockDirt"
        | "BlockWood"
        | "BlockSand"
        | "BlockGravel"
        | "BlockOre"
        | "BlockOldLog"
        | "BlockNewLog"
        | "BlockSponge"
        | "BlockGlass"
        | "BlockCompressed"
        | "BlockCompressedPowered"
        | "BlockDispenser"
        | "BlockDropper"
        | "BlockSandStone"
        | "BlockNote"
        | "BlockColored"
        | "BlockTNT"
        | "BlockBookshelf"
        | "BlockObsidian"
        | "BlockMobSpawner"
        | "BlockWorkbench"
        | "BlockFurnace"
        | "BlockRedstoneOre"
        | "BlockIce"
        | "BlockSnowBlock"
        | "BlockClay"
        | "BlockJukebox"
        | "BlockPumpkin"
        | "BlockNetherrack"
        | "BlockGlowstone"
        | "BlockStainedGlass"
        | "BlockSilverfish"
        | "BlockStoneBrick"
        | "BlockHugeMushroom"
        | "BlockMelon"
        | "BlockMycelium"
        | "BlockRedstoneLight"
        | "BlockCommandBlock"
        | "BlockBeacon"
        | "BlockQuartz"
        | "BlockHay"
        | "BlockHardenedClay"
        | "BlockPackedIce" => Kind::Block,
        "BlockOldLeaf" | "BlockNewLeaf" => Kind::Leaves,
        "BlockAir" => Kind::Air,
        "BlockAnvil" => Kind::Anvil,
        "BlockPressurePlate" => Kind::PressurePlate,
        "BlockPressurePlateWeighted" => Kind::PressurePlateWeighted,
        "BlockBed" => Kind::Bed,
        "BlockBrewingStand" => Kind::BrewingStand,
        "BlockFlower" => Kind::Bush,
        "BlockMushroom" => Kind::Mushroom,
        "BlockSapling" => Kind::Sapling,
        "BlockTallGrass" | "BlockDeadBush" => Kind::TallGrass,
        "BlockCrops" | "BlockCarrot" | "BlockPotato" | "BlockNetherWart" => Kind::Crops,
        "BlockStem" => Kind::Stem,
        "BlockDoublePlant" => Kind::DoublePlant,
        "BlockLilyPad" => Kind::LilyPad,
        "BlockButtonStone" | "BlockButtonWood" => Kind::Button,
        "BlockCactus" => Kind::Cactus,
        "BlockCake" => Kind::Cake,
        "BlockCarpet" => Kind::Carpet,
        "BlockCauldron" => Kind::Cauldron,
        "BlockChest" => Kind::Chest,
        "BlockEnderChest" => Kind::EnderChest,
        "BlockCocoa" => Kind::Cocoa,
        "BlockDaylightDetector" => Kind::DaylightDetector,
        "BlockDoor" => Kind::Door,
        "BlockDragonEgg" => Kind::DragonEgg,
        "BlockEnchantmentTable" => Kind::EnchantmentTable,
        "BlockEndPortal" => Kind::EndPortal,
        "BlockEndPortalFrame" => Kind::EndPortalFrame,
        "BlockFarmland" => Kind::Farmland,
        "BlockFence" => Kind::Fence,
        "BlockFenceGate" => Kind::FenceGate,
        "BlockFire" => Kind::Fire,
        "BlockFlowerPot" => Kind::FlowerPot,
        "BlockHopper" => Kind::Hopper,
        "BlockLadder" => Kind::Ladder,
        "BlockLever" => Kind::Lever,
        "BlockDynamicLiquid" | "BlockStaticLiquid" => Kind::Liquid,
        "BlockPane" | "BlockStainedGlassPane" => Kind::Pane,
        "BlockPistonBase" => Kind::PistonBase,
        "BlockPistonExtension" => Kind::PistonExtension,
        "BlockPistonMoving" => Kind::PistonMoving,
        "BlockPortal" => Kind::Portal,
        "BlockRail" | "BlockRailPowered" | "BlockRailDetector" => Kind::Rail,
        "BlockRedstoneRepeater" | "BlockRedstoneComparator" => Kind::RedstoneDiode,
        "BlockRedstoneWire" => Kind::RedstoneWire,
        "BlockReed" => Kind::Reed,
        // `new BlockSign(TileEntitySign.class, true)` is the standing sign.
        "BlockSign" if d.name == "standing_sign" => Kind::StandingSign,
        "BlockSign" => Kind::WallSign,
        "BlockSkull" => Kind::Skull,
        // `BlockSlab.isOpaqueCube` returns `field_150004_a`, the double
        // slab flag; a double slab is a plain cube.
        "BlockStoneSlab" | "BlockWoodSlab" if d.opaque_cube => Kind::Block,
        "BlockStoneSlab" | "BlockWoodSlab" => Kind::Slab,
        "BlockSnow" => Kind::Snow,
        "BlockSoulSand" => Kind::SoulSand,
        "BlockStairs" => Kind::Stairs,
        "BlockTorch" | "BlockRedstoneTorch" => Kind::Torch,
        "BlockTrapDoor" => Kind::TrapDoor,
        "BlockTripWire" => Kind::TripWire,
        "BlockTripWireHook" => Kind::TripWireHook,
        "BlockVine" => Kind::Vine,
        "BlockWall" => Kind::Wall,
        "BlockWeb" => Kind::Web,
        _ => return None,
    })
}

/// [`classify`], cached per block id.
fn kind_of(d: &BlockDef) -> Kind {
    static KINDS: OnceLock<[Kind; MAX_BLOCK_ID as usize + 1]> = OnceLock::new();
    let kinds = KINDS.get_or_init(|| {
        let mut kinds = [Kind::Block; MAX_BLOCK_ID as usize + 1];
        for b in BLOCKS {
            if let Some(slot) = kinds.get_mut(b.id as usize) {
                *slot = classify(b).unwrap_or(Kind::Block);
            }
        }
        kinds
    });
    kinds.get(d.id as usize).copied().unwrap_or(Kind::Block)
}

/// `Block.getBlockById`: unregistered ids are air.
fn block_for_id(id: u16) -> &'static BlockDef {
    block_by_id(id).unwrap_or(&BLOCKS[0])
}

/// `IBlockAccess.getBlock`.
fn block_at(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> &'static BlockDef {
    block_for_id(w.block_id(x, y, z))
}

/// `IBlockAccess.getBlockMetadata`.
fn meta_at(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> i32 {
    w.block_meta(x, y, z) as i32
}

/// `Material` identity (`==` on the `Material` constants).
fn same_material(a: &Material, b: &Material) -> bool {
    a.name == b.name
}

/// `Block.func_149730_j`: the `opaque` field. It is `isOpaqueCube()` as
/// evaluated inside the `Block` constructor, before any subclass field is
/// assigned, so `BlockLeaves` (`!field_150121_P`) is opaque here whatever
/// the graphics setting, and `BlockSlab` sets it for double slabs itself.
fn is_opaque_field(d: &BlockDef) -> bool {
    d.opaque_cube || kind_of(d) == Kind::Leaves
}

/// `Block.setBlockBounds`: six floats widened into the double bound fields.
fn set_block_bounds(
    min_x: f32,
    min_y: f32,
    min_z: f32,
    max_x: f32,
    max_y: f32,
    max_z: f32,
) -> Bounds {
    [
        min_x as f64,
        min_y as f64,
        min_z as f64,
        max_x as f64,
        max_y as f64,
        max_z as f64,
    ]
}

/// The body of `Block.getSelectedBoundingBoxFromPool` and
/// `Block.getCollisionBoundingBoxFromPool`: the bounds at the block's
/// position.
fn offset_bounds(b: &Bounds, x: i32, y: i32, z: i32) -> AxisAlignedBB {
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

// ---------------------------------------------------------------------------
// setBlockBoundsBasedOnState
// ---------------------------------------------------------------------------

/// `BlockAnvil.setBlockBoundsBasedOnState`
fn anvil_bounds(meta: i32) -> Bounds {
    let facing = meta & 3;
    if facing != 3 && facing != 1 {
        set_block_bounds(0.125, 0.0, 0.0, 0.875, 1.0, 1.0)
    } else {
        set_block_bounds(0.0, 0.0, 0.125, 1.0, 1.0, 0.875)
    }
}

/// `BlockBasePressurePlate.func_150063_b`; `pressed` is
/// `func_150060_c(meta) > 0`.
fn pressure_plate_bounds(pressed: bool) -> Bounds {
    let f: f32 = 0.0625;
    if pressed {
        set_block_bounds(f, 0.0, f, 1.0 - f, 0.03125, 1.0 - f)
    } else {
        set_block_bounds(f, 0.0, f, 1.0 - f, 0.0625, 1.0 - f)
    }
}

/// `BlockButton.func_150043_b`, with 600 Client's floor (5) and ceiling (0)
/// buttons. Nothing is assigned for facings 6 and 7, which no button has;
/// the constructor's bounds stand in.
fn button_bounds(meta: i32) -> Bounds {
    let facing = meta & 7;
    let pressed = (meta & 8) > 0;
    let min_y: f32 = 0.375;
    let max_y: f32 = 0.625;
    let half_width: f32 = 0.1875;
    let mut depth: f32 = 0.125;
    if pressed {
        depth = 0.0625;
    }
    if facing == 5 {
        set_block_bounds(0.3125, 0.0, 0.375, 0.6875, depth, 0.625)
    } else if facing == 0 {
        set_block_bounds(0.3125, 1.0 - depth, 0.375, 0.6875, 1.0, 0.625)
    } else if facing == 1 {
        set_block_bounds(0.0, min_y, 0.5 - half_width, depth, max_y, 0.5 + half_width)
    } else if facing == 2 {
        set_block_bounds(
            1.0 - depth,
            min_y,
            0.5 - half_width,
            1.0,
            max_y,
            0.5 + half_width,
        )
    } else if facing == 3 {
        set_block_bounds(0.5 - half_width, min_y, 0.0, 0.5 + half_width, max_y, depth)
    } else if facing == 4 {
        set_block_bounds(
            0.5 - half_width,
            min_y,
            1.0 - depth,
            0.5 + half_width,
            max_y,
            1.0,
        )
    } else {
        FULL
    }
}

/// `BlockCake.setBlockBoundsBasedOnState`
fn cake_bounds(meta: i32) -> Bounds {
    let f: f32 = 0.0625;
    let eaten = (1 + meta * 2) as f32 / 16.0;
    let height: f32 = 0.5;
    set_block_bounds(eaten, 0.0, f, 1.0 - f, height, 1.0 - f)
}

/// `BlockChest.setBlockBoundsBasedOnState`: a chest reaches out to an
/// adjacent chest of its own type.
fn chest_bounds(d: &BlockDef, w: &impl BlockAccess, x: i32, y: i32, z: i32) -> Bounds {
    if w.block_id(x, y, z - 1) == d.id {
        set_block_bounds(0.0625, 0.0, 0.0, 0.9375, 0.875, 0.9375)
    } else if w.block_id(x, y, z + 1) == d.id {
        set_block_bounds(0.0625, 0.0, 0.0625, 0.9375, 0.875, 1.0)
    } else if w.block_id(x - 1, y, z) == d.id {
        set_block_bounds(0.0, 0.0, 0.0625, 0.9375, 0.875, 0.9375)
    } else if w.block_id(x + 1, y, z) == d.id {
        set_block_bounds(0.0625, 0.0, 0.0625, 1.0, 0.875, 0.9375)
    } else {
        set_block_bounds(0.0625, 0.0, 0.0625, 0.9375, 0.875, 0.9375)
    }
}

/// `BlockCocoa.setBlockBoundsBasedOnState`
fn cocoa_bounds(meta: i32) -> Bounds {
    // BlockDirectional.func_149895_l
    let direction = meta & 3;
    // BlockCocoa.func_149987_c
    let age = (meta & 12) >> 2;
    let width = 4 + age * 2;
    let height = 5 + age * 2;
    let half = width as f32 / 2.0;
    match direction {
        0 => set_block_bounds(
            (8.0 - half) / 16.0,
            (12.0 - height as f32) / 16.0,
            (15.0 - width as f32) / 16.0,
            (8.0 + half) / 16.0,
            0.75,
            0.9375,
        ),
        1 => set_block_bounds(
            0.0625,
            (12.0 - height as f32) / 16.0,
            (8.0 - half) / 16.0,
            (1.0 + width as f32) / 16.0,
            0.75,
            (8.0 + half) / 16.0,
        ),
        2 => set_block_bounds(
            (8.0 - half) / 16.0,
            (12.0 - height as f32) / 16.0,
            0.0625,
            (8.0 + half) / 16.0,
            0.75,
            (1.0 + width as f32) / 16.0,
        ),
        _ => set_block_bounds(
            (15.0 - width as f32) / 16.0,
            (12.0 - height as f32) / 16.0,
            (8.0 - half) / 16.0,
            0.9375,
            0.75,
            (8.0 + half) / 16.0,
        ),
    }
}

/// `BlockDoor.func_150012_g`: the state of the whole door. Bits 0–1 are the
/// facing and bit 2 "open" (from the lower half), bit 3 marks the upper
/// half, bit 4 the hinge side (from the upper half).
fn door_state(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> i32 {
    let meta = meta_at(w, x, y, z);
    let top = (meta & 8) != 0;
    let (lower, upper) = if top {
        (meta_at(w, x, y - 1, z), meta)
    } else {
        (meta, meta_at(w, x, y + 1, z))
    };
    let hinge = (upper & 1) != 0;
    (lower & 7) | (if top { 8 } else { 0 }) | (if hinge { 16 } else { 0 })
}

/// `BlockDoor.func_150011_b`
fn door_bounds(state: i32) -> Bounds {
    let f: f32 = 0.1875;
    let facing = state & 3;
    let open = (state & 4) != 0;
    let hinge = (state & 16) != 0;
    let west = set_block_bounds(0.0, 0.0, 0.0, f, 1.0, 1.0);
    let east = set_block_bounds(1.0 - f, 0.0, 0.0, 1.0, 1.0, 1.0);
    let north = set_block_bounds(0.0, 0.0, 0.0, 1.0, 1.0, f);
    let south = set_block_bounds(0.0, 0.0, 1.0 - f, 1.0, 1.0, 1.0);
    match (facing, open, hinge) {
        (0, false, _) => west,
        (0, true, false) => north,
        (0, true, true) => south,
        (1, false, _) => north,
        (1, true, false) => east,
        (1, true, true) => west,
        (2, false, _) => east,
        (2, true, false) => south,
        (2, true, true) => north,
        (_, false, _) => south,
        (_, true, false) => west,
        (_, true, true) => east,
    }
}

/// `BlockFence.func_149826_e` and `BlockWall.func_150091_e`: whether fence
/// or wall `d` connects to the block at a position.
fn connects_to(d: &BlockDef, w: &impl BlockAccess, x: i32, y: i32, z: i32) -> bool {
    let n = block_at(w, x, y, z);
    n.id == d.id
        || n.id == FENCE_GATE
        || (n.material.opaque && n.render_as_normal && n.material.name != "field_151572_C")
}

/// The four connections of a fence, wall or pane: −Z, +Z, −X, +X.
#[derive(Debug, Clone, Copy)]
struct Links {
    north: bool,
    south: bool,
    west: bool,
    east: bool,
}

impl Links {
    fn any(self) -> bool {
        self.west || self.east || self.north || self.south
    }
}

/// The neighbours fence or wall `d` connects to (`func_149826_e` four times).
fn fence_links(d: &BlockDef, w: &impl BlockAccess, x: i32, y: i32, z: i32) -> Links {
    Links {
        north: connects_to(d, w, x, y, z - 1),
        south: connects_to(d, w, x, y, z + 1),
        west: connects_to(d, w, x - 1, y, z),
        east: connects_to(d, w, x + 1, y, z),
    }
}

/// `BlockFence.setBlockBoundsBasedOnState`
fn fence_bounds(l: Links) -> Bounds {
    let mut min_x: f32 = 0.375;
    let mut max_x: f32 = 0.625;
    let mut min_z: f32 = 0.375;
    let mut max_z: f32 = 0.625;
    if l.north {
        min_z = 0.0;
    }
    if l.south {
        max_z = 1.0;
    }
    if l.west {
        min_x = 0.0;
    }
    if l.east {
        max_x = 1.0;
    }
    set_block_bounds(min_x, 0.0, min_z, max_x, 1.0, max_z)
}

/// `BlockFenceGate.setBlockBoundsBasedOnState`
fn fence_gate_bounds(meta: i32) -> Bounds {
    let direction = meta & 3;
    if direction != 2 && direction != 0 {
        set_block_bounds(0.375, 0.0, 0.0, 0.625, 1.0, 1.0)
    } else {
        set_block_bounds(0.0, 0.0, 0.375, 1.0, 1.0, 0.625)
    }
}

/// `BlockLadder.func_149797_b`. Nothing is assigned for metadata outside
/// 2..=5, which no ladder has; the constructor's bounds stand in.
fn ladder_bounds(meta: i32) -> Bounds {
    let f: f32 = 0.125;
    match meta {
        2 => set_block_bounds(0.0, 0.0, 1.0 - f, 1.0, 1.0, 1.0),
        3 => set_block_bounds(0.0, 0.0, 0.0, 1.0, 1.0, f),
        4 => set_block_bounds(1.0 - f, 0.0, 0.0, 1.0, 1.0, 1.0),
        5 => set_block_bounds(0.0, 0.0, 0.0, f, 1.0, 1.0),
        _ => FULL,
    }
}

/// `BlockLever.setBlockBoundsBasedOnState`
fn lever_bounds(meta: i32) -> Bounds {
    let facing = meta & 7;
    let mut f: f32 = 0.1875;
    if facing == 1 {
        set_block_bounds(0.0, 0.2, 0.5 - f, f * 2.0, 0.8, 0.5 + f)
    } else if facing == 2 {
        set_block_bounds(1.0 - f * 2.0, 0.2, 0.5 - f, 1.0, 0.8, 0.5 + f)
    } else if facing == 3 {
        set_block_bounds(0.5 - f, 0.2, 0.0, 0.5 + f, 0.8, f * 2.0)
    } else if facing == 4 {
        set_block_bounds(0.5 - f, 0.2, 1.0 - f * 2.0, 0.5 + f, 0.8, 1.0)
    } else if facing != 5 && facing != 6 {
        // 0 and 7: on a ceiling.
        f = 0.25;
        set_block_bounds(0.5 - f, 0.4, 0.5 - f, 0.5 + f, 1.0, 0.5 + f)
    } else {
        f = 0.25;
        set_block_bounds(0.5 - f, 0.0, 0.5 - f, 0.5 + f, 0.6, 0.5 + f)
    }
}

/// `BlockPane.func_150098_a`: whether pane `d` connects to block `n`.
fn pane_connects_to(d: &BlockDef, n: &BlockDef) -> bool {
    is_opaque_field(n)
        || n.id == d.id
        || n.id == GLASS
        || n.id == STAINED_GLASS
        || n.id == STAINED_GLASS_PANE
        || kind_of(n) == Kind::Pane
}

/// The neighbours pane `d` connects to (`func_150098_a` four times).
fn pane_links(d: &BlockDef, w: &impl BlockAccess, x: i32, y: i32, z: i32) -> Links {
    Links {
        north: pane_connects_to(d, block_at(w, x, y, z - 1)),
        south: pane_connects_to(d, block_at(w, x, y, z + 1)),
        west: pane_connects_to(d, block_at(w, x - 1, y, z)),
        east: pane_connects_to(d, block_at(w, x + 1, y, z)),
    }
}

/// `BlockPane.setBlockBoundsBasedOnState`
fn pane_bounds(l: Links) -> Bounds {
    let mut min_x: f32 = 0.4375;
    let mut max_x: f32 = 0.5625;
    let mut min_z: f32 = 0.4375;
    let mut max_z: f32 = 0.5625;
    if (!l.west || !l.east) && l.any() {
        if l.west && !l.east {
            min_x = 0.0;
        } else if !l.west && l.east {
            max_x = 1.0;
        }
    } else {
        min_x = 0.0;
        max_x = 1.0;
    }
    if (!l.north || !l.south) && l.any() {
        if l.north && !l.south {
            min_z = 0.0;
        } else if !l.north && l.south {
            max_z = 1.0;
        }
    } else {
        min_z = 0.0;
        max_z = 1.0;
    }
    set_block_bounds(min_x, 0.0, min_z, max_x, 1.0, max_z)
}

/// `BlockPistonBase.setBlockBoundsBasedOnState`. An extended base facing 6
/// or 7 is assigned nothing; the unextended bounds stand in.
fn piston_base_bounds(meta: i32) -> Bounds {
    // BlockPistonBase.func_150075_c
    if (meta & 8) != 0 {
        // BlockPistonBase.func_150076_b
        match meta & 7 {
            0 => set_block_bounds(0.0, 0.25, 0.0, 1.0, 1.0, 1.0),
            1 => set_block_bounds(0.0, 0.0, 0.0, 1.0, 0.75, 1.0),
            2 => set_block_bounds(0.0, 0.0, 0.25, 1.0, 1.0, 1.0),
            3 => set_block_bounds(0.0, 0.0, 0.0, 1.0, 1.0, 0.75),
            4 => set_block_bounds(0.25, 0.0, 0.0, 1.0, 1.0, 1.0),
            5 => set_block_bounds(0.0, 0.0, 0.0, 0.75, 1.0, 1.0),
            _ => FULL,
        }
    } else {
        FULL
    }
}

/// `BlockPistonExtension.func_150085_b`
fn piston_head_facing(meta: i32) -> i32 {
    MathHelper::clamp_int(meta & 7, 0, OFFSETS_X_FOR_SIDE.len() as i32 - 1)
}

/// `BlockPistonExtension.setBlockBoundsBasedOnState`: the head plate.
fn piston_head_bounds(meta: i32) -> Bounds {
    match piston_head_facing(meta) {
        0 => set_block_bounds(0.0, 0.0, 0.0, 1.0, 0.25, 1.0),
        1 => set_block_bounds(0.0, 0.75, 0.0, 1.0, 1.0, 1.0),
        2 => set_block_bounds(0.0, 0.0, 0.0, 1.0, 1.0, 0.25),
        3 => set_block_bounds(0.0, 0.0, 0.75, 1.0, 1.0, 1.0),
        4 => set_block_bounds(0.0, 0.0, 0.0, 0.25, 1.0, 1.0),
        _ => set_block_bounds(0.75, 0.0, 0.0, 1.0, 1.0, 1.0),
    }
}

/// The arm `BlockPistonExtension.addCollisionBoxesToList` adds behind the
/// head plate.
fn piston_head_arm_bounds(meta: i32) -> Bounds {
    match piston_head_facing(meta) {
        0 => set_block_bounds(0.375, 0.25, 0.375, 0.625, 1.0, 0.625),
        1 => set_block_bounds(0.375, 0.0, 0.375, 0.625, 0.75, 0.625),
        2 => set_block_bounds(0.25, 0.375, 0.25, 0.75, 0.625, 1.0),
        3 => set_block_bounds(0.25, 0.375, 0.0, 0.75, 0.625, 0.75),
        4 => set_block_bounds(0.375, 0.25, 0.25, 0.625, 0.75, 1.0),
        _ => set_block_bounds(0.0, 0.375, 0.25, 0.75, 0.625, 0.75),
    }
}

/// `BlockPortal.setBlockBoundsBasedOnState`. A portal block without an axis
/// (metadata 0) takes it from its neighbours; the server also writes that
/// axis back into the world, which a read-only view cannot.
fn portal_bounds(d: &BlockDef, w: &impl BlockAccess, x: i32, y: i32, z: i32) -> Bounds {
    // BlockPortal.func_149999_b
    let mut axis = meta_at(w, x, y, z) & 3;
    if axis == 0 {
        if w.block_id(x - 1, y, z) != d.id && w.block_id(x + 1, y, z) != d.id {
            axis = 2;
        } else {
            axis = 1;
        }
    }
    let mut half_x: f32 = 0.125;
    let mut half_z: f32 = 0.125;
    if axis == 1 {
        half_x = 0.5;
    }
    if axis == 2 {
        half_z = 0.5;
    }
    set_block_bounds(
        0.5 - half_x,
        0.0,
        0.5 - half_z,
        0.5 + half_x,
        1.0,
        0.5 + half_z,
    )
}

/// `BlockRailBase.setBlockBoundsBasedOnState`. The comparison is on the
/// whole metadata, so a sloped rail with the powered bit (10..=13) gets the
/// flat bounds.
fn rail_bounds(meta: i32) -> Bounds {
    if (2..=5).contains(&meta) {
        set_block_bounds(0.0, 0.0, 0.0, 1.0, 0.625, 1.0)
    } else {
        set_block_bounds(0.0, 0.0, 0.0, 1.0, 0.125, 1.0)
    }
}

/// `BlockSign.setBlockBoundsBasedOnState` for a wall sign.
fn wall_sign_bounds(meta: i32) -> Bounds {
    let min_y: f32 = 0.28125;
    let max_y: f32 = 0.78125;
    let min: f32 = 0.0;
    let max: f32 = 1.0;
    let depth: f32 = 0.125;
    match meta {
        2 => set_block_bounds(min, min_y, 1.0 - depth, max, max_y, 1.0),
        3 => set_block_bounds(min, min_y, 0.0, max, max_y, depth),
        4 => set_block_bounds(1.0 - depth, min_y, min, 1.0, max_y, max),
        5 => set_block_bounds(0.0, min_y, min, depth, max_y, max),
        _ => FULL,
    }
}

/// `BlockSkull.setBlockBoundsBasedOnState`
fn skull_bounds(meta: i32) -> Bounds {
    match meta & 7 {
        2 => set_block_bounds(0.25, 0.25, 0.5, 0.75, 0.75, 1.0),
        3 => set_block_bounds(0.25, 0.25, 0.0, 0.75, 0.75, 0.5),
        4 => set_block_bounds(0.5, 0.25, 0.25, 1.0, 0.75, 0.75),
        5 => set_block_bounds(0.0, 0.25, 0.25, 0.5, 0.75, 0.75),
        _ => set_block_bounds(0.25, 0.0, 0.25, 0.75, 0.5, 0.75),
    }
}

/// `BlockSlab.setBlockBoundsBasedOnState` for a single slab.
fn slab_bounds(meta: i32) -> Bounds {
    if (meta & 8) != 0 {
        set_block_bounds(0.0, 0.5, 0.0, 1.0, 1.0, 1.0)
    } else {
        set_block_bounds(0.0, 0.0, 0.0, 1.0, 0.5, 1.0)
    }
}

/// `BlockSnow.func_150154_b`
fn snow_bounds(meta: i32) -> Bounds {
    let layers = meta & 7;
    let height = (2 * (1 + layers)) as f32 / 16.0;
    set_block_bounds(0.0, 0.0, 0.0, 1.0, height, 1.0)
}

/// `BlockStem.setBlockBoundsBasedOnState`
fn stem_bounds(meta: i32) -> Bounds {
    let height = (meta * 2 + 2) as f32 / 16.0;
    let f: f32 = 0.125;
    set_block_bounds(0.5 - f, 0.0, 0.5 - f, 0.5 + f, height, 0.5 + f)
}

/// The bounds `BlockTorch.collisionRayTrace` assigns before it traces.
fn torch_bounds(meta: i32) -> Bounds {
    let facing = meta & 7;
    let mut f: f32 = 0.15;
    if facing == 1 {
        set_block_bounds(0.0, 0.2, 0.5 - f, f * 2.0, 0.8, 0.5 + f)
    } else if facing == 2 {
        set_block_bounds(1.0 - f * 2.0, 0.2, 0.5 - f, 1.0, 0.8, 0.5 + f)
    } else if facing == 3 {
        set_block_bounds(0.5 - f, 0.2, 0.0, 0.5 + f, 0.8, f * 2.0)
    } else if facing == 4 {
        set_block_bounds(0.5 - f, 0.2, 1.0 - f * 2.0, 0.5 + f, 0.8, 1.0)
    } else {
        f = 0.1;
        set_block_bounds(0.5 - f, 0.0, 0.5 - f, 0.5 + f, 0.6, 0.5 + f)
    }
}

/// `BlockTrapDoor.func_150117_b`
fn trap_door_bounds(meta: i32) -> Bounds {
    let f: f32 = 0.1875;
    // BlockTrapDoor.func_150118_d
    if (meta & 4) != 0 {
        match meta & 3 {
            0 => set_block_bounds(0.0, 0.0, 1.0 - f, 1.0, 1.0, 1.0),
            1 => set_block_bounds(0.0, 0.0, 0.0, 1.0, 1.0, f),
            2 => set_block_bounds(1.0 - f, 0.0, 0.0, 1.0, 1.0, 1.0),
            _ => set_block_bounds(0.0, 0.0, 0.0, f, 1.0, 1.0),
        }
    } else if (meta & 8) != 0 {
        set_block_bounds(0.0, 1.0 - f, 0.0, 1.0, 1.0, 1.0)
    } else {
        set_block_bounds(0.0, 0.0, 0.0, 1.0, f, 1.0)
    }
}

/// `BlockTripWire.setBlockBoundsBasedOnState`
fn trip_wire_bounds(meta: i32) -> Bounds {
    let attached = (meta & 4) == 4;
    let suspended = (meta & 2) == 2;
    if !suspended {
        set_block_bounds(0.0, 0.0, 0.0, 1.0, 0.09375, 1.0)
    } else if !attached {
        set_block_bounds(0.0, 0.0, 0.0, 1.0, 0.5, 1.0)
    } else {
        set_block_bounds(0.0, 0.0625, 0.0, 1.0, 0.15625, 1.0)
    }
}

/// `BlockTripWireHook.setBlockBoundsBasedOnState`
fn trip_wire_hook_bounds(meta: i32) -> Bounds {
    let f: f32 = 0.1875;
    match meta & 3 {
        3 => set_block_bounds(0.0, 0.2, 0.5 - f, f * 2.0, 0.8, 0.5 + f),
        1 => set_block_bounds(1.0 - f * 2.0, 0.2, 0.5 - f, 1.0, 0.8, 0.5 + f),
        0 => set_block_bounds(0.5 - f, 0.2, 0.0, 0.5 + f, 0.8, f * 2.0),
        _ => set_block_bounds(0.5 - f, 0.2, 1.0 - f * 2.0, 0.5 + f, 0.8, 1.0),
    }
}

/// `BlockVine.setBlockBoundsBasedOnState`. A vine with no side bits and no
/// solid block above keeps the inverted start values (min 1, max 0), a box
/// nothing can hit.
fn vine_bounds(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> Bounds {
    let meta = meta_at(w, x, y, z);
    let mut min_x: f32 = 1.0;
    let mut min_y: f32 = 1.0;
    let mut min_z: f32 = 1.0;
    let mut max_x: f32 = 0.0;
    let mut max_y: f32 = 0.0;
    let mut max_z: f32 = 0.0;
    let mut attached = meta > 0;
    if (meta & 2) != 0 {
        max_x = max_x.max(0.0625);
        min_x = 0.0;
        min_y = 0.0;
        max_y = 1.0;
        min_z = 0.0;
        max_z = 1.0;
        attached = true;
    }
    if (meta & 8) != 0 {
        min_x = min_x.min(0.9375);
        max_x = 1.0;
        min_y = 0.0;
        max_y = 1.0;
        min_z = 0.0;
        max_z = 1.0;
        attached = true;
    }
    if (meta & 4) != 0 {
        max_z = max_z.max(0.0625);
        min_z = 0.0;
        min_x = 0.0;
        max_x = 1.0;
        min_y = 0.0;
        max_y = 1.0;
        attached = true;
    }
    if (meta & 1) != 0 {
        min_z = min_z.min(0.9375);
        max_z = 1.0;
        min_x = 0.0;
        max_x = 1.0;
        min_y = 0.0;
        max_y = 1.0;
        attached = true;
    }
    if !attached {
        // BlockVine.func_150093_a
        let above = block_at(w, x, y + 1, z);
        if above.render_as_normal && above.material.blocks_movement {
            min_y = min_y.min(0.9375);
            max_y = 1.0;
            min_x = 0.0;
            max_x = 1.0;
            min_z = 0.0;
            max_z = 1.0;
        }
    }
    set_block_bounds(min_x, min_y, min_z, max_x, max_y, max_z)
}

/// `BlockWall.setBlockBoundsBasedOnState`
fn wall_bounds(l: Links) -> Bounds {
    let mut min_x: f32 = 0.25;
    let mut max_x: f32 = 0.75;
    let mut min_z: f32 = 0.25;
    let mut max_z: f32 = 0.75;
    let mut max_y: f32 = 1.0;
    if l.north {
        min_z = 0.0;
    }
    if l.south {
        max_z = 1.0;
    }
    if l.west {
        min_x = 0.0;
    }
    if l.east {
        max_x = 1.0;
    }
    if l.north && l.south && !l.west && !l.east {
        max_y = 0.8125;
        min_x = 0.3125;
        max_x = 0.6875;
    } else if !l.north && !l.south && l.west && l.east {
        max_y = 0.8125;
        min_z = 0.3125;
        max_z = 0.6875;
    }
    set_block_bounds(min_x, 0.0, min_z, max_x, max_y, max_z)
}

/// `setBlockBoundsBasedOnState` of block `d` evaluated at a position (the
/// position's metadata and neighbours; `d` itself need not be there, as
/// when `BlockPistonMoving` asks on behalf of the block it carries).
fn bounds_of(d: &BlockDef, w: &impl BlockAccess, x: i32, y: i32, z: i32) -> Bounds {
    match kind_of(d) {
        // The `Block` constructor's bounds, never reassigned to anything
        // else. Cactus, soul sand and farmland differ only in their
        // collision boxes; a liquid's constructor spells out the full cube;
        // `BlockDoublePlant` and `BlockHopper` assign it per state; a
        // cauldron's `addCollisionBoxesToList` ends on it.
        Kind::Block
        | Kind::Leaves
        | Kind::Air
        | Kind::Cactus
        | Kind::Cauldron
        | Kind::DoublePlant
        | Kind::Fire
        | Kind::Hopper
        | Kind::Liquid
        | Kind::SoulSand
        | Kind::Web => FULL,
        // `BlockStairs.setBlockBoundsBasedOnState` outside a ray trace; see
        // `block_bounds` for what vanilla's leftover state does to it.
        Kind::Stairs => FULL,
        // `BlockPistonMoving.setBlockBoundsBasedOnState` leaves the bounds
        // alone without a `TileEntityPiston`, and this view of the world has
        // no tile entities: see `moving_piston_bounds`.
        Kind::PistonMoving => FULL,
        Kind::Anvil => anvil_bounds(meta_at(w, x, y, z)),
        // BlockPressurePlate.func_150060_c: `meta == 1 ? 15 : 0`.
        Kind::PressurePlate => pressure_plate_bounds(meta_at(w, x, y, z) == 1),
        // BlockPressurePlateWeighted.func_150060_c: the metadata itself.
        Kind::PressurePlateWeighted => pressure_plate_bounds(meta_at(w, x, y, z) > 0),
        // BlockBed.func_149978_e
        Kind::Bed => set_block_bounds(0.0, 0.0, 0.0, 1.0, 0.5625, 1.0),
        // No `setBlockBoundsBasedOnState`: `addCollisionBoxesToList` leaves
        // the base plate of `setBlockBoundsForItemRender` behind, which is
        // why a brewing stand is selected by its plate only.
        Kind::BrewingStand => set_block_bounds(0.0, 0.0, 0.0, 1.0, 0.125, 1.0),
        Kind::Bush => {
            let f: f32 = 0.2;
            set_block_bounds(0.5 - f, 0.0, 0.5 - f, 0.5 + f, f * 3.0, 0.5 + f)
        }
        Kind::Mushroom => {
            let f: f32 = 0.2;
            set_block_bounds(0.5 - f, 0.0, 0.5 - f, 0.5 + f, f * 2.0, 0.5 + f)
        }
        Kind::Sapling => {
            let f: f32 = 0.4;
            set_block_bounds(0.5 - f, 0.0, 0.5 - f, 0.5 + f, f * 2.0, 0.5 + f)
        }
        Kind::TallGrass => {
            let f: f32 = 0.4;
            set_block_bounds(0.5 - f, 0.0, 0.5 - f, 0.5 + f, 0.8, 0.5 + f)
        }
        Kind::Crops => {
            let f: f32 = 0.5;
            set_block_bounds(0.5 - f, 0.0, 0.5 - f, 0.5 + f, 0.25, 0.5 + f)
        }
        Kind::Stem => stem_bounds(meta_at(w, x, y, z)),
        Kind::LilyPad => {
            let f: f32 = 0.5;
            let height: f32 = 0.015625;
            set_block_bounds(0.5 - f, 0.0, 0.5 - f, 0.5 + f, height, 0.5 + f)
        }
        Kind::Button => button_bounds(meta_at(w, x, y, z)),
        Kind::Cake => cake_bounds(meta_at(w, x, y, z)),
        // BlockCarpet.func_150089_b: `(float)(1 * (1 + 0)) / 16.0F`.
        Kind::Carpet => set_block_bounds(0.0, 0.0, 0.0, 1.0, 1.0 / 16.0, 1.0),
        Kind::Chest => chest_bounds(d, w, x, y, z),
        Kind::EnderChest => set_block_bounds(0.0625, 0.0, 0.0625, 0.9375, 0.875, 0.9375),
        Kind::Cocoa => cocoa_bounds(meta_at(w, x, y, z)),
        Kind::DaylightDetector => set_block_bounds(0.0, 0.0, 0.0, 1.0, 0.375, 1.0),
        Kind::Door => door_bounds(door_state(w, x, y, z)),
        Kind::DragonEgg => set_block_bounds(0.0625, 0.0, 0.0625, 0.9375, 1.0, 0.9375),
        Kind::EnchantmentTable => set_block_bounds(0.0, 0.0, 0.0, 1.0, 0.75, 1.0),
        Kind::EndPortal => set_block_bounds(0.0, 0.0, 0.0, 1.0, 0.0625, 1.0),
        // No `setBlockBoundsBasedOnState`: `addCollisionBoxesToList` ends on
        // `setBlockBoundsForItemRender`.
        Kind::EndPortalFrame => set_block_bounds(0.0, 0.0, 0.0, 1.0, 0.8125, 1.0),
        Kind::Farmland => set_block_bounds(0.0, 0.0, 0.0, 1.0, 0.9375, 1.0),
        Kind::Fence => fence_bounds(fence_links(d, w, x, y, z)),
        Kind::FenceGate => fence_gate_bounds(meta_at(w, x, y, z)),
        // BlockFlowerPot.setBlockBoundsForItemRender, from the constructor.
        Kind::FlowerPot => {
            let height: f32 = 0.375;
            let half = height / 2.0;
            set_block_bounds(0.5 - half, 0.0, 0.5 - half, 0.5 + half, height, 0.5 + half)
        }
        Kind::Ladder => ladder_bounds(meta_at(w, x, y, z)),
        Kind::Lever => lever_bounds(meta_at(w, x, y, z)),
        Kind::Pane => pane_bounds(pane_links(d, w, x, y, z)),
        Kind::PistonBase => piston_base_bounds(meta_at(w, x, y, z)),
        Kind::PistonExtension => piston_head_bounds(meta_at(w, x, y, z)),
        Kind::Portal => portal_bounds(d, w, x, y, z),
        Kind::Rail => rail_bounds(meta_at(w, x, y, z)),
        Kind::RedstoneDiode => set_block_bounds(0.0, 0.0, 0.0, 1.0, 0.125, 1.0),
        Kind::RedstoneWire => set_block_bounds(0.0, 0.0, 0.0, 1.0, 0.0625, 1.0),
        Kind::Reed => {
            let f: f32 = 0.375;
            set_block_bounds(0.5 - f, 0.0, 0.5 - f, 0.5 + f, 1.0, 0.5 + f)
        }
        // The `BlockSign` constructor; `setBlockBoundsBasedOnState` does
        // nothing for a standing sign.
        Kind::StandingSign => {
            let f: f32 = 0.25;
            let height: f32 = 1.0;
            set_block_bounds(0.5 - f, 0.0, 0.5 - f, 0.5 + f, height, 0.5 + f)
        }
        Kind::WallSign => wall_sign_bounds(meta_at(w, x, y, z)),
        Kind::Skull => skull_bounds(meta_at(w, x, y, z)),
        Kind::Slab => slab_bounds(meta_at(w, x, y, z)),
        Kind::Snow => snow_bounds(meta_at(w, x, y, z)),
        // No `setBlockBoundsBasedOnState`: a torch's bounds are the ones its
        // last `collisionRayTrace` assigned.
        Kind::Torch => torch_bounds(meta_at(w, x, y, z)),
        Kind::TrapDoor => trap_door_bounds(meta_at(w, x, y, z)),
        Kind::TripWire => trip_wire_bounds(meta_at(w, x, y, z)),
        Kind::TripWireHook => trip_wire_hook_bounds(meta_at(w, x, y, z)),
        Kind::Vine => vine_bounds(w, x, y, z),
        Kind::Wall => wall_bounds(fence_links(d, w, x, y, z)),
    }
}

/// `Block.setBlockBoundsBasedOnState`: the block's bounds in block-local
/// coordinates for its current state.
///
/// Stairs report the full cube, which is what `BlockStairs` assigns outside
/// a ray trace and what its `addCollisionBoxesToList` leaves behind. Vanilla
/// never clears the flag its `collisionRayTrace` sets (`field_150152_N`), so
/// once a stairs block of some type has been traced this method assigns the
/// last octant tried, `[0.5, 0.5, 0.5, 1, 1, 1]`, for every block of that
/// type; code that reads the raw bounds (block hit particles) sees whichever
/// of the two came last. The parts of a stairs block are [`stairs_boxes`].
///
/// A moving piston block (`piston_extension`) reports the full cube too:
/// its shape comes from a tile entity, see [`moving_piston_bounds`].
pub fn block_bounds(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> Bounds {
    bounds_of(block_at(w, x, y, z), w, x, y, z)
}

/// The bounds vanilla's shared fields hold right after `collisionRayTrace`
/// ran on a block. `EffectRenderer.addBlockHitEffects` reads them raw for
/// the block under the crosshair, and `Minecraft.runTick` runs the
/// mouse-over trace before it.
///
/// The same as [`block_bounds`] except for stairs, whose trace ends on the
/// last octant it tried: their hit particles come off that corner.
pub fn bounds_after_ray_trace(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> Bounds {
    let d = block_at(w, x, y, z);
    match kind_of(d) {
        Kind::Stairs => stairs_octant_bounds(7),
        _ => bounds_of(d, w, x, y, z),
    }
}

// ---------------------------------------------------------------------------
// BlockStairs
// ---------------------------------------------------------------------------

/// `BlockStairs.field_150150_a`: per facing (+4 when upside down), the two
/// octants the stairs leave empty. Bit 0 of an octant is its X half, bit 1
/// its Y half, bit 2 its Z half.
const STAIRS_EMPTY_OCTANTS: [[usize; 2]; 8] = [
    [2, 6],
    [3, 7],
    [2, 3],
    [6, 7],
    [0, 4],
    [1, 5],
    [0, 1],
    [4, 5],
];

/// `BlockStairs.setBlockBoundsBasedOnState` during a ray trace
/// (`field_150152_N` set): one eighth of the block, `field_150153_O`.
fn stairs_octant_bounds(octant: i32) -> Bounds {
    set_block_bounds(
        0.5 * (octant % 2) as f32,
        0.5 * (octant / 2 % 2) as f32,
        0.5 * (octant / 4 % 2) as f32,
        0.5 + 0.5 * (octant % 2) as f32,
        0.5 + 0.5 * (octant / 2 % 2) as f32,
        0.5 + 0.5 * (octant / 4 % 2) as f32,
    )
}

/// `BlockStairs.func_150146_f`: stairs with exactly this metadata.
fn is_stairs_with_meta(w: &impl BlockAccess, x: i32, y: i32, z: i32, meta: i32) -> bool {
    kind_of(block_at(w, x, y, z)) == Kind::Stairs && meta_at(w, x, y, z) == meta
}

/// `BlockStairs.func_150147_e`: the slab half of the stairs.
fn stairs_base_bounds(meta: i32) -> Bounds {
    if (meta & 4) != 0 {
        set_block_bounds(0.0, 0.5, 0.0, 1.0, 1.0, 1.0)
    } else {
        set_block_bounds(0.0, 0.0, 0.0, 1.0, 0.5, 1.0)
    }
}

/// `BlockStairs.func_150145_f`: the step, and whether it is the full-width
/// step of straight stairs (false once a neighbour turned it into the
/// quarter block of an outer corner).
fn stairs_step_bounds(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> (Bounds, bool) {
    let meta = meta_at(w, x, y, z);
    let facing = meta & 3;
    let mut min_y: f32 = 0.5;
    let mut max_y: f32 = 1.0;
    if (meta & 4) != 0 {
        min_y = 0.0;
        max_y = 0.5;
    }
    let mut min_x: f32 = 0.0;
    let mut max_x: f32 = 1.0;
    let mut min_z: f32 = 0.0;
    let mut max_z: f32 = 0.5;
    let mut straight = true;
    // The neighbour the step faces, when it is stairs the same way up.
    let turn = |nx: i32, nz: i32| -> Option<i32> {
        let other = meta_at(w, nx, y, nz);
        (kind_of(block_at(w, nx, y, nz)) == Kind::Stairs && (meta & 4) == (other & 4))
            .then_some(other & 3)
    };
    if facing == 0 {
        min_x = 0.5;
        max_z = 1.0;
        if let Some(other) = turn(x + 1, z) {
            if other == 3 && !is_stairs_with_meta(w, x, y, z + 1, meta) {
                max_z = 0.5;
                straight = false;
            } else if other == 2 && !is_stairs_with_meta(w, x, y, z - 1, meta) {
                min_z = 0.5;
                straight = false;
            }
        }
    } else if facing == 1 {
        max_x = 0.5;
        max_z = 1.0;
        if let Some(other) = turn(x - 1, z) {
            if other == 3 && !is_stairs_with_meta(w, x, y, z + 1, meta) {
                max_z = 0.5;
                straight = false;
            } else if other == 2 && !is_stairs_with_meta(w, x, y, z - 1, meta) {
                min_z = 0.5;
                straight = false;
            }
        }
    } else if facing == 2 {
        min_z = 0.5;
        max_z = 1.0;
        if let Some(other) = turn(x, z + 1) {
            if other == 1 && !is_stairs_with_meta(w, x + 1, y, z, meta) {
                max_x = 0.5;
                straight = false;
            } else if other == 0 && !is_stairs_with_meta(w, x - 1, y, z, meta) {
                min_x = 0.5;
                straight = false;
            }
        }
    } else if let Some(other) = turn(x, z - 1) {
        if other == 1 && !is_stairs_with_meta(w, x + 1, y, z, meta) {
            max_x = 0.5;
            straight = false;
        } else if other == 0 && !is_stairs_with_meta(w, x - 1, y, z, meta) {
            min_x = 0.5;
            straight = false;
        }
    }
    (
        set_block_bounds(min_x, min_y, min_z, max_x, max_y, max_z),
        straight,
    )
}

/// `BlockStairs.func_150144_g`: the extra quarter block of an inner corner,
/// if the stairs behind this one turn.
fn stairs_corner_bounds(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> Option<Bounds> {
    let meta = meta_at(w, x, y, z);
    let facing = meta & 3;
    let mut min_y: f32 = 0.5;
    let mut max_y: f32 = 1.0;
    if (meta & 4) != 0 {
        min_y = 0.0;
        max_y = 0.5;
    }
    let mut min_x: f32 = 0.0;
    let mut max_x: f32 = 0.5;
    let mut min_z: f32 = 0.5;
    let mut max_z: f32 = 1.0;
    let mut corner = false;
    // The neighbour behind the step, when it is stairs the same way up.
    let turn = |nx: i32, nz: i32| -> Option<i32> {
        let other = meta_at(w, nx, y, nz);
        (kind_of(block_at(w, nx, y, nz)) == Kind::Stairs && (meta & 4) == (other & 4))
            .then_some(other & 3)
    };
    if facing == 0 {
        if let Some(other) = turn(x - 1, z) {
            if other == 3 && !is_stairs_with_meta(w, x, y, z - 1, meta) {
                min_z = 0.0;
                max_z = 0.5;
                corner = true;
            } else if other == 2 && !is_stairs_with_meta(w, x, y, z + 1, meta) {
                min_z = 0.5;
                max_z = 1.0;
                corner = true;
            }
        }
    } else if facing == 1 {
        if let Some(other) = turn(x + 1, z) {
            min_x = 0.5;
            max_x = 1.0;
            if other == 3 && !is_stairs_with_meta(w, x, y, z - 1, meta) {
                min_z = 0.0;
                max_z = 0.5;
                corner = true;
            } else if other == 2 && !is_stairs_with_meta(w, x, y, z + 1, meta) {
                min_z = 0.5;
                max_z = 1.0;
                corner = true;
            }
        }
    } else if facing == 2 {
        if let Some(other) = turn(x, z - 1) {
            min_z = 0.0;
            max_z = 0.5;
            if other == 1 && !is_stairs_with_meta(w, x - 1, y, z, meta) {
                corner = true;
            } else if other == 0 && !is_stairs_with_meta(w, x + 1, y, z, meta) {
                min_x = 0.5;
                max_x = 1.0;
                corner = true;
            }
        }
    } else if let Some(other) = turn(x, z + 1) {
        if other == 1 && !is_stairs_with_meta(w, x - 1, y, z, meta) {
            corner = true;
        } else if other == 0 && !is_stairs_with_meta(w, x + 1, y, z, meta) {
            min_x = 0.5;
            max_x = 1.0;
            corner = true;
        }
    }
    corner.then(|| set_block_bounds(min_x, min_y, min_z, max_x, max_y, max_z))
}

/// The boxes a stairs block is made of, as `BlockStairs.addCollisionBoxesToList`
/// and `RenderBlocks.renderBlockStairs` assemble them: the slab half
/// (`func_150147_e`), the step (`func_150145_f`) and, for an inner corner,
/// a second quarter step (`func_150144_g`).
pub fn stairs_boxes(
    w: &impl BlockAccess,
    x: i32,
    y: i32,
    z: i32,
) -> (Bounds, Bounds, Option<Bounds>) {
    let base = stairs_base_bounds(meta_at(w, x, y, z));
    let (step, straight) = stairs_step_bounds(w, x, y, z);
    let corner = if straight {
        stairs_corner_bounds(w, x, y, z)
    } else {
        None
    };
    (base, step, corner)
}

// ---------------------------------------------------------------------------
// getSelectedBoundingBoxFromPool
// ---------------------------------------------------------------------------

/// `getSelectedBoundingBoxFromPool` of block `d` at a position, after
/// `setBlockBoundsBasedOnState` as `RenderGlobal.drawSelectionBox` calls it.
fn selected_box_of(d: &BlockDef, w: &impl BlockAccess, x: i32, y: i32, z: i32) -> AxisAlignedBB {
    match kind_of(d) {
        Kind::Cactus => {
            let f: f32 = 0.0625;
            AxisAlignedBB::new(
                (x as f32 + f) as f64,
                y as f64,
                (z as f32 + f) as f64,
                ((x + 1) as f32 - f) as f64,
                (y + 1) as f64,
                ((z + 1) as f32 - f) as f64,
            )
        }
        Kind::Cake => {
            let f: f32 = 0.0625;
            let eaten = (1 + meta_at(w, x, y, z) * 2) as f32 / 16.0;
            let height: f32 = 0.5;
            AxisAlignedBB::new(
                (x as f32 + eaten) as f64,
                y as f64,
                (z as f32 + f) as f64,
                ((x + 1) as f32 - f) as f64,
                (y as f32 + height) as f64,
                ((z + 1) as f32 - f) as f64,
            )
        }
        // `BlockStairs` asks the block it is made of (planks, cobblestone,
        // …), every one of which is a plain cube.
        Kind::Stairs => offset_bounds(&FULL, x, y, z),
        _ => offset_bounds(&bounds_of(d, w, x, y, z), x, y, z),
    }
}

/// `Block.getSelectedBoundingBoxFromPool`: the outline drawn around the
/// block the player looks at, in world coordinates.
pub fn selected_box(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> AxisAlignedBB {
    selected_box_of(block_at(w, x, y, z), w, x, y, z)
}

// ---------------------------------------------------------------------------
// getCollisionBoundingBoxFromPool
// ---------------------------------------------------------------------------

/// `getCollisionBoundingBoxFromPool` of block `d` at a position.
fn collision_box_of(
    d: &BlockDef,
    w: &impl BlockAccess,
    x: i32,
    y: i32,
    z: i32,
) -> Option<AxisAlignedBB> {
    match kind_of(d) {
        // `return null`: BlockAir, BlockBasePressurePlate, BlockBush (which
        // BlockLilyPad overrides again), BlockButton, BlockFire, BlockLever,
        // BlockLiquid, BlockPortal, BlockRailBase, BlockRedstoneWire,
        // BlockReed, BlockSign, BlockTorch, BlockTripWire,
        // BlockTripWireHook, BlockVine and BlockWeb.
        Kind::Air
        | Kind::PressurePlate
        | Kind::PressurePlateWeighted
        | Kind::Bush
        | Kind::Mushroom
        | Kind::Sapling
        | Kind::TallGrass
        | Kind::Crops
        | Kind::Stem
        | Kind::DoublePlant
        | Kind::Button
        | Kind::Fire
        | Kind::Lever
        | Kind::Liquid
        | Kind::Portal
        | Kind::Rail
        | Kind::RedstoneWire
        | Kind::Reed
        | Kind::StandingSign
        | Kind::WallSign
        | Kind::Torch
        | Kind::TripWire
        | Kind::TripWireHook
        | Kind::Vine
        | Kind::Web => None,
        // Null without a `TileEntityPiston`: see `moving_piston_box`.
        Kind::PistonMoving => None,
        Kind::Cactus => {
            let f: f32 = 0.0625;
            Some(AxisAlignedBB::new(
                (x as f32 + f) as f64,
                y as f64,
                (z as f32 + f) as f64,
                ((x + 1) as f32 - f) as f64,
                ((y + 1) as f32 - f) as f64,
                ((z + 1) as f32 - f) as f64,
            ))
        }
        Kind::Cake => {
            let f: f32 = 0.0625;
            let eaten = (1 + meta_at(w, x, y, z) * 2) as f32 / 16.0;
            let height: f32 = 0.5;
            Some(AxisAlignedBB::new(
                (x as f32 + eaten) as f64,
                y as f64,
                (z as f32 + f) as f64,
                ((x + 1) as f32 - f) as f64,
                (y as f32 + height - f) as f64,
                ((z + 1) as f32 - f) as f64,
            ))
        }
        // The top is `(float)y + (float)0 * 0.0625F`: a carpet's collision
        // box has no height.
        Kind::Carpet => {
            let b = bounds_of(d, w, x, y, z);
            let layers: u8 = 0;
            let f: f32 = 0.0625;
            Some(AxisAlignedBB::new(
                x as f64 + b[0],
                y as f64 + b[1],
                z as f64 + b[2],
                x as f64 + b[3],
                (y as f32 + layers as f32 * f) as f64,
                z as f64 + b[5],
            ))
        }
        // One layer fewer than the bounds: a single snow layer's collision
        // box has no height either.
        Kind::Snow => {
            let b = bounds_of(d, w, x, y, z);
            let layers = meta_at(w, x, y, z) & 7;
            let f: f32 = 0.125;
            Some(AxisAlignedBB::new(
                x as f64 + b[0],
                y as f64 + b[1],
                z as f64 + b[2],
                x as f64 + b[3],
                (y as f32 + layers as f32 * f) as f64,
                z as f64 + b[5],
            ))
        }
        // The whole cube, although the bounds stop at 0.9375.
        Kind::Farmland => Some(AxisAlignedBB::new(
            x as f64,
            y as f64,
            z as f64,
            (x + 1) as f64,
            (y + 1) as f64,
            (z + 1) as f64,
        )),
        Kind::SoulSand => {
            let f: f32 = 0.125;
            Some(AxisAlignedBB::new(
                x as f64,
                y as f64,
                z as f64,
                (x + 1) as f64,
                ((y + 1) as f32 - f) as f64,
                (z + 1) as f64,
            ))
        }
        // The orientation test is on the whole metadata where the bounds
        // mask it with 3; the two agree for the metadata a gate can have.
        Kind::FenceGate => {
            let meta = meta_at(w, x, y, z);
            // BlockFenceGate.isFenceGateOpen
            if (meta & 4) != 0 {
                None
            } else if meta != 2 && meta != 0 {
                Some(AxisAlignedBB::new(
                    (x as f32 + 0.375) as f64,
                    y as f64,
                    z as f64,
                    (x as f32 + 0.625) as f64,
                    (y as f32 + 1.5) as f64,
                    (z + 1) as f64,
                ))
            } else {
                Some(AxisAlignedBB::new(
                    x as f64,
                    y as f64,
                    (z as f32 + 0.375) as f64,
                    (x + 1) as f64,
                    (y as f32 + 1.5) as f64,
                    (z as f32 + 0.625) as f64,
                ))
            }
        }
        // `this.field_149756_F = 1.5D` after `setBlockBoundsBasedOnState`.
        Kind::Wall => {
            let mut b = bounds_of(d, w, x, y, z);
            b[4] = 1.5;
            Some(offset_bounds(&b, x, y, z))
        }
        // The default, and the classes that call
        // `setBlockBoundsBasedOnState` before deferring to it (BlockCocoa,
        // BlockDoor, BlockLadder, BlockPistonBase, BlockSkull,
        // BlockTrapDoor). BlockEndPortal is here too: its box is not null
        // although `addCollisionBoxesToList` adds nothing.
        _ => Some(offset_bounds(&bounds_of(d, w, x, y, z), x, y, z)),
    }
}

/// `Block.getCollisionBoundingBoxFromPool`: the single collision box of the
/// block at a position, `None` for `null`. Blocks with several boxes
/// (stairs, fences, panes, …) only show their resting bounds here; entity
/// collision goes through [`add_collision_boxes`].
pub fn collision_box(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> Option<AxisAlignedBB> {
    collision_box_of(block_at(w, x, y, z), w, x, y, z)
}

/// `Block.getCollisionBoundingBoxFromPool(..) != null`.
pub fn has_collision_box(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> bool {
    collision_box(w, x, y, z).is_some()
}

// ---------------------------------------------------------------------------
// addCollisionBoxesToList
// ---------------------------------------------------------------------------

/// Where `addCollisionBoxesToList` puts its boxes: the query box, the list
/// and the `CollisionEvent` listener.
struct Sink<'a, E> {
    mask: &'a AxisAlignedBB,
    out: &'a mut CollidingBoxes,
    event: &'a mut E,
}

impl<E> Sink<'_, E>
where
    E: FnMut(&mut CollidingBoxes, i32, i32, i32) -> bool,
{
    /// `Block.addCollisionBoxesToList` given the result of
    /// `getCollisionBoundingBoxFromPool`.
    fn add(&mut self, x: i32, y: i32, z: i32, bb: Option<AxisAlignedBB>) {
        if (self.event)(self.out, x, y, z) {
            return;
        }
        if let Some(bb) = bb
            && self.mask.intersects_with(&bb)
        {
            self.out.push(bb);
        }
    }

    /// `setBlockBounds(..)` followed by `super.addCollisionBoxesToList(..)`
    /// in a class with the default `getCollisionBoundingBoxFromPool`.
    fn add_bounds(&mut self, x: i32, y: i32, z: i32, b: &Bounds) {
        self.add(x, y, z, Some(offset_bounds(b, x, y, z)));
    }
}

/// `addCollisionBoxesToList` of block `d` at a position.
fn add_boxes_of<E>(
    d: &BlockDef,
    w: &impl BlockAccess,
    x: i32,
    y: i32,
    z: i32,
    sink: &mut Sink<'_, E>,
) where
    E: FnMut(&mut CollidingBoxes, i32, i32, i32) -> bool,
{
    let kind = kind_of(d);
    // `setBlockBounds(..)` followed by `super.addCollisionBoxesToList(..)`.
    let mut add = |b: Bounds| sink.add_bounds(x, y, z, &b);
    match kind {
        // The rod, then the base plate.
        Kind::BrewingStand => {
            add(set_block_bounds(0.4375, 0.0, 0.4375, 0.5625, 0.875, 0.5625));
            add(set_block_bounds(0.0, 0.0, 0.0, 1.0, 0.125, 1.0));
        }
        // The floor and the four walls. `BlockCauldron`'s floor is 0.3125
        // high, `BlockHopper`'s 0.625.
        Kind::Cauldron | Kind::Hopper => {
            let floor: f32 = if kind == Kind::Cauldron {
                0.3125
            } else {
                0.625
            };
            let f: f32 = 0.125;
            add(set_block_bounds(0.0, 0.0, 0.0, 1.0, floor, 1.0));
            add(set_block_bounds(0.0, 0.0, 0.0, f, 1.0, 1.0));
            add(set_block_bounds(0.0, 0.0, 0.0, 1.0, 1.0, f));
            add(set_block_bounds(1.0 - f, 0.0, 0.0, 1.0, 1.0, 1.0));
            add(set_block_bounds(0.0, 0.0, 1.0 - f, 1.0, 1.0, 1.0));
        }
        Kind::EndPortalFrame => {
            add(set_block_bounds(0.0, 0.0, 0.0, 1.0, 0.8125, 1.0));
            // BlockEndPortalFrame.func_150020_b: the eye.
            if (meta_at(w, x, y, z) & 4) != 0 {
                add(set_block_bounds(
                    0.3125, 0.8125, 0.3125, 0.6875, 1.0, 0.6875,
                ));
            }
        }
        // A bar along Z and a bar along X, each 1.5 high.
        Kind::Fence => {
            let l = fence_links(d, w, x, y, z);
            let mut min_x: f32 = 0.375;
            let mut max_x: f32 = 0.625;
            let mut min_z: f32 = 0.375;
            let mut max_z: f32 = 0.625;
            if l.north {
                min_z = 0.0;
            }
            if l.south {
                max_z = 1.0;
            }
            if l.north || l.south {
                add(set_block_bounds(min_x, 0.0, min_z, max_x, 1.5, max_z));
            }
            min_z = 0.375;
            max_z = 0.625;
            if l.west {
                min_x = 0.0;
            }
            if l.east {
                max_x = 1.0;
            }
            if l.west || l.east || (!l.north && !l.south) {
                add(set_block_bounds(min_x, 0.0, min_z, max_x, 1.5, max_z));
            }
        }
        // A bar (or half of one) along X, then the same along Z.
        Kind::Pane => {
            let l = pane_links(d, w, x, y, z);
            if (!l.west || !l.east) && l.any() {
                if l.west && !l.east {
                    add(set_block_bounds(0.0, 0.0, 0.4375, 0.5, 1.0, 0.5625));
                } else if !l.west && l.east {
                    add(set_block_bounds(0.5, 0.0, 0.4375, 1.0, 1.0, 0.5625));
                }
            } else {
                add(set_block_bounds(0.0, 0.0, 0.4375, 1.0, 1.0, 0.5625));
            }
            if (!l.north || !l.south) && l.any() {
                if l.north && !l.south {
                    add(set_block_bounds(0.4375, 0.0, 0.0, 0.5625, 1.0, 0.5));
                } else if !l.north && l.south {
                    add(set_block_bounds(0.4375, 0.0, 0.5, 0.5625, 1.0, 1.0));
                }
            } else {
                add(set_block_bounds(0.4375, 0.0, 0.0, 0.5625, 1.0, 1.0));
            }
        }
        // The head plate, then the arm reaching back to the base.
        Kind::PistonExtension => {
            let meta = meta_at(w, x, y, z);
            add(piston_head_bounds(meta));
            add(piston_head_arm_bounds(meta));
        }
        Kind::Stairs => {
            let (base, step, corner) = stairs_boxes(w, x, y, z);
            add(base);
            add(step);
            if let Some(corner) = corner {
                add(corner);
            }
        }
        // An empty override: no box, and no `CollisionEvent` either.
        Kind::EndPortal => {}
        // `Block.addCollisionBoxesToList`. `BlockLilyPad` only steps aside
        // for an `EntityBoat`; `BlockSlab` and `BlockPistonBase` assign
        // bounds that `getCollisionBoundingBoxFromPool` derives from the
        // state again.
        _ => sink.add(x, y, z, collision_box_of(d, w, x, y, z)),
    }
}

/// `Block.addCollisionBoxesToList`: append the block's collision boxes that
/// intersect `mask` (world coordinates).
///
/// The entity is taken to be an ordinary one: only `BlockLilyPad` looks at
/// it, to let an `EntityBoat` through.
pub fn add_collision_boxes(
    w: &impl BlockAccess,
    x: i32,
    y: i32,
    z: i32,
    mask: &AxisAlignedBB,
    out: &mut CollidingBoxes,
) {
    add_collision_boxes_with_event(w, x, y, z, mask, out, &mut no_collision_listener);
}

/// A `CollisionEvent` nobody listens to.
fn no_collision_listener(_boxes: &mut CollidingBoxes, _x: i32, _y: i32, _z: i32) -> bool {
    false
}

/// [`add_collision_boxes`] with CheatBreaker's `CollisionEvent`.
///
/// `event(boxes, x, y, z)` stands for `EventBus.handleEvent(new
/// CollisionEvent(list, x, y, z))`: it is called once for every box the
/// block is about to offer (and once for a block with no box, air
/// included), may push boxes of its own, and returns `isCanceled()` — true
/// keeps the block's box out of the list.
pub fn add_collision_boxes_with_event<E>(
    w: &impl BlockAccess,
    x: i32,
    y: i32,
    z: i32,
    mask: &AxisAlignedBB,
    out: &mut CollidingBoxes,
    event: &mut E,
) where
    E: FnMut(&mut CollidingBoxes, i32, i32, i32) -> bool,
{
    let mut sink = Sink { mask, out, event };
    add_boxes_of(block_at(w, x, y, z), w, x, y, z, &mut sink);
}

/// `Block.canCollideCheck(meta, hitLiquid)`: whether a ray trace can hit the
/// block (`hit_liquid` is true when the ray stops on liquids, as when
/// holding a bucket).
pub fn can_collide_check(id: u16, meta: u8, hit_liquid: bool) -> bool {
    match kind_of(block_for_id(id)) {
        Kind::Air => false,
        // BlockLiquid: source blocks only.
        Kind::Liquid => hit_liquid && meta == 0,
        // BlockFire.isCollidable
        Kind::Fire => false,
        // `BlockStairs` asks the block it is made of; all of those are
        // collidable. Everything else is `Block.isCollidable`.
        _ => true,
    }
}

// ---------------------------------------------------------------------------
// collisionRayTrace
// ---------------------------------------------------------------------------

/// `BlockStairs.collisionRayTrace`: the eight octants of the block are
/// traced one by one, the two the stairs leave empty are dropped, and of
/// the rest the hit farthest from `end` wins. Neighbours play no part, so
/// corner stairs are traced as straight ones, and a hit exactly at `end`
/// (distance 0) is never taken.
fn stairs_ray_trace(
    w: &impl BlockAccess,
    x: i32,
    y: i32,
    z: i32,
    start: Vec3,
    end: Vec3,
) -> Option<BlockHit> {
    let meta = meta_at(w, x, y, z);
    let facing = meta & 3;
    let upside_down = (meta & 4) == 4;
    let empty = STAIRS_EMPTY_OCTANTS[(facing + if upside_down { 4 } else { 0 }) as usize];
    let mut hits: [Option<BlockHit>; 8] = [None; 8];
    for (octant, hit) in hits.iter_mut().enumerate() {
        let b = stairs_octant_bounds(octant as i32);
        *hit = ray_trace_bounds(&b, x, y, z, start, end);
    }
    for octant in empty {
        hits[octant] = None;
    }
    let mut best: Option<BlockHit> = None;
    let mut best_distance = 0.0f64;
    for hit in hits.into_iter().flatten() {
        let distance = hit.pos.square_distance_to(end);
        if distance > best_distance {
            best = Some(hit);
            best_distance = distance;
        }
    }
    best
}

/// `Block.collisionRayTrace`: intersect the segment `start → end` with the
/// block's bounds.
///
/// `BlockStairs` traces its octants instead, and `BlockTorch` assigns the
/// bounds it traces itself; the other overrides (`BlockDoor`,
/// `BlockTrapDoor`, `BlockRailBase`) repeat what the default does.
pub fn collision_ray_trace(
    w: &impl BlockAccess,
    x: i32,
    y: i32,
    z: i32,
    start: Vec3,
    end: Vec3,
) -> Option<BlockHit> {
    let d = block_at(w, x, y, z);
    match kind_of(d) {
        Kind::Stairs => stairs_ray_trace(w, x, y, z, start, end),
        _ => ray_trace_bounds(&bounds_of(d, w, x, y, z), x, y, z, start, end),
    }
}

/// The body of `Block.collisionRayTrace` for explicit bounds.
pub fn ray_trace_bounds(
    b: &Bounds,
    x: i32,
    y: i32,
    z: i32,
    start: Vec3,
    end: Vec3,
) -> Option<BlockHit> {
    // `addVector(-x, -y, -z)`: the ints are negated before they widen.
    let (nx, ny, nz) = (
        x.wrapping_neg() as f64,
        y.wrapping_neg() as f64,
        z.wrapping_neg() as f64,
    );
    let start = start.add_vector(nx, ny, nz);
    let end = end.add_vector(nx, ny, nz);
    let in_yz = |v: &Vec3| v.y >= b[1] && v.y <= b[4] && v.z >= b[2] && v.z <= b[5];
    let in_xz = |v: &Vec3| v.x >= b[0] && v.x <= b[3] && v.z >= b[2] && v.z <= b[5];
    let in_xy = |v: &Vec3| v.x >= b[0] && v.x <= b[3] && v.y >= b[1] && v.y <= b[4];
    // In vanilla's evaluation order, with the side each candidate reports.
    let candidates = [
        (start.intermediate_with_x(end, b[0]).filter(in_yz), 4u8),
        (start.intermediate_with_x(end, b[3]).filter(in_yz), 5),
        (start.intermediate_with_y(end, b[1]).filter(in_xz), 0),
        (start.intermediate_with_y(end, b[4]).filter(in_xz), 1),
        (start.intermediate_with_z(end, b[2]).filter(in_xy), 2),
        (start.intermediate_with_z(end, b[5]).filter(in_xy), 3),
    ];
    let mut best: Option<(Vec3, u8)> = None;
    for (point, side) in candidates {
        let Some(p) = point else { continue };
        let nearer = match best {
            None => true,
            Some((q, _)) => start.square_distance_to(p) < start.square_distance_to(q),
        };
        if nearer {
            best = Some((p, side));
        }
    }
    best.map(|(p, side)| BlockHit {
        x,
        y,
        z,
        side,
        pos: p.add_vector(x as f64, y as f64, z as f64),
    })
}

/// `World.func_147447_a(start, end, stopOnLiquid,
/// ignoreBlockWithoutBoundingBox, returnLastUncollidableBlock)`.
///
/// With `return_last_uncollidable_block` a trace that hits nothing returns
/// the last block it passed whose `canCollideCheck` failed — the air block
/// the ray ends in, more often than not. Vanilla marks that result `MISS`;
/// [`ray_trace_blocks_typed`] keeps the mark, and without it the two are
/// told apart by [`can_collide_check`] on the returned block.
pub fn ray_trace_blocks(
    w: &impl BlockAccess,
    start: Vec3,
    end: Vec3,
    stop_on_liquid: bool,
    ignore_block_without_bounding_box: bool,
    return_last_uncollidable_block: bool,
) -> Option<BlockHit> {
    ray_trace_blocks_typed(
        w,
        start,
        end,
        stop_on_liquid,
        ignore_block_without_bounding_box,
        return_last_uncollidable_block,
    )
    .map(|(_, hit)| hit)
}

/// [`ray_trace_blocks`] with the `typeOfHit` of the result: `Block` for a
/// hit, `Miss` for the last uncollidable block (whose `pos` is where the ray
/// entered it and whose `side` is the face it entered through).
///
/// The mouse-over trace (`EntityLivingBase.rayTrace`) asks for that block,
/// and `EntityRenderer.getMouseOver` measures how far an entity may be
/// picked against the `pos` of whatever comes back, a `Miss` included.
///
/// Vanilla advances the caller's `start` vector in place while it walks the
/// ray; here it is a copy.
pub fn ray_trace_blocks_typed(
    w: &impl BlockAccess,
    start: Vec3,
    end: Vec3,
    stop_on_liquid: bool,
    ignore_block_without_bounding_box: bool,
    return_last_uncollidable_block: bool,
) -> Option<(HitType, BlockHit)> {
    let mut start = start;
    if start.x.is_nan() || start.y.is_nan() || start.z.is_nan() {
        return None;
    }
    if end.x.is_nan() || end.y.is_nan() || end.z.is_nan() {
        return None;
    }
    let ex = MathHelper::floor_double(end.x);
    let ey = MathHelper::floor_double(end.y);
    let ez = MathHelper::floor_double(end.z);
    let mut x = MathHelper::floor_double(start.x);
    let mut y = MathHelper::floor_double(start.y);
    let mut z = MathHelper::floor_double(start.z);

    let id = w.block_id(x, y, z);
    let meta = w.block_meta(x, y, z);
    if (!ignore_block_without_bounding_box || has_collision_box(w, x, y, z))
        && can_collide_check(id, meta, stop_on_liquid)
        && let Some(hit) = collision_ray_trace(w, x, y, z, start, end)
    {
        return Some((HitType::Block, hit));
    }

    let mut last_uncollidable: Option<(HitType, BlockHit)> = None;
    let mut steps = 200;
    while steps >= 0 {
        steps -= 1;
        if start.x.is_nan() || start.y.is_nan() || start.z.is_nan() {
            return None;
        }
        if x == ex && y == ey && z == ez {
            return if return_last_uncollidable_block {
                last_uncollidable
            } else {
                None
            };
        }

        let (mut has_x, mut has_y, mut has_z) = (true, true, true);
        let (mut nx, mut ny, mut nz) = (999.0f64, 999.0f64, 999.0f64);
        if ex > x {
            nx = x as f64 + 1.0;
        } else if ex < x {
            nx = x as f64 + 0.0;
        } else {
            has_x = false;
        }
        if ey > y {
            ny = y as f64 + 1.0;
        } else if ey < y {
            ny = y as f64 + 0.0;
        } else {
            has_y = false;
        }
        if ez > z {
            nz = z as f64 + 1.0;
        } else if ez < z {
            nz = z as f64 + 0.0;
        } else {
            has_z = false;
        }

        let (mut tx, mut ty, mut tz) = (999.0f64, 999.0f64, 999.0f64);
        let dx = end.x - start.x;
        let dy = end.y - start.y;
        let dz = end.z - start.z;
        if has_x {
            tx = (nx - start.x) / dx;
        }
        if has_y {
            ty = (ny - start.y) / dy;
        }
        if has_z {
            tz = (nz - start.z) / dz;
        }

        let side: u8;
        if tx < ty && tx < tz {
            side = if ex > x { 4 } else { 5 };
            start.x = nx;
            start.y += dy * tx;
            start.z += dz * tx;
        } else if ty < tz {
            side = if ey > y { 0 } else { 1 };
            start.x += dx * ty;
            start.y = ny;
            start.z += dz * ty;
        } else {
            side = if ez > z { 2 } else { 3 };
            start.x += dx * tz;
            start.y += dy * tz;
            start.z = nz;
        }

        x = MathHelper::floor_double(start.x);
        if side == 5 {
            x -= 1;
        }
        y = MathHelper::floor_double(start.y);
        if side == 1 {
            y -= 1;
        }
        z = MathHelper::floor_double(start.z);
        if side == 3 {
            z -= 1;
        }

        let id = w.block_id(x, y, z);
        let meta = w.block_meta(x, y, z);
        if !ignore_block_without_bounding_box || has_collision_box(w, x, y, z) {
            if can_collide_check(id, meta, stop_on_liquid) {
                if let Some(hit) = collision_ray_trace(w, x, y, z, start, end) {
                    return Some((HitType::Block, hit));
                }
            } else {
                last_uncollidable = Some((
                    HitType::Miss,
                    BlockHit {
                        x,
                        y,
                        z,
                        side,
                        pos: start,
                    },
                ));
            }
        }
    }
    if return_last_uncollidable_block {
        last_uncollidable
    } else {
        None
    }
}

/// The block part of `World.getCollidingBoundingBoxes(entity, bb)`: every
/// block collision box intersecting `bb`.
pub fn colliding_boxes(w: &impl BlockAccess, bb: &AxisAlignedBB, out: &mut CollidingBoxes) {
    colliding_boxes_with_event(w, bb, out, &mut no_collision_listener);
}

/// [`colliding_boxes`] with CheatBreaker's `CollisionEvent`, see
/// [`add_collision_boxes_with_event`]. The event fires for every position
/// the query visits, in vanilla's order (x, then z, then y from one block
/// below the box upwards).
pub fn colliding_boxes_with_event<E>(
    w: &impl BlockAccess,
    bb: &AxisAlignedBB,
    out: &mut CollidingBoxes,
    event: &mut E,
) where
    E: FnMut(&mut CollidingBoxes, i32, i32, i32) -> bool,
{
    let x0 = MathHelper::floor_double(bb.min_x);
    let x1 = MathHelper::floor_double(bb.max_x + 1.0);
    let y0 = MathHelper::floor_double(bb.min_y);
    let y1 = MathHelper::floor_double(bb.max_y + 1.0);
    let z0 = MathHelper::floor_double(bb.min_z);
    let z1 = MathHelper::floor_double(bb.max_z + 1.0);
    let mut sink = Sink {
        mask: bb,
        out,
        event,
    };
    let in_world = -30_000_000..30_000_000;
    for x in x0..x1 {
        for z in z0..z1 {
            if !w.block_exists(x, z) {
                continue;
            }
            for y in y0 - 1..y1 {
                if in_world.contains(&x) && in_world.contains(&z) {
                    add_boxes_of(block_at(w, x, y, z), w, x, y, z, &mut sink);
                } else {
                    // Beyond the edge of the world every position collides
                    // as `Blocks.stone`.
                    sink.add_bounds(x, y, z, &FULL);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// BlockLiquid
// ---------------------------------------------------------------------------

/// `BlockLiquid.func_149801_b(meta)`: the fraction of the block a liquid of
/// this level leaves empty at the top.
pub fn liquid_height_percent(meta: u8) -> f32 {
    let mut level = meta as i32;
    if level >= 8 {
        level = 0;
    }
    (level + 1) as f32 / 9.0
}

/// `BlockLiquid.func_149798_e` (`getEffectiveFlowDecay`) for a liquid of
/// `material`: −1 where there is another material, 0 for a falling column.
fn effective_flow_decay(material: &Material, w: &impl BlockAccess, x: i32, y: i32, z: i32) -> i32 {
    if !same_material(block_at(w, x, y, z).material, material) {
        -1
    } else {
        let mut decay = meta_at(w, x, y, z);
        if decay >= 8 {
            decay = 0;
        }
        decay
    }
}

/// `BlockLiquid.isBlockSolid` as `func_149800_f` asks it, for a side that is
/// never the top: a solid block that is neither this liquid nor ice.
fn liquid_is_block_solid(
    material: &Material,
    w: &impl BlockAccess,
    x: i32,
    y: i32,
    z: i32,
) -> bool {
    let other = block_at(w, x, y, z).material;
    !same_material(other, material) && other.name != "ice" && other.solid
}

/// `Vec3.normalize`. The length goes through `MathHelper.sqrt_double`, which
/// returns a float.
fn normalize(v: Vec3) -> Vec3 {
    let length = MathHelper::sqrt_double(v.x * v.x + v.y * v.y + v.z * v.z) as f64;
    if length < 1.0e-4 {
        Vec3::new(0.0, 0.0, 0.0)
    } else {
        Vec3::new(v.x / length, v.y / length, v.z / length)
    }
}

/// `BlockLiquid.func_149800_f` (`getFlowVector`): the direction a liquid
/// block pushes entities, as added by `velocityToAddToEntity`.
///
/// Zero for a block that is not a liquid (`Block.velocityToAddToEntity`
/// adds nothing).
pub fn liquid_flow_vector(w: &impl BlockAccess, x: i32, y: i32, z: i32) -> Vec3 {
    let d = block_at(w, x, y, z);
    let mut flow = Vec3::new(0.0, 0.0, 0.0);
    if kind_of(d) != Kind::Liquid {
        return flow;
    }
    let material = d.material;
    let decay = effective_flow_decay(material, w, x, y, z);
    for side in 0..4 {
        let mut nx = x;
        let mut nz = z;
        if side == 0 {
            nx = x - 1;
        }
        if side == 1 {
            nz = z - 1;
        }
        if side == 2 {
            nx += 1;
        }
        if side == 3 {
            nz += 1;
        }
        let mut neighbour = effective_flow_decay(material, w, nx, y, nz);
        if neighbour < 0 {
            if !block_at(w, nx, y, nz).material.blocks_movement {
                neighbour = effective_flow_decay(material, w, nx, y - 1, nz);
                if neighbour >= 0 {
                    let slope = neighbour - (decay - 8);
                    // The y term is `(y - y) * slope`.
                    flow =
                        flow.add_vector(((nx - x) * slope) as f64, 0.0, ((nz - z) * slope) as f64);
                }
            }
        } else {
            let slope = neighbour - decay;
            flow = flow.add_vector(((nx - x) * slope) as f64, 0.0, ((nz - z) * slope) as f64);
        }
    }
    if meta_at(w, x, y, z) >= 8 {
        // A falling column beside a wall, here or one block up, is pulled
        // down hard.
        let walled = liquid_is_block_solid(material, w, x, y, z - 1)
            || liquid_is_block_solid(material, w, x, y, z + 1)
            || liquid_is_block_solid(material, w, x - 1, y, z)
            || liquid_is_block_solid(material, w, x + 1, y, z)
            || liquid_is_block_solid(material, w, x, y + 1, z - 1)
            || liquid_is_block_solid(material, w, x, y + 1, z + 1)
            || liquid_is_block_solid(material, w, x - 1, y + 1, z)
            || liquid_is_block_solid(material, w, x + 1, y + 1, z);
        if walled {
            flow = normalize(flow).add_vector(0.0, -6.0, 0.0);
        }
    }
    normalize(flow)
}

// ---------------------------------------------------------------------------
// BlockPistonMoving
// ---------------------------------------------------------------------------

/// The block a `TileEntityPiston` carries, unless `BlockPistonMoving` would
/// ignore it (`block == this || block.getMaterial() == Material.air`).
fn moving_piston_block(stored_id: u16) -> Option<&'static BlockDef> {
    let stored = block_for_id(stored_id);
    (stored.id != PISTON_EXTENSION && stored.material.name != "air").then_some(stored)
}

/// `Facing.offsets{X,Y,Z}ForSide[side]`. Vanilla indexes the arrays
/// unchecked and would throw for a side above 5.
fn side_offsets(side: u8) -> Option<(i32, i32, i32)> {
    let side = side as usize;
    Some((
        *OFFSETS_X_FOR_SIDE.get(side)?,
        *OFFSETS_Y_FOR_SIDE.get(side)?,
        *OFFSETS_Z_FOR_SIDE.get(side)?,
    ))
}

/// `BlockPistonMoving.setBlockBoundsBasedOnState` for a moving piston block
/// (`piston_extension`) whose `TileEntityPiston` carries block `stored_id`
/// towards `side` (`func_145864_c`).
///
/// `progress` is `func_145860_a(0.0F)`, replaced by `1.0F - progress` when
/// the tile entity is extending (`func_145868_b`). The carried block's
/// bounds are evaluated at the piston block's own position and metadata, as
/// vanilla does. `None` where vanilla leaves the bounds untouched (the
/// carried block is air or another moving piston).
pub fn moving_piston_bounds(
    w: &impl BlockAccess,
    x: i32,
    y: i32,
    z: i32,
    stored_id: u16,
    progress: f32,
    side: u8,
) -> Option<Bounds> {
    let stored = moving_piston_block(stored_id)?;
    let (ox, oy, oz) = side_offsets(side)?;
    let b = bounds_of(stored, w, x, y, z);
    let dx = (ox as f32 * progress) as f64;
    let dy = (oy as f32 * progress) as f64;
    let dz = (oz as f32 * progress) as f64;
    Some([
        b[0] - dx,
        b[1] - dy,
        b[2] - dz,
        b[3] - dx,
        b[4] - dy,
        b[5] - dz,
    ])
}

/// `BlockPistonMoving.func_149964_a(world, x, y, z, block, progress, side)`:
/// the collision box of a moving piston block, which is the carried block's
/// own box with the face towards `side` held back by `progress`.
///
/// `getCollisionBoundingBoxFromPool` calls it with the `progress` described
/// at [`moving_piston_bounds`]. The other functions of this module have no
/// tile entity to ask and treat the block as vanilla treats one without:
/// no collision box.
pub fn moving_piston_box(
    w: &impl BlockAccess,
    x: i32,
    y: i32,
    z: i32,
    stored_id: u16,
    progress: f32,
    side: u8,
) -> Option<AxisAlignedBB> {
    let stored = moving_piston_block(stored_id)?;
    let (ox, oy, oz) = side_offsets(side)?;
    let mut bb = collision_box_of(stored, w, x, y, z)?;
    if ox < 0 {
        bb.min_x -= (ox as f32 * progress) as f64;
    } else {
        bb.max_x -= (ox as f32 * progress) as f64;
    }
    if oy < 0 {
        bb.min_y -= (oy as f32 * progress) as f64;
    } else {
        bb.max_y -= (oy as f32 * progress) as f64;
    }
    if oz < 0 {
        bb.min_z -= (oz as f32 * progress) as f64;
    } else {
        bb.max_z -= (oz as f32 * progress) as f64;
    }
    Some(bb)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::access::MapBlocks;
    use crate::block::block_by_name;
    use mc_core::JavaRandom;

    fn id(name: &str) -> u16 {
        block_by_name(name).expect("registered block").id
    }

    /// A world holding one block at the origin.
    fn one(name: &str, meta: u8) -> MapBlocks {
        let mut w = MapBlocks::new();
        w.set_named(0, 0, 0, name, meta);
        w
    }

    fn aabb(b: [f64; 6]) -> AxisAlignedBB {
        AxisAlignedBB::new(b[0], b[1], b[2], b[3], b[4], b[5])
    }

    /// `addCollisionBoxesToList` with a query box that covers everything a
    /// block can reach.
    fn boxes(w: &MapBlocks, x: i32, y: i32, z: i32) -> Vec<AxisAlignedBB> {
        let mask = AxisAlignedBB::new(
            x as f64 - 1.0,
            y as f64 - 1.0,
            z as f64 - 1.0,
            x as f64 + 2.0,
            y as f64 + 3.0,
            z as f64 + 2.0,
        );
        let mut out = CollidingBoxes::new();
        add_collision_boxes(w, x, y, z, &mask, &mut out);
        out.to_vec()
    }

    fn trace(w: &MapBlocks, start: [f64; 3], end: [f64; 3], liquid: bool) -> Option<BlockHit> {
        ray_trace_blocks(
            w,
            Vec3::new(start[0], start[1], start[2]),
            Vec3::new(end[0], end[1], end[2]),
            liquid,
            false,
            false,
        )
    }

    #[test]
    fn ray_hits_the_near_face_of_a_full_cube() {
        let mut w = MapBlocks::new();
        w.set_named(0, 0, 5, "stone", 0);
        let hit = ray_trace_blocks(
            &w,
            Vec3::new(0.5, 0.5, 0.5),
            Vec3::new(0.5, 0.5, 9.5),
            false,
            false,
            false,
        )
        .expect("hit");
        assert_eq!((hit.x, hit.y, hit.z, hit.side), (0, 0, 5, 2));
        assert!((hit.pos.z - 5.0).abs() < 1e-9);
    }

    #[test]
    fn ray_misses_in_an_empty_world() {
        let w = MapBlocks::new();
        assert!(
            ray_trace_blocks(
                &w,
                Vec3::new(0.5, 0.5, 0.5),
                Vec3::new(3.5, 2.5, 9.5),
                false,
                false,
                false
            )
            .is_none()
        );
    }

    #[test]
    fn full_cubes_collide() {
        let mut w = MapBlocks::new();
        w.set_named(0, 0, 0, "stone", 0);
        let mut out = CollidingBoxes::new();
        colliding_boxes(
            &w,
            &AxisAlignedBB::new(0.2, 0.9, 0.2, 0.8, 2.7, 0.8),
            &mut out,
        );
        assert_eq!(out.len(), 1);
        assert_eq!(out[0], AxisAlignedBB::new(0.0, 0.0, 0.0, 1.0, 1.0, 1.0));
    }

    #[test]
    fn every_registered_class_is_classified() {
        for b in BLOCKS {
            assert!(classify(b).is_some(), "{} ({})", b.class, b.name);
        }
        assert_eq!(BLOCKS[0].id, 0, "block_for_id falls back to air");
        assert_eq!(kind_of(block_for_id(4000)), Kind::Air);
    }

    #[test]
    fn block_constants_match_the_registry() {
        assert_eq!(id("glass"), GLASS);
        assert_eq!(id("piston_extension"), PISTON_EXTENSION);
        assert_eq!(id("stained_glass"), STAINED_GLASS);
        assert_eq!(id("fence_gate"), FENCE_GATE);
        assert_eq!(id("stained_glass_pane"), STAINED_GLASS_PANE);
        assert_eq!(
            kind_of(block_for_id(id("standing_sign"))),
            Kind::StandingSign
        );
        assert_eq!(kind_of(block_for_id(id("wall_sign"))), Kind::WallSign);
        assert_eq!(kind_of(block_for_id(id("stone_slab"))), Kind::Slab);
        assert_eq!(kind_of(block_for_id(id("double_stone_slab"))), Kind::Block);
        assert_eq!(kind_of(block_for_id(id("double_wooden_slab"))), Kind::Block);
    }

    #[test]
    fn plain_blocks_are_full_cubes() {
        for name in ["stone", "glass", "leaves", "ice", "beacon", "mob_spawner"] {
            let mut w = MapBlocks::new();
            w.set_named(3, 4, 5, name, 0);
            assert_eq!(block_bounds(&w, 3, 4, 5), FULL, "{name}");
            assert_eq!(
                boxes(&w, 3, 4, 5),
                vec![AxisAlignedBB::new(3.0, 4.0, 5.0, 4.0, 5.0, 6.0)],
                "{name}"
            );
            assert_eq!(
                selected_box(&w, 3, 4, 5),
                AxisAlignedBB::new(3.0, 4.0, 5.0, 4.0, 5.0, 6.0)
            );
        }
    }

    #[test]
    fn slab_halves() {
        let lower = one("stone_slab", 3);
        assert_eq!(
            block_bounds(&lower, 0, 0, 0),
            [0.0, 0.0, 0.0, 1.0, 0.5, 1.0]
        );
        assert_eq!(
            boxes(&lower, 0, 0, 0),
            vec![aabb([0.0, 0.0, 0.0, 1.0, 0.5, 1.0])]
        );
        let upper = one("wooden_slab", 8 | 2);
        assert_eq!(
            block_bounds(&upper, 0, 0, 0),
            [0.0, 0.5, 0.0, 1.0, 1.0, 1.0]
        );
        assert_eq!(
            boxes(&upper, 0, 0, 0),
            vec![aabb([0.0, 0.5, 0.0, 1.0, 1.0, 1.0])]
        );
        // A double slab ignores the "upper" bit.
        let double = one("double_stone_slab", 8);
        assert_eq!(block_bounds(&double, 0, 0, 0), FULL);
        assert_eq!(boxes(&double, 0, 0, 0), vec![aabb(FULL)]);
    }

    #[test]
    fn straight_stairs_are_a_slab_and_a_step() {
        let steps = [
            (0u8, [0.5, 0.5, 0.0, 1.0, 1.0, 1.0]),
            (1, [0.0, 0.5, 0.0, 0.5, 1.0, 1.0]),
            (2, [0.0, 0.5, 0.5, 1.0, 1.0, 1.0]),
            (3, [0.0, 0.5, 0.0, 1.0, 1.0, 0.5]),
        ];
        for (meta, step) in steps {
            let w = one("oak_stairs", meta);
            assert_eq!(
                boxes(&w, 0, 0, 0),
                vec![aabb([0.0, 0.0, 0.0, 1.0, 0.5, 1.0]), aabb(step)],
                "meta {meta}"
            );
        }
        // Upside down: the slab is the upper half, the step hangs below.
        let w = one("stone_stairs", 4 | 1);
        assert_eq!(
            boxes(&w, 0, 0, 0),
            vec![
                aabb([0.0, 0.5, 0.0, 1.0, 1.0, 1.0]),
                aabb([0.0, 0.0, 0.0, 0.5, 0.5, 1.0])
            ]
        );
        // The outline is the whole cube, and so are the resting bounds;
        // a ray trace leaves the last octant behind.
        assert_eq!(selected_box(&w, 0, 0, 0), aabb(FULL));
        assert_eq!(block_bounds(&w, 0, 0, 0), FULL);
        assert_eq!(
            bounds_after_ray_trace(&w, 0, 0, 0),
            [0.5, 0.5, 0.5, 1.0, 1.0, 1.0]
        );
        assert_eq!(
            bounds_after_ray_trace(&one("stone_slab", 8), 0, 0, 0),
            [0.0, 0.5, 0.0, 1.0, 1.0, 1.0]
        );
        assert!(has_collision_box(&w, 0, 0, 0));
        assert_eq!(collision_box(&w, 0, 0, 0), Some(aabb(FULL)));
        assert_eq!(collision_box(&MapBlocks::new(), 0, 0, 0), None);
    }

    #[test]
    fn stairs_turn_corners() {
        // Outer corner: the stairs ahead (+X) turn towards +Z, so only the
        // −Z half of the step remains.
        let mut w = one("oak_stairs", 0);
        w.set_named(1, 0, 0, "brick_stairs", 3);
        assert_eq!(
            boxes(&w, 0, 0, 0),
            vec![
                aabb([0.0, 0.0, 0.0, 1.0, 0.5, 1.0]),
                aabb([0.5, 0.5, 0.0, 1.0, 1.0, 0.5])
            ]
        );
        // ... unless the stairs beside it continue the straight run.
        w.set_named(0, 0, 1, "oak_stairs", 0);
        assert_eq!(boxes(&w, 0, 0, 0).len(), 2);
        assert_eq!(boxes(&w, 0, 0, 0)[1], aabb([0.5, 0.5, 0.0, 1.0, 1.0, 1.0]));

        // Inner corner: the stairs behind (−X) turn, adding a quarter step.
        let mut w = one("oak_stairs", 0);
        w.set_named(-1, 0, 0, "oak_stairs", 3);
        assert_eq!(
            boxes(&w, 0, 0, 0),
            vec![
                aabb([0.0, 0.0, 0.0, 1.0, 0.5, 1.0]),
                aabb([0.5, 0.5, 0.0, 1.0, 1.0, 1.0]),
                aabb([0.0, 0.5, 0.0, 0.5, 1.0, 0.5])
            ]
        );
        // Stairs the other way up do not count.
        w.set_named(-1, 0, 0, "oak_stairs", 4 | 3);
        assert_eq!(boxes(&w, 0, 0, 0).len(), 2);
    }

    #[test]
    fn stairs_are_ray_traced_by_octant() {
        // Facing 0: the step is the +X half, the upper −X octants are empty.
        let w = one("oak_stairs", 0);
        let low = trace(&w, [0.25, 2.5, 0.25], [0.25, -1.0, 0.25], false).expect("slab half");
        assert_eq!((low.x, low.y, low.z, low.side), (0, 0, 0, 1));
        assert_eq!(low.pos, Vec3::new(0.25, 0.5, 0.25));
        let high = trace(&w, [0.75, 2.5, 0.25], [0.75, -1.0, 0.25], false).expect("step");
        assert_eq!(high.side, 1);
        assert_eq!(high.pos, Vec3::new(0.75, 1.0, 0.25));
        // From the low side the riser of the step is hit, half-way in.
        let riser = trace(&w, [-1.0, 0.75, 0.5], [2.0, 0.75, 0.5], false).expect("riser");
        assert_eq!(riser.side, 4);
        assert_eq!(riser.pos, Vec3::new(0.5, 0.75, 0.5));
    }

    #[test]
    fn fences_connect_and_stand_one_and_a_half_high() {
        let mut w = one("fence", 0);
        assert_eq!(
            block_bounds(&w, 0, 0, 0),
            [0.375, 0.0, 0.375, 0.625, 1.0, 0.625]
        );
        assert_eq!(
            boxes(&w, 0, 0, 0),
            vec![aabb([0.375, 0.0, 0.375, 0.625, 1.5, 0.625])]
        );
        // A fence to the north and a solid cube to the east.
        w.set_named(0, 0, -1, "fence", 0);
        w.set_named(1, 0, 0, "stone", 0);
        assert_eq!(
            block_bounds(&w, 0, 0, 0),
            [0.375, 0.0, 0.0, 1.0, 1.0, 0.625]
        );
        assert_eq!(
            boxes(&w, 0, 0, 0),
            vec![
                aabb([0.375, 0.0, 0.0, 0.625, 1.5, 0.625]),
                aabb([0.375, 0.0, 0.375, 1.0, 1.5, 0.625])
            ]
        );
        assert_eq!(selected_box(&w, 0, 0, 0).max_y, 1.0);

        // What a fence does and does not connect to.
        for (name, connects) in [
            ("fence_gate", true),
            ("planks", true),
            ("nether_brick_fence", false),
            ("glass", false),
            ("pumpkin", false),
            ("melon_block", false),
            ("stone_slab", false),
            ("leaves", false),
            ("cobblestone_wall", false),
        ] {
            let mut w = one("fence", 0);
            w.set_named(-1, 0, 0, name, 0);
            let expected = if connects { 0.0 } else { 0.375 };
            assert_eq!(block_bounds(&w, 0, 0, 0)[0], expected, "{name}");
        }
    }

    #[test]
    fn fence_gates() {
        let mut w = MapBlocks::new();
        w.set_named(2, 5, 7, "fence_gate", 0);
        assert_eq!(
            block_bounds(&w, 2, 5, 7),
            [0.0, 0.0, 0.375, 1.0, 1.0, 0.625]
        );
        assert_eq!(
            collision_box(&w, 2, 5, 7),
            Some(AxisAlignedBB::new(2.0, 5.0, 7.375, 3.0, 6.5, 7.625))
        );
        w.set_named(2, 5, 7, "fence_gate", 1);
        assert_eq!(
            block_bounds(&w, 2, 5, 7),
            [0.375, 0.0, 0.0, 0.625, 1.0, 1.0]
        );
        assert_eq!(
            collision_box(&w, 2, 5, 7),
            Some(AxisAlignedBB::new(2.375, 5.0, 7.0, 2.625, 6.5, 8.0))
        );
        // Open: selectable, but nothing to walk into.
        w.set_named(2, 5, 7, "fence_gate", 4 | 1);
        assert!(!has_collision_box(&w, 2, 5, 7));
        assert!(boxes(&w, 2, 5, 7).is_empty());
        assert_eq!(
            block_bounds(&w, 2, 5, 7),
            [0.375, 0.0, 0.0, 0.625, 1.0, 1.0]
        );
    }

    #[test]
    fn walls_connect_and_stand_one_and_a_half_high() {
        let mut w = one("cobblestone_wall", 0);
        assert_eq!(
            block_bounds(&w, 0, 0, 0),
            [0.25, 0.0, 0.25, 0.75, 1.0, 0.75]
        );
        assert_eq!(
            boxes(&w, 0, 0, 0),
            vec![aabb([0.25, 0.0, 0.25, 0.75, 1.5, 0.75])]
        );
        // A straight run is lower and thinner, but collides just as high.
        w.set_named(0, 0, -1, "cobblestone_wall", 0);
        w.set_named(0, 0, 1, "cobblestone_wall", 1);
        assert_eq!(
            block_bounds(&w, 0, 0, 0),
            [0.3125, 0.0, 0.0, 0.6875, 0.8125, 1.0]
        );
        assert_eq!(
            boxes(&w, 0, 0, 0),
            vec![aabb([0.3125, 0.0, 0.0, 0.6875, 1.5, 1.0])]
        );
        // A third connection makes it a post again.
        w.set_named(1, 0, 0, "fence_gate", 0);
        assert_eq!(block_bounds(&w, 0, 0, 0), [0.25, 0.0, 0.0, 1.0, 1.0, 1.0]);
    }

    #[test]
    fn panes() {
        // Alone: a full cross.
        let mut w = one("glass_pane", 0);
        assert_eq!(block_bounds(&w, 0, 0, 0), FULL);
        assert_eq!(
            boxes(&w, 0, 0, 0),
            vec![
                aabb([0.0, 0.0, 0.4375, 1.0, 1.0, 0.5625]),
                aabb([0.4375, 0.0, 0.0, 0.5625, 1.0, 1.0])
            ]
        );
        // One neighbour to the west: half a bar.
        w.set_named(-1, 0, 0, "glass", 0);
        assert_eq!(
            block_bounds(&w, 0, 0, 0),
            [0.0, 0.0, 0.4375, 0.5625, 1.0, 0.5625]
        );
        assert_eq!(
            boxes(&w, 0, 0, 0),
            vec![aabb([0.0, 0.0, 0.4375, 0.5, 1.0, 0.5625])]
        );
        // West and south: an L.
        w.set_named(0, 0, 1, "iron_bars", 0);
        assert_eq!(
            boxes(&w, 0, 0, 0),
            vec![
                aabb([0.0, 0.0, 0.4375, 0.5, 1.0, 0.5625]),
                aabb([0.4375, 0.0, 0.5, 0.5625, 1.0, 1.0])
            ]
        );

        // Panes connect to opaque cubes, glass, other panes and — through
        // the `opaque` field — leaves, but not to fences or slabs.
        for (name, connects) in [
            ("stone", true),
            ("stained_glass", true),
            ("stained_glass_pane", true),
            ("leaves", true),
            ("leaves2", true),
            ("double_stone_slab", true),
            ("fence", false),
            ("stone_slab", false),
            ("ice", false),
        ] {
            // (A pane with no connection at all is a full cross, so give
            // it one to the north.)
            let mut w = one("iron_bars", 0);
            w.set_named(0, 0, -1, "stone", 0);
            w.set_named(1, 0, 0, name, 0);
            let expected = if connects { 1.0 } else { 0.5625 };
            assert_eq!(block_bounds(&w, 0, 0, 0)[3], expected, "{name}");
        }
    }

    #[test]
    fn doors_open_and_closed() {
        let thin = 0.1875;
        let mut w = MapBlocks::new();
        w.set_named(0, 0, 0, "wooden_door", 0);
        w.set_named(0, 1, 0, "wooden_door", 8);
        // Closed, facing 0: against the west face, both halves alike.
        for y in [0, 1] {
            assert_eq!(block_bounds(&w, 0, y, 0), [0.0, 0.0, 0.0, thin, 1.0, 1.0]);
            assert_eq!(
                collision_box(&w, 0, y, 0),
                Some(AxisAlignedBB::new(
                    0.0,
                    y as f64,
                    0.0,
                    thin,
                    y as f64 + 1.0,
                    1.0
                ))
            );
        }
        // Open: the lower half carries the bit, the upper half follows.
        w.set_named(0, 0, 0, "wooden_door", 4);
        for y in [0, 1] {
            assert_eq!(block_bounds(&w, 0, y, 0), [0.0, 0.0, 0.0, 1.0, 1.0, thin]);
        }
        // The hinge bit lives in the upper half and flips the open side.
        w.set_named(0, 1, 0, "wooden_door", 8 | 1);
        for y in [0, 1] {
            assert_eq!(
                block_bounds(&w, 0, y, 0),
                [0.0, 0.0, 1.0 - thin, 1.0, 1.0, 1.0]
            );
        }
        // Closed again, facing 2 (iron doors share the class).
        w.set_named(0, 0, 0, "iron_door", 2);
        w.set_named(0, 1, 0, "iron_door", 8);
        assert_eq!(
            block_bounds(&w, 0, 1, 0),
            [1.0 - thin, 0.0, 0.0, 1.0, 1.0, 1.0]
        );
        assert_eq!(selected_box(&w, 0, 1, 0).min_x, 1.0 - thin);
    }

    #[test]
    fn trap_doors() {
        let thin = 0.1875;
        assert_eq!(
            block_bounds(&one("trapdoor", 0), 0, 0, 0),
            [0.0, 0.0, 0.0, 1.0, thin, 1.0]
        );
        assert_eq!(
            block_bounds(&one("trapdoor", 8), 0, 0, 0),
            [0.0, 1.0 - thin, 0.0, 1.0, 1.0, 1.0]
        );
        assert_eq!(
            block_bounds(&one("trapdoor", 4), 0, 0, 0),
            [0.0, 0.0, 1.0 - thin, 1.0, 1.0, 1.0]
        );
        assert_eq!(
            block_bounds(&one("trapdoor", 8 | 4 | 3), 0, 0, 0),
            [0.0, 0.0, 0.0, thin, 1.0, 1.0]
        );
        assert_eq!(
            boxes(&one("trapdoor", 4 | 1), 0, 0, 0),
            vec![aabb([0.0, 0.0, 0.0, 1.0, 1.0, thin])]
        );
    }

    #[test]
    fn snow_layers() {
        for (meta, bounds_top, collision_top) in [
            (0u8, 0.125, 0.0),
            (1, 0.25, 0.125),
            (3, 0.5, 0.375),
            (7, 1.0, 0.875),
            // Bit 3 is ignored.
            (8 | 2, 0.375, 0.25),
        ] {
            let mut w = MapBlocks::new();
            w.set_named(4, 70, -9, "snow_layer", meta);
            assert_eq!(
                block_bounds(&w, 4, 70, -9),
                [0.0, 0.0, 0.0, 1.0, bounds_top, 1.0],
                "meta {meta}"
            );
            assert_eq!(
                collision_box(&w, 4, 70, -9),
                Some(AxisAlignedBB::new(
                    4.0,
                    70.0,
                    -9.0,
                    5.0,
                    70.0 + collision_top,
                    -8.0
                )),
                "meta {meta}"
            );
        }
        // The flat box of a single layer still counts as a collision box.
        assert!(has_collision_box(&one("snow_layer", 0), 0, 0, 0));
    }

    #[test]
    fn carpets_have_a_flat_collision_box() {
        let w = one("carpet", 14);
        assert_eq!(block_bounds(&w, 0, 0, 0), [0.0, 0.0, 0.0, 1.0, 0.0625, 1.0]);
        assert_eq!(
            collision_box(&w, 0, 0, 0),
            Some(aabb([0.0, 0.0, 0.0, 1.0, 0.0, 1.0]))
        );
        assert!(has_collision_box(&w, 0, 0, 0));
    }

    #[test]
    fn cactus_is_inset() {
        let mut w = MapBlocks::new();
        w.set_named(5, 64, -3, "cactus", 0);
        assert_eq!(block_bounds(&w, 5, 64, -3), FULL);
        assert_eq!(
            boxes(&w, 5, 64, -3),
            vec![AxisAlignedBB::new(
                5.0625, 64.0, -2.9375, 5.9375, 64.9375, -2.0625
            )]
        );
        assert_eq!(
            selected_box(&w, 5, 64, -3),
            AxisAlignedBB::new(5.0625, 64.0, -2.9375, 5.9375, 65.0, -2.0625)
        );
        // The inset is added in float precision: far enough out it vanishes
        // and takes the box's width with it.
        w.set_named(20_000_000, 64, 0, "cactus", 0);
        let far = collision_box(&w, 20_000_000, 64, 0).expect("box");
        assert_eq!((far.min_x, far.max_x), (20_000_000.0, 20_000_000.0));
        assert_eq!((far.min_z, far.max_z), (0.0625, 0.9375));
    }

    #[test]
    fn soul_sand_and_farmland() {
        let w = one("soul_sand", 0);
        assert_eq!(block_bounds(&w, 0, 0, 0), FULL);
        assert_eq!(
            boxes(&w, 0, 0, 0),
            vec![aabb([0.0, 0.0, 0.0, 1.0, 0.875, 1.0])]
        );
        assert_eq!(selected_box(&w, 0, 0, 0), aabb(FULL));
        // Farmland is the other way round: lower bounds, full collision.
        let w = one("farmland", 7);
        assert_eq!(block_bounds(&w, 0, 0, 0), [0.0, 0.0, 0.0, 1.0, 0.9375, 1.0]);
        assert_eq!(boxes(&w, 0, 0, 0), vec![aabb(FULL)]);
    }

    #[test]
    fn ladders_hug_the_block_behind_them() {
        for (meta, bounds) in [
            (2u8, [0.0, 0.0, 0.875, 1.0, 1.0, 1.0]),
            (3, [0.0, 0.0, 0.0, 1.0, 1.0, 0.125]),
            (4, [0.875, 0.0, 0.0, 1.0, 1.0, 1.0]),
            (5, [0.0, 0.0, 0.0, 0.125, 1.0, 1.0]),
        ] {
            let w = one("ladder", meta);
            assert_eq!(block_bounds(&w, 0, 0, 0), bounds, "meta {meta}");
            assert_eq!(boxes(&w, 0, 0, 0), vec![aabb(bounds)], "meta {meta}");
            assert_eq!(selected_box(&w, 0, 0, 0), aabb(bounds), "meta {meta}");
        }
    }

    #[test]
    fn torches_can_be_selected_but_not_walked_into() {
        // Standing: 0.5F ± 0.1F and 0.6F, widened from float.
        let w = one("torch", 5);
        assert!(!has_collision_box(&w, 0, 0, 0));
        assert!(boxes(&w, 0, 0, 0).is_empty());
        assert_eq!(
            selected_box(&w, 0, 0, 0),
            aabb([
                0.4000000059604645,
                0.0,
                0.4000000059604645,
                0.6000000238418579,
                0.6000000238418579,
                0.6000000238418579
            ])
        );
        // On the wall to the west (redstone torches share the class).
        let w = one("redstone_torch", 1);
        assert_eq!(
            block_bounds(&w, 0, 0, 0),
            [
                0.0,
                0.20000000298023224,
                0.3499999940395355,
                0.30000001192092896,
                0.800000011920929,
                0.6499999761581421
            ]
        );
        // The ray trace uses those bounds: it passes beside the stick...
        let w = one("torch", 5);
        assert!(trace(&w, [0.1, 2.0, 0.1], [0.1, -1.0, 0.1], false).is_none());
        // ... and stops on top of it.
        let hit = trace(&w, [0.5, 2.5, 0.5], [0.5, -1.0, 0.5], false).expect("torch");
        assert_eq!((hit.side, hit.pos.y), (1, 0.6000000238418579));
        // A trace that only wants blocks with collision boxes ignores it.
        assert!(
            ray_trace_blocks(
                &w,
                Vec3::new(0.5, 2.5, 0.5),
                Vec3::new(0.5, -1.0, 0.5),
                false,
                true,
                false
            )
            .is_none()
        );
    }

    #[test]
    fn plants_keep_their_float_bounds_and_do_not_collide() {
        let cases: [(&str, u8, [f64; 6]); 9] = [
            (
                "tallgrass",
                1,
                [
                    0.09999999403953552,
                    0.0,
                    0.09999999403953552,
                    0.8999999761581421,
                    0.800000011920929,
                    0.8999999761581421,
                ],
            ),
            (
                "deadbush",
                0,
                [
                    0.09999999403953552,
                    0.0,
                    0.09999999403953552,
                    0.8999999761581421,
                    0.800000011920929,
                    0.8999999761581421,
                ],
            ),
            (
                "yellow_flower",
                0,
                [
                    0.30000001192092896,
                    0.0,
                    0.30000001192092896,
                    0.699999988079071,
                    0.6000000238418579,
                    0.699999988079071,
                ],
            ),
            (
                "red_mushroom",
                0,
                [
                    0.30000001192092896,
                    0.0,
                    0.30000001192092896,
                    0.699999988079071,
                    0.4000000059604645,
                    0.699999988079071,
                ],
            ),
            (
                "sapling",
                3,
                [
                    0.09999999403953552,
                    0.0,
                    0.09999999403953552,
                    0.8999999761581421,
                    0.800000011920929,
                    0.8999999761581421,
                ],
            ),
            ("wheat", 7, [0.0, 0.0, 0.0, 1.0, 0.25, 1.0]),
            ("nether_wart", 3, [0.0, 0.0, 0.0, 1.0, 0.25, 1.0]),
            ("melon_stem", 3, [0.375, 0.0, 0.375, 0.625, 0.5, 0.625]),
            ("double_plant", 8, FULL),
        ];
        for (name, meta, bounds) in cases {
            let w = one(name, meta);
            assert_eq!(block_bounds(&w, 0, 0, 0), bounds, "{name}");
            assert!(!has_collision_box(&w, 0, 0, 0), "{name}");
            assert!(boxes(&w, 0, 0, 0).is_empty(), "{name}");
        }
        // Reeds, webs, fire, vines, rails, signs, wire and plates neither.
        for name in [
            "reeds",
            "web",
            "fire",
            "vine",
            "rail",
            "golden_rail",
            "detector_rail",
            "standing_sign",
            "wall_sign",
            "redstone_wire",
            "stone_pressure_plate",
            "heavy_weighted_pressure_plate",
            "lever",
            "stone_button",
            "wooden_button",
            "tripwire",
            "tripwire_hook",
            "portal",
        ] {
            assert!(!has_collision_box(&one(name, 2), 0, 0, 0), "{name}");
        }
        // The lily pad is the one bush that does.
        assert_eq!(
            boxes(&one("waterlily", 0), 0, 0, 0),
            vec![aabb([0.0, 0.0, 0.0, 1.0, 0.015625, 1.0])]
        );
    }

    #[test]
    fn small_blocks() {
        let cases: [(&str, u8, [f64; 6]); 30] = [
            ("anvil", 0, [0.125, 0.0, 0.0, 0.875, 1.0, 1.0]),
            ("anvil", 4 | 1, [0.0, 0.0, 0.125, 1.0, 1.0, 0.875]),
            ("bed", 9, [0.0, 0.0, 0.0, 1.0, 0.5625, 1.0]),
            ("cake", 0, [0.0625, 0.0, 0.0625, 0.9375, 0.5, 0.9375]),
            ("cake", 3, [0.4375, 0.0, 0.0625, 0.9375, 0.5, 0.9375]),
            ("chest", 2, [0.0625, 0.0, 0.0625, 0.9375, 0.875, 0.9375]),
            (
                "ender_chest",
                2,
                [0.0625, 0.0, 0.0625, 0.9375, 0.875, 0.9375],
            ),
            ("daylight_detector", 0, [0.0, 0.0, 0.0, 1.0, 0.375, 1.0]),
            ("dragon_egg", 0, [0.0625, 0.0, 0.0625, 0.9375, 1.0, 0.9375]),
            ("enchanting_table", 0, [0.0, 0.0, 0.0, 1.0, 0.75, 1.0]),
            (
                "flower_pot",
                0,
                [0.3125, 0.0, 0.3125, 0.6875, 0.375, 0.6875],
            ),
            ("unpowered_repeater", 5, [0.0, 0.0, 0.0, 1.0, 0.125, 1.0]),
            ("powered_comparator", 5, [0.0, 0.0, 0.0, 1.0, 0.125, 1.0]),
            ("skull", 1, [0.25, 0.0, 0.25, 0.75, 0.5, 0.75]),
            ("skull", 2, [0.25, 0.25, 0.5, 0.75, 0.75, 1.0]),
            ("skull", 5, [0.0, 0.25, 0.25, 0.5, 0.75, 0.75]),
            ("piston", 1, FULL),
            ("piston", 8 | 1, [0.0, 0.0, 0.0, 1.0, 0.75, 1.0]),
            ("sticky_piston", 8 | 4, [0.25, 0.0, 0.0, 1.0, 1.0, 1.0]),
            ("piston_head", 8 | 3, [0.0, 0.0, 0.75, 1.0, 1.0, 1.0]),
            ("cocoa", 0, [0.375, 0.4375, 0.6875, 0.625, 0.75, 0.9375]),
            ("cocoa", 8 | 1, [0.0625, 0.1875, 0.25, 0.5625, 0.75, 0.75]),
            ("standing_sign", 9, [0.25, 0.0, 0.25, 0.75, 1.0, 0.75]),
            ("wall_sign", 3, [0.0, 0.28125, 0.0, 1.0, 0.78125, 0.125]),
            ("rail", 1, [0.0, 0.0, 0.0, 1.0, 0.125, 1.0]),
            ("rail", 4, [0.0, 0.0, 0.0, 1.0, 0.625, 1.0]),
            // A powered slope: the test is on the whole metadata.
            ("golden_rail", 8 | 4, [0.0, 0.0, 0.0, 1.0, 0.125, 1.0]),
            ("end_portal", 0, [0.0, 0.0, 0.0, 1.0, 0.0625, 1.0]),
            ("redstone_wire", 15, [0.0, 0.0, 0.0, 1.0, 0.0625, 1.0]),
            ("reeds", 0, [0.125, 0.0, 0.125, 0.875, 1.0, 0.875]),
        ];
        for (name, meta, bounds) in cases {
            let w = one(name, meta);
            assert_eq!(block_bounds(&w, 0, 0, 0), bounds, "{name} {meta}");
            assert_eq!(selected_box(&w, 0, 0, 0).max_y, bounds[4], "{name}");
        }
    }

    #[test]
    fn switches_and_plates() {
        let cases: [(&str, u8, [f64; 6]); 12] = [
            (
                "stone_pressure_plate",
                0,
                [0.0625, 0.0, 0.0625, 0.9375, 0.0625, 0.9375],
            ),
            (
                "stone_pressure_plate",
                1,
                [0.0625, 0.0, 0.0625, 0.9375, 0.03125, 0.9375],
            ),
            (
                "light_weighted_pressure_plate",
                9,
                [0.0625, 0.0, 0.0625, 0.9375, 0.03125, 0.9375],
            ),
            (
                "stone_button",
                1,
                [0.0, 0.375, 0.3125, 0.125, 0.625, 0.6875],
            ),
            (
                "wooden_button",
                8 | 4,
                [0.3125, 0.375, 0.9375, 0.6875, 0.625, 1.0],
            ),
            (
                "lever",
                8 | 2,
                [
                    0.625,
                    0.20000000298023224,
                    0.3125,
                    1.0,
                    0.800000011920929,
                    0.6875,
                ],
            ),
            (
                "lever",
                5,
                [0.25, 0.0, 0.25, 0.75, 0.6000000238418579, 0.75],
            ),
            (
                "lever",
                7,
                [0.25, 0.4000000059604645, 0.25, 0.75, 1.0, 0.75],
            ),
            (
                "tripwire_hook",
                4 | 3,
                [
                    0.0,
                    0.20000000298023224,
                    0.3125,
                    0.375,
                    0.800000011920929,
                    0.6875,
                ],
            ),
            ("tripwire", 0, [0.0, 0.0, 0.0, 1.0, 0.09375, 1.0]),
            ("tripwire", 2, [0.0, 0.0, 0.0, 1.0, 0.5, 1.0]),
            ("tripwire", 4 | 2, [0.0, 0.0625, 0.0, 1.0, 0.15625, 1.0]),
        ];
        for (name, meta, bounds) in cases {
            assert_eq!(
                block_bounds(&one(name, meta), 0, 0, 0),
                bounds,
                "{name} {meta}"
            );
        }
    }

    #[test]
    fn cake_boxes() {
        let mut w = MapBlocks::new();
        w.set_named(1, 2, 3, "cake", 2);
        // Two slices eaten: (1 + 2 * 2) / 16 from the west.
        assert_eq!(
            collision_box(&w, 1, 2, 3),
            Some(AxisAlignedBB::new(
                1.3125, 2.0, 3.0625, 1.9375, 2.4375, 3.9375
            ))
        );
        assert_eq!(
            selected_box(&w, 1, 2, 3),
            AxisAlignedBB::new(1.3125, 2.0, 3.0625, 1.9375, 2.5, 3.9375)
        );
    }

    #[test]
    fn chests_join_their_own_kind() {
        let mut w = one("chest", 2);
        w.set_named(1, 0, 0, "chest", 2);
        assert_eq!(
            block_bounds(&w, 0, 0, 0),
            [0.0625, 0.0, 0.0625, 1.0, 0.875, 0.9375]
        );
        assert_eq!(
            block_bounds(&w, 1, 0, 0),
            [0.0, 0.0, 0.0625, 0.9375, 0.875, 0.9375]
        );
        assert_eq!(
            boxes(&w, 1, 0, 0),
            vec![aabb([1.0, 0.0, 0.0625, 1.9375, 0.875, 0.9375])]
        );
        // A trapped chest next to a normal one stays single.
        w.set_named(1, 0, 0, "trapped_chest", 2);
        assert_eq!(
            block_bounds(&w, 0, 0, 0),
            [0.0625, 0.0, 0.0625, 0.9375, 0.875, 0.9375]
        );
    }

    #[test]
    fn vines() {
        assert_eq!(
            block_bounds(&one("vine", 2), 0, 0, 0),
            [0.0, 0.0, 0.0, 0.0625, 1.0, 1.0]
        );
        assert_eq!(
            block_bounds(&one("vine", 8), 0, 0, 0),
            [0.9375, 0.0, 0.0, 1.0, 1.0, 1.0]
        );
        assert_eq!(
            block_bounds(&one("vine", 1), 0, 0, 0),
            [0.0, 0.0, 0.9375, 1.0, 1.0, 1.0]
        );
        assert_eq!(block_bounds(&one("vine", 2 | 8), 0, 0, 0), FULL);
        // Hanging under a solid block, or from nothing at all.
        let mut w = one("vine", 0);
        assert_eq!(block_bounds(&w, 0, 0, 0), [1.0, 1.0, 1.0, 0.0, 0.0, 0.0]);
        w.set_named(0, 1, 0, "stone", 0);
        assert_eq!(block_bounds(&w, 0, 0, 0), [0.0, 0.9375, 0.0, 1.0, 1.0, 1.0]);
    }

    #[test]
    fn portals() {
        // Metadata 1 and 2 are the axis; 0 takes it from the neighbours.
        assert_eq!(
            block_bounds(&one("portal", 1), 0, 0, 0),
            [0.0, 0.0, 0.375, 1.0, 1.0, 0.625]
        );
        assert_eq!(
            block_bounds(&one("portal", 2), 0, 0, 0),
            [0.375, 0.0, 0.0, 0.625, 1.0, 1.0]
        );
        let mut w = one("portal", 0);
        assert_eq!(
            block_bounds(&w, 0, 0, 0),
            [0.375, 0.0, 0.0, 0.625, 1.0, 1.0]
        );
        w.set_named(1, 0, 0, "portal", 0);
        assert_eq!(
            block_bounds(&w, 0, 0, 0),
            [0.0, 0.0, 0.375, 1.0, 1.0, 0.625]
        );
    }

    #[test]
    fn blocks_made_of_several_boxes() {
        assert_eq!(
            boxes(&one("cauldron", 2), 0, 0, 0),
            vec![
                aabb([0.0, 0.0, 0.0, 1.0, 0.3125, 1.0]),
                aabb([0.0, 0.0, 0.0, 0.125, 1.0, 1.0]),
                aabb([0.0, 0.0, 0.0, 1.0, 1.0, 0.125]),
                aabb([0.875, 0.0, 0.0, 1.0, 1.0, 1.0]),
                aabb([0.0, 0.0, 0.875, 1.0, 1.0, 1.0]),
            ]
        );
        assert_eq!(block_bounds(&one("cauldron", 2), 0, 0, 0), FULL);
        let hopper = boxes(&one("hopper", 0), 0, 0, 0);
        assert_eq!(hopper.len(), 5);
        assert_eq!(hopper[0], aabb([0.0, 0.0, 0.0, 1.0, 0.625, 1.0]));
        assert_eq!(
            boxes(&one("brewing_stand", 0), 0, 0, 0),
            vec![
                aabb([0.4375, 0.0, 0.4375, 0.5625, 0.875, 0.5625]),
                aabb([0.0, 0.0, 0.0, 1.0, 0.125, 1.0]),
            ]
        );
        // The outline of a brewing stand is its base plate.
        assert_eq!(
            selected_box(&one("brewing_stand", 0), 0, 0, 0),
            aabb([0.0, 0.0, 0.0, 1.0, 0.125, 1.0])
        );
        assert_eq!(
            boxes(&one("end_portal_frame", 1), 0, 0, 0),
            vec![aabb([0.0, 0.0, 0.0, 1.0, 0.8125, 1.0])]
        );
        assert_eq!(
            boxes(&one("end_portal_frame", 4 | 1), 0, 0, 0),
            vec![
                aabb([0.0, 0.0, 0.0, 1.0, 0.8125, 1.0]),
                aabb([0.3125, 0.8125, 0.3125, 0.6875, 1.0, 0.6875]),
            ]
        );
        // A piston head facing up: the plate on top, the arm below it.
        assert_eq!(
            boxes(&one("piston_head", 1), 0, 0, 0),
            vec![
                aabb([0.0, 0.75, 0.0, 1.0, 1.0, 1.0]),
                aabb([0.375, 0.0, 0.375, 0.625, 0.75, 0.625]),
            ]
        );
        // An extended base stops short of its head.
        assert_eq!(
            boxes(&one("sticky_piston", 8 | 5), 0, 0, 0),
            vec![aabb([0.0, 0.0, 0.0, 0.75, 1.0, 1.0])]
        );
    }

    #[test]
    fn collision_boxes_are_filtered_by_the_query_box() {
        // Standing in the bowl of a cauldron only the floor is below.
        let w = one("cauldron", 0);
        let mut out = CollidingBoxes::new();
        let feet = AxisAlignedBB::new(0.3, 0.3125, 0.3, 0.7, 0.4, 0.7);
        add_collision_boxes(&w, 0, 0, 0, &feet.expand(0.0, 0.1, 0.0), &mut out);
        assert_eq!(out.to_vec(), vec![aabb([0.0, 0.0, 0.0, 1.0, 0.3125, 1.0])]);
        // A fence is found from one block above its own.
        let w = one("fence", 0);
        let mut out = CollidingBoxes::new();
        colliding_boxes(
            &w,
            &AxisAlignedBB::new(0.2, 1.4, 0.2, 0.8, 3.2, 0.8),
            &mut out,
        );
        assert_eq!(
            out.to_vec(),
            vec![aabb([0.375, 0.0, 0.375, 0.625, 1.5, 0.625])]
        );
    }

    #[test]
    fn the_end_portal_has_a_box_but_adds_none() {
        let w = one("end_portal", 0);
        assert!(has_collision_box(&w, 0, 0, 0));
        assert!(boxes(&w, 0, 0, 0).is_empty());
        assert!(can_collide_check(id("end_portal"), 0, false));
    }

    #[test]
    fn everything_beyond_the_world_edge_is_solid() {
        let w = MapBlocks::new();
        let mut out = CollidingBoxes::new();
        colliding_boxes(
            &w,
            &AxisAlignedBB::new(30_000_000.2, 64.0, 0.2, 30_000_000.8, 65.8, 0.8),
            &mut out,
        );
        assert_eq!(
            out.to_vec(),
            vec![
                AxisAlignedBB::new(30_000_000.0, 64.0, 0.0, 30_000_001.0, 65.0, 1.0),
                AxisAlignedBB::new(30_000_000.0, 65.0, 0.0, 30_000_001.0, 66.0, 1.0),
            ]
        );
        let mut out = CollidingBoxes::new();
        colliding_boxes(
            &w,
            &AxisAlignedBB::new(29_999_999.2, 64.0, 0.2, 29_999_999.8, 65.8, 0.8),
            &mut out,
        );
        assert!(out.is_empty());
    }

    #[test]
    fn collision_event() {
        // A listener that cancels keeps every block box out.
        let w = one("stone", 0);
        let bb = AxisAlignedBB::new(0.2, 0.9, 0.2, 0.8, 2.7, 0.8);
        let mut out = CollidingBoxes::new();
        let mut calls = Vec::new();
        colliding_boxes_with_event(&w, &bb, &mut out, &mut |_: &mut CollidingBoxes, x, y, z| {
            calls.push((x, y, z));
            true
        });
        assert!(out.is_empty());
        // One event per position, air included, from one block below.
        assert_eq!(calls, vec![(0, -1, 0), (0, 0, 0), (0, 1, 0), (0, 2, 0)]);

        // A listener may add boxes of its own, ahead of the block's.
        let extra = AxisAlignedBB::new(0.0, 5.0, 0.0, 1.0, 6.0, 1.0);
        let mut out = CollidingBoxes::new();
        add_collision_boxes_with_event(
            &w,
            0,
            0,
            0,
            &bb,
            &mut out,
            &mut |boxes: &mut CollidingBoxes, _, _, _| {
                boxes.push(extra);
                false
            },
        );
        assert_eq!(out.to_vec(), vec![extra, aabb(FULL)]);

        // One event per box offered: two for a cornering fence, none for
        // the end portal's empty override.
        let count = |w: &MapBlocks| {
            let mut n = 0;
            let mut out = CollidingBoxes::new();
            add_collision_boxes_with_event(
                w,
                0,
                0,
                0,
                &bb,
                &mut out,
                &mut |_: &mut CollidingBoxes, _, _, _| {
                    n += 1;
                    false
                },
            );
            n
        };
        let mut fence = one("fence", 0);
        assert_eq!(count(&fence), 1);
        fence.set_named(0, 0, 1, "fence", 0);
        fence.set_named(1, 0, 0, "fence", 0);
        assert_eq!(count(&fence), 2);
        assert_eq!(count(&one("end_portal", 0)), 0);
        assert_eq!(count(&MapBlocks::new()), 1);
        assert_eq!(count(&one("tallgrass", 1)), 1);
    }

    #[test]
    fn what_a_ray_can_hit() {
        for liquid in ["flowing_water", "water", "flowing_lava", "lava"] {
            let id = id(liquid);
            assert!(!can_collide_check(id, 0, false), "{liquid}");
            assert!(can_collide_check(id, 0, true), "{liquid}");
            assert!(!can_collide_check(id, 1, true), "{liquid}");
            assert!(!can_collide_check(id, 8, true), "{liquid}");
        }
        assert!(!can_collide_check(0, 0, true), "air");
        assert!(!can_collide_check(200, 0, true), "unregistered ids are air");
        assert!(!can_collide_check(id("fire"), 0, false));
        for name in ["stone", "oak_stairs", "torch", "tallgrass", "portal", "web"] {
            assert!(can_collide_check(id(name), 0, false), "{name}");
        }
    }

    #[test]
    fn liquids_are_only_hit_as_sources_and_on_request() {
        let mut w = MapBlocks::new();
        w.set_named(0, 0, 3, "water", 0);
        w.set_named(0, 0, 6, "stone", 0);
        let (from, to) = ([0.5, 0.5, 0.5], [0.5, 0.5, 9.5]);
        // An ordinary trace passes through.
        let hit = trace(&w, from, to, false).expect("stone");
        assert_eq!((hit.z, hit.side), (6, 2));
        // A bucket's trace stops on the source block.
        let hit = trace(&w, from, to, true).expect("water");
        assert_eq!((hit.z, hit.side, hit.pos.z), (3, 2, 3.0));
        // Flowing water is passed even then.
        w.set_named(0, 0, 3, "flowing_water", 2);
        let hit = trace(&w, from, to, true).expect("stone");
        assert_eq!(hit.z, 6);
        assert!(!has_collision_box(&w, 0, 0, 3));
    }

    #[test]
    fn the_last_uncollidable_block_is_a_miss() {
        let mut w = MapBlocks::new();
        w.set_named(0, 0, 3, "water", 0);
        let start = Vec3::new(0.5, 0.5, 0.5);
        let end = Vec3::new(0.5, 0.5, 4.5);
        assert!(ray_trace_blocks(&w, start, end, false, false, false).is_none());
        // The trace ends in the air block behind the water, the last block
        // it could not collide with.
        let (kind, hit) = ray_trace_blocks_typed(&w, start, end, false, false, true).expect("miss");
        assert_eq!(kind, HitType::Miss);
        assert_eq!((hit.x, hit.y, hit.z, hit.side), (0, 0, 4, 2));
        assert_eq!(hit.pos, Vec3::new(0.5, 0.5, 4.0));
        assert_eq!(
            ray_trace_blocks(&w, start, end, false, false, true),
            Some(hit)
        );
        // Ending inside the water makes the water that block.
        let end = Vec3::new(0.5, 0.5, 3.5);
        let (kind, hit) = ray_trace_blocks_typed(&w, start, end, false, false, true).expect("miss");
        assert_eq!((kind, hit.z), (HitType::Miss, 3));
        // A real hit is typed as one.
        w.set_named(0, 0, 3, "stone", 0);
        let (kind, hit) = ray_trace_blocks_typed(&w, start, end, false, false, true).expect("hit");
        assert_eq!((kind, hit.z, hit.side), (HitType::Block, 3, 2));
    }

    #[test]
    fn ray_hits_the_top_of_a_slab() {
        let w = one("stone_slab", 0);
        let hit = trace(&w, [0.5, 2.5, 0.5], [0.5, -1.0, 0.5], false).expect("slab");
        assert_eq!((hit.x, hit.y, hit.z, hit.side), (0, 0, 0, 1));
        assert_eq!(hit.pos, Vec3::new(0.5, 0.5, 0.5));
        // An upper slab is hit at the top of the block.
        let w = one("stone_slab", 8);
        let hit = trace(&w, [0.5, 2.5, 0.5], [0.5, -1.0, 0.5], false).expect("slab");
        assert_eq!((hit.side, hit.pos.y), (1, 1.0));
        // A level ray over a lower slab goes on to the block behind it.
        let mut w = one("stone_slab", 0);
        w.set_named(0, 0, 2, "stone", 0);
        let hit = trace(&w, [0.5, 0.75, -1.5], [0.5, 0.75, 4.5], false).expect("stone");
        assert_eq!((hit.z, hit.side), (2, 2));
        // And one that dips into it is stopped by its side.
        let hit = trace(&w, [0.5, 0.25, -1.5], [0.5, 0.25, 4.5], false).expect("slab");
        assert_eq!((hit.z, hit.side, hit.pos.z), (0, 2, 0.0));
    }

    #[test]
    fn liquid_levels() {
        assert_eq!(liquid_height_percent(0), 1.0 / 9.0);
        assert_eq!(liquid_height_percent(7), 8.0 / 9.0);
        assert_eq!(liquid_height_percent(8), 1.0 / 9.0);
        assert_eq!(liquid_height_percent(15), 1.0 / 9.0);
    }

    /// A channel of stone along X at y = 0, one block wide.
    fn channel() -> MapBlocks {
        let mut w = MapBlocks::new();
        for x in -2..=4 {
            w.set_named(x, -1, 0, "stone", 0);
            w.set_named(x, 0, -1, "stone", 0);
            w.set_named(x, 0, 1, "stone", 0);
        }
        w
    }

    #[test]
    fn liquid_flows_down_a_slope() {
        let mut w = channel();
        w.set_named(0, 0, 0, "water", 0);
        w.set_named(1, 0, 0, "flowing_water", 1);
        w.set_named(2, 0, 0, "flowing_water", 2);
        w.set_named(3, 0, 0, "stone", 0);
        w.set_named(-1, 0, 0, "stone", 0);
        // Between a higher and a lower neighbour: straight downstream.
        assert_eq!(liquid_flow_vector(&w, 1, 0, 0), Vec3::new(1.0, 0.0, 0.0));
        // The source only has the lower neighbour.
        assert_eq!(liquid_flow_vector(&w, 0, 0, 0), Vec3::new(1.0, 0.0, 0.0));
        // Still water does not push, and neither does anything else.
        let mut still = channel();
        still.set_named(0, 0, 0, "water", 0);
        still.set_named(1, 0, 0, "water", 0);
        assert_eq!(
            liquid_flow_vector(&still, 0, 0, 0),
            Vec3::new(0.0, 0.0, 0.0)
        );
        assert_eq!(
            liquid_flow_vector(&still, 0, -1, 0),
            Vec3::new(0.0, 0.0, 0.0)
        );
        // Lava is not water: it does not count as a neighbour.
        w.set_named(2, 0, 0, "flowing_lava", 6);
        assert_eq!(liquid_flow_vector(&w, 1, 0, 0), Vec3::new(1.0, 0.0, 0.0));
        w.set_named(0, 0, 0, "lava", 0);
        assert_eq!(liquid_flow_vector(&w, 1, 0, 0), Vec3::new(0.0, 0.0, 0.0));
    }

    #[test]
    fn liquid_flows_over_an_edge() {
        // Water at level 1 beside a drop with water at the bottom: the drop
        // counts as eight levels lower.
        let mut w = MapBlocks::new();
        for (x, z) in [(-1, 0), (0, -1), (0, 1)] {
            w.set_named(x, 0, z, "stone", 0);
        }
        w.set_named(0, 0, 0, "flowing_water", 1);
        w.set_named(1, -1, 0, "flowing_water", 8);
        assert_eq!(liquid_flow_vector(&w, 0, 0, 0), Vec3::new(1.0, 0.0, 0.0));
    }

    #[test]
    fn liquid_flow_is_normalized_with_a_float_square_root() {
        let mut w = MapBlocks::new();
        w.set_named(0, 0, 0, "flowing_water", 1);
        w.set_named(-1, 0, 0, "water", 0);
        w.set_named(0, 0, -1, "water", 0);
        w.set_named(1, 0, 0, "flowing_water", 2);
        w.set_named(0, 0, 1, "flowing_water", 2);
        // (2, 0, 2) over `(float)Math.sqrt(8)`.
        let flow = liquid_flow_vector(&w, 0, 0, 0);
        assert_eq!(flow, Vec3::new(0.7071067932881648, 0.0, 0.7071067932881648));
        assert_ne!(flow.x, std::f64::consts::FRAC_1_SQRT_2);
    }

    #[test]
    fn falling_liquid_beside_a_wall_pulls_down() {
        let mut w = MapBlocks::new();
        w.set_named(0, 0, 0, "flowing_water", 8);
        assert_eq!(liquid_flow_vector(&w, 0, 0, 0), Vec3::new(0.0, 0.0, 0.0));
        w.set_named(0, 0, -1, "stone", 0);
        assert_eq!(liquid_flow_vector(&w, 0, 0, 0), Vec3::new(0.0, -1.0, 0.0));
        // Ice is not a wall, nor is a wall of the liquid itself; a wall one
        // block up is.
        w.set_named(0, 0, -1, "ice", 0);
        assert_eq!(liquid_flow_vector(&w, 0, 0, 0), Vec3::new(0.0, 0.0, 0.0));
        w.set_named(0, 0, -1, "water", 0);
        w.set_named(1, 1, 0, "glass", 0);
        assert_eq!(liquid_flow_vector(&w, 0, 0, 0).y, -1.0);
    }

    #[test]
    fn moving_pistons() {
        let mut w = MapBlocks::new();
        w.set_named(2, 3, 4, "piston_extension", 5);
        // Without the tile entity there is nothing to collide with.
        assert!(!has_collision_box(&w, 2, 3, 4));
        assert!(boxes(&w, 2, 3, 4).is_empty());
        let stone = id("stone");
        // Half-way through a push towards +X the box ends half a block
        // short; towards −X it starts half a block late.
        assert_eq!(
            moving_piston_box(&w, 2, 3, 4, stone, 0.5, 5),
            Some(AxisAlignedBB::new(2.0, 3.0, 4.0, 2.5, 4.0, 5.0))
        );
        assert_eq!(
            moving_piston_box(&w, 2, 3, 4, stone, 0.5, 4),
            Some(AxisAlignedBB::new(2.5, 3.0, 4.0, 3.0, 4.0, 5.0))
        );
        assert_eq!(
            moving_piston_box(&w, 2, 3, 4, stone, 0.25, 0),
            Some(AxisAlignedBB::new(2.0, 3.25, 4.0, 3.0, 4.0, 5.0))
        );
        // The bounds are shifted as a whole.
        assert_eq!(
            moving_piston_bounds(&w, 2, 3, 4, stone, 0.5, 5),
            Some([-0.5, 0.0, 0.0, 0.5, 1.0, 1.0])
        );
        assert_eq!(
            moving_piston_bounds(&w, 2, 3, 4, id("stone_slab"), 0.25, 1),
            Some([0.0, -0.25, 0.0, 1.0, 0.25, 1.0])
        );
        // Blocks without a box carry none; air and a nested moving piston
        // are ignored.
        assert_eq!(moving_piston_box(&w, 2, 3, 4, id("torch"), 0.5, 5), None);
        assert_eq!(moving_piston_box(&w, 2, 3, 4, 0, 0.5, 5), None);
        assert_eq!(
            moving_piston_bounds(&w, 2, 3, 4, PISTON_EXTENSION, 0.5, 5),
            None
        );
    }

    // --- Agreement with the Java classes ------------------------------------
    //
    // The digests below were computed by the reference build itself: a Java
    // harness registers the blocks, generates the cases below with
    // `java.util.Random`, and runs them through the block classes'
    // `addCollisionBoxesToList`, `collisionRayTrace`,
    // `setBlockBoundsBasedOnState`, `getSelectedBoundingBoxFromPool`,
    // `getCollisionBoundingBoxFromPool` and `canCollideCheck`, through
    // `World.func_147447_a` and `World.func_147461_a` on a map-backed
    // `World`, through `BlockLiquid.func_149800_f`, and through
    // `BlockPistonMoving` with a `TileEntityPiston`. It folds every result
    // (doubles as raw bits) into the hash that `Digest` implements here.
    //
    // Vanilla's shared bounds are put into the state this module assumes
    // before each case: every block starts from its constructor's bounds and
    // a collision query has seen it, and `BlockStairs.field_150152_N` is
    // cleared before the bounds are read. Regions leave out the metadata
    // values and (for collisions) the classes whose result depends on what
    // the shared bounds held before.

    /// FNV-1a over 64-bit words.
    struct Digest(u64);

    impl Digest {
        const NULL: u64 = 0x6e75_6c6c;

        fn new() -> Self {
            Digest(0xcbf2_9ce4_8422_2325)
        }
        fn word(&mut self, v: u64) {
            self.0 = (self.0 ^ v).wrapping_mul(0x0000_0100_0000_01b3);
        }
        fn int(&mut self, v: i32) {
            self.word(v as i64 as u64);
        }
        fn double(&mut self, v: f64) {
            self.word(v.to_bits());
        }
        fn bounds(&mut self, b: &Bounds) {
            for v in b {
                self.double(*v);
            }
        }
        fn aabb(&mut self, bb: Option<&AxisAlignedBB>) {
            match bb {
                None => self.word(Self::NULL),
                Some(bb) => {
                    self.bounds(&[bb.min_x, bb.min_y, bb.min_z, bb.max_x, bb.max_y, bb.max_z])
                }
            }
        }
        fn boxes(&mut self, list: &CollidingBoxes) {
            self.int(list.len() as i32);
            for bb in list {
                self.aabb(Some(bb));
            }
        }
    }

    const BASES: [(i32, i32, i32); 4] = [
        (10, 64, -7),
        (-3, 5, 100),
        (0, 0, 0),
        (20_000_000, 70, -29_999_990),
    ];

    /// The 26 neighbours of a block, in the order the cases fill them.
    fn around() -> impl Iterator<Item = (i32, i32, i32)> {
        (-1..=1)
            .flat_map(|dx| (-1..=1).flat_map(move |dy| (-1..=1).map(move |dz| (dx, dy, dz))))
            .filter(|d| *d != (0, 0, 0))
    }

    fn random_block(rng: &mut JavaRandom) -> u16 {
        BLOCKS[rng.next_int_bounded(BLOCKS.len() as i32) as usize].id
    }

    fn random_neighbours(
        rng: &mut JavaRandom,
        w: &mut MapBlocks,
        (x, y, z): (i32, i32, i32),
        center: u16,
    ) {
        for (dx, dy, dz) in around() {
            let r = rng.next_int_bounded(100);
            if r < 40 {
                continue;
            }
            let id = if r < 65 { center } else { random_block(rng) };
            let meta = rng.next_int_bounded(16);
            w.set(x + dx, y + dy, z + dz, id, meta as u8);
        }
    }

    /// A 4×3×4 region, 40% full, without the metadata values whose shape
    /// vanilla leaves to its shared bounds (and, for collision queries,
    /// without anvils and chests, whose box it leaves to them entirely).
    fn random_region(rng: &mut JavaRandom, collision: bool) -> (MapBlocks, (i32, i32, i32)) {
        let o = BASES[rng.next_int_bounded(4) as usize];
        let mut w = MapBlocks::new();
        for x in 0..4 {
            for y in 0..3 {
                for z in 0..4 {
                    if rng.next_int_bounded(100) >= 40 {
                        continue;
                    }
                    let mut id = random_block(rng);
                    let meta = match id {
                        65 => 2 + rng.next_int_bounded(4),
                        77 | 143 => (1 + rng.next_int_bounded(4)) | (rng.next_int_bounded(2) * 8),
                        29 | 33 => rng.next_int_bounded(6) | (rng.next_int_bounded(2) * 8),
                        _ => rng.next_int_bounded(16),
                    };
                    if collision && matches!(id, 54 | 145 | 146) {
                        id = 1;
                    }
                    w.set(o.0 + x, o.1 + y, o.2 + z, id, meta as u8);
                }
            }
        }
        (w, o)
    }

    fn digest_blocks(rng: &mut JavaRandom) -> u64 {
        let mut d = Digest::new();
        for def in BLOCKS {
            for meta in 0..16u8 {
                for k in 0..3 {
                    let (x, y, z) = BASES[rng.next_int_bounded(4) as usize];
                    let mut w = MapBlocks::new();
                    w.set(x, y, z, def.id, meta);
                    if k != 0 {
                        random_neighbours(rng, &mut w, (x, y, z), def.id);
                    }
                    let mask = AxisAlignedBB::new(
                        (x - 1) as f64,
                        (y - 1) as f64,
                        (z - 1) as f64,
                        (x + 2) as f64,
                        (y + 3) as f64,
                        (z + 2) as f64,
                    );
                    let mut list = CollidingBoxes::new();
                    add_collision_boxes(&w, x, y, z, &mask, &mut list);
                    d.boxes(&list);
                    for r in 0..4 {
                        let sx = x as f64 + rng.next_double() * 4.0 - 1.5;
                        let sy = y as f64 + rng.next_double() * 4.0 - 1.5;
                        let sz = z as f64 + rng.next_double() * 4.0 - 1.5;
                        let (ex, ey, ez);
                        if r % 2 == 0 {
                            ex = x as f64 + rng.next_double();
                            ey = y as f64 + rng.next_double();
                            ez = z as f64 + rng.next_double();
                        } else {
                            ex = x as f64 + rng.next_double() * 4.0 - 1.5;
                            ey = y as f64 + rng.next_double() * 4.0 - 1.5;
                            ez = z as f64 + rng.next_double() * 4.0 - 1.5;
                        }
                        let start = Vec3::new(sx, sy, sz);
                        let end = Vec3::new(ex, ey, ez);
                        match collision_ray_trace(&w, x, y, z, start, end) {
                            None => d.word(Digest::NULL),
                            Some(hit) => {
                                d.int(hit.side as i32);
                                d.double(hit.pos.x);
                                d.double(hit.pos.y);
                                d.double(hit.pos.z);
                            }
                        }
                    }
                    d.bounds(&bounds_after_ray_trace(&w, x, y, z));
                    d.bounds(&block_bounds(&w, x, y, z));
                    d.aabb(Some(&selected_box(&w, x, y, z)));
                    d.aabb(collision_box(&w, x, y, z).as_ref());
                    d.int(can_collide_check(def.id, meta, false) as i32);
                    d.int(can_collide_check(def.id, meta, true) as i32);
                }
            }
        }
        d.0
    }

    fn digest_ray_traces(rng: &mut JavaRandom) -> u64 {
        let mut d = Digest::new();
        for _ in 0..400 {
            let (w, o) = random_region(rng, false);
            for _ in 0..6 {
                let mut v = [0.0f64; 6];
                for k in 0..2 {
                    v[k * 3] = o.0 as f64 + rng.next_double() * 7.0 - 1.5;
                    v[k * 3 + 1] = o.1 as f64 + rng.next_double() * 6.0 - 1.5;
                    v[k * 3 + 2] = o.2 as f64 + rng.next_double() * 7.0 - 1.5;
                }
                let start = Vec3::new(v[0], v[1], v[2]);
                let end = Vec3::new(v[3], v[4], v[5]);
                for f in 0..8 {
                    let flags = (f & 1 != 0, f & 2 != 0, f & 4 != 0);
                    match ray_trace_blocks_typed(&w, start, end, flags.0, flags.1, flags.2) {
                        None => d.word(Digest::NULL),
                        Some((kind, hit)) => {
                            d.int((kind == HitType::Block) as i32);
                            d.int(hit.x);
                            d.int(hit.y);
                            d.int(hit.z);
                            d.int(hit.side as i32);
                            d.double(hit.pos.x);
                            d.double(hit.pos.y);
                            d.double(hit.pos.z);
                        }
                    }
                }
            }
        }
        d.0
    }

    fn digest_collisions(rng: &mut JavaRandom) -> u64 {
        const WIDTHS: [f64; 3] = [0.6, 0.3, 1.4];
        const HEIGHTS: [f64; 3] = [1.8, 0.5, 2.9];
        let mut d = Digest::new();
        for _ in 0..400 {
            let (w, o) = random_region(rng, true);
            for _ in 0..5 {
                let cx = o.0 as f64 + rng.next_double() * 6.0 - 1.0;
                let cy = o.1 as f64 + rng.next_double() * 5.0 - 1.0;
                let cz = o.2 as f64 + rng.next_double() * 6.0 - 1.0;
                let width = WIDTHS[rng.next_int_bounded(3) as usize];
                let height = HEIGHTS[rng.next_int_bounded(3) as usize];
                let bb = AxisAlignedBB::new(
                    cx - width / 2.0,
                    cy,
                    cz - width / 2.0,
                    cx + width / 2.0,
                    cy + height,
                    cz + width / 2.0,
                );
                let mut list = CollidingBoxes::new();
                colliding_boxes(&w, &bb, &mut list);
                d.boxes(&list);
                // With a `CollisionEvent` listener that adds a marker box
                // where `x ^ z` is even and cancels where `x + y` is.
                let mut events = 0;
                let mut list = CollidingBoxes::new();
                colliding_boxes_with_event(
                    &w,
                    &bb,
                    &mut list,
                    &mut |boxes: &mut CollidingBoxes, x: i32, y: i32, z: i32| {
                        events += 1;
                        if (x ^ z) & 1 == 0 {
                            boxes.push(AxisAlignedBB::new(
                                x as f64,
                                y as f64,
                                z as f64,
                                (x + 1) as f64,
                                (y + 1) as f64,
                                (z + 1) as f64,
                            ));
                        }
                        (x + y) & 1 == 0
                    },
                );
                d.int(events);
                d.boxes(&list);
            }
        }
        d.0
    }

    fn digest_liquids(rng: &mut JavaRandom) -> u64 {
        // Stone, ice, glass, a slab, leaves, a fence, packed ice.
        const OTHERS: [u16; 7] = [1, 79, 20, 44, 18, 85, 174];
        let mut d = Digest::new();
        for liquid in 8..=11u16 {
            for meta in 0..16u8 {
                for k in 0..12 {
                    let (x, y, z) = BASES[rng.next_int_bounded(3) as usize];
                    let mut w = MapBlocks::new();
                    w.set(x, y, z, liquid, meta);
                    let (same, other) = if liquid <= 9 { (8, 10) } else { (10, 8) };
                    if k != 0 {
                        for (dx, dy, dz) in around() {
                            let r = rng.next_int_bounded(100);
                            if r < 30 {
                                continue;
                            }
                            let id = if r < 62 {
                                same + rng.next_int_bounded(2) as u16
                            } else if r < 68 {
                                other + rng.next_int_bounded(2) as u16
                            } else {
                                OTHERS[rng.next_int_bounded(OTHERS.len() as i32) as usize]
                            };
                            let neighbour_meta = rng.next_int_bounded(16);
                            w.set(x + dx, y + dy, z + dz, id, neighbour_meta as u8);
                        }
                    }
                    let flow = liquid_flow_vector(&w, x, y, z);
                    d.double(flow.x);
                    d.double(flow.y);
                    d.double(flow.z);
                }
            }
        }
        d.0
    }

    fn digest_moving_pistons(rng: &mut JavaRandom) -> u64 {
        const PROGRESS: [f32; 5] = [0.0, 0.5, 1.0, 0.25, 0.7];
        let mut d = Digest::new();
        for def in BLOCKS {
            for _ in 0..4 {
                let (x, y, z) = BASES[rng.next_int_bounded(3) as usize];
                let position_meta = rng.next_int_bounded(16);
                let progress = PROGRESS[rng.next_int_bounded(5) as usize];
                let last_progress = PROGRESS[rng.next_int_bounded(5) as usize];
                let extending = rng.next_boolean();
                let side = rng.next_int_bounded(6) as u8;
                let mut w = MapBlocks::new();
                w.set(x, y, z, PISTON_EXTENSION, position_meta as u8);
                let center = if def.id == 0 { 1 } else { def.id };
                random_neighbours(rng, &mut w, (x, y, z), center);
                // TileEntityPiston.func_145860_a(0.0F), and what
                // BlockPistonMoving makes of it for an extending piston.
                let mut p = last_progress + (progress - last_progress) * 0.0;
                if extending {
                    p = 1.0 - p;
                }
                d.bounds(&moving_piston_bounds(&w, x, y, z, def.id, p, side).unwrap_or(FULL));
                d.aabb(moving_piston_box(&w, x, y, z, def.id, p, side).as_ref());
            }
        }
        d.0
    }

    #[test]
    fn agrees_with_the_java_classes() {
        let mut rng = JavaRandom::new(0x53_4841_5045);
        // Differs from vanilla 1.7.10 (0x595c_caa7_615b_57b8) by the 600 Client
        // floor (5) and ceiling (0) button bounds.
        assert_eq!(digest_blocks(&mut rng), 0x2a1b_c952_6ab7_c994, "blocks");
        assert_eq!(
            digest_ray_traces(&mut rng),
            0xdeac_145d_0d13_a5c3,
            "World.func_147447_a"
        );
        assert_eq!(
            digest_collisions(&mut rng),
            0xab50_d058_9071_e65b,
            "World.func_147461_a"
        );
        assert_eq!(
            digest_liquids(&mut rng),
            0xec69_7594_d8f3_8cd0,
            "BlockLiquid.func_149800_f"
        );
        assert_eq!(
            digest_moving_pistons(&mut rng),
            // Vanilla: 0xcf43_b5a0_f591_1413; moving floor/ceiling buttons differ.
            0xb2e3_0d9b_8591_1413,
            "BlockPistonMoving"
        );
    }
}
