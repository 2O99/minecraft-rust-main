# ARCHITECTURE

Audit findings and the design of the Rust port.

Source audited: `F:\Users\ne\Downloads\Tellinq-CB-1.7.10` (unmodified)
Port root: `F:\Users\ne\Downloads\Tellinq-CB-1.7.10-RUST`

---

## 1. Inventory

| Metric | Count |
|---|---|
| Total files | 9 361 |
| Java classes | 2 135 (2 096 in `src/`, 39 in `websocket-server/`) |
| Compiled `.class` files | 2 612 |
| PNG textures | 3 952 (1 975 in `src/main/resources/assets/`) |
| Language files | 130 |
| JSON files | 122 |
| Fragment shaders (`.fsh`) | 56 |
| Vertex shaders (`.vsh`) | 20 |
| TrueType fonts | 30 |
| Native DLLs | 16 |

### Java packages by size

| Package | Classes | Role |
|---|---|---|
| `net.minecraft.*` | 1 487 | Vanilla 1.7.10 client |
| `com.cheatbreaker.client.*` | 420 | CheatBreaker client |
| `com.thevoxelbox.*` | 60 | VoxelMap minimap |
| `shadersmod.client.*` | 46 | ShadersMod |
| `net.optifine.*` | 18 | OptiFine |
| `optifine.xdelta.*` | 15 | Binary patching |
| `optifine.json` | 13 | Bundled JSON parser |
| `com.jagrosh.*` | 12 | Discord IPC |
| `shadersmod.uniform.*` | 12 | Shader uniforms |

`club/antiskid/` exists as a directory but contains no files.

### Largest vanilla subpackages

`block` (138), `src` (128, OptiFine/ShadersMod helpers), `item` (71),
`client.gui` (68), `util` (65), `entity.ai` (53), `client.model` (44),
`command` (36), `client.particle` (33), `inventory` (28), `world` (26).

The `src` subpackage is OptiFine's own namespace (`Config`, `DynamicLights`,
`ConnectedTextures`, `CustomItems`, `CustomSky`), not a code dump.

## 2. Maven configuration

From `pom.xml`: `com.cheatbreaker:CheatBreaker:Production`, Java 1.8 source and
target, `maven-compiler-plugin` 3.11.0, `maven-shade-plugin` 3.4.1.

Dependencies of consequence:

| Dependency | Version | Scope | Relevance |
|---|---|---|---|
| LWJGL | 2.9.4-nightly-20150209 | provided | OpenGL 2.1, OpenAL, input |
| Netty | 4.0.10.Final | provided | Network pipeline |
| authlib | 1.5.21 | provided | Mojang authentication |
| Guava | 17.0 | provided | Collections |
| Paulscode SoundSystem | 20120107 | provided | Audio |
| codecjorbis / codecwav | 20101023 | provided | OGG and WAV decoding |
| jlayer | 1.0.1-1 | compile | MP3 (CheatBreaker radio) |
| Java-WebSocket | 1.4.1 | compile | CheatBreaker backend |
| Trove4j | 3.0.1 | provided | Primitive collections |
| JNA | 3.4.0 | provided | Native access |
| jinput | 2.0.5 | provided | Controller input |
| Twitch SDK | 5.16 | provided | Streaming |
| commons-compress | 1.8.1 | provided | Archive handling |
| Gson | 2.2.4 | provided | JSON |
| log4j | 2.0-beta9 | provided | Logging |
| vecmath | 1.5.2 | provided | Vector math |
| icu4j | 51.2 | provided | Unicode |
| realms | 1.3.5 | provided | Mojang Realms |
| junixsocket | 2.6.2 | compile | Unix domain sockets |

The ProGuard and obfuscation plugin blocks are **commented out** in this
checkout, so `mvn package` produces an unobfuscated shaded jar.

## 3. Native libraries

`natives/` (25 MB, Windows x86/x64):

| Library | Size | Role |
|---|---|---|
| `libmfxsw64.dll` | 20.5 MB | Intel Quick Sync software encoder (Twitch) |
| `twitchsdk.dll` | 1.1 MB | Twitch streaming |
| `OpenAL32/64.dll` | 390/382 KB | 3D audio |
| `avutil-ttv-51.dll` | 654 KB | FFmpeg utility |
| `libmp3lame-ttv.dll` | 688 KB | MP3 encoding |
| `swresample-ttv-0.dll` | 361 KB | Audio resampling |
| `graphics-hook64.dll` | 314 KB | OBS capture hook |
| `lwjgl.dll` / `lwjgl64.dll` | 306/317 KB | GL/AL/input bindings |
| `jinput-*.dll` | ~60 KB each | DirectInput, RawInput, WinTab |
| `CBAgent.dll` | 68 KB | CheatBreaker anti-tamper agent |

None of these are portable to Rust: the audio and input paths are replaced by
native crates, and the Twitch/OBS stack is out of scope.

## 4. Obfuscation

- `OBF.csv` — 3 499 lines, a ProGuard obfuscation dictionary of `I`/`l`/`1`
  identifier names. Not a mapping file: there are no `obf → deobf` pairs. It
  was fed to ProGuard via `-classobfuscationdictionary`. Retained, but it
  carries no information needed for the port.
- `obf/Mappings.jar` — `me.noxiuam.reaper.Reaper`, a mapping generator.
- `obf/Transformer.jar` — `com.cheatbreaker.obf`, a bytecode transformer with
  `AccessTransformer`, `ConstantTransformer`, `JunkFieldTransformer`,
  `ShuffleTransformer`, `StringTransformer`.

The checked-in Java source is a **remap** (`README.md`: "CheatBreaker Remap /
A remapped version of June 17th 2018 CheatBreaker"). Identifiers are
MCP/SRG-style (`p_70091_1_`, `func_150284_a`, `field_70135_K`) — deobfuscated
names, not original obfuscated ones. Consequence: the obfuscation tooling is
**irrelevant to the port**. The real work is reading SRG-named code, which is
readable.

The 79 obfuscated-named classes in `com.cheatbreaker.client.util.font`
(`IIIIlIllIIIIlllIlllIIIIII.java` and similar) are an obfuscation artifact of
the original build. They are font-rendering helpers and are readable despite
the names.

## 5. WebSocket

### Server (`websocket-server/`, 39 classes)

Netty 4.1.97 + Gson + Guava + MongoDB driver 4.11.1 + SLF4J/Logback.
Entry point `com.cheatbreaker.server.WebSocketServer`.

Core: `WebSocketFrameCodec` (custom binary framing), `PacketBuffer`,
`SessionManager`, `PacketHandler`, `MongoStorage`, `EmoteRegistry`,
`CommandHandler`. Config is `mongo.uri` / `mongo.db` in `config.properties`.

This is a **reconstruction**, not original CheatBreaker code: its `pom.xml`
describes it as "Reconstructed WebSocket server for CheatBreaker 1.7.10
client". It defines the wire format the client expects, making it the best
available protocol reference.

### Client (`com.cheatbreaker.client.network.websocket`)

12 client-bound packet classes (`WSPacketClientCosmetics`,
`WSPacketClientKeySync`, `WSPacketClientProcessList`, …), 10 server-bound,
7 shared, plus `WSNetHandler` and `WSPacket`. All serialise through
`PacketBuffer` — the same Minecraft codec, reused.

`ws_dump.txt` (63 KB) is a concatenation of the WebSocket packet source files,
not a captured traffic log.

### Message flow

Client → server: key sync, process list, cosmetics, join-server response,
crash reports.
Server → client: key request, cosmetics, friends list, notifications, emotes,
join-server, force crash, process-list request.

## 6. CheatBreaker components

420 classes under `com.cheatbreaker.client`. Grouped:

| Group | Classes | Notes |
|---|---|---|
| `ui/*` | ~90 | Main menu, module GUI, HUD editor, overlays, themes, fonts |
| `util/font/*` | 79 | Obfuscated-named font helpers |
| `module/impl/*` | ~60 | HUD modules, cosmetics, pack manager, staff mods |
| `network/*` | ~55 | Netty handlers, plugin channel, WebSocket packets |
| `event/*` | 20 | Event bus and event types |
| `cosmetic/*` | 17 | Emotes, capes, wings |
| `config/*` | 3 | Config, profiles, global settings |
| `audio/*` | 10 | Voice chat, radio (`Dash*` classes) |
| `util/*` | ~40 | Discord RPC, crash handler, friends, titles, word wrap |

Notable: `MainMenuBase` with six menu variants, a HUD layout editor
(`HudLayoutEditorGui`), a resource pack manager, and a voice chat system with
channels.

### Scope decision

`module/impl/staff/` (10 classes: `StaffModuleAutoClicker`, `StaffModuleReach`,
`StaffModuleTriggerBot`, `StaffModuleXray`, `StaffModuleNoclip`,
`StaffModuleBunnyhop`, `StaffModuleFPSSpoofer`, `StaffModuleFastPlace`,
`StaffModuleProjectileModifiers`, `StaffModuleNametags`) is designed to defeat
server-side anti-cheat. It is **excluded** from the port.

Everything else — HUD, cosmetics, friends, emotes, voice, resource packs,
menus, config — is a legitimate UI/client feature and remains in scope,
subject to asset licensing.

## 7. Portability risks

1. **Float determinism.** Vanilla `sin`/`cos` come from a 65 536-entry table,
   and `floor_double` deliberately differs from a cast for negatives. Naive
   ports shift block placement by one and change projectile trajectories.
   Mitigated by porting the table and the exact floor logic.
2. **Modified UTF-8.** NBT uses `DataOutput.writeUTF`; the protocol uses
   `Charsets.UTF_8`. They are different encodings and the difference is
   visible for NUL and astral characters. Two separate codecs are implemented
   and neither is reused for the other.
3. **Collision ordering.** `moveEntity` resolves Y, then X, then Z, and zeroes
   remaining movement on a clipped axis. Reordering changes movement tech.
4. **`>>>` vs `>>`.** Java's unsigned shift on VarInt encoding; an arithmetic
   shift in Rust loops forever on negative values.
5. **LWJGL 2 fixed-function OpenGL.** Vanilla 1.7.10 uses GL 2.1 immediate
   mode and display lists. `wgpu` has no equivalent; the renderer must be
   rewritten as a modern batched pipeline while reproducing the same output.
   This is the single largest piece of remaining work.
6. **Netty pipeline.** Async, ordered, with a compression codec that can be
   enabled mid-connection. Must be rebuilt on Tokio with equivalent ordering
   guarantees.
7. **Naming.** SRG names are readable but not self-documenting; every ported
   symbol carries a doc comment naming its Java original.

## 8. Crate layout

```
Tellinq-CB-1.7.10-RUST/
├── Cargo.toml              workspace, resolver 2, shared dep versions
├── crates/
│   ├── mc-core/            math (trig tables, floor), Vec3, constants
│   ├── mc-nbt/             tag types, modified UTF-8, size tracker, gzip
│   ├── mc-physics/         AABB, move_entity
│   ├── mc-protocol/        PacketBuffer, packet ids, protocol states,
│   │                       status ping, login, crypt (CryptManager:
│   │                       server hash, RSA, AES/CFB8 streams), play packets
│   ├── mc-world/           NibbleArray, ExtendedBlockStorage, Chunk,
│   │                       RegionFile(Cache), AnvilChunkLoader,
│   │                       gen/ (GenLayer stack, octave noise,
│   │                       ChunkProviderGenerate, caves, flat,
│   │                       populate/: GenWorld (population's World
│   │                       view: setBlock flags, neighbour updates,
│   │                       immediate liquid ticks), features, trees,
│   │                       biome decorators, dungeon loot)
│   ├── mc-item/            item registry (generated), ItemStack,
│   │                       InventoryPlayer, CreativeTabs + sub-item lists
│   ├── mc-render/          block table, atlas, mesher, camera, wgpu backend
│   ├── mc-client/          winit window + game loop, screens (gui/),
│   │                       options.txt + optionsof.txt (of_options),
│   │                       key bindings, servers.dat, assets (default
│   │                       resources with resource packs layered on top),
│   │                       resource_packs + zip (pack repository, CB pack
│   │                       folders), shaders (optionsshaders.txt, packs),
│   │                       level (level.dat read/write), world_stream
│   │                       (chunk load / generate threads / population
│   │                       thread / save), workers (thread pools),
│   │                       frame_profile (MCRS_PROFILE timings), mouse
│   │                       (LWJGL's grabbed mouse), clipboard, display
│   │                       (LWJGL's display modes on Windows),
│   │                       texture_animation (.mcmeta, clock, compass,
│   │                       mcpatcher/anim), render/custom_sky
│   │                       (CustomSky), cb/glint (Enchantment Glint),
│   │                       player (PlayerState, game type), gui/hud
│   │                       (GuiIngame), gui/items (RenderItem),
│   │                       gui/inventory, gui/creative, net (the
│   │                       connection, ciphered after an encrypted
│   │                       login), http (WinHTTP / curl), auth (Microsoft
│   │                       sign-in, joinServer), accounts (saved accounts,
│   │                       DPAPI), session (Minecraft's Session),
│   │                       gui/login (the sign-in screen)
│   └── mc-launcher/        the launcher people are sent (not part of the
│                           Java client): payload (what the executable
│                           carries), zip (reading Mojang's jar), install
│                           (layout, Mojang's files, starting the client),
│                           cb-pack (makes the file), ui/ (CPU canvas,
│                           fonts, GDI), view (the window), signin
└── docs/
```

Dependencies flow one way: `core ← nbt ← protocol ← client`, and
`core ← physics ← world ← render ← client`, with
`world ← item ← client` (item stacks reference block ids). No cycles.
`mc-launcher` uses `mc-client`'s sign-in, accounts and HTTP client, and
nothing depends on it.

### The launcher

The Java client never installed itself: Mojang's launcher (and
CheatBreaker's) put the jar, the libraries and the asset index in place and
passed the session to `Main` on the command line. `mc-launcher` does that
job for the native client, so it is an equivalent mechanism, not a port.

- **One file.** `cb-pack` appends a payload to `cb-launcher.exe`: the
  client and CheatBreaker's resources, each deflated with its SHA-1,
  followed by a JSON index and a 32-byte footer (`CBLPAK01`). Windows
  ignores data after an executable's sections, so the file still runs and
  keeps its icon. The resources are the reference tree's files that
  Mojang's jar lacks or has with other contents; the jar's own are not
  carried. `tools/package-launcher.ps1` builds both programs with
  `+crt-static` and packs them into `dist\`.
- **The install root** (`%APPDATA%\.cheatbreaker-rs`) holds the
  launcher's files: `client\` the client and the jar's resources with
  CheatBreaker's over them (the client's `MC_ASSETS`), and
  `client\installed.json` names the client, jar and resources in place, so
  an unchanged install is left alone and a new launcher replaces only what
  changed.
- **The game directory** (`%APPDATA%\.minecraft`) is the client's
  `--gameDir`, the one Mojang's launcher and the Java client use, so both
  clients share the options, worlds, resource packs, servers and
  CheatBreaker profiles; Mojang's index and objects are its `assets\`
  (`--assetsDir`, `--assetIndex`), where Mojang's launcher keeps them.
  The files both clients write are written as Java writes them
  (`charset`: the platform's charset for `FileWriter`'s).
- **Mojang's files** come from Mojang (`launcher.mojang.com`,
  `piston-data`, `resources.download.minecraft.net`), or from the player's
  `.minecraft` when it has them, and are checked against the SHA-1s of
  1.7.10's version JSON before they are written (through a `.part` file).
- **Signing in** is the client's own (`auth`, `accounts`): the launcher
  saves the account as the active one in the game directory's
  `mc-client-accounts.json`, which the client reads when no session is
  given on the command line.
- **CPU Optimization** is saved in `launcher.json` (`cpuProfile`) and
  passed as `--cpuProfile`. The client's `cpu_profile` reads the CPU
  (CPUID, `GetSystemCpuSetInformation`, the L3 caches) before any other
  thread starts and uses CPU Sets, thread priorities and the process's
  power throttling: on an Intel hybrid CPU the process on the P-cores and
  the chunk workers (`workers::Pool`, chunk generation) on the E-cores; on
  a Ryzen with two CCDs everything on the one with the largest L3. Without
  the argument nothing changes.
- **The window** is a `winit` window painted on the CPU (signed-distance
  shapes, `fontdue` text in CheatBreaker's TrueType fonts) and copied to
  the screen with GDI, so installing never depends on the graphics driver
  the game will need.

### Chunk ↔ world boundary

Vanilla's `Chunk` calls back into `World` (light propagation into
neighbours, render invalidation, block callbacks). In the port a `Chunk`
cannot see its neighbours, so it records those calls as `ChunkEvent`s, in
vanilla's call order, and the owning world drains and executes them. This
keeps `mc-world::chunk` testable in isolation and free of shared mutable
state, without changing the order in which lighting work happens.

Block behaviour reaches the chunk through the `BlockProperties` trait
(air, random ticks, light opacity, precipitation, tile-entity flag), so the
same chunk code serves the client, tests and — later — the block registry.

### Threads

Vanilla 1.7.10 runs the game on two threads: the client's (input, the
client world's tick, rendering, `WorldRenderer.updateRenderer` meshing a few
render chunks per frame) and the integrated server's (the world's tick,
loading, generating and populating chunks). The port keeps one game thread
for both sides' ticks and the frame, and moves the chunk work vanilla does
on either of them to background threads, where it can't hold a frame back:

| Thread | Work | Count |
|---|---|---|
| game (main) | input, the integrated server's and the client's ticks, chunk reads, building saved chunks' NBT, merging the results below, rendering | 1 |
| `chunk-io` | `ThreadedFileIOBase` for an `AnvilChunkLoader`: compressing the queued chunks and writing them to their region files, oldest first; a queued chunk is read back from the queue until it is stored | 1 per dimension saved to, from its first save |
| `chunk-gen-*` | `ChunkProviderGenerate.provideChunk` (terrain only) | up to 6 |
| `chunk-populate` | `Chunk.populateChunk` on a copy of the 6×6 chunks around the chunk (it and its +x/+z neighbours, two more each way), one at a time and in order (128 MB stack for the liquids' recursion) | 1 |
| `chunk-mesh-*` | `WorldRenderer.updateRenderer` on a copy of the 3×3 chunks around a column | hardware threads − 2 |
| scoped, at start-up | building the render pipelines (`TessRenderer`'s common states, the GUI's), in parallel | up to 8 |

Every thread, the game thread included, runs at normal priority wherever
the OS schedules it, as the JVM leaves Minecraft's threads; nothing is
pinned to chosen cores. Copies are cheap: a chunk's sections are shared
copy-on-write (`Arc`), so copying a chunk costs a reference per section,
and a write copies a section only while a copy still holds it.

Population's result comes back as each chunk it changed, before and after.
The game thread merges those changes (`Chunk::merge`: three-way, all or
nothing) unless the world changed the same part meanwhile; then the
population runs again from the biome state it started from, which is only
kept once a result is merged. Population that reaches past its square, or
into a saved chunk that isn't loaded, is done again on the game thread,
which brings such chunks in from the save or the generator, as
`provideChunk` does.

### The frame on the GPU

`mc-render` uses the API wgpu prefers, Vulkan where there is a Vulkan
driver (`WGPU_BACKEND=vulkan|dx12|gl` chooses one). Direct3D 12 as the
default on Windows was tried and dropped: in a window on screen it drew
far fewer frames than Vulkan on an RTX 5060 (2500–2700 fps against
3700–4300), and it had only looked faster in capture mode, whose hidden
window presents differently. The pipelines a frame can need are made at start-up, several
at a time, so a state's first use never waits for its shaders (3–4 ms each
under Direct3D 12). The vertex data rebuilt every frame (the Tessellator's,
the GUI's, the chunk offsets) goes into buffers kept from frame to frame
(`FrameVertices`): each draw writes after the previous one and the next
frame starts over at the front. The world's chunk columns outside the view
volume are not drawn (`Frustum`, `RenderGlobal.clipRenderersByFrustum`).

`MCRS_PROFILE=1` prints a per-second breakdown of the frame
(`frame_profile`: the tick, chunk streaming, population, meshing, the scene,
the world and GUI passes, submit, present and acquire, and notes such as
textures loaded and populations redone on the game thread). With
`--screenshot`, `MCRS_BENCH_MS=<ms>` runs the real-time game loop that long
first and prints the frame rate, flying along +x at
`MCRS_BENCH_MOVE=<blocks per second>`. Capture mode's window is hidden, so
its present times are not a visible window's: compare graphics APIs or
anything about presenting in the real loop (`MCRS_PROFILE=1` without
`--screenshot`).

### Why a workspace rather than one crate

The subsystems have genuinely different dependency sets and build times. A
single crate would force the audio and renderer dependencies on anyone testing
NBT, and would make incremental compilation worse as the project grows.

### Technology choices

| Concern | Choice | Rationale |
|---|---|---|
| Windowing | `winit` | The de facto standard; covers Win32 properly |
| Rendering | `wgpu` | Vulkan/DX12/Metal backends; GL 2.1 is gone from modern drivers |
| Math | hand-rolled in `mc-core` | `glam` uses `f32` and `as` casts; vanilla needs `f64` and table trig. Mixing them would silently break determinism |
| Async | `tokio` | Matches Netty's model; needed for the network stack |
| Compression | `flate2` | zlib for Anvil and the protocol |
| Errors | `thiserror` | Typed, composable, no allocation on the happy path |
| Logging | `tracing` | Structured; spans map well onto Netty's pipeline |

`glam` remains in `[workspace.dependencies]` for the renderer, where
GPU-bound `f32` math is correct and the fidelity constraints do not apply.

## 9. Conventions

- Every ported symbol has a doc comment naming the Java class and method it
  came from.
- Divergences from Java are documented where they exist, never silently
  introduced.
- Fidelity notes explain *why* a given oddity matters, not just what it is.
- Tests assert on exact wire bytes and exact numeric values wherever the Java
  source pins them.
