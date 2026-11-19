# Minecraft 1.7.10 + CheatBreaker → Rust

A native Rust port of Minecraft Java Edition 1.7.10 (protocol 5), with the
legitimate components of the Tellinq CheatBreaker client built in. No Java
runs: no JVM, no JNI, no LWJGL. The client draws with `wgpu`, plays sound with
`rodio` and talks to 1.7.10 servers directly.

It is **playable**, in single player and on multiplayer servers (offline and
online mode, with a Microsoft account). It is not complete: mobs, redstone and
several containers are still missing. [docs/PROGRESS.md](docs/PROGRESS.md) has
the exact state of every part.

## What works

- **Worlds:** Anvil saves loaded and saved, overworld and superflat
  generation block-exact against 1.7.10. Also liquids, fire, weather,
  day/night, random ticks (plants, grass, leaves, ice, snow), bone meal and
  particles.
- **Player:** movement and physics, mining, placing, items, survival (health,
  hunger, air, damage, death), creative.
- **Containers:** inventory, creative, crafting (2×2 and the crafting table,
  every recipe checked against 1.7.10), chests, ender chests, furnaces,
  dispensers and droppers.
- **Multiplayer:**
  - Every protocol 5 play packet and encryption, with server-list pings, LAN
    discovery and SRV lookup.
  - Other players with skins and capes, chat with click and hover events, and
    Tab completion of names and commands.
  - The Tab player list and the scoreboard.
- **Screens:** CheatBreaker's main menu and every title, options, video
  (OptiFine), controls, language, resource pack, shaders list and server
  screen.
- **Vanilla extras:**
  - The F3 debug screen (OptiFine's layout) and the F3+T/S/A/H/P keys.
  - F2 screenshots, saved to `screenshots/` with CheatBreaker's
    "[Open] [Copy]" chat message.
  - F5 and fullscreen (F11).
  - Resource packs, applied for real.
  - OptiFine's custom sky and animated textures.
- **CheatBreaker:**
  - The mod menu (Right Shift), profiles, the HUD layout editor and the HUD
    mods.
  - Chat, Player List, Scoreboard, Perspective, Pack Tweaks, Hit Color,
    Crosshair, Particles, Enchantment Glint and Motion Blur.
  - HitFix and the CPU profiles.
  - Options and profiles are read from and written to the Java client's files.
- **Audio:** every game sound through vanilla's `sounds.json` with its
  attenuation, categories and volume sliders. Background music is not
  ported.

It is also fast: in a local fight benchmark on an RTX 5060 the client runs at
roughly 2,800 FPS.

## Status

| Crate | What it is | Tests |
|---|---|---|
| `mc-core` | `MathHelper` (trig tables, exact floor), vectors, constants | 34 |
| `mc-nbt` | NBT: 12 tag types, modified UTF-8, gzip, size limits | 52 |
| `mc-physics` | `AxisAlignedBB`, `Entity.moveEntity` | 50 |
| `mc-item` | Items, stacks, `InventoryPlayer`, crafting, smelting | 76 |
| `mc-protocol` | Codecs, encryption, chat components, every play packet | 96 |
| `mc-world` | Chunks, Anvil I/O, blocks, biomes, liquids, world generation | 281 |
| `mc-render` | Atlas, mesher, fixed-function emulation, fonts, models, wgpu backend, motion blur | 144 |
| `mc-client` | The game: loop, screens, HUD, entities, network, audio, CheatBreaker | 808 |
| `mc-launcher` | The launcher players are sent | 24 |

**1,565 tests pass (5 ignored).** `cargo fmt` and `cargo clippy --workspace
--all-targets -- -D warnings` are clean.

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo build --release -p mc-client
cargo run --release -p mc-client
```

Without arguments the client opens on the CheatBreaker title screen and uses
`%APPDATA%\.minecraft` as its game directory. Useful options:

| Option | What it does |
|---|---|
| `--gameDir <dir>` | Use another game directory (options, saves, packs) |
| `--world <save>` | Load a single-player world straight away |
| `--server <host:port>` | Connect to a server straight away |
| `--username <name>` | The offline name to play under |
| `--size <w>x<h>` | The window size |
| `--screenshot <png>` | Capture mode: hidden window, drive input with `--key`, `--click`, `--type`, …, save one frame and exit |

Capture mode is how screens and features are checked in tests: it runs the
real event handlers and saves the rendered frame.

## Launcher

`mc-launcher` builds the file to send to players. It is one executable that
carries the native client and CheatBreaker's resources. It does the
following:

- Fetches Mojang's 1.7.10 files from Mojang, or copies them from the player's
  `.minecraft` after checking them against Mojang's SHA-1s.
- Signs in with a Microsoft account that owns Minecraft.
- Starts the client.

Nothing of Mojang's is carried.

```powershell
powershell -ExecutionPolicy Bypass -File tools\package-launcher.ps1
# -> dist\CheatBreaker Launcher.exe
```

The client is installed to `%APPDATA%\.cheatbreaker-rs`. It plays in the
player's `%APPDATA%\.minecraft`, beside the Java client, with the same
options, worlds, resource packs, servers and CheatBreaker profiles. See
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md#the-launcher).

## Documentation

- [docs/PORTING_PLAN.md](docs/PORTING_PLAN.md): the phase sequence and why
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md): audit findings, risks, design
- [docs/PROGRESS.md](docs/PROGRESS.md): the state of each phase
- [docs/COMPATIBILITY.md](docs/COMPATIBILITY.md): what is proven compatible,
  and how multiplayer is tested
- [docs/CHEATBREAKER_INVENTORY.md](docs/CHEATBREAKER_INVENTORY.md): the
  CheatBreaker classes and their port status
- [docs/JAVA_PARITY_AUDIT.md](docs/JAVA_PARITY_AUDIT.md): Java parity checks
- [docs/TODO.md](docs/TODO.md): next tasks

## Layout

```
crates/
├── mc-core/       math, vectors, engine constants
├── mc-nbt/        NBT and Java modified UTF-8
├── mc-physics/    AABB and movement resolution
├── mc-item/       items, inventory, crafting and smelting
├── mc-protocol/   wire codecs, encryption, every 1.7.10 packet
├── mc-world/      chunks, Anvil storage, blocks, world generation
├── mc-render/     wgpu renderer, atlas, mesher, fonts, models
├── mc-client/     the game: window, loop, screens, HUD, network, audio,
│                  CheatBreaker
└── mc-launcher/   the launcher: installs the client and Mojang's files,
                   signs in, starts the game
tools/
├── mpserver/      the reference jar's server code as a local test server
├── gen_blocks.py  block registry generator (from the Java source)
├── gen_items.py   item registry generator
└── package-launcher.ps1
```

Dependencies flow one way, `core ← nbt ← protocol ← client` and
`core ← physics ← world ← item / render ← client`, with no cycles.

## Design notes

**Fidelity over elegance.** Where vanilla behaviour looks wrong, it is ported
as-is and documented. Three examples:

- `MathHelper::sin` reads a 65 536-entry table rather than calling
  `f32::sin`, because the table's quantisation error is part of vanilla
  projectile motion.
- `floor_double(-0.5)` is `-1`, not `0`. Using Rust's `as i32` would shift
  block placement by one in negative coordinates.
- NBT strings use Java modified UTF-8 (NUL as `C0 80`, astral chars as CESU-8)
  while protocol strings use plain UTF-8. Two separate codecs; neither is
  reused for the other.

**Checked against the original.** World generation, crafting and the
multiplayer protocol are compared with the Java code itself. The generators
and recipes run as oracles. Multiplayer runs against the reference jar's own
server code (`tools/mpserver`), in offline and online mode.

**Tested, not assumed.** No subsystem is marked complete in
[PROGRESS.md](docs/PROGRESS.md) unless its tests pass.

## Scope

The CheatBreaker `StaffMod` family is **excluded**: autoclicker, reach,
triggerbot, X-ray, noclip, bunnyhop and FPS spoofing. It exists to defeat
server-side anti-cheat. Everything else is in scope: HUD modules, cosmetics,
friends, emotes, voice chat, resource packs, the menu redesign and the
config. The image upload of CheatBreaker's screenshot message is also left
out, so screenshots never leave the player's computer.

Assets are read from the player's Minecraft installation, never
redistributed.

## Source

The original Java source at `F:\Users\ne\Downloads\Tellinq-CB-1.7.10` is
reference material only and is never modified.

## Toolchain

Rust 1.99, edition 2024 (minimum `rust-version` 1.88). Main libraries:

| Library | Used for |
|---|---|
| `winit` | Window and input |
| `wgpu` | Rendering (Vulkan / DX12) |
| `rodio` | Audio |
| `image` | PNG decoding and screenshots |
| `fontdue` | CheatBreaker's TrueType fonts |
| `tracing` | Logging |
