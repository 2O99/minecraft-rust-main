# PORTING_PLAN

How the 16 phases are sequenced, and why.

Current state: phases 1–3 complete; phases 7, 8 and 12 partially complete.
188 tests passing.

---

## Ordering principle

Port in dependency order, and put the testable, verifiable subsystems first.

The lowest layers — NBT, protocol codecs, AABB collision — have two properties
that make them the right place to start:

1. Their Java behaviour is **pinned by the source**. NBT writes exact bytes;
   VarInt has a known encoding; `moveEntity` has an exact operation order.
   That makes it possible to write tests that prove fidelity rather than
   merely exercise the code.
2. They are **pure**. No window, no GPU, no audio device. They run in CI.

The renderer, by contrast, cannot be verified against the original at all:
vanilla 1.7.10 uses LWJGL 2 immediate-mode OpenGL, which has no modern
equivalent, so "correct" can only mean "looks the same". Starting there would
produce a large amount of unverifiable code.

## Phase plan

| # | Phase | Status | Depends on |
|---|---|---|---|
| 1 | Full audit | `[x]` | — |
| 2 | Class/dependency mapping | `[x]` | 1 |
| 3 | Rust workspace | `[x]` | 2 |
| 4 | Windowing + game loop | `[~]` | 3 |
| 5 | Basic rendering | `[~]` | 4 |
| 6 | Textures and blocks | `[~]` | 5 |
| 7 | World and chunks | `[~]` | 6, 3 |
| 8 | Player, physics, collisions | `[x]` | 3 |
| 9 | Entities and gameplay | `[ ]` | 7, 8 |
| 10 | Inventory and interfaces | `[~]` screens, HUD, player inventory and creative done; crafting/containers pending | 9 |
| 11 | Audio | `[ ]` | 3 |
| 12 | Multiplayer + 1.7.10 protocol | `[~]` | 3 |
| 13 | CheatBreaker integration | `[~]` main menu, fonts, pause menu, key bindings | 5, 10, 12 |
| 14 | WebSocket | `[ ]` | 12 |
| 15 | Optimisation | `[ ]` | all |
| 16 | Final tests + compatibility | `[ ]` | all |

Phase 8 is marked complete ahead of phases 4–7 because it depends only on
`mc-core` and is fully verifiable in isolation. Doing it now means the movement
semantics are locked down and tested before any renderer exists to hide bugs
in them.

## Next steps, in order

Status 2026-11-15: the options screens are complete (vanilla, every
OptiFine page, Shaders, the CheatBreaker resource pack manager with packs
applied to textures). Remaining menu stubs (create world, shader options,
stats, achievements, HUD editor) are tracked in TODO; the next large items
are player movement, the play protocol and world generation (needed by
Create World).

Status update: terrain generation, population and Create World are done
(block-exact against the Java oracle, playable and saved). Next: the HUD,
player and inventory (requested), then structures, the flat-world
customiser and a light engine.

Status update: the HUD, player state and the survival and creative
inventories are done. Next: structures, the flat-world customiser, a
light engine, then crafting and item entities.

1. ~~`Chunk`~~ and 2. ~~Anvil I/O~~ — done 2026-11-15, validated on a real
   save (see PROGRESS).

3. **Render saved worlds** — `MeshSource` over Anvil chunks in `mc-client`;
   retire `FlatWorld`.

4. **Block registry** (`mc-world`) — `Block`/`Blocks`, 138 block classes.
   Needed by chunk lighting, rendering and collision.

4. **Individual packets** (`mc-protocol`) — 62 `Sxx` + 21 `Cxx` classes.
   Mechanically large but low-risk: each is an encode/decode pair over
   `PacketBuffer`. A round-trip test per packet is the whole verification.

5. **Network pipeline** (`mc-protocol`) — Netty → Tokio: length-prefixed
   framing, compression codec, ordered delivery. Then the handshake → login →
   play transition, with tests driven by recorded byte sequences.

6. **Renderer** (`mc-render`, new crate) — the largest single item. Requires
   `winit` + `wgpu` first, then a batched chunk mesher. This is where the
   fixed-function-to-modern-GPU rewrite happens, and where the LWJGL 2 display
   list and immediate mode assumptions have to be replaced by vertex buffers
   without changing visible output.

## Verification strategy

Three tiers, in increasing cost:

**Unit** (in use). Each ported type carries tests asserting exact values:
wire bytes for NBT and VarInt, numeric results for `MathHelper`, geometric
outcomes for `moveEntity`. Where the Java source pins a value, the test uses
that value, not a recomputation.

**Differential** (blocked). With Maven installed, the Java source could be
built and used to generate reference outputs — NBT files, encoded packets,
movement traces — for direct comparison against the Rust implementation. This
is the strongest check available and is worth setting up before the renderer
work begins. Java 8 is present; Maven is not.

**Integration** (pending). A real 1.7.10 server (Spigot/Paper 1.7.10, or
vanilla) for the protocol; real Anvil world saves for chunk I/O. Needed to
substantiate any compatibility claim.

No subsystem will be marked `[x]` in [PROGRESS.md](PROGRESS.md) on the basis of
unit tests alone where a stronger tier is feasible.

## Non-goals

- **Anti-cheat evasion.** The `StaffMod` family is excluded. See
  [ARCHITECTURE.md](ARCHITECTURE.md#scope-decision).
- **JVM or JNI at runtime.** The deliverable is a native binary. Java is used
  only as a reference during development, never as an execution backend.
- **Asset redistribution.** Textures, sounds and fonts stay with the user's
  Minecraft installation. The port reads assets; it does not ship them.
- **Benchmark-led redesign.** Fidelity to 1.7.10 outranks performance. Where
  they conflict, the Java behaviour wins and the divergence is documented.

## Risks

See §7 of [ARCHITECTURE.md](ARCHITECTURE.md). The two that shape the schedule:

- **The renderer rewrite** has no fidelity oracle. Expect to validate by
  screenshot comparison against the original client, which needs a working
  Java build to produce reference images.
- **The WebSocket server is a reconstruction**, so its message definitions are
  a best guess at the original protocol, not ground truth. Ported WS support
  should be treated as provisional until tested against a live original server.
