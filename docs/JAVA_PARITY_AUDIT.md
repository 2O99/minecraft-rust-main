# Java ↔ Rust parity audit (2026-11-18)

The reference is the CheatBreaker 1.7.10 Java source next to the port
(`Tellinq-CB-1.7.10/src/main/java`). This audit compares the modules
`ModuleManager` registers and the game hooks they reach, then the vanilla
and OptiFine behaviour found missing on the way. "Ported" means the
settings match Java's constructor (names, defaults, ranges, conditions,
order) and the game reads them where Java does. It does not mean a
setting's effect was compared on screen with the Java client. Items
marked *unverified* were tested by unit tests only.

## CheatBreaker modules (`ModuleManager.playerMods`)

| Module | Status | Notes |
|---|---|---|
| ToggleSprint | Ported | |
| Potion Effects | Ported | |
| Armor Status | Ported | |
| Key Strokes | Ported | |
| Scoreboard | Ported | |
| Player List | Ported | |
| Chat | Ported | |
| Enchantment Glint | Ported | |
| **Crosshair** | **Ported in this pass** | Custom cross, dot, outline, colours, pack crosshair, Vanilla Blending (a new `Blend::SrcColor` for it off). The editor's preview background is kept as a setting; the preview itself was already drawn. *Unverified on screen.* |
| **Hit Color** | **Ported in this pass** | Colour, armour, brightness, the two fades; off gives vanilla's red 40 %. Players are the only living entities the port draws. |
| Particles | Ported | |
| **Pack Tweaks** | **Ported in this pass** (was settings kept in the profile only) | Clear Glass, first-person fire (opacity, height), fire on entities, the vignette (Vanilla / Static / Amplified, opacity, min / max, multiplier), pumpkin overlay (on/off, opacity), transparent inventory, container tooltips, dropped items (rotate towards camera, 3D face player). "Colored String" and its colour are settings only: the port draws tripwire as its box, without `renderBlockTripWire`. |
| **Perspective** | **Ported in this pass** | Drag to Look (hold/toggle, Look View, pitch lock, inverts), Back/Front look (hold/toggle), screen and hand bobbing apart with intensities and "only while sprinting", hurt camera on/off and intensity, Static Swiftness, Aiming Multiplier. Keys "Drag to look" (Left Alt), "Back look", "Front look" in Controls. |
| CPS, FPS, Memory Usage, Potion Counter, Combo Counter, Sprint Reset Counter, Reach Display, Server Address, Clock, Saturation | Ported | |
| Coordinates | Missing | Profile section kept. |
| Zans Minimap | Missing | Large (its own renderer); section kept. |
| Boss bar | Missing | Vanilla's boss bar draws; the mod's options do not exist. |
| Cooldowns | Missing | Needs the server's CB plugin-channel cooldown packets. |
| Notifications | Missing | Needs the CB plugin channel. |
| Direction HUD | Missing | |
| Environment Changer | Missing | |
| Nametag | Missing | Vanilla name tags draw. |
| Nick Hider | Missing | |
| Auto Text | Missing | |
| Block Overlay | Missing | Vanilla's selection box draws. |
| Ping | Missing | Needs `OldServerPinger`'s fallback as Java does. |
| Pack Display | Missing | |
| Motion Blur | Missing | A shader module. |
| Staff mods (xray, noclip, …) | Excluded on purpose | Sections kept only. |

## Client behaviour restored in this pass

- **HitFix**: the network queue is drained before each tick and once
  after the tick loop, as `Minecraft.runGameLoop` does with "Improved hit
  registration" on (`GlobalSettings`, on by default). HitFix-Mod's
  `REGISTER`/`1337` handshake is not sent: the CheatBreaker reference this
  port follows does not send it, and it identifies the mod to a server
  without changing timing.
- **Smooth camera** (`key.smoothCamera`, unbound by default in 1.7.10):
  `MouseFilter` and `EntityRenderer`'s smoothing as vanilla does. Its key
  could be bound but did nothing.
- **Bow zoom** in `getFOVMultiplier` (vanilla's, scaled by Perspective's
  Aiming Multiplier). A drawn bow did not narrow the view.
- **Billboards in the front view** (`RenderManager.cacheActiveRenderInfo`
  negates the pitch in view 2). Name tags and particles faced the wrong
  way vertically in F5's front view.
- **OptiFine's Vignette option** (`Config.isVignetteEnabled`: Default
  follows graphics, Fast hides it, Fancy shows it). The option was in the
  menu and did nothing.

## Behaviour found missing and left as it is

- The modules marked Missing above.
- `renderBlockTripWire` (Colored String).
- Shaders' own vignette switch (`Shaders.isVignette`), as the port has no
  shader packs.
