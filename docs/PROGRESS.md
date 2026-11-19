# PROGRESS

Real progress. A feature counts as done only when it has tests that pass.

Legend: `[ ]` not started · `[~]` in progress · `[x]` implemented and tested · `[!]` blocked

Updated: 2026-11-18

---

## Summary

| Crate | Status | Tests |
|---|---|---|
| `mc-core` | `[x]` | 34 |
| `mc-nbt` | `[x]` | 52 |
| `mc-physics` | `[x]` | 50 |
| `mc-item` | `[~]` item registry, `ItemStack`, `InventoryPlayer`, creative tabs, tools (speeds, wear, enchantments), food, crafting (`CraftingManager`, every recipe, checked against 1.7.10), smelting recipes and fuel | 74 + 2 oracle |
| `mc-protocol` | `[x]` codecs, status ping, login with encryption (`CryptManager`), chat components, every protocol 5 play packet | 96 |
| `mc-world` | `[~]` chunk + Anvil I/O, block/biome registries, block shapes, drops, placement and neighbour rules, liquids, celestial, overworld + superflat generation and overworld population (block-exact against 1.7.10); structures and the full lighting engine pending | 269 + 12 oracle |
| `mc-render` | `[~]` atlas (with its animated textures), mesher, camera, fixed-function emulation (`Tess`), lightmap, world + GUI wgpu backends, vanilla and CB fonts, entity models (biped, chest), smooth lighting, mipmaps | 142 |
| `mc-client` | `[~]` playable single player and multiplayer (offline and online-mode servers, Microsoft accounts): player, mining, placement, items, liquids, survival, weather, audio, particles, other players, chat (click and hover events, CheatBreaker's Chat mod); all title / options / inventory screens; crafting in the inventory's 2×2 grid and on the crafting table; chests (single and large, saved in the chunk, from a server too, drawn with the chest model and its lid); furnaces (smelting, fuel, the lit block, experience, from a server too); dispensers and droppers as containers (from a server too; nothing dispensed without redstone); ender chests (the player's `EnderItems`, from a server too); the blocks' display ticks and their particles; redstone ore lighting up; random ticks of plants, grass, leaves, ice and snow; bone meal; fire (spreading, burning out, lighting portals, set by lava and lightning); the server list with SRV lookup; flames on burning entities; options and CheatBreaker profiles in Java's charset; OptiFine's custom sky and animated textures, CheatBreaker's enchantment glint; fullscreen display modes switched as LWJGL switches them; CheatBreaker's Perspective, Pack Tweaks, Hit Color and Crosshair modules, HitFix's queue drains, the smooth camera; resource packs listed off the game thread; CPU profiles; no mobs or other container screens yet | 787 + 12 |
| `mc-launcher` | `[x]` the launcher people are sent (not part of the Java client): one executable carrying the client and CheatBreaker's resources; puts Mojang's jar, asset index and objects in place from Mojang or the player's `.minecraft` (SHA-1 checked), signs in with the client's Microsoft sign-in and starts the client in `.minecraft`, shared with the Java client; a CPU-painted window in Portuguese or English; the "CPU Optimization" setting passed to the client | 24 |

**1554 tests passing (5 ignored), 0 failing. `cargo fmt`, `cargo clippy
--workspace --all-targets -- -D warnings` (rustc 1.99, edition 2024) and
`cargo build --release` all clean** (verified 2026-11-18). Multiplayer is checked against
the reference jar's own server code with `tools/mpserver` (see
[COMPATIBILITY.md](COMPATIBILITY.md#how-multiplayer-is-tested)).

Real-world validation: `inspect_world` (below) loaded **38 745 chunks** from a
real 1.7.10 server save with 0 failures, then saved all of them through
`AnvilChunkLoader`, reloaded, and compared sections, height maps, biomes,
entities, tile entities and tile ticks: **0 mismatches**.

Screens are validated visually by running the client in capture mode
(`--screenshot out.png [--delay ms] [--click x,y | --key NAME]... [--mouse x,y]`),
which drives the real event handlers and saves the rendered frame.

---

## Phase 1 — Audit `[x]`

See [ARCHITECTURE.md](ARCHITECTURE.md) for the full findings. Deliverables of this
phase: file/class counts, Maven dependency inventory, native library list,
Minecraft and CheatBreaker subsystem maps, obfuscation analysis, WebSocket
inventory, portability risk register, and the recommended crate layout.

## Phase 2 — Class and dependency mapping `[x]`

Key mappings recorded as doc comments in the ported code, notably:

- `MathHelper` → `mc-core::math` (table-driven trig, exact `floor_*` semantics)
- `Vec3` → `mc-core::vec` (pool omitted; arithmetic preserved)
- `NBTBase` + subclasses → `mc-nbt::tag`
- `DataOutput.writeUTF` → `mc-nbt::java_utf8` (modified UTF-8, not UTF-8)
- `PacketBuffer` → `mc-protocol::buf` (UTF-8, not modified UTF-8)
- `EnumConnectionState` → `mc-protocol::state` / `packet`
- `AxisAlignedBB` → `mc-physics::aabb`
- `Entity.moveEntity` → `mc-physics::movement`
- `NibbleArray` → `mc-world::nibble`
- `ExtendedBlockStorage` → `mc-world::section`

## Phase 3 — Rust workspace `[x]`

Workspace created at `F:\Users\ne\Downloads\Tellinq-CB-1.7.10-RUST`, fully
separate from the Java source. Six crates, resolver 2, shared dependency
versions in `[workspace.dependencies]`.

## Phase 4 — Windowing and game loop `[~]`

`mc-client` opens a `winit` window with a `wgpu` surface. Without
`--world` it starts on the CheatBreaker title screen; `--world <save>` (or
Singleplayer → a world) loads the save read-only and renders it. Screens
form a stack (`displayGuiScreen`), get `updateScreen` at 20 Hz and input in
display pixels.

- `[x]` Screen stack, `Action`s (open, back, close all, confirm/reply)
- `[x]` In-world input goes through the key bindings in `options.txt`;
  Escape and losing focus (`pauseOnLostFocus`) open the pause menu; closing
  the last screen grabs the mouse again (`setIngameFocus`)
- `[x]` Mouse look uses `mouseSensitivity` and `invertMouse`, from the
  cursor's moves as LWJGL's grabbed mouse reads them on Windows (the
  pointer speed and "Enhance pointer precision" in them); a screen
  opening puts the cursor back in the middle (`ungrabMouseCursor`)
- `[x]` The game ticks at 20 Hz (`Timer`) with the frame rate free:
  VSync off and no limit by default, the Max Framerate option as a real
  limit, CheatBreaker's 90 fps cap on the title screens, the frame rate in
  the window title
- `[x]` The player entity moves with `mc-physics::movement` from the key
  bindings (Phase 9)
- `[x]` The single-player pause menu holds every playing sound
  (`displayInGameMenu`) and closing the last screen lets them go on

## Phase 5 — Rendering `[~]`

`mc-render`: texture atlas, per-face chunk mesher with face culling and
plants, camera/frustum, sky and fog colours from `mc-world::celestial`, and
a wgpu GUI backend (`DrawList`: quads, gradients, scissor, matrix stack,
offscreen passes for the panorama). The vanilla bitmap/unicode font and
CheatBreaker's TrueType fonts are ported.

`Tess` emulates the fixed-function pipeline the entity renderers were
written for (matrix stack, `GL_LIGHTING` with the two item lights, alpha
test, blend modes including the additive one of lightning, fog, the
lightmap); terrain uses the 16×16 lightmap with the sun and the lightning
flash, smooth lighting (`renderStandardBlockWithAmbientOcclusion` and its
`Partial` variant), mipmaps (OptiFine's `Mipmaps.alphaBlend`) and fast
leaves. Drawn: the player (`RenderPlayer`, skin, F5; skins and capes
downloaded by `SkinManager`, OptiFine capes, the cape's swing and
deadmau5's ears), the first-person hand
and held item, dropped items and falling blocks, the selection box, the
crack overlay, particles, rain and snow (`renderRainSnow`) and lightning
bolts; the sky with its clouds, sun, moon and stars, and OptiFine's custom
sky layers (`CustomSky`); the animated textures (`.mcmeta`, the clock and
the compass, OptiFine's `mcpatcher/anim`); the enchantment glint
(CheatBreaker's module) in slots, in the hand, on dropped items, on armour
and on the inventory model. Pending: the special block renderers
(`renderBlockFire`, `renderBlockDoublePlant`, …).

## Phase 6 — Textures and blocks `[~]`

`mc-world::block` holds the block registry with its static properties
(opacity, emission, material, bounds), generated from `Block.registerBlocks`
by `tools/gen_blocks.py`; `mc-render::textures` ports each block's
`getIcon(side, meta)`.

Assets: the Java source ships 1975 PNGs, 56 `.fsh` and 20 `.vsh` (CheatBreaker
and shader assets). Vanilla textures/sounds are **not** in the source; a
vanilla `1.7.10.jar` and asset index exist in the local Minecraft install
(`%APPDATA%\.minecraft\versions\1.7.10`) and can be read at runtime from
there — they must not be redistributed in this repository.

## Phase 7 — World and chunks `[~]`

Done:

- `[x]` `NibbleArray` — 4-bit packed array, 11 tests
- `[x]` `ExtendedBlockStorage` — 16³ section, LSB/MSB block ids, reference
  counting, 13 tests

- `[x]` `Chunk` (`mc-world::chunk`) — 16 sections, height map,
  precipitation map, biomes, `func_150807_a` (set block), `setBlockMetadata`,
  `generateHeightMap`, `generateSkylightMap`, `relightBlock`,
  `getSavedLightValue`, `setLightValue`, `getBlockLightValue`,
  `getPrecipitationHeight`, `getAreLevelsEmpty`, `needsSaving`, generator
  constructor, and `fillChunk` (network payload). 18 tests. World callbacks
  are emitted as `ChunkEvent`s in vanilla call order.
- `[x]` `RegionFile` / `RegionFileCache` (`mc-world::region`) — header, gzip +
  zlib reads, vanilla's first-fit sector allocator, 256-sector limit,
  timestamps, 256-file cache with clear-all eviction, plus a read-only mode
  for viewing saves without modifying them. 12 tests.
- `[x]` `AnvilChunkLoader` (`mc-world::anvil`) — `readChunkFromNBT`,
  `writeChunkToNBT`, `checkedReadChunkFromNBT` (skip/relocate), synchronous
  save. 6 tests + the real-save round trip above.
- `[x]` `examples/inspect_world.rs` — loads every chunk of a save read-only;
  with a second argument, round-trips it through a new save.

Pending:

- `[ ]` `World`: chunk map, cross-chunk light propagation
  (`updateLightByType`, consuming `ChunkEvent::SkylightColumn`), `recheckGaps`
- `[ ]` Entities and tile entities as typed objects (currently raw NBT,
  preserved losslessly)
- `[x]` `level.dat`: `WorldInfo` read and written (`mc-client::level`):
  new worlds get every `WorldInfo` field, GameRules and `session.lock`;
  leaving a world saves the player position, rotation and clock with the
  `level.dat_new` → `level.dat` / `level.dat_old` rotation of
  `SaveHandler`. Tests: `new_world_round_trips_and_saves_progress`.
- `[x]` **Terrain generation** (`mc-world::gen`), compared block for block
  with the Java classes run as an oracle (`tests/worldgen_oracle.rs`,
  fixtures in `tests/data/gen/`):
  - `GenLayer` stack (all 19 layers, `GenLayerBiome`, edges, hills, shores,
    rivers, zoom/fuzzy zoom/Voronoi), `WorldChunkManager.findBiomePosition`
    and `areBiomesViable`; default, largeBiomes, amplified, default_1_1.
  - `ChunkProviderGenerate`: density field, `func_147424_a`, every biome's
    `genTerrainBlocks` (hills, mega taiga, savanna M, swamp, mesa / bryce /
    plateau bands), `MapGenCaves`, `MapGenRavine` — including vanilla's
    mutable `topBlock` state read by the cave carver.
  - `ChunkProviderFlat` + `FlatGeneratorInfo` (preset strings parsed and
    printed like vanilla).
  - `createSpawnPosition` for both, and `EntityPlayerMP`'s spawn fuzz.
- `[x]` **Create World** (`gui/create_world.rs`): `GuiCreateWorld` with its
  exact layout, both pages, game-mode cycle (survival → hardcore →
  creative and the commands/bonus-chest coupling), world type cycle with
  the amplified notice, seed rules (`Long.parseLong` / `hashCode` /
  random), `func_146314_g` / `func_146317_a` folder names, Re-Create
  (`func_146318_a`). Validated in the release exe: default and superflat
  worlds created through the screens, rendered, saved and reopened.
- `[x]` **Chunk streaming** (`mc-client::world_stream`): chunks around the
  camera are read from the save or generated on worker threads, meshed
  nearest-first on worker threads from copy-on-write copies of their
  neighbours, and saved when they leave the view distance or the world
  closes, through a writer thread as `ThreadedFileIOBase` writes them.
  Saves opened with `--world` are read-only (generated chunks stay in
  memory) unless `--save` is given. With all of it off the game thread,
  flying through new terrain keeps chunk streaming under 0.7 ms a frame;
  see TODO's "Frame rate and single-player smoothness".
- `[x]` **Population** (`mc-world::gen::populate`):
  `ChunkProviderGenerate.populate` with water/lava lakes, dungeons (chest
  loot incl. the enchanted book, spawners), every biome's `decorate`
  (ores, sand/clay/gravel discs, all 1.7.10 tree generators incl. big oak,
  mega jungle/spruce, acacia, dark oak, big mushrooms, flowers, double
  plants, grass, dead bushes, lily pads, reeds, pumpkins, cacti, melons,
  vines, emerald/silverfish, ice spikes/paths, desert wells, springs with
  immediate liquid flow) and the snow/ice pass. Compared block for block,
  plus chests, spawners and scheduled ticks, with the Java classes on a
  JDK (`tests/populate_oracle.rs`: a 4×4 area and 25 single-biome areas
  covering every biome class). The chunk stream populates a chunk once it
  and its +x/+z/+xz neighbours are loaded (`Chunk.populateChunk`), on a
  big-stack thread from a copy of the 6×6 chunks around it merged back
  three-way, and saves the leftover ticks as `TileTicks`.
  Checked in the exe (forest and jungle screenshots).
- `[ ]` Structures (`MapGenVillage`, strongholds, mineshafts, temples),
  `GuiCreateFlatWorld` / `GuiFlatPresets` (the Customize button logs
  "not ported"), the bonus chest.

## Phase 8 — Player, physics, collisions `[x]`

`[x]` `AxisAlignedBB` — all offsets, intersection, ray intercept, 28 tests
`[x]` `move_entity` — Y→X→Z resolution, step-up, sneak ledge check, web
slowdown, 21 tests

Fidelity verified against the Java source line by line. See the module docs in
`crates/mc-physics/src/movement.rs` for the four behaviours that make this
routine non-obvious.

## Phase 9 — Entities and gameplay `[~]`

Single player is playable. Vanilla's client and integrated server run as
one world (`mc-client::game::Game`), with the server-side branches of the
entity code run on the same entities.

- `[x]` `EntityPlayerSP` (`entity::player`): input, movement, sprint,
  sneak, jumping, swimming, ladders, webs, flight; health, regeneration,
  hunger, air, fire, fall / void / drowning damage, hurt time, death and
  respawn
- `[x]` `PlayerControllerMP` + `ItemInWorldManager` (`game`): mining,
  creative breaking, tool wear, harvest drops and experience, block
  activation (doors, trapdoors, fence gates, levers, cake), use actions
  (eating, drinking, blocking)
- `[x]` Placement (`mc-world::block::place`, wired in `game`): every
  block-placing `onItemUse`, the client pre-check, update flags, the
  `notifyBlocksOfNeighborChange` recursion with drops and break effects,
  scheduled updates of falling blocks, `World.extinguishFire`
- `[x]` `EntityItem`, `EntityFallingBlock`, `EntityLightningBolt`
- `[x]` Weather (`weather`): `updateWeather`, `addRainParticles`, rain
  sound, thunderstorms and lightning, `isWet`
- `[x]` Day/night clock with `doDaylightCycle`; the game rules
  `keepInventory`, `naturalRegeneration`, `doTileDrops`
- `[x]` Liquids (`mc-world::block::liquid`): flow, settling, hardening;
  buckets, lily pads, glass bottles; pending block updates with
  `TileTicks`; the random-tick pass (ice, snow, cauldrons, lightning)
- `[x]` Random ticks (`game::block_tick`): grass and mycelium, ice and
  snow melting, leaves decay with the `breakBlock` marks, saplings and
  their trees, crops, farmland, stems, nether wart, cocoa, mushrooms,
  reeds, cactus, vines, the plants' stay test; the server's
  `skylightSubtracted`; the active chunks following the view distance
- `[x]` Particles (`entity::particle`, `EffectRenderer`'s misc, digging and
  item layers plus the `EntityCrit2FX` emitters): the display ticks',
  digging and breaking, rain, crits and their bursts (`S0B` 4 / 5 and the
  player's own critical hits), spells and effect swirls, item fragments
  (splash potions, ender eyes, eating, snowballs, slime), death puffs,
  clouds, hearts, notes, wakes; `largeexplode` / `hugeexplosion`,
  fireworks, footsteps and a broken tool's crumbs pending
- `[ ]` Mobs, XP orbs, arrows, vehicles; fire spreading and still lava's
  fire; redstone; tile entities

## Phase 10 — Inventory and interfaces `[~]`

Screens ported and checked by screenshot:

- `[x]` CheatBreaker `MainMenu` (panorama, logo animation, top bar)
- `[x]` `GuiSelectWorld` (list, rename, delete)
- `[x]` `GuiOptions`, `GuiVideoSettings` (the OptiFine page),
  `GuiScreenOptionsSounds`, `ScreenChatOptions`, `GuiLanguage` (with the
  unicode-font check), backed by a port of `GameSettings.Options`
- `[x]` `GuiControls` + `GuiKeyBindingList`: the 39 bindings of the
  reference client (vanilla, OptiFine zoom, CheatBreaker, VoxelMap), sorted
  by translated category and name, conflict colouring, per-row and global
  reset, mouse-button binding, CheatBreaker's attack-must-be-a-mouse-button
  rule; saved as `key_<name>:<code>` with LWJGL 2 codes
- `[x]` `GuiIngameMenu` with CheatBreaker's Server List / Mods buttons and
  spinning logo
- `[x]` `GuiMultiplayer` with live status pings, LAN discovery, add/edit/
  direct connect, CheatBreaker's unsafe-server warning, `GuiConnecting`,
  `GuiDisconnected`
- `[x]` OptiFine's video sub-pages (`GuiDetailSettingsOF`,
  `GuiQualitySettingsOF`, `GuiAnimationSettingsOF`,
  `GuiPerformanceSettingsOF`, `GuiOtherSettingsOF` with its reset dialog)
  and their hover tooltips; all 66 `optionsof.txt` fields with OptiFine's
  clamping, cycling rules and file order
- `[x]` `GuiShaders`: the `shaderpacks` list, the eight ShadersMod option
  buttons with tooltips, `optionsshaders.txt` (Java `Properties` format and
  order), the antialiasing / anisotropic-filtering warning (`GuiMessage`).
  The shader pipeline itself is not ported — see COMPATIBILITY
- `[x]` CheatBreaker's `GuiResourcePacks`: zip and folder packs in
  `resourcepacks`, nested pack folders, search, reorderable selection,
  icons and descriptions; the selection is saved as `resourcePacks` and
  applied for real — GUI textures, fonts and the block atlas are reloaded
  from the packs and loaded chunks re-meshed
- `[x]` The default game directory is vanilla's (`%APPDATA%\.minecraft`),
  so the worlds and options of an existing install are used
- `[ ]` Create world, achievements, stats, share to LAN, HUD layout editor
  (`Mods`), shader options (`GuiShaderOptions`), CB cosmetics/credits/
  changelog — each opens a logged "not ported" stub today
- `[x]` In-game HUD (`GuiIngame`): the Fancy-graphics vignette
  (`renderVignette`, eased 1% a frame towards `1 − getBrightness`), hotbar
  and selection, crosshair (inverting blend), armor, hearts (hardcore row,
  absorption), food, air bubbles, XP bar and level text, the held-item
  name highlight, the pumpkin blur (`renderPumpkinBlur`, first person);
  the CheatBreaker `hotbarScale` setting at its default; not yet the
  portal overlay
- `[x]` Player state (`mc-client::player`): game type and capabilities
  (`GameType.configurePlayerCapabilities`), health, food stats, XP
  (`xpBarCap`), air, score, `InventoryPlayer`; read from and written to
  `level.dat` `Player` with vanilla's tag names. Hotbar keys and the mouse
  wheel change the held slot
- `[x]` `mc-item`: the item registry (generated from the Java sources,
  with creative tabs), `ItemStack`, `InventoryPlayer` (merge/store rules,
  NBT slots 0–35 and 100–103), `CreativeTabs` and `getSubItems` lists
- `[x]` `RenderItem` in the GUI: 3D block icons (vanilla's transform and
  the two GUI lights), flat icons, multi-pass items (potions, leather,
  spawn eggs with entity colours), stack counts and durability bars
- `[x]` `GuiInventory` + `ContainerPlayer`: `Container.slotClick` (pick
  up, split, place, swap, shift-click via `transferStackInSlot`, number
  keys, drag-spread), armor slot rules, tooltips
- `[x]` `GuiContainerCreative`: the twelve tabs with icons and tooltips,
  scrolling list (bar and wheel), search tab, creative click rules, the
  hotbar row, the inventory tab with the destroy slot; opened instead of
  `GuiInventory` in creative mode
- `[x]` The player model in both inventory screens; stacks thrown out of
  a window become item entities; `GuiGameOver`; the HUD's flashing hearts
- `[x]` Crafting (`mc-item::crafting`): `CraftingManager` with every
  recipe and special recipe, sorted and matched as in vanilla (319 recipes
  and 6838 grids compared with the Java classes run as an oracle); the
  inventory's 2×2 grid on the player with `SlotCrafting`, in single player
  and multiplayer
- `[x]` The crafting table: `ContainerWorkbench` and `GuiCrafting`
  (`gui::crafting`), opened by `BlockWorkbench` in single player and by
  `S2D` type 1 from a server, closed by the screen, by `S2E` or by
  `canInteractWith`; clicks carry the window's id and its own transaction
  numbers
- `[x]` Chests: `ContainerChest` and `GuiChest` (`gui::chest`) for single
  and large chests, opened by `BlockChest` through `displayGUIChest`
  (`InventoryLargeChest`'s order and name, the block on top keeping it
  shut) and by `S2D` type 0; `TileEntityChest`'s stacks in the chunk's
  tile-entity NBT, written back while the window is open, on closing and
  before saving; `breakBlock` spilling them; the lid count with its sounds
  and `S24` (`game::chest`)
- `[x]` The chest model: `ModelChest` / `ModelLargeChest`
  (`mc-render::model`), `TileEntityChestRenderer` and
  `TileEntityEnderChestRenderer` (`render::tile_entity`) drawn from the
  chunks' tile-entity lists with the lid swinging, and the item model in
  slots, in the hand and on the ground
- `[x]` Furnaces: `FurnaceRecipes` and `getItemBurnTime`
  (`mc-item::smelting`); `TileEntityFurnace` in the chunk's tile-entity
  NBT and its `updateEntity` every tick, `BlockFurnace` facing,
  `func_149931_a` lighting and putting out the block with the tile entity
  kept, `breakBlock` spilling (`game::furnace`); `ContainerFurnace` with
  `SlotFurnace`'s experience and `GuiFurnace` (`gui::furnace`), opened by
  `displayGUIFurnace` and by `S2D` type 2 with `S31` progress
- `[x]` Dispensers and droppers as containers: `TileEntityDispenser` /
  `TileEntityDropper` in the chunk's tile-entity NBT, `BlockDispenser`'s
  facing, naming and `breakBlock` (`game::dispenser`);
  `ContainerDispenser` and `GuiDispenser` (`gui::dispenser`), opened by
  `func_146102_a` and by `S2D` types 3 and 10. Dispensing waits on
  redstone
- `[x]` Ender chests: `InventoryEnderChest` as the player's `EnderItems`
  (`player`), `BlockEnderChest` opening it in a chest's window and
  `TileEntityEnderChest`'s player count and lid (`game::chest`)
- `[ ]` The other special tile-entity renderers (signs, spawners,
  skulls…)
- `[x]` Enchantment glint: CheatBreaker's Enchantment Glint module
  (`cb::glint`) over vanilla's `renderGlint` in slots (`gui::items`),
  the held and dropped items' passes (`render::items`), armour
  (`render::player`) and the inventory model (`gui::inventory`)
- `[ ]` Brewed potions and enchanted books in the creative lists, potion
  / mount bars
- `[ ]` Other containers (hoppers, enchanting, brewing, anvils, beacons),
  loading screens

## Phase 11 — Audio `[x]`

`mc-client::audio` ports `SoundHandler` / `SoundManager` over `rodio`:
`sounds.json` events with weights and streaming flags, `.ogg` files from
the launcher's asset index decoded on a loader thread and cached,
paulscode's linear attenuation and panning, sound categories and the
volume sliders, delayed sounds, pausing for the pause menu. Every game
sound (steps, digging, placing, items, hurt, eating, doors, rain, thunder,
GUI clicks) goes through it. `MusicTicker` (background music) is not
ported.

## Phase 12 — Multiplayer and 1.7.10 protocol `[~]`

Done:

- `[x]` `ProtocolState` — four states, wire ids
- `[x]` `PacketId` — all 65 client-bound and 21 server-bound play ids, plus
  handshake, status and login ids
- `[x]` `PacketBuffer` — VarInt, VarLong, fixed-width primitives, UTF-8
  strings, UUIDs, compressed NBT, 27 tests

- `[x]` Status ping (`OldServerPinger`): handshake, query, ping/pong, and
  the legacy `0xFE 0x01` fallback; CheatBreaker server detection
- `[x]` Login start: handshake + `LoginStart`, reading disconnect /
  encryption request / success
- `[x]` Chat components (`IChatComponent` JSON → formatted text) and
  the click and hover events chat allows

- `[x]` Every play packet class (`mc-protocol::play`): decode / encode in
  both directions, round-trip tested
- `[x]` The connection (`mc-client::net`): reader thread, keep-alives,
  kicks; 1.7.10 has no compression
- `[x]` `NetHandlerPlayClient` / `EntityClientPlayerMP`
  (`mc-client::game::remote`): join, terrain, entities, other players,
  block changes, effects, chat, the player's inventory window
- `[x]` Live integration test against the reference jar's server code
  (`tools/mpserver`, release client in capture mode)
- `[x]` Encryption: `CryptManager` (RSA PKCS#1 v1.5, AES/CFB8, the server
  hash), `handleEncryptionRequest` with authlib's `joinServer`, the
  connection ciphered both ways; checked against the reference server in
  online mode (`tools/mpserver --online`, `onlinetest.ps1`)
- `[~]` Accounts: Microsoft sign-in (device code, Xbox Live, XSTS,
  Minecraft services, renewal) in place of the dead Yggdrasil login, saved
  accounts, CheatBreaker's account list switching sessions; the sign-in past
  the device code not yet run with a real account

Pending:

- `[ ]` Mobs, objects other than items / falling blocks, potion effects,
  tile entities, container windows other than the player's, statistics,
  tab completion (see TODO: multiplayer leftovers)
- `[x]` Tab player list (`S38`) and the scoreboard (`S3B`–`S3E`: objectives,
  scores, display slots, teams), drawn by `GuiIngame` and by
  CheatBreaker's Player List and Scoreboard mods; run against the
  reference server with `/scoreboard` objectives, scores and a team
- `[x]` SRV lookup for server addresses (`ServerAddress.getServerAddress`)

## Phase 13 — CheatBreaker `[~]`

Started on the UI side: the main menu, its fades and elements, the CB
fonts, the pause menu changes, the five CB key bindings, the unsafe-server
list and the CB server marker in the server list. The Particles module's
settings logic (`mc-client::cb::particles`) is ported and read where vanilla
spawns the particles, off by default; its menu, the rest of the module
system, HUD, cosmetics, config files and network handler are not started. 420 Java classes mapped; see
[ARCHITECTURE.md](ARCHITECTURE.md#cheatbreaker-components).

The `StaffMod` family (autoclicker, reach, triggerbot, X-ray, noclip, bunnyhop,
FPSSpoofer) will **not** be ported — it exists to defeat server-side anti-cheat,
which is outside the scope agreed for this project. Legitimate components (HUD
modules, cosmetics, friends, emotes, voice chat, resource pack manager,
main-menu redesign, config/profile system) remain candidates.

## Phase 14 — WebSocket `[ ]`

Not started. Audited: 39 Java classes in `websocket-server/`, plus 12
client-bound and 10 server-bound WS packet classes in the client.

## Phase 15 — Optimisation `[ ]`

Not started. Deliberately deferred until there is something to measure.

## Phase 16 — Final tests and compatibility `[ ]`

Not started.

---

## Known issues

1. `field_70135_K` (`Entity`, line 102) is set `true` in the constructor and
   never assigned again anywhere in this source. Every use in `moveEntity` is
   `!field_70135_K`, so those branches are dead in this build. The field is
   ported with its initial value so the transcription stays exact; see the doc
   comment on `MoveFlags::field_70135_k`.

2. `S19PacketEntityStatus` is registered at id 26 (0x1A) in
   `EnumConnectionState`, not 25 as its filename implies. The registry is
   authoritative; the mismatch is recorded in `mc-protocol::packet`.

3. Maven is not installed in this environment, so the Java source cannot be
   built here to produce reference outputs for differential testing. Java 8 is
   present. Installing Maven would enable round-trip comparison against the
   original implementation, which is the strongest available correctness check.

4. `run/` is empty, so the launch configuration the original project used is
   not recoverable from this checkout. `src/test/java/Start.java` documents the
   expected JVM arguments.

5. Three vanilla bugs found while porting Anvil storage, each corrected and
   documented at the site:
   - `RegionFile`'s constructor "pads" an unaligned file by writing zeros at
     the current position — offset 0 — corrupting the location table instead
     of padding the end. The port pads the end.
   - `checkedReadChunkFromNBT` writes the corrected `xPos`/`zPos` into the
     root compound, then re-reads `Level`, so a misplaced chunk is never
     actually relocated. The port relocates it.
   - `RegionFile.write` silently drops chunks needing ≥ 256 sectors. The
     port returns `WorldError::ChunkTooLarge`.

6. The workspace had never been run through `cargo fmt`, and had 13 clippy
   warnings, despite the earlier claim of a clean clippy run. Both fixed
   (formatting only; no behaviour change).

7. rustc 1.99's clippy added lints (`as_chunks`, `isolate_lowest_one`,
   large enum variants, …) that flagged 15 sites. All fixed or, for the
   Java-shaped signatures (`GuiSlot.drawSlot`, the tessellator UV quad),
   allowed at the site with the reason.
