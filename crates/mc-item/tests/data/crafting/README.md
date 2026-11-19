# Crafting oracle fixture

`recipes.txt.gz` holds the vanilla 1.7.10 recipe list and the results of
`CraftingManager.findMatchingRecipe` for 6845 crafting grids, used by
`tests/crafting_oracle.rs` to check `src/crafting.rs`. The JDK is only a
test oracle; nothing at runtime needs Java.

It was produced by `RecipeOracle.java`, compiled against the CheatBreaker
production jar (which contains the vanilla classes) plus the 1.7.10
libraries, the classpath `tools/mpserver/mpenv.bat` builds (`MP_LIBCP`):

```
javac -cp <classpath> -d . RecipeOracle.java
java -cp <classpath>;. RecipeOracle recipes.txt
gzip -9 recipes.txt
```

The output is deterministic (`Random(1234)`). Lines:

* `R <index> <getRecipeSize> <kind> ...`, the list in order. Kinds:
  `S <w> <h> <copyTag> <output> <cells>` for `ShapedRecipes`, `X` (same
  fields) for `RecipesMapExtending`, `L <output> <ingredients>` for
  `ShapelessRecipes`, and `ArmorDyes`, `BookCloning`, `MapCloning`,
  `Fireworks` for the special recipes. Cells are `id:damage` (`32767` for
  any) or `-`, comma separated.
* `G <width> <slots> = <result>`: a 2×2 or 3×3 grid, slot by slot, and
  what `findMatchingRecipe` returns for it. A stack is
  `id:damage:size[:tag]`, the tag being the hex of
  `CompressedStreamTools.write`; an empty slot or no result is `-`, and
  `ERR` marks a grid where vanilla throws.

The grids: every shaped recipe at its corner, mirrored at the far corner
and at a random place in both grid sizes; every shapeless recipe in order,
reversed and scattered; two random one-cell changes of each of those;
2000 random grids from the recipes' ingredients; tool repairs; leather
armour dyeing; firework stars, star fades and rockets; book and map
cloning; and map extending. `RecipesMapExtending` reads a world whose
`map_<n>` has scale `n % 6` below 60 and does not exist from 60 on (an
`Unsafe`-allocated `World` subclass with `isClient` set, so
`ItemMap.getMapData` never makes a new map); the test's `RecipeWorld` does
the same.
