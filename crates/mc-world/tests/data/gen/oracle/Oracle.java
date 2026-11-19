import net.minecraft.block.Block;
import net.minecraft.entity.Entity;
import net.minecraft.init.Bootstrap;
import net.minecraft.profiler.Profiler;
import net.minecraft.world.World;
import net.minecraft.world.WorldProvider;
import net.minecraft.world.WorldSettings;
import net.minecraft.world.WorldType;
import net.minecraft.world.chunk.Chunk;
import net.minecraft.world.chunk.IChunkProvider;
import net.minecraft.world.chunk.storage.ExtendedBlockStorage;
import net.minecraft.world.gen.ChunkProviderGenerate;
import net.minecraft.world.gen.layer.GenLayer;
import net.minecraft.world.storage.SaveHandlerMP;

import net.minecraft.item.Item;
import net.minecraft.item.ItemStack;
import net.minecraft.nbt.NBTTagCompound;
import net.minecraft.nbt.NBTTagList;
import net.minecraft.tileentity.TileEntity;
import net.minecraft.tileentity.TileEntityChest;
import net.minecraft.tileentity.TileEntityMobSpawner;
import net.minecraft.block.material.Material;

import java.io.DataOutputStream;
import java.io.FileOutputStream;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;

/** Test oracle: dumps vanilla 1.7.10 generator output for the Rust tests. */
public class Oracle {
    static World world(long seed, WorldType type, boolean structures) {
        WorldSettings s = new WorldSettings(seed, WorldSettings.GameType.SURVIVAL, structures, false, type);
        return new World(new SaveHandlerMP(), "oracle", s, WorldProvider.getProviderForDimension(0), new Profiler()) {
            protected IChunkProvider createChunkProvider() {
                return new ChunkProviderGenerate(this, this.getSeed(), false) {
                    public boolean chunkExists(int x, int z) { return false; }
                };
            }
            public Entity getEntityByID(int id) { return null; }
            protected int func_152379_p() { return 0; }
        };
    }

    /** A world for population: every chunk exists (generated on demand and
     *  cached, never populated by itself), lighting is not propagated past
     *  the chunk, scheduled ticks behave like WorldServer's and entities are
     *  dropped. */
    static class PopWorld extends World {
        final List<int[]> pending = new ArrayList<int[]>();
        final HashSet<List<Integer>> pendingSet = new HashSet<List<Integer>>();
        PopWorld(long seed, WorldType type) {
            super(new SaveHandlerMP(), "oracle", new WorldSettings(seed, WorldSettings.GameType.SURVIVAL, false, false, type),
                    WorldProvider.getProviderForDimension(0), new QuietProfiler());
        }
        protected IChunkProvider createChunkProvider() {
            return new ChunkProviderGenerate(this, this.getSeed(), false) {
                final HashMap<Long, Chunk> cache = new HashMap<Long, Chunk>();
                // The chunk being generated doesn't exist yet: MapGenCaves
                // asks for its biome, which must come from the biome layers.
                final HashSet<Long> generating = new HashSet<Long>();
                public boolean chunkExists(int x, int z) { return !generating.contains(((long) x << 32) ^ (z & 0xffffffffL)); }
                public Chunk loadChunk(int x, int z) { return provideChunk(x, z); }
                public Chunk provideChunk(int x, int z) {
                    long k = ((long) x << 32) ^ (z & 0xffffffffL);
                    Chunk c = cache.get(k);
                    if (c == null) {
                        generating.add(k);
                        c = super.provideChunk(x, z);
                        generating.remove(k);
                        cache.put(k, c);
                    }
                    return c;
                }
            };
        }
        public Entity getEntityByID(int id) { return null; }
        protected int func_152379_p() { return 0; }
        public boolean updateLightByType(net.minecraft.world.EnumSkyBlock t, int x, int y, int z) { return false; }
        public boolean spawnEntityInWorld(Entity e) { return false; }
        public void scheduleBlockUpdate(int x, int y, int z, Block b, int d) { func_147454_a(x, y, z, b, d, 0); }
        /** WorldServer.func_147454_a */
        public void func_147454_a(int x, int y, int z, Block b, int d, int prio) {
            if (this.scheduledUpdatesAreImmediate && b.getMaterial() != Material.air) {
                if (b.func_149698_L()) {
                    if (this.checkChunksExist(x - 8, y - 8, z - 8, x + 8, y + 8, z + 8)) {
                        Block now = this.getBlock(x, y, z);
                        if (now.getMaterial() != Material.air && now == b) now.updateTick(this, x, y, z, this.rand);
                    }
                    return;
                }
                d = 1;
            }
            if (this.blockExists(x, y, z) && b.getMaterial() != Material.air) {
                List<Integer> key = java.util.Arrays.asList(x, y, z, Block.getIdFromBlock(b));
                if (pendingSet.add(key)) pending.add(new int[] { x, y, z, Block.getIdFromBlock(b), d });
            }
        }
    }

    /** CheatBreaker's profiler hooks need LWJGL; population doesn't. */
    static class QuietProfiler extends Profiler {
        public void startSection(String s) {}
        public void endSection() {}
        public void endStartSection(String s) {}
    }

    static void dumpChunk(DataOutputStream out, Chunk c) throws Exception {
        for (int y = 0; y < 256; y++)
            for (int zz = 0; zz < 16; zz++)
                for (int xx = 0; xx < 16; xx++) {
                    out.writeShort(Block.getIdFromBlock(c.func_150810_a(xx, y, zz)));
                    out.writeByte(c.getBlockMetadata(xx, y, zz));
                }
        List<TileEntity> tes = new ArrayList<TileEntity>();
        for (Object o : c.chunkTileEntityMap.values()) tes.add((TileEntity) o);
        out.writeInt(tes.size());
        for (TileEntity t : tes) {
            out.writeInt(t.field_145851_c);
            out.writeInt(t.field_145848_d);
            out.writeInt(t.field_145849_e);
            if (t instanceof TileEntityChest) {
                out.writeUTF("Chest");
                TileEntityChest ch = (TileEntityChest) t;
                int n = 0;
                for (int i = 0; i < 27; i++) if (ch.getStackInSlot(i) != null) n++;
                out.writeInt(n);
                for (int i = 0; i < 27; i++) {
                    ItemStack st = ch.getStackInSlot(i);
                    if (st == null) continue;
                    out.writeByte(i);
                    out.writeShort(Item.getIdFromItem(st.getItem()));
                    out.writeByte(st.stackSize);
                    out.writeShort(st.getItemDamage());
                    NBTTagList l = st.hasTagCompound() ? st.getTagCompound().getTagList("StoredEnchantments", 10) : new NBTTagList();
                    out.writeInt(l.tagCount());
                    for (int j = 0; j < l.tagCount(); j++) {
                        NBTTagCompound e = l.getCompoundTagAt(j);
                        out.writeShort(e.getShort("id"));
                        out.writeShort(e.getShort("lvl"));
                    }
                }
            } else if (t instanceof TileEntityMobSpawner) {
                out.writeUTF("MobSpawner");
                out.writeUTF(((TileEntityMobSpawner) t).func_145881_a().getEntityNameToSpawn());
            } else {
                out.writeUTF("?" + t.getClass().getName());
            }
        }
    }

    static long state(java.util.Random r) throws Exception {
        java.lang.reflect.Field f = java.util.Random.class.getDeclaredField("seed");
        f.setAccessible(true);
        return ((java.util.concurrent.atomic.AtomicLong) f.get(r)).get();
    }

    /** ChunkProviderGenerate.populate (map features off), printing the
     *  random's state between the steps. */
    static void tracePopulate(World w, long seed, int cx, int cz) throws Exception {
        net.minecraft.block.BlockFalling.field_149832_M = true;
        int k = cx * 16, l = cz * 16;
        net.minecraft.world.biome.BiomeGenBase b = w.getBiomeGenForCoords(k + 16, l + 16);
        java.util.Random r = new java.util.Random(seed);
        long x1 = r.nextLong() / 2L * 2L + 1L, x2 = r.nextLong() / 2L * 2L + 1L;
        r.setSeed((long) cx * x1 + (long) cz * x2 ^ seed);
        System.err.println("T " + cx + " " + cz + " start " + state(r));
        if (b != net.minecraft.world.biome.BiomeGenBase.desert && b != net.minecraft.world.biome.BiomeGenBase.desertHills && r.nextInt(4) == 0) {
            int x = k + r.nextInt(16) + 8, y = r.nextInt(256), z = l + r.nextInt(16) + 8;
            new net.minecraft.world.gen.feature.WorldGenLakes(net.minecraft.init.Blocks.water).generate(w, r, x, y, z);
        }
        if (r.nextInt(8) == 0) {
            int x = k + r.nextInt(16) + 8, y = r.nextInt(r.nextInt(248) + 8), z = l + r.nextInt(16) + 8;
            if (y < 63 || r.nextInt(10) == 0)
                new net.minecraft.world.gen.feature.WorldGenLakes(net.minecraft.init.Blocks.lava).generate(w, r, x, y, z);
        }
        System.err.println("T " + cx + " " + cz + " lakes " + state(r));
        for (int i = 0; i < 8; i++) {
            int x = k + r.nextInt(16) + 8, y = r.nextInt(256), z = l + r.nextInt(16) + 8;
            new net.minecraft.world.gen.feature.WorldGenDungeons().generate(w, r, x, y, z);
        }
        System.err.println("T " + cx + " " + cz + " dungeons " + state(r));
        b.decorate(w, r, k, l);
        System.err.println("T " + cx + " " + cz + " decorate " + state(r) + " biome " + b.biomeID);
        k += 8; l += 8;
        for (int x = 0; x < 16; x++)
            for (int z = 0; z < 16; z++) {
                int h = w.getPrecipitationHeight(k + x, l + z);
                if (w.isBlockFreezable(x + k, h - 1, z + l)) w.setBlock(x + k, h - 1, z + l, net.minecraft.init.Blocks.ice, 0, 2);
                if (w.func_147478_e(x + k, h, z + l, true)) w.setBlock(x + k, h, z + l, net.minecraft.init.Blocks.snow_layer, 0, 2);
            }
        net.minecraft.block.BlockFalling.field_149832_M = false;
    }

    static WorldType type(String n) { return WorldType.parseWorldType(n); }

    public static void main(String[] a) throws Exception {
        Bootstrap.func_151354_b();
        String mode = a[0];
        long seed = Long.parseLong(a[1]);
        WorldType t = type(a[2]);
        DataOutputStream out = new DataOutputStream(new FileOutputStream(a[3]));
        if (mode.equals("layers")) {
            int x = Integer.parseInt(a[4]), z = Integer.parseInt(a[5]), w = Integer.parseInt(a[6]), h = Integer.parseInt(a[7]);
            GenLayer[] l = GenLayer.initializeAllBiomeGenerators(seed, t);
            int[] g = l[0].getInts(x, z, w, h);
            for (int i = 0; i < w * h; i++) out.writeInt(g[i]);
            int[] b = l[1].getInts(x * 4, z * 4, w, h);
            for (int i = 0; i < w * h; i++) out.writeInt(b[i]);
        } else if (mode.equals("chunk")) {
            World w = world(seed, t, false);
            ChunkProviderGenerate p = new ChunkProviderGenerate(w, seed, false);
            for (int i = 4; i + 1 < a.length; i += 2) {
                int cx = Integer.parseInt(a[i]), cz = Integer.parseInt(a[i + 1]);
                Chunk c = p.provideChunk(cx, cz);
                out.write(c.getBiomeArray());
                for (int y = 0; y < 256; y++)
                    for (int zz = 0; zz < 16; zz++)
                        for (int xx = 0; xx < 16; xx++) {
                            out.writeShort(Block.getIdFromBlock(c.func_150810_a(xx, y, zz)));
                            out.writeByte(c.getBlockMetadata(xx, y, zz));
                        }
            }
        } else if (mode.equals("trace")) {
            PopWorld w = new PopWorld(seed, t);
            w.rand.setSeed(Long.parseLong(a[4]));
            int cx0 = Integer.parseInt(a[5]), cz0 = Integer.parseInt(a[6]), n = Integer.parseInt(a[7]);
            for (int cx = cx0; cx < cx0 + n; cx++)
                for (int cz = cz0; cz < cz0 + n; cz++) tracePopulate(w, seed, cx, cz);
        } else if (mode.equals("populate")) {
            // populate <seed> <type> <out> <worldRandSeed> <cx0> <cz0> <n>
            PopWorld w = new PopWorld(seed, t);
            w.rand.setSeed(Long.parseLong(a[4]));
            int cx0 = Integer.parseInt(a[5]), cz0 = Integer.parseInt(a[6]), n = Integer.parseInt(a[7]);
            IChunkProvider p = w.getChunkProvider();
            // ChunkProviderGenerate.provideChunk reseeds the random populate
            // is using, so every chunk population can reach is generated
            // first (vanilla populates only once the neighbours are loaded).
            for (int cx = cx0 - 1; cx <= cx0 + n + 1; cx++)
                for (int cz = cz0 - 1; cz <= cz0 + n + 1; cz++) p.provideChunk(cx, cz);
            for (int cx = cx0; cx < cx0 + n; cx++)
                for (int cz = cz0; cz < cz0 + n; cz++) p.populate(p, cx, cz);
            for (int cx = cx0; cx <= cx0 + n; cx++)
                for (int cz = cz0; cz <= cz0 + n; cz++) dumpChunk(out, p.provideChunk(cx, cz));
            for (int i = 8; i + 2 < a.length; i += 3) {
                int x = Integer.parseInt(a[i]), y = Integer.parseInt(a[i + 1]), z = Integer.parseInt(a[i + 2]);
                System.err.println("P " + x + " " + y + " " + z + " light " + w.getFullBlockLightValue(x, y, z)
                        + " sky " + w.getSavedLightValue(net.minecraft.world.EnumSkyBlock.Sky, x, y, z)
                        + " below " + Block.getIdFromBlock(w.getBlock(x, y - 1, z)) + " height " + w.getHeightValue(x, z));
            }
            out.writeInt(w.pending.size());
            for (int[] e : w.pending) for (int v : e) out.writeInt(v);
        }
        out.close();
    }
}
