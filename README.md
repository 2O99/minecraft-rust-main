# Minecraft 1.7.10 + CheatBreaker → Rust

A native Rust port of Minecraft Java Edition 1.7.10 (protocol 5), with the
legitimate components of the Tellinq CheatBreaker client integrated.

This is an early-stage but real implementation: 188 passing tests, clean
`cargo clippy`, and a working release binary. It is **not yet a playable
client** — see [docs/PROGRESS.md](docs/PROGRESS.md) for exactly what exists.

## Status

| Crate | What it is | Tests |
|---|---|---|
| `mc-core` | `MathHelper` (trig tables, exact floor), `Vec3`, constants | 30 |
| `mc-nbt` | NBT: 12 tag types, modified UTF-8, gzip, size limits | 52 |
| `mc-physics` | `AxisAlignedBB`, `Entity.moveEntity` | 49 |
| `mc-protocol` | `PacketBuffer` codecs, packet ids, protocol states | 33 |
| `mc-world` | `NibbleArray`, `ExtendedBlockStorage` | 24 |
| `mc-client` | Binary entry point | — |

```bash
cargo test --workspace     # 188 passing
cargo clippy --workspace   # clean
cargo build --release      # 151 KB binary
cargo run -p mc-client
```

## Documentation

- [docs/PORTING_PLAN.md](docs/PORTING_PLAN.md) — phase sequence and why
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) — audit findings, risks, design
- [docs/PROGRESS.md](docs/PROGRESS.md) — per-phase status
- [docs/COMPATIBILITY.md](docs/COMPATIBILITY.md) — what is proven compatible
- [docs/TODO.md](docs/TODO.md) — next tasks

## Layout

```
crates/
├── mc-core/       math, vectors, engine constants
├── mc-nbt/        NBT and Java modified UTF-8
├── mc-physics/    AABB and movement resolution
├── mc-protocol/   wire codecs, packet ids, protocol states
├── mc-world/      chunk storage primitives
├── mc-client/     binary and game loop scaffold
└── mc-launcher/   the launcher: installs the client and Mojang's files,
                   signs in, starts the game
```

Dependencies flow one way — `core ← nbt ← protocol ← client` and
`core ← physics ← world ← client` — with no cycles.

## Launcher

`mc-launcher` makes the file to send to players: one executable that
carries the native client and CheatBreaker's resources, fetches Mojang's
1.7.10 files from Mojang (or copies them from the player's `.minecraft`,
checked against Mojang's SHA-1s), signs in with a Microsoft account that
owns Minecraft and starts the client. Nothing of Mojang's is carried.

```powershell
powershell -ExecutionPolicy Bypass -File tools\package-launcher.ps1
# -> dist\CheatBreaker Launcher.exe
```

The client goes to `%APPDATA%\.cheatbreaker-rs` and plays in the player's
`%APPDATA%\.minecraft`, with the Java client's options, worlds, resource
packs and servers. See
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md#the-launcher).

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

**Verifiable first.** The lowest layers were ported first because the Java
source pins their exact behaviour, which makes real fidelity tests possible.
The renderer was deliberately left for later: vanilla 1.7.10 uses LWJGL 2
immediate-mode OpenGL with no modern equivalent, so there is no oracle to test
it against yet.

**Tested, not assumed.** No subsystem is marked complete in
[PROGRESS.md](docs/PROGRESS.md) unless its tests pass.

## Scope

The CheatBreaker `StaffMod` family — autoclicker, reach, triggerbot, X-ray,
noclip, bunnyhop, FPS spoofing — is **excluded**. It exists to defeat
server-side anti-cheat. Everything else (HUD modules, cosmetics, friends,
emotes, voice chat, resource packs, menu redesign, config) is in scope.

Assets are read from the user's Minecraft installation, never redistributed.

## Source

The original Java source at `F:\Users\ne\Downloads\Tellinq-CB-1.7.10` is
reference material only and is never modified. Java is not used at runtime;
there is no JNI and no JVM in the deliverable.

## Toolchain

Rust 1.99 (edition 2021). `winit`, `wgpu`, `tokio`, `rodio` and `tracing` are
planned for the renderer, network, audio and logging layers respectively.
