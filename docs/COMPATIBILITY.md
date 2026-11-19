# COMPATIBILITY

What is proven compatible with Minecraft 1.7.10 today, and what is not.

Protocol version 5. World height 256. Chunk 16×16×256.

---

## Status checklist

Updated 2026-11-18. 1554 tests pass (5 ignored); `cargo fmt`, `cargo clippy
--workspace --all-targets -- -D warnings` and `cargo build --release` clean;
the release build was run in single player and against a 1.7.10 server
(offline and online mode).
Nothing here is complete to 100 %: each line says what is missing.

**Fully implemented and tested** (unit tests against values from the Java
source, plus runs of the release build):

- NBT, chunk sections, region files and Anvil chunks (a real 38 745-chunk
  save round-trips); `level.dat` with vanilla's tag names.
- World generation and overworld population, block-exact against the Java
  classes run as an oracle (without structures, see below).
- Player movement and physics, fall / drowning / fire / void damage,
  hunger, death and respawn; mining and block placement with neighbour
  updates; falling blocks; item entities; weather and lightning; liquids
  with buckets, lily pads and glass bottles; scheduled block ticks.
- `GuiInventory` and `GuiContainerCreative` (every click mode, drag-spread,
  double-click, number and drop keys, tabs, search, scrolling, destroy
  slot), in single player and against a server.
- Crafting: `CraftingManager`'s 319 recipes in vanilla's order and
  `findMatchingRecipe` (tool repair, shaped, shapeless and the special
  recipes), checked against the Java classes run as an oracle on 6838
  grids; the inventory's 2×2 grid with `SlotCrafting` (shift-click, number
  and drop keys, buckets given back) and the crafting table's 3×3
  (`ContainerWorkbench` / `GuiCrafting`: its slots and shift-click ranges,
  the grid thrown out on closing, `canInteractWith`, its own window id and
  transaction numbers), in single player and against a server.
- Chests: placement turning both halves (`onBlockPlacedBy`, `onBlockAdded`
  → `func_149954_e`), the tile entity's `Items` / `CustomName` in the
  chunk, `ContainerChest` / `GuiChest` for single and large chests
  (`InventoryLargeChest`'s order and name, a block on top keeping it shut,
  shift-click ranges, `canInteractWith`), the stacks spilled when it
  breaks, the lid count and its sounds; in single player (saved and
  reloaded) and against a server (`S2D` type 0, `S24`). Drawn by
  `TileEntityChestRenderer` / `TileEntityEnderChestRenderer` with
  `ModelChest` / `ModelLargeChest` (facing, pairs, the lid swinging, the
  trapped / Christmas / ender textures), and as items in slots, in the hand
  and on the ground (`TileEntityRendererChestHelper`).
- Furnaces: `FurnaceRecipes`' 22 recipes with their experience and
  `getItemBurnTime`; placement facing the placer and `onBlockAdded`
  (`func_149930_e`); the tile entity's `BurnTime` / `CookTime` / `Items` /
  `CustomName` in the chunk; `updateEntity` every tick (fuel lit only for
  something that smelts, a lava bucket's bucket left behind, a full output
  stopping it); the block switching to `lit_furnace` and back with its tile
  entity and light; `ContainerFurnace` / `GuiFurnace` (shift-click routing,
  the output paying its experience in every click mode, the flame and the
  arrow); the stacks spilled when it breaks; in single player (saved and
  reloaded while burning) and against a server (`S2D` type 2, `S31`).
- Dispensers and droppers as containers: placement facing the placer six
  ways (`BlockPistonBase.func_150071_a`) after `onBlockAdded`
  (`func_149938_m`), the stack's name; the tile entity (`Trap` /
  `Dropper`) with `Items` / `CustomName` in the chunk;
  `ContainerDispenser` / `GuiDispenser` (the 3×3 slots, shift-click
  ranges, `canInteractWith`); the stacks spilled when it breaks; in single
  player (saved and reloaded) and against a server (`S2D` types 3 and 10).
  Nothing is dispensed: that needs redstone power (see Not implemented).
- Ender chests: the player's `InventoryEnderChest` read from and written
  to `EnderItems` and kept through death; `BlockEnderChest` opening it in
  a chest's window ("container.enderchest", shut by a normal cube on top,
  nothing spilled when broken); the tile entity (`EnderChest`) with its
  player count and lid; the window closing out of reach or once the chest
  is gone; in single player (saved and reloaded, the same stacks in every
  ender chest) and against a server (`S2D` type 0, the server's ender
  inventory).
- Display ticks: `doVoidFogParticles` and the blocks' `randomDisplayTick`
  (torches, lit furnaces, fire, water and lava, leaves in the rain,
  redstone, portals, mycelium, ender chests, enchanting tables, the end
  portal, brewing stands) with their particles and sounds and OptiFine's
  particle switches; redstone ore lighting up when hit, walked on or used
  and going out on a random tick; in single player and against a server.
  Not every particle kind is ported (see Known divergences).
- Random ticks of the blocks that grow, spread, melt and decay (single
  player; on a server they are the server's): grass and mycelium, ice and
  snow (by block light), leaves decaying once a broken log or leaf marked
  them, saplings growing every vanilla tree (2×2 giant spruce, giant jungle
  and dark oak), wheat / carrots / potatoes / stems / nether wart / cocoa
  at vanilla's rates, farmland wetting and drying, mushrooms, reeds,
  cactus, vines, and the other plants dropping when they can't stay; with
  the server's night darkening (`calculateSkylightSubtracted`) and the
  ticked chunks following the render distance. Unit-tested against the
  Java values; leaves decaying and farmland drying were run in the release
  build.
- Bone meal (`ItemDye.func_150919_a` on the eight `IGrowable` blocks):
  saplings (45 %, then their mark or tree), crops and stems (two to five
  stages), cocoa, grass (128 random walks growing tall grass and the
  biome's flowers), mushrooms (40 %, then a big mushroom or the mushroom
  back), tall grass and ferns into double plants, double flowers dropping a
  copy; one taken in survival, none in creative; effect 2005's sparkles.
  In single player; against a server the client only swings and the
  server grows. Unit-tested against the Java values; run in the release
  build in single player (grass, a sapling grown into an oak, tall grass
  into double tall grass) and against the reference server (a sapling
  grown into an oak, the stack in step with the server's).
- Fire (`BlockFire`): `onBlockAdded` (a portal lit in an empty obsidian
  frame, `BlockPortal.func_150000_e`; otherwise out without support, or
  updated in 30 to 39 ticks); `updateTick`, scheduled and on random ticks
  (aging, rain putting it out, burning out with nothing to burn, for ever
  on netherrack, `func_149841_a` catching the six blocks beside it, the
  spread into the air around what burns by `func_149843_e`'s table, the
  difficulty and humid biomes); game rule `doFireTick`; still lava setting
  fire (`BlockStaticLiquid.updateTick`); the fire a lightning bolt sets
  (`EntityLightningBolt`: on Normal and Hard where it strikes, and at each
  flicker). In single player; against a server the server burns.
  Unit-tested against the Java values; run in the release build: a plank
  floor lit four times (twice burning holes down to the dirt and
  spreading, twice going out after a plank or two), a tall-grass field lit
  nine times (still burning 15 to 25 seconds later in six, out in three),
  a portal lit in an obsidian frame built in the game. Primed TNT is
  missing (see Known divergences).
- Multiplayer core: every protocol 5 packet's codec, offline login, chunks
  and block changes, the local player's movement / digging / placing /
  attacking, other players (movement, sneaking, equipment, name tags,
  animations, block-break cracks), items and falling blocks from the
  server, chat both ways, player-inventory sync (`C0E` / `S32` / `C0F`,
  `C10`, `C0D`, `S2F` / `S30`), the game-mode switch of an open inventory,
  the Tab player list and the scoreboard (`S38`, `S3B`–`S3E`: the sidebar,
  list scores and team colours, drawn by vanilla's overlay and
  CheatBreaker's Player List and Scoreboard mods).
- Options files (`options.txt`, `optionsof.txt`, `optionsshaders.txt`),
  resource packs, audio.
- The server list: `servers.dat`, `ServerAddress` with its SRV lookup
  (`_minecraft._tcp.<host>`, the first record's port and target with
  JNDI's trailing dot), `OldServerPinger`'s steps (blank while connecting,
  "Pinging...", the info, the round trip; "Can't connect to server." for a
  refused connection; the legacy `0xFE 0x01` ping when the connection
  closes before the info), the icons saved back. Run in the release build
  on a 17-server list (servers reachable only through SRV included): the
  live ones answered with MOTD, players, icon and version, and joining one
  through its SRV record reached its login.
- Online-mode login: `CryptManager` (the shared key, the server hash as
  Java's signed `BigInteger` hex, RSA PKCS#1 v1.5 for
  `C01PacketEncryptionResponse`, AES/CFB8 on both directions of the
  connection) and `NetHandlerLoginClient.handleEncryptionRequest` with
  authlib's `joinServer` (its errors mapped as authlib maps them; a LAN
  server lets a failure pass). Checked against the NIST / FIPS vectors and
  against the reference server in online mode (`tools/mpserver --online`):
  the hash the server checked was the one the client sent, the server
  decrypted the encryption response, and the release build reached the
  world through the cipher; joined directly with an offline session, the
  real session server's refusal showed as vanilla's "Failed to login:
  Invalid session (Try restarting your game)".

**Implemented but not fully tested**:

- Microsoft accounts: the sign-in (device code, Xbox Live, XSTS,
  Minecraft services, profile, renewal with the refresh token), the saved
  accounts and switching between them in CheatBreaker's account list. The
  device-code request was run against Microsoft (the code shown in the
  game); the steps after it need a real account signing in and have only
  been unit-tested on the answers' shapes (see Known divergences).

- Multiplayer: explosions, server particles / sounds / effects, XP and
  food updates, respawning after death, abilities, `S2B` rain and
  thunder, attacking other players (`C02`), kick and disconnect screens
  against a live server (unit-tested only), more than two players.
- Files written by the port opened by the Java client (they round-trip in
  the port and follow vanilla's layout).
- Skins and capes (`SkinManager`, authlib's `getTextures` with the
  session server's signature, `ImageBufferDownload`, OptiFine's capes,
  `RenderPlayer`'s cape and ears): unit-tested, and run in the release
  build with `--skin-fixtures` answering every request from a folder (the
  client player's skin and profile cape, OptiFine capes on it and on
  another player on a server). Mojang's session and texture servers and
  `s.optifine.net` themselves were not contacted in the tests.

**Partially implemented**:

- Random block ticks: the pass and the plants, grass, leaves, ice and
  snow (above), flowing liquids, still lava, fire and lit redstone ore
  respond; portals spawning pigmen and the redstone blocks' ticks
  (torches, buttons, pressure plates, detector rails, tripwire) do not.
- Entities from a server: players, items, falling blocks and lightning
  only.
- Container windows: the player's own, the crafting table's, chests',
  ender chests', furnaces', dispensers' and droppers'; any other `S2D`
  window (hopper, enchanting table…) is closed again at once.
- Furnaces: no comparator output, no smelting achievements or statistics.
- Dispensers and droppers: their inventory only; a powered one dispensing
  (`func_149941_e` with the `IBehaviorDispenseItem` registry, a dropper
  pushing into the inventory in front) waits on redstone; no comparator
  output.
- Particles: the display ticks', digging, rain and bone meal's, crits and
  their bursts, spells, notes, hearts, puffs, clouds, wakes, snow and item
  fragments (splash potions, eating, snowballs, slime) are ported; the
  large and huge explosions, fireworks, footsteps and a broken tool's
  crumbs are not.
- Creative lists: no brewed potions or enchanted books; search uses the
  display name only.
- Rendering: the sky planes are drawn per pixel as unbounded planes
  (vanilla's lists end 384 blocks out), the clouds are rebuilt every frame
  rather than every 20 ticks (the same picture), and OptiFine's custom
  colours (`CustomColorizer`) are not loaded; fire
  and double plants approximated; smooth lighting matches vanilla up to the order floats
  are summed in; OptiFine's Better Grass is not ported and the inventory
  draws leaves fancy in Fast graphics; the item atlas has no mipmaps, and
  the block atlas skips `fixTransparentPixels` (it only colours pixels the
  alpha test discards) and halves 32-pixel textures one level further
  than vanilla's 2×2; of the tile entities with a renderer of
  their own only chests and ender chests are drawn (signs, mob spawners,
  skulls, moving pistons, the enchanting table's book, end portals and
  the beacon beam are not); anvil and dragon-egg item models boxed. The
  enchantment glint is drawn without a depth buffer in the GUI (see
  Known divergences).
- CheatBreaker: main menu, pause menu, key bindings, resource packs,
  unsafe-server list, the mod menu and HUD editor, and 18 of the mods
  (ToggleSprint, Potion Effects, Armor Status, Key Strokes, Scoreboard,
  Player List, Chat, Particles, CPS, FPS, Memory Usage, Potion Counter,
  Combo Counter, Sprint Reset Counter, Reach Display, Server Address,
  Clock, Saturation); the others (Coordinates, the minimap, Boss bar,
  Cooldowns, Nick Hider…) and the cosmetics are not built; of Pack Tweaks
  only Clear Glass and Fire on Entities are followed.

**Not implemented**: mobs and AI, XP orbs, projectiles, primed TNT,
vehicles, paintings and item frames; the Nether and the End (a lit portal
takes no one anywhere); redstone (so nothing is dispensed); tile
entities and container screens other than the crafting table, chests,
ender chests, furnaces, dispensers and droppers (hoppers, enchanting,
brewing, anvils, beacons);
achievements and statistics; structures and the bonus chest; F3 screen
and single-player commands; music; sleeping; the shader pipeline; the
CheatBreaker WebSocket.

**Technically blocked**: reference screenshots from the Java client need
its LWJGL 2 natives set up (not attempted).

---

## Proven by tests

These properties are asserted against exact values taken from the Java source,
so they hold unconditionally.

### NBT

| Property | Status | Test |
|---|---|---|
| 12 tag types, ids 0–11 | `[x]` | `type_ids_match_nbt_types_table` |
| Root tag is unnamed compound (type 10) | `[x]` | `root_tag_is_unnamed_and_typed_10` |
| Big-endian fixed-width primitives | `[x]` | `big_endian_int_encoding`, `float_encoding_preserves_bits` |
| Modified UTF-8: NUL as `C0 80` | `[x]` | `nul_is_encoded_as_c0_80` |
| Modified UTF-8: astral as CESU-8 (6 bytes) | `[x]` | `cesu8_matches_expected_bytes` |
| 65 535-byte string limit | `[x]` | `java_specific_max_boundary` |
| Nesting depth capped at 512 | `[x]` | `nesting_exactly_at_limit_is_allowed` |
| Size tracker budget | `[x]` | `size_tracker_enforces_budget` |
| Gzip round-trip | `[x]` | `roundtrip_gzip` |

Byte-identical to vanilla for the round-trip cases tested.

### Protocol codecs

| Property | Status | Test |
|---|---|---|
| VarInt encoding, all size classes | `[x]` | `var_int_known_wire_encodings` |
| VarInt size table matches vanilla | `[x]` | `var_int_size_matches_vanilla_table` |
| VarInt: `i32::MIN` → `80 80 80 80 08` | `[x]` | `var_int_known_wire_encodings` |
| VarInt over-long rejected (6 bytes) | `[x]` | `var_int_overlong_is_rejected` |
| VarLong, 10-byte bound | `[x]` | `var_long_roundtrip` |
| UTF-8 (not modified UTF-8) strings | `[x]` | `string_is_utf8_not_modified_utf8` |
| 32 767-byte string cap | `[x]` | `oversized_string_is_rejected_on_write` |
| UUID as two big-endian longs, MSB first | `[x]` | `uuid_writes_msb_first` |
| NBT-in-packet: `-1` for absent | `[x]` | `nbt_none_writes_minus_one` |
| Packet ids for all 4 states | `[x]` | `every_play_packet_is_in_play_state` |

### Physics

| Property | Status | Test |
|---|---|---|
| `sin`/`cos` from the 65 536-entry table | `[x]` | `sin_table_matches_java_formula` |
| `floor_double` ≠ cast for negatives | `[x]` | `floor_differs_from_cast_on_negatives` |
| `bucket_int` = floor division (chunk coords) | `[x]` | `bucket_int_matches_chunk_coords` |
| `calculate_log_base_two` = highest set bit | `[x]` | `log_base_two_is_highest_set_bit` |
| AABB offsets: Y→X→Z resolution | `[x]` | `y_offset_blocks_descent_onto_floor` |
| AABB intersection is strict (touching ≠ overlap) | `[x]` | `intersection_is_strict` |
| Ray intercept face numbering 0–5 | `[x]` | `intercept_hits_near_face` |
| `onGround` requires downward motion | `[x]` | `moving_up_does_not_set_on_ground` |
| Step-up climbs and reverts | `[x]` | `step_up_climbs_a_single_block` |
| Sneak ledge check, players only | `[x]` | `sneaking_player_does_not_walk_off_ledge` |
| Web slowdown factors | `[x]` | `web_vertical_factor_is_the_odd_float` |

### Chunk storage

| Property | Status | Test |
|---|---|---|
| Nibble index `y<<8 | z<<4 | x` | `[x]` | `index_layout_is_y_shl8_z_shl4_x` |
| All 4 096 nibble slots independent | `[x]` | `all_4096_positions_are_independent` |
| Block ids 0–4095 via LSB + MSB nibble | `[x]` | `maximum_extended_id_is_4095` |
| Stale MSB cleared when lowering an id | `[x]` | `msb_is_cleared_when_lowering_to_a_small_id` |
| Section reference counting | `[x]` | `ref_count_tracks_non_air_blocks` |
| Nether sections have no skylight | `[x]` | `nether_section_has_no_skylight` |
| Height map / skylight generation | `[x]` | `height_map_and_skylight`, `transparent_blocks_attenuate_skylight_by_one` |
| `relightBlock` events in vanilla order | `[x]` | `placing_above_height_raises_it_and_emits_events` |
| `fillChunk` network layout (LSB, meta, block light, sky, MSB, biomes) | `[x]` | `fill_chunk_roundtrip` |

### Anvil

| Property | Status | Test |
|---|---|---|
| 8 KiB header, 4 KiB sectors | `[x]` | `new_file_has_8k_header` |
| Sector count `(len + 5) / 4096 + 1` | `[x]` | `sector_count_formula_matches_vanilla` |
| First-fit reuse of freed sectors | `[x]` | `growing_chunk_moves_and_frees_old_sectors` |
| gzip (1) and zlib (2) payloads | `[x]` | `reads_gzip_payloads`, `write_then_read_roundtrip` |
| `r.<x>.<z>.mca` naming with negative coords | `[x]` | `cache_maps_chunks_to_region_files` |
| Chunk NBT layout (`Level`, `Sections`, …) | `[x]` | `nbt_roundtrip_preserves_everything` |
| Saves queued for the writer thread (`ThreadedFileIOBase`): read back from the queue, counted as saved, the last save of a chunk kept, all on disk once the loader closes; a read-only loader refuses to save | `[x]` | `queued_saves_read_back_and_reach_the_disk`, `the_newest_queued_copy_is_the_one_read`, `save_and_load_through_region_files` |
| Real 1.7.10 save: 38 745 chunks load, save, reload identically | `[x]` | `inspect_world` example (manual) |

### World generation

Compared with the original classes run on a JDK 8 as an oracle
(`crates/mc-world/tests/data/gen/oracle/Oracle.java`); fixtures are gzip
dumps, see that folder's README.

| Property | Status | Test |
|---|---|---|
| Biome layer output, default / largeBiomes / amplified / default_1_1 | `[x]` | `biome_layers_match_vanilla_*` in `worldgen_oracle.rs` |
| 300×300 biome area (seed 42) | `[x]` | `biome_layers_match_vanilla_wide_area` |
| Chunk blocks + metadata + biomes after surface, caves, ravines | `[x]` | `chunks_match_vanilla_*` (16 chunks incl. mesa, bryce, spikes, mega taiga, savanna M) |
| Flat preset parsing / printing, layer clamping, unknown ids → air | `[x]` | `gen::flat` tests |
| Spawn on grass in a spawn biome | `[x]` | `spawn_is_on_grass_in_a_spawn_biome` |
| Generated chunks save and reload identically | `[x]` | `generates_saves_and_reloads_identical_chunks` |
| Population: blocks, metadata, chest loot, spawners, scheduled ticks | `[x]` | `population_matches_vanilla_*` in `populate_oracle.rs` (4×4 area + 25 biome areas) |
| Chunks populate once +x/+z/+xz neighbours load | `[x]` | `chunks_are_populated_once_their_neighbours_load` |
| Material `replaceable` from subclass constructors (air, liquids) | `[x]` | `block::tests` |

### Client files and status ping

| Property | Status | Test |
|---|---|---|
| `options.txt` round-trips, unknown lines kept verbatim | `[x]` | `round_trips_through_text` |
| Key bindings as `key_<description>:<LWJGL code>`, mouse as `-100 + button` | `[x]` | `codes_names_and_storage` |
| Key list order: translated category, then description (`KeyBinding.compareTo`) | `[x]` | `sorted_by_category_then_description` |
| `Keyboard.getKeyName` names for LWJGL 2 codes | `[x]` | `codes_names_and_storage` |
| `GuiIngameMenu` button ids and positions (singleplayer and multiplayer) | `[x]` | `singleplayer_layout_has_lan_and_half_width_server_list`, `multiplayer_layout_puts_mods_in_place_of_lan` |
| `servers.dat` (uncompressed NBT) round trip | `[x]` | `servers_dat_round_trips` |
| Status ping, modern and legacy `0xFE 0x01` | `[x]` | `status_query_round_trip`, `legacy_ping_parses_section_one_reply` |
| Ping steps: info then round trip, a missing pong keeping the info, the legacy ping after a connection closed before the info, none after a refused one | `[x]` | `a_ping_takes_the_info_then_the_round_trip`, `a_ping_without_a_pong_keeps_the_info`, `a_connection_closed_before_the_info_tries_the_legacy_ping`, `unreachable_server_reports_failure` |
| SRV lookup: the query, the answer's first SRV record (behind a CNAME, compressed target), NXDOMAIN / other codes / strays, truncation retried over TCP, `resolv.conf` servers, the trailing dot | `[x]` | `the_query_asks_for_srv_with_recursion`, `the_first_srv_record_of_the_answer_is_taken`, `response_codes_and_strays`, `a_server_is_asked_over_udp_then_tcp_when_truncated`, `nameservers_come_from_resolv_conf`, `names_print_absolute`, `a_missing_record_is_none` |
| `ServerAddress` parsing (`host`, `host:port`, `[ipv6]:port`, SRV only without a port) | `[x]` | `addresses_parse_like_server_address` |
| `optionsof.txt`: OptiFine's key order (`ofRenderDistanceChunks` first, `ofFullscreenMode` before `ofFastMath`), `Config.limit` clamping, Java float text | `[x]` | `round_trips_through_text`, `keys_are_unique_and_parse_clamps`, `floats_print_like_java` |
| OptiFine option cycling (fog, autosave, animated water/lava, AA, translucent blocks, single-processor rules) | `[x]` | `optifine_options_cycle_like_game_settings`, `aa_slider_does_not_store` |
| Fullscreen (F11, `Minecraft.toggleFullscreen` / `func_152348_aa`): the desktop mode, or OptiFine's Fullscreen Mode as `Config.getDisplayModes` / `checkDisplayMode` pick it; CheatBreaker's "Borderless Fullscreen" and "Unfullscreen when Unfocused"; the launch size back on leaving | `[~]` | `fullscreen_mode_follows_config_check_display_mode`; release build with a hidden window (before the switch below): F11 on the title screen and in game gives 1920×1080 in both kinds, F11 again 854×480 |
| LWJGL's display modes on Windows (`getDesktopDisplayMode`, `getAvailableDisplayModes` without indexed modes, `nSwitchDisplayMode` asking for the size, depth and refresh rate alone, `resetDisplayMode` only after a switch) | `[~]` | `a_switch_asks_for_the_size_depth_and_rate_alone`, `the_desktop_mode_and_the_listed_ones_read_back`, `the_driver_would_take_the_desktop_mode` (a `CDS_TEST` dry run: every listed mode passed on an RTX 5060), `a_display_that_never_switched_leaves_the_desktop_alone`; not yet watched on the real screen |
| `optionsshaders.txt`: `Properties` escapes, `PropertiesOrdered` key order, the `TexMagFil*` load/store quirk | `[x]` | `new_file_is_written_in_property_order`, `load_keeps_file_order_and_quirks`, `properties_round_trip_escapes` |
| `shaderpacks` listing (`listOfShaders`) and the pack-loaded rule (`Config.isShaders`) | `[x]` | `packs_are_listed_and_loaded_like_shaders` |
| `resourcePacks` in `options.txt` (JSON list, lowest priority first) | `[x]` | `round_trips_through_text` |
| `options.txt`, `optionsof.txt`, `optionsshaders.txt` and CheatBreaker's profiles in the platform's charset, as `FileReader` / `FileWriter` use it (windows-1252 as Java's `MS1252`, other Windows code pages through Windows, `?` for what the charset lacks); a file that is valid UTF-8 read as UTF-8 | `[x]` | `windows_1252_decodes_as_java_does`, `windows_1252_writes_question_marks_for_what_it_lacks`, `files_that_are_utf8_are_read_as_utf8`, `other_code_pages_go_through_windows`, `options_are_read_and_written_in_javas_charset`, `a_file_in_javas_charset_is_read_not_replaced`, `profiles_are_read_and_written_in_javas_charset` |
| Resource pack scan: zip/folder packs, `pack.mcmeta` description as formatted text, CB pack folders and "Back to …" entries | `[x]` | `scans_packs_folders_and_descriptions` |
| The pack list read off the game thread and watched every second; only the ZIP's directory and its two entries read, cached by path, length and time; icons decoded there (at most 256 px) and uploaded 2 ms a frame | `[x]` | `a_changed_pack_is_read_again_and_the_others_come_from_the_cache`, `the_worker_lists_watches_and_stops`, `big_icons_are_scaled_down_and_bad_ones_skipped`, `reads_stored_and_deflated_entries` |
| ZIP reading (stored and deflated entries) | `[x]` | `reads_stored_and_deflated_entries` |

Java's `String.compareTo` orders UTF-16 code units and Rust's `str` orders
UTF-8 bytes; the two only differ for characters above U+FFFF against
U+E000–U+FFFF, which no translation of a key category or name uses.

### Single-player gameplay

Asserted against numbers worked out from the Java source (speeds, tick
counts, random draws), in `mc-client` (`game`, `entity::*`, `weather`)
and `mc-world` (`block::place`, `block::drops`, `celestial`).

| Property | Status | Test |
|---|---|---|
| Walking, sprinting and jump apex as vanilla | `[x]` | `walking_speed_matches_vanilla`, `sprinting_is_thirty_percent_faster`, `jump_apex_matches_vanilla` |
| Fall damage; creative flight without it; sneaking stops at ledges | `[x]` | `long_falls_hurt`, `creative_players_take_no_fall_damage_and_can_fly`, `sneaking_stops_at_ledges` |
| Mining time from hardness and tool; creative instant break; drops | `[x]` | `survival_mining_takes_time_and_drops_the_block`, `a_pickaxe_mines_stone_faster_and_drops_cobblestone`, `creative_breaks_blocks_instantly_without_drops` |
| Placement consumes in survival only; not inside the player | `[x]` | `placing_a_block_consumes_it_in_survival_only`, `blocks_cannot_be_placed_inside_the_player` |
| `onItemUse` of every block-placing item, metadata, entity test, sounds | `[x]` | 54 tests in `block::place` |
| Neighbour changes: cactus breaks with its effect, a door drops once, a double plant goes whole | `[x]` | `a_cactus_breaks_off_when_a_block_is_set_beside_it`, `a_door_drops_once_when_the_floor_under_it_goes`, `a_double_plant_goes_whole_when_its_soil_goes` |
| Falling tick rates: sand 2, dragon egg 5 | `[x]` | `sand_falls_after_two_ticks_and_a_dragon_egg_after_five` |
| Flint and steel lights fire; a click on the face puts it out | `[x]` | `flint_and_steel_lights_a_fire_that_a_click_puts_out` |
| Hoe tills with the farmland's step sound | `[x]` | `a_hoe_tills_dirt_into_farmland_with_its_step_sound` |
| Client-only `onItemUse` results (beds) don't restart the equip animation | `[x]` | `only_what_the_client_places_itself_restarts_the_equip_animation` |
| Item entities: fall, merge, despawn at 6000 ticks | `[x]` | `items_fall_and_come_to_rest`, `matching_stacks_merge_into_the_larger`, `items_despawn_after_five_minutes` |
| Weather clock and strengths (`updateWeather`, `calculateInitialWeather`) | `[x]` | `rain_fades_in_over_a_hundred_ticks_once_its_timer_runs_out`, `a_world_saved_in_a_storm_starts_at_full_strength`, `an_expired_timer_is_redrawn_without_flipping`, `thunder_is_weighted_by_rain` |
| Rain splashes, smoke, rain sound counter | `[x]` | `rain_splashes_around_the_player_and_plays_its_sound`, `rain_splashes_are_tiny_drops_that_soon_vanish`, `smoke_darkens_through_its_tiles_and_fades_in` |
| Lightning: thunder once, flicker count, strike, sky flash | `[x]` | `a_bolt_thunders_once_and_flickers_out`, `a_bolt_strikes_the_player_and_lights_the_sky`, `lightning_flashes_the_sky_pale_blue` |
| `renderSky`: the upper plane, the sunrise fan, sun, moon phases, the 1500-point star field (`Random(10842)`), the void under the horizon (`World.getHorizon`: 0 in a flat world) and the horizon plane; the End's sky box; OptiFine's Sky / Sun & Moon / Stars and CheatBreaker's Show Bottom Sky Layer | `[~]` | `star_field_matches_render_stars`, `stars_come_out_at_night_and_clouds_darken`, `sunrise_only_at_dawn_and_dusk`, `block_shader_validates`; screenshots |
| `renderClouds` / `renderCloudsFancy`: Fast planes and Fancy boxes (depth pre-pass), drift of 0.03 a tick, `getCloudColour`, OptiFine's Clouds and Cloud Height, drawn before the terrain below 128 or after the world above | `[~]` | `clouds_option_follows_optifine`, `clouds_drawn_below_or_above_but_not_between`; screenshots |
| `isWet`: rain puts out a burning player | `[x]` | `rain_puts_out_a_burning_player` |
| Hearts flash for 20 ticks after a loss, 1 after a gain (`setPlayerSPHealth`) | `[x]` | `the_hearts_flash_after_a_loss_and_blink_once_after_a_gain` |
| Fancy-graphics vignette (`renderVignette`: `GL_ZERO, GL_ONE_MINUS_SRC_COLOR`, eased 1% a frame towards `1 − getBrightness`) | `[~]` | `the_vignette_eases_towards_the_dark`; screenshots |
| Rain sheets: column hash in Java `int` arithmetic | `[x]` | `column_hash_wraps_like_java_ints` |
| Liquids: spread of 7, nearest way down, new sources, stone / cobblestone / obsidian, tick rates 5 and 30 | `[x]` | 8 tests in `block::liquid`, `lava_meeting_water_hardens_with_a_fizz`, `flowing_water_washes_a_torch_away_and_drops_it` |
| Buckets, lily pads, glass bottles (`onItemRightClick` ray trace) | `[x]` | `a_bucket_scoops_up_a_water_source_and_pours_it_back_out`, `a_creative_bucket_neither_fills_nor_empties`, `one_bucket_of_a_stack_fills_and_finds_a_free_slot_or_is_thrown`, `a_lily_pad_floats_on_a_water_source`, `a_glass_bottle_fills_with_water_into_the_inventory` |
| Pending ticks: order, 1000 a tick, `TileTicks` round trip | `[x]` | `entries_run_by_due_time_then_priority_then_age_once_each`, `at_most_a_thousand_run_a_tick`, `tile_ticks_round_trip_with_the_remaining_delay` |
| `Container.slotClick`: every mode, three-stage drag, double-click order, armour rules | `[x]` | 13 tests in `gui::inventory`, 7 in `gui::creative` |
| Creative throws: 200 limit, +20 a throw, −1 a tick, age 4800 | `[x]` | `creative_screen_drops_are_limited_and_short_lived` |

### Crafting

Compared with `CraftingManager` run on a JDK 8 as an oracle
(`crates/mc-item/tests/data/crafting/RecipeOracle.java`, see the README
there), plus unit tests in `mc-item::crafting`, `gui::inventory` and
`gui::crafting`.

| Property | Status | Test |
|---|---|---|
| The 319 recipes in vanilla's order (the comparator's sort), shapes, wildcards, outputs, `getRecipeSize` | `[x]` | `the_recipe_list_is_vanillas` in `crafting_oracle.rs` |
| `findMatchingRecipe` on 6838 grids: both grid sizes, moved and mirrored shapes, shapeless in any order, one-cell changes, random grids, tool repair, armour dyeing, firework stars / fades / rockets, book and map cloning, map extending | `[x]` | `grids_craft_what_vanilla_crafts` |
| `SlotCrafting.onPickupFromSlot`: one of each stack, buckets back to the inventory or grid, the result recomputed | `[x]` | `a_cake_gives_its_milk_buckets_back`, `the_grid_crafts_into_the_result_slot` |
| The result slot: whole stack only, shift-click until the grid runs out, number and drop keys craft; grid changes recompute | `[x]` | `right_click_takes_the_whole_result`, `shift_click_crafts_until_the_grid_runs_out`, `number_keys_and_the_drop_key_craft_too`, `grid_changes_recompute_the_result` |
| `ContainerWorkbench`: 46 slots where vanilla puts them, 3×3 recipes, `transferStackInSlot` ranges, a cake giving its buckets back | `[x]` | `slots_match_container_workbench`, `the_table_crafts_three_by_three_recipes`, `shift_clicks_follow_container_workbench`, `a_cake_gives_the_buckets_back` |
| `onContainerClosed` throws the cursor and the grid; a window the server already replaced or closed is left alone | `[x]` | `closing_throws_the_cursor_and_the_grid`, `a_window_closed_already_is_left_alone` |
| `BlockWorkbench.onBlockActivated` → `displayGUIWorkbench` (window ids 1–100); `canInteractWith`: the table gone or the feet more than 8 blocks from its centre | `[x]` | `a_crafting_table_opens_its_window_and_closes_when_out_of_reach`, `window_ids_run_from_1_to_100` |
| `S2D` type 1, `S30` / `S2F` / `S32` for the open window, `S2E`, clicks with the window's own transaction numbers | `[x]` | `a_crafting_table_window_from_the_server`, `clicks_go_to_the_tables_window` |

### Chests

Unit tests in `mc-world::block::place`, `game::chest`, `gui::chest`,
`game::remote`, `mc-render::model`, `mc-render::mesh` and
`render::tile_entity`, with values worked out from the Java classes.

| Property | Status | Test |
|---|---|---|
| `BlockChest.onBlockPlacedBy`: facing from the yaw, the pair turned with it, no third chest, a trapped chest is another kind | `[x]` | `chests_turn_to_the_placer_and_pair_up` |
| `func_149954_e` (from `onBlockAdded`): alone, backs to opaque blocks (leaves count, glass doesn't); a pair keeps the other half's side unless walled | `[x]` | `chests_turn_their_backs_to_opaque_blocks`, `a_chest_set_turns_and_gets_its_tile_entity` |
| `ContainerChest`: 63 / 90 slots where vanilla puts them, clicks, `transferStackInSlot` ranges, closing throws the cursor only | `[x]` | `slots_match_container_chest`, `clicks_move_stacks_in_and_out_of_the_chest`, `shift_clicks_follow_container_chest`, `closing_throws_the_cursor_and_keeps_the_chest`, `clicks_go_to_the_chests_window` |
| `func_149951_m` / `InventoryLargeChest`: the −X / −Z half first, "container.chestDouble", a normal cube on either half keeping it shut; `displayGUIChest`; the window written back into the tile entities | `[x]` | `opening_a_pair_shows_both_chests_and_writes_them_back`, `a_block_on_top_keeps_a_chest_shut`, `a_named_chest_shows_its_name` |
| `BlockChest.breakBlock`: every stack in parts of 10–30 from inside the block, tossed up, tags kept, no pickup delay | `[x]` | `breaking_a_chest_spills_what_it_holds` |
| `TileEntityChest.updateEntity`: the lid a tenth a tick, the open sound at angle 0 and the close sound below half, from the leading half at the pair's middle; `S24` event 1 only for the block it names | `[x]` | `the_lid_opens_and_shuts_with_sounds_from_the_leading_half`, `a_servers_block_event_moves_the_lid` |
| `S2D` type 0 (`InventoryBasic` of the server's name and size), `S30` / `S2F` for its slots, clicks, `C0D`, `S24`, a silent client world | `[x]` | `a_chest_window_from_the_server` |
| `ModelChest` / `ModelLargeChest`: boxes and texture layout (64×64 / 128×64), the knob turning with the lid | `[x]` | `chest_models_follow_the_texture_layout`, `the_knob_turns_with_the_lid`, `model_faces_match_what_render_draws` |
| `TileEntityChestRenderer`: facing 2–5, the pair drawn by its −X / −Z half and moved over both blocks, the lid eased as `1 − (1 − f)³`; the trapped, Christmas, double and ender textures | `[x]` | `the_knob_faces_the_way_the_chest_does`, `a_pair_is_drawn_over_both_blocks`, `the_lid_eases_open`, `chest_textures_follow_the_kind_and_the_pair` |
| `WorldRenderer.tileEntityRenderers`: the blocks with a special renderer listed per chunk; render type 22 makes no geometry and no damage cracks | `[x]` | `chests_are_left_to_their_tile_entity_renderer` |

### Furnaces

Unit tests in `mc-item::smelting`, `mc-world::block::place`,
`game::furnace`, `gui::furnace` and `game::remote`, with values worked out
from the Java classes.

| Property | Status | Test |
|---|---|---|
| `FurnaceRecipes`: the 22 recipes (wildcard damage, fish by damage), outputs of one, `func_151398_b` experience | `[x]` | `every_recipe_names_real_items`, `ores_food_and_blocks_smelt`, `the_output_is_worth_its_recipes_experience` |
| `getItemBurnTime`: wooden slabs 150, wooden blocks 300, coal blocks 16000, wooden tools 200, sticks, coal, lava buckets, saplings, blaze rods; nothing else burns | `[x]` | `fuel_burns_as_long_as_get_item_burn_time_says` |
| `BlockFurnace.onBlockPlacedBy` facing from the yaw; `func_149930_e` (from `onBlockAdded`): south unless walled, backs to opaque blocks | `[x]` | `furnaces_and_pistons_face_the_placer`, `furnaces_turn_their_backs_to_opaque_blocks`, `a_furnace_set_turns_and_gets_its_tile_entity` |
| `TileEntityFurnace.updateEntity`: fuel lit only when something smelts, 200 ticks an item, the cook time lost when the fire goes out, a lava bucket leaving its bucket, a full or different output stopping it | `[x]` | `fuel_burns_and_items_smelt`, `a_lava_bucket_leaves_its_bucket_and_full_output_stops_smelting` |
| `readFromNBT` / `writeToNBT`: `BurnTime` / `CookTime` shorts, `Items` with `Slot`, `CustomName`; `currentItemBurnTime` from the fuel slot | `[x]` | `the_nbt_round_trips_without_the_fuels_full_burn_time` |
| `func_149931_a`: `lit_furnace` and back with the facing and tile entity kept, no spill, light 13 | `[x]` | `a_burning_furnace_lights_up_and_keeps_its_tile_entity` |
| `BlockFurnace.breakBlock`: every stack in parts of 10–30, as a chest's | `[x]` | `breaking_a_furnace_spills_what_it_holds` |
| `ContainerFurnace`: 39 slots where vanilla puts them, the output taking nothing, `transferStackInSlot` (smeltables to the input with no fallback, fuel to the fuel slot, the output to the hotbar's end), closing throws the cursor only | `[x]` | `slots_match_container_furnace`, `shift_clicks_follow_container_furnace`, `closing_throws_the_cursor_and_keeps_the_furnace` |
| `SlotFurnace`: what leaves the output counted in every click mode (click, right click, shift-click, number key, drop key) and paid as `floor(n·xp)` plus a chance of one more, split as `getXPSplit` | `[x]` | `taking_the_output_counts_what_left_it`, `taking_output_pays_its_experience` |
| `GuiFurnace`: `getBurnTimeRemainingScaled(13)` (an unknown fuel counting 200), `getCookProgressScaled(24)`; clicks go to the furnace's window | `[x]` | `the_progress_bars_scale_like_tile_entity_furnace`, `clicks_go_to_the_furnaces_window` |
| `displayGUIFurnace`: the window kept in step with the tile entity both ways | `[x]` | `the_window_and_the_furnace_keep_in_step` |
| `S2D` type 2 (named only with `useTitle`), `S30` / `S2F` for its 39 slots, `S31` progress bars 0–2 for that window only, experience left to the server, `C0D`, `S2E` | `[x]` | `a_furnace_window_from_the_server` |

### Dispensers and droppers

Unit tests in `game::dispenser`, `gui::dispenser`, `game` and
`game::remote`.

| Property | Status | Test |
|---|---|---|
| `onBlockAdded` → `func_149938_m` (a furnace's rule, flags 2) and the tile entity made for the block: `Trap`, or `Dropper` for a dropper | `[x]` | `a_dispenser_set_turns_and_gets_its_tile_entity` |
| `onBlockPlacedBy`: `BlockPistonBase.func_150071_a` (towards the placer, up or down from within two blocks), a named stack's name | `[x]` | `a_placed_dispenser_faces_the_player_opens_and_spills`, `furnaces_and_pistons_face_the_placer` |
| `readFromNBT`: `Items` with `Slot & 255`, `CustomName` (even an empty one), `container.dispenser` / `container.dropper` | `[x]` | `the_nbt_reads_like_tile_entity_dispenser` |
| `onBlockActivated` → `func_146102_a`: vanilla's window ids, the window kept in step with the tile entity, `isUseableByPlayer` (8 blocks, the tile entity still there) | `[x]` | `the_window_and_the_dispenser_keep_in_step`, `a_placed_dispenser_faces_the_player_opens_and_spills` |
| `breakBlock`: every stack (the open window's first) in parts of 10–30 with its tag; replaced by a dropper, a new tile entity; a metadata change keeps it | `[x]` | `breaking_a_dispenser_spills_what_it_holds`, `a_dispenser_replaced_by_a_dropper_spills_and_starts_anew` |
| `ContainerDispenser`: 45 slots where vanilla puts them, `transferStackInSlot` (the dispenser to the hotbar's end, the inventory to the dispenser), closing throws the cursor only; `GuiDispenser`'s clicks | `[x]` | `slots_match_container_dispenser`, `shift_clicks_follow_container_dispenser`, `closing_throws_the_cursor_and_keeps_the_dispenser`, `clicks_go_to_the_dispensers_window` |
| `S2D` types 3 and 10 (named only with `useTitle`), `S30` / `S2F` for its 45 slots, clicks with the window's transaction numbers, `C0D`, `S2E` | `[x]` | `a_dispenser_window_from_the_server` |
| A powered dispenser or dropper dispensing (`func_149941_e`, `func_146017_i`, `IBehaviorDispenseItem`) | `[ ]` | needs redstone power |

### Ender chests

Unit tests in `player`, `game::chest` and `game`.

| Property | Status | Test |
|---|---|---|
| `EntityPlayer`'s `EnderItems` (only a list is read): `loadInventoryFromNBT` emptying every slot, `Slot & 255` past 27 dropped, an unknown item emptying its slot; `saveInventoryToNBT` in slot order, always written | `[x]` | `the_ender_chest_inventory_loads_and_saves_as_ender_items` |
| `clonePlayer`: the ender chest inventory kept through death | `[x]` | `a_placed_ender_chest_faces_the_player_and_keeps_the_players_stacks` |
| `onBlockPlacedBy` facing from the yaw; the tile entity (`EnderChest`, no stacks) made with the block | `[x]` | `an_ender_chest_opens_the_players_own_inventory`, `a_placed_ender_chest_faces_the_player_and_keeps_the_players_stacks` |
| `onBlockActivated`: a normal cube on top keeps it shut; `displayGUIChest` of the player's inventory ("container.enderchest", 27 slots, vanilla's window ids), the same stacks in every ender chest | `[x]` | `an_ender_chest_opens_the_players_own_inventory`, `a_block_on_top_keeps_an_ender_chest_shut` |
| `func_145969_a` / `func_145970_b`: the player count and the lid, its sounds from the chest's middle; no neighbour told | `[x]` | `an_ender_chest_opens_the_players_own_inventory` |
| `isUseableByPlayer` → `func_145971_a` (the chest's tile entity still there, 8 blocks); broken, it spills nothing and the window closes with the stacks kept | `[x]` | `breaking_an_open_ender_chest_closes_its_window_and_spills_nothing`, `a_placed_ender_chest_faces_the_player_and_keeps_the_players_stacks` |
| `S2D` type 0 "container.enderchest" from a server (the server keeps the inventory) | `[x]` | release build against the reference server |

### Display ticks and particles

Unit tests in `game::display`, `entity::particle`, `game` and
`game::remote`, with positions, colours, sizes and lifetimes worked out
from the Java classes.

| Property | Status | Test |
|---|---|---|
| `doVoidFogParticles`: a thousand blocks a tick, each axis off by the difference of two `nextInt(16)`; the void's dust below y 8 except in flat worlds or with `ofVoidParticles` off | `[x]` | `display_ticks_reach_blocks_around_the_player`, `the_void_shows_its_dust_low_down_except_in_flat_worlds` |
| Torches: smoke and a flame at the tip, leaning out from the wall (`0.22F`, `0.27F`) | `[x]` | `a_torch_on_a_wall_smokes_and_burns_at_its_tip` |
| Lit furnaces: smoke and a flame 0.52 in front of the mouth, never at an unlit one | `[x]` | `a_lit_furnace_flames_at_its_front_only` |
| Redstone dust (coloured by its power), lit torches and powered repeaters give off red specks; lit ore sparkles on its open faces (vanilla's `py < 0` test kept) | `[x]` | `redstone_dust_and_torches_give_off_red_specks_when_powered`, `lit_redstone_ore_sparkles_on_its_open_faces` |
| Fire: three large puffs over solid ground, two at each burning side when hanging, `fire.fire` one time in 24 | `[x]` | `fire_smokes_and_crackles` |
| Water: motes in still water, the trickle sound of flowing water, drips at y − 1.05 through a solid floor with air under it; lava: a spark and a pop under air one time in 100, the rumble one in 200 | `[x]` | `water_holds_motes_and_drips_through_its_floor`, `lava_under_the_sky_pops_and_rumbles` |
| Leaves drip only in the rain, where rain reaches them | `[x]` | `leaves_drip_only_in_the_rain` |
| Portals: four specks from either face; enchanting tables: glyphs from the bookshelves two out with nothing between | `[x]` | `a_portal_swirls_from_its_faces`, `an_enchanting_table_draws_glyphs_from_open_bookshelves` |
| `doSpawnParticle`: 16 blocks from the camera, the particle setting (decreased drops a third), OptiFine's switches | `[x]` | `particles_show_only_near_the_camera_and_as_the_options_allow` |
| `EntityFlameFX` (lit `+ f·240`, shrinking), `EntityLavaFX` (leaping, full bright, trailing smoke), `EntityReddustFX` (black is red), `EntityPortalFX` / `EntityEnchantmentTableParticleFX` (drawn back to their origin) | `[x]` | `a_flame_lights_itself_as_it_burns_down_and_shrinks`, `a_lava_spark_leaps_glows_and_trails_smoke`, `redstone_dust_takes_its_colour_and_black_means_red`, `portal_specks_return_to_where_they_were_spawned`, `enchanting_glyphs_fly_to_the_table` |
| `EntityDropParticleFX` (hanging 40 ticks, the lava drop cooling, a splash where water lands), `EntityBubbleFX`, `EntitySuspendFX`, `EntityAuraFX` | `[x]` | `a_water_drop_hangs_falls_and_splashes`, `a_lava_drop_glows_and_spreads_where_it_lands`, `bubbles_rise_and_pop_at_the_surface`, `motes_in_water_die_out_of_it`, `void_dust_drifts_slowly_through_blocks` |
| `BlockRedstoneOre`: hit (the client only with no damage left over), walked on with the step, used (the item still placed) → lit with a sparkle; `updateTick` puts it out; a server's client lights it itself | `[x]` | `redstone_ore_lights_up_when_hit_and_goes_out_on_its_update_tick`, `walking_on_redstone_ore_lights_it_where_the_steps_fall`, `using_redstone_ore_lights_it_and_the_click_goes_on_to_the_item`, `a_client_lights_the_redstone_ore_it_hits_before_the_server_says_so` |
| `EntityCritFX` (`crit` seen from 196 blocks, `magicCrit` bluer and one tile on) and `EntityCrit2FX` (three bursts of `16 × multiplier` points in the unit ball from the middle of the entity it follows) | `[x]` | `crits_fly_out_and_magic_ones_are_blue`, `a_critical_hit_bursts_for_three_ticks_from_the_middle_of_the_entity` |
| Crits from `S0B` 4 / 5 and from the player's own hit (falling, off the ground, no ladder, water, blindness or riding; an enchantment bonus against players → `magicCrit`); `playAuxSFX` 2002 (eight glass fragments, 100 swirls in the potion's colour, crosses for instant effects) and 2003 (ender eye fragments) | `[x]` | `critical_hits_and_splash_potions_throw_their_particles` |
| `EntitySpellParticleFX`: the tile cycling down from 128 / 144, the colour; `mobSpell` / `mobSpellAmbient` from the swirl colour other players' `DataWatcher` 7 / 8 carry | `[x]` | `potion_swirls_take_their_colour_and_cycle_their_tiles`, `potion_swirls_in_the_colour_the_server_says` |
| `EntityBreakingFX` (`snowballpoof`, `slime`, `iconcrack_`): a jittered quarter of the item's icon on the item layer; eating crumbs from the mouth every fourth of the last 25 ticks and 16 at the end (`S19PacketEntityStatus` 9 for other players) | `[x]` | `items_crumble_into_fragments_of_their_icon`, `crumbs_fly_from_the_mouth_over_the_last_ticks_of_eating` |
| `EntityExplodeFX` (rising puffs), `EntityCloudFX` (drawn down to a player within 2 blocks), `onDeathUpdate`'s 20 puffs | `[x]` | `death_puffs_rise_and_clouds_sink_to_a_player`, `dies_a_second_after_its_health_runs_out` |
| `EntityHeartFX` (`heart`, `angryVillager`), `EntityNoteFX` (the colour from the note) | `[x]` | `hearts_and_notes` |
| CheatBreaker's Particles module: off is vanilla; its multipliers, forced bursts, hidden kinds and spell opacity (the settings logic, not its menu) | `[x]` | `off_by_default_everything_is_vanilla`, `the_module_scales_hides_and_forces_bursts` |

### Random block ticks

Unit tests in `game::block_tick`, with light levels, rates and metadata
worked out from the Java classes.

| Property | Status | Test |
|---|---|---|
| Grass spreads onto plain dirt (not coarse) in light 9 or more, turns to dirt under an opaque block in the dark, not under glass | `[x]` | `grass_spreads_onto_lit_dirt_and_dies_under_stone` |
| Ice melts to still water at block light 12 (above 11 − 3), snow layers above 11; daylight melts neither; no drops | `[x]` | `ice_and_snow_melt_beside_a_light` |
| A broken log marks the leaves within 4 (bit 8, placed leaves keep bit 4); marked leaves 5 steps from a log decay, 4 steps away are unmarked | `[x]` | `leaves_cut_off_from_their_log_decay` |
| A sapling's first step marks it, the second grows its tree (birch logs of metadata 2); no room → the sapling back unmarked | `[x]` | `a_sapling_grows_its_tree_on_the_second_step` |
| Dark oak grows only from a 2×2 square, found from any corner | `[x]` | `dark_oak_needs_four_saplings` |
| `func_149864_n`: 10 on wet farmland, halved for crossing rows; wheat ripens in the light only and drops its seed off farmland | `[x]` | `wheat_grows_in_the_light_at_its_farmland_rate` |
| Farmland dries a step at a time and turns to dirt without a crop; water 4 off wets it | `[x]` | `farmland_dries_out_away_from_water` |
| Reeds count to 15 and grow to 3 high; without water the column drops on the next tick | `[x]` | `reeds_grow_three_high_and_drop_without_water` |
| A cactus grown beside a block breaks off (`onNeighborBlockChange` of the new block) | `[x]` | `a_cactus_growing_beside_a_block_breaks_off` |
| A grown stem puts one fruit on a free side over dirt or farmland | `[x]` | `a_grown_melon_stem_puts_one_melon_beside_it` |
| Mushrooms stop spreading at five within 4; one in bright light on stone drops on a neighbour change | `[x]` | `mushrooms_spread_over_mycelium_and_drop_in_bright_light` |
| Vines grow down their wall and not up without a block to hang on | `[x]` | `a_vine_grows_down_its_wall` |
| Nether wart ripens to 3, cocoa to 8; a ripe pod off its log drops three beans | `[x]` | `nether_wart_and_cocoa_ripen` |
| A flower that can't stay drops on its tick (`BlockBush.updateTick`) | `[x]` | `a_flower_on_stone_drops_on_its_tick` |
| The server's `skylightSubtracted` (11 at midnight) stops growth in the open, not by a light | `[x]` | `the_server_sky_darkens_at_night` |
| Only chunks within the view distance get random ticks | `[x]` | `block_ticks_reach_as_far_as_the_view_distance` |

### Bone meal

`ItemDye.func_150919_a` and the `IGrowable` methods (`func_149851_a`,
`func_149852_a`, `func_149853_b`) of the eight classes that implement it.

| Property | Status | Test |
|---|---|---|
| Which blocks take it: saplings, grass, mushrooms; crops and stems below 7; cocoa below age 2; tall grass and ferns, not the shrub; double plants other than double tall grass and large ferns, by the bottom half's kind | `[x]` | `bone_meal_takes_to_the_growable_blocks` |
| The server's use takes one and grows; the client's only answers true; nothing to grow → the use passes | `[x]` | `bone_meal_takes_to_the_growable_blocks` |
| Crops and stems: `getRandomIntegerInRange(rand, 2, 5)` stages, capped at 7; cocoa one age step, keeping its facing | `[x]` | `bone_meal_grows_crops_two_to_five_stages` |
| Saplings: `nextFloat()` compared as a double below 0.45, then the mark or the tree | `[x]` | `bone_meal_moves_a_sapling_on_45_times_in_100` |
| Tall grass → double tall grass (2), a fern → a large fern (3), the top half 8, flags 2; no room above → nothing | `[x]` | `bone_meal_turns_tall_grass_into_a_double_plant` |
| A double flower drops a copy of its kind from either half (`dropBlockAsItem_do`, `doTileDrops`) | `[x]` | `bone_meal_on_a_double_flower_drops_a_copy_of_it` |
| Grass: 128 walks of `n / 16` steps over grass, tall grass (meta 1) 7 in 8, else the biome's flower; mycelium takes none | `[x]` | `bone_meal_on_grass_grows_tall_grass_and_flowers_around` |
| Mushrooms: 40 %, then `WorldGenBigMushroom(type)` (stem meta 10, the brown cap 7 × 7 less the corners); no room or no soil → the mushroom back | `[x]` | `bone_meal_grows_a_big_mushroom_where_it_has_room` |
| Right-click: one used in survival, none in creative, 15 `happyVillager` motes (effect 2005); stone takes none | `[x]` | `bone_meal_on_grass_is_used_up_and_sparkles` |

### Fire

`BlockFire`, `BlockPortal.func_150000_e`, `BlockStaticLiquid.updateTick`
and `EntityLightningBolt`, in `game::fire` and `block::place`.

| Property | Status | Test |
|---|---|---|
| `func_149843_e`'s table: encouragement and flammability of the 23 listed blocks; acacia and dark oak stairs, dead bushes and netherrack not listed | `[x]` | `what_burns_and_how_well` |
| `onBlockAdded` and `onNeighborBlockChange`: out without a solid top or anything beside it that burns; else its update 30 to 39 ticks away | `[x]` | `fire_stays_on_a_solid_top_or_beside_what_burns` |
| Aging by `nextInt(3) / 2`, out once past 3 with nothing to burn; for ever (age 15) on netherrack; `doFireTick` off stops it | `[x]` | `fire_on_stone_burns_out_and_on_netherrack_for_ever` |
| Rain reaching the fire or a block beside it puts it out; a roof keeps it; not on netherrack | `[x]` | `rain_puts_out_fire_it_reaches` |
| `func_149841_a`: a block catches by its flammability, then turns to fire (`nextInt(age + 10) < 5`, no rain on it) or air; stone never; a log in the rain keeps the rain off its own block | `[x]` | `a_block_that_catches_becomes_fire_or_burns_away` |
| Spread over a plank floor, burning it away, never onto the stone around it | `[x]` | `fire_spreads_over_planks_and_burns_them_away` |
| Still lava's tick sets fire only beside what burns | `[x]` | `still_lava_sets_fire_beside_planks` |
| Fire in an empty obsidian frame lights a portal (metadata 1 along X, 2 along Z), from any block inside; a frame with a gap, without a top or already holding a portal block stays as it is | `[x]` | `fire_in_an_empty_frame_lights_a_portal`, `fire_lights_a_portal_in_an_obsidian_frame` |
| Lightning: fire where it strikes and at four blocks drawn around it on Normal and Hard, at each flicker on any difficulty, none with `doFireTick` off | `[x]` | `lightning_sets_fire_where_it_strikes` |
| `renderEntityOnFire`: layers up the entity's height over its width × 1.4, 0.45 apart, each 0.9 as wide and 0.03 further back, `fire_layer_0/1` in turn with U swapped every other pair, pushed back by `(int) height × 0.02`; nothing for an entity without width | `[x]` | `a_player_burns_in_five_layers`, `the_layers_start_below_pos_y_by_its_height_over_the_box`, `an_entity_without_width_draws_no_fire` |
| Another entity's burning flag (`DataWatcher` 0) from a server: a flame arrow burns | `[x]` | `projectiles_from_the_server` |

### Custom sky, animated textures and enchantment glint

OptiFine's `CustomSky` and `TextureAnimations`, vanilla's animated
textures (`TextureAtlasSprite`, `TextureClock`, `TextureCompass`) and
CheatBreaker's Enchantment Glint, in `render::custom_sky`,
`texture_animation`, `mc_render::atlas`, `cb::glint`, `gui::items`,
`render::items`, `render::player` and `gui::inventory`.

| Property | Status | Test |
|---|---|---|
| `CustomSkyLayer`'s properties: the times (a fade that does not make a day refused), `Blender`'s modes, the axis in GL order, the weather, `days` / `daysLoop`, biomes and heights eased by `transition` (`smoothFloat`), a fractional `speed` | `[x]` | `times_are_read_as_optifine_reads_them`, `times_that_do_not_make_a_day_are_refused`, `blends_read_and_set_up_as_blender_does`, `axes_are_turned_into_gl_order`, `the_weather_takes_its_share`, `days_pick_days_of_the_loop`, `biomes_and_heights_ease_the_layer_in_and_out`, `smoothing_follows_smooth_float`, `a_fractional_speed_turns_further_each_day` |
| A layer fading in, staying and fading out; the box's six faces cut from one texture; paths as `TextureUtils` resolves them; a pack's `sky<N>` up to the first gap | `[x]` | `a_layer_fades_in_stays_and_fades_out`, `the_box_has_six_faces_cut_from_the_texture`, `paths_resolve_as_texture_utils_does`, `packs_bring_their_layers` |
| `.mcmeta` animations: frame time and frames as Java reads them, the errors that leave a texture out; each frame for its time, a strip without frames played whole, frames scaled to the atlas cell; item textures on their frame | `[x]` | `mcmeta_animations_read_as_java_reads_them`, `bad_animations_are_errors`, `an_animation_plays_its_frames_for_their_times`, `a_section_without_frames_plays_the_whole_strip`, `a_stopped_animation_keeps_its_frame`, `frames_are_scaled_to_the_cell`, `bad_metadata_leaves_the_texture_out`, `item_textures_play_their_metadata`, `frames_wrap_into_the_strip` |
| `TextureClock` and `TextureCompass`; OptiFine's switch for each animation; `mcpatcher/anim` custom animations | `[x]` | `the_clock_follows_the_time_of_day`, `the_compass_points_at_the_spawn`, `optifine_switches_each_animation`, `custom_animations_step_as_texture_animation_does`, `packs_bring_their_custom_animations` |
| Enchantment Glint module: vanilla's glint with its defaults; each place switched off; Show Potion Color and Only / Exclude Potion Glint by the stack's colour | `[x]` | `the_defaults_are_vanillas_glint`, `the_switches_leave_the_glint_out`, `potion_options_pick_coloured_stacks` |
| `renderGlint`: two layers sliding by `getSystemTime` over 3000 and 4873 ms, sheared by 4 and −1 | `[x]` | `glint_layers_slide_and_shear_as_render_glint` |
| The held and dropped items' glint passes: the texture matrix (an eighth, the scroll, −50° and 10°), only the slices `GL_EQUAL` lets through | `[x]` | `the_glint_scrolls_and_turns_by_its_texture_matrix`, `the_glint_keeps_the_slices_in_the_icons_planes`, `transform_uv_moves_only_the_new_vertices` |
| Armour glint: two layers turned 30° and −30°, scrolling with the entity's age; the inventory model's glint only over its own face | `[x]` | `the_armor_glint_turns_its_layers_apart_and_scrolls_with_age`, `the_models_glint_adds_only_over_its_face` |

### Multiplayer (protocol 5)

| Property | Status | Test |
|---|---|---|
| Every clientbound and serverbound play packet round-trips | `[x]` | `every_server_packet_roundtrips`, `every_client_packet_roundtrips` |
| Chunk payloads inflate into Java's fixed buffer (short streams zero-padded) | `[x]` | `chunk_data_inflates_into_the_java_buffer`, `map_chunk_bulk_pads_short_streams_with_zeros` |
| Slots, metadata, player list, abilities match hand-assembled bytes | `[x]` | `slot_with_nbt_matches_hand_assembled_bytes`, `metadata_of_every_type_matches_hand_assembled_bytes`, `player_list_item_golden_bytes`, `player_abilities_flags` |
| Bad input: unknown ids, trailing bytes, negative and absurd counts | `[x]` | `unknown_ids_trailing_bytes_and_truncation`, `negative_counts_are_errors`, `absurd_counts_error_without_allocating` |
| Scoreboard packets (`S3B`–`S3E`) match hand-assembled bytes; what Java leaves unread (an `S3C` removal's objective and value, names after a negative `S3E` count, which reads none) is an error, as in Java's decoder | `[x]` | `scoreboard_objective_golden_bytes`, `update_score_golden_bytes`, `display_scoreboard_golden_bytes`, `teams_golden_bytes` |
| The player list follows `S38` (added at the end, ping updated in place, removed by name) and `S01`'s max players (20 until then; the list stays across `S01`); single player lists the player alone, out of 8. The scoreboard packets fill a scoreboard made new with each `S01`; a handler that throws in Java stops there | `[x]` | `the_player_list_follows_s38_and_s01`, `scoreboard_packets_fill_the_worlds_scoreboard` |
| CheatBreaker's server-side `${jndi:` strip in chat | `[x]` | `chat_decode_strips_jndi_lookups` |
| Keep-alives answered on the reader thread; kick reason; end of stream | `[x]` | `keep_alives_are_answered_and_a_kick_closes_with_its_reason`, `a_hang_up_closes_with_end_of_stream` |
| `GuiDownloadTerrain` keep-alive every second, buttons after five | `[x]` | `keeps_alive_every_second_and_offers_buttons_after_five` |
| Other players move a third of the way each tick; eating; death | `[x]` | `moves_a_third_of_the_way_each_tick`, `eating_flag_starts_and_stops_the_item_use`, `dies_a_second_after_its_health_runs_out` |
| Window clicks carry vanilla's slot / button / mode; creative actions follow the `detectAndSendChanges` snapshot | `[x]` | `mouse_input_reports_window_clicks`, `double_click_reports_mode_six`, `the_inventory_tab_reports_every_change`, `throwing_from_an_item_tab_tells_the_server` |
| A server's world has every chunk (`ChunkProviderClient.chunkExists`), a missing one unlit (`EmptyChunk`): a player teleported where no chunk has arrived keeps moving (sinking 0.1 a tick) and reporting its position; a single-player world only has its loaded chunks | `[x]` | `a_player_teleported_where_no_chunk_has_arrived_keeps_moving` |

### Tab player list and scoreboard

`scoreboard.rs` (the client's `Scoreboard`), `gui/hud.rs` (vanilla's list)
and CheatBreaker's Player List and Scoreboard mods (`cb/mods/`). Layouts
are checked on the recorded `Gui` / `FontRenderer` calls with the real
font widths; the release build was also run against the test server (see
below).

| Property | Status | Test |
|---|---|---|
| `func_96534_i`: lowest points first, ties in the `HashMap`'s iteration order (Java's `String.hashCode` buckets; the table grows with the most players ever held and never shrinks; a player re-added goes to the end of its bucket) | `[x]` | `scores_sort_lowest_first_and_ties_keep_the_hash_order`, `the_hash_order_follows_the_tables_growth_and_never_shrinks` |
| Objectives: a name used again takes the name over, a removal keeps the name's mapping, removing one clears its display slots and scores; score updates and removals (an `S3C` removal drops every score of the player); display slots 0–2, others throw | `[x]` | `objectives_are_taken_over_and_never_lose_their_name`, `score_updates`, `display_slots` |
| Teams: prefix and suffix around members' names (`formatPlayerName`), friendly flags, joining moves a player from its old team, joining a missing team does nothing; creating an existing team, updating a missing one, removing it or players from it, and removing a player not on the team (after those before it) throw where Java does | `[x]` | `teams_prefix_their_members`, `a_missing_team_throws_where_java_dereferences_it` |
| Vanilla's list: rows of 20 at most, as many columns as that takes, 300 / columns wide but 150 at most; the box, the faint slots, names, the list objective's yellow score only with more than 5 units of room (adding a 0 score, none without room), ping bars but none for −1 or 0; the alpha test turned on after each slot's rect | `[x]` | `the_player_list_grid_follows_the_max_players`, `the_vanilla_player_list`, `vanilla_ping_bars`, `vanilla_list_objective_scores` |
| CheatBreaker's Player List: its settings and their conditions; `render`'s box from `(byte) y`, its size (`+ 1.01`), rows coloured by ping at the row colour's alpha, the own-row and own-name highlights, ping numbers in dynamic or static colours, the list objective's score; the GL calls in Java's order (blending on, the box, the alpha test on per slot, blending off), names after a row's `drawRect` unblended | `[x]` | `settings_match_the_java_constructor`, `settings_show_under_their_java_conditions`, `the_default_list`, `ping_bars_numbers_and_row_colours`, `own_row_and_name_highlights`, `list_objective_scores_need_room`, `gl_state_follows_javas_calls` |
| CheatBreaker's Scoreboard: its settings and their conditions; the sidebar's width (the widest of the title and "name: §cscore", at least the title + 16), rows 9 high upwards, the numbers right-aligned in red, the title centred with integer halves; without numbers the padding shift; nothing past 15 scores (the size kept); stripped colours, border and shadow; the preview's Steve above Alex; the title unblended after its background | `[x]` | `settings_match_the_java_constructor`, `settings_show_under_their_java_conditions`, `the_sidebar_with_the_numbers_shown`, `the_sidebar_without_numbers_shifts_by_the_padding`, `fifteen_scores_at_most`, `stripped_colours_border_and_shadow`, `the_preview_board_puts_steve_above_alex`, `the_title_is_drawn_unblended_after_its_background` |

### Chat

`gui/chat.rs` (`GuiNewChat`, `GuiChat`, `GuiConfirmOpenLink`),
`mc-protocol`'s `chat.rs` (the components and their events) and
CheatBreaker's Chat mod (`cb/mods/chat.rs`). The mod's draw goes through
the same `GuiNewChat` as vanilla's; its sizes, the mouse lookup and the
fades are checked on numbers worked out from the Java.

| Property | Status | Test |
|---|---|---|
| Click and hover events read only where chat allows them (`ClickEvent.Action.allowedInChat`, `HoverEvent.Action`), bad JSON refused | `[x]` | `only_events_allowed_in_chat_are_read`, `rejects_bad_json` |
| `func_146236_a`: the piece under the mouse from LWJGL's coordinates (2 units in, 28 up, the scale floored), nothing above the drawn lines | `[x]` | `the_piece_under_the_mouse_carries_its_click` |
| `GuiChat`'s click: shift writes the piece's text; Open URL checks the link as `URI` and `chatLinks` do (http / https only) and asks first with `chatLinksPrompt` (`GuiConfirmOpenLink`: open, copy, cancel); Open File, Suggest Command, Run Command; anything else is logged as Java logs it | `[x]` | `links_are_checked_as_java_reads_them` |
| Formatting codes stripped with Chat Colours off (`func_146235_b`); scrolling bounded by the lines | `[x]` | `formatting_codes_are_stripped`, `scrolling_stays_within_the_lines` |
| The Chat mod's settings in Java's order, levels and conditions; Width, Focused / Unfocused Height and Text Scale starting at the chat options' (`func_146233_a`, `func_146243_b`) | `[x]` | `settings_match_module_chat`, `the_sizes_follow_the_chat_options` |
| On the HUD and on, the chat takes the mod's width, heights and scale (off or hidden from the HUD, the options'); "Unlimited Chat" keeps every line whether the mod is on or not | `[x]` | `the_chat_mod_sizes_the_chat_on_the_hud`, `unlimited_chat_keeps_every_line_even_with_the_mod_off` |
| The mouse lookup moved with the mod: to its corner on the HUD (`getScaledPoints`, the master scale, its height), by "Chat Height Position" off it, bounded by the mod's width | `[x]` | `the_chat_mod_moves_what_the_mouse_finds` |
| Smooth Chat: `updatePercentage` (0.001 × speed / 2 a millisecond), the eased `animationPercent`, the newest message's lines (`newLines`) fading in with it, the others by Text Opacity only; a new message starting it over | `[x]` | `smooth_chat_eases_the_newest_message_in` |
| Highlight Own Name with Java's colour map ("Dark Red" missing from it, so "null" goes before the name); the ding for a message holding the name (the mod, Highlight Own Name and Play Ding on, CheatBreaker's sounds not muted, no cooldown), the cooldown that a sent line starts too, forgotten after 250 ms | `[x]` | `the_own_name_is_highlighted_as_java_does_it`, `a_message_naming_the_player_dings_once_per_cooldown`, `the_ding_cooldown_forgets_after_250_ms` |
| `MathHelper.ceiling_float_int` overflowing as Java's (Text Scale 0), `GuiNewChat.clamp`, the lines' fade | `[x]` | `java_float_helpers` |
| The grabbed mouse as LWJGL reads it on Windows: moves counted from where the cursor was put back, the first sight only a reference, a cursor that can't be put back counted from where it is; `centerCursor`'s and `ungrabMouseCursor`'s points | `[x]` | `the_first_sight_only_sets_the_reference`, `moves_count_from_the_centre_the_cursor_was_put_back_to`, `a_cursor_that_cannot_be_put_back_counts_from_where_it_is`, `centre_and_release_point_as_lwjgl` |

### Login encryption and accounts

| Property | Status | Test |
|---|---|---|
| SHA-1 (FIPS 180 vectors, a million `a`s); digests printed as Java's signed `BigInteger` hex (Notch, jeb_, simon) | `[x]` | `sha1_matches_the_fips_vectors`, `digests_print_as_java_big_integers` |
| `getServerIdHash` covers the server id (ISO-8859-1), the secret and the key, in that order | `[x]` | `the_server_hash_covers_id_secret_and_key_in_order` |
| AES-128 (FIPS 197) and CFB8 (SP 800-38A), with and without AES-NI | `[x]` | `the_sbox_is_the_aes_one`, `aes_matches_fips_197`, `cfb8_matches_sp_800_38a` |
| X.509 RSA keys read, PKCS#1 v1.5 padding (decrypted with the OpenSSL key's private exponent); malformed keys refused | `[x]` | `rsa_keys_decode_and_encrypt_with_pkcs1_padding`, `malformed_keys_are_refused` |
| `C01PacketEncryptionResponse`'s blobs, the server's answer read through the cipher; the connection ciphered both ways | `[x]` | `the_encryption_response_carries_the_secret_and_the_cipher_takes_over`, `cipher_streams_round_trip`, `an_encrypted_connection_ciphers_both_ways` |
| `joinServer`'s answers mapped as authlib maps them (empty = joined, `ForbiddenOperationException` = invalid session, unreachable = unavailable) | `[x]` | `join_answers_map_like_authlib` |
| Microsoft sign-in answers: device code and its expiry, the poll's pending / slow-down / done, Xbox Live's token and user hash | `[x]` | `device_codes_parse_with_their_expiry`, `polls_wait_until_the_tokens_arrive`, `xbox_answers_give_the_token_and_user_hash` |
| HTTP: URLs, forms, any status read back (WinHTTP and curl) | `[x]` | `urls_split_into_host_port_and_path`, `forms_are_url_encoded`, `the_platform_client_posts_and_reads_any_status`, `the_curl_client_posts_and_reads_any_status` |
| Saved accounts: the file round-trips, tokens protected (DPAPI) and read back, renewal only when due; the launcher's accounts in file order | `[x]` | `the_store_round_trips_through_its_file`, `tokens_survive_protection`, `fresh_tokens_need_no_renewal`, `launcher_accounts_are_listed_in_file_order`, `base64_matches_the_rfc` |
| `Session`: the player id defaults to the name; UUIDs with or without dashes | `[x]` | `the_player_id_defaults_to_the_name`, `uuids_parse_with_or_without_dashes` |
| `AccountList`'s box grows by 16 per row up to 120 | `[x]` | `the_account_box_grows_with_the_rows_up_to_its_limit` |

### Skins and capes

| Property | Status | Test |
|---|---|---|
| commons-codec base64 (both alphabets, anything else skipped); `getHash` = the URL's base name; only `.minecraft.net` / `.mojang.com` hosts | `[x]` | `base64_reads_both_alphabets_and_skips_the_rest`, `hashes_and_hosts_come_from_the_url` |
| authlib's session key (4096-bit RSA); `SHA1withRSA` holds only on unchanged data | `[x]` | `the_session_key_is_mojangs`, `sha1_with_rsa_signatures_verify_only_unchanged` |
| `getTextures`: the first `textures` property; with `requireSecure` a missing or failing signature gives nothing; bad JSON gives nothing | `[x]` | `textures_need_a_signature_that_holds_when_asked` |
| Profiles from the session server and from `S0C` (signature present or not) | `[x]` | `profiles_read_both_property_shapes` |
| `ImageBufferDownload`: 64×32 canvas, opaque head and body, the hat cleared only with no translucent pixel; Java2D's `mul8` / `div8` for translucent pixels | `[x]` | `skins_are_cut_to_64_by_32_and_an_opaque_hat_is_cleared`, `translucent_pixels_go_through_java2ds_tables` |
| `CapeImageBuffer`'s canvas doubles from 64×32 until the image fits | `[x]` | `capes_get_a_canvas_twice_as_wide_as_high` |
| The client player's profile filled once (six hours), its textures cached on disk and read back; other players need signed textures; OptiFine capes by name, a missing one not asked for again | `[x]` | `the_client_player_looks_its_own_profile_up`, `other_players_need_signed_textures_and_get_optifine_capes`, `fixtures_answer_from_a_folder_by_host_and_path`, `binary_bodies_are_kept_as_bytes` |
| `EntityPlayer`'s cape point: a quarter of the way per tick, snapping when ten blocks behind (the step still taken) | `[x]` | `the_capes_point_trails_a_quarter_of_the_way`, `far_behind_it_jumps_to_the_player_and_still_moves_on` |
| The cape's angles (lift clamped to −6…32, never forward, walking bob, sneak); shown unless hidden, invisible or Show Capes is off; OptiFine's before the profile's; deadmau5's ears follow the head | `[x]` | `the_cape_hangs_lifts_and_swings`, `a_look_shows_the_cape_unless_hidden_or_invisible`, `optifines_cape_comes_before_the_profiles`, `the_ears_turn_with_the_head` |
| `DataWatcher` 16 bit 1 hides the cape; a spawned player asks for its skin with `S0C`'s profile; single player follows the "show cape" option | `[x]` | `the_hide_cape_bit_is_bit_one`, `a_spawned_player_asks_for_its_skin_and_may_hide_its_cape`, `single_player_hides_the_cape_as_the_options_say` |

### CheatBreaker modules ported 2026-11-18

Settings as in each module's Java constructor; their effects checked by
unit tests, not yet side by side with the Java client on screen
([JAVA_PARITY_AUDIT.md](JAVA_PARITY_AUDIT.md)).

| Feature | Status | Verified by |
|---|---|---|
| Perspective: Drag to Look, Back / Front look, bobbing, hurt camera, Static Swiftness, Aiming Multiplier | `[x]` | `the_defaults_are_vanillas_camera`, `the_mod_off_is_vanilla_and_its_switches_change_the_camera`, `sprint_only_bobbing_keeps_the_last_sprint_and_runs_out`, `drag_to_look_turns_the_camera_and_gives_the_view_back`, `snap_look_shows_the_back_or_front_camera` |
| Pack Tweaks: vignette types, overlays, dropped items, saved as a module (a change on "default" starts Profile 1) | `[x]` | `the_defaults_draw_as_vanilla`, `the_vignette_types`, `the_overlays_and_items_follow_their_switches`, `pack_tweaks_are_read_and_written_as_a_mod`, `fire_on_entities_follows_pack_tweaks_and_its_setting`, `a_pack_tweak_on_the_default_profile_starts_profile_1` |
| Hit Color: colour, armour, brightness, fades; off is vanilla's 40 % red | `[x]` | `the_defaults_and_vanilla`, `colour_brightness_armor_and_fades` |
| Crosshair: cross, dot, outline, GUI scales, pack crosshair, Vanilla Blending | `[~]` | `defaults_and_shape`, `the_dot_and_gui_scales`; not watched on screen |
| Smooth camera (`MouseFilter`) | `[x]` | `the_smooth_camera_eases_the_look` |
| HitFix: the queue drained between ticks | `[x]` | `a_drain_between_ticks_handles_what_came_in` |

### CPU profiles (not in the Java client)

| Feature | Status | Verified by |
|---|---|---|
| Automatic picks Intel hybrid on a CPU with two efficiency classes, X3D on a Ryzen named X3D or with uneven L3s, else Default | `[x]` | `auto_picks_by_cpu` |
| Intel hybrid: process on the P-cores, workers on the E-cores (one per thread); X3D: process on the largest L3's CCD; priorities and power throttling; Default changes nothing | `[x]` | `intel_puts_the_game_on_p_cores_and_workers_on_e_cores`, `x3d_keeps_the_process_on_the_cache_ccd`, `default_and_mismatched_profiles`; the release build's log on an i5-14600KF |
| Detection on the machine and CPU Sets read back | `[x]` | `detects_this_cpu_and_applies_cpu_sets` |
| The launcher saves the choice beside `closeOnLaunch` and passes `--cpuProfile` | `[x]` | `the_settings_are_saved_without_losing_each_other`, `installs_everything_then_leaves_it_alone` |

### CheatBreaker global settings in the game

| Property | Status | Test |
|---|---|---|
| "Enable FPS Boost" + "Fullbright" (on by default): gamma 100 for the lightmap (`GameSettings.getGamma`) and no `updateLightByType` | `[x]` | `fullbright_is_on_by_default`, `fullbright_skips_light_updates` |
| "Slow chunk loading" (70 %): chunk updates one frame in four | `[x]` | `slow_chunk_loading_updates_one_frame_in_four_by_default` |
| "Hide Moving Arrows" / "Hide Grounded Arrows" (`RenderArrow.cancelRendering`) | `[x]` | `cheatbreaker_hides_moving_and_grounded_arrows` |
| Arrows stuck in players: `DataWatcher` 9; `new Random(entityId)` picks the `boxList` part (cloak, ears, head, headwear, body, arms, legs), its box, the point and the direction; "Hide Stuck Arrows" | `[x]` | `stuck_arrows_land_in_the_same_places_every_frame` |
| The "CheatBreaker" container background's colour fade, restarted when a screen opens over the game | `[x]` | `a_restarted_colour_fade_replays_its_change` |
| "Entity Shadows": `renderShadow` / `func_147907_a` (the blocks searched, light above 3, alpha by height and by distance up to 16 blocks, quads 1/64 above the block, the texture across the diameter), the Nether's brightness floor; the client player's shadow cast from above its eyes, so none shows (as in 1.7.10) | `[x]` | `shadows_fade_out_sixteen_blocks_away`, `another_player_casts_a_shadow_on_the_ground_below`, `a_shadow_across_a_block_edge_splits_and_fades_with_height`, `the_local_player_casts_from_above_its_eyes`, `dark_blocks_and_non_cubes_take_no_shadow`, `the_nether_brightness_table_has_a_floor` |
| A texture's `.mcmeta` `texture` section (`blur` → linear filtering, `clamp` → clamped wrap), from the pack `FallbackResourceManager` picks | `[x]` | `texture_metadata_reads_blur_and_clamp` |
| Pack Tweaks' "Fire on Entities" (`doRenderShadowAndFire`): the setting while the mod is on, flames always while it is off; `State` and the value read with `Boolean.parseBoolean` | `[x]` | `fire_on_entities_follows_pack_tweaks_and_its_setting` |
| Pack Tweaks' "Clear Glass" (`renderBlockByRenderType`, whether the mod is on or not): "REGULAR" leaves `BlockGlass` undrawn, "ALL" `BlockStainedGlass` too, panes always drawn, the neighbours' faces against it drawn as before, no cracks on cleared glass; the value compared with `equals` (a profile's "regular" clears nothing) | `[x]` | `clear_glass_leaves_the_glass_it_clears_undrawn`, `clear_glass_compares_the_value_as_written` |
| Clear Glass and Red String ("Colored String") in the profile's `[Pack Tweaks]` section as `ConfigManager` reads them (the name in any case, the last line the setting accepts, the file's spelling kept, a section named twice read as one) and writes them (in place; a missing section added where Java writes it); the resource-pack buttons cycle and toggle them, the default profile starting "Profile 1" first | `[x]` | `pack_tweaks_are_read_and_written_in_their_kept_section`, `a_pack_tweak_on_the_default_profile_starts_profile_1` |

### CheatBreaker mod menu panels (Right Shift)

Right Shift (`keyBindOpenMenu` in `Minecraft.runTick`, with streamer
mode's "Disable Mod Menu Keybind" and its notice) and the pause menu's
"Mods" button (`displayGuiScreen(new HudLayoutEditorGui())`, replacing the
menu, with streamer mode's hold-down countdown) open the editor in game.
Seen in the release build at 1280×720: the Mods panel, a mod's settings
page, the CheatBreaker settings page, the profiles panel, and "Add to HUD"
placing Key Strokes, which then draws in game. The tests below are the
panels' unit tests.

| Property | Status | Test |
|---|---|---|
| The widget each setting gets (`ModuleListElement`'s constructor): a mod off the HUD loses its Scale, GUI Scale and temporary hide binding; the CheatBreaker list has no "Current Menu"; a row per mod, no list for the minimap, "Apply to all text" placed under the global widgets' heights, "Reset Position" only when a mod is on the HUD | `[x]` | `settings_become_the_java_widgets`, `mods_on_the_hud_keep_their_scale_settings`, `the_global_list_skips_the_current_menu`, `the_pages_are_built_like_the_constructor`, `mods_with_settings_open` |
| A mod's page: settings start 22, 35 or 44 under the header (title, description, creators), the page's height gains or loses 13, "Original Creator: " / "Original Creators: " | `[x]` | `the_header_moves_the_settings_down` |
| A mod row's highlight grows by the frame step only while that stays under 75 (so it can stop short); the row's scrollbar test measures the panel's bar against the row and never hits | `[x]` | `rows_highlight_in_java_steps`, `a_rows_thumb_check_never_hits` |
| "Reset Settings": every mod's key bindings unbound (a change, so the default profile starts "Profile 1"), then each of the mod's settings back to its default without a profile, key codes cleared; a binding of the mod before its last setting ends unbound | `[x]` | `reset_settings_unbinds_every_mod` |
| "Apply to all text": every integer setting whose name has "color" but not "background" takes the default colour | `[x]` | `apply_to_all_skips_backgrounds` |
| Sliders: 130 units of track over the range, whole numbers for integers or with Left Shift, the knob easing towards the value; values keep the setting's type | `[x]` | `dragging_maps_the_track_onto_the_range`, `the_knob_eases_towards_the_value`, `values_keep_the_setting_type` |
| Toggles and choices: the arrows' zones, choices wrapping both ways | `[x]` | `arrows_are_the_java_zones`, `choices_wrap_both_ways` |
| Key bindings: key names, "Button n" for mouse buttons, the left button never binds | `[x]` | `bindings_name_keys_and_buttons`, `only_other_buttons_than_the_left_bind` |
| Colour picker: the cursor from saturation and brightness, the hue bar keeping them and the alpha, the opacity bar, eight swatches to a column, the last sixteen recent colours, the layout before and after the first draw | `[x]` | `the_cursor_follows_saturation_and_brightness`, `the_hue_bar_keeps_saturation_brightness_and_alpha`, `opacity_falls_from_the_top`, `swatches_stack_eight_to_a_column`, `recent_colours_keep_the_last_sixteen`, `picker_layout_before_and_after_a_draw` |
| Potion exclusion grid: fifteen icons to a row, 20 units apart | `[x]` | `potions_sit_fifteen_to_a_row` |
| Text fields: the value when the panel was built as the label, its place after the name, a hotkey's binding button | `[x]` | `the_label_is_the_value_when_built`, `the_input_sits_after_the_name` |
| The edit and profile-name boxes: the label's place at the editor's scale, the field's edges, a resize going back to the editor | `[x]` | `the_label_scales_with_the_editor`, `the_field_takes_its_left_and_top_edges`, `a_resize_goes_back_to_the_editor` |
| Profile names: three characters or more, not "default" in any case, `[a-zA-Z0-9-_ \]\[]`; a new profile copies the active one and becomes active; a rename moves the file (an existing file is refused, a missing one does nothing) | `[x]` | `names_follow_the_java_pattern`, `short_reserved_and_illegal_names_are_refused`, `creating_copies_the_profile_and_makes_it_active`, `renaming_moves_the_file` |
| The profile rows in the order of Java's comparator through TimSort ("default" as a first argument compares equal, equal indexes keep their order); the folder's `.cfg` files added once, by exact name | `[x]` | `rows_sort_by_index_after_default`, `profile_files_are_added_once` |
| The arrows swap the two profiles' indexes; delete removes `<name in lower case>.cfg`, then the profile and its row (an active profile gives way to the first even without a file); selecting writes the active profile before reading the new one | `[x]` | `the_arrows_swap_indexes`, `deleting_removes_the_file_and_the_row`, `a_profile_without_its_file_stays`, `selecting_saves_the_active_profile_first` |
| A profile row's zones (delete over the pencil where they overlap, the arrows' halves) and "ADD NEW PROFILE" under the rows | `[x]` | `row_zones`, `add_new_profile_is_under_the_rows` |

### CheatBreaker mod menu editor (Right Shift)

`HudLayoutEditorGui` itself (`gui/hud_editor/editor.rs`), `ModulePlaceGui`
(`place.rs`) and the Mods panel (`preview.rs`). Not ported: the staff tab,
the bug report's text field and sending (its button and toggle are),
"GUI Blur", Shift+Tab's overlay, and the Cooldowns preview. Java's
`static` fields (the dragged mod, "all menus closed") belong to each
editor here, and Ctrl+Y with 51 redo entries does not throw Java's
`IndexOutOfBoundsException` (which crashes the game there).

| Property | Status | Test |
|---|---|---|
| `initGui`: "Mods" 100 × 28 under the logo, the cog and profiles squares beside it, the eye, "?" and "Bug Report" along the bottom, the panels off screen to the left (settings to the right) | `[x]` | `init_gui_lays_out_the_buttons_and_panels` |
| The logo's fade (`animationPhase`: 4 a tick, then 2 + half, up to 255) | `[x]` | `the_logo_fades_in_faster_and_faster` |
| A button picks the panel and the next tick slides it in; "Mods" again closes it; the cog swaps the settings in | `[x]` | `the_buttons_open_and_close_panels_on_the_next_tick` |
| The panels' scissor box from the top of the display, cut at the top left | `[x]` | `the_panels_scissor_box_is_counted_from_the_top` |
| Dragging: the offset from the click, nothing until the mouse moves, an undo entry, Ctrl+Z / Ctrl+Y (which applies the same entry again) | `[x]` | `dragging_moves_the_mod_and_undo_puts_it_back` |
| The 2-unit edge, ignored while the right button is down; a drop in another section changes the anchor and keeps the place | `[x]` | `a_drag_stays_two_units_inside_the_screen_unless_the_right_button_is_down`, `a_drop_in_another_section_changes_the_anchor` |
| Snapping to another mod's edge ("Snap Modules" off: none); the mods sorted farthest first (AWT rectangles, width and height swapped as Java builds them, through the JDK TimSort port) | `[x]` | `a_dragged_mod_snaps_to_the_edge_of_another`, `the_sort_puts_the_farthest_mod_first`, `rectangles_intersect_as_awt_does` |
| The selection box (AWT `intersects`, an empty box touching nothing), a click on nothing clearing the selection | `[x]` | `a_selection_box_selects_the_mods_it_touches` |
| Corner resizing round the opposite corner (1 + distance / 115 to two decimals, 0.5 to 1.5), the anchor given back on release; the right button on a corner resets the scale | `[x]` | `a_corner_drag_resizes_round_the_opposite_corner`, `the_right_button_on_a_corner_resets_the_scale` |
| The right button on a mod puts it at its anchor's snap position, then (the mouse now off it) starts a selection box | `[x]` | `the_right_button_on_a_mod_puts_it_at_its_snap_position` |
| `ModuleActionData` stores `masterScale()`, so an undo writes it into Scale; mods off the HUD left out; the redo list's cap of 50 | `[x]` | `undo_writes_master_scale_into_scale`, `redo_past_the_cap_does_not_panic` |
| Arrow keys: 1 unit, Ctrl × 4, Shift ÷ 2; held, a whole unit a tick from the eleventh tick | `[x]` | `arrows_move_the_selection` |
| Ctrl+A selects every mod on the HUD, Ctrl+R resets the scale, Ctrl+X turns the selection off | `[x]` | `ctrl_shortcuts_select_reset_and_remove` |
| The cog and cross icons on a mod; the eye hides the boxes; "Bug Report" toggles | `[x]` | `the_icons_open_the_settings_or_remove_the_mod`, `the_eye_hides_the_boxes` |
| Back from the edit box to the mod's settings at the old scroll; a new profile reloads the profiles panel; back from `ModulePlaceGui` to a new editor on the Mods panel at the old scroll; a stale request ignored | `[x]` | `coming_back_from_a_prompt_reopens_the_settings`, `a_new_profile_reloads_the_profiles_panel`, `placing_a_mod_comes_back_to_a_new_editor_at_the_old_scroll`, `a_new_editor_ignores_a_stale_reopen` |
| "Open Menu" with streamer mode's "Disable Mod Menu Keybind": the notice (hold "Mods" or click it); the chat hidden while the mouse is on "?"; AWT colours | `[x]` | `the_open_menu_key_respects_streamer_mode`, `the_help_button_hides_the_chat`, `awt_colours_round_each_channel` |
| `ModulePlaceGui`: the mod on, centred on the mouse in its section, off screen with the right button, far edges cut to ints | `[x]` | `the_constructor_turns_the_mod_on`, `the_mod_is_centred_on_the_mouse_in_its_section`, `the_right_button_lets_the_mod_leave_the_screen`, `the_far_edges_are_cut_to_ints` |
| The Mods panel: three columns, a cell per mod but Notifications, the buttons' labels and states, the minimap's cell, the default colour handed out, "Add to HUD" placing a new mod by hand or putting a known one back | `[x]` | `the_grid_has_three_columns`, `every_mod_but_notifications_gets_a_cell`, `the_buttons_start_from_an_empty_box`, `the_minimap_cannot_be_added_from_its_cell`, `the_constructor_label_ignores_the_state`, `main_labels_follow_hud_state_and_left_shift`, `initials_lower_case_all_but_the_first`, `the_default_colour_goes_to_plain_colour_settings_only`, `some_mods_and_the_setting_keep_their_colours`, `toggling_marks_the_mod_as_seen_on_the_hud`, `adding_a_new_mod_to_the_hud_places_it_by_hand`, `returning_a_mod_to_the_hud_keeps_its_place`, `hiding_a_mod_turns_it_off_when_it_cannot_run_hidden`, `a_mod_without_an_anchor_just_comes_on` |
| The JDK TimSort port (binary insertion under 32, `minRunLength`, a comparator that breaks its contract either getting through or stopping half way as Java does) | `[x]` | `a_consistent_comparator_sorts_like_java`, `short_lists_use_the_binary_insertion_sort`, `an_inconsistent_comparator_can_get_through_the_merges`, `java_gives_up_half_way_and_leaves_a_permutation`, `min_run_matches_the_jdk`, `empty_and_single_lists_are_left_alone` |


### Launcher

Not part of the Java client (see Known divergences below); its tests check
that it installs what the client needs and nothing else.

| Property | Status | Test |
|---|---|---|
| A fresh install: the client, the jar's resources (only `assets/` and `pack.png`) with CheatBreaker's files over them, the asset index and its objects (each hash fetched once); a second run fetches nothing | `[x]` | `installs_everything_then_leaves_it_alone` |
| Mojang's files copied from a `.minecraft` when they match its SHA-1; a quick check sees sizes, Repair the contents | `[x]` | `repair_replaces_a_damaged_object_and_copies_from_minecraft` |
| A failed download says which file and why | `[x]` | `a_failed_download_says_what_failed` |
| The launcher's files in its own folder, Mojang's index and objects in the game folder (`.minecraft` unless `--gameDir`, or a `--root` alone, says otherwise), the client started there with `--gameDir`, `--assetsDir`, `--assetIndex` and `MC_ASSETS` | `[x]` | `the_game_directory_gets_mojangs_files_and_the_client_runs_there`, `the_game_directory_is_minecraft_unless_a_root_comes_alone` |
| The signed-in accounts move from the install folder to the game folder once, never over the game folder's own | `[x]` | `the_accounts_move_to_the_game_directory_once` |
| Paths from the payload or the jar cannot leave the install (`..`, drives, backslashes, empty parts) | `[x]` | `paths_cannot_leave_the_install` |
| Mojang's asset index and the Realms library's files are not carried | `[x]` | `the_realms_files_and_mojangs_index_are_not_carried` |
| The payload reads back after an executable, each file checked against its SHA-1; a plain file has none | `[x]` | `a_payload_after_an_executable_reads_back`, `a_plain_file_has_no_payload` |
| ZIP entries, stored and deflated, read from the central directory; anything else refused | `[x]` | `reads_stored_and_deflated_entries`, `rejects_what_is_not_an_archive` |
| The account card's face: the skin's head with the hat layer over it | `[x]` | `the_face_is_the_head_with_the_hat_over_it` |
| Portuguese for `pt-*`, English otherwise | `[x]` | `portuguese_for_brazil_and_portugal_english_otherwise` |
| The window's canvas: filled shapes cover their pixels, rounded corners leave the corner out, alpha mixes halfway at 128 | `[x]` | `a_filled_square_covers_its_pixels_and_no_others`, `rounded_corners_leave_the_corner_pixel_out`, `half_alpha_mixes_halfway` |

---

## How multiplayer is tested

`tools/mpserver` runs the reference jar's own server code (the integrated
server classes of `CheatBreaker-Production.jar`, built from the Java
source) as a headless 1.7.10 server, and prints what it receives: joins,
chat, every `C0E` / `C10` / `C0D` with the server's `S32` verdict, and the
inventory a player leaves with. `mptest1.ps1` / `mptest2.ps1` drive one or
two release clients in capture mode against it (`build.bat` once first).

Checked this way (2026-11-16): login, terrain and spawn; two clients
seeing each other walk, sneak and break blocks, with name tags; 11 of 11
survival inventory clicks accepted (pick up, three-stage drag, place,
shift-click, number key, Q, Ctrl+Q) and the server's inventory equal to
the client's; the creative screen's `C10` sequence; the open inventory
switching between survival and creative when `/gamemode` changes; chat
sent and received; crafting planks in the 2×2 grid (every click accepted,
the planks in the inventory the server reports at logout); a crafting
table placed and opened (`S2D` window 1), a stone pickaxe and planks made
on it with clicks, right clicks and a shift-click (15 of 15 clicks on
window 1 accepted, transaction numbers from 1, the server's inventory equal
to the client's), the server closing the window when `/tp` takes the
player 20 blocks away (`S2E`; its drops picked up again), and the screen
closing itself with a `C0D` when the player dies (`updateScreen`). Capture
mode's `--look yaw,pitch` aims the crosshair there. A large chest set with
`/setblock` (with items in its NBT) opened from the client (`S2D` type 0,
54 slots, "Large Chest"), a shift-click and a pick-up / put-down (3 of 3
clicks on window 1 accepted, the server's inventory equal to the
client's), then closed with Escape (`C0D`) and opened again as window 2,
its transaction numbers from 1. Drawn with the chest model, its lid
opened by the server's `S24` and still swinging shut a third of a second
after the window closed; an ender chest and a trapped chest set beside it
drawn with their own textures, facing where `/setblock` put them. A
furnace set with `/setblock` (iron ore and coal in its NBT) burning on the
server, drawn lit, opened from the client (`S2D` type 2, "Furnace") with its
stacks and the flame and arrow from `S31`; two ingots taken out and put in
the hotbar (2 of 2 clicks accepted, the server's inventory equal to the
client's) and the experience the server gave for them collected. A torch,
a redstone torch, fire on netherrack, a lit furnace, lava, an enchanting
table with bookshelves, an ender chest and mycelium set with `/setblock`
around the player showed their display ticks (flames and smoke, red
specks, large smoke, portal specks; 46 particles live). A dispenser set
with `/setblock` (arrows and snowballs in its NBT) opened from the client
(`S2D` type 3, "Dispenser"); the arrows taken out and put in the hotbar (2
of 2 clicks accepted, the server's inventory at logout holding them), and a
dropper beside it drawn facing where `onBlockAdded` turned it. An ender
chest set with `/setblock` opened from the client (`S2D` type 0, "Ender
Chest", its lid opened by `S24`); a stack of diamonds shift-clicked into it
(1 of 1 click accepted), the server's ender inventory holding them at
logout. A `/tp` 3000 blocks away, ten blocks up: a second later the
client player was falling with 85 chunks received (it used to hang in the
air until every chunk within 32 blocks had come). Another player's
OptiFine cape (from `--skin-fixtures`) drawn on its back.

Checked (2026-11-17), with a second player connected and the server at 20
slots: `/scoreboard` objectives (one in the sidebar, one in the list),
scores (one negative, one for a name no player has) and a red team set
from the console reached a client joining afterwards (`S3B`–`S3E`). The
Scoreboard mod drew the sidebar, lowest score at the bottom, the team's
names red, numbers removed (its default); with Tab held, vanilla's list
drew 20 slots with the list objective's yellow scores and the red name,
no ping bars at ping 0. With CheatBreaker's Player List on, the mod drew
the list at its anchor (Middle Top, 12 down: names at 138.495, 15) and,
off the HUD, at exactly vanilla's pixels. A score for an 18-character
name disconnected every client ("string length 18 > 16"), as
`S3CPacketUpdateScore`'s `readStringFromBuffer(16)` does in Java, though
the server's `/scoreboard players set` puts no limit on the name.

Online mode: `--online` turns the server's encryption on with a local
session service that lets every join through and prints `EVENT AUTH
<name> <hash>`; `onlinetest.ps1` joins it through a LAN entry (vanilla
lets a LAN server's failed `joinServer` pass, so an offline session gets
through to the encrypted PLAY state) or, with `-Direct`, through
`--server` (the real session server refuses an offline session).
Checked (2026-11-16): the hash the server checked equal to the client's,
login, terrain (441 chunks) and play through AES/CFB8 for ten seconds; a
scratch client on the port's `mc-protocol` alone sent chat through the
cipher and read the server's echo.

Not yet exercised live: explosions, mobs (not ported), containers other
than the player's, the crafting table's, chests, ender chests, furnaces
and dispensers, kicks, more than two players, a signed-in Microsoft
account on a real online-mode server.

## Implemented but not yet verified against a live system

- Files *written* by the port have not yet been opened by the Java client.
  They follow vanilla's layout exactly and round-trip through the port.
- 1.7.10 has no packet compression (it came with 1.8), so there is none to
  implement.
- The Microsoft sign-in after the device code (the token poll's success,
  Xbox Live, XSTS, `login_with_xbox`, the profile, renewal) and
  `joinServer` with a real token: they need an account signing in, which
  only its owner can do.
- The launcher's downloads from Mojang (the jar from `launcher.mojang.com`
  or `piston-data.mojang.com`, the asset index from
  `launchermeta.mojang.com` or `piston-meta.mojang.com`, the objects from
  `resources.download.minecraft.net`): its tests use a stand-in server, and
  the packaged launcher was tried copying everything from a `.minecraft`.
  Its sign-in, and starting the client signed in, need an account's owner.

---

## Known divergences

Deliberate fixes of vanilla bugs (documented at the code site):

- `RegionFile` pads unaligned files at the end, not over the header.
- Misplaced chunks are actually relocated on load.
- Oversized chunks return an error instead of being silently dropped.
- Malformed save data (short arrays, section `Y` outside 0–15) is an error
  instead of a later `ArrayIndexOutOfBoundsException`.
- Population that reaches a chunk whose save can't be read writes into a
  stand-in that is then dropped; vanilla generates new terrain in its place
  and saves it over the damaged chunk.
- A chunk waiting to be written stays readable from the save queue until
  it is on disk; vanilla's `writeNextIO` drops it from the pending list
  first, so a load in between reads the older copy (see Chunk saves
  below).
- `options.txt`, `optionsof.txt`, `optionsshaders.txt` and CheatBreaker's
  profiles are written in the platform's charset as `FileWriter` writes
  them, but a file that is valid UTF-8 is read as UTF-8, where
  `FileReader` would read its `§` as `Â§`: the files the port wrote in
  UTF-8 before, and those of programs that write UTF-8, read right.

Equivalent behaviour through a different mechanism:

- **The launcher.** The Java client was installed and started by Mojang's
  launcher (and CheatBreaker's): the jar, the libraries and the asset index
  put in place, the session passed to `Main` on the command line. The
  port's `mc-launcher` carries the native client and CheatBreaker's
  resources, fetches Mojang's jar and assets from Mojang (or copies them
  from the player's `.minecraft`, SHA-1 checked), signs in with the
  client's Microsoft sign-in and starts the client with `--gameDir` (the
  player's `.minecraft`, as Mojang's launcher does), `--assetsDir` and
  `--assetIndex` (`Main`'s own options). The session goes
  through the account file the client already reads (the active account)
  rather than the command line, so the token never appears in a process
  list.

- **Chunk work off the game thread.** Vanilla meshes render chunks on the
  client thread (`WorldRenderer.updateRenderer`, a few per frame) and
  generates and populates chunks on the integrated server's thread. The
  port meshes on worker threads from copies of the 3×3 chunks around a
  column (the same mesh), and populates on a population thread from a copy
  of the 6×6 chunks around the chunk (the 2×2 population writes into, and
  two more each way for the springs' immediate updates that run past it),
  merged back into the world. A merge
  that meets a section the world changed meanwhile is dropped and the
  population run again from the same biome state, so each result is the
  one vanilla's population gives the world it read; changes the world makes
  meanwhile to sections population only read stay, as if made right after
  it.
  Population that reaches past its 6×6 square is done on the game thread
  (none did in a 1000-block flight at 40 blocks a second). As with the
  integrated server, which sends a chunk only once it is populated, a chunk
  is drawn once populated.
- **Chunk saves.** As in vanilla, `AnvilChunkLoader.saveChunk` builds the
  chunk's NBT on the calling thread and queues it, and a writer thread
  (`ThreadedFileIOBase`) compresses it and writes it to its region file; a
  chunk queued again is replaced where it stands in the queue, and
  stopping the world waits for the queue (`waitForFinish`). One deliberate
  fix: vanilla drops a chunk from its pending list just before writing it,
  so a load in between reads the older copy on disk; the port keeps the
  chunk readable until it is stored.
- **Frustum culling.** `RenderGlobal.clipRenderersByFrustum` with
  `ClippingHelperImpl`'s six planes, taken from the frame's projection and
  view matrices instead of read back from OpenGL. Vanilla tests each
  16-block render chunk; the port tests a chunk column as a whole (its
  renderers' boxes, grown by 6 as `WorldRenderer.setPosition` grows them,
  from the bottom of the world to the top), so it skips fewer than vanilla
  does and never one vanilla draws. What is drawn is the same.
- **Graphics API.** The renderer uses the API wgpu prefers, Vulkan where
  there is a Vulkan driver (`WGPU_BACKEND=vulkan|dx12|gl` picks one);
  Direct3D 12 by default cost a third of the frame rate in a visible
  window (2500–2700 fps against Vulkan's 3700–4300). The
  pipelines a frame can need are made at start-up, in parallel, instead of
  the first time a state is drawn, and the vertex data rebuilt every frame
  goes into buffers kept from frame to frame. None of this changes what is
  drawn.

- **Shaders.** The Shaders screen, its options and `optionsshaders.txt` are
  ported, and a selected pack counts as loaded exactly when OptiFine would
  load it, but the GLSL shader pipeline is not ported: the world is drawn
  by the normal renderer. The screen's "OpenGL:" line shows the wgpu
  adapter (`<backend>: <driver>, <vendor>, <GPU>`), since there is no GL
  context.
- **Resource pack order at start-up.** CheatBreaker's `ResourcePackManager`
  rebuilds the active list through a `HashMap`, so the start-up priority of
  packs can differ from the saved order; the port keeps the saved
  (`options.txt`) order, which is what the menu shows.
- **Resource pack watcher.** `ResourcePacksWatcher` uses a `WatchService`;
  the port compares a listing of the pack folder once a second, and also
  rescans top-level packs (the reference only rescans pack folders).
- **Pack Tweaks' Red String** ("Colored String") is kept in the profile
  and its button toggles it, but nothing changes: the port has no
  `renderBlockTripWire` (tripwire is drawn as its box), which with the mod
  on draws the string with CheatBreaker's `trip_wire_full` texture tinted
  "Colored String Color" in place of the pack's. Pack Tweaks itself is not
  built: Clear Glass and Red String live in its profile section, the rest
  of which is kept as read. A profile without the section reads as the
  defaults, where CheatBreaker, switching profiles, keeps what the last
  one had (`readProfile` only sets what the file names).
- Pack descriptions wrap without carrying `§` formatting codes onto the
  next line.
- **The Chat mod without Nick Hider or branded lines.** `drawCustomChat`
  swaps the player's name for Nick Hider's and puts CheatBreaker's logo
  before branded lines (`ChatLineWrapper`); neither is built, so the
  own-name highlight always looks for the session's name and no line is
  branded. Java's quirks are kept: "Dark Red" highlights with "null"
  before the name, the ding only listens to chat packets (and a
  single-player game's own answers, which reach Java's client as packets),
  and the chat outlives the worlds (`ingameGUI` is made once), cleared on
  the way back to the title screen only with the mod on and "Clear Chat
  on Relog".
- **The cursor when the pause menu opens in the background.** LWJGL's
  `ungrabMouseCursor` puts the cursor in the middle of the window even
  when the window has lost the focus (the pause menu opening because of
  that); the port only moves it while the window is in the foreground,
  not onto whatever the player went to.
- **Hover events showing an item or an achievement** (`SHOW_ITEM`,
  `SHOW_ACHIEVEMENT`) draw nothing; `SHOW_TEXT` is drawn as in
  `GuiScreen.func_146283_a`.

- **Population without structures.** Overworld chunks are populated as
  in vanilla with map features off. Villages, mineshafts, strongholds and
  temples are not generated, so with map features on the random sequence
  (and lakes skipped by a village) differs from vanilla where a structure
  would be. Flat worlds are not populated (left `TerrainPopulated = 0`,
  which vanilla populates on open). World-gen animal spawning is skipped
  (it only draws from the random after every block is placed).
- **Population sees every chunk as existing**: one it reaches that isn't
  loaded is generated. Vanilla's `checkChunksExist` depends on what the
  server happens to have loaded, which makes its liquid flow
  load-order dependent; ours is deterministic and is what the oracle
  checks. Item drops and the world random during population are not
  vanilla's (vanilla's `world.rand` is unseeded).
- **Population lighting** is chunk-local (no `updateLightByType`), see
  TODO.
- **Spawn search** tests the generated (unpopulated) terrain, so a tree
  can't reject a spawn candidate as it can in vanilla.
- **Superflat with an unregistered biome id** uses ocean; vanilla crashes.
- **Flat feature order**: `FlatGeneratorInfo` keeps features in a
  `HashMap`; the port keeps parse order, which only changes how
  `toString` lists them.
- **Bonus chest** is not placed (logged).
- **Creative lists** omit brewed potions and enchanted books; spawn-egg,
  potion and leather colours are used.
- **Enchantment glint in the GUI.** Vanilla's `renderGlint` lands on the
  stack's pixels through `GL_EQUAL` depth at the item's z (on the whole
  20×20 box behind a multi-pass item, whose depth it wrote first) and
  blends with `GL_DST_ALPHA, GL_ONE` (Shiny Pots: `GL_ONE_MINUS_DST_ALPHA`),
  zeroing the alpha it leaves. The GUI has no depth buffer, so the slot's
  alpha is cleared first and the icons write their own, which the glint
  is then weighted by; the blends are vanilla's. Shiny Pots on a
  single-pass coloured stack draws the second layer only, weighted by the
  icon's alpha: the same over opaque and clear texels, not over
  translucent ones. Blocks drawn in 3D in a slot (and chests) get no
  glint, as in vanilla, where `GL_EQUAL` never passes on them. The
  inventory's player model glints by the same mask, face by face; its
  glint texture is squared texel by texel before it is filtered, where
  vanilla's `GL_SRC_COLOR` blend squares the filtered colour.
- **Item models** of anvils and dragon eggs in the GUI are approximated
  with boxes (`renderBlockAsItem` draws their own shapes).
- **Chest items in slots** are drawn without a depth buffer: the model's
  faces are culled and painted back to front, so where the lid and the box
  below overlap by a pixel the nearer face wins rather than the one drawn
  last.

Single-player gameplay:

- **One world for client and integrated server.** Vanilla runs the
  client's world and the integrated server's side by side, kept in step by
  packets; the port runs one world with both halves of the code on it (see
  `game.rs`). Where the two halves would each act, the port acts once: the
  server's blocks, sounds and stack changes count, the client's
  `onItemUse` only decides the swing and the equip animation. A sound
  vanilla plays twice in creative mode (the fizz of a fire put out on the
  client and again by the server) plays once.
- **Display defaults.** VSync starts off and Max Framerate at Unlimited
  (vanilla: VSync on, 120), as requested for this port; "Reset Video
  Settings" restores these. The options and `options.txt` keys are
  vanilla's, so a vanilla `options.txt` is read as written.
- **Fullscreen through winit, display modes as LWJGL's.** On Windows the
  display's mode is switched as LWJGL switches it (`ChangeDisplaySettings`
  asked for the size, depth and refresh rate only, so the GPU's scaling of
  a stretched resolution and a fractional rate's timing stay the
  driver's): the desktop's mode, then OptiFine's Fullscreen Mode. The
  window is winit's borderless fullscreen over the screen in that mode
  (LWJGL's is a popup window the mode's size); CheatBreaker's borderless
  window keeps the desktop's mode. Elsewhere winit's exclusive fullscreen
  takes the mode (the monitor's own when it lists none of that size:
  borderless). As LWJGL does, the display is the primary monitor, and
  when it loses the focus it is minimised and the desktop gets its own
  mode back until the focus returns (not CheatBreaker's borderless window,
  unless a Fullscreen Mode of another size was switched to). A switch that
  fails leaves the desktop's mode (LWJGL throws, and loses its context); a
  Fullscreen Mode that fails is set back to Default and saved, as
  `checkDisplayMode` does.
  LWJGL re-creates the window when fullscreen is left; here it is restored
  where it was, then given the launch size (`tempDisplayWidth/Height`), and
  CheatBreaker's borderless one is moved to a quarter of the screen as in
  Java. The "Borderless Fullscreen" `onChange` re-enters fullscreen in the
  new kind; reopening the HUD editor on its settings page is left to the
  editor. The screenshot key (F2), the other half of `func_152348_aa`, is
  not ported.
- **Experience** is credited directly: `EntityXPOrb` isn't ported. A mined
  ore's or a furnace output's experience is split into the orbs vanilla
  would spawn (`getXPSplit`) and each is credited at once.
- **Lightning** strikes the player and item entities (there are no
  mobs). Liquids follow the overworld rules only (the Nether's faster,
  farther lava is not ported).
- **TNT that catches fire** burns away; vanilla primes it
  (`BlockTNT.onBlockDestroyedByPlayer` spawning an `EntityTNTPrimed`,
  which isn't ported).
- **Not ported in placement**: `Block.onBlockAdded` other than falling
  blocks, liquids, fire (and the portal it lights), chests and furnaces
  (torches and rails choosing their shape), redstone, tile entity data
  (sign text, skull type), and boats and minecarts
  (`onItemRightClick`; buckets, lily pads and glass bottles are ported).
- **Rain** without OptiFine's `CustomColorizer.updateWaterFX` and without
  CheatBreaker's Environment Changer weather override; `/weather` and
  sleeping are missing.
- **Random ticks** visit the active chunks row by row; vanilla walks
  `activeChunkSet`, a `HashSet`, in its hash order, so the order in which
  chunks draw from `World.rand` differs. While a sapling's tree or a bone
  meal's big mushroom grows, the block callbacks its changes set off (a
  cactus breaking beside new leaves) draw from a copy of `World.rand` that
  the generator then replaces, where vanilla's would share one random.
- **Bone meal's sparkles** show in the tick of the click; vanilla's
  integrated server sends effect 2005 and the client shows it on its next
  network tick.
- **Fire** is drawn as crossed quads and double plants as plain crossed
  quads (no sunflower head); a tool breaking shows no `iconcrack` crumbs
  (`renderBrokenItemStack`).
- **Particles.** `doSpawnParticle`'s `largeexplode`, `hugeexplosion`,
  `fireworksSpark` and `footstep` spawn nothing yet, other players drown
  without bubbles (their air, `DataWatcher` 1, is not followed), and
  OptiFine's `CustomColorizer` (a resource pack's colours for redstone
  dust, portal specks and water motes and drips) is not ported. Dead
  particles leave the list at the end of `updateEffects` rather than as
  the pass reaches them, which differs only while the 4000-particle cap is
  hit. In single player, redstone ore touched sparkles from the client
  world's `rand` only: the integrated server's own `func_150186_m`, whose
  specks no one sees, draws nothing from its `World.rand`.
- **Creative throws** in single player go through the same checks as the
  integrated server's `processCreativeInventoryAction` (stack valid, 200
  limit, +20 a throw, −1 a tick, despawn age 4800), applied in place
  instead of after a `C10` packet.

Inventory screens:

- **Crafting side effects.** `SlotCrafting.onCrafting`'s statistics and
  achievements and `Item.onCreated` are not ported (there are no
  statistics or achievements yet).
- **Map extending** needs the map's data and maps are not ported, so
  eight paper around a filled map gives no result in the game; the recipe
  itself is ported and checked with map data supplied.
- **Where vanilla throws while crafting** (a written book without a tag,
  a firework dye past the 16 colours, an `Explosion` tag that is not a
  compound), the port answers instead of crashing: an untagged copy, no
  result, the star unchanged.
- **CheatBreaker's soups** (cocoa beans or a cactus with a bowl make
  mushroom stew) are in the list, as in the CheatBreaker client; a vanilla
  server doesn't have them, so by its `C0E` handling it refuses that click
  and resyncs the inventory (not seen live: the test server is built from
  the CheatBreaker jar and has them).
- **The crafting table's grid** lives on the player while its window is
  open (`PlayerState::workbench`, as `openContainer`), not in a container
  object per screen. Where vanilla's client and integrated server each
  close their own `ContainerWorkbench` (the screen's `C0D`, the server's
  `canInteractWith`), the single-player port closes the one container
  once: the server's drops count. A screen whose window the server has
  replaced or closed takes no clicks and throws nothing when it goes, as
  vanilla's discarded container would.
- **A chest's stacks** are copied onto the player while its window is open
  (`PlayerState::chest`); vanilla's `ContainerChest` holds the tile
  entities themselves. The single-player game writes the window back into
  the chests' NBT every tick, when it closes, before a chest breaks and
  before the world is saved, so what is saved and spilled is what the
  window shows. When a chest breaks with its window open, vanilla's
  scattering leaves zero-size stacks in the window until it closes on the
  next tick; the port empties those slots instead. An ocelot sitting on a
  chest doesn't keep it shut (there are no mobs).
- **A furnace's stacks and progress** are copied onto the player while its
  window is open (`PlayerState::furnace`), as a chest's are. The
  single-player game keeps the furnaces it has looked at in memory
  (`Game::furnaces`), because `currentItemBurnTime` isn't saved and
  `readFromNBT` would reset it, and writes each into the chunk's NBT when
  it changes. `SlotFurnace.onCrafting`'s statistics and achievements are
  not ported; nor are the furnace's comparator output and its sided slots
  for hoppers (`ISidedInventory`), which have nothing to read them yet.
- **Creative search** matches the display name only (vanilla: every
  tooltip line).
- **Touchscreen mode** is not ported. The inventory's effect list follows
  CheatBreaker's defaults (`showPotionInfo` on, `shiftPotionInfo` off);
  those settings and the Potion Effects module's own list are not
  switchable yet.

Potion effects:

- **Attributes a server doesn't register.** `S20` names an attribute the
  player lacks: vanilla's client registers a `RangedAttribute` whose
  default (0) is below its minimum and throws; the port skips it.
- **Equipment modifiers** (a sword's attack damage) are not applied to
  the attribute map in single player, and the protection enchantments'
  share of `applyPotionDamageCalculations` is not ported.
- **The inventory player model** is lit by the night vision of partial
  tick 1 rather than the frame's.
- **Standing in a nether portal** doesn't warp the view (`inPortal` is
  not set by the portal block yet); nausea does.

Multiplayer:

- **Only the player's own window, the crafting table's, chests',
  furnaces', dispensers' and droppers'.** Any other `S2D` window is
  answered with `C0D` at once, since no other container screen is ported.
- **Entities**: `S0E` objects other than items, falling blocks, arrows,
  thrown items and fishing hooks, mobs, paintings and XP orbs are ignored,
  as are other entities' potion effects and attributes (the player's own
  are kept), block actions other than a chest's lid, maps, statistics and
  tab completion.
- **Projectiles** fly on the client as vanilla's do there, but only
  players and falling blocks are there for them to strike (no mobs, boats
  or minecarts), and an arrow's `canAttackPlayer` check (the teams'
  friendly fire) is left out. A burning arrow shows no flames
  (`renderEntityOnFire` is not ported). CheatBreaker's Potion Abuse
  module (a thrown potion's gravity) and its hide-arrows settings are not
  ported yet.
- **`EntityPickupFX`** (an item flying to who collected it) is not shown.
- **Scoreboard handlers that throw in Java** (a team created twice, a
  missing team updated or removed, a display slot past 2, a player removed
  from a team they are not on) crash the Java game; here the handler stops
  where Java threw, the change made so far stays, and a warning is logged.
  The `HashMap` order behind tied scores is Java's bucket order, without
  what Java does when one bucket gets a ninth name (a resize under 64
  buckets, a tree from 64).
- **The Tab list and the scoreboard leave out** what the port lacks:
  CheatBreaker users' logo and row / name highlights (`ProfileHandler`,
  fed by the WebSocket, never knows anyone) and the Nick Hider's names (it
  is not ported); `PacketServerRule`'s minimap rule stays NEUTRAL, so the
  Scoreboard's numbers follow its own setting. A single-player world's
  scoreboard (`scoreboard.dat`) is not read, so single player has none.
- **The status ping's timeouts** are 5 s to connect and per read (vanilla:
  Netty's 30 s connect and `ReadTimeoutHandler(20)`), so a dead server says
  so sooner.
- **SRV records on Windows** come from the system resolver (`DnsQuery_W`),
  not from a DNS client of the port's own as JNDI's is; the record taken
  (the answer's first SRV) and the target's trailing dot are vanilla's.
- **Signing in.** CheatBreaker's account list logs in with Yggdrasil
  (`YggdrasilUserAuthentication.logIn` on the launcher's tokens), which
  Mojang has shut down; the port signs in with a Microsoft account instead
  (the device code is shown in the game and entered on
  microsoft.com/link), keeps its own accounts file
  (`mc-client-accounts.json`, tokens protected with DPAPI on Windows, in
  plain text elsewhere) and reads only names and UUIDs from the launcher's
  `launcher_accounts.json`, never its tokens. The list ends with a "+
  Microsoft account" row; picking a launcher account that isn't saved asks
  for its sign-in. Every head in the list is Steve's (`getHeadIcon`'s
  `minotar.net` icons aren't downloaded), the list has no scrollbar (rows
  past the 120-unit box are cut off), and its scissor is in exact pixels.
- **Skins and capes.** The cache is always `<gameDir>/assets/skins`
  (there is no `--assetsDir`). OptiFine's `HttpPipeline` (kept-alive
  connections for `http://` capes) is not ported: each download opens its
  own connection, with the same outcome per image. The `textures` payload
  is read with `serde_json`: a `textures` object naming `SKIN` or `CAPE`
  twice keeps the last (Gson's map adapter fails with "duplicate key" and
  gives nothing), its entries are checked in name order rather than the
  payload's (which only decides whether a payload with both a missing URL
  and a foreign host is dropped or ends the lookup), and Gson's lenient
  syntax is refused. Mojang's payloads are plain JSON with one entry per
  type, so none of this shows with real profiles. An `S0C` UUID only in
  `UUID.fromString`'s lenient forms gives the player no profile id.
  CheatBreaker's own capes and wings (its WebSocket cosmetics and their
  "Show CheatBreaker Capes" setting) and `ModuleNickHider` are not
  ported; "Show OptiFine Capes" follows CheatBreaker's global setting.
- **Entity shadows and stuck arrows.** The shadow quads are drawn unlit
  (Java leaves `GL_LIGHTING` on with whatever normal was current, which
  lit from above is full brightness). An arrow stuck in `bipedEars` sits
  at the ears' rest pose: Java's one shared model keeps the angles of the
  last deadmau5 drawn, the port's model is built per frame. Only players,
  items and falling blocks are drawn, so only they cast shadows.

CheatBreaker mod menu (the Right Shift panels):

- **Left out with what they need**: the staff mods' list, the staff key
  binding and the X-ray block picker (staff mods are excluded); the
  crosshair preview under the Crosshair mod's preview label (the mod is
  not ported); "Enable Team View" turning the Teammates mod off; Pack
  Tweaks' "Colored String Color" reloading the world's renderers. The
  minimap's notice always names 'M' (VoxelMap's key is not there). The
  radio, friends, bug report and cosmetics are network features and not
  ported. `SliderElement`, `ColorSliderElement`, `HorizontalSliderElement`,
  `ScrollableElement`, `ElementListElement`, `FlatButtonElement`,
  `ImageButtonElement` and `WorldTimeElement` are not used by the panels
  and not ported.
- **Event timing.** CheatBreaker's key binding widgets read LWJGL's last
  key or mouse event while they draw; the port hands them the presses the
  editor receives and they take them at their next draw. A key without an
  LWJGL name is named "" (CheatBreaker would throw). AutoText is not
  ported, so its hotkeys are never "in use" and the binding being waited
  for is the panel's own rather than the mod's.
- **Where Java crashes or races.** "Reset Settings" on the CheatBreaker
  settings page (where the button is not drawn but keeps its last place)
  does nothing instead of throwing; deleting a profile when its folder
  can't be made does nothing. `loadProfiles` runs when the panel is next
  drawn or clicked instead of on a thread, so the list is never seen half
  built.
- **"Reset Settings"** starts no new editor: the panel builds its widgets
  again and asks the editor for the mod's page at the last scroll, which
  is what the new editor showed.
- **Drawing.** The potion icons are drawn unlit (CheatBreaker draws them
  with the item lighting on, whose result depends on the GL normal left
  current). Each panel puts the GL colour back when it is done, where Java
  leaves the last one set.
- **Kept as CheatBreaker has them**: "Reset Settings" unbinds every mod's
  key bindings; settings hidden by "Customization Level" or their
  condition still take clicks where they were last drawn; the SPEED box
  takes clicks while it is hidden; a profile renamed only in case is
  deleted on Windows (the copy is skipped, the delete is not).

Faithfully reproduced generation quirks: `BiomeGenMesa`'s pillar noises
seeded from `Random(0)` (the first world of a fresh game), the swamp pool
loop that never runs, Hills not initialising its river input's world seed,
the cave carver reading the last column's mutated `topBlock`, and
`func_150573_a`'s swapped column coordinates.

Otherwise none in the implemented surface.

Two source-level oddities worth recording, both faithfully reproduced:

- `S19PacketEntityStatus` is registered at id 26 (0x1A) despite its name
  suggesting 25. `EnumConnectionState` is authoritative.
- `Entity.field_70135_K` is `true` from the constructor and never reassigned,
  making five branches in `moveEntity` unreachable. Reproduced as-is.
- A player's `fireResistance` of 20 keeps `++fire` below zero, so a
  lightning bolt hurts a player but doesn't set them alight by itself
  (its fire blocks would). Reproduced as-is.
- `EntityLivingBase.prevHealth` is only set by `attackEntityFrom`, which
  the client's `EntityClientPlayerMP` overrides to do nothing, so the HUD
  never draws the "lost hearts" highlight; only the outlines flash.
  Reproduced as-is.

---

## Out of scope

- CheatBreaker's `StaffMod` family (anti-cheat evasion).
- CheatBreaker's plugin channels (`CBNetHandler`: the `REGISTER`
  handshake and the server-plugin messages) — these require a matching
  server plugin and are meaningless against vanilla servers. `MC|Brand` is
  vanilla's and is handled (the client sends "vanilla", as the fork's
  `ClientBrandRetriever` does, and keeps the server's brand).
- CheatBreaker's checksum layer on encrypted CheatBreaker servers
  (`CB|INIT`, `CB|PING` / `CB|PONG`, `CBOutboundChannel`,
  `CBChannelInboundHandlerAdap`, `CBPingInboundHandler`, added by
  `NetworkManager.enableEncryption` when the server pinged as protocol
  −1332): only CheatBreaker's own servers, now gone, spoke it.
- Twitch streaming and OBS capture (`natives/`: `twitchsdk.dll`,
  `libmfxsw64.dll`, `graphics-hook64.dll`).
- Mojang Realms (`com.mojang:realms:1.3.5`).
