//! `net.minecraft.item.crafting`: `CraftingManager` with every recipe it
//! registers (`RecipesTools`, `RecipesWeapons`, `RecipesIngots`,
//! `RecipesFood`, `RecipesCrafting`, `RecipesArmor`, `RecipesDyes`, the
//! special recipes and its own list), `ShapedRecipes`, `ShapelessRecipes`
//! and `InventoryCrafting`'s lookups.
//!
//! The list is built and sorted the way the `CraftingManager` constructor
//! does it, and `find_matching_recipe` walks it in that order, so the first
//! match wins exactly as in vanilla.

use crate::{InventoryPlayer, ItemDef, ItemStack, item_by_name};
use mc_nbt::{NbtCompound, NbtList, NbtTag};
use std::cmp::Ordering;
use std::sync::OnceLock;

/// The damage a recipe ingredient uses for "any variant" (`32767`).
pub const WILDCARD: i32 = 32767;

/// `ItemDye.field_150922_c`: the firework colour of each dye.
pub const DYE_COLORS: [i32; 16] = [
    1973019, 11743532, 3887386, 5320730, 2437522, 8073150, 2651799, 11250603, 4408131, 14188952,
    4312372, 14602026, 6719955, 12801229, 15435844, 15790320,
];

/// `EntitySheep.fleeceColorTable`, by wool colour.
pub const FLEECE_COLORS: [[f32; 3]; 16] = [
    [1.0, 1.0, 1.0],
    [0.85, 0.5, 0.2],
    [0.7, 0.3, 0.85],
    [0.4, 0.6, 0.85],
    [0.9, 0.9, 0.2],
    [0.5, 0.8, 0.1],
    [0.95, 0.5, 0.65],
    [0.3, 0.3, 0.3],
    [0.6, 0.6, 0.6],
    [0.3, 0.5, 0.6],
    [0.5, 0.25, 0.7],
    [0.2, 0.3, 0.7],
    [0.4, 0.3, 0.2],
    [0.4, 0.5, 0.2],
    [0.6, 0.2, 0.2],
    [0.1, 0.1, 0.1],
];

/// `ItemArmor.getColor` of leather armour without a `display.color`.
pub const LEATHER_COLOR: i32 = 10511680;

/// `InventoryCrafting`: the stacks of a crafting grid `width` slots wide,
/// row by row.
#[derive(Debug, Clone, Copy)]
pub struct CraftingGrid<'a> {
    width: usize,
    slots: &'a [Option<ItemStack>],
}

impl<'a> CraftingGrid<'a> {
    pub fn new(width: usize, slots: &'a [Option<ItemStack>]) -> Self {
        CraftingGrid { width, slots }
    }

    /// `getSizeInventory`
    pub fn size(&self) -> usize {
        self.slots.len()
    }

    /// `getStackInSlot`: nothing past the end.
    pub fn stack_in_slot(&self, i: usize) -> Option<&'a ItemStack> {
        self.slots.get(i)?.as_ref()
    }

    /// `getStackInRowAndColumn(x, y)`: nothing outside the grid.
    pub fn stack_at(&self, x: usize, y: usize) -> Option<&'a ItemStack> {
        if x < self.width {
            self.stack_in_slot(x + y * self.width)
        } else {
            None
        }
    }

    /// The stacks in slot order (the `getStackInSlot` loops of the special
    /// recipes).
    fn stacks(&self) -> impl Iterator<Item = &'a ItemStack> + 'a + use<'a> {
        self.slots.iter().flatten()
    }
}

/// What recipes read from the world: `RecipesMapExtending` needs the
/// `MapData` of the filled map in the grid.
pub trait RecipeWorld {
    /// `ItemMap.getMapData(stack, world).scale` for the map with this id,
    /// `None` when the world has no `map_<id>`.
    fn map_scale(&self, map_id: i32) -> Option<i32>;
}

/// A world without map data (maps are not ported yet): extending a map
/// never matches, as on a client that never received the map.
pub struct NoMaps;

impl RecipeWorld for NoMaps {
    fn map_scale(&self, _map_id: i32) -> Option<i32> {
        None
    }
}

/// One cell of a recipe: an item and the damage it needs (`WILDCARD` for
/// any).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ingredient {
    pub item: u16,
    pub damage: i32,
}

impl Ingredient {
    /// The item test `ShapedRecipes.checkMatch` and
    /// `ShapelessRecipes.matches` share.
    pub fn matches(&self, stack: &ItemStack) -> bool {
        stack.item.id == self.item && (self.damage == WILDCARD || self.damage == stack.damage)
    }
}

/// `ShapedRecipes`
#[derive(Debug, Clone)]
pub struct ShapedRecipe {
    pub width: usize,
    pub height: usize,
    /// Row by row, `width × height` cells.
    pub items: Vec<Option<Ingredient>>,
    pub output: ItemStack,
    /// `func_92100_c`: the result takes the tag of a tagged stack in the
    /// grid (the carrot on a stick keeps the rod's enchantments).
    pub copy_tag: bool,
}

impl ShapedRecipe {
    /// `matches`: the pattern anywhere in the 3×3 area, mirrored first.
    pub fn matches(&self, grid: &CraftingGrid) -> bool {
        let (w, h) = (self.width as i32, self.height as i32);
        for x in 0..=3 - w {
            for y in 0..=3 - h {
                if self.check_match(grid, x, y, true) || self.check_match(grid, x, y, false) {
                    return true;
                }
            }
        }
        false
    }

    /// `checkMatch`
    fn check_match(&self, grid: &CraftingGrid, ox: i32, oy: i32, mirrored: bool) -> bool {
        let (w, h) = (self.width as i32, self.height as i32);
        for x in 0..3 {
            for y in 0..3 {
                let (rx, ry) = (x - ox, y - oy);
                let want = if rx >= 0 && ry >= 0 && rx < w && ry < h {
                    let i = if mirrored {
                        w - rx - 1 + ry * w
                    } else {
                        rx + ry * w
                    };
                    self.items[i as usize]
                } else {
                    None
                };
                match (want, grid.stack_at(x as usize, y as usize)) {
                    (None, None) => {}
                    (Some(want), Some(have)) if want.matches(have) => {}
                    _ => return false,
                }
            }
        }
        true
    }

    /// `getCraftingResult`
    pub fn result(&self, grid: &CraftingGrid) -> ItemStack {
        let mut out = copy(&self.output);
        if self.copy_tag {
            for s in grid.stacks() {
                if let Some(tag) = &s.tag {
                    out.tag = Some(tag.clone());
                }
            }
        }
        out
    }
}

/// `ShapelessRecipes`
#[derive(Debug, Clone)]
pub struct ShapelessRecipe {
    pub items: Vec<Ingredient>,
    pub output: ItemStack,
}

impl ShapelessRecipe {
    /// `matches`: every stack takes the first unused ingredient it fits,
    /// row by row, and nothing may be left over.
    pub fn matches(&self, grid: &CraftingGrid) -> bool {
        let mut left = self.items.clone();
        for y in 0..3 {
            for x in 0..3 {
                if let Some(s) = grid.stack_at(x, y) {
                    match left.iter().position(|i| i.matches(s)) {
                        Some(i) => {
                            left.remove(i);
                        }
                        None => return false,
                    }
                }
            }
        }
        left.is_empty()
    }
}

/// `IRecipe`
#[derive(Debug, Clone)]
pub enum Recipe {
    Shaped(ShapedRecipe),
    Shapeless(ShapelessRecipe),
    /// `RecipesArmorDyes`: leather armour and dyes.
    ArmorDyes,
    /// `RecipeBookCloning`: a written book and book-and-quills.
    BookCloning,
    /// `RecipesMapCloning`: a filled map and empty maps.
    MapCloning,
    /// `RecipesMapExtending` (a `ShapedRecipes`): eight paper around a
    /// filled map.
    MapExtending(ShapedRecipe),
    /// `RecipeFireworks`: rockets, stars and star fades.
    Fireworks,
}

impl Recipe {
    /// `getRecipeSize`
    pub fn size(&self) -> usize {
        match self {
            Recipe::Shaped(r) | Recipe::MapExtending(r) => r.width * r.height,
            Recipe::Shapeless(r) => r.items.len(),
            Recipe::ArmorDyes | Recipe::Fireworks => 10,
            Recipe::BookCloning | Recipe::MapCloning => 9,
        }
    }

    /// `getRecipeOutput` (`None` for the special recipes, whose result
    /// depends on the grid).
    pub fn output(&self) -> Option<&ItemStack> {
        match self {
            Recipe::Shaped(r) | Recipe::MapExtending(r) => Some(&r.output),
            Recipe::Shapeless(r) => Some(&r.output),
            _ => None,
        }
    }

    /// `instanceof ShapedRecipes` / `instanceof ShapelessRecipes`, for the
    /// sort.
    fn is_shaped(&self) -> bool {
        matches!(self, Recipe::Shaped(_) | Recipe::MapExtending(_))
    }

    fn is_shapeless(&self) -> bool {
        matches!(self, Recipe::Shapeless(_))
    }

    /// `matches`, then `getCraftingResult`: `None` when the grid does not
    /// match.
    pub fn craft(&self, grid: &CraftingGrid, world: &dyn RecipeWorld) -> Option<ItemStack> {
        match self {
            Recipe::Shaped(r) => r.matches(grid).then(|| r.result(grid)),
            Recipe::Shapeless(r) => r.matches(grid).then(|| copy(&r.output)),
            Recipe::ArmorDyes => armor_dyes(grid),
            Recipe::BookCloning => book_cloning(grid),
            Recipe::MapCloning => map_cloning(grid),
            Recipe::MapExtending(r) => map_extending(r, grid, world),
            Recipe::Fireworks => fireworks(grid),
        }
    }
}

/// `CraftingManager.getInstance().getRecipeList()`
pub fn recipes() -> &'static [Recipe] {
    static LIST: OnceLock<Vec<Recipe>> = OnceLock::new();
    LIST.get_or_init(build_recipes)
}

/// `CraftingManager.findMatchingRecipe`: the tool repair rule, then the
/// first recipe that matches.
pub fn find_matching_recipe(grid: &CraftingGrid, world: &dyn RecipeWorld) -> Option<ItemStack> {
    let mut stacks = grid.stacks();
    let (first, second) = (stacks.next(), stacks.next());
    if let (Some(a), Some(b), None) = (first, second, stacks.next())
        && a.item.id == b.item.id
        && a.size == 1
        && b.size == 1
        && a.item.is_damageable()
    {
        let max = a.item.max_damage as i32;
        let left = (max - a.damage) + (max - b.damage) + max * 5 / 100;
        return Some(ItemStack::new(a.item, 1, (max - left).max(0)));
    }
    recipes().iter().find_map(|r| r.craft(grid, world))
}

/// `Item.getContainerItem` (`setContainerItem` in `Item.registerItems`):
/// the filled buckets leave an empty one.
pub fn container_item(def: &ItemDef) -> Option<&'static ItemDef> {
    match def.name {
        "water_bucket" | "lava_bucket" | "milk_bucket" => item_by_name("bucket"),
        _ => None,
    }
}

/// `SlotCrafting.onPickupFromSlot`'s grid half, once the result has been
/// taken: every stack gives up one item (`decrStackSize(i, 1)`); an item
/// with a container leaves it (`doesContainerItemLeaveCraftingGrid` is
/// true for all of them) in the inventory if it fits, else in its grid
/// slot if that emptied. What fits nowhere is returned, to be thrown
/// (`dropPlayerItemWithRandomChoice`). The caller recomputes the result
/// (`onCraftMatrixChanged`).
pub fn consume_grid(
    grid: &mut [Option<ItemStack>],
    inventory: &mut InventoryPlayer,
    creative: bool,
) -> Vec<ItemStack> {
    let mut thrown = Vec::new();
    for slot in grid.iter_mut() {
        let Some(s) = slot.as_mut() else {
            continue;
        };
        let def = s.item;
        if s.size <= 1 {
            *slot = None;
        } else {
            s.size -= 1;
        }
        if let Some(container) = container_item(def) {
            let mut c = ItemStack::new(container, 1, 0);
            if !inventory.add_item_stack(&mut c, creative) {
                if slot.is_none() {
                    *slot = Some(c);
                } else {
                    thrown.push(c);
                }
            }
        }
    }
    thrown
}

/// `ItemStack.copy`: a fresh stack (no pickup animation) with a copy of the
/// tag.
fn copy(s: &ItemStack) -> ItemStack {
    ItemStack {
        animations_to_go: 0,
        ..s.clone()
    }
}

fn item(name: &str) -> &'static ItemDef {
    item_by_name(name).unwrap_or_else(|| panic!("recipe item {name} is not registered"))
}

fn stack(name: &str, size: i32, damage: i32) -> ItemStack {
    ItemStack::new(item(name), size, damage)
}

/// `ItemArmor` with `ArmorMaterial.CLOTH`.
fn is_leather_armor(def: &ItemDef) -> bool {
    def.armor.is_some() && def.name.starts_with("leather_")
}

/// `ItemArmor.hasColor`: a `display` compound with an int `color`.
pub fn armor_has_color(s: &ItemStack) -> bool {
    is_leather_armor(s.item)
        && s.tag
            .as_ref()
            .and_then(|t| t.get_compound("display"))
            .and_then(|d| d.get_int("color"))
            .is_some()
}

/// `ItemArmor.getColor` of leather armour.
pub fn armor_color(s: &ItemStack) -> i32 {
    s.tag
        .as_ref()
        .and_then(|t| t.get_compound("display"))
        .and_then(|d| d.get_int("color"))
        .unwrap_or(LEATHER_COLOR)
}

/// `ItemArmor.func_82813_b`: dye leather armour.
pub fn set_armor_color(s: &mut ItemStack, color: i32) {
    let tag = s.tag.get_or_insert_with(NbtCompound::new);
    if tag.get_compound("display").is_none() {
        tag.put_compound("display", NbtCompound::new());
    }
    if let Some(NbtTag::Compound(display)) = tag.get_mut("display") {
        display.put_int("color", color);
    }
}

/// `ItemStack.setStackDisplayName`
fn set_display_name(s: &mut ItemStack, name: &str) {
    let tag = s.tag.get_or_insert_with(NbtCompound::new);
    if tag.get_compound("display").is_none() {
        tag.put_compound("display", NbtCompound::new());
    }
    if let Some(NbtTag::Compound(display)) = tag.get_mut("display") {
        display.put_string("Name", name);
    }
}

/// `RecipesArmorDyes.matches` + `getCraftingResult`: the colours of the
/// dyes (and of the armour, if dyed) averaged, then scaled up to the mean
/// brightest channel.
fn armor_dyes(grid: &CraftingGrid) -> Option<ItemStack> {
    let mut armor = false;
    let mut dyes = false;
    for s in grid.stacks() {
        if s.item.armor.is_some() {
            if !is_leather_armor(s.item) || armor {
                return None;
            }
            armor = true;
        } else if s.item.name == "dye" {
            dyes = true;
        } else {
            return None;
        }
    }
    if !armor || !dyes {
        return None;
    }

    let mut out: Option<ItemStack> = None;
    let mut sum = [0i32; 3];
    let mut brightest = 0i32;
    let mut count = 0i32;
    for s in grid.stacks() {
        if s.item.armor.is_some() {
            let mut a = copy(s);
            a.size = 1;
            if armor_has_color(s) {
                let c = armor_color(&a);
                let r = ((c >> 16) & 255) as f32 / 255.0;
                let g = ((c >> 8) & 255) as f32 / 255.0;
                let b = (c & 255) as f32 / 255.0;
                brightest = (brightest as f32 + r.max(g.max(b)) * 255.0) as i32;
                sum[0] = (sum[0] as f32 + r * 255.0) as i32;
                sum[1] = (sum[1] as f32 + g * 255.0) as i32;
                sum[2] = (sum[2] as f32 + b * 255.0) as i32;
                count += 1;
            }
            out = Some(a);
        } else {
            // BlockColored.func_150032_b: dye damage → wool colour.
            let f = FLEECE_COLORS[(!s.damage & 15) as usize];
            let (r, g, b) = (
                (f[0] * 255.0) as i32,
                (f[1] * 255.0) as i32,
                (f[2] * 255.0) as i32,
            );
            brightest += r.max(g.max(b));
            sum[0] += r;
            sum[1] += g;
            sum[2] += b;
            count += 1;
        }
    }
    let mut out = out?;
    let (r, g, b) = (sum[0] / count, sum[1] / count, sum[2] / count);
    let mean = brightest as f32 / count as f32;
    let max = r.max(g.max(b)) as f32;
    let r = (r as f32 * mean / max) as i32;
    let g = (g as f32 * mean / max) as i32;
    let b = (b as f32 * mean / max) as i32;
    set_armor_color(&mut out, (((r << 8) + g) << 8) + b);
    Some(out)
}

/// `RecipeBookCloning`: a written book and `n` book-and-quills make `n + 1`
/// copies.
fn book_cloning(grid: &CraftingGrid) -> Option<ItemStack> {
    let mut book = None;
    let mut copies = 0;
    for s in grid.stacks() {
        match s.item.name {
            "written_book" => {
                if book.is_some() {
                    return None;
                }
                book = Some(s);
            }
            "writable_book" => copies += 1,
            _ => return None,
        }
    }
    let book = book.filter(|_| copies > 0)?;
    let mut out = stack("written_book", copies + 1, 0);
    // Vanilla copies the tag unconditionally (a book without one throws).
    out.tag = book.tag.clone();
    if let Some(name) = book.display_name_tag() {
        set_display_name(&mut out, name);
    }
    Some(out)
}

/// `RecipesMapCloning`: a filled map and `n` empty maps make `n + 1`
/// copies.
fn map_cloning(grid: &CraftingGrid) -> Option<ItemStack> {
    let mut map = None;
    let mut copies = 0;
    for s in grid.stacks() {
        match s.item.name {
            "filled_map" => {
                if map.is_some() {
                    return None;
                }
                map = Some(s);
            }
            "map" => copies += 1,
            _ => return None,
        }
    }
    let map = map.filter(|_| copies > 0)?;
    let mut out = stack("filled_map", copies + 1, map.damage);
    if let Some(name) = map.display_name_tag() {
        set_display_name(&mut out, name);
    }
    Some(out)
}

/// `RecipesMapExtending`: the pattern, then a map scale below 4; the result
/// is the map marked `map_is_scaling`.
fn map_extending(
    r: &ShapedRecipe,
    grid: &CraftingGrid,
    world: &dyn RecipeWorld,
) -> Option<ItemStack> {
    if !r.matches(grid) {
        return None;
    }
    let map = grid.stacks().find(|s| s.item.name == "filled_map")?;
    if world.map_scale(map.damage)? >= 4 {
        return None;
    }
    let mut out = copy(map);
    out.size = 1;
    out.tag
        .get_or_insert_with(NbtCompound::new)
        .put_bool("map_is_scaling", true);
    Some(out)
}

/// `RecipeFireworks.matches` (which also builds the result): a rocket from
/// paper, gunpowder and stars; a star from gunpowder, dyes and at most one
/// shape item; a star fade from a star and dyes.
fn fireworks(grid: &CraftingGrid) -> Option<ItemStack> {
    let (mut paper, mut gunpowder, mut dyes, mut stars, mut effects, mut shapes) =
        (0, 0, 0, 0, 0, 0);
    for s in grid.stacks() {
        match s.item.name {
            "gunpowder" => gunpowder += 1,
            "firework_charge" => stars += 1,
            "dye" => dyes += 1,
            "paper" => paper += 1,
            "glowstone_dust" | "diamond" => effects += 1,
            "fire_charge" | "feather" | "gold_nugget" | "skull" => shapes += 1,
            _ => return None,
        }
    }
    effects += dyes + shapes;
    if gunpowder > 3 || paper > 1 {
        return None;
    }
    // ItemDye.field_150922_c[damage] (vanilla throws past the 16 colours).
    let dye_color = |s: &ItemStack| DYE_COLORS.get(usize::try_from(s.damage).ok()?).copied();

    if gunpowder >= 1 && paper == 1 && effects == 0 {
        let mut out = stack("fireworks", 1, 0);
        if stars > 0 {
            let mut explosions = NbtList::new();
            for s in grid.stacks() {
                if s.item.name != "firework_charge" {
                    continue;
                }
                if let Some(e) = s.tag.as_ref().and_then(|t| t.get_compound("Explosion")) {
                    explosions
                        .push_compound(e.clone())
                        .expect("a list of compounds");
                }
            }
            let mut fireworks = NbtCompound::new();
            fireworks.put_list("Explosions", explosions);
            fireworks.put_byte("Flight", gunpowder as i8);
            let mut tag = NbtCompound::new();
            tag.put_compound("Fireworks", fireworks);
            out.tag = Some(tag);
        }
        Some(out)
    } else if gunpowder == 1 && paper == 0 && stars == 0 && dyes > 0 && shapes <= 1 {
        let mut explosion = NbtCompound::new();
        let mut shape = 0i8;
        let mut colors = Vec::new();
        for s in grid.stacks() {
            match s.item.name {
                "dye" => colors.push(dye_color(s)?),
                "glowstone_dust" => explosion.put_bool("Flicker", true),
                "diamond" => explosion.put_bool("Trail", true),
                "fire_charge" => shape = 1,
                "feather" => shape = 4,
                "gold_nugget" => shape = 2,
                "skull" => shape = 3,
                _ => {}
            }
        }
        explosion.put_int_array("Colors", colors);
        explosion.put_byte("Type", shape);
        let mut tag = NbtCompound::new();
        tag.put_compound("Explosion", explosion);
        let mut out = stack("firework_charge", 1, 0);
        out.tag = Some(tag);
        Some(out)
    } else if gunpowder == 0 && paper == 0 && stars == 1 && dyes > 0 && dyes == effects {
        let mut fade = Vec::new();
        let mut out = None;
        for s in grid.stacks() {
            match s.item.name {
                "dye" => fade.push(dye_color(s)?),
                "firework_charge" => {
                    let mut star = copy(s);
                    star.size = 1;
                    out = Some(star);
                }
                _ => {}
            }
        }
        let mut out = out?;
        let tag = out.tag.as_mut()?;
        // getCompoundTag hands out a detached compound when the star has
        // no explosion, so the copy then comes out unchanged.
        if let Some(NbtTag::Compound(explosion)) = tag.get_mut("Explosion") {
            explosion.put_int_array("FadeColors", fade);
        }
        Some(out)
    } else {
        None
    }
}

/// An argument of `addRecipe` / `addShapelessRecipe`.
#[derive(Debug, Clone, Copy)]
enum Ing {
    /// An `Item`: damage 0.
    I(&'static str),
    /// A `Block`: any damage in a shaped recipe, damage 0 in a shapeless
    /// one (`new ItemStack(Block)`).
    B(&'static str),
    /// An `ItemStack`: exactly this damage.
    S(&'static str, i32),
}

use Ing::{B, I, S};

impl Ing {
    fn shaped(self) -> Ingredient {
        let (name, damage) = match self {
            I(n) => (n, 0),
            B(n) => (n, WILDCARD),
            S(n, d) => (n, d),
        };
        Ingredient {
            item: item(name).id,
            damage,
        }
    }

    fn shapeless(self) -> Ingredient {
        let (name, damage) = match self {
            I(n) | B(n) => (n, 0),
            S(n, d) => (n, d),
        };
        Ingredient {
            item: item(name).id,
            damage,
        }
    }
}

/// The recipe list as the `CraftingManager` constructor fills it.
#[derive(Default)]
struct Builder {
    list: Vec<Recipe>,
}

impl Builder {
    /// `addRecipe`: the width is the length of the last row.
    fn shaped(&mut self, out: ItemStack, rows: &[&str], keys: &[(char, Ing)]) {
        self.shaped_recipe(out, rows, keys, false);
    }

    fn shaped_recipe(
        &mut self,
        out: ItemStack,
        rows: &[&str],
        keys: &[(char, Ing)],
        copy_tag: bool,
    ) {
        let width = rows.last().map_or(0, |r| r.len());
        let height = rows.len();
        let pattern: Vec<char> = rows.concat().chars().collect();
        let items = (0..width * height)
            .map(|i| {
                keys.iter()
                    .find(|(c, _)| *c == pattern[i])
                    .map(|(_, ing)| ing.shaped())
            })
            .collect();
        self.list.push(Recipe::Shaped(ShapedRecipe {
            width,
            height,
            items,
            output: out,
            copy_tag,
        }));
    }

    /// `addShapelessRecipe`
    fn shapeless(&mut self, out: ItemStack, items: &[Ing]) {
        self.list.push(Recipe::Shapeless(ShapelessRecipe {
            items: items.iter().map(|i| i.shapeless()).collect(),
            output: out,
        }));
    }
}

/// `RecipesTools.addRecipes`
fn add_tools(b: &mut Builder) {
    let patterns: [&[&str]; 4] = [
        &["XXX", " # ", " # "],
        &["X", "#", "#"],
        &["XX", "X#", " #"],
        &["XX", " #", " #"],
    ];
    let materials = [
        B("planks"),
        B("cobblestone"),
        I("iron_ingot"),
        I("diamond"),
        I("gold_ingot"),
    ];
    let tools = [
        [
            "wooden_pickaxe",
            "stone_pickaxe",
            "iron_pickaxe",
            "diamond_pickaxe",
            "golden_pickaxe",
        ],
        [
            "wooden_shovel",
            "stone_shovel",
            "iron_shovel",
            "diamond_shovel",
            "golden_shovel",
        ],
        [
            "wooden_axe",
            "stone_axe",
            "iron_axe",
            "diamond_axe",
            "golden_axe",
        ],
        [
            "wooden_hoe",
            "stone_hoe",
            "iron_hoe",
            "diamond_hoe",
            "golden_hoe",
        ],
    ];
    for (m, &material) in materials.iter().enumerate() {
        for (t, row) in tools.iter().enumerate() {
            b.shaped(
                stack(row[m], 1, 0),
                patterns[t],
                &[('#', I("stick")), ('X', material)],
            );
        }
    }
    b.shaped(
        stack("shears", 1, 0),
        &[" #", "# "],
        &[('#', I("iron_ingot"))],
    );
}

/// `RecipesWeapons.addRecipes`
fn add_weapons(b: &mut Builder) {
    let materials = [
        B("planks"),
        B("cobblestone"),
        I("iron_ingot"),
        I("diamond"),
        I("gold_ingot"),
    ];
    let swords = [
        "wooden_sword",
        "stone_sword",
        "iron_sword",
        "diamond_sword",
        "golden_sword",
    ];
    for (m, &material) in materials.iter().enumerate() {
        b.shaped(
            stack(swords[m], 1, 0),
            &["X", "X", "#"],
            &[('#', I("stick")), ('X', material)],
        );
    }
    b.shaped(
        stack("bow", 1, 0),
        &[" #X", "# X", " #X"],
        &[('X', I("string")), ('#', I("stick"))],
    );
    b.shaped(
        stack("arrow", 4, 0),
        &["X", "#", "Y"],
        &[('Y', I("feather")), ('X', I("flint")), ('#', I("stick"))],
    );
}

/// `RecipesIngots.addRecipes`
fn add_ingots(b: &mut Builder) {
    let pairs = [
        ("gold_block", "gold_ingot", 0),
        ("iron_block", "iron_ingot", 0),
        ("diamond_block", "diamond", 0),
        ("emerald_block", "emerald", 0),
        ("lapis_block", "dye", 4),
        ("redstone_block", "redstone", 0),
        ("coal_block", "coal", 0),
        ("hay_block", "wheat", 0),
    ];
    for (block, ingot, damage) in pairs {
        b.shaped(
            stack(block, 1, 0),
            &["###", "###", "###"],
            &[('#', S(ingot, damage))],
        );
        b.shaped(stack(ingot, 9, damage), &["#"], &[('#', B(block))]);
    }
    b.shaped(
        stack("gold_ingot", 1, 0),
        &["###", "###", "###"],
        &[('#', I("gold_nugget"))],
    );
    b.shaped(
        stack("gold_nugget", 9, 0),
        &["#"],
        &[('#', I("gold_ingot"))],
    );
}

/// `RecipesFood.addRecipes`, with the CheatBreaker soups (cocoa beans or a
/// cactus in a bowl).
fn add_food(b: &mut Builder) {
    let stew = || stack("mushroom_stew", 1, 0);
    b.shapeless(stew(), &[B("brown_mushroom"), B("red_mushroom"), I("bowl")]);
    b.shapeless(stew(), &[S("dye", 3), I("bowl")]);
    b.shapeless(stew(), &[B("cactus"), I("bowl")]);
    b.shaped(
        stack("cookie", 8, 0),
        &["#X#"],
        &[('X', S("dye", 3)), ('#', I("wheat"))],
    );
    b.shaped(
        stack("melon_block", 1, 0),
        &["MMM", "MMM", "MMM"],
        &[('M', I("melon"))],
    );
    b.shaped(stack("melon_seeds", 1, 0), &["M"], &[('M', I("melon"))]);
    b.shaped(stack("pumpkin_seeds", 4, 0), &["M"], &[('M', B("pumpkin"))]);
    b.shapeless(
        stack("pumpkin_pie", 1, 0),
        &[B("pumpkin"), I("sugar"), I("egg")],
    );
    b.shapeless(
        stack("fermented_spider_eye", 1, 0),
        &[I("spider_eye"), B("brown_mushroom"), I("sugar")],
    );
    b.shapeless(stack("blaze_powder", 2, 0), &[I("blaze_rod")]);
    b.shapeless(
        stack("magma_cream", 1, 0),
        &[I("blaze_powder"), I("slime_ball")],
    );
}

/// `RecipesCrafting.addRecipes`
fn add_crafting(b: &mut Builder) {
    b.shaped(
        stack("chest", 1, 0),
        &["###", "# #", "###"],
        &[('#', B("planks"))],
    );
    b.shaped(
        stack("trapped_chest", 1, 0),
        &["#-"],
        &[('#', B("chest")), ('-', B("tripwire_hook"))],
    );
    b.shaped(
        stack("ender_chest", 1, 0),
        &["###", "#E#", "###"],
        &[('#', B("obsidian")), ('E', I("ender_eye"))],
    );
    b.shaped(
        stack("furnace", 1, 0),
        &["###", "# #", "###"],
        &[('#', B("cobblestone"))],
    );
    b.shaped(
        stack("crafting_table", 1, 0),
        &["##", "##"],
        &[('#', B("planks"))],
    );
    b.shaped(
        stack("sandstone", 1, 0),
        &["##", "##"],
        &[('#', S("sand", 0))],
    );
    b.shaped(
        stack("sandstone", 4, 2),
        &["##", "##"],
        &[('#', B("sandstone"))],
    );
    b.shaped(
        stack("sandstone", 1, 1),
        &["#", "#"],
        &[('#', S("stone_slab", 1))],
    );
    b.shaped(
        stack("quartz_block", 1, 1),
        &["#", "#"],
        &[('#', S("stone_slab", 7))],
    );
    b.shaped(
        stack("quartz_block", 2, 2),
        &["#", "#"],
        &[('#', S("quartz_block", 0))],
    );
    b.shaped(
        stack("stonebrick", 4, 0),
        &["##", "##"],
        &[('#', B("stone"))],
    );
    b.shaped(
        stack("iron_bars", 16, 0),
        &["###", "###"],
        &[('#', I("iron_ingot"))],
    );
    b.shaped(
        stack("glass_pane", 16, 0),
        &["###", "###"],
        &[('#', B("glass"))],
    );
    b.shaped(
        stack("redstone_lamp", 1, 0),
        &[" R ", "RGR", " R "],
        &[('R', I("redstone")), ('G', B("glowstone"))],
    );
    b.shaped(
        stack("beacon", 1, 0),
        &["GGG", "GSG", "OOO"],
        &[
            ('G', B("glass")),
            ('S', I("nether_star")),
            ('O', B("obsidian")),
        ],
    );
    b.shaped(
        stack("nether_brick", 1, 0),
        &["NN", "NN"],
        &[('N', I("netherbrick"))],
    );
}

/// `RecipesArmor.addRecipes` (chainmail takes the `fire` item).
fn add_armor(b: &mut Builder) {
    let patterns: [&[&str]; 4] = [
        &["XXX", "X X"],
        &["X X", "XXX", "XXX"],
        &["XXX", "X X", "X X"],
        &["X X", "X X"],
    ];
    let materials = [
        I("leather"),
        B("fire"),
        I("iron_ingot"),
        I("diamond"),
        I("gold_ingot"),
    ];
    let pieces = [
        [
            "leather_helmet",
            "chainmail_helmet",
            "iron_helmet",
            "diamond_helmet",
            "golden_helmet",
        ],
        [
            "leather_chestplate",
            "chainmail_chestplate",
            "iron_chestplate",
            "diamond_chestplate",
            "golden_chestplate",
        ],
        [
            "leather_leggings",
            "chainmail_leggings",
            "iron_leggings",
            "diamond_leggings",
            "golden_leggings",
        ],
        [
            "leather_boots",
            "chainmail_boots",
            "iron_boots",
            "diamond_boots",
            "golden_boots",
        ],
    ];
    for (m, &material) in materials.iter().enumerate() {
        for (p, row) in pieces.iter().enumerate() {
            b.shaped(stack(row[m], 1, 0), patterns[p], &[('X', material)]);
        }
    }
}

/// `RecipesDyes.addRecipes`
fn add_dyes(b: &mut Builder) {
    for d in 0..16 {
        // BlockColored.func_150031_c: dye damage → wool colour.
        let wool = !d & 15;
        b.shapeless(stack("wool", 1, wool), &[S("dye", d), S("wool", 0)]);
        b.shaped(
            stack("stained_hardened_clay", 8, wool),
            &["###", "#X#", "###"],
            &[('#', S("hardened_clay", 0)), ('X', S("dye", d))],
        );
        b.shaped(
            stack("stained_glass", 8, wool),
            &["###", "#X#", "###"],
            &[('#', S("glass", 0)), ('X', S("dye", d))],
        );
        b.shaped(
            stack("stained_glass_pane", 16, d),
            &["###", "###"],
            &[('#', S("stained_glass", d))],
        );
    }
    let dye = |size, damage| stack("dye", size, damage);
    b.shapeless(dye(1, 11), &[S("yellow_flower", 0)]);
    b.shapeless(dye(1, 1), &[S("red_flower", 0)]);
    b.shapeless(dye(3, 15), &[I("bone")]);
    b.shapeless(dye(2, 9), &[S("dye", 1), S("dye", 15)]);
    b.shapeless(dye(2, 14), &[S("dye", 1), S("dye", 11)]);
    b.shapeless(dye(2, 10), &[S("dye", 2), S("dye", 15)]);
    b.shapeless(dye(2, 8), &[S("dye", 0), S("dye", 15)]);
    b.shapeless(dye(2, 7), &[S("dye", 8), S("dye", 15)]);
    b.shapeless(dye(3, 7), &[S("dye", 0), S("dye", 15), S("dye", 15)]);
    b.shapeless(dye(2, 12), &[S("dye", 4), S("dye", 15)]);
    b.shapeless(dye(2, 6), &[S("dye", 4), S("dye", 2)]);
    b.shapeless(dye(2, 5), &[S("dye", 4), S("dye", 1)]);
    b.shapeless(dye(2, 13), &[S("dye", 5), S("dye", 9)]);
    b.shapeless(dye(3, 13), &[S("dye", 4), S("dye", 1), S("dye", 9)]);
    b.shapeless(
        dye(4, 13),
        &[S("dye", 4), S("dye", 1), S("dye", 1), S("dye", 15)],
    );
    b.shapeless(dye(1, 12), &[S("red_flower", 1)]);
    b.shapeless(dye(1, 13), &[S("red_flower", 2)]);
    b.shapeless(dye(1, 7), &[S("red_flower", 3)]);
    b.shapeless(dye(1, 1), &[S("red_flower", 4)]);
    b.shapeless(dye(1, 14), &[S("red_flower", 5)]);
    b.shapeless(dye(1, 7), &[S("red_flower", 6)]);
    b.shapeless(dye(1, 9), &[S("red_flower", 7)]);
    b.shapeless(dye(1, 7), &[S("red_flower", 8)]);
    b.shapeless(dye(2, 11), &[S("double_plant", 0)]);
    b.shapeless(dye(2, 13), &[S("double_plant", 1)]);
    b.shapeless(dye(2, 1), &[S("double_plant", 4)]);
    b.shapeless(dye(2, 9), &[S("double_plant", 5)]);
    for d in 0..16 {
        b.shaped(stack("carpet", 3, d), &["##"], &[('#', S("wool", d))]);
    }
}

/// The recipes `CraftingManager`'s constructor adds itself.
fn add_misc(b: &mut Builder) {
    let one = |name| stack(name, 1, 0);
    b.shaped(stack("paper", 3, 0), &["###"], &[('#', I("reeds"))]);
    b.shapeless(
        one("book"),
        &[I("paper"), I("paper"), I("paper"), I("leather")],
    );
    b.shapeless(
        one("writable_book"),
        &[I("book"), S("dye", 0), I("feather")],
    );
    b.shaped(stack("fence", 2, 0), &["###", "###"], &[('#', I("stick"))]);
    b.shaped(
        stack("cobblestone_wall", 6, 0),
        &["###", "###"],
        &[('#', B("cobblestone"))],
    );
    b.shaped(
        stack("cobblestone_wall", 6, 1),
        &["###", "###"],
        &[('#', B("mossy_cobblestone"))],
    );
    b.shaped(
        stack("nether_brick_fence", 6, 0),
        &["###", "###"],
        &[('#', B("nether_brick"))],
    );
    b.shaped(
        one("fence_gate"),
        &["#W#", "#W#"],
        &[('#', I("stick")), ('W', B("planks"))],
    );
    b.shaped(
        one("jukebox"),
        &["###", "#X#", "###"],
        &[('#', B("planks")), ('X', I("diamond"))],
    );
    b.shaped(
        stack("lead", 2, 0),
        &["~~ ", "~O ", "  ~"],
        &[('~', I("string")), ('O', I("slime_ball"))],
    );
    b.shaped(
        one("noteblock"),
        &["###", "#X#", "###"],
        &[('#', B("planks")), ('X', I("redstone"))],
    );
    b.shaped(
        one("bookshelf"),
        &["###", "XXX", "###"],
        &[('#', B("planks")), ('X', I("book"))],
    );
    b.shaped(one("snow"), &["##", "##"], &[('#', I("snowball"))]);
    b.shaped(stack("snow_layer", 6, 0), &["###"], &[('#', B("snow"))]);
    b.shaped(one("clay"), &["##", "##"], &[('#', I("clay_ball"))]);
    b.shaped(one("brick_block"), &["##", "##"], &[('#', I("brick"))]);
    b.shaped(
        one("glowstone"),
        &["##", "##"],
        &[('#', I("glowstone_dust"))],
    );
    b.shaped(one("quartz_block"), &["##", "##"], &[('#', I("quartz"))]);
    b.shaped(one("wool"), &["##", "##"], &[('#', I("string"))]);
    b.shaped(
        one("tnt"),
        &["X#X", "#X#", "X#X"],
        &[('X', I("gunpowder")), ('#', B("sand"))],
    );
    for (damage, block) in [
        (3, "cobblestone"),
        (0, "stone"),
        (1, "sandstone"),
        (4, "brick_block"),
        (5, "stonebrick"),
        (6, "nether_brick"),
        (7, "quartz_block"),
    ] {
        b.shaped(stack("stone_slab", 6, damage), &["###"], &[('#', B(block))]);
    }
    for wood in [0, 2, 1, 3, 4, 5] {
        b.shaped(
            stack("wooden_slab", 6, wood),
            &["###"],
            &[('#', S("planks", wood))],
        );
    }
    b.shaped(
        stack("ladder", 3, 0),
        &["# #", "###", "# #"],
        &[('#', I("stick"))],
    );
    b.shaped(
        one("wooden_door"),
        &["##", "##", "##"],
        &[('#', B("planks"))],
    );
    b.shaped(
        stack("trapdoor", 2, 0),
        &["###", "###"],
        &[('#', B("planks"))],
    );
    b.shaped(
        one("iron_door"),
        &["##", "##", "##"],
        &[('#', I("iron_ingot"))],
    );
    b.shaped(
        stack("sign", 3, 0),
        &["###", "###", " X "],
        &[('#', B("planks")), ('X', I("stick"))],
    );
    b.shaped(
        one("cake"),
        &["AAA", "BEB", "CCC"],
        &[
            ('A', I("milk_bucket")),
            ('B', I("sugar")),
            ('C', I("wheat")),
            ('E', I("egg")),
        ],
    );
    b.shaped(one("sugar"), &["#"], &[('#', I("reeds"))]);
    for (wood, log, damage) in [
        (0, "log", 0),
        (1, "log", 1),
        (2, "log", 2),
        (3, "log", 3),
        (4, "log2", 0),
        (5, "log2", 1),
    ] {
        b.shaped(stack("planks", 4, wood), &["#"], &[('#', S(log, damage))]);
    }
    b.shaped(stack("stick", 4, 0), &["#", "#"], &[('#', B("planks"))]);
    b.shaped(
        stack("torch", 4, 0),
        &["X", "#"],
        &[('X', I("coal")), ('#', I("stick"))],
    );
    b.shaped(
        stack("torch", 4, 0),
        &["X", "#"],
        &[('X', S("coal", 1)), ('#', I("stick"))],
    );
    b.shaped(stack("bowl", 4, 0), &["# #", " # "], &[('#', B("planks"))]);
    b.shaped(
        stack("glass_bottle", 3, 0),
        &["# #", " # "],
        &[('#', B("glass"))],
    );
    b.shaped(
        stack("rail", 16, 0),
        &["X X", "X#X", "X X"],
        &[('X', I("iron_ingot")), ('#', I("stick"))],
    );
    b.shaped(
        stack("golden_rail", 6, 0),
        &["X X", "X#X", "XRX"],
        &[
            ('X', I("gold_ingot")),
            ('R', I("redstone")),
            ('#', I("stick")),
        ],
    );
    b.shaped(
        stack("activator_rail", 6, 0),
        &["XSX", "X#X", "XSX"],
        &[
            ('X', I("iron_ingot")),
            ('#', B("redstone_torch")),
            ('S', I("stick")),
        ],
    );
    b.shaped(
        stack("detector_rail", 6, 0),
        &["X X", "X#X", "XRX"],
        &[
            ('X', I("iron_ingot")),
            ('R', I("redstone")),
            ('#', B("stone_pressure_plate")),
        ],
    );
    b.shaped(one("minecart"), &["# #", "###"], &[('#', I("iron_ingot"))]);
    b.shaped(
        one("cauldron"),
        &["# #", "# #", "###"],
        &[('#', I("iron_ingot"))],
    );
    b.shaped(
        one("brewing_stand"),
        &[" B ", "###"],
        &[('#', B("cobblestone")), ('B', I("blaze_rod"))],
    );
    b.shaped(
        one("lit_pumpkin"),
        &["A", "B"],
        &[('A', B("pumpkin")), ('B', B("torch"))],
    );
    for (cart, block) in [
        ("chest_minecart", "chest"),
        ("furnace_minecart", "furnace"),
        ("tnt_minecart", "tnt"),
        ("hopper_minecart", "hopper"),
    ] {
        b.shaped(
            one(cart),
            &["A", "B"],
            &[('A', B(block)), ('B', I("minecart"))],
        );
    }
    b.shaped(one("boat"), &["# #", "###"], &[('#', B("planks"))]);
    b.shaped(one("bucket"), &["# #", " # "], &[('#', I("iron_ingot"))]);
    b.shaped(one("flower_pot"), &["# #", " # "], &[('#', I("brick"))]);
    b.shapeless(one("flint_and_steel"), &[S("iron_ingot", 0), S("flint", 0)]);
    b.shaped(one("bread"), &["###"], &[('#', I("wheat"))]);
    let stairs = ["#  ", "## ", "###"];
    for (name, wood) in [
        ("oak_stairs", 0),
        ("birch_stairs", 2),
        ("spruce_stairs", 1),
        ("jungle_stairs", 3),
        ("acacia_stairs", 4),
        ("dark_oak_stairs", 5),
    ] {
        b.shaped(stack(name, 4, 0), &stairs, &[('#', S("planks", wood))]);
    }
    b.shaped(
        one("fishing_rod"),
        &["  #", " #X", "# X"],
        &[('#', I("stick")), ('X', I("string"))],
    );
    b.shaped_recipe(
        one("carrot_on_a_stick"),
        &["# ", " X"],
        &[('#', I("fishing_rod")), ('X', I("carrot"))],
        true,
    );
    for (name, block) in [
        ("stone_stairs", "cobblestone"),
        ("brick_stairs", "brick_block"),
        ("stone_brick_stairs", "stonebrick"),
        ("nether_brick_stairs", "nether_brick"),
        ("sandstone_stairs", "sandstone"),
        ("quartz_stairs", "quartz_block"),
    ] {
        b.shaped(stack(name, 4, 0), &stairs, &[('#', B(block))]);
    }
    let ring = ["###", "#X#", "###"];
    b.shaped(
        one("painting"),
        &ring,
        &[('#', I("stick")), ('X', B("wool"))],
    );
    b.shaped(
        one("item_frame"),
        &ring,
        &[('#', I("stick")), ('X', I("leather"))],
    );
    b.shaped(
        stack("golden_apple", 1, 0),
        &ring,
        &[('#', I("gold_ingot")), ('X', I("apple"))],
    );
    b.shaped(
        stack("golden_apple", 1, 1),
        &ring,
        &[('#', B("gold_block")), ('X', I("apple"))],
    );
    b.shaped(
        stack("golden_carrot", 1, 0),
        &ring,
        &[('#', I("gold_nugget")), ('X', I("carrot"))],
    );
    b.shaped(
        one("speckled_melon"),
        &ring,
        &[('#', I("gold_nugget")), ('X', I("melon"))],
    );
    b.shaped(
        one("lever"),
        &["X", "#"],
        &[('#', B("cobblestone")), ('X', I("stick"))],
    );
    b.shaped(
        stack("tripwire_hook", 2, 0),
        &["I", "S", "#"],
        &[
            ('#', B("planks")),
            ('S', I("stick")),
            ('I', I("iron_ingot")),
        ],
    );
    b.shaped(
        one("redstone_torch"),
        &["X", "#"],
        &[('#', I("stick")), ('X', I("redstone"))],
    );
    b.shaped(
        one("repeater"),
        &["#X#", "III"],
        &[
            ('#', B("redstone_torch")),
            ('X', I("redstone")),
            ('I', B("stone")),
        ],
    );
    b.shaped(
        one("comparator"),
        &[" # ", "#X#", "III"],
        &[
            ('#', B("redstone_torch")),
            ('X', I("quartz")),
            ('I', B("stone")),
        ],
    );
    b.shaped(
        one("clock"),
        &[" # ", "#X#", " # "],
        &[('#', I("gold_ingot")), ('X', I("redstone"))],
    );
    b.shaped(
        one("compass"),
        &[" # ", "#X#", " # "],
        &[('#', I("iron_ingot")), ('X', I("redstone"))],
    );
    b.shaped(one("map"), &ring, &[('#', I("paper")), ('X', I("compass"))]);
    b.shaped(one("stone_button"), &["#"], &[('#', B("stone"))]);
    b.shaped(one("wooden_button"), &["#"], &[('#', B("planks"))]);
    b.shaped(one("stone_pressure_plate"), &["##"], &[('#', B("stone"))]);
    b.shaped(one("wooden_pressure_plate"), &["##"], &[('#', B("planks"))]);
    b.shaped(
        one("heavy_weighted_pressure_plate"),
        &["##"],
        &[('#', I("iron_ingot"))],
    );
    b.shaped(
        one("light_weighted_pressure_plate"),
        &["##"],
        &[('#', I("gold_ingot"))],
    );
    b.shaped(
        one("dispenser"),
        &["###", "#X#", "#R#"],
        &[
            ('#', B("cobblestone")),
            ('X', I("bow")),
            ('R', I("redstone")),
        ],
    );
    b.shaped(
        one("dropper"),
        &["###", "# #", "#R#"],
        &[('#', B("cobblestone")), ('R', I("redstone"))],
    );
    b.shaped(
        one("piston"),
        &["TTT", "#X#", "#R#"],
        &[
            ('#', B("cobblestone")),
            ('X', I("iron_ingot")),
            ('R', I("redstone")),
            ('T', B("planks")),
        ],
    );
    b.shaped(
        one("sticky_piston"),
        &["S", "P"],
        &[('S', I("slime_ball")), ('P', B("piston"))],
    );
    b.shaped(
        one("bed"),
        &["###", "XXX"],
        &[('#', B("wool")), ('X', B("planks"))],
    );
    b.shaped(
        one("enchanting_table"),
        &[" B ", "D#D", "###"],
        &[('#', B("obsidian")), ('B', I("book")), ('D', I("diamond"))],
    );
    b.shaped(
        one("anvil"),
        &["III", " i ", "iii"],
        &[('I', B("iron_block")), ('i', I("iron_ingot"))],
    );
    b.shapeless(one("ender_eye"), &[I("ender_pearl"), I("blaze_powder")]);
    b.shapeless(
        stack("fire_charge", 3, 0),
        &[I("gunpowder"), I("blaze_powder"), I("coal")],
    );
    b.shapeless(
        stack("fire_charge", 3, 0),
        &[I("gunpowder"), I("blaze_powder"), S("coal", 1)],
    );
    b.shaped(
        one("daylight_detector"),
        &["GGG", "QQQ", "WWW"],
        &[
            ('G', B("glass")),
            ('Q', I("quartz")),
            ('W', B("wooden_slab")),
        ],
    );
    b.shaped(
        one("hopper"),
        &["I I", "ICI", " I "],
        &[('I', I("iron_ingot")), ('C', B("chest"))],
    );
}

/// The `CraftingManager` constructor.
fn build_recipes() -> Vec<Recipe> {
    let mut b = Builder::default();
    add_tools(&mut b);
    add_weapons(&mut b);
    add_ingots(&mut b);
    add_food(&mut b);
    add_crafting(&mut b);
    add_armor(&mut b);
    add_dyes(&mut b);
    b.list.push(Recipe::ArmorDyes);
    b.list.push(Recipe::BookCloning);
    b.list.push(Recipe::MapCloning);
    let paper = Some(I("paper").shaped());
    b.list.push(Recipe::MapExtending(ShapedRecipe {
        width: 3,
        height: 3,
        items: vec![
            paper,
            paper,
            paper,
            paper,
            Some(Ingredient {
                item: item("filled_map").id,
                damage: WILDCARD,
            }),
            paper,
            paper,
            paper,
            paper,
        ],
        output: stack("map", 0, 0),
        copy_tag: false,
    }));
    b.list.push(Recipe::Fireworks);
    add_misc(&mut b);
    // Collections.sort is stable; on this list the comparator is a proper
    // order (no special recipe is as small as a shapeless one).
    b.list.sort_by(compare);
    b.list
}

/// The constructor's comparator: shaped before shapeless, otherwise the
/// bigger recipe first.
fn compare(a: &Recipe, b: &Recipe) -> Ordering {
    if a.is_shapeless() && b.is_shaped() {
        Ordering::Greater
    } else if b.is_shapeless() && a.is_shaped() {
        Ordering::Less
    } else {
        b.size().cmp(&a.size())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(name: &str, size: i32, damage: i32) -> Option<ItemStack> {
        Some(stack(name, size, damage))
    }

    fn craft(width: usize, slots: &[Option<ItemStack>]) -> Option<ItemStack> {
        find_matching_recipe(&CraftingGrid::new(width, slots), &NoMaps)
    }

    fn id_of(r: &Option<ItemStack>) -> Option<(&'static str, i32, i32)> {
        r.as_ref().map(|s| (s.item.name, s.size, s.damage))
    }

    #[test]
    fn list_is_built_and_sorted() {
        let list = recipes();
        // 4 × 5 tools + shears, 5 swords + bow + arrow, 8 × 2 + 2 ingots,
        // 11 food, 16 crafting, 20 armour, 16 × 4 + 27 + 16 dyes,
        // 5 specials, 114 of the manager's own.
        assert_eq!(list.len(), 21 + 7 + 18 + 11 + 16 + 20 + 107 + 5 + 114);
        let first_shapeless = list.iter().position(Recipe::is_shapeless).unwrap();
        assert!(list[first_shapeless..].iter().all(Recipe::is_shapeless));
        assert!(
            list.windows(2)
                .all(|w| compare(&w[0], &w[1]) != Ordering::Greater)
        );
        assert!(matches!(list[0], Recipe::ArmorDyes));
    }

    #[test]
    fn planks_sticks_and_a_table_in_the_two_by_two_grid() {
        assert_eq!(
            id_of(&craft(2, &[s("log", 1, 2), None, None, None])),
            Some(("planks", 4, 2))
        );
        // The log may sit in any slot.
        assert_eq!(
            id_of(&craft(2, &[None, None, None, s("log2", 5, 1)])),
            Some(("planks", 4, 5))
        );
        // Any planks (a block ingredient is a wildcard).
        assert_eq!(
            id_of(&craft(
                2,
                &[None, s("planks", 1, 3), None, s("planks", 1, 0)]
            )),
            Some(("stick", 4, 0))
        );
        let p = || s("planks", 1, 0);
        assert_eq!(
            id_of(&craft(2, &[p(), p(), p(), p()])),
            Some(("crafting_table", 1, 0))
        );
        assert_eq!(
            id_of(&craft(2, &[None, None, p(), p()])),
            Some(("wooden_pressure_plate", 1, 0))
        );
        assert_eq!(craft(2, &[s("stick", 1, 0), p(), None, None]), None);
    }

    #[test]
    fn shapes_are_mirrored_and_moved() {
        let st = || s("stick", 1, 0);
        let c = || s("cobblestone", 1, 0);
        // The axe and its mirror image.
        let axe = [c(), c(), None, c(), st(), None, None, st(), None];
        assert_eq!(id_of(&craft(3, &axe)), Some(("stone_axe", 1, 0)));
        let mirrored = [None, c(), c(), None, st(), c(), None, st(), None];
        assert_eq!(id_of(&craft(3, &mirrored)), Some(("stone_axe", 1, 0)));
        // A hoe one column to the right.
        let hoe = [None, c(), c(), None, None, st(), None, None, st()];
        assert_eq!(id_of(&craft(3, &hoe)), Some(("stone_hoe", 1, 0)));
        // A stray item spoils it.
        let mut spoiled = hoe.clone();
        spoiled[0] = st();
        assert_eq!(craft(3, &spoiled), None);
    }

    #[test]
    fn shapeless_recipes_ignore_placement() {
        let grid = [
            None,
            s("dye", 1, 15),
            None,
            None,
            s("dye", 1, 1),
            None,
            None,
            None,
            None,
        ];
        assert_eq!(id_of(&craft(3, &grid)), Some(("dye", 2, 9)));
        assert_eq!(
            id_of(&craft(2, &[s("bowl", 1, 0), None, None, s("cactus", 1, 0)])),
            Some(("mushroom_stew", 1, 0))
        );
        assert_eq!(
            id_of(&craft(2, &[s("dye", 1, 3), s("bowl", 1, 0), None, None])),
            Some(("mushroom_stew", 1, 0))
        );
        // One ingredient too many.
        assert_eq!(
            craft(2, &[s("dye", 1, 3), s("bowl", 1, 0), s("bowl", 1, 0), None]),
            None
        );
    }

    #[test]
    fn tools_are_repaired_with_a_bonus() {
        let a = s("iron_pickaxe", 1, 200);
        let b = s("iron_pickaxe", 1, 100);
        // 250 max: (50 + 150) + 12 used up → damage 38.
        assert_eq!(
            id_of(&craft(2, &[a.clone(), None, None, b])),
            Some(("iron_pickaxe", 1, 38))
        );
        // Two stacked items are not repaired.
        let mut big = a.clone().unwrap();
        big.size = 2;
        assert_eq!(craft(2, &[a, None, Some(big), None]), None);
        // Two fresh tools stay fresh.
        assert_eq!(
            id_of(&craft(2, &[s("bow", 1, 0), s("bow", 1, 0), None, None])),
            Some(("bow", 1, 0))
        );
    }

    #[test]
    fn chainmail_takes_the_fire_item() {
        let f = || s("fire", 1, 0);
        let helmet = [f(), f(), f(), f(), None, f(), None, None, None];
        assert_eq!(id_of(&craft(3, &helmet)), Some(("chainmail_helmet", 1, 0)));
    }

    #[test]
    fn carrot_on_a_stick_keeps_the_rod_tag() {
        let mut rod = stack("fishing_rod", 1, 0);
        let mut tag = NbtCompound::new();
        tag.put_int("RepairCost", 3);
        rod.tag = Some(tag.clone());
        let out = craft(2, &[Some(rod), None, None, s("carrot", 1, 0)]).unwrap();
        assert_eq!(out.item.name, "carrot_on_a_stick");
        assert_eq!(out.tag, Some(tag));
    }

    #[test]
    fn leather_armor_is_dyed() {
        // Undyed boots and red dye: the red fleece colour (0.6, 0.2, 0.2).
        let out = craft(2, &[s("leather_boots", 1, 0), s("dye", 1, 1), None, None]).unwrap();
        assert_eq!(out.item.name, "leather_boots");
        assert_eq!(armor_color(&out), (153 << 16) | (51 << 8) | 51);
        // Dyeing again averages with the old colour: yellow (229, 229, 51).
        let again = craft(2, &[Some(out), None, s("dye", 1, 11), None]).unwrap();
        let c = armor_color(&again);
        assert_eq!(((c >> 16) & 255, (c >> 8) & 255, c & 255), (191, 140, 51));
        // Anything else in the grid spoils it.
        assert_eq!(
            craft(
                2,
                &[
                    s("leather_boots", 1, 0),
                    s("dye", 1, 1),
                    s("stick", 1, 0),
                    None
                ]
            ),
            None
        );
    }

    #[test]
    fn fireworks_stars_and_rockets() {
        let star = craft(
            3,
            &[
                s("gunpowder", 1, 0),
                s("dye", 1, 1),
                s("dye", 1, 4),
                s("glowstone_dust", 1, 0),
                s("feather", 1, 0),
                None,
                None,
                None,
                None,
            ],
        )
        .unwrap();
        assert_eq!(star.item.name, "firework_charge");
        let e = star
            .tag
            .as_ref()
            .unwrap()
            .get_compound("Explosion")
            .unwrap();
        assert_eq!(e.get_int_array("Colors"), Some(&[11743532, 2437522][..]));
        assert_eq!(e.get_byte("Type"), Some(4));
        assert_eq!(e.get_bool("Flicker"), Some(true));
        assert_eq!(e.get_byte("Trail"), None);

        let faded = craft(2, &[Some(star.clone()), s("dye", 1, 15), None, None]).unwrap();
        let e = faded
            .tag
            .as_ref()
            .unwrap()
            .get_compound("Explosion")
            .unwrap();
        assert_eq!(e.get_int_array("FadeColors"), Some(&[15790320][..]));

        let rocket = craft(
            3,
            &[
                s("paper", 1, 0),
                s("gunpowder", 1, 0),
                s("gunpowder", 1, 0),
                Some(star),
                None,
                None,
                None,
                None,
                None,
            ],
        )
        .unwrap();
        assert_eq!(rocket.item.name, "fireworks");
        let f = rocket
            .tag
            .as_ref()
            .unwrap()
            .get_compound("Fireworks")
            .unwrap();
        assert_eq!(f.get_byte("Flight"), Some(2));
        assert_eq!(f.get_list("Explosions").map(|l| l.len()), Some(1));
        // A plain rocket has no tag; four gunpowder is too much.
        let plain = craft(2, &[s("paper", 1, 0), s("gunpowder", 1, 0), None, None]).unwrap();
        assert_eq!((plain.item.name, plain.tag), ("fireworks", None));
        let g = || s("gunpowder", 1, 0);
        assert_eq!(
            craft(
                3,
                &[s("paper", 1, 0), g(), g(), g(), g(), None, None, None, None]
            ),
            None
        );
    }

    #[test]
    fn a_cake_gives_its_milk_buckets_back() {
        let m = |n| s("milk_bucket", n, 0);
        let cake = |[a, b, c]: [Option<ItemStack>; 3]| {
            [
                a,
                b,
                c,
                s("sugar", 1, 0),
                s("egg", 1, 0),
                s("sugar", 1, 0),
                s("wheat", 3, 0),
                s("wheat", 1, 0),
                s("wheat", 1, 0),
            ]
        };
        let mut grid = cake([m(1), m(1), m(1)]);
        assert_eq!(id_of(&craft(3, &grid)), Some(("cake", 1, 0)));
        let mut inv = InventoryPlayer::new();
        assert!(consume_grid(&mut grid, &mut inv, false).is_empty());
        assert_eq!(id_of(&inv.main[0]), Some(("bucket", 3, 0)));
        assert!(grid[0].is_none() && grid[3].is_none());
        assert_eq!(id_of(&grid[6]), Some(("wheat", 2, 0)));
        // A full inventory: a bucket stays in its grid slot, or is thrown
        // when the slot still holds something.
        let mut grid = cake([m(1), m(1), m(2)]);
        for slot in inv.main.iter_mut() {
            *slot = s("dirt", 64, 0);
        }
        let thrown = consume_grid(&mut grid, &mut inv, false);
        let names: Vec<_> = thrown.iter().map(|t| t.item.name).collect();
        assert_eq!(names, ["bucket"]);
        assert_eq!(id_of(&grid[0]), Some(("bucket", 1, 0)));
        assert_eq!(id_of(&grid[2]), Some(("milk_bucket", 1, 0)));
    }

    #[test]
    fn books_and_maps_are_copied() {
        let mut book = stack("written_book", 1, 0);
        let mut tag = NbtCompound::new();
        tag.put_string("title", "Notes");
        book.tag = Some(tag);
        let out = craft(
            2,
            &[
                Some(book),
                s("writable_book", 1, 0),
                s("writable_book", 1, 0),
                None,
            ],
        )
        .unwrap();
        assert_eq!((out.item.name, out.size), ("written_book", 3));
        assert_eq!(
            out.tag.as_ref().and_then(|t| t.get_string("title")),
            Some("Notes")
        );
        let map = craft(2, &[s("filled_map", 1, 7), s("map", 1, 0), None, None]);
        assert_eq!(id_of(&map), Some(("filled_map", 2, 7)));
        // Extending needs the map's data, which this world does not have.
        let p = || s("paper", 1, 0);
        let grid = [
            p(),
            p(),
            p(),
            p(),
            s("filled_map", 1, 7),
            p(),
            p(),
            p(),
            p(),
        ];
        assert_eq!(craft(3, &grid), None);
        struct Scale(i32);
        impl RecipeWorld for Scale {
            fn map_scale(&self, _: i32) -> Option<i32> {
                Some(self.0)
            }
        }
        let g = CraftingGrid::new(3, &grid);
        let out = find_matching_recipe(&g, &Scale(1)).unwrap();
        assert_eq!((out.item.name, out.size, out.damage), ("filled_map", 1, 7));
        assert_eq!(
            out.tag.as_ref().and_then(|t| t.get_bool("map_is_scaling")),
            Some(true)
        );
        assert_eq!(find_matching_recipe(&g, &Scale(4)), None);
    }
}
