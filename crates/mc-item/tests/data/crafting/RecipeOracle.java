import net.minecraft.entity.Entity;
import net.minecraft.entity.player.EntityPlayer;
import net.minecraft.init.Bootstrap;
import net.minecraft.inventory.Container;
import net.minecraft.inventory.IInventory;
import net.minecraft.inventory.InventoryCrafting;
import net.minecraft.item.Item;
import net.minecraft.item.ItemArmor;
import net.minecraft.item.ItemStack;
import net.minecraft.item.crafting.CraftingManager;
import net.minecraft.item.crafting.IRecipe;
import net.minecraft.item.crafting.RecipeBookCloning;
import net.minecraft.item.crafting.RecipeFireworks;
import net.minecraft.item.crafting.RecipesArmorDyes;
import net.minecraft.item.crafting.RecipesMapCloning;
import net.minecraft.item.crafting.RecipesMapExtending;
import net.minecraft.item.crafting.ShapedRecipes;
import net.minecraft.item.crafting.ShapelessRecipes;
import net.minecraft.nbt.CompressedStreamTools;
import net.minecraft.nbt.NBTTagCompound;
import net.minecraft.nbt.NBTTagList;
import net.minecraft.nbt.NBTTagString;
import net.minecraft.world.World;
import net.minecraft.world.WorldSavedData;
import net.minecraft.world.WorldSettings;
import net.minecraft.world.chunk.IChunkProvider;
import net.minecraft.world.storage.MapData;

import java.io.ByteArrayOutputStream;
import java.io.DataOutputStream;
import java.io.FileOutputStream;
import java.io.OutputStreamWriter;
import java.io.PrintWriter;
import java.lang.reflect.Field;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashSet;
import java.util.List;
import java.util.Random;

/**
 * Test oracle for crates/mc-item/src/crafting.rs: dumps
 * CraftingManager.getRecipeList() and what findMatchingRecipe returns for
 * thousands of crafting grids. See README.md for the format.
 */
public class RecipeOracle {
    static final int WILD = 32767;
    static final float[] FILLS = {0.15F, 0.4F, 0.7F, 1.0F};
    static final Random rnd = new Random(1234);
    static final HashSet<String> seen = new HashSet<String>();
    static PrintWriter out;
    static int errors;

    /** The map data RecipesMapExtending reads: map_<n> has scale n % 6
     *  below 60 and does not exist from 60 on. Never constructed (the
     *  constructor would build a whole world): allocated through Unsafe. */
    static class MapWorld extends World {
        MapWorld() { super(null, null, (WorldSettings) null, null, null); }
        protected IChunkProvider createChunkProvider() { return null; }
        public Entity getEntityByID(int id) { return null; }
        protected int func_152379_p() { return 0; }
        public WorldSavedData loadItemData(Class c, String name) {
            int id = Integer.parseInt(name.substring(4));
            if (id >= 60) return null;
            MapData d = new MapData(name);
            d.scale = (byte) (id % 6);
            return d;
        }
    }

    static World world;

    static final Container NO_CONTAINER = new Container() {
        public boolean canInteractWith(EntityPlayer p) { return true; }
        public void onCraftMatrixChanged(IInventory i) {}
    };

    static Object field(Object o, Class<?> c, String name) throws Exception {
        Field f = c.getDeclaredField(name);
        f.setAccessible(true);
        return f.get(o);
    }

    static String hex(NBTTagCompound tag) throws Exception {
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        CompressedStreamTools.write(tag, new DataOutputStream(bytes));
        StringBuilder sb = new StringBuilder();
        for (byte b : bytes.toByteArray()) sb.append(String.format("%02x", b & 255));
        return sb.toString();
    }

    static String stack(ItemStack s) throws Exception {
        String t = Item.getIdFromItem(s.getItem()) + ":" + s.getItemDamage() + ":" + s.stackSize;
        return s.hasTagCompound() ? t + ":" + hex(s.getTagCompound()) : t;
    }

    static String cell(ItemStack s) {
        return s == null ? "-" : Item.getIdFromItem(s.getItem()) + ":" + s.getItemDamage();
    }

    static ItemStack make(int id, int damage) {
        return new ItemStack(Item.getItemById(id), 1, damage);
    }

    static ItemStack make(Item item, int damage) {
        return new ItemStack(item, 1, damage);
    }

    static Item item(String name) {
        Item i = (Item) Item.itemRegistry.getObject(name);
        if (i == null) throw new IllegalArgumentException(name);
        return i;
    }

    /** One G line: the grid as it is, then findMatchingRecipe on a copy. */
    static void emit(int w, ItemStack[] g) throws Exception {
        StringBuilder sb = new StringBuilder("G ").append(w);
        for (ItemStack s : g) sb.append(' ').append(s == null ? "-" : stack(s));
        String key = sb.toString();
        if (!seen.add(key)) return;
        InventoryCrafting inv = new InventoryCrafting(NO_CONTAINER, w, g.length / w);
        for (int i = 0; i < g.length; ++i) inv.setInventorySlotContents(i, g[i] == null ? null : g[i].copy());
        String res;
        try {
            ItemStack r = CraftingManager.getInstance().findMatchingRecipe(inv, world);
            res = r == null ? "-" : stack(r);
        } catch (RuntimeException e) {
            res = "ERR";
            ++errors;
        }
        out.println(key + " = " + res);
    }

    /** findMatchingRecipe on a copy of a 3×3 grid, null when it throws. */
    static ItemStack craft(ItemStack[] g) {
        InventoryCrafting inv = new InventoryCrafting(NO_CONTAINER, 3, 3);
        for (int i = 0; i < 9; ++i) inv.setInventorySlotContents(i, g[i] == null ? null : g[i].copy());
        try {
            return CraftingManager.getInstance().findMatchingRecipe(inv, world);
        } catch (RuntimeException e) {
            return null;
        }
    }

    /** Stacks dropped into random free slots of a w×w grid (null when they
     *  do not fit). */
    static ItemStack[] scatter(int w, List<ItemStack> stacks) {
        if (stacks.size() > w * w) return null;
        ItemStack[] g = new ItemStack[w * w];
        List<Integer> free = new ArrayList<Integer>();
        for (int i = 0; i < g.length; ++i) free.add(i);
        Collections.shuffle(free, rnd);
        for (int i = 0; i < stacks.size(); ++i) g[free.get(i)] = stacks.get(i);
        return g;
    }

    static void emitScattered(List<ItemStack> stacks) throws Exception {
        ItemStack[] g = scatter(3, stacks);
        if (g != null) emit(3, g);
        g = scatter(2, stacks);
        if (g != null) emit(2, g);
    }

    static int variant(int damage) {
        return damage == WILD ? (rnd.nextInt(3) == 0 ? 0 : rnd.nextInt(16)) : damage;
    }

    /** The pattern of a shaped recipe at (ox, oy) of a w×w grid. */
    static ItemStack[] place(int gw, int w, int h, ItemStack[] items, int ox, int oy, boolean mirrored) {
        ItemStack[] g = new ItemStack[gw * gw];
        for (int x = 0; x < w; ++x)
            for (int y = 0; y < h; ++y) {
                ItemStack want = items[mirrored ? w - x - 1 + y * w : x + y * w];
                if (want != null) g[ox + x + (oy + y) * gw] = make(want.getItem(), variant(want.getItemDamage()));
            }
        return g;
    }

    static ItemStack randomStack(List<int[]> pool) {
        int[] p = pool.get(rnd.nextInt(pool.size()));
        return make(p[0], variant(p[1]));
    }

    /** A copy of the grid with one change: a cell taken out, a cell's
     *  damage changed, a cell replaced by something from the pool, or a
     *  stack doubled. */
    static ItemStack[] perturb(ItemStack[] g, List<int[]> pool) {
        ItemStack[] p = new ItemStack[g.length];
        List<Integer> full = new ArrayList<Integer>();
        for (int i = 0; i < g.length; ++i) {
            p[i] = g[i] == null ? null : g[i].copy();
            if (g[i] != null) full.add(i);
        }
        int i = full.isEmpty() ? 0 : full.get(rnd.nextInt(full.size()));
        switch (rnd.nextInt(4)) {
            case 0: p[i] = null; break;
            case 1: if (p[i] != null) p[i].setItemDamage(rnd.nextInt(16)); break;
            case 2: p[rnd.nextInt(p.length)] = randomStack(pool); break;
            default: if (p[i] != null) p[i].stackSize = 2; break;
        }
        return p;
    }

    public static void main(String[] args) throws Exception {
        Bootstrap.func_151354_b();
        Field uf = sun.misc.Unsafe.class.getDeclaredField("theUnsafe");
        uf.setAccessible(true);
        world = (World) ((sun.misc.Unsafe) uf.get(null)).allocateInstance(MapWorld.class);
        world.isClient = true;
        out = new PrintWriter(new OutputStreamWriter(new FileOutputStream(args[0]), "UTF-8"));

        // The recipe list, in order.
        List<?> recipes = CraftingManager.getInstance().getRecipeList();
        List<int[]> pool = new ArrayList<int[]>();
        HashSet<String> inPool = new HashSet<String>();
        List<Object[]> shaped = new ArrayList<Object[]>();
        List<ItemStack[]> shapeless = new ArrayList<ItemStack[]>();
        for (int i = 0; i < recipes.size(); ++i) {
            IRecipe r = (IRecipe) recipes.get(i);
            StringBuilder sb = new StringBuilder("R ").append(i).append(' ').append(r.getRecipeSize()).append(' ');
            ItemStack[] cells = null;
            if (r instanceof ShapedRecipes) {
                int w = (Integer) field(r, ShapedRecipes.class, "recipeWidth");
                int h = (Integer) field(r, ShapedRecipes.class, "recipeHeight");
                cells = (ItemStack[]) field(r, ShapedRecipes.class, "recipeItems");
                boolean copy = (Boolean) field(r, ShapedRecipes.class, "field_92101_f");
                ItemStack o = (ItemStack) field(r, ShapedRecipes.class, "recipeOutput");
                sb.append(r instanceof RecipesMapExtending ? "X " : "S ").append(w).append(' ').append(h).append(' ')
                        .append(copy ? 1 : 0).append(' ').append(stack(o)).append(' ');
                for (int k = 0; k < cells.length; ++k) sb.append(k == 0 ? "" : ",").append(cell(cells[k]));
                shaped.add(new Object[] {w, h, cells});
            } else if (r instanceof ShapelessRecipes) {
                ItemStack o = (ItemStack) field(r, ShapelessRecipes.class, "recipeOutput");
                List<?> items = (List<?>) field(r, ShapelessRecipes.class, "recipeItems");
                cells = items.toArray(new ItemStack[0]);
                sb.append("L ").append(stack(o)).append(' ');
                for (int k = 0; k < cells.length; ++k) sb.append(k == 0 ? "" : ",").append(cell(cells[k]));
                shapeless.add(cells);
            } else if (r instanceof RecipesArmorDyes) {
                sb.append("ArmorDyes");
            } else if (r instanceof RecipeBookCloning) {
                sb.append("BookCloning");
            } else if (r instanceof RecipesMapCloning) {
                sb.append("MapCloning");
            } else if (r instanceof RecipeFireworks) {
                sb.append("Fireworks");
            } else {
                throw new IllegalStateException("unknown recipe " + r.getClass());
            }
            out.println(sb);
            if (cells != null)
                for (ItemStack c : cells)
                    if (c != null && inPool.add(cell(c)))
                        pool.add(new int[] {Item.getIdFromItem(c.getItem()), c.getItemDamage()});
        }
        // Things no recipe takes.
        for (String n : new String[] {"dirt", "stone", "rotten_flesh", "bone", "iron_sword", "leather_helmet", "egg", "filled_map", "written_book"})
            pool.add(new int[] {Item.getIdFromItem(item(n)), 0});

        // Every shaped recipe at a few places, mirrored or not, in both
        // grids, and every shapeless one in order, reversed and shuffled.
        List<Object[]> canonical = new ArrayList<Object[]>();
        for (Object[] s : shaped) {
            int w = (Integer) s[0], h = (Integer) s[1];
            ItemStack[] items = (ItemStack[]) s[2];
            canonical.add(new Object[] {3, place(3, w, h, items, 0, 0, false)});
            canonical.add(new Object[] {3, place(3, w, h, items, 3 - w, 3 - h, true)});
            canonical.add(new Object[] {3, place(3, w, h, items, rnd.nextInt(4 - w), rnd.nextInt(4 - h), rnd.nextBoolean())});
            if (w <= 2 && h <= 2) {
                canonical.add(new Object[] {2, place(2, w, h, items, 0, 0, false)});
                canonical.add(new Object[] {2, place(2, w, h, items, 2 - w, 2 - h, true)});
            }
        }
        for (ItemStack[] items : shapeless) {
            List<ItemStack> list = new ArrayList<ItemStack>();
            for (ItemStack c : items) list.add(make(c.getItem(), variant(c.getItemDamage())));
            for (int gw = 2; gw <= 3; ++gw) {
                if (list.size() > gw * gw) continue;
                ItemStack[] g = new ItemStack[gw * gw];
                ItemStack[] r = new ItemStack[gw * gw];
                for (int k = 0; k < list.size(); ++k) {
                    g[k] = list.get(k).copy();
                    r[gw * gw - 1 - k] = list.get(k).copy();
                }
                canonical.add(new Object[] {gw, g});
                canonical.add(new Object[] {gw, r});
                List<ItemStack> copies = new ArrayList<ItemStack>();
                for (ItemStack c : list) copies.add(c.copy());
                canonical.add(new Object[] {gw, scatter(gw, copies)});
            }
        }
        for (Object[] c : canonical) emit((Integer) c[0], (ItemStack[]) c[1]);
        for (Object[] c : canonical)
            for (int k = 0; k < 2; ++k) emit((Integer) c[0], perturb((ItemStack[]) c[1], pool));

        // Random grids.
        for (int k = 0; k < 2000; ++k) {
            int gw = k % 3 == 0 ? 2 : 3;
            float fill = FILLS[rnd.nextInt(FILLS.length)];
            ItemStack[] g = new ItemStack[gw * gw];
            for (int i = 0; i < g.length; ++i) if (rnd.nextFloat() < fill) g[i] = randomStack(pool);
            emit(gw, g);
        }

        // Repairs: two damaged tools of a kind, and the cases that are not.
        List<Item> damageable = new ArrayList<Item>();
        for (int id = 256; id < 4096; ++id) {
            Item it = Item.getItemById(id);
            if (it != null && it.isDamageable()) damageable.add(it);
        }
        for (Item it : damageable) {
            int max = it.getMaxDamage();
            for (int k = 0; k < 4; ++k) {
                List<ItemStack> two = new ArrayList<ItemStack>();
                two.add(make(it, rnd.nextInt(max + 1)));
                two.add(make(it, k == 0 ? max : rnd.nextInt(max + 1)));
                if (k == 1) two.get(0).stackSize = 2;
                if (k == 2) two.add(make(it, 0));
                if (k == 3) two.set(1, make(damageable.get(rnd.nextInt(damageable.size())), 0));
                emitScattered(two);
            }
        }
        for (String n : new String[] {"stick", "planks", "dye", "shears", "bow"}) {
            List<ItemStack> two = new ArrayList<ItemStack>();
            two.add(make(item(n), 0));
            two.add(make(item(n), 0));
            emitScattered(two);
        }

        // Leather armour and dyes.
        String[] leather = {"leather_helmet", "leather_chestplate", "leather_leggings", "leather_boots"};
        for (int k = 0; k < 240; ++k) {
            ItemArmor armor = (ItemArmor) item(leather[k % 4]);
            List<ItemStack> l = new ArrayList<ItemStack>();
            ItemStack a = make(armor, rnd.nextInt(10));
            switch (rnd.nextInt(5)) {
                case 0: case 1: armor.func_82813_b(a, rnd.nextInt(0x1000000)); break;
                case 2: a.setStackDisplayName("Hat " + k); break;
                default: break;
            }
            l.add(a);
            int dyes = k % 37 == 0 ? 0 : 1 + rnd.nextInt(8);
            for (int d = 0; d < dyes; ++d) l.add(make(item("dye"), rnd.nextInt(k % 50 == 1 ? 20 : 16)));
            switch (k % 11) {
                case 0: l.add(make(item("leather_boots"), 0)); break;
                case 1: l.add(make(item("stick"), 0)); break;
                case 2: l.set(0, make(item("iron_helmet"), 0)); break;
                case 3: l.remove(0); break;
                default: break;
            }
            Collections.shuffle(l, rnd);
            emitScattered(l);
        }

        // Fireworks: stars, faded stars and rockets.
        List<ItemStack> stars = new ArrayList<ItemStack>();
        String[] shapes = {"fire_charge", "feather", "gold_nugget", "skull"};
        for (int k = 0; k < 300; ++k) {
            List<ItemStack> l = new ArrayList<ItemStack>();
            int gunpowder = k % 13 == 0 ? 2 : k % 17 == 0 ? 0 : 1;
            for (int g = 0; g < gunpowder; ++g) l.add(make(item("gunpowder"), 0));
            int dyes = k % 19 == 0 ? 0 : 1 + rnd.nextInt(5);
            for (int d = 0; d < dyes; ++d) l.add(make(item("dye"), rnd.nextInt(16)));
            int shape = rnd.nextInt(k % 23 == 0 ? 3 : 2);
            for (int s = 0; s < shape; ++s) l.add(make(item(shapes[rnd.nextInt(4)]), rnd.nextInt(5)));
            if (rnd.nextBoolean()) l.add(make(item("glowstone_dust"), 0));
            if (rnd.nextBoolean()) l.add(make(item("diamond"), 0));
            if (k % 29 == 0) l.add(make(item("paper"), 0));
            if (k % 31 == 0) l.add(make(item("stick"), 0));
            Collections.shuffle(l, rnd);
            ItemStack[] g = scatter(3, l);
            if (g == null) continue;
            emit(3, g);
            ItemStack r = craft(g);
            if (r != null && r.getItem() == item("firework_charge")) stars.add(r);
        }
        ItemStack plainStar = make(item("firework_charge"), 0);
        // A tagged star without an explosion (an Explosion of another type
        // makes getCompoundTag throw).
        ItemStack oddStar = make(item("firework_charge"), 0);
        oddStar.setStackDisplayName("Odd star");
        for (int k = 0; k < 200; ++k) {
            List<ItemStack> l = new ArrayList<ItemStack>();
            ItemStack star = k % 10 == 0 ? plainStar.copy() : k % 10 == 1 ? oddStar.copy() : stars.get(rnd.nextInt(stars.size())).copy();
            l.add(star);
            int dyes = k % 21 == 0 ? 0 : 1 + rnd.nextInt(8);
            for (int d = 0; d < dyes; ++d) l.add(make(item("dye"), rnd.nextInt(16)));
            if (k % 7 == 0) l.add(make(item("glowstone_dust"), 0));
            if (k % 9 == 0) l.add(stars.get(0).copy());
            Collections.shuffle(l, rnd);
            emitScattered(l);
            if (k % 3 == 0) {
                // Faded stars feed the rockets too.
                ItemStack[] g = scatter(3, l);
                if (g == null) continue;
                ItemStack r = craft(g);
                if (r != null) stars.add(r);
            }
        }
        for (int k = 0; k < 250; ++k) {
            List<ItemStack> l = new ArrayList<ItemStack>();
            int paper = k % 15 == 0 ? 2 : k % 16 == 0 ? 0 : 1;
            for (int p = 0; p < paper; ++p) l.add(make(item("paper"), 0));
            int gunpowder = k % 11 == 0 ? 4 : k % 12 == 0 ? 0 : 1 + rnd.nextInt(3);
            for (int g = 0; g < gunpowder; ++g) l.add(make(item("gunpowder"), 0));
            int n = rnd.nextInt(4);
            for (int s = 0; s < n; ++s)
                l.add(k % 8 == 0 ? plainStar.copy() : k % 8 == 1 ? oddStar.copy() : stars.get(rnd.nextInt(stars.size())).copy());
            if (k % 13 == 0) l.add(make(item("dye"), 1));
            if (k % 14 == 0) l.add(make(item("diamond"), 0));
            Collections.shuffle(l, rnd);
            emitScattered(l);
        }
        // Dyes past the 16 colours (vanilla throws: ERR lines).
        for (int k = 0; k < 2; ++k) {
            List<ItemStack> l = new ArrayList<ItemStack>();
            l.add(make(item("gunpowder"), 0));
            l.add(make(item("dye"), 16 + k));
            emit(3, scatter(3, l));
        }

        // Written books and their copies.
        for (int k = 0; k < 60; ++k) {
            List<ItemStack> l = new ArrayList<ItemStack>();
            ItemStack book = make(item("written_book"), 0);
            if (k % 12 != 0) {
                NBTTagCompound t = new NBTTagCompound();
                t.setString("author", "Author" + k);
                t.setString("title", "Title " + k);
                NBTTagList pages = new NBTTagList();
                for (int p = 0; p <= k % 4; ++p) pages.appendTag(new NBTTagString("page " + p + " of " + k));
                t.setTag("pages", pages);
                book.setTagCompound(t);
                if (k % 3 == 0) book.setStackDisplayName("Renamed " + k);
            }
            l.add(book);
            int copies = k % 17 == 0 ? 0 : 1 + rnd.nextInt(8);
            for (int c = 0; c < copies; ++c) l.add(make(item("writable_book"), 0));
            if (k % 10 == 5) l.add(book.copy());
            if (k % 10 == 7) l.add(make(item("book"), 0));
            Collections.shuffle(l, rnd);
            emitScattered(l);
        }

        // Maps: copies and zooming out.
        for (int k = 0; k < 80; ++k) {
            List<ItemStack> l = new ArrayList<ItemStack>();
            ItemStack map = make(item("filled_map"), rnd.nextInt(70));
            if (k % 4 == 0) map.setStackDisplayName("Map " + k);
            l.add(map);
            int copies = k % 19 == 0 ? 0 : 1 + rnd.nextInt(8);
            for (int c = 0; c < copies; ++c) l.add(make(item("map"), 0));
            if (k % 10 == 5) l.add(map.copy());
            if (k % 10 == 7) l.add(make(item("paper"), 0));
            Collections.shuffle(l, rnd);
            emitScattered(l);
        }
        for (int d = 0; d < 70; ++d) {
            ItemStack[] g = new ItemStack[9];
            for (int i = 0; i < 9; ++i) g[i] = make(item("paper"), 0);
            g[4] = make(item("filled_map"), d);
            if (d % 5 == 0) g[4].setStackDisplayName("Zoomed " + d);
            if (d % 7 == 3) g[4].stackSize = 3;
            if (d % 11 == 1) g[rnd.nextInt(9)] = make(item("map"), 0);
            if (d % 13 == 2) g[0] = null;
            emit(3, g);
        }

        out.close();
        System.out.println(recipes.size() + " recipes, " + seen.size() + " grids, " + errors + " ERR");
    }
}
