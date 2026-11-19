# CheatBreaker Client — Functional Inventory (Java → Rust Porting)

Source audited: `F:\Users\ne\Downloads\Tellinq-CB-1.7.10\src\main\java\com\cheatbreaker\client`
Port root: `F:\Users\ne\Downloads\Tellinq-CB-1.7.10-RUST`
Audit date: 2026-11-15

This document is a **documentation artifact only**. No Rust code was written or modified
in producing it.

---

## 1. Summary

### 1.1 Totals

| Metric | Count |
|---|---|
| Java classes under `com.cheatbreaker.client.*` | **420** |
| Total Java source lines in the package | 40 206 |
| Files with more than one top-level type declaration | 0 |
| Root-level classes (package `com.cheatbreaker.client`) | 1 (`CheatBreaker`) |
| Classes in `util/font/` (shaded fastutil — see §14) | 79 |

Top-level package split (sums to 420):

| Package | Classes |
|---|---|
| `util` (incl. 79 in `util/font`) | 117 |
| `ui` | 95 |
| `module` | 83 |
| `network` | 70 |
| `event` | 21 |
| `cosmetic` | 19 |
| `audio` | 11 |
| `config` | 3 |
| `com.cheatbreaker.client` (root) | 1 |

### 1.2 Portability status counts

| Status | Count |
|---|---|
| `PORTADO` (ported, faithful) | **24** |
| `EQUIVALENTE` (same behaviour, different mechanism) | **3** |
| `PENDENTE` (parcial) | **5** |
| `PENDENTE` (stub screen) | **2** |
| `NÃO NECESSÁRIO` | **2** |
| `Excluded` (anti-cheat evasion) | **11** |
| `Not started` | **373** |
| **Total** | **420** |

Legend: `PORTADO` — ported with the original behaviour; `EQUIVALENTE` —
same user-visible result through a different mechanism, reason given in the
row; `NÃO NECESSÁRIO` — deliberately not ported, reason given; `PENDENTE` —
partially ported or opened as a logged "not ported" stub.

**Coverage:** all 420 classes are enumerated in the tables below, one row each
(verified by an automated check of every file under
`com/cheatbreaker/client/**/*.java` against this document).

**CheatBreaker porting has started on the UI side** (2026-11-15): the
fades, main-menu elements, the default `MainMenu`, the TrueType fonts, the
unsafe-server warning, the pause-menu changes and the resource pack
manager. The pause menu itself is
vanilla's `GuiIngameMenu` as modified by CheatBreaker, so it is tracked in
`docs/PROGRESS.md` rather than here. The vanilla in-game HUD is ported
with CheatBreaker's `hotbarScale` global setting honoured at its default
("Default"); the setting itself has no UI yet. Module system, HUD modules,
cosmetics, config and networking are `Not started`.

### 1.3 The excluded set (11 classes)

`module/impl/staff/StaffMod.java` plus the ten classes in `module/impl/staff/impl/`:

`StaffModuleAutoClicker`, `StaffModuleBunnyhop`, `StaffModuleFastPlace`,
`StaffModuleFPSSpoofer`, `StaffModuleNametags`, `StaffModuleNoclip`,
`StaffModuleProjectileModifiers`, `StaffModuleReach`, `StaffModuleTriggerBot`,
`StaffModuleXray`.

These exist to defeat server-side anti-cheat (reach extension, autoclicker, triggerbot,
noclip, X-ray, FPS spoofing, projectile modifier abuse, staff nametag ESP). They are
`Excluded` per project scope.

**The exclusion is not clean.** Six non-excluded classes have hard compile-time
references into the staff package and will need those edges stubbed or removed:

| Non-excluded class | Coupling to staff package |
|---|---|
| `module/ModuleManager` | 10 `public final StaffMod` fields; `List<StaffMod> staffMods`; constructs all 10 |
| `config/ConfigManager` | reads/writes staff keybinds and `staffModuleXray.getBlocks()` in 6 places |
| `network/plugin/CBNetHandler` | `handleStaffModState`, `StaffModuleNametags.setMap(...)`, disables all staff mods on connect |
| `ui/module/HudLayoutEditorGui` | `staffModulesElement` list, `isUsingStaffModules()` in 3 layout calls |
| `ui/element/module/ModuleListElement` | `isStaffMods` branch, staff keybind element, X-ray block picker |
| `ui/element/type/custom/XRayOptionsElement` | renders `staffModuleXray.getBlocks()` — **no other consumer exists** |

`XRayOptionsElement` in particular has exactly one call site, and it is
`ModuleListElement` line 132 gated on `staffModuleXray`. It is marked `Not started`
per the scope rule but is effectively dead once staff mods are removed.

### 1.4 Top 10 highest-priority classes to port first

Ranked by measured fan-in (number of files in `com.cheatbreaker.client` that mention
the identifier) plus structural role.

| # | Class | Fan-in | Justification |
|---|---|---|---|
| 1 | `com.cheatbreaker.client.CheatBreaker` | 122 | The singleton root. Owns `EventBus`, `ModuleManager`, `CosmeticManager`, `EmoteManager`, `AudioManager`, `FriendsManager`, `DashManager`, `TitleManager`, `WorldBorderManager`, `ProfileHandler`, `ConfigManager`, `GlobalSettings`, `CBNetHandler` and all 12 `CBFontRenderer` instances. Nothing else can be ported without a placeholder for this. |
| 2 | `event.EventBus` | 23 | Every module, manager and overlay registers through `addEvent`/`handleEvent`. The `Event` / `EventData` (cancelable) pair must exist before any of the 19 event types or 40+ subscribers. |
| 3 | `module.AbstractModule` | 54 | Base class of every player module. Holds anchor, scale, translation, dimension, `Setting` registry and the `scaleAndTranslate(ScaledResolution)` GL transform used by all HUD rendering. |
| 4 | `module.data.Setting` | 69 | Typed setting value object. `getType()` infers `SettingType` by runtime `getClass()`; carries color, keycode, min/max, accepted values, conditions and change consumers. Read/written by `ConfigManager` and rendered by ~20 UI elements. |
| 5 | `module.ModuleManager` | 4 (structurally ~40) | Low fan-in by name but constructs and owns every module instance. It is the single registry the config, HUD editor and module list all read from. |
| 6 | `config.GlobalSettings` | 21 | The client-wide `Setting` list (radio volume, FPS boost, keybind fix, pack menu, mod scale, cape toggles, Discord RPC, unsafe/pinned server lists). Also holds the 5 global `KeyBinding`s. |
| 7 | `ui.util.RenderUtil` | 64 | 15 static GL drawing primitives: rounded rects, circles, radial gradients, scissor boxes, gradient rects with outline, icon rendering. Every HUD module and UI element depends on it. |
| 8 | `ui.module.GuiAnchor` + `ui.module.AnchorHelper` | 23 | Screen-anchor enum (10 values) and the position resolver that converts anchor + translation into scaled pixel coordinates. Required by every HUD module and by the layout editor's drag/snap logic. |
| 9 | `ui.util.font.CBFont` / `CBFontRenderer` | 9 (by name; ~40 by field access) | Custom TTF font atlas renderer. `CheatBreaker` exposes 12 named instances (`playBold22px` … `robotoRegular13px`) that are referenced as public fields throughout the UI. Text rendering is a hard prerequisite for any screen. |
| 10 | `config.ConfigManager` | — | Line-oriented `key=value` persistence for global config, per-profile module/setting state, mutes and X-ray blocks. Needed to make any ported setting survive a restart. |

Honourable mentions (needed early but with narrower blast radius):
`ui.theme.CBTheme` (19, the entire light/dark colour table), `ui.AbstractGui` and
`ui.mainmenu.AbstractElement` (24 each, the two UI base classes),
`ui.element.AbstractModulesGuiElement` (24, base of all module-GUI widgets).

### 1.5 Rust module mapping (proposed)

Existing workspace crates: `mc-core`, `mc-nbt`, `mc-physics`, `mc-protocol`, `mc-world`,
`mc-client`, `mc-render`. Proposed additions for the CheatBreaker layer:

| Proposed crate | Absorbs |
|---|---|
| **`mc-cheatbreaker`** (new) | Everything in `com.cheatbreaker.client.*` that is client logic: `core` (CheatBreaker root + managers), `event`, `module`, `hud`, `config`, `cosmetic`, `net::plugin`, `net::ws`, `util` |
| **`mc-ui`** (new) | `ui/**` — screens, elements, fading, theme, warning screens, main menu |
| **`mc-audio`** (new) | `audio/**` — microphone enumeration, DashRadio streaming, UI sounds |
| **`mc-render`** (existing) | GL drawing primitives: `ui.util.RenderUtil`, `ui.util.HudUtil`, `ui.util.font.*`, `util.GlStateManager`, `util.render.*` |
| **`mc-protocol`** (existing) | Wire codec only: `network.ByteBufWrapper`, `network.plugin.CBPacket` + registry, `network.websocket.WSPacket` + registry |

Module paths used throughout this document follow that layout, e.g.
`mc-cheatbreaker::core::CheatBreaker`, `mc-ui::element::AbstractModulesGuiElement`,
`mc-render::font::CBFontRenderer`.

---

## 2. Core / entry point (1 class)

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `com.cheatbreaker.client.CheatBreaker` | Singleton client root. `initialize()` runs the 8-phase loading screen (fonts → properties → profiles → session → configs → overlay → player assets → finishing), then owns every subsystem manager and the 12 `CBFontRenderer` instances. Also defines the 4 plugin-message channels (`CB-Client`, `Lunar-Client`, `lunarclient:pm`, `CB-Binary`), the universal 8 kHz 16-bit mono audio format, and Discord Rich Presence. | MC: `Minecraft`, `ScaledResolution`, `ThreadDownloadImageData`, `SimpleReloadableResourceManager`, `Config`. CB: nearly every manager. Ext: Lombok, Guava, Discord IPC (`com.jagrosh.discordipc`) | All | `Not started` | `mc-cheatbreaker::core::CheatBreaker` |

---

## 3. Event system (21 classes)

`EventBus` is a `ConcurrentHashMap<Class<? extends Event>, CopyOnWriteArrayList<Consumer>>`.
`handleEvent` walks the class hierarchy from the concrete event class up to (excluding)
`Event`, dispatching at each level. Failures are caught and printed rather than
propagated.

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `event.EventBus` | Publish/subscribe bus with `Event` (plain) and `EventData` (adds `canceled` flag) nested base classes. Dispatch walks the superclass chain. | JDK: `ConcurrentHashMap`, `CopyOnWriteArrayList`, `Consumer`, `Serializable`. Lombok | Event | `Not started` | `mc-cheatbreaker::event::bus` |
| `event.impl.ChatEvent` | Carries the inbound `S02PacketChat`. | MC: `S02PacketChat` | Event, Chat | `Not started` | `mc-cheatbreaker::event::chat` |
| `event.impl.ClickEvent` | Mouse click, cancelable (`@Cancelable`), carries `mouseButton`. | CB: `Cancelable` | Event, Input | `Not started` | `mc-cheatbreaker::event::input` |
| `event.impl.ClickStateEvent` | Mouse button press/release, carries `mouseButton` + `state`. | — | Event, Input | `Not started` | `mc-cheatbreaker::event::input` |
| `event.impl.CollisionEvent` | Cancelable; carries the `AxisAlignedBB` list and the entity x/y/z so listeners can add or drop collision boxes. | MC: `AxisAlignedBB` | Event, Physics | `Not started` | `mc-cheatbreaker::event::world` |
| `event.impl.ConnectEvent` | Fired when the client joins a server. | — | Event, Net | `Not started` | `mc-cheatbreaker::event::net` |
| `event.impl.DisconnectEvent` | Fired on disconnect. | — | Event, Net | `Not started` | `mc-cheatbreaker::event::net` |
| `event.impl.GuiDrawBypassDebugEvent` | Like `GuiDrawEvent` but fires even when F3 debug is open, so scoreboard etc. can still render. Carries `ScaledResolution`. | MC: `ScaledResolution` | Event, HUD | **`PORTADO`** (`ModImpl::draw_bypass_debug`, a pass between `PreviewDrawEvent`'s and `GuiDrawEvent`'s; the port has no F3 screen yet, so `GuiDrawEvent` always follows) | `mc-client::cb::hud, mc-client::cb::module` |
| `event.impl.GuiDrawEvent` | Per-frame 2D overlay draw tick; carries `ScaledResolution`. The main HUD render hook. | MC: `ScaledResolution` | Event, HUD | `Not started` | `mc-cheatbreaker::event::render` |
| `event.impl.InitializationEvent` | Fired once at the end of `CheatBreaker.initialize()`. | — | Event | `Not started` | `mc-cheatbreaker::event::lifecycle` |
| `event.impl.KeepAliveEvent` | Fired on server keepalive; used by the notification module to expire toasts. | — | Event, Net | `Not started` | `mc-cheatbreaker::event::net` |
| `event.impl.KeyboardEvent` | Carries the pressed key code. | — | Event, Input | `Not started` | `mc-cheatbreaker::event::input` |
| `event.impl.LoadWorldEvent` | Carries the new `WorldClient`. | MC: `WorldClient` | Event, World | `Not started` | `mc-cheatbreaker::event::world` |
| `event.impl.PlayerAnimationEvent` | Emote hook; carries `AnimationStage`, `AbstractClientPlayer`, `ModelBiped`, `partialTicks`. | CB: `AnimationStage`. MC: `AbstractClientPlayer`, `ModelBiped` | Event, Cosmetic | `Not started` | `mc-cheatbreaker::event::render` |
| `event.impl.PlayerLookEvent` | Fired when the player's look direction changes. | — | Event | `Not started` | `mc-cheatbreaker::event::input` |
| `event.impl.PluginMessageEvent` | Carries `channelName` + `bufferData` for a custom payload. | — | Event, Net | `Not started` | `mc-cheatbreaker::event::net` |
| `event.impl.PreviewDrawEvent` | Draw tick for the HUD-editor preview pane; carries `ScaledResolution`. | MC: `ScaledResolution` | Event, HUD, UI | `Not started` | `mc-cheatbreaker::event::render` |
| `event.impl.RenderWorldEvent` | Per-frame 3D world render hook; carries `partialTicks`. | — | Event, Render | `Not started` | `mc-cheatbreaker::event::render` |
| `event.impl.TickEvent` | Client tick. | — | Event | `Not started` | `mc-cheatbreaker::event::tick` |
| `event.impl.UpdateEvent` | Player motion update; carries x/y/z, yaw, pitch, onGround. | — | Event, Physics | `Not started` | `mc-cheatbreaker::event::tick` |
| `event.impl.eventhandler.Cancelable` | Runtime marker annotation (`@Target(TYPE)`) marking an event as cancelable. Purely declarative in this codebase. | JDK annotations | Event | `Not started` | `mc-cheatbreaker::event::bus` |

---

## 4. Module framework (9 classes)

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `module.AbstractModule` | Base of every player module. Owns name, enabled state, `GuiAnchor`, x/y translations, width/height, the four built-in `Setting`s (`scale`, `guiScale`, `toggleKeybind`, `hideFromHUDKeybind`), and the `scaleAndTranslate(ScaledResolution)` / `masterScale()` GL transform pipeline. Also carries the `staffModuleEnabled` flag used by the (excluded) staff package. | CB: `CheatBreaker`, `EventBus`, `ClickEvent`, `KeyboardEvent`, `CustomizationLevel`, `PreviewType`, `Setting`, `ui.module.*`. MC: `Minecraft`, `ScaledResolution`, `ResourceLocation`. GL11 | Module, HUD, Config | `Not started` | `mc-cheatbreaker::module::base` |
| `module.ModuleManager` | Constructs and owns every module instance (`playerMods`, `staffMods`), the `Map<Setting, KeybindElement>` keybind registry, and typed public fields for each module. Registers `LoadWorldEvent`, `KeyboardEvent`, `ConnectEvent`, `DisconnectEvent` handlers on the bus. | CB: all module impls, `EventBus`, 6 event types, `Setting`, `SettingType`, `KeybindElement`, `ModuleVoiceChat`, `ResourcePackManager`, staff impls. MC: `Minecraft`, `ServerData`, `EnumChatFormatting` | Module, Config, UI | `Not started` | `mc-cheatbreaker::module::manager` |
| `module.data.Setting` | Fluent value object for one configurable option. `getType()` infers `SettingType` from the runtime class of `value`; supports min/max, accepted values, parent/child conditions, keycodes, mouse binds, color arrays, unit, center label and left/right icons. | CB: `CheatBreaker`, `AbstractModule`. JDK: `java.awt.Color`, `BooleanSupplier`, `Consumer` | Module, Config, UI | `Not started` | `mc-cheatbreaker::module::setting` |
| `module.data.SettingType` | Enum: `STRING`, `STRING_ARRAY`, `FLOAT`, `INTEGER`, `DOUBLE`, `BOOLEAN`, `ARRAYLIST`. Drives both UI widget selection and config (de)serialization. | — | Module, Config, UI | `Not started` | `mc-cheatbreaker::module::setting` |
| `module.data.ValueType` | Enum with a single constant `PERCENTAGE`. No references anywhere in the package — appears to be vestigial. | — | Module | `Not started` | `mc-cheatbreaker::module::setting` |
| `module.data.CustomizationLevel` | Enum: `SIMPLE`, `MEDIUM`, `ADVANCED`. Gates how many settings a module exposes. | — | Module, UI | `Not started` | `mc-cheatbreaker::module::data` |
| `module.data.PreviewType` | Enum: `LABEL`, `ICON`. Controls how a module is drawn in the HUD editor preview. | — | Module, UI | `Not started` | `mc-cheatbreaker::module::data` |
| `module.data.ScreenLocation` | Enum: `RIGHT_BOTTOM`, `LEFT_BOTTOM`, `RIGHT_TOP`, `LEFT_TOP`. Used by `HudLayoutEditorGui` for guide placement. | — | Module, UI | **`PORTADO`** | `mc-client::gui::hud_editor::editor` |
| `module.data.MiniMapRules` | Enum: `NEUTRAL`, `ALLOWED`, `FORCED_OFF`. Server-side minimap policy received via `PacketServerRule`. | — | Module, Net | `Not started` | `mc-cheatbreaker::module::data` |

---

## 5. Module implementations (74 classes — 63 in scope, 11 excluded)

Breakdown: fixes 1, normal 3, HUD main 9, armour status 3, cooldowns 2, keystrokes 2,
simple HUD 13, combat simple HUD 4, misc 2, perspective 3, shader 3, vanilla 7,
**staff 11 (excluded)**, pack manager 11.


### 5.1 Fixes (1)

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `module.impl.fixes.ModuleKeybindFix` | Not an `AbstractModule`. On each tick, when a screen closes, reflectively walks every `KeyBinding` field of `GameSettings` and re-asserts the pressed state so keys held across a GUI transition are not dropped. Honours `excludeSneakKeybind` / `excludeThrowKeybind` and skips inventory/chat/command. | CB: `CheatBreaker`, `GlobalSettings`, `TickEvent`. MC: `GameSettings`, `KeyBinding`, `Minecraft`. LWJGL `Keyboard`. JDK reflection | Module, Input | `Not started` | `mc-cheatbreaker::module::impl::fixes` |

### 5.2 Normal — top level (3)

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `module.impl.normal.ModuleMiniMap` | Wraps the bundled VoxelMap (`com.thevoxelbox.voxelmap.VoxelMap`) as a CB module ("Zans Minimap"), anchored top-right. Warns via the notification module if the server forced the minimap off. | CB: `AbstractModule`, `GuiAnchor`, `MiniMapRules`, `GuiDrawEvent`, `CheatBreaker`. Ext: `VoxelMap` | HUD, Ext | `Not started` | `mc-cheatbreaker::module::impl::minimap` |
| `module.impl.normal.ModulePackTweaks` | Collection of texture overrides: clear glass, colored bow string, first-person fire (opacity/height, on entities), forced vignette, pumpkin overlay, transparent inventory, tooltips, face camera, y-rotation. | CB: `AbstractModule`, `CustomizationLevel`, `Setting`. MC: `ResourceLocation` | Render, Pack | `Not started` | `mc-cheatbreaker::module::impl::pack` |
| `module.impl.normal.ModuleTeammates` | Not an `AbstractModule`. Renders teammate name markers and off-screen direction arrows projected through the modelview/projection matrices (GLU). Teammates are created from `PacketTeammates`. Assigns one of 10 preset colours per teammate. | CB: `CBTeammate`, `GuiDrawEvent`, `DisconnectEvent`, `CheatBreaker`. MC: `ScaledResolution`, `OpenGlHelper`, `Tessellator`, `GameSettings`, `EntityPlayer`, `Vec3`. LWJGL `BufferUtils`, `GL11`, `GLU` | Render, Net | `Not started` | `mc-cheatbreaker::module::impl::teammates` |

### 5.3 HUD modules — main (9)

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `module.impl.normal.hud.FPS` | Legacy FPS module, annotated `@Deprecated`. Superseded by `hud.simple.impl.ModuleFPS`. Retained for config compatibility. | CB: `AbstractModule`, `GuiAnchor`, `Setting`, `GuiDrawEvent`. MC: `Gui`, `Minecraft`. GL11 | HUD | `Not started` | `mc-cheatbreaker::hud::legacy` |
| `module.impl.normal.hud.ModuleBossBar` | Replaces the vanilla boss bar with a skinnable one (background, border, text colour, scale, anchor). | CB: `AbstractModule`, `HudLayoutEditorGui`, `RenderUtil`, `GuiAnchor`, events. MC: `FontRenderer`, `Gui`, `BossStatus`, `ResourceLocation`. GL11 | HUD | `Not started` | `mc-cheatbreaker::hud::bossbar` |
| `module.impl.normal.hud.ModuleCoordinates` | XYZ + facing display. Also handles a legacy click-to-copy interaction. | CB: `AbstractModule`, `GuiAnchor`, `HudLayoutEditorGui`, `ClickEvent`, `GuiDrawEvent`, `TickEvent`. MC: `Minecraft`, `MathHelper`. GL11 | HUD | `Not started` | `mc-cheatbreaker::hud::coordinates` |
| `module.impl.normal.hud.ModuleDirectionHUD` | Cardinal-direction compass strip (N/E/S/W with interpolated position). | CB: `AbstractModule`, `HudUtil`, `GuiAnchor`, `HudLayoutEditorGui`, `GuiDrawEvent`. MC: `Gui`, `MathHelper`, `ResourceLocation`. GL11 | HUD | `Not started` | `mc-cheatbreaker::hud::direction` |
| `module.impl.normal.hud.ModuleNotifications` | Toast notification queue. `send(type, message, duration)` pushes; each `Notification` animates in, holds and fades. Driven by `KeepAliveEvent`, `TickEvent`, `GuiDrawEvent`. Inner class `Notification` holds per-toast state. | CB: `AbstractModule`, `RenderUtil`, `CBFontRenderer`, `CheatBreaker`. MC: `Gui`, `ScaledResolution`, `ResourceLocation`. GL11 | HUD, Net | `Not started` | `mc-cheatbreaker::hud::notifications` |
| `module.impl.normal.hud.ModulePlayerList` | Replaces the tab-list overlay: row backgrounds, self/CB-user highlighting, ping as bars or numbers with dynamic colour, name shadows, CB logo. Integrates `ProfileHandler` and `ModuleNickHider`. | CB: `AbstractModule`, `HudLayoutEditorGui`, `RenderUtil`, `ModuleNickHider`, `ProfileHandler`, `GuiAnchor`. MC: `FontRenderer`, `Gui`, `GuiPlayerInfo`, `NetHandlerPlayClient`, scoreboard classes, `EnumChatFormatting`. GL11 | HUD, Net | **`PENDENTE`** (parcial) — its settings, `render` (background, rows, ping colours, own-row / own-name highlights, ping bars or numbers, the list objective's scores), drawn on `GuiDrawEvent` at its anchor or, off the HUD, by `GuiIngame` in vanilla's spot; preview. CB users' logo and highlights wait for `ProfileHandler` (the WebSocket), which knows no one; no Nick Hider, so names stay as they are | `mc-client::cb::mods::player_list, mc-client::gui::hud` |
| `module.impl.normal.hud.ModulePotionEffects` | Skinnable active-effects list: icon, name, amplifier, roman numerals, duration, compact mode, sorting (and reverse), per-element colours, blink when expiring, show-while-typing. | CB: `AbstractModule`, `ui.module.*`, `RenderUtil`, `GuiDrawEvent`, `PreviewDrawEvent`, `TickEvent`. MC: `I18n`, `Potion`, `PotionEffect`, `StatCollector`, `ResourceLocation`. GL11 | HUD | `Not started` | `mc-cheatbreaker::hud::potioneffects` |
| `module.impl.normal.hud.ModuleScoreboard` | Skinnable scoreboard. Renders on `GuiDrawBypassDebugEvent` so it shows through F3. Supports background, border, custom text/number colours, number stripping. Holds the static `minimapRule` set from `PacketServerRule`. | CB: `AbstractModule`, `GuiAnchor`, `HudLayoutEditorGui`, `MiniMapRules`, events. MC: `FontRenderer`, `Gui`, `net.minecraft.scoreboard.*`, `EnumChatFormatting`. GL11 | HUD, Net | **`PORTADO`** (`minimapRule` stays NEUTRAL until `PacketServerRule` is ported, so "Remove Scoreboard numbers" decides) — the only sidebar, as CheatBreaker's `GuiIngame` draws none; its preview while no sidebar objective is set | `mc-client::cb::mods::scoreboard, mc-client::scoreboard` |
| `module.impl.normal.hud.chat.ModuleChat` | Full chat replacement: background, input-field background, width/height modes, timestamps, per-line wrapping, CB-user name highlighting, mention "ding" sound with a cooldown list, tab-completion behaviour. | CB: `AbstractModule`, `GuiAnchor`, `HudLayoutEditorGui`, events. MC: `ChatLine`, `GuiChat`, `GuiNewChat`, `ChatComponentText`, `EnumChatFormatting`. GL11 | HUD, Chat | `Not started` | `mc-cheatbreaker::hud::chat` |

### 5.4 HUD — armour status (3)

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `module.impl.normal.hud.armorstatus.ModuleArmorStatus` | Vertical armour durability bar. Settings for list mode, item name, count, equipped item, damage overlay and amount. Static settings are read cross-module by `CooldownRenderer`. | CB: `AbstractModule`, `ui.module.*`, events. MC: `Minecraft`, `GuiChat`, `ScaledResolution`, `RenderItem`, `Item`, `ItemStack`, `ResourceLocation`. GL11 | HUD | `Not started` | `mc-cheatbreaker::hud::armorstatus` |
| `module.impl.normal.hud.armorstatus.ArmorStatusItem` | One rendered armour cell: holds the `ItemStack`, icon w/h and padding, computes `width()`/`height()` for layout. | CB: `AnchorHelper`, `GuiAnchor`, `Position`, `HudUtil`, `CheatBreaker`. MC: `Minecraft`, `RenderHelper`, `ItemStack`. GL11 | HUD | `Not started` | `mc-cheatbreaker::hud::armorstatus` |
| `module.impl.normal.hud.armorstatus.ArmorStatusDamageComparable` | Maps a durability percentage to a colour code and provides `getDamageColor(list, n)` to resolve the colour for a given percentage. Implements raw `Comparable`. | JDK `List` | HUD | `Not started` | `mc-cheatbreaker::hud::armorstatus` |

### 5.5 HUD — cooldowns (2)

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `module.impl.normal.hud.cooldowns.ModuleCooldowns` | Server-driven ability/item cooldown display (theme, XP-style bar, decimal places). Note: still imports `com.google.common.eventbus.Subscribe`, a leftover from an older event system. | CB: `AbstractModule`, `GuiAnchor`, `HudLayoutEditorGui`, `ModulePlaceGui`, events. GL11. Ext: Guava EventBus annotation | HUD, Net | `Not started` | `mc-cheatbreaker::hud::cooldowns` |
| `module.impl.normal.hud.cooldowns.CooldownRenderer` | One cooldown entry: id, item id, duration. Renders a progress arc/bar and reports `isTimeOver()`. Reads `ModuleArmorStatus` static settings for styling. | CB: `CheatBreaker`, `Setting`, `ModuleArmorStatus`, `RenderUtil`. MC: `Minecraft`, `RenderHelper`, `Item`, `ItemStack`. GL11 | HUD | `Not started` | `mc-cheatbreaker::hud::cooldowns` |

### 5.6 HUD — keystrokes (2)

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `module.impl.normal.hud.keystrokes.ModuleKeyStrokes` | WASD + mouse-button + spacebar overlay. Tracks left/right click counts, configurable colours, spacebar line width/height, border. Builds a list of `Key`. | CB: `AbstractModule`, `GuiAnchor`, `HudLayoutEditorGui`, `ClickEvent`, `GuiDrawEvent`. MC: `Gui`, `ResourceLocation`. LWJGL `Keyboard`, `Mouse`, GL11 | HUD | `Not started` | `mc-cheatbreaker::hud::keystrokes` |
| `module.impl.normal.hud.keystrokes.Key` | A single keystroke tile. `render()` draws the tile with separate normal/pressed text, background and border colours, plus optional text shadow. Suppresses rendering while a `GuiContainer` is open. | CB: `CheatBreaker`, `HudLayoutEditorGui`. MC: `Minecraft`, `Gui`, `GuiContainer`. LWJGL `Keyboard`, `Mouse`, GL11 | HUD | `Not started` | `mc-cheatbreaker::hud::keystrokes` |

### 5.7 Simple HUD framework + modules (13)

`AbstractSimpleHudModule` is a template for one-line HUD readouts. Subclasses supply
`getValueString()` and `getLabelString()`; the base handles background, brackets,
icons, colour, scale and the exclusion-range hide logic.

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `module.impl.normal.hud.simple.AbstractSimpleHudModule` | Template base: renders `value`/`label` with a configurable format string (`%VALUE%`, `%LABEL%`), background dimension, icon, colour, and hide-by-exclusion-range. Abstract `getValueString()` / `getLabelString()`. | CB: `AbstractModule`, `SimpleHudModSize`, `SimpleHudModExclusionRange`, `RenderUtil`, `GuiAnchor`, `HudLayoutEditorGui`, events. MC: `Gui`, `ResourceLocation`. GL11 | HUD | `Not started` | `mc-cheatbreaker::hud::simple` |
| `module.impl.normal.hud.simple.data.SimpleHudModSize` | Lombok value: background padding/dimension for a simple HUD module. | Lombok | HUD | `Not started` | `mc-cheatbreaker::hud::simple` |
| `module.impl.normal.hud.simple.data.SimpleHudModExclusionRange` | Lombok value: a numeric range plus comparison mode used to hide a module when the value falls outside it. | Lombok | HUD | `Not started` | `mc-cheatbreaker::hud::simple` |
| `module.impl.normal.hud.simple.impl.ModuleClock` | Time readout. 12/24-hour, optional seconds, optional meridiem. | CB: `AbstractSimpleHudModule`, `CustomizationLevel`, `Setting`. JDK `SimpleDateFormat` | HUD | `Not started` | `mc-cheatbreaker::hud::simple` |
| `module.impl.normal.hud.simple.impl.ModuleFPS` | FPS readout; also exposes a "show minimum FPS" setting. Reads `Minecraft.debugFPS`. | CB: `AbstractSimpleHudModule`, `SimpleHudModExclusionRange`. MC: `Minecraft`, `Config` | HUD | `Not started` | `mc-cheatbreaker::hud::simple` |
| `module.impl.normal.hud.simple.impl.ModuleMemoryUsage` | JVM heap usage as a percentage. | CB: `AbstractSimpleHudModule`, `SimpleHudModExclusionRange`. JDK `Runtime` | HUD | `Not started` | `mc-cheatbreaker::hud::simple` |
| `module.impl.normal.hud.simple.impl.ModulePackDisplay` | Shows the active resource pack name(s); supports Top/Bottom/Rotate ordering. | CB: `AbstractSimpleHudModule`, `SimpleHudModSize`, `TickEvent`, `CheatBreaker`. MC: `SimpleReloadableResourceManager`, `Config`, `ResourceLocation` | HUD, Pack | `Not started` | `mc-cheatbreaker::hud::simple` |
| `module.impl.normal.hud.simple.impl.ModulePing` | Server ping in ms with dynamic colour. Falls back to an `OldServerPinger` when `pingToServer` is stale. | CB: `AbstractSimpleHudModule`, `SimpleHudModExclusionRange`. MC: `ServerData`, `OldServerPinger`. JDK `TimeUnit` | HUD, Net | `Not started` | `mc-cheatbreaker::hud::simple` |
| `module.impl.normal.hud.simple.impl.ModulePotionCounter` | Counts a chosen item type (potions, soup) in the inventory, with singular/plural label handling and hide-when-empty. | CB: `AbstractSimpleHudModule`, `CustomizationLevel`, `Setting`. MC: `EntityClientPlayerMP`, `ItemPotion`, `ItemSoup` | HUD | `Not started` | `mc-cheatbreaker::hud::simple` |
| `module.impl.normal.hud.simple.impl.ModuleSaturation` | Saturation level readout; optionally hidden in creative. | CB: `AbstractSimpleHudModule`, `SimpleHudModSize`, `GuiAnchor`. JDK `DecimalFormat` | HUD | `Not started` | `mc-cheatbreaker::hud::simple` |
| `module.impl.normal.hud.simple.impl.ModuleServerAddress` | Current server IP, or "Singleplayer" (optionally hidden in SP). | CB: `AbstractSimpleHudModule`, `SimpleHudModSize`. MC: `ResourceLocation` | HUD, Net | `Not started` | `mc-cheatbreaker::hud::simple` |
| `module.impl.normal.hud.simple.impl.ModuleToggleSprint` | Sprint status text, sourced from `MinecraftMovementInputHelper.toggleSprintString`. | CB: `AbstractSimpleHudModule`, `SimpleHudModSize`. Ext: `MinecraftMovementInputHelper` | HUD | `Not started` | `mc-cheatbreaker::hud::simple` |
| `module.impl.normal.hud.simple.impl.combat.AbstractSimpleCombatHudModule` | Adds combat-oriented shared settings (hide-when-not-attacking, decay timing) on top of the simple HUD base. | CB: `AbstractSimpleHudModule`, `TickEvent`, `CustomizationLevel`, `Setting` | HUD, Combat | `Not started` | `mc-cheatbreaker::hud::simple::combat` |

### 5.8 Combat simple HUD (4)

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `module.impl.normal.hud.simple.impl.combat.ModuleCPS` | Clicks-per-second. Tracks left/right/both in `ArrayDeque`s; label switches between "CPS"/"RCPS". | CB: `AbstractSimpleCombatHudModule`, `RenderUtil`, `ClickEvent`, `TickEvent`. Ext: `StringUtils` | HUD, Combat | `Not started` | `mc-cheatbreaker::hud::simple::combat` |
| `module.impl.normal.hud.simple.impl.combat.ModuleComboCounter` | Consecutive-hit counter with an attack timeout. | CB: `AbstractSimpleCombatHudModule`, `AbstractModule` | HUD, Combat | `Not started` | `mc-cheatbreaker::hud::simple::combat` |
| `module.impl.normal.hud.simple.impl.combat.ModuleReachDisplay` | Distance of the last successful hit, with configurable decimals and trailing-zero handling. | CB: `AbstractSimpleCombatHudModule`, `SimpleHudModExclusionRange`. JDK `DecimalFormat` | HUD, Combat | `Not started` | `mc-cheatbreaker::hud::simple::combat` |
| `module.impl.normal.hud.simple.impl.combat.ModuleSprintResetCounter` | Counts W-taps / S-taps (sprint-reset technique); supports Forward / Backward / Higher modes. | CB: `AbstractSimpleCombatHudModule`, `HudLayoutEditorGui`, `TickEvent`. MC: `GuiContainer`. LWJGL `Keyboard`, `Mouse` | HUD, Combat | `Not started` | `mc-cheatbreaker::hud::simple::combat` |

### 5.9 Misc modules (2)

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `module.impl.normal.misc.ModuleAutoText` | 15 configurable hotkey→command slots (`command1`…`command15`) with a per-key send rate limiter. | CB: `AbstractModule`, `Setting`. Lombok | Module, Chat | `Not started` | `mc-cheatbreaker::module::impl::autotext` |
| `module.impl.normal.misc.ModuleNickHider` | Client-side identity hiding: replaces your (and optionally others') name and skin. | CB: `AbstractModule`, `CustomizationLevel`, `Setting`. MC: `Minecraft` | Module, Cosmetic | `Not started` | `mc-cheatbreaker::module::impl::nickhider` |

### 5.10 Perspective (3)

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `module.impl.normal.perspective.ModulePerspective` | The settings module for the whole perspective system: third-person front/back camera, drag-to-look, pitch lock, invert pitch/yaw, view bobbing (screen/hand/sprinting, intensity), damage-shake. | CB: `AbstractModule`, `CustomizationLevel`, `Setting`. MC: `EntityPlayer`, `MathHelper`. GL11 | Module, Camera | `Not started` | `mc-cheatbreaker::module::impl::perspective` |
| `module.impl.normal.perspective.ModuleDragToLook` | Not an `AbstractModule`. Runtime that captures free-look while `keyBindDragToLook` is held and restores the previous yaw/pitch on release. Supports toggle and hold modes. | CB: `CheatBreaker`, `TickEvent`. MC: `Minecraft` | Module, Camera | `Not started` | `mc-cheatbreaker::module::impl::perspective` |
| `module.impl.normal.perspective.ModuleSnapLook` | Not an `AbstractModule`. Free-look snapped to the back (mode 1) or front (mode 2) camera while `keyBindBackLook` / `keyBindFrontLook` is held. | CB: `CheatBreaker`, `TickEvent`. MC: `Minecraft` | Module, Camera | `Not started` | `mc-cheatbreaker::module::impl::perspective` |

### 5.11 Shader modules (3)

All three follow the same pattern: on each tick, load a `ShaderGroup` from a
`ResourceLocation` and register it with the entity renderer's shader list.

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `module.impl.normal.shader.ModuleColorSaturation` | Applies a hue/saturation/brightness/contrast post shader. | CB: `AbstractModule`, `TickEvent`. MC: `Minecraft`, `Shader`, `ShaderGroup`. Guava `Throwables` | Render, Shader | `Not started` | `mc-cheatbreaker::module::impl::shader` |
| `module.impl.normal.shader.ModuleContainerBlur` | Blurs the background behind container (inventory/chest) GUIs. | CB: `AbstractModule`, `TickEvent`. MC: `Minecraft`, `Shader`, `ShaderGroup`. Guava `Throwables` | Render, Shader | `Not started` | `mc-cheatbreaker::module::impl::shader` |
| `module.impl.normal.shader.ModuleMotionBlur` | Motion blur while moving; amount and colour configurable, plus a legacy `oldBlur` mode. Uses `ShaderUniform` to push values. | CB: `AbstractModule`, `CustomizationLevel`, `Setting`, `TickEvent`. MC: `Minecraft`, `OpenGlHelper`, `Shader`, `ShaderGroup`, `ShaderUniform`, `ResourceLocation` | Render, Shader | `Not started` | `mc-cheatbreaker::module::impl::shader` |

### 5.12 Vanilla-tweak modules (7)

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `module.impl.normal.vanilla.ModuleBlockOverlay` | Custom block-selection box: outline, fill, colour, line width, gap, depthless mode, hide-plants. Tessellator-based. | CB: `AbstractModule`, `Setting`. MC: `Block`, `Material`, `WorldClient`, `OpenGlHelper`, `Tessellator`, `EntityPlayer`, `Config`, `GlStateManager`, `AxisAlignedBB`, `MovingObjectPosition`, `ResourceLocation`. Ext: `shadersmod.client.Shaders`. GL11 | Render | `Not started` | `mc-cheatbreaker::module::impl::vanilla` |
| `module.impl.normal.vanilla.ModuleCrosshair` | Custom crosshair: use pack crosshair, outline, dot, thickness, size, preview background. | CB: `AbstractModule`, `RenderUtil`, `Setting`, `CheatBreaker`. MC: `Gui`, `OpenGlHelper`. GL11 | Render, HUD | `Not started` | `mc-cheatbreaker::module::impl::vanilla` |
| `module.impl.normal.vanilla.ModuleEnchantmentGlint` | Recolours the enchantment glint separately for inventory / dropped / held / armour items, with an option to show potion colour instead. | CB: `AbstractModule`, `Setting`. MC: `ResourceLocation` | Render | `Not started` | `mc-cheatbreaker::module::impl::vanilla` |
| `module.impl.normal.vanilla.ModuleEnvironmentChanger` | Overrides world time (with a time-type selector and see-through-blocks option) and weather. | CB: `AbstractModule`, `CustomizationLevel`, `Setting`, `TickEvent`. MC: `ResourceLocation` | Render, World | `Not started` | `mc-cheatbreaker::module::impl::vanilla` |
| `module.impl.normal.vanilla.ModuleHitColor` | Customises the damage tint on entities: toggle, affect-armor, brightness, colour, fade. | CB: `AbstractModule`, `Setting`. MC: `ResourceLocation` | Render | `Not started` | `mc-cheatbreaker::module::impl::vanilla` |
| `module.impl.normal.vanilla.ModuleNametag` | Nametag rendering policy: background, text shadow, CB logo, own nametag, show in F1, custom text colour, hide-keybind. | CB: `AbstractModule`, `CustomizationLevel`, `Setting` | Render | `Not started` | `mc-cheatbreaker::module::impl::vanilla` |
| `module.impl.normal.vanilla.ModuleParticles` | Particle filters and multipliers: sprinting, block-breaking, sharpness, critical, damaged-entity. | CB: `AbstractModule`, `Setting` | Render | **`PENDENTE`** (parcial) — the settings' effects (`attack_bursts`, `animation_bursts`, the hidden kinds, the spell opacity) are ported and read where vanilla spawns the particles; off by default; the sprinting gate and the module's menu wait for the mod menu | `mc-client::cb::particles` |

### 5.13 Staff modules — EXCLUDED (11)

All marked **`Excluded`**. They exist to defeat server-side anti-cheat.

| Class | Responsibility (as read) | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `module.impl.staff.StaffMod` | Abstract base for staff modules; adds a `Keybind` setting and `disableStaffModule()`. | CB: `AbstractModule`, `Setting` | Anti-cheat | **`Excluded`** | — |
| `module.impl.staff.impl.StaffModuleAutoClicker` | Randomised min/max CPS auto-clicker driven by `ClickEvent`/`ClickStateEvent`. | CB: `CheatBreaker`, click events, `TickEvent`, `Setting`, `StaffMod`. Netty `ThreadLocalRandom`. MC: `Minecraft`, `KeyBinding`, `MovingObjectPosition`. LWJGL `Mouse` | Anti-cheat | **`Excluded`** | — |
| `module.impl.staff.impl.StaffModuleBunnyhop` | Auto-jump / trimp with hard and soft speed caps and a degeneration rate. | CB: `CheatBreaker`, `StaffMod`, `Setting` | Anti-cheat | **`Excluded`** | — |
| `module.impl.staff.impl.StaffModuleFastPlace` | Removes the item-place delay via `TickEvent`. | CB: `TickEvent`, `Setting`, `StaffMod`. MC: `Minecraft` | Anti-cheat | **`Excluded`** | — |
| `module.impl.staff.impl.StaffModuleFPSSpoofer` | Reports a randomised FPS value to the server on `GuiDrawEvent`. | CB: `GuiDrawEvent`, `Setting`, `StaffMod`. MC: `Minecraft` | Anti-cheat | **`Excluded`** | — |
| `module.impl.staff.impl.StaffModuleNametags` | Renders ESP nametags through the projection matrix for all entities; holds a static UUID→tag map fed by `PacketUpdateNametags`. | CB: `GuiDrawEvent`, `StaffMod`. MC: `Minecraft`, `AbstractClientPlayer`, `Entity`, scoreboard classes, `EnumChatFormatting`, `Vec3`. LWJGL `BufferUtils`, `GL11`, `GLU` | Anti-cheat | **`Excluded`** | — |
| `module.impl.staff.impl.StaffModuleNoclip` | Strips collision boxes by canceling `CollisionEvent`. | CB: `CollisionEvent`, `StaffMod` | Anti-cheat | **`Excluded`** | — |
| `module.impl.staff.impl.StaffModuleProjectileModifiers` | Alters thrown-potion offset, speed and gravity. | CB: `Setting`, `StaffMod` | Anti-cheat | **`Excluded`** | — |
| `module.impl.staff.impl.StaffModuleReach` | Extends attack reach via a `SecureRandom`-jittered raycast on `ClickStateEvent`. Exposes static `getReach()` consumed by `StaffModuleTriggerBot`. | CB: `ClickStateEvent`, `Setting`, `StaffMod`. MC: `Minecraft`, `EntityPlayerSP`, `Entity`, `EntityLivingBase`, `EntityItemFrame`, `AxisAlignedBB`, `MovingObjectPosition`, `Vec3`, `World` | Anti-cheat | **`Excluded`** | — |
| `module.impl.staff.impl.StaffModuleTriggerBot` | Automatically attacks the entity under the crosshair, using `StaffModuleReach.getReach()` and a randomised delay. | CB: `TickEvent`, `StaffMod`. MC: `Minecraft`, `EntityPlayerSP`, `Entity`, `EntityLivingBase`, `EntityItemFrame`, `EntityPlayer`, `AxisAlignedBB`, `MovingObjectPosition`, `Vec3`, `World` | Anti-cheat | **`Excluded`** | — |
| `module.impl.staff.impl.StaffModuleXray` | Holds an opacity setting and a `getBlocks()` whitelist; the block list is rendered by `XRayOptionsElement` and persisted by `ConfigManager`. | CB: `StaffMod`, `Setting`. MC: `Minecraft` | Anti-cheat | **`Excluded`** | — |

### 5.14 Resource pack manager (11)

A self-contained sub-GUI replacing the vanilla resource-pack screen.

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `module.impl.packmanager.ResourcePackManager` | Entry point; registers an `InitializationEvent` handler and scans the pack repository. | CB: `CheatBreaker`, `InitializationEvent`, `PackUtils`, `ThreadUtils`. MC: `Minecraft`, `ResourcePackRepository` | Pack, UI | **`EQUIVALENTE`** — selected packs resolved at start-up from top level and pack folders, keeping the saved order (the reference goes through a `HashMap`) | `mc-client::resource_packs::resolve` |
| `module.impl.packmanager.utils.PackUtils` | Reflection-based pack-entry construction, pack validity checks (zip with `pack.mcmeta`), and active-entry listing. | CB: `CheatBreaker`. MC: `Minecraft`, `ResourcePackRepository`. JDK `ZipFile`, reflection | Pack | **`PORTADO`** | `mc-client::resource_packs` |
| `module.impl.packmanager.utils.GuiUtils` | `trimString(text, width)` — elides text to a pixel width. | MC: `Minecraft` | Pack, UI | **`PORTADO`** | `mc-client::gui::resource_packs` |
| `module.impl.packmanager.utils.ThreadUtils` | Shared `ExecutorService` for background pack work. | JDK `Executors` | Pack | **`NÃO NECESSÁRIO`** — scans run synchronously; a pack folder listing is fast enough not to need a thread pool | — |
| `module.impl.packmanager.gui.components.ResourcePacksFolder` | Model for a folder in the pack browser: directory plus selected entries. | CB: `PackUtils`. MC: `ResourcePackRepository`. JDK `File` | Pack | **`PORTADO`** | `mc-client::resource_packs::Folder` |
| `module.impl.packmanager.gui.components.ResourcePacksWatcher` | `WatchService`-based file-system watcher that reports `hasEvent()` when the packs directory changes. | CB: `CheatBreaker`, `PackUtils`. JDK `nio.file.*` | Pack | **`EQUIVALENTE`** — polls a listing fingerprint once a second instead of a `WatchService` | `mc-client::resource_packs::fingerprint` |
| `module.impl.packmanager.gui.components.list.GuiScrollingList` | Abstract scrollable list widget with slot height, selected index and abstract `drawBackground` / `drawSlot` / `onClick`. | CB: `CheatBreaker`, `RenderUtil`, `GlStateManager`. MC: `Minecraft`, `Gui`, `ScaledResolution`. LWJGL `Mouse`, GL11 | UI | **`PORTADO`** (smooth scrolling off, its default) | `mc-client::gui::resource_packs` |
| `module.impl.packmanager.gui.components.list.GuiResourcePacksList` | Abstract base for the two pack lists, holding a `ResourcePackRepository`. | CB: `CheatBreaker`, `GuiResourcePacks`, `GuiUtils`. MC: `Minecraft`, `Gui`, `ResourcePackRepository` | UI, Pack | **`PORTADO`** | `mc-client::gui::resource_packs` |
| `module.impl.packmanager.gui.components.list.GuiResourcePacksAvailable` | The left-hand "available packs" list. | CB: `CheatBreaker`, `ResourcePacksFolder`, `GuiResourcePacks`, `GuiUtils`, `GlStateManager`. MC: `Gui`, `I18n`, `ResourcePackRepository`, `ResourceLocation` | UI, Pack | **`PORTADO`** | `mc-client::gui::resource_packs` |
| `module.impl.packmanager.gui.components.list.GuiResourcePacksSelected` | The right-hand "selected packs" list. | CB: `ResourcePacksFolder`, `GuiResourcePacks`, `PackUtils`, `GlStateManager`. MC: `Gui`, `I18n`, `ResourcePackRepository`, `ResourceLocation` | UI, Pack | **`PORTADO`** | `mc-client::gui::resource_packs` |
| `module.impl.packmanager.gui.screen.GuiResourcePacks` | The pack-manager `GuiScreen`: two lists, folder browser, watcher, search bar, sorting, smooth scrolling, background colour. | CB: `CheatBreaker`, `Setting`, all pack components, `GuiUtils`, `ThreadUtils`. MC: `net.minecraft.client.gui.*`, `I18n`, `ResourcePackRepository`, `EnumChatFormatting`, `StringUtils` | UI, Pack | **`PENDENTE`** (parcial) — full screen with the global settings' defaults; wide layout, Z–A sort and the Pack Tweaks effects wait for the CB config | `mc-client::gui::resource_packs` |

---

## 6. Config (3 classes)

Persistence is line-oriented `key=value` text, not JSON. `ConfigManager.readProfile`
parses module state (`state`, `wasRenderHud`, `renderHud`, `anchor`, `xTranslation`,
`yTranslation`) then setting values, with `keycode:` / `mouse:` suffixes for bindings.

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `config.ConfigManager` | Reads and writes four files: global config, per-profile module/setting config, mutes, and the default preset. `readProfile`/`writeProfile` round-trip every module state and setting; `readGlobalConfig`/`writeGlobalConfig` handle pinned/unsafe server lists and global settings. | CB: `CheatBreaker`, `AbstractModule`, `Setting`, `SettingType`, `StaffMod`, `Station`, `ColorPickerColorElement`, `GuiAnchor`. MC: `Minecraft`, `KeyBinding`, `Config`. Ext: `org.apache.commons.lang3.StringUtils` | Config | `Not started` | `mc-cheatbreaker::config::manager` |
| `config.GlobalSettings` | The client-wide setting registry (~90 `Setting` fields plus `pinnedServers`/`unsafeServers`). Groups: debug, audio/radio, FPS boost, FPS limiting, team view, general UI, pack menu, mod/hotbar scale, screenshot, keybind fix, capes, Discord RPC, colours. Also declares 5 `KeyBinding`s (open menu, drag-to-look, back look, front look, emote) and exposes `public static Setting darkMode` used to pick theme colours everywhere. | CB: `CheatBreaker`, `CustomizationLevel`, `Setting`, `DashUtil`, `ModuleListElement`, `ColorPickerColorElement`, `MainMenuBase`, `HudLayoutEditorGui`, `CBDebugOutput`, `UnsafeServerAction`. MC: `Minecraft`, `GameSettings`, `KeyBinding`, `Config`. LWJGL `Keyboard` | Config, UI, Net | **`PENDENTE`** (parcial) — every setting in Java's order (`cb::global`, read and written in global.cfg); the ones that change the game so far: FPS Boost + Fullbright (gamma 100, no light updates), Slow chunk loading, the FPS limits, Container Background, Hide Moving / Grounded / Stuck Arrows, Entity Shadows, Show OptiFine Capes; plus the 5 key bindings (in `options.txt`) and the unsafe-server table. Hotbar Scale, GUI Blur, Hide Foliage / Placed Skulls, Show Achievements, the bottom sky layer, audio and Discord have no effect yet | `mc-client::cb::global, mc-client::keys, mc-client::servers` |
| `config.Profile` | A named configuration profile with an `index` and a `notEditable` flag (the "default" profile). | — | Config, UI | `Not started` | `mc-cheatbreaker::config::profile` |

---

## 7. Cosmetics (19 classes)

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `cosmetic.Cosmetic` | Cosmetic value object with `CosmeticType` enum (`WINGS`, `CAPE`, `EMOTE`), player id, name, scale, equipped flag, and both a normal and a `client/preview/…` `ResourceLocation`. Three constructors: animated cape (with `lastUpdate`), standard cape/wings, and emote. | MC: `ResourceLocation`. Lombok | Cosmetic | `Not started` | `mc-cheatbreaker::cosmetic::model` |
| `cosmetic.CosmeticManager` | Holds separate `capes` and `wings` lists; resolves the active cape/wings for a UUID via `ProfileHandler`; clears cached cosmetics. | CB: `CheatBreaker`, `ProfileHandler`. MC: `Minecraft`. Lombok | Cosmetic, Net | `Not started` | `mc-cheatbreaker::cosmetic::manager` |
| `cosmetic.Emote` | Abstract base for a player emote. Subclasses implement `playEmote(AbstractClientPlayer, ModelBiped, partialTicks)` and `tickEmote(...)`; the base tracks an `AbstractFade` duration and reports `isEmoteOver()`. | CB: `CheatBreaker`, `AbstractFade`. MC: `AbstractClientPlayer`, `Minecraft`, `ModelBiped`, `ResourceLocation`. Lombok | Cosmetic, Render | `Not started` | `mc-cheatbreaker::cosmetic::emote` |
| `cosmetic.EmoteManager` | Owns the emote id → class registry (`ImmutableBiMap`: 0 Wave, 1 HandsUp, 2 Floss, 3 Dab, 4 TPose, 5 Shrug, 6 Facepalm, 7 NarutoRun, 8 SuperFacepalm), the per-UUID active emote map, and the owned-emote list granted by the server via `WSPacketCosmetics`. Registers `TickEvent`, `PlayerAnimationEvent`, `ClickStateEvent` (cancel on left click) and `KeyboardEvent` (open the radial `EmoteGUI`). | CB: `CheatBreaker`, `AnimationStage`, all emote impls, `ClickStateEvent`, `KeyboardEvent`, `PlayerAnimationEvent`, `TickEvent`, `WSPacketEmote`, `EmoteGUI`. MC: `Minecraft`, `AbstractClientPlayer`, `EntityPlayer`. Guava `BiMap`. Lombok | Cosmetic, Event, Net | `Not started` | `mc-cheatbreaker::cosmetic::emote` |
| `cosmetic.data.AnimationStage` | Enum: `START`, `END`. Passed with `PlayerAnimationEvent` so emotes can hook the beginning and end of the player's animation. | — | Cosmetic | `Not started` | `mc-cheatbreaker::cosmetic::data` |
| `cosmetic.profile.ClientProfile` | Per-player CB profile; currently only carries `username`, `color` and `color2` (used for player icons in the tab list). | Lombok | Cosmetic, Net | `Not started` | `mc-cheatbreaker::cosmetic::profile` |
| `cosmetic.profile.ProfileHandler` | UUID→`ClientProfile` cache for players known to be on CB. `recompileUUID` inserts dashes into a bare UUID string; `validate(target, username)` checks a name or UUID. Feeds `ModulePlayerList` and `ModuleNickHider`. | CB: `CheatBreaker`, `ModuleNickHider`. MC: `Minecraft`. Lombok | Cosmetic, Net, HUD | `Not started` | `mc-cheatbreaker::cosmetic::profile` |
| `cosmetic.type.model.CosmeticModelWings` | `ModelBase` subclass rendering animated dragon wings; binds the cosmetic texture and applies GL transforms. | MC: `ModelBase`, `ModelRenderer`, `Entity`, `EntityPlayer`, `Minecraft`, `ResourceLocation`. GL11 | Cosmetic, Render | `Not started` | `mc-render::cosmetic::wings` |
| `cosmetic.type.model.CosmeticModelAnimatedCape` | `ModelBiped` subclass for animated (physics-simulated) capes. | MC: `ModelBiped` | Cosmetic, Render | `Not started` | `mc-render::cosmetic::cape` |

### 7.1 Emote implementations (10)

Each is a hand-authored `ModelBiped` limb animation driven by one or more
`ui.fading` curves. All extend `Emote` and depend on `AbstractClientPlayer` +
`ModelBiped`; the `Fade` column lists which curve each uses.

| Class | Animation | Fade deps | Status | Rust module |
|---|---|---|---|---|
| `cosmetic.type.emote.DabEmote` | Dab | `MinMaxFade` | `Not started` | `mc-cheatbreaker::cosmetic::emote` |
| `cosmetic.type.emote.FacepalmEmote` | Facepalm | `CosineFade`, `ExponentialFade`, `FloatFade` | `Not started` | `mc-cheatbreaker::cosmetic::emote` |
| `cosmetic.type.emote.FlossEmote` | Floss | `CosineFade`, `ExponentialFade`, `FloatFade` | `Not started` | `mc-cheatbreaker::cosmetic::emote` |
| `cosmetic.type.emote.HandsUpEmote` | Hands up | `FloatFade`, `MinMaxFade` | `Not started` | `mc-cheatbreaker::cosmetic::emote` |
| `cosmetic.type.emote.InfiniteDabEmote` | Looping dab. **Not present in `EmoteManager`'s registry and has no other reference in the codebase** — currently unreachable. | `MinMaxFade` | `Not started` | `mc-cheatbreaker::cosmetic::emote` |
| `cosmetic.type.emote.NarutoRunEmote` | Naruto run | `ExponentialFade`, `MinMaxFade` | `Not started` | `mc-cheatbreaker::cosmetic::emote` |
| `cosmetic.type.emote.ShrugEmote` | Shrug | `CosineFade` | `Not started` | `mc-cheatbreaker::cosmetic::emote` |
| `cosmetic.type.emote.SuperFacepalmEmote` | Exaggerated facepalm | `CosineFade`, `ExponentialFade`, `FloatFade` | `Not started` | `mc-cheatbreaker::cosmetic::emote` |
| `cosmetic.type.emote.TPoseEmote` | T-pose | `ExponentialFade`, `MinMaxFade` | `Not started` | `mc-cheatbreaker::cosmetic::emote` |
| `cosmetic.type.emote.WaveEmote` | Wave | `CosineFade`, `FloatFade` | `Not started` | `mc-cheatbreaker::cosmetic::emote` |

---

## 8. Audio (11 classes)

Two independent subsystems: microphone enumeration / UI sounds, and the DashRadio
internet-radio streaming stack.

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `audio.AudioManager` | Enumerates system `TargetDataLine` mixers at startup and holds a `List<Microphone>`. `playSound(name)` / `playSoundVol(name, volume)` fire CB UI sounds. | CB: `CheatBreaker`, `Message` (native mic callback). MC: `Minecraft`. `javax.sound.sampled.*`. Lombok | Audio | `Not started` | `mc-audio::manager` |
| `audio.Microphone` | Value object: description + name for one capture device. | — | Audio | `Not started` | `mc-audio::device` |
| `audio.music.DashManager` | Owns the DashRadio station list, the queue thread and the playback thread; `setStation` / `endStream` / `getCurrentStation`. | CB: `Station`, `DashThread`, `DashQueueThread`, `DashUtil` | Audio, Net | `Not started` | `mc-audio::dash::manager` |
| `audio.music.data.Station` | One radio station: name, logo URL, genre, current-song URL, stream URL, plus `currentResource`/`previousResource` logo textures and a `play` flag. `getData()` polls the now-playing endpoint; `endStream()` stops playback. | CB: `DashUtil`. MC: `ResourceLocation`. JDK XML DOM, `SimpleDateFormat`, `java.time` | Audio, Net | `Not started` | `mc-audio::dash::station` |
| `audio.music.util.DashUtil` | Fetches the station list from `https://dash-api.com/api/v3/allData.php` (Gson), exposes the active JLayer `Player`/`DashAudioDevice`, and provides start/stop helpers. | CB: `DashAudioDevice`, `DashHook`, `Station`. Gson. Ext: `javazoom.jl` | Audio, Net | `Not started` | `mc-audio::dash::util` |
| `audio.music.audio.DashAudioDevice` | JLayer `AudioDeviceBase` implementation over a `SourceDataLine`, with a `FloatControl` gain path and a `millisecondsToBytes` conversion. | CB: `CheatBreaker`. `javax.sound.sampled.*`. Ext: `javazoom.jl` | Audio | `Not started` | `mc-audio::dash::device` |
| `audio.music.audio.DashHook` | JLayer `JavaLayerHook` that resolves resource streams; pulls bytes through the native `AgentResources` bridge. | CB: `AgentResources`. Ext: `javazoom.jl` | Audio, Native | `Not started` | `mc-audio::dash::hook` |
| `audio.music.threads.DashThread` | Background thread that starts/stops the stream and tracks elapsed playback time via `java.time.Duration`. | CB: `CheatBreaker`, `Station` | Audio | `Not started` | `mc-audio::dash::threads` |
| `audio.music.threads.DashQueueThread` | Background consumer of a `Queue<Station>`; `offerStation` enqueues the next station to play. | CB: `Station` | Audio | `Not started` | `mc-audio::dash::threads` |
| `audio.music.elements.RadioElement` | Draggable in-game radio player widget (station list, volume slider, search field, now-playing art). | CB: `CheatBreaker`, `Station`, `DashUtil`, `DraggableElement`, `FlatButtonElement`, `HorizontalSliderElement`, `InputFieldElement`, `ScrollableElement`, `MinMaxFade`, `OverlayGui`, `RenderUtil`. MC: `Minecraft`, `Gui`, `ThreadDownloadImageData`, `ResourceLocation`. GL11 | Audio, UI | `Not started` | `mc-ui::element::radio` |
| `audio.music.elements.RadioStationElement` | One station row inside the radio widget (logo + name). | CB: `CheatBreaker`, `Station`, `DashUtil`, `AbstractElement`, `RenderUtil`. MC: `Gui`, `ResourceLocation`. GL11 | Audio, UI | `Not started` | `mc-ui::element::radio` |

---

## 9. Networking (70 classes)

Two independent transports.

### 9.1 Shared codec (1)

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `network.ByteBufWrapper` | Type-aware wrapper over a Netty `ByteBuf`: varint, optional (nullable) values via `Supplier`/`Consumer`, UTF-8 string, UUID. The common codec for all CB plugin-channel packets. | Netty `ByteBuf`. Guava `Charsets` | Net | `Not started` | `mc-protocol::cb::buf` |

### 9.2 Native agent bridge (4)

`Message` declares JNI `native` methods with single-letter names (`a`, `b`, `c`, `e`,
`f`, `h`, `i`, `k`, `l`, `m`, `s`). The natives are supplied by a JVM agent, not by
this source tree.

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `network.messages.Message` | JNI bridge to the native agent. `d()` reflectively fingerprints `Minecraft`, `NetHandlerPlayClient`, `Entity`, `Main` and `AgentResources` members and hands the descriptors to native `a(...)`. Non-native helpers: `j(byte[])` sends voice data, `r(byte[])` writes a binary plugin payload, `g(...)` registers microphones, `n()` saves and exits, `o(...)` posts a chat line. | CB: `CheatBreaker`, `Microphone`, agent annotations, `AgentResources`, `PacketClientVoice`. MC: `Minecraft`, `Main`, `NetHandlerPlayClient`, `Entity`, `Packet`, `C17PacketCustomPayload`, `S3FPacketCustomPayload`, `ChatComponentText`. JDK reflection | Net, Native | `Not started` | `mc-cheatbreaker::net::native` |
| `network.agent.AgentResources` | Native byte-array resource lookup (`getBytesNative`, `existsBytesNative`) with a safe wrapper that swallows `UnsatisfiedLinkError`. | CB: agent annotations | Net, Native | `Not started` | `mc-cheatbreaker::net::native` |
| `network.agent.AgentBooleanReference` | Runtime marker annotation for a native boolean accessor. | JDK annotations | Net, Native | `Not started` | `mc-cheatbreaker::net::native` |
| `network.agent.AgentByteArrayReference` | Runtime marker annotation for a native byte-array accessor. | JDK annotations | Net, Native | `Not started` | `mc-cheatbreaker::net::native` |

### 9.3 Netty pipeline handlers (2)

Both implement an Adler-32-style rolling checksum over the traffic and over the
session `SecretKey`, mixed with a hard-coded 22-byte constant.

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `network.netty.CBChannelInboundHandlerAdap` | Inbound `ChannelInboundHandlerAdapter` that accumulates a mod-65521 checksum over the secret key, all readable bytes and a fixed constant; exposes `lIIIIlIIllIIlIIlIIIlIIllI()` as the protocol version. | Netty `ByteBuf`, `ChannelHandlerContext`, `ChannelInboundHandlerAdapter`. `javax.crypto.SecretKey` | Net, Protocol | `Not started` | `mc-protocol::cb::pipeline` |
| `network.netty.CBPingInboundHandler` | Handles the server's `CB|PING` custom payload: verifies the version matches the adapter's checksum, and replies with a `CB|PONG` payload that (every 8th ping) also carries the server IP, player id and the entity-renderer class name. | MC: `C17PacketCustomPayload`, `S3FPacketCustomPayload`, `Minecraft`. Netty. JDK IO | Net, Protocol | `Not started` | `mc-protocol::cb::pipeline` |

### 9.4 Plugin channel — framework (4 + 1 outbound)

`CBPacket` keeps a `BiMap<Class, Integer>` registry; `addPacket` throws on duplicate
class or duplicate id. `getPacketData` writes `[varint id][payload]`; `handle` reads
back and dispatches to `process(ICBNetHandler)`.

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `network.plugin.CBPacket` | Abstract base + static registry for all 25 CB plugin-channel packets. Subclasses implement `write(ByteBufWrapper)`, `read(ByteBufWrapper)`, `process(ICBNetHandler)`. Provides `writeBlob`/`readBlob` for length-prefixed byte arrays and an untyped `attachment`. IDs 0–24 are registered in the static block. | CB: `ByteBufWrapper`, all packet impls. Guava `BiMap`. Netty `Unpooled` | Net, Protocol | `Not started` | `mc-protocol::cb::packet` |
| `network.plugin.ICBNetHandler` | Base handler interface; declares `handleAddWaypoint` and `handleRemoveWaypoint` (the two shared packets). | CB: `PacketAddWaypoint`, `PacketRemoveWaypoint` | Net | `Not started` | `mc-protocol::cb::handler` |
| `network.plugin.client.ICBNetHandlerClient` | Client-side handler interface: 20 `handle*` methods for every server→client packet. | CB: `ICBNetHandler`, all server packets | Net | `Not started` | `mc-protocol::cb::handler` |
| `network.plugin.server.ICBNetHandlerServer` | Server-side handler interface for the three client→server packets (voice, channel switch, mute). | CB: `ICBNetHandler`, client packets | Net | `Not started` | `mc-protocol::cb::handler` |
| `network.plugin.CBOutboundChannel` | Outbound `ChannelOutboundHandlerAdapter` mirroring the inbound checksum, seeding from the `SecretKey` and a different fixed constant. | Netty `ByteBuf`, `ChannelHandlerContext`, `ChannelOutboundHandlerAdapter`, `ChannelPromise`. `javax.crypto.SecretKey`. Lombok `@SneakyThrows` | Net, Protocol | `Not started` | `mc-protocol::cb::pipeline` |
| `network.plugin.obj.ServerRule` | Enum of server-declared rules: `VOICE_ENABLED`, `MINIMAP_STATUS`, `SERVER_HANDLES_WAYPOINTS`, `COMPETITIVE_GAMEMODE`, `LEGACY_ENCHANTING`, `LEGACY_COMBAT`. Each has a wire name and value class; `getRule(name)` resolves by wire name. | — | Net, Module | `Not started` | `mc-protocol::cb::rules` |

### 9.5 Plugin channel — client→server (3)

| Class | ID | Responsibility | Dependencies | Status | Rust module |
|---|---|---|---|---|---|
| `network.plugin.client.PacketClientVoice` | 0 | Uploads a chunk of encoded microphone audio (`byte[]`). | CB: `ByteBufWrapper`, `CBPacket`, `ICBNetHandler`, `ICBNetHandlerServer` | `Not started` | `mc-protocol::cb::packet` |
| `network.plugin.client.PacketVoiceMute` | 1 | Mutes/unmutes a UUID. | same + `UUID` | `Not started` | `mc-protocol::cb::packet` |
| `network.plugin.client.PacketVoiceChannelSwitch` | 2 | Requests joining a voice channel by UUID. | same + `UUID` | `Not started` | `mc-protocol::cb::packet` |

### 9.6 Plugin channel — server→client (21)

All extend `CBPacket` and depend on `ByteBufWrapper`, `CBPacket`, `ICBNetHandler`,
`ICBNetHandlerClient`.

| Class | ID | Payload | Status | Rust module |
|---|---|---|---|---|
| `network.plugin.server.PacketCooldown` | 3 | `message`, `durationMs`, `iconId` | `Not started` | `mc-protocol::cb::packet` |
| `network.plugin.server.PacketAddHologram` | 4 | `uuid`, x/y/z, `List<String>` lines | `Not started` | `mc-protocol::cb::packet` |
| `network.plugin.server.PacketUpdateHologram` | 5 | `uuid`, `List<String>` lines | `Not started` | `mc-protocol::cb::packet` |
| `network.plugin.server.PacketRemoveHologram` | 6 | `uuid` | `Not started` | `mc-protocol::cb::packet` |
| `network.plugin.server.PacketOverrideNametags` | 7 | `uuid`, `List<String>` tags | `Not started` | `mc-protocol::cb::packet` |
| `network.plugin.server.PacketUpdateNametags` | 8 | `Map<UUID, List<String>>` players | `Not started` | `mc-protocol::cb::packet` |
| `network.plugin.server.PacketNotification` | 9 | `message`, `durationMs`, `level` | `Not started` | `mc-protocol::cb::packet` |
| `network.plugin.server.PacketServerRule` | 10 | `ServerRule` + int/float/boolean/string value | `Not started` | `mc-protocol::cb::packet` |
| `network.plugin.server.PacketServerUpdate` | 11 | `server` name | `Not started` | `mc-protocol::cb::packet` |
| `network.plugin.server.PacketStaffModState` | 12 | `id`, `state` — enables/disables staff modules. **Note: consumed only by the excluded staff package.** | `Not started` | `mc-protocol::cb::packet` |
| `network.plugin.server.PacketTeammates` | 13 | `leader` UUID, `lastMs`, `Map<UUID, Map<String, Double>>` players | `Not started` | `mc-protocol::cb::packet` |
| `network.plugin.server.PacketTitle` | 14 | `type`, `message`, display/fade-in/fade-out ms, `scale` | `Not started` | `mc-protocol::cb::packet` |
| `network.plugin.server.PacketUpdateWorld` | 15 | `world` name | `Not started` | `mc-protocol::cb::packet` |
| `network.plugin.server.PacketVoice` | 16 | `uuid`, `byte[]` audio | `Not started` | `mc-protocol::cb::packet` |
| `network.plugin.server.PacketVoiceChannel` | 17 | `uuid`, `name`, `Map<UUID,String>` players, `Map<UUID,String>` listening | `Not started` | `mc-protocol::cb::packet` |
| `network.plugin.server.PacketDeleteVoiceChannel` | 18 | `channelId` | `Not started` | `mc-protocol::cb::packet` |
| `network.plugin.server.PacketVoiceChannelUpdate` | 19 | `status`, `channelUuid`, `uuid`, `name` | `Not started` | `mc-protocol::cb::packet` |
| `network.plugin.server.PacketWorldBorder` | 20 | `id`, `world`, `cancelsExit`, `canShrinkExpand`, `color`, min/max X/Z | `Not started` | `mc-protocol::cb::packet` |
| `network.plugin.server.PacketWorldBorderRemove` | 21 | `id` | `Not started` | `mc-protocol::cb::packet` |
| `network.plugin.server.PacketWorldBorderUpdate` | 22 | `id`, min/max X/Z, `durationTicks` | `Not started` | `mc-protocol::cb::packet` |
| `network.plugin.server.PacketAddWaypoint` | 23 | `name`, `world`, `color`, x/y/z — forwards into VoxelMap's `WaypointManager` | `Not started` | `mc-protocol::cb::packet` |
| `network.plugin.shared.PacketRemoveWaypoint` | 24 | `name`, `world` | `Not started` | `mc-protocol::cb::packet` |

(`PacketAddWaypoint` lives in `network.plugin.shared`; both shared packets are declared
on `ICBNetHandler`.)

### 9.7 Plugin channel — client handler (1)

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `network.plugin.CBNetHandler` | The client's `ICBNetHandlerClient`. Handles `PluginMessageEvent` by decoding a `CBPacket` and dispatching; manages voice channels, mute lists, the nametag map, holograms, titles, server rules, teammates, world borders and VoxelMap waypoint forwarding. Also performs the CB/Lunar handshake (`registeredClient`, `registeredBinary`, `onALunarServer`, `isLegacyLunar`) and tracks `competitiveGamemode`. | CB: `CheatBreaker`, 4 event types, `AbstractModule`, `MiniMapRules`, `ModuleMiniMap`, `ModuleScoreboard`, `ModuleCooldowns`, `StaffMod`, `StaffModuleNametags`, all packet classes, `Hologram`, `CBTeammate`, `CBTitle`, `TitleType`, `VoiceChannel`, `VoiceUser`. Ext: VoxelMap (`MapSettingsManager`, `WaypointManager`, `Waypoint`), Gson, Guava, Netty | Net, HUD, Render, Voice | `Not started` | `mc-cheatbreaker::net::plugin` |

### 9.8 WebSocket — framework + transport (3)

`WSPacket` keeps a `BiMap<Class, Integer>` registry with IDs 0–39 (38 is commented
out). Codecs are `write(PacketBuffer)`, `read(PacketBuffer)`, `process(WSNetHandler)`.

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `network.websocket.WSPacket` | Abstract base + registry for all CB WebSocket packets. Provides `writeBlob`/`readBlob` length-prefixed byte arrays. | CB: all WS packets. MC: `PacketBuffer`. Guava `BiMap`. Netty `ByteBuf` | Net | `Not started` | `mc-protocol::ws::packet` |
| `network.websocket.WSNetHandler` | `WebSocketClient` for the CB backend. Handles Mojang session authentication (`WSPacketJoinServer` → `WSPacketClientJoinServerResponse` using `CryptManager` and RSA), key sync, friend list/request/message traffic, cosmetics, emotes, server updates, crash reports and remote console output. Also does process-list reporting via reflection. | CB: `CheatBreaker`, `Profile`, `CosmeticManager`, `Emote`, `Cosmetic`, `ClientProfile`, `ProfileHandler`, `Message`, `Friend`, `FriendRequest`, `CBAlert`, `OverlayGui`, `FriendRequestElement`, `MessagesElement`, `AbstractElement`, `CBAssestConnThread`, all WS packets. MC: `Minecraft`, `AbstractClientPlayer`, `EntityPlayer`, `PacketBuffer`, `Config`, `CryptManager`, `EnumChatFormatting`. Ext: `org.java_websocket`, `com.mojang.authlib` | Net, Friends, Cosmetic | `Not started` | `mc-cheatbreaker::net::ws` |
| `network.websocket.client.WSPacketClientSyncThread` | Background `Runnable` that sends a `WSPacketClientSync` heartbeat at most every 10 minutes. Constants are obfuscated as string-length arithmetic. **No other class constructs or references it — currently unreachable.** | Guava `Stopwatch` | Net | `Not started` | `mc-cheatbreaker::net::ws` |

### 9.9 WebSocket — client→server (11)

| Class | ID | Payload | Status | Rust module |
|---|---|---|---|---|
| `network.websocket.client.WSPacketClientCosmetics` | 20 | `List<Cosmetic>` — the player's equipped cosmetics | `Not started` | `mc-protocol::ws::packet` |
| `network.websocket.client.WSPacketClientCrashReport` | 23 | `crashId`, `version`, `osInfo`, `memoryInfo`, `stackTrace` | `Not started` | `mc-protocol::ws::packet` |
| `network.websocket.client.WSPacketClientFriendRemove` | 17 | `playerId` | `Not started` | `mc-protocol::ws::packet` |
| `network.websocket.client.WSPacketClientJoinServerResponse` | 1 | encrypted `secretKey` + `publicKey` + token | `Not started` | `mc-protocol::ws::packet` |
| `network.websocket.client.WSPacketClientKeyResponse` | 25 | `byte[]` challenge response | `Not started` | `mc-protocol::ws::packet` |
| `network.websocket.client.WSPacketClientKeySync` | 37 | empty heartbeat; sent every 30 s by `CheatBreaker` | `Not started` | `mc-protocol::ws::packet` |
| `network.websocket.client.WSPacketClientPlayerJoin` | 19 | `playerId` | `Not started` | `mc-protocol::ws::packet` |
| `network.websocket.client.WSPacketClientProcessList` | 36 | `List<String>` of running process names (anti-cheat telemetry) | `Not started` | `mc-protocol::ws::packet` |
| `network.websocket.client.WSPacketClientProfilesExist` | 34 | empty query | `Not started` | `mc-protocol::ws::packet` |
| `network.websocket.client.WSPacketClientRequestsStatus` | 22 | `acceptingRequests` boolean | `Not started` | `mc-protocol::ws::packet` |
| `network.websocket.client.WSPacketClientSync` | 24 | `id`, `double value` | `Not started` | `mc-protocol::ws::packet` |

### 9.10 WebSocket — server→client (10)

| Class | ID | Payload | Status | Rust module |
|---|---|---|---|---|
| `network.websocket.server.WSPacketBulkFriendRequest` | 7 | raw JSON `JsonArray` of pending requests | `Not started` | `mc-protocol::ws::packet` |
| `network.websocket.server.WSPacketCosmetics` | 8 | `List<Cosmetic>`, `playerId`, `username`, `join`, `color`, `color2` | `Not started` | `mc-protocol::ws::packet` |
| `network.websocket.server.WSPacketForceCrash` | 33 | empty — server-directed client crash | `Not started` | `mc-protocol::ws::packet` |
| `network.websocket.server.WSPacketFriendRequestSent` | 16 | `playerId`, `name`, `friend` | `Not started` | `mc-protocol::ws::packet` |
| `network.websocket.server.WSPacketFriendsListUpdate` | 4 | `consoleAllowed`, `requestsEnabled`, online/offline friend maps | `Not started` | `mc-protocol::ws::packet` |
| `network.websocket.server.WSPacketJoinServer` | 0 | RSA `PublicKey` + token bytes | `Not started` | `mc-protocol::ws::packet` |
| `network.websocket.server.WSPacketKeyRequest` | 32 | `byte[]` public key for the key handshake | `Not started` | `mc-protocol::ws::packet` |
| `network.websocket.server.WSPacketNotification` | 3 | `title`, `content` | `Not started` | `mc-protocol::ws::packet` |
| `network.websocket.server.WSPacketRequestProcessList` | 35 | empty; triggers a reflective `getProcesses()` scan | `Not started` | `mc-protocol::ws::packet` |
| `network.websocket.server.WSPacketUserConnect` | — | `playerId`, `username`, `join`. `@Deprecated` and **not registered** in `WSPacket.REGISTRY` (id 38 is commented out). | `Not started` | `mc-protocol::ws::packet` |

### 9.11 WebSocket — shared (7)

| Class | ID | Payload | Status | Rust module |
|---|---|---|---|---|
| `network.websocket.shared.WSPacketConsoleMessage` | 2 | `message` — remote console line | `Not started` | `mc-protocol::ws::packet` |
| `network.websocket.shared.WSPacketEmote` | 39 | `playerId`, `emoteId` | `Not started` | `mc-protocol::ws::packet` |
| `network.websocket.shared.WSPacketFriendAcceptOrDeny` | 21 | `added`, `playerId` | `Not started` | `mc-protocol::ws::packet` |
| `network.websocket.shared.WSPacketFriendMessage` | 5 | `playerId`, `message` | `Not started` | `mc-protocol::ws::packet` |
| `network.websocket.shared.WSPacketFriendRequest` | 9 | friend request | `Not started` | `mc-protocol::ws::packet` |
| `network.websocket.shared.WSPacketFriendUpdate` | 18 | status update (`WSNetHandler.updateClientStatus`) | `Not started` | `mc-protocol::ws::packet` |
| `network.websocket.shared.WSPacketServerUpdate` | 6 | `server` name | `Not started` | `mc-protocol::ws::packet` |

---

## 10. UI (95 classes)

There are **two parallel UI hierarchies** in this codebase, which is the single most
important structural fact for the port:

1. **`AbstractElement`** (`ui.mainmenu`) — retained-mode widgets used by main menu and
   overlay screens. Lifecycle: `handleElementDraw(x, y, hover)`, `handleElementUpdate`,
   `handleElementMouseClicked`, `keyTyped`. Composed via `AbstractGui.addElement(...)`.
2. **`AbstractModulesGuiElement`** (`ui.element`) — widgets used by the module/HUD
   settings GUI. Each carries a `Setting`, a `scale`, and a bounding box; the
   `AbstractScrollableElement` subclass adds scrolling.

Sub-package counts (sum 95): root 1, `cosmetic` 4, `element` 4, `element/module` 5,
`element/profile` 2, `element/type` 14, `element/type/custom` 7, `fading` 6,
`mainmenu` 8, `mainmenu/buttons` 5, `mainmenu/cosmetics` 1,
`mainmenu/cosmetics/element` 1, `mainmenu/element` 3, `mainmenu/menus` 8, `module` 10,
`overlay` 3, `overlay/friend` 5, `theme` 1, `util` 2, `util/font` 3, `warning` 2.

### 10.1 Root + base classes (3)

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `ui.AbstractGui` | Base `GuiScreen` for CB menus. Holds scaled width/height and the current `ScaledResolution`, manages an element list, and requires subclasses to implement `drawMenu(x, y)`, `mouseClicked(x, y, button)` and `mouseMovedOrUp(...)`. Also carries a custom `getScaleFactor()`. | CB: `AbstractElement`. MC: `GuiScreen`, `Minecraft`, `ScaledResolution`. GL11. Lombok | UI | `Not started` | `mc-ui::screen` |
| `ui.mainmenu.AbstractElement` | Base retained-mode widget: bounding box, `isMouseInside`, hover handling, `handleElementUpdate`, `keyTyped`, and abstract `handleElementDraw(x, y, hover)`. | CB: `CheatBreaker`. MC: `Minecraft`. Lombok | UI | **`PORTADO`** | `mc-client::gui::elements` |
| `ui.element.AbstractModulesGuiElement` | Base module-GUI widget: `scale`, `yOffset`, `x`, `y`, `width`, `height`, the bound `Setting`, and `setDimensions`. Abstract `handleDrawElement`/`handleMouseClick`. | CB: `CheatBreaker`, `CustomizationLevel`, `Setting`, `HudLayoutEditorGui`. MC: `Minecraft` | UI, Module | `Not started` | `mc-ui::element` |

### 10.2 Fading / animation curves (6)

A small easing library. `AbstractFade` tracks `time`, `duration`, `running` and
`amount`; `getValue()` is the abstract curve. Everything else is a curve variant.

| Class | Curve | Dependencies | Status | Rust module |
|---|---|---|---|---|
| `ui.fading.AbstractFade` | Base: duration + color, `startAnimation()`, abstract `getValue()`. | Lombok | **`PORTADO`** | `mc-client::gui::fade` |
| `ui.fading.FloatFade` | Linear 0→1 float over duration. | — | **`PORTADO`** | `mc-client::gui::fade` |
| `ui.fading.MinMaxFade` | 0→1→0 (up then back), used for logo/position animations. | — | **`PORTADO`** | `mc-client::gui::fade` |
| `ui.fading.CosineFade` | Cosine-eased 0→1. | — | **`PORTADO`** | `mc-client::gui::fade` |
| `ui.fading.ExponentialFade` | Exponential ease. | — | **`PORTADO`** | `mc-client::gui::fade` |
| `ui.fading.ColorFade` | Interpolates between two ARGB colours (with a criteria flag), plus setters for both ends. | JDK `java.awt.Color` | **`PORTADO`** | `mc-client::gui::fade` |

### 10.3 Theme (1)

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `ui.theme.CBTheme` | Static colour table with paired light/dark values: 4 background levels, enabled/disabled/inactive backgrounds, 6 text colours, 4 dull text colours, and matching dark variants. Selected at every draw site via `GlobalSettings.darkMode.getBooleanValue() ? CBTheme.darkX : CBTheme.lightX`. | — | UI, Config | `Not started` | `mc-ui::theme` |

### 10.4 Element framework (3)

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `ui.element.AbstractScrollableElement` | Scrollable module-GUI container: `startPosition`, `scrollAmount`, `scrollHeight`, hover flag, and a `handleDrawElement` that clips and offsets children. | CB: `AbstractModule`, `RenderUtil`. LWJGL `Mouse`, GL11 | UI | `Not started` | `mc-ui::element` |
| `ui.element.DraggableElement` | `AbstractElement` subclass adding drag handling (`onDrag`, `setPosition`, `getPosition`) using LWJGL mouse state and an `AtomicBoolean`. Note the odd `com.sun.javafx.geom.Vec2d` import. | CB: `AbstractElement`. LWJGL `Mouse`. `com.sun.javafx.geom.Vec2d` | UI | `Not started` | `mc-ui::element` |
| `ui.element.type.ElementListElement<T>` | Generic vertical list of `AbstractElement` children; forwards draw/click/hover/key events down the list. | CB: `AbstractElement` | UI | `Not started` | `mc-ui::element` |

### 10.5 Generic module-GUI widgets — `element/type` (14)

All extend `AbstractModulesGuiElement` except `InputFieldElement`, `ScrollableElement`,
`FlatButtonElement`, `HorizontalSliderElement` and `ElementListElement` (which extend
`AbstractElement`), and `ImageButtonElement` (which extends MC `GuiButton`).

| Class | Widget | Dependencies | Status | Rust module |
|---|---|---|---|---|
| `ui.element.type.LabelElement` | Section label for a `Setting`. | CB: `CheatBreaker`, `GlobalSettings`, `AbstractModulesGuiElement`, `CBTheme`, `Setting`. MC: `Gui` | **`PORTADO`** | `mc-client::gui::hud_editor::settings::basic` |
| `ui.element.type.ToggleElement` | Boolean on/off switch with a click sound. | CB: `CheatBreaker`, `GlobalSettings`, `Setting`, `CBTheme`, `RenderUtil`, `HudLayoutEditorGui`. MC: `Minecraft`, `PositionedSoundRecord`, `Gui`, `ResourceLocation`. GL11 | **`PORTADO`** (turning "Enable Team View" off does not touch the unported Teammates mod) | `mc-client::gui::hud_editor::settings::basic` |
| `ui.element.type.ChoiceElement` | Left/right arrow cycler over a `Setting`'s accepted values. | CB: `CheatBreaker`, `GlobalSettings`, `Setting`, `CBTheme`, `RenderUtil`, `HudLayoutEditorGui`. MC: `Minecraft`, `PositionedSoundRecord`, `Gui`, `ResourceLocation`. GL11 | **`PORTADO`** | `mc-client::gui::hud_editor::settings::basic` |
| `ui.element.type.SliderElement` | Vertical/horizontal value slider for numeric settings. | CB: `CheatBreaker`, `AbstractModulesGuiElement`, `RenderUtil`, `Setting`, `SettingType`. MC: `Minecraft`, `Gui`. LWJGL `Keyboard`, `Mouse`, GL11 | `Not started` | `mc-ui::widget` |
| `ui.element.type.ColorSliderElement` | Hue/saturation/brightness strip for the colour picker. | CB: `CheatBreaker`, `AbstractModulesGuiElement`, `RenderUtil`, `Setting`, `SettingType`. MC: `Minecraft`, `Gui`. LWJGL `Mouse`, GL11 | `Not started` | `mc-ui::widget` |
| `ui.element.type.ColorPickerElement` | Full colour picker (saturation square + hue/alpha/brightness sliders) bound to a `Setting`'s RGB array. | CB: `CheatBreaker`, `GlobalSettings`, `Setting`, `CBTheme`, `RenderUtil`. MC: `Minecraft`, `PositionedSoundRecord`, `Gui`, `Tessellator`, `ResourceLocation`. LWJGL `Mouse`, GL11 | **`PORTADO`** (Pack Tweaks' "Colored String Color" does not reload the world's renderers) | `mc-client::gui::hud_editor::settings::color` |
| `ui.element.type.ColorPickerColorElement` | A single swatch inside the picker; persisted via `ConfigManager`. | CB: `GlobalSettings`, `AbstractModulesGuiElement`, `CBTheme`. MC: `Gui` | **`PORTADO`** | `mc-client::gui::hud_editor::settings::color` |
| `ui.element.type.TextFieldElement` | Multi-line text setting; opens `InputFieldElementPromptGui` for editing. | CB: `CheatBreaker`, `GlobalSettings`, `AbstractModule`, `Setting`, `ModulesGuiButtonElement`, `HudLayoutEditorGui`, `InputFieldElementPromptGui`, `CBTheme`. MC: `Minecraft`, `PositionedSoundRecord`, `Gui`, `ResourceLocation`. LWJGL `Keyboard`, `Mouse` | **`PORTADO`** (AutoText hotkeys: the mod is not ported) | `mc-client::gui::hud_editor::settings::text` |
| `ui.element.type.InputFieldElement` | Text input box with cursor, selection, clipboard-aware typing and `ChatAllowedCharacters` filtering; rendered with a `CBFontRenderer`. | CB: `AbstractElement`, `CBFontRenderer`. MC: `Gui`, `GuiScreen`, `ChatAllowedCharacters`, `Tessellator`. GL11 | **`PENDENTE`** (parcial) — only what `TextFieldElement` shows of it (its label; the settings panel never focuses it); editing, used by the radio, console and friends, not ported | `mc-client::gui::hud_editor::settings::text` |
| `ui.element.type.ScrollableElement` | Scrollbar widget attached to another element. | CB: `AbstractElement`. MC: `Gui`. LWJGL `Mouse`, GL11. Lombok | `Not started` | `mc-ui::widget` |
| `ui.element.type.FlatButtonElement` | Plain flat text button. | CB: `CheatBreaker`, `AbstractElement`. MC: `Gui` | `Not started` | `mc-ui::widget` |
| `ui.element.type.HorizontalSliderElement` | Horizontal slider (radio volume) with a `MinMaxFade` thumb. | CB: `AbstractFade`, `MinMaxFade`, `AbstractElement`, `Setting`. MC: `Gui`. LWJGL `Mouse` | `Not started` | `mc-ui::widget` |
| `ui.element.type.ImageButtonElement` | Icon-backed `GuiButton` with a text fallback. | CB: `CheatBreaker`, `RenderUtil`. MC: `Minecraft`, `FontRenderer`, `Gui`, `GuiButton`, `ResourceLocation`. GL11 | `Not started` | `mc-ui::widget` |

### 10.6 Specialised module-GUI widgets — `element/type/custom` (7)

| Class | Widget | Dependencies | Status | Rust module |
|---|---|---|---|---|
| `ui.element.type.custom.KeybindElement` | Keybinding capture for a `Setting` (keyboard or mouse button); registered into `ModuleManager.keybinds`. | CB: `CheatBreaker`, `GlobalSettings`, `Setting`, `ModulesGuiButtonElement`, `CBTheme`. MC: `Minecraft`, `PositionedSoundRecord`, `EnumChatFormatting`, `ResourceLocation`. LWJGL `Keyboard`, `Mouse` | **`PORTADO`** (takes the presses the editor hands it at its next draw, where Java reads LWJGL's last event) | `mc-client::gui::hud_editor::settings::custom` |
| `ui.element.type.custom.CrosshairElement` | Live crosshair preview/editor for `ModuleCrosshair`. | CB: `CheatBreaker`, `AbstractModulesGuiElement`, `RenderUtil`. MC: `Gui`, `ResourceLocation`. GL11 | `Not started` | `mc-ui::widget` |
| `ui.element.type.custom.ExcludePotionsElement` | Grid of potion icons to exclude from `ModulePotionEffects`. | CB: `CheatBreaker`, `GlobalSettings`, `Setting`, `CBTheme`, `RenderUtil`. MC: `Minecraft`, `PositionedSoundRecord`, `Gui`, `RenderHelper`, `Potion`, `ResourceLocation`. GL11 | **`PORTADO`** (icons drawn unlit) | `mc-client::gui::hud_editor::settings::custom` |
| `ui.element.type.custom.GlobalSettingsElement` | The "CheatBreaker Settings" row at the top of the settings panel's mod list, which opens the global settings. | CB: `CheatBreaker`, `GlobalSettings`, `AbstractModulesGuiElement`, `AbstractScrollableElement`, `HudLayoutEditorGui`, `CBTheme`, `RenderUtil`. MC: `Gui`, `ResourceLocation`. GL11 | **`PORTADO`** | `mc-client::gui::hud_editor::settings::custom` |
| `ui.element.type.custom.WorldTimeElement` | Sun/moon time-of-day selector for `ModuleEnvironmentChanger`. | CB: `CheatBreaker`, `Setting`, `SettingType`, `AbstractModulesGuiElement`, `RenderUtil`. MC: `Minecraft`, `Gui`, `ResourceLocation`. LWJGL `Mouse`, GL11 | `Not started` | `mc-ui::widget` |
| `ui.element.type.custom.NewSliderElement` | Second-generation value slider with keyboard nudging, a value readout and a click sound. | CB: `CheatBreaker`, `GlobalSettings`, `Setting`, `SettingType`, `AbstractModulesGuiElement`, `CBTheme`, `RenderUtil`. MC: `Minecraft`, `PositionedSoundRecord`, `Gui`, `ResourceLocation`. LWJGL `Keyboard`, `Mouse`, GL11 | UI, Module | **`PORTADO`** | `mc-client::gui::hud_editor::settings::custom` |
| `ui.element.type.custom.XRayOptionsElement` | Block picker grid for `StaffModuleXray.getBlocks()`. **Only consumer is `ModuleListElement`, gated on the excluded staff module** — dead once staff mods are removed. | CB: `CheatBreaker`, `GlobalSettings`, `AbstractModulesGuiElement`, `CBTheme`. MC: `Block`, `Minecraft`, `PositionedSoundRecord`, `Gui`, `RenderHelper`, `RenderItem`, `Item`, `ItemStack`, `ResourceLocation`. GL11 | `Not started` | `mc-ui::widget` |

### 10.7 Module GUI elements — `element/module` (5) and `element/profile` (2)

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `ui.element.module.ModuleListElement` | The module list panel (or the staff-module list when `isStaffMods`). Builds the appropriate child element for each `Setting` type — this is the main fan-out point where `SettingType` maps to a concrete widget. | CB: `CheatBreaker`, `GlobalSettings`, `AbstractModule`, `ModuleManager`, `CustomizationLevel`, `Setting`, `SettingType`, `StaffMod`, all `element.type.*` and `element.type.custom.*`, `HudLayoutEditorGui`, `CBTheme`, `RenderUtil`. MC: `Minecraft`, `PositionedSoundRecord`, `Gui`, `ResourceLocation`. LWJGL `Keyboard`. GL11 | UI, Module | **`PORTADO`** (the player mods' panel; the staff list, staff key binding and X-ray picker are excluded, and there is no crosshair preview without the Crosshair mod; "Reset Settings" rebuilds the panel instead of opening a new editor) | `mc-client::gui::hud_editor::module_list` |
| `ui.element.module.ModulePreviewContainer` | Scrollable container of `ModulePreviewElement` tiles shown in the HUD editor's module browser. | CB: `CheatBreaker`, `GlobalSettings`, `AbstractModule`, `AbstractScrollableElement`, `CBTheme`, `RenderUtil`, `CBFontRenderer` | UI, Module | **`PORTADO`** | `mc-client::gui::hud_editor::preview` |
| `ui.element.module.ModulePreviewElement` | One module tile: icon or label preview (`PreviewType`), settings button, and a click handler that opens `ModulePlaceGui`. Renders cooldown previews via `CooldownRenderer`. | CB: `CheatBreaker`, `GlobalSettings`, `AbstractModule`, `PreviewType`, `Setting`, `SettingType`, `CooldownRenderer`, `AbstractModulesGuiElement`, `AbstractScrollableElement`, `HudLayoutEditorGui`, `ModulePlaceGui`, `CBTheme`, `RenderUtil`, `CBFontRenderer`. MC: `Minecraft`, `PositionedSoundRecord`, `Gui`, `EnumChatFormatting`, `ResourceLocation`. LWJGL `Keyboard`, GL11 | UI, Module | **`PORTADO`** (no Cooldowns preview: the mod and its `CooldownRenderer` are not ported) | `mc-client::gui::hud_editor::preview` |
| `ui.element.module.ModuleSettingsElement` | A mod's row in the settings panel's mod list: the highlight that rises while hovered, an arrow and the name; a click opens the mod's settings. | CB: `CheatBreaker`, `GlobalSettings`, `AbstractModule`, `AbstractModulesGuiElement`, `AbstractScrollableElement`, `HudLayoutEditorGui`, `CBTheme`, `RenderUtil`. MC: `Gui`, `ResourceLocation`. GL11 | UI, Module | **`PORTADO`** | `mc-client::gui::hud_editor::module_list` |
| `ui.element.module.ModulesGuiButtonElement` | Styled button used for the HUD editor's tabs and action bar; supports small/medium icon modes and a conflict flag. | CB: `CheatBreaker`, `GlobalSettings`, `AbstractModulesGuiElement`, `AbstractScrollableElement`, `HudLayoutEditorGui`, `CBTheme`, `RenderUtil`, `CBFontRenderer`. MC: `Gui`, `ResourceLocation`. GL11. Lombok | UI, Module | `Not started` | `mc-ui::module` |
| `ui.element.profile.ProfileElement` | One profile row: select (checkmark), rename (pencil), delete, and a drill-down arrow. | CB: `CheatBreaker`, `GlobalSettings`, `Profile`, `AbstractModulesGuiElement`, `AbstractScrollableElement`, `HudLayoutEditorGui`, `ProfileCreatorGui`, `CBTheme`, `RenderUtil`. MC: `Minecraft`, `PositionedSoundRecord`, `Gui`, `Config`, `ResourceLocation`. GL11 | UI, Config | **`PORTADO`** | `mc-client::gui::hud_editor::profiles` |
| `ui.element.profile.ProfilesListElement` | Scrollable list of `ProfileElement`, with a "new profile" plus button and an "open profiles folder" action. | CB: `CheatBreaker`, `GlobalSettings`, `Profile`, `AbstractModule`, `AbstractScrollableElement`, `ModulesGuiButtonElement`, `HudLayoutEditorGui`, `ProfileCreatorGui`, `CBTheme`, `RenderUtil`. MC: `Minecraft`, `PositionedSoundRecord`, `Config`, `ResourceLocation`. GL11. Lombok `@SneakyThrows` | UI, Config | **`PORTADO`** (`loadProfiles` runs at the next draw or click instead of on a thread) | `mc-client::gui::hud_editor::profiles` |

### 10.8 HUD layout editor — `ui/module` (10)

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `ui.module.HudLayoutEditorGui` | The main CB menu (`GuiScreen`): module browser, settings, profiles and (excluded) staff tabs, plus drag-to-position, arrow-key nudging, snapping, undo/redo stacks, guide overlays, a bug-report text field and a mod-size outline. 1187 lines — the largest file in the package. | CB: `CheatBreaker`, `AbstractModule`, `ScreenLocation`, `StaffMod`, all element classes, `RenderUtil`, `CBFontRenderer`, `DebugInfoHandler`. MC: `Minecraft`, `PositionedSoundRecord`, `Gui`, `GuiScreen`, `GuiTextField`, `ScaledResolution`, `EnumChatFormatting`, `ResourceLocation`. LWJGL `Keyboard`, `Mouse`, GL11 | UI, Module | **`PENDENTE`** (parcial) — the editor is ported (buttons, panels and their slide, logo fade, mod boxes and icons, dragging, snapping and guides, corner resizing, selection box, Ctrl shortcuts, arrow keys, undo/redo, hints); not ported: the staff tab, the bug report's text field and sending (the button and its toggle are), "GUI Blur", Shift+Tab's overlay | `mc-client::gui::hud_editor::editor` |
| `ui.module.GuiAnchor` | Enum of the 10 screen anchors (LEFT/MIDDLE/RIGHT × TOP/MIDDLE/BOTTOM, plus MIDDLE_BOTTOM_LEFT/RIGHT). Carries a string label used by config serialization. | Lombok | UI, Module, HUD | `Not started` | `mc-ui::layout` |
| `ui.module.Position` | Enum: `BOTTOM`, `TOP`, `CENTER`, `LEFT`, `RIGHT` with a string identifier. | — | UI, Module | `Not started` | `mc-ui::layout` |
| `ui.module.AnchorHelper` | Static geometry resolver: `getAnchor(x, y, res)`, four `getPositions` overloads (including one taking an `AbstractModule`), `getSnapPositions(anchor)`, and vertical/horizontal `Position` lookups. Source carries a `//TODO: Map this class` comment. | CB: `AbstractModule`. MC: `ScaledResolution` | UI, Module, HUD | `Not started` | `mc-ui::layout` |
| `ui.module.ModulePlaceGui` | Modal for placing a single module on screen (click to drop, then confirm). | CB: `CheatBreaker`, `AbstractModule`, `RenderUtil`. MC: `Minecraft`, `PositionedSoundRecord`, `Gui`, `GuiScreen`, `ScaledResolution`, `ResourceLocation`. LWJGL `Mouse`, GL11 | UI, Module | **`PORTADO`** (no "GUI Blur") | `mc-client::gui::hud_editor::place` |
| `ui.module.ProfileCreatorGui` | Create/rename/delete a profile; writes the profile directory via `java.nio.file.Files`. | CB: `CheatBreaker`, `Profile`, `ProfileElement`, `ProfilesListElement`. MC: `Minecraft`, `GuiScreen`, `GuiTextField`, `Config`, `EnumChatFormatting`. LWJGL `Keyboard`, GL11 | UI, Config | **`PORTADO`** | `mc-client::gui::hud_editor::profile_creator` |
| `ui.module.InputFieldElementPromptGui` | Modal single-field prompt used by `TextFieldElement` to edit a setting value. | CB: `CheatBreaker`, `AbstractModule`, `ModuleManager`, `Setting`, `ModulePreviewElement`. MC: `GuiScreen`, `GuiTextField`, `EnumChatFormatting`. LWJGL `Keyboard`, GL11 | UI, Module | **`PORTADO`** | `mc-client::gui::hud_editor::prompt` |
| `ui.module.ModulePosition` | Package-private value: module + x/y snapshot used by the undo system. | CB: `AbstractModule` | UI, Module | **`PORTADO`** | `mc-client::gui::hud_editor::editor` |
| `ui.module.ModuleDataHolder` | Mutable snapshot of a module's layout state (anchor, translations, scale, dimensions, mouse position, `ScreenLocation`) used during a drag. | CB: `ScreenLocation`, `AbstractModule` | UI, Module | **`PORTADO`** | `mc-client::gui::hud_editor::editor` |
| `ui.module.ModuleActionData` | One undo/redo entry: parallel lists of modules, anchors, x/y translations and values, captured from a `List<ModulePosition>`. | CB: `AbstractModule` | UI, Module | **`PORTADO`** (stores `masterScale()` as the value, as Java does, so undo writes it into Scale) | `mc-client::gui::hud_editor::editor` |

### 10.9 Overlay (3 + 5 friend widgets)

`OverlayGui` is the always-available in-game overlay (friends, radio, alerts, console).

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `ui.overlay.OverlayGui` | In-game overlay screen: friends list, friend-request list, DM conversation, the draggable radio widget, and a `Queue<CBAlert>` toast system. Handles global key typed and mouse input, and `renderGameOverlay()`. | CB: `CheatBreaker`, `RadioElement`, `DashUtil`, `AbstractGui`, `ElementListElement`, `FlatButtonElement`, `AbstractElement`, all `overlay.friend.*`, `RenderUtil`, `Friend`, `FriendRequest`. MC: `Minecraft`, `PositionedSoundRecord`, `GuiScreen`, `ResourceLocation`. LWJGL `Keyboard`, GL11 | UI, Friends, Audio | `Not started` | `mc-ui::overlay` |
| `ui.overlay.CBAlert` | A single toast: title, message lines, width/height, and a `FloatFade(275ms)` animation. `displayMessage(...)` is the static entry point. | CB: `CheatBreaker`, `AbstractFade`, `FloatFade`. MC: `Minecraft`, `Gui` | UI, Net | `Not started` | `mc-ui::overlay` |
| `ui.overlay.ConsoleElement` | Draggable remote-console window fed by `WSPacketConsoleMessage`; renders coloured lines and accepts commands. | CB: `CheatBreaker`, `WSPacketConsoleMessage`, `DraggableElement`, `FlatButtonElement`, `InputFieldElement`, `ScrollableElement`, `RenderUtil`, `MessageUtils`. MC: `PositionedSoundRecord`, `Gui`, `EnumChatFormatting`, `ResourceLocation`. GL11 | UI, Net | `Not started` | `mc-ui::overlay` |
| `ui.overlay.friend.FriendElement` | One friend row: head icon, name, status colour, server, and a remove action (`WSPacketClientFriendRemove`). | CB: `CheatBreaker`, `WSPacketClientFriendRemove`, `CosineFade`, `FloatFade`, `AbstractElement`, `OverlayGui`, `RenderUtil`, `Friend`, `FriendsManager`. MC: `PositionedSoundRecord`, `Gui`, `EnumChatFormatting`, `ResourceLocation`. GL11 | UI, Friends | `Not started` | `mc-ui::overlay::friend` |
| `ui.overlay.friend.FriendRequestElement` | One incoming friend request row with accept/deny buttons (`WSPacketFriendAcceptOrDeny`). | CB: `AbstractElement`, `CheatBreaker`, `WSPacketFriendAcceptOrDeny`, `OverlayGui`, `RenderUtil`, `FriendRequest`. MC: `EnumChatFormatting`, `Gui`, `PositionedSoundRecord`, `ResourceLocation`. GL11 | UI, Friends | `Not started` | `mc-ui::overlay::friend` |
| `ui.overlay.friend.FriendRequestListElement` | `ElementListElement<FriendRequestElement>` with an input field for sending a request (`WSPacketFriendRequest`) and a status toggle (`WSPacketClientRequestsStatus`). | CB: `CheatBreaker`, `WSPacketClientRequestsStatus`, `WSPacketFriendRequest`, `FlatButtonElement`, `ElementListElement`, `InputFieldElement`, `ScrollableElement`, `CBAlert`, `OverlayGui`, `RenderUtil`. Guava `ImmutableList`. MC: `EnumChatFormatting`, `PositionedSoundRecord`, `ResourceLocation`. GL11 | UI, Friends | `Not started` | `mc-ui::overlay::friend` |
| `ui.overlay.friend.FriendsListElement` | `ElementListElement<FriendElement>` with search input and online/offline grouping. | CB: `CheatBreaker`, `ElementListElement`, `InputFieldElement`, `ScrollableElement`, `OverlayGui`, `RenderUtil`. Guava. MC: `EnumChatFormatting`. GL11 | UI, Friends | `Not started` | `mc-ui::overlay::friend` |
| `ui.overlay.friend.MessagesElement` | Draggable DM conversation window; sends via `WSPacketFriendMessage`, renders the message history and a player head. | CB: `CheatBreaker`, `InputFieldElement`, `WSPacketFriendMessage`, `AliasesElement`, `DraggableElement`, `FlatButtonElement`, `ScrollableElement`, `AbstractElement`, `OverlayGui`, `RenderUtil`, `Friend`. `javax.crypto.Cipher`. MC: `PositionedSoundRecord`, `Gui`, `EnumChatFormatting`, `ResourceLocation`. LWJGL `Mouse`, GL11. Lombok | UI, Friends, Net | `Not started` | `mc-ui::overlay::friend` |
| `ui.element.AliasesElement` | Draggable "known aliases" panel for a `Friend`, populated by `AliasesThread`. | CB: `CheatBreaker`, `FlatButtonElement`, `ScrollableElement`, `CosineFade`, `OverlayGui`, `Friend`, `AliasesThread`. MC: `Gui`, `PositionedSoundRecord`, `ResourceLocation` | UI, Friends | `Not started` | `mc-ui::overlay::friend` |

### 10.10 Main menu (8 + 5 buttons + 3 elements + 8 menus + 2 cosmetics)

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `ui.mainmenu.MainMenuBase` | Base for all CB main-menu screens: panorama background, logo, account switcher, OPTIONS/CHANGELOG/COSMETICS buttons, language and exit icon buttons, build info, Mojang copyright and a confidential-build notice. Reads `launcher_accounts.json` for the account list. Source carries a `//TODO: Finish mapping this class` comment. | CB: `CheatBreaker`, `AbstractGui`, `ColorFade`, `GuiCosmetics`, `IconButtonElement`, `TextButtonElement`, `TextWithShadowButton`, all menus, `RenderUtil`, `CBAccount`, `AccountList`. MC: `Minecraft`, `PositionedSoundRecord`, `GuiLanguage`, `GuiOptions`, `GuiScreen`, `OpenGlHelper`, `Tessellator`, `DynamicTexture`, `MathHelper`, `ResourceLocation`, `Session`. Ext: `com.mojang.authlib`. GL11, GLU `Project` | UI, Auth | **`PENDENTE`** (parcial) — panorama, top bar, language/exit, menu switch done; cosmetics/changelog/credits are stubs | `mc-client::gui::cb_menu` |
| `ui.mainmenu.LoadingScreen` | Multi-phase startup screen. Tracks `currentPhase`/`totalPhases`, draws the logo into a `FrameBuffer`, and exposes `addPhase()`/`updatePhase()` used by `CheatBreaker.initialize()`. | CB: `AbstractGui`, `CBFontRenderer`, `RenderUtil`. MC: `Minecraft`, `Gui`, `ScaledResolution`, `FrameBuffer`, `ResourceLocation`. GL11. Lombok | UI | `Not started` | `mc-ui::mainmenu` |
| `ui.mainmenu.CBAccount` | One Mojang account: username, client token, access token, display name, UUID and head-icon `ResourceLocation`. | MC: `ResourceLocation`. Lombok | UI, Auth | **`EQUIVALENTE`** — `accounts::Account` (name, UUID, Microsoft-issued token, its expiry and refresh token, saved with DPAPI); launcher accounts are read for their names only (`accounts::LauncherAccount`) | `mc-client::accounts` |
| `ui.mainmenu.AccountList` | Dropdown account switcher with a head icon, scrollbar and gradient fades. | CB: `CheatBreaker`, `ScrollableElement`, `ColorFade`, `MinMaxFade`, `RenderUtil`. MC: `Minecraft`, `PositionedSoundRecord`, `Gui`, `ResourceLocation`. GL11 | UI, Auth | **`EQUIVALENTE`** — the box, rows, hover and scissor ported; lists the launcher's and the saved accounts plus "+ Microsoft account"; switching uses a saved Microsoft sign-in instead of Yggdrasil; no scrollbar, Steve heads | `mc-client::gui::elements`, `mc-client::gui::cb_menu` |
| `ui.mainmenu.GradientTextButton` | Gradient-filled text button used for the main menu's primary actions. | CB: `CheatBreaker`, `RenderUtil`, `ColorFade` | UI | **`PORTADO`** | `mc-client::gui::elements` |
| `ui.mainmenu.LunarClientLogoElement` | Animated 8-frame twinkling Lunar/CB logo (128 px variant) with an optional shadow. | CB: `FloatFade`, `MinMaxFade`, `RenderUtil`. MC: `ResourceLocation`. GL11 | UI | `Not started` | `mc-ui::mainmenu` |
| `ui.mainmenu.LunarNetworkLogoElement` | Same animated logo treatment for the network branding variant. | CB: `FloatFade`, `MinMaxFade`, `RenderUtil`. MC: `ResourceLocation`. GL11 | UI | `Not started` | `mc-ui::mainmenu` |
| `ui.mainmenu.buttons.MainMenuAccountButton` | Vanilla-style `GuiButton` showing a Mojang account, with async login via `YggdrasilUserAuthentication`. | CB: `CheatBreaker`, `RenderUtil`. Gson. Ext: `com.mojang.authlib`. MC: `Minecraft`, `ISound`, `PositionedSoundRecord`, `FontRenderer`, `Gui`, `GuiButton`, `ResourceLocation`, `Session`. GL11 | UI, Auth | `Not started` | `mc-ui::mainmenu` |
| `ui.mainmenu.buttons.MainMenuButton` | Styled `GuiButton` replacement for menu actions. | CB: `CheatBreaker`. MC: `FontRenderer`, `Gui`, `GuiButton`, `Minecraft`. GL11 | UI | `Not started` | `mc-ui::mainmenu` |
| `ui.mainmenu.buttons.CB2018OldMenuButton` | Retro 2018-style menu button. | CB: `MinMaxFade`, `AbstractElement`, `ColorFade`. MC: `Gui` | UI | `Not started` | `mc-ui::mainmenu` |
| `ui.mainmenu.buttons/ChangeLogButton` | One changelog entry button; wraps the description with `WordWrap`. | CB: `CheatBreaker`, `ColorFade`, `AbstractElement`, `ChangelogDetailMenu`, `WordWrap`. MC: `PositionedSoundRecord`, `Gui`, `EnumChatFormatting`, `ResourceLocation` | UI | `Not started` | `mc-ui::mainmenu` |
| `ui.mainmenu.buttons.MainMenuCosmeticsMenu` | Cosmetics browser built directly on vanilla `GuiMainMenu` (legacy path). | CB: `CheatBreaker`, `WSPacketCosmetics`, `CosmeticElement`, `RenderUtil`, `Cosmetic`. MC: `Minecraft`, `PositionedSoundRecord`, `GuiMainMenu`, `ResourceLocation`. GL11 | UI, Cosmetic | `Not started` | `mc-ui::mainmenu` |
| `ui.mainmenu.element.IconButtonElement` | Icon button (optionally with a label) used in the menu chrome. | CB: `CheatBreaker`, `AbstractElement`, `RenderUtil`, `ColorFade`. MC: `ResourceLocation`. GL11 | UI | **`PORTADO`** | `mc-client::gui::elements` |
| `ui.mainmenu.element.TextButtonElement` | Plain text button. | CB: `CheatBreaker`, `AbstractElement`, `ColorFade` | UI | **`PORTADO`** | `mc-client::gui::elements` |
| `ui.mainmenu.element.TextWithShadowButton` | Text button with a drop shadow; word-wraps long strings via `WordWrap`. | CB: `CheatBreaker`, `ColorFade`, `AbstractElement`, `WordWrap` | UI | **`PORTADO`** | `mc-client::gui::elements` |
| `ui.mainmenu.menus.MainMenu` | The default CB main menu: animated outer/inner logo, SINGLEPLAYER / MULTIPLAYER / RETRIEVE SOURCE CODE buttons. | CB: `CheatBreaker`, `CosineFade`, `MinMaxFade`, `GradientTextButton`, `MainMenuBase`, `RenderUtil`. MC: `PositionedSoundRecord`, `Gui`, `GuiMultiplayer`, `GuiSelectWorld`, `ResourceLocation`. GL11. JDK `Swing`, `Desktop`, `URI` | UI | **`PORTADO`** | `mc-client::gui::cb_menu` |
| `ui.mainmenu.menus.VanillaMenu` | Reimplementation of the vanilla main menu inside the CB shell (panorama, realms, demo world, splash text). Implements `GuiYesNoCallback`. | CB: `CheatBreaker`, `MainMenuBase`, `RenderUtil`. MC: `Minecraft`, `net.minecraft.client.gui.*`, `OpenGlHelper`, `Tessellator`, `DynamicTexture`, `I18n`, `RealmsBridge`, `EnumChatFormatting`, `MathHelper`, `ResourceLocation`, `DemoWorldServer`, `ISaveFormat`, `WorldInfo`. Ext: `commons-io`, Log4j. GL11, `GLContext`, GLU `Project` | UI | **`PENDENTE`** — opens the configured CB menu instead | — |
| `ui.mainmenu.menus.CBOldMenu` | Legacy CB menu rendering on top of `GuiMainMenu`. | CB: `MainMenuBase`, `RenderUtil`. MC: `Minecraft`, `Gui`, `GuiMainMenu`, `Tessellator`, `ResourceLocation`. GL11 | UI | **`PENDENTE`** | — |
| `ui.mainmenu.menus.BuildMenu` | Shows build metadata (git branch/commit, build version) with a back button. | CB: `CheatBreaker`, `GradientTextButton`, `MainMenuBase`, `WordWrap`. MC: `Minecraft`, `PositionedSoundRecord`, `Gui`, `Config`, `ResourceLocation` | UI | `Not started` | `mc-ui::mainmenu` |
| `ui.mainmenu.menus.ChangelogMenu` | Changelog index parsed from a remote/local `JsonObject`. | CB: `CheatBreaker`, `ScrollableElement`, `GradientTextButton`, `MainMenuBase`, `ChangeLogButton`, `RenderUtil`. Gson, Guava. MC: `Minecraft`, `PositionedSoundRecord`, `Gui`, `ResourceLocation`. GL11. Lombok | UI, Net | `Not started` | `mc-ui::mainmenu` |
| `ui.mainmenu.menus.ChangelogDetailMenu` | One changelog entry's full text, word-wrapped. | CB: `CheatBreaker`, `ScrollableElement`, `GradientTextButton`, `MainMenuBase`, `RenderUtil`, `WordWrap`. MC: `Minecraft`, `PositionedSoundRecord`, `Gui`, `EnumChatFormatting`, `ResourceLocation`. GL11 | UI | `Not started` | `mc-ui::mainmenu` |
| `ui.mainmenu.menus.ConfidentialBuildNoticeMenu` | Scrollable confidential-build notice that must be acknowledged. | CB: `CheatBreaker`, `ScrollableElement`, `GradientTextButton`, `MainMenuBase`, `RenderUtil`, `WordWrap`. MC: `Minecraft`, `PositionedSoundRecord`, `Gui`, `ResourceLocation`. GL11 | UI | `Not started` | `mc-ui::mainmenu` |
| `ui.mainmenu.menus.GuiCreditsMenu` | Scrolling credits screen. | MC: `Gui`, `GuiScreen`, `Tessellator`, `ResourceLocation`. Ext: `commons-io`, Log4j. GL11 | UI | `Not started` | `mc-ui::mainmenu` |
| `ui.mainmenu.cosmetics.GuiCosmetics` | Cosmetics management screen (cape/wings selection) built on `MainMenuBase`. | CB: `CheatBreaker`, `Cosmetic`, `CosmeticElement`, `GradientTextButton`, `MainMenu`, `MainMenuBase`, `RenderUtil`. MC: `Minecraft`, `PositionedSoundRecord`, `Gui`, `EnumChatFormatting`, `ResourceLocation`. GL11 | UI, Cosmetic | `Not started` | `mc-ui::mainmenu` |
| `ui.mainmenu.cosmetics.element.CosmeticElement` | One cosmetic tile with a preview texture and an equip toggle. | CB: `CheatBreaker`, `AbstractModulesGuiElement`, `RenderUtil`, `Cosmetic`. MC: `Minecraft`, `PositionedSoundRecord`, `Gui`, `ResourceLocation`. GL11 | UI, Cosmetic | `Not started` | `mc-ui::mainmenu` |

### 10.11 Emote wheel — `ui/cosmetic` (4)

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `ui.cosmetic.WheelGUI` | Abstract radial-menu `GuiScreen`: up to 8 `IconButton`s arranged as `WheelElement`s, selected by mouse direction while a key is held. | CB: `RenderUtil`. Guava `Preconditions`. MC: `Minecraft`, `GuiScreen`, `ScaledResolution`. LWJGL `Keyboard`, `Mouse`, GL11 | UI, Cosmetic | `Not started` | `mc-ui::wheel` |
| `ui.cosmetic.EmoteGUI` | Concrete emote radial menu; populated from `EmoteManager.getEmotes()`. Does not pause the game. | CB: `CheatBreaker`, `Emote` | UI, Cosmetic | `Not started` | `mc-ui::wheel` |
| `ui.cosmetic.WheelElement` | One wedge of the radial menu: angular position, icon and a `ColorFade` highlight. | CB: `CheatBreaker`, `AbstractElement`, `RenderUtil`, `ColorFade`. MC: `ScaledResolution`. GL11 | UI, Cosmetic | `Not started` | `mc-ui::wheel` |
| `ui.cosmetic.IconButton` | Value object for a radial-menu entry: target object, label text, icon. | MC: `ResourceLocation`. Lombok | UI, Cosmetic | `Not started` | `mc-ui::wheel` |

### 10.12 Warning screens (2)

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `ui.warning.CompetitiveGameWarningGui` | Full-screen notice shown when the server declares `COMPETITIVE_GAMEMODE`; must be acknowledged before play. | CB: `CheatBreaker`, `AbstractGui`, `ColorFade`, `GradientTextButton`, `VanillaMenu`. MC: `PositionedSoundRecord`, `GuiScreen`, `ResourceLocation` | UI, Net | `Not started` | `mc-ui::warning` |
| `ui.warning.UnsafeServerWarningGUI` | Blocks or warns before connecting to a server on the unsafe list (`UnsafeServerAction.BLOCK` prevents connecting). | CB: `RenderUtil`, `WordWrap`. MC: `Minecraft`, `PositionedSoundRecord`, `GuiScreen`, `GuiConnecting`, `ServerData`, `EnumChatFormatting`, `ResourceLocation`. GL11 | UI, Net | **`PORTADO`** | `mc-client::gui::multiplayer` |

### 10.13 Render helpers — `ui/util` (2) and `ui/util/font` (3)

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `ui.util.RenderUtil` | 15 static GL drawing primitives: `drawRoundedRect`, `drawCircle`, `drawCircleWithOutLine`, `drawRadial`, `drawHorizontalLine`, `drawVerticalLine`, `drawRectWithOutline`, `drawGradientRectWithOutline`, `drawRectWithShadow`, `renderIcon` (3 overloads), `drawTexturedModalRect`, scissor-box helpers. Source carries a `//TODO: Finish mapping this class` comment. | MC: `Minecraft`, `Gui`, `ScaledResolution`, `Tessellator`, `ResourceLocation`. GL11 | Render, UI, HUD | **`PENDENTE`** (parcial) — 8 of 15 primitives (icons, lines, outlined/gradient/rounded rects) | `mc-client::gui::render_util` |
| `ui.util.HudUtil` | 12 static HUD drawing helpers: `drawContinuousTexturedBox` (4 overloads), `drawTexturedModalRect`, `renderItemOverlayIntoGUI` (2 overloads), `renderQuad`, `countInInventory` (2 overloads), `getColorCode` (2 overloads). | MC: `Minecraft`, `FontRenderer`, `OpenGlHelper`, `Tessellator`, `EntityPlayer`, `Items`, `Item`, `ItemStack`, `ResourceLocation`. GL11 | Render, HUD | `Not started` | `mc-render::hud` |
| `ui.util.font.CBFont` | Custom TTF font atlas. Loads a `ResourceLocation` TTF (falling back to Arial), rasterises all 256 code points into a 1048×1048 `BufferedImage` with anti-aliasing and fractional metrics, and uploads it as a `DynamicTexture`. Holds the `CharData[256]` glyph metrics. | MC: `Minecraft`, `DynamicTexture`, `ResourceLocation`. GL11. JDK `java.awt.Font`, `FontMetrics`, `Graphics2D`, `BufferedImage` | Render, UI | **`PORTADO`** | `mc-render::cbfont` |
| `ui.util.font.CBFontRenderer` | Draws with a `CBFont`: plain/centered/shadowed string variants, colour-code parsing (`§0-9a-fklnor`), and separate bold / italic / bold-italic atlases built in the constructor. Reports a loading-screen phase on construction. | CB: `CBFont`, `CharData`. MC: `Minecraft`, `DynamicTexture`, `EnumChatFormatting`, `ResourceLocation`. GL11 | Render, UI | **`PORTADO`** | `mc-render::cbfont` |
| `ui.util.font.CharData` | Per-glyph metrics: `width`, `height`, `storedX`, `storedY`, back-reference to the owning `CBFont`. | CB: `CBFont` | Render, UI | **`PORTADO`** | `mc-render::cbfont` |

---

## 11. Utility (38 classes outside `util/font`)

Sub-package counts: root 5, `chat` 2, `data` 3, `discord` 1, `friend` 3, `manager` 2,
`render/hologram` 1, `render/serverlist` 2, `render/teammates` 1, `render/title` 3,
`render/wordwrap` 4, `render/worldborder` 2, `sessionserver` 1, `thread` 4,
`voicechat` 4.

### 11.1 Root utilities (5)

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `util.GlStateManager` | Minimal static GL state tracker (colour, shade model, blend function, blend state) that avoids redundant GL calls. This is CheatBreaker's own class, **not** `net.minecraft.src.GlStateManager`. | MC: `OpenGlHelper`. GL11 | Render | `Not started` | `mc-render::state` |
| `util.MessageUtils` | Posts a "(CB) <user> has been CheatBreaker banned." line to the chat GUI. | MC: `Minecraft`, `ChatComponentText` | Chat, Net | `Not started` | `mc-cheatbreaker::util::chat` |
| `util.ClientCredits` | Holds a hard-coded `Set<UUID>` of credited users; `sendCredits()` prints them to chat. Prints "You are using TellinqBreaker!" on every check. | Guava `Sets`. MC: `Minecraft`, `ChatComponentText`, `EnumChatFormatting` | Misc | `Not started` | `mc-cheatbreaker::util::credits` |
| `util.CBDebugOutput` | Hard-coded `Set<UUID>` of users allowed debug output. Comment notes it "will eventually be replaced with a permission from the Player Asset Server". | Guava `Sets` | Debug | `Not started` | `mc-cheatbreaker::util::debug` |
| `util.LunarClientJsonThing` | Gson `JsonSerializer`/`JsonDeserializer` pair for `ServerStatusResponse`, used to render the server-list MOTD. | Gson. MC: `ServerStatusResponse`, `IChatComponent`, `JsonUtils` | Net, UI | `Not started` | `mc-cheatbreaker::util::json` |

### 11.2 Chat (2)

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `util.chat.ChatHandler` | Posts a "branded" chat component (rendered with the CB badge) to the chat GUI. | MC: `Minecraft`, `ChatComponentText` | Chat | `Not started` | `mc-cheatbreaker::util::chat` |
| `util.chat.ChatLineWrapper` | `ChatLine` subclass used by `ModuleChat` to wrap and re-render vanilla chat lines with custom styling. `of(ChatLine)` converts a vanilla line. | MC: `ChatLine`, `IChatComponent`. Lombok | Chat, HUD | `Not started` | `mc-cheatbreaker::hud::chat` |

### 11.3 Data (3)

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `util.data.DataUtil` | `getHWID()` — MD5 of `COMPUTERNAME` + `user.name` + `PROCESSOR_IDENTIFIER` + `PROCESSOR_LEVEL`. Hex encoding is written with deliberately obfuscated constant arithmetic. | CB: `CheatBreaker`. JDK `MessageDigest` | Auth, Net | `Not started` | `mc-cheatbreaker::util::data` |
| `util.data.DataTransformer` | Hex → binary → ASCII conversion via a static `Map<Character,String>` nibble table. | JDK `Map` | Misc | `Not started` | `mc-cheatbreaker::util::data` |
| `util.data.JSONReader` | Synchronous HTTP GET returning a parsed `JSONObject` (org.json). | Ext: `org.json`. JDK `HttpURLConnection` | Net | `Not started` | `mc-cheatbreaker::util::data` |

### 11.4 Discord (1)

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `util.discord.DiscordRPCHandler` | Resolves the current server to a display name / large-image key by fetching `https://servermappings.lunarclientcdn.com/servers.json`. Returns "Singleplayer" or "In Menus" for those states, and marks servers on the unsafe list. | CB: `CheatBreaker`. Gson. MC: `Minecraft` | Net, Presence | `Not started` | `mc-cheatbreaker::util::discord` |

### 11.5 Friends (3)

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `util.friend.Friend` | Friend value object: player id, name, status string, server, online flag, `offlineSince` timestamp, and an `Status` enum (`ONLINE`, `AWAY`, `BUSY`, `OFFLINE`) with a per-status colour. Built via a Lombok-generated `FriendBuilder`. | MC: `EnumChatFormatting` | Friends, Net | `Not started` | `mc-cheatbreaker::friends::model` |
| `util.friend.FriendRequest` | Incoming friend request value object. | Lombok | Friends, Net | `Not started` | `mc-cheatbreaker::friends::model` |
| `util.friend.FriendsManager` | In-memory friend store: friends map, friend-request map, and read/unread/outgoing message history keyed by player id. Timestamps messages as `HH:mm:ss`. | MC: `EnumChatFormatting`, `Minecraft`. JDK `java.time` | Friends, Net, UI | `Not started` | `mc-cheatbreaker::friends::manager` |

### 11.6 Diagnostics (2)

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `util.manager.CBCrashHandler` | `@Deprecated`. Attaches a CB section to a `CrashReport`, and can copy a crash id to the system clipboard. | CB: `CheatBreaker`, `AbstractModule`, `Setting`. MC: `Minecraft`, `GameSettings`, `CrashReport`, `CrashReportCategory`, `Config`, `HttpUtils`. JDK `Swing`, AWT clipboard | Debug, Net | `Not started` | `mc-cheatbreaker::util::diagnostics` |
| `util.manager.DebugInfoHandler` | `ReportThatBug(description)` — gathers game settings, module/setting state, JVM args from `RuntimeMXBean` and the client log, then uploads via OptiFine's `FileUploadThread`. Consumed by `HudLayoutEditorGui`'s bug-report button. | CB: `CheatBreaker`, `AbstractModule`, `Setting`. MC: `Minecraft`, `GameSettings`, `Config`, `FileUploadThread`, `IFileUploadListener`, `ChatComponentText`, `EnumChatFormatting`. JDK `ManagementFactory` | Debug, Net, UI | `Not started` | `mc-cheatbreaker::util::diagnostics` |

### 11.7 Render subsystems — titles, holograms, world borders, teammates, server list (9)

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `util.render.title.CBTitle` | One title/subtitle entry: message, `TitleType`, scale, display/fade-in/fade-out durations, with `isFading()` / `shouldDisplay()`. | — | Render, Net | `Not started` | `mc-render::title` |
| `util.render.title.TitleType` | Enum: `TITLE`, `SUBTITLE`. | — | Render | `Not started` | `mc-render::title` |
| `util.render.title.TitleManager` | Owns the active `CBTitle` list; draws them on `GuiDrawEvent` and ages them on `TickEvent`. Fed by `PacketTitle`. | CB: `GuiDrawEvent`, `TickEvent`. Guava `Lists`. MC: `Minecraft`. GL11 | Render, Net | `Not started` | `mc-render::title` |
| `util.render.hologram.Hologram` | A server-placed floating text hologram: UUID, world position, lines, and a static registry with `renderHologram()` drawing all of them through `RenderManager`. Fed by `PacketAddHologram` / `PacketUpdateHologram`. | MC: `Minecraft`, `FontRenderer`, `OpenGlHelper`, `Tessellator`, `RenderManager`. GL11 | Render, Net | `Not started` | `mc-render::hologram` |
| `util.render.worldborder.WorldBorder` | One CB world border: id, world, colour, and current/starting/target min & max corners (as `Vec2d`). Note the `com.sun.javafx.geom.Vec2d` import. | CB: `CheatBreaker`. `com.sun.javafx.geom.Vec2d`. MC: `Entity` | Render, Net | `Not started` | `mc-render::worldborder` |
| `util.render.worldborder.WorldBorderManager` | Owns the border list; renders the force-field wall on `RenderWorldEvent`, interpolates shrink/expand on `TickEvent`, and can block movement via `CollisionEvent`. Fed by the three `PacketWorldBorder*` packets. | CB: `CheatBreaker`, `CollisionEvent`, `RenderWorldEvent`, `TickEvent`. MC: `Minecraft`, `EntityClientPlayerMP`, `Tessellator`, `AxisAlignedBB`, `MathHelper`, `ResourceLocation`. GL11 | Render, Net, Physics | `Not started` | `mc-render::worldborder` |
| `util.render.teammates.CBTeammate` | One teammate marker: UUID, leader flag, world position, `lastMs` heartbeat. Fed by `PacketTeammates`. | MC: `Vec3`. Lombok | Render, Net | `Not started` | `mc-render::teammates` |
| `util.render.serverlist.ServerListEntryPinned` | Custom `IGuiListEntry` for the multiplayer server list: pinned-server styling, base64-decoded server icon, and the animated `LunarNetworkLogoElement` badge. | CB: `LunarNetworkLogoElement`, `RenderUtil`, `GlStateManager`. Guava `ThreadFactoryBuilder`. Netty `ByteBuf`, base64. MC: `Minecraft`, `Gui`, `GuiListExtended`, `GuiMultiplayer`, `ServerData`, `Tessellator`, `DynamicTexture`, `ITextureObject`, `EnumChatFormatting`, `ResourceLocation`. Ext: `commons-lang3`, Log4j. GL11 | UI, Net | `Not started` | `mc-render::serverlist` |
| `util.render.serverlist.UnsafeServerAction` | Enum: `WARN`, `BLOCK` — policy applied when connecting to a flagged server. | — | Net, UI | **`PORTADO`** | `mc-client::servers` |

### 11.8 Word wrap (4)

A general-purpose text wrapping utility (adapted from an Apache-style `WordWrap`).

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `util.render.wordwrap.WordWrap` | Fluent `from(...)` / `Builder` API (reader, classpath resource, `CharSequence`, `InputStream`, `File`) with `maxWidth`, `insertHyphens`, `breakWords`, a pluggable string-width function, and `wrap()` / `wrapTo(...)`. | Guava `Preconditions`. Ext: `commons-io` `CharSequenceReader`. JDK IO/NIO | UI, Render | `Not started` | `mc-render::text::wrap` |
| `util.render.wordwrap.LineConsumer` | Consumer interface receiving each wrapped line (plus a `IOException` signature). | JDK `IOException` | UI, Render | `Not started` | `mc-render::text::wrap` |
| `util.render.wordwrap.StringWrapHelper` | Package-private mutable `CharSequence` over a growable `char[]`, used as the wrap buffer. | JDK `Arrays` | UI, Render | `Not started` | `mc-render::text::wrap` |
| `util.render.wordwrap.CharSequenceConcatRightTrim` | Package-private `CharSequence` that concatenates two sequences and trims trailing whitespace from the join. | — | UI, Render | `Not started` | `mc-render::text::wrap` |

### 11.9 Session server (1)

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `util.sessionserver.SessionServer` | One Mojang service entry (name, URL) with a `StatusColor` (default `UNKNOWN`) updated by `ServerStatusThread`. | — | Net, UI | `Not started` | `mc-cheatbreaker::util::session` |

### 11.10 Threads (4)

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `util.thread.AliasesThread` | Fetches a player's known alias history from a remote JSON endpoint and feeds `AliasesElement`. | CB: `AliasesElement`. Gson. MC: `EnumChatFormatting`. JDK `java.time` | Friends, Net | `Not started` | `mc-cheatbreaker::threads` |
| `util.thread.CBAssestConnThread` | Sleeps 25 s then re-attempts the asset-server connection (reconnect backoff). | CB: `CheatBreaker` | Net | `Not started` | `mc-cheatbreaker::threads` |
| `util.thread.LoginThread` | Background Mojang login (`YggdrasilUserAuthentication`) that swaps the active `Session` on success and can play a sound. | Ext: `com.mojang.authlib`. MC: `Minecraft`, `Session`. Lombok | Auth | **`EQUIVALENTE`** — Yggdrasil is gone: the "Microsoft Sign-in" thread of `gui::login` signs in (device code, Xbox Live, XSTS, Minecraft services) and the session is swapped through `Action::SetSession`; no sound | `mc-client::gui::login`, `mc-client::auth` |
| `util.thread.ServerStatusThread` | Polls the Mojang status endpoint and updates each `SessionServer`'s status colour. Scheduled on a fixed rate by `CheatBreaker.initialize()`. | CB: `CheatBreaker`, `SessionServer`. Gson. MC: `Minecraft`, `EnumChatFormatting` | Net | `Not started` | `mc-cheatbreaker::threads` |

### 11.11 Voice chat (4)

| Class | Responsibility | Dependencies | Related | Status | Rust module |
|---|---|---|---|---|---|
| `util.voicechat.ModuleVoiceChat` | In-game voice HUD: renders speaking users' heads with a microphone icon, tracks push-to-talk / toggle state, and reports `talking`. Fed by `PacketVoiceChannelUpdate`. | CB: `CheatBreaker`, `GuiDrawEvent`, `TickEvent`, `RenderUtil`. MC: `Minecraft`, `ResourceLocation`. LWJGL `Keyboard`, `Mouse`, GL11 | Net, Audio, HUD | `Not started` | `mc-cheatbreaker::voice::hud` |
| `util.voicechat.VoiceChannel` | One voice channel: id, name, participant `VoiceUser` list and a listener list, with add/remove and membership tests. | Lombok | Net, Audio | `Not started` | `mc-cheatbreaker::voice::model` |
| `util.voicechat.VoiceUser` | One participant: UUID and name. | Lombok | Net, Audio | `Not started` | `mc-cheatbreaker::voice::model` |
| `util.voicechat.VoiceChatGui` | Full-screen voice settings: channel list, per-user mute (`PacketVoiceMute`), channel switch (`PacketVoiceChannelSwitch`). | CB: `CheatBreaker`, `PacketVoiceChannelSwitch`, `PacketVoiceMute`, `AbstractGui`, `GradientTextButton`, `RenderUtil`. Guava `Lists`. MC: `PositionedSoundRecord`, `Gui`, `ResourceLocation`. GL11 | Net, Audio, UI | `Not started` | `mc-cheatbreaker::voice::ui` |

---

## 12. `util/font` — shaded fastutil (79 classes)

**This package has nothing to do with fonts.** Despite the package name and the
obfuscated class names, it is a **shaded copy of the fastutil collection library**
(it.unimi.dsi.fastutil), relocated into `com.cheatbreaker.client.util.font` and
deobfuscated with placeholder names (`TestClass*`, `ITestClass*`, `AbstractTestClass*`,
`AbstractClassThree`) for the human-readable ones, and left as `IlI…`-style names for
the rest.

Evidence:

- `ITestClass` declares `public static final int[] lIIIIlIIllIIlIIlIIIlIIllI` holding
  the exact fastutil prime table (`3,3,3,3,3,3,3,3,3,3,5,5,5,5,5,5,7,7,7,7,7,7,7,7,7,7,7,13,…2147482951`) — this is `it.unimi.dsi.fastutil.Hash.PRIMES`.
- `ITestClassFour extends Map` and exposes `keySet()`/`values()`-shaped methods returning
  `ITestClassSeven`; `ITestClassSeven extends ITestClassEight extends ITestClassNine extends Iterable` — this is the `FastMap`/`FastCollection`/`FastIterable` interface chain.
- `ITestClassFive extends Iterator`, `llllllllllllIlIIIIIIIIlll extends ListIterator`,
  `lIlIIIIlIlIlllIlIIllIlIll extends Comparator`, `llIlIlIlIIlIIllIllIIlllIl extends Map.Entry`.
- `TestClassFive extends AbstractTestClassOne implements ITestClassFour` is
  `AbstractFastMap`; `TestClassFour extends TestClassFive implements ITestClass` is
  `FastMap` (hash map); `TestClassTwo extends TestClassFour` is a concrete subclass.
- `TestClassSeven` holds fastutil's `Hash` mix constants
  (`-1640531527`, `340573321`, `-7046029254386353131L`, `-1018231460777725123L`) and
  the MurmurHash3-style `mix` functions.
- Seven classes `extends RecursiveAction` (`IIIIlIllIIIIlllIlllIIIIII`, `IIIllIIlIIlIIIIIlIllIIIIl`,
  `IIlIIIlIIIIIlIllIlIIlllII`, `IIllIlIIIlllllIIllllIllll`, `IIllIlllIIlllllIllIIIllII`,
  `IlIlIIlIllllIllIIlIlIllII`, `llllIllIlllIIIlIIllIIIlII`, `llllIllllIlIIllIIIIIIIIll`,
  `lllllllIllIIlIlIlIllIIlII`) — fastutil's fork-join parallel sort actions.
- Three classes `implements Callable` (`lIlIllIlIllIlllIIIIllIlII`,
  `lIlllIIllIIIlIIlIIIIIIlIl`, `lllllllllIllllIIllIIlIIII`) — fastutil's `BigArrays`/`Arrays`
  async helpers.
- `lIIllIlIIlIIIIIlIIlIlIIll` has a `toString()` printing `"Segment [offset=…, length=…, level=…]"` — fastutil's `Arrays.Segment`.

**Portability note: this package is dead code.** A repo-wide search finds no reference
to `com.cheatbreaker.client.util.font` from anywhere outside the package itself — not
from `CheatBreaker`, not from `ui.util.font.CBFontRenderer`, not from Minecraft. The
actual font rendering lives in `ui/util/font/` (`CBFont`, `CBFontRenderer`, `CharData`),
which is a separate package.

**Recommendation: drop all 79 classes from the port** rather than translating them. If
any are later needed, use the `fastutil` crate or Rust's `std::collections`. They are
listed below as `Not started` (per the scope rule, they are not part of the excluded
anti-cheat set), but they should be the first candidates for deletion.

### 12.1 Named (human-renamed) classes — 21

| Class | Likely fastutil original | Status | Rust module |
|---|---|---|---|
| `util.font.ITestClass` | `Hash` — prime table and fill-factor constants | `Not started` | *(drop — use `std::collections`)* |
| `util.font.ITestClassTwo` | Fast map primitives interface (`put`/`get`/`containsKey`/`remove`/`size`/`clear`) | `Not started` | *(drop)* |
| `util.font.ITestClassThree` | `FastMap`-adjacent: adds `defaultReturnValue` get/set | `Not started` | *(drop)* |
| `util.font.ITestClassFour` | `FastMap extends Map, ITestClassThree` | `Not started` | *(drop)* |
| `util.font.ITestClassFive` | `FastIterator extends Iterator` | `Not started` | *(drop)* |
| `util.font.ITestClassSix` | Fast sorted-set interface (adds a descending iterator) | `Not started` | *(drop)* |
| `util.font.ITestClassSeven` | `FastCollection`-shaped set interface | `Not started` | *(drop)* |
| `util.font.ITestClassEight` | `FastCollection extends ITestClassNine, Collection` | `Not started` | *(drop)* |
| `util.font.ITestClassNine` | `FastIterable extends Iterable` | `Not started` | *(drop)* |
| `util.font.AbstractTestClassOne` | `AbstractFastMap` default-return-value holder | `Not started` | *(drop)* |
| `util.font.AbstractTestClassTwo` | `AbstractFastCollection extends AbstractCollection` | `Not started` | *(drop)* |
| `util.font.AbstractClassThree` | `AbstractFastSet` (equals/hashCode/iterator over a set) | `Not started` | *(drop)* |
| `util.font.TestClassFive` | `AbstractFastHashMap` | `Not started` | *(drop)* |
| `util.font.TestClassFour` | `FastHashMap` (502 lines — the largest named class) | `Not started` | *(drop)* |
| `util.font.TestClassTwo` | Concrete subclass of `FastHashMap` | `Not started` | *(drop)* |
| `util.font.TestClassThree` | Value object: string + int + boolean with equals/hashCode | `Not started` | *(drop)* |
| `util.font.TestClassTen` | `FastHashMap` entry-set view | `Not started` | *(drop)* |
| `util.font.TestClassEleven` | `FastHashSet` extending `AbstractFastSet` | `Not started` | *(drop)* |
| `util.font.TestClassOne` | GL display-list wrapper (bind texture + `glCallList` + `glDeleteLists`) — **the only non-collection class here**; appears to be a leftover from the real font renderer | `Not started` | *(drop)* |
| `util.font.TestClassSix` | Holder of a `List<TestClassOne>` plus a float/long/boolean (display-list batch) | `Not started` | *(drop)* |
| `util.font.TestClassSeven` | `Hash` — MurmurHash3 mix constants and functions | `Not started` | *(drop)* |

### 12.2 Obfuscated-named classes — 58

Identified by superclass/interface. The two largest are generic array helpers.

| Class | Lines | Supertype / role | Status |
|---|---|---|---|
| `util.font.IlllIlIllIlllIlIIlIlllIll` | 1397 | Static `IntArrays` helper (grow, copy, fill, trim overloads) | `Not started` |
| `util.font.IlIIlIlIlIIlllIIIllIIIlII` | 784 | Static `ObjectArrays` helper (grow, copy, fill, trim, parallel sort support) | `Not started` |
| `util.font.IIlIIlIIlIlIllIIIIlIIIIIl` | 360 | `FastArrayList` (extends the abstract list, `Serializable`) | `Not started` |
| `util.font.lIIllIIlIIIIIllIlIIllIIIl` | 347 | Abstract fast list base | `Not started` |
| `util.font.lIIlIIlllIIlIIlIIIlIIIIII` | 231 | `Arrays` — bounds-check helpers and `MAX_ARRAY_SIZE` | `Not started` |
| `util.font.lIllIlllllIlIlIIllIIIllII` | 155 | Concrete fast list, `Serializable` | `Not started` |
| `util.font.lIIIIlIlIllIIIIIIIlIlIIIl` | 141 | `Iterators` static factory (singleton/array iterators) | `Not started` |
| `util.font.lIlllIIllIIIlIIlIIIIIIlIl` | 121 | `Callable` helper | `Not started` |
| `util.font.llIllIIllIllIIlIIIIllIIII` | 107 | Fast iterator base class | `Not started` |
| `util.font.lIlIllIlIllIlllIIIIllIlII` | 98 | `Callable` helper | `Not started` |
| `util.font.lllllllllIllllIIllIIlIIII` | 90 | `Callable` helper | `Not started` |
| `util.font.llllIllIlllIIIlIIllIIIlII` | 86 | `RecursiveAction` — parallel sort/merge | `Not started` |
| `util.font.IlllIlIlIlIIIllIIllIlIIII` | 84 | Fast list iterator | `Not started` |
| `util.font.llIIlIlIIIlIlIIlIllllIllI` | 81 | Fast list iterator | `Not started` |
| `util.font.IIlIllllIllllllIIllIllIIl` | 81 | Fast list iterator | `Not started` |
| `util.font.IIIllIIlIIlIIIIIlIllIIIIl` | 76 | `RecursiveAction` — parallel sort | `Not started` |
| `util.font.IIIIlIllIIIIlllIlllIIIIII` | 76 | `RecursiveAction` — dual-pivot object-array sort | `Not started` |
| `util.font.IIllIlIIIlllllIIllllIllll` | 74 | `RecursiveAction` — parallel sort | `Not started` |
| `util.font.IIIlIllIIIlIIIIIIIIIIIlII` | 74 | Fast array-based list iterator | `Not started` |
| `util.font.llllIllllIlIIllIIIIIIIIll` | 73 | `RecursiveAction` — parallel sort | `Not started` |
| `util.font.IlIlIIlIllllIllIIlIlIllII` | 73 | `RecursiveAction` — parallel sort | `Not started` |
| `util.font.IIllIlllIIlllllIllIIIllII` | 73 | `RecursiveAction` — parallel sort | `Not started` |
| `util.font.lllllllIllIIlIlIlIllIIlII` | 71 | `RecursiveAction` — parallel sort | `Not started` |
| `util.font.IIlIIIlIIIIIlIllIlIIlllII` | 71 | `RecursiveAction` — parallel sort | `Not started` |
| `util.font.lllIlIllllllIIIIlIIIIIllI` | 61 | Fast iterator | `Not started` |
| `util.font.IlIlllIlIIIllIIIlIIllllIl` | 61 | Empty/immutable fast list, `Serializable` | `Not started` |
| `util.font.lIlllIllIlllIlllIlIIIlIIl` | 59 | Fast sorted-collection interface | `Not started` |
| `util.font.IIIlIIlllIlIIlIIIllIIlIII` | 56 | Fast list iterator | `Not started` |
| `util.font.IllIIIlIIIllIIIlIIIllIIll` | 51 | `Map.Entry` implementation | `Not started` |
| `util.font.IIIIllIIIlllIlIIllIIlllll` | 50 | Singleton fast list iterator | `Not started` |
| `util.font.llIIIIlIlIlIlllIIIlllllIl` | 47 | `FastHashSet` extending `AbstractClassThree` | `Not started` |
| `util.font.IIIlIIIlIIlIIIIlIlIllIlIl` | 38 | Fast array-based list iterator | `Not started` |
| `util.font.lllIIIIIlIIIIIIIIlllIIIII` | 37 | Abstract fast collection | `Not started` |
| `util.font.IlIlIllIIllllIlllIlllIlII` | 37 | Abstract fast collection | `Not started` |
| `util.font.IllIlIIIIIlIlllllIllIllII` | 35 | Empty fast collection, `Serializable` | `Not started` |
| `util.font.IlllllIlIIIIllIIIlIlIlIII` | 34 | Empty fast iterator, `Serializable` | `Not started` |
| `util.font.IlIlIIlIIlllIlIlllIIlIIII` | 32 | Fast iterator | `Not started` |
| `util.font.llIlIIIlIIIlIIIIllllIlIII` | 29 | Abstract fast iterator | `Not started` |
| `util.font.IIIlIIlllllIllIIllIllllIl` | 27 | Fast iterator | `Not started` |
| `util.font.IlIlIIIIIIIlIIllIIIIllIII` | 26 | Fast iterator | `Not started` |
| `util.font.IIIlIllllllllIllIlIlIIIII` | 25 | Fast iterator | `Not started` |
| `util.font.llIIIlllIIlllIllllIlIllIl` | 22 | Fast iterator | `Not started` |
| `util.font.lllllIlIIllIllIIIIllIIlIl` | 21 | Abstract fast iterator base (`implements ITestClassFive`) | `Not started` |
| `util.font.llllIIIllIlIIIIIllIlllllI` | 19 | Fast iterator | `Not started` |
| `util.font.IIlllIllllllIlIIllIIlllII` | 17 | Abstract fast list iterator | `Not started` |
| `util.font.lllllIlIlIlIllIIlllIIIIll` | 16 | Fast iterator | `Not started` |
| `util.font.IlIIllllIIllllIIllIIlIIlI` | 16 | Fast iterator | `Not started` |
| `util.font.IllIlIllllllIIIIIllIllIlI` | 15 | Abstract fast list iterator base | `Not started` |
| `util.font.lIIllIlIIlIIIIIlIIlIlIIll` | 17 | `Arrays.Segment` (offset/length/level) | `Not started` |
| `util.font.lIlIIIIlIlIlllIlIIllIlIll` | 9 | `Comparator` | `Not started` |
| `util.font.llllllllllllIlIIIIIIIIlll` | 8 | `ListIterator` interface | `Not started` |
| `util.font.IllIIIlIIllIllIlIlllIllIl` | 10 | `Iterator` interface | `Not started` |
| `util.font.lllIIIIIIllIlllIlIIlIlIll` | 7 | Hash/equality strategy interface | `Not started` |
| `util.font.llIlIIllIIlIIIllIlIIIllII` | 13 | Fast stack/deque interface | `Not started` |
| `util.font.llIlIlIlIIlIIllIllIIlllIl` | 7 | `Map.Entry` interface | `Not started` |
| `util.font.llIIIIlllIIIIIIIllIllllll` | 7 | Fast list-iterator interface | `Not started` |
| `util.font.IIllIIIIlllllIllIIllIllIl` | 5 | `void (int, int)` callback interface | `Not started` |
| `util.font.IlllIlllIlIlIllIIlIIIIlIl` | 5 | **Empty class body** (`class X {}`) — no members | `Not started` |

---

## 13. Cross-cutting notes for the port

1. **Two UI hierarchies, not one.** `ui.mainmenu.AbstractElement` (menu/overlay) and
   `ui.element.AbstractModulesGuiElement` (module settings) do not share a base class.
   Do not attempt to unify them during the port; they have different lifecycle methods
   and different coordinate conventions.

2. **`Setting.getType()` uses runtime class inspection.** A Rust port should replace
   this with an explicit typed enum stored on the setting, and migrate the config file
   format accordingly.

3. **Config is line-oriented `key=value`, not JSON.** `ConfigManager` writes
   `settingName=value` with `keycode:` / `mouse:` suffixes. A serde-based port will need
   a compatibility reader or a deliberate format break.

4. **Three things are dead code today** and can be dropped outright:
   `util/font/**` (79 classes, §12), `InfiniteDabEmote` (not in the emote registry),
   `WSPacketClientSyncThread` (never constructed). `WSPacketUserConnect` is
   `@Deprecated` and unregistered.

5. **`XRayOptionsElement` becomes dead once staff mods are removed.** Its only call
   site is `ModuleListElement` gated on `staffModuleXray`.

6. **Six classes reference the excluded staff package** (§1.3). `ModuleManager`,
   `ConfigManager`, `CBNetHandler`, `HudLayoutEditorGui` and `ModuleListElement` are all
   otherwise in scope, so those references must be stubbed rather than the classes
   dropped. `PacketStaffModState` (id 12) is in scope but has no consumer left.

7. **External dependencies that must exist first**: LWJGL 2.9.4 (GL11, input), Netty
   4.0.10 (ByteBuf, channel handlers), Lombok (pervasive `@Getter`/`@AllArgsConstructor`
   — no Rust equivalent, must be hand-written), Guava (`BiMap`, `ImmutableList`,
   `Preconditions`), Gson, `javazoom.jl` (MP3), `org.java_websocket`, Discord IPC,
   `com.mojang.authlib`, OptiFine `Config`/`HttpUtils`, ShadersMod, VoxelMap.

8. **A JVM agent supplies the natives behind `network.messages.Message`** and
   `network.agent.AgentResources`. These have no source in this tree and no meaningful
   Rust counterpart; that subsystem (`Message`, `AgentResources`, the two annotations,
   `CBChannelInboundHandlerAdap`, `CBOutboundChannel`, `CBPingInboundHandler`) is
   effectively unportable as written and should be re-designed or dropped.
