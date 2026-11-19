//! `mc_item::crafting` against `CraftingManager` itself: the recipe list in
//! order, and what `findMatchingRecipe` returns for thousands of crafting
//! grids, both dumped by `tests/data/crafting/RecipeOracle.java` (see the
//! README next to it).

use flate2::read::GzDecoder;
use mc_item::crafting::{
    CraftingGrid, Ingredient, Recipe, RecipeWorld, ShapedRecipe, find_matching_recipe, recipes,
};
use mc_item::{ItemStack, item_by_id};
use mc_nbt::{NbtCompound, NbtSizeTracker, NbtTag};
use std::io::Read;

const FIXTURE: &[u8] = include_bytes!("data/crafting/recipes.txt.gz");

/// The oracle's world: `map_<n>` has scale `n % 6` below 60 and does not
/// exist from 60 on.
struct OracleMaps;

impl RecipeWorld for OracleMaps {
    fn map_scale(&self, map_id: i32) -> Option<i32> {
        (0..60).contains(&map_id).then_some(map_id % 6)
    }
}

fn fixture() -> String {
    let mut text = String::new();
    GzDecoder::new(FIXTURE)
        .read_to_string(&mut text)
        .expect("the fixture is gzipped text");
    text
}

/// A root compound written by `CompressedStreamTools.write`, in hex.
fn parse_tag(hex: &str) -> NbtCompound {
    let bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex"))
        .collect();
    mc_nbt::read_root(&mut &bytes[..], &mut NbtSizeTracker::unlimited()).expect("a root compound")
}

/// `id:damage:size[:tag]`
fn parse_stack(s: &str) -> ItemStack {
    let mut parts = s.split(':');
    let mut num = || {
        parts
            .next()
            .expect("stack field")
            .parse::<i32>()
            .expect("number")
    };
    let (id, damage, size) = (num(), num(), num());
    let item = item_by_id(id as u16).unwrap_or_else(|| panic!("item {id} is not registered"));
    let mut stack = ItemStack::new(item, size, damage);
    stack.tag = s.splitn(4, ':').nth(3).map(parse_tag);
    stack
}

/// `id:damage` or `-`
fn parse_cell(s: &str) -> Option<Ingredient> {
    if s == "-" {
        return None;
    }
    let (id, damage) = s.split_once(':').expect("id:damage");
    Some(Ingredient {
        item: id.parse().expect("id"),
        damage: damage.parse().expect("damage"),
    })
}

/// NBT equality ignoring the order of compound keys (vanilla keeps them in
/// a `HashMap`).
fn tag_eq(a: &NbtTag, b: &NbtTag) -> bool {
    match (a, b) {
        (NbtTag::Compound(a), NbtTag::Compound(b)) => compound_eq(a, b),
        (NbtTag::List(a), NbtTag::List(b)) => {
            a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| tag_eq(x, y))
        }
        _ => a == b,
    }
}

fn compound_eq(a: &NbtCompound, b: &NbtCompound) -> bool {
    a.len() == b.len()
        && a.iter()
            .all(|(k, v)| b.get(k).is_some_and(|w| tag_eq(v, w)))
}

fn stacks_eq(a: &ItemStack, b: &ItemStack) -> bool {
    a.item.id == b.item.id
        && a.damage == b.damage
        && a.size == b.size
        && match (&a.tag, &b.tag) {
            (None, None) => true,
            (Some(x), Some(y)) => compound_eq(x, y),
            _ => false,
        }
}

fn show(s: &Option<ItemStack>) -> String {
    match s {
        None => "-".into(),
        Some(s) => format!(
            "{}:{}:{} ({}) {:?}",
            s.item.id, s.damage, s.size, s.item.name, s.tag
        ),
    }
}

fn check_shaped(line: &str, r: &ShapedRecipe, f: &[&str]) {
    let want: Vec<usize> = f[..2].iter().map(|n| n.parse().unwrap()).collect();
    assert_eq!([r.width, r.height], [want[0], want[1]], "{line}");
    assert_eq!(r.copy_tag, f[2] == "1", "{line}");
    assert!(
        stacks_eq(&r.output, &parse_stack(f[3])),
        "{line}: output {:?}",
        show(&Some(r.output.clone()))
    );
    let cells: Vec<Option<Ingredient>> = f[4].split(',').map(parse_cell).collect();
    assert_eq!(r.items, cells, "{line}");
}

#[test]
fn the_recipe_list_is_vanillas() {
    let text = fixture();
    let list = recipes();
    let mut n = 0;
    for line in text.lines().filter(|l| l.starts_with("R ")) {
        let f: Vec<&str> = line.split(' ').collect();
        let i: usize = f[1].parse().unwrap();
        assert_eq!(i, n, "recipes are listed in order");
        n += 1;
        let r = list
            .get(i)
            .unwrap_or_else(|| panic!("{line}: the Rust list has only {} recipes", list.len()));
        assert_eq!(r.size().to_string(), f[2], "{line}: getRecipeSize");
        match (f[3], r) {
            ("S", Recipe::Shaped(r)) | ("X", Recipe::MapExtending(r)) => {
                check_shaped(line, r, &f[4..])
            }
            ("L", Recipe::Shapeless(r)) => {
                assert!(
                    stacks_eq(&r.output, &parse_stack(f[4])),
                    "{line}: output {}",
                    show(&Some(r.output.clone()))
                );
                let items: Vec<Ingredient> = f[5]
                    .split(',')
                    .map(|c| parse_cell(c).expect("an ingredient"))
                    .collect();
                assert_eq!(r.items, items, "{line}");
            }
            ("ArmorDyes", Recipe::ArmorDyes)
            | ("BookCloning", Recipe::BookCloning)
            | ("MapCloning", Recipe::MapCloning)
            | ("Fireworks", Recipe::Fireworks) => {}
            (kind, r) => panic!("{line}: vanilla has {kind}, Rust has {r:?}"),
        }
    }
    assert_eq!(n, list.len(), "as many recipes as vanilla");
}

#[test]
fn grids_craft_what_vanilla_crafts() {
    let text = fixture();
    let (mut checked, mut crafted, mut vanilla_throws) = (0, 0, 0);
    let mut failures = Vec::new();
    for line in text.lines().filter(|l| l.starts_with("G ")) {
        let (grid, want) = line
            .split_once(" = ")
            .expect("G <width> <slots> = <result>");
        let mut f = grid.split(' ').skip(1);
        let width: usize = f.next().unwrap().parse().unwrap();
        let slots: Vec<Option<ItemStack>> = f.map(|s| (s != "-").then(|| parse_stack(s))).collect();
        let got = find_matching_recipe(&CraftingGrid::new(width, &slots), &OracleMaps);
        if want == "ERR" {
            // Vanilla throws here (a dye past the 16 colours, a written book
            // without a tag); the port answers instead of crashing.
            vanilla_throws += 1;
            continue;
        }
        checked += 1;
        let want = (want != "-").then(|| parse_stack(want));
        crafted += usize::from(want.is_some());
        let same = match (&got, &want) {
            (None, None) => true,
            (Some(a), Some(b)) => stacks_eq(a, b),
            _ => false,
        };
        if !same {
            failures.push(format!(
                "{line}\n    vanilla {}\n    rust    {}",
                show(&want),
                show(&got)
            ));
        }
    }
    assert!(
        checked > 6000 && crafted > 2500,
        "{checked} grids, {crafted} crafted"
    );
    assert!(
        vanilla_throws < 10,
        "{vanilla_throws} grids where vanilla throws"
    );
    assert!(
        failures.is_empty(),
        "{} of {checked} grids differ:\n{}",
        failures.len(),
        failures[..failures.len().min(25)].join("\n")
    );
}
