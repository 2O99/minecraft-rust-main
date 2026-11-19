# World generation oracle fixtures

These gzipped files hold output of the vanilla 1.7.10 generator classes,
used by `tests/worldgen_oracle.rs` to check the Rust port block for block.
The JDK is only a test oracle; nothing at runtime needs Java.

They were produced by `oracle/Oracle.java`, compiled against the
CheatBreaker production jar (which contains the vanilla classes) plus the
1.7.10 libraries (log4j 2.0-beta9, guava 17, commons-lang3 3.3.2,
commons-io 2.4, gson 2.2.4, netty-all 4.0.10):

```
javac -cp <classpath> -d . Oracle.java
java -cp <classpath>;. Oracle layers <seed> <worldType> layers_<name>.bin <x> <z> <w> <h>
java -cp <classpath>;. Oracle chunk  <seed> <worldType> chunks_<seed>_<worldType>.bin <cx> <cz> ...
gzip -9 *.bin
```

* `layers_*`: `w*h` big-endian ints from `genBiomes.getInts(x, z, w, h)`,
  then `w*h` from `biomeIndexLayer.getInts(4x, 4z, w, h)`.
* `chunks_*`: per chunk, the 256-byte biome array, then for y, z, x a
  big-endian short block id and a byte of metadata. Chunks come from
  `ChunkProviderGenerate.provideChunk` with map features off, in a fresh
  JVM (so `BiomeGenMesa`'s pillar noise uses seed 0, as in a fresh game).
* `pop_*`: `Oracle populate <seed> <type> <out> <worldRandSeed> <cx0> <cz0> <n>`
  populates `n×n` chunks (x outer) in a world where every chunk exists
  (generated on demand and cached; the area ±1 is generated first, since
  `provideChunk` reseeds the random `populate` uses), light updates are
  off, scheduled ticks behave like `WorldServer`'s and entities are
  dropped. Per chunk up to `+n`: blocks as above, then the tile entities
  (chest stacks with stored enchantments, spawner mob), then the pending
  ticks. Needs LWJGL 2.9.1 on the classpath (OptiFine's reflector loads
  it). `tests/populate_oracle.rs` lists the biome sites.
