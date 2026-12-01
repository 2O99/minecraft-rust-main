# TODO

Ordered by priority. Items are specific enough to start without further
investigation. What works today, by category, is in
[COMPATIBILITY.md](COMPATIBILITY.md#status-checklist).

---

## Done

### Terrain in one buffer and one call (2026-12-01)

- [x] **Chunk arena** (`mc-render::chunk_arena`): every chunk mesh is a
      range of two shared buffers instead of two buffers of its own, so an
      upload creates no buffer and the terrain binds its buffers once a pass.
- [x] **One indirect call a pass** (`multi_draw_indexed_indirect`) where the
      device has `MULTI_DRAW_INDIRECT` and `INDIRECT_FIRST_INSTANCE`;
      `MCRS_NO_MULTI_DRAW=1` draws them one by one.
- [x] **Sections out of view** are left out, as `clipRenderersByFrustum` does
      with vanilla's 16-block render chunks (`ChunkMesh::sections`).
- [x] The installed client is `client\javaw.exe` on Windows, the process name
      ExitLag looks for.

Captures of `creativetest` from four angles are identical to before, pixel for
pixel (lavapipe).

### Frame time in a fight, again (2026-12-01)

Measured with `render::fight_bench` (an ignored test: two players in
enchanted diamond armour with Sharpness swords, hurt, among crit sparks,
drawn into a `Tess` and recorded on a lavapipe device; `cargo test
--release -p mc-client --lib fight_bench -- --ignored --nocapture`,
`MCRS_FIGHT_RECORD=1` to also upload and record, `MCRS_FIGHT_PLAYERS=n`).
The scene went from ~54 to ~38 µs a frame, the whole frame's part from
~165 to ~130 µs (cloud CPU, noisy).

- [x] **A biped is built once**: `ModelBiped::with_texture` copies a model
      made the first time (each player needed five a frame, with 45
      allocations), and a part's boxes sit inline (`SmallVec`).
- [x] **Armor textures** are named without `format!`; a player's cosmetics
      key is only worked out while shared cosmetics are known.
- [x] **Lightmap colours** are cached per `(block, sky)` pair for the
      frame's settings (each particle asked for four).
- [x] **`TessRenderer::record`** sets a pipeline or texture only when it
      changes.

### Frame time in a fight (2026-11-18)

Measured with a sampling profiler on the game thread in a 1v1 with
enchanted diamond gear and splash potions on the lobby map (1280×720,
local test server, two bots): 1990 fps before, 2900 after; the reference
Java client 2150 in the same scene.

- [x] **The loop polls** (`ControlFlow::Poll`, frames from `about_to_wait`)
      instead of a `RedrawWindow` and a `WM_PAINT` through `DefWindowProc`
      every frame; a minimised window keeps ticking without drawing.
- [x] **One render pass** for the sky, clouds, terrain, entities, hand
      and HUD (they had about ten, each two command buffers in wgpu); the
      hand's depth clear is a triangle at the far plane; the Tess vertices
      go up in one write.
- [x] **Chests** are frustum-culled (OptiFine) and their models built once.
- [x] **No per-frame growth**: Tess and DrawList vectors come from a pool;
      text is measured and drawn without collecting its chars; OptiFine
      options and key codes are read without allocating.

### Perspective, Pack Tweaks, Hit Color, Crosshair, resource packs and CPU profiles (2026-11-18)

The pass is audited against the Java source in
[JAVA_PARITY_AUDIT.md](JAVA_PARITY_AUDIT.md), which also lists the
CheatBreaker modules still missing.

- [x] **HitFix** — the network queue is drained before each tick and once
      after the tick loop, as `Minecraft.runGameLoop` does with "Improved
      hit registration" on (`a_drain_between_ticks_handles_what_came_in`).
      HitFix-Mod's `REGISTER` handshake is not sent; the audit says why.
- [x] **Perspective** — CheatBreaker's Perspective module: Drag to Look
      (hold or toggle, its own view, pitch lock, inverted axes), Back and
      Front look, screen and hand bobbing apart with intensities and
      "only while sprinting", the hurt camera and its intensity, Static
      Swiftness, the Aiming Multiplier on bow zoom; keys in Controls.
- [x] **Smooth camera** (`key.smoothCamera`, vanilla's `MouseFilter`), bow
      zoom in `getFOVMultiplier`, billboards in F5's front view.
- [x] **Vignette** — OptiFine's Vignette option (Default / Fast / Fancy)
      and Pack Tweaks' vignette (Vanilla, Static, Amplified; opacity,
      minimum, maximum, multiplier). It stays one full-screen quad.
- [x] **Pack Tweaks** as a module: Clear Glass, first-person fire,
      fire on entities, the pumpkin overlay, the transparent inventory,
      container tooltips, dropped items facing the camera.
      Colored String is a setting only (no `renderBlockTripWire`).
- [x] **Hit Color** and **Crosshair** modules.
- [x] **Resource packs without freezes** — the pack list is read on its own
      thread, which also watches the folder (Java's one-second watcher);
      ZIPs are read by seeking to the central directory and the two entries
      wanted, their metadata cached by path, length and modification
      time; icons decoded on that thread (at most 256 px) and uploaded
      within 2 ms a frame, the default icon shown until then. 220 packs of
      1 MiB: 18.9 ms cold, 0.5 ms from the cache, against 164 ms read
      twice whole before (release, `many_packs_list_fast`, ignored by
      default).
- [x] **CPU profiles** (`cpu_profile`, `--cpuProfile`, the launcher's
      "CPU Optimization"): Automatic, AMD X3D, Intel hybrid, Default. On
      an Intel hybrid CPU the process runs on the P-cores and the chunk
      workers on the E-cores, one per E-core thread; on a Ryzen with two
      CCDs the process stays on the CCD with the largest L3; both raise
      the game thread above normal priority, lower the workers and turn
      power throttling off. Read back on this i5-14600KF (game thread on
      12 CPU Sets, 8 workers on the 8 E-cores). The frame rate with each
      profile is not measured yet, nor the X3D profile on an X3D CPU.
- [x] **Edition 2024**, clippy clean with `-D warnings`.

### Custom sky, animated textures, glint and fullscreen modes (2026-11-17)

- [x] **Custom sky** — OptiFine's `CustomSky` (`CustomSkyLayer`,
      `Blender`): the layers resource packs put in
      `mcpatcher/sky/world<N>/sky<M>.properties` (numbered from 1, up to
      the first gap), each a box 70 out cut from one texture (three
      across, two down), fading in and out by the time of day, turning
      with the sun about an axis of its own, with the weather, day-loop,
      biome and height conditions and their smoothed transition, and
      blended with the sky under it in `Blender`'s ways. They are drawn
      between the sunrise glow and the sun, and a world with any has no
      stars. OptiFine's Custom Sky option switches them, and every
      resource reload reads them again (`CustomSky.update`).
- [x] **Animated textures** — the `.mcmeta` `animation` section
      (`AnimationMetadataSectionSerializer`: frame times, frame lists, the
      errors that leave a texture out) played as
      `TextureMap.updateAnimations` plays it, on the block atlas (fire,
      water, lava, portals…) and on the item textures; the clock and the
      compass (`TextureClock`, `TextureCompass`); OptiFine's switches for
      each (`isTerrainAnimationActive`, `isItemAnimationActive`) and its
      custom animations (`TextureAnimations`,
      `mcpatcher/anim/*.properties`). Fire, water and lava had stood on
      their first frame.
- [x] **Enchantment glint** — CheatBreaker's Enchantment Glint module (on
      by default; switched off, nothing glints, since it replaced
      vanilla's code) with its four colours and its inventory options
      (Show Potion Color, Only / Exclude Potion Glint, Shiny Pots and its
      boundary): in slots, the hotbar and the HUD (`RenderItem.renderGlint`:
      two layers sliding and sheared, landing on the icon's pixels only),
      on a held item (`ItemRenderer`'s two `renderItemIn2D` passes), on a
      dropped item (Fancy graphics, every layer), on armour (the model's
      second pass) and on the inventory's player model. Watched in
      captures of a local fight with the FaZe pack: the hotbar's and the
      inventory's enchanted sword, armour, potion, book and golden apple
      (a plain sword beside them without), the bots' armour, the held
      sword and the inventory model's; dropped items not watched. With
      the module off, as a profile the Java client saved may have it,
      nothing glints in either client.
- [x] **Fullscreen display modes on Windows** — the mode is switched as
      LWJGL switches it (`WindowsDisplay.switchDisplayMode`:
      `ChangeDisplaySettings` asked for the size, depth and refresh rate
      only), into the desktop's mode and then OptiFine's Fullscreen Mode,
      and the window covers the screen in it; losing the focus gives the
      desktop its own mode back and regaining it takes the game's again
      (`appActivate`), as do leaving fullscreen and closing the game.
      winit's exclusive fullscreen had handed the driver a whole
      enumerated mode, its scaling and flags included, so a stretched
      resolution's GPU scaling and a fractional refresh rate's timing
      could be lost even with Fullscreen Mode on Default. Checked with the
      driver's dry run (`CDS_TEST`) of the desktop's and every listed
      mode; not yet watched on the real screen.

### The game in `.minecraft` (2026-11-17)

- [x] **The launcher plays in `.minecraft`** — the client's `--gameDir` is
      `%APPDATA%\.minecraft`, the folder Mojang's launcher and the Java
      client use, so the options, worlds, resource packs, servers and
      CheatBreaker profiles are the same in both clients; Mojang's asset
      index and objects are used where Mojang's launcher keeps them
      (`assets`, one copy for both) and the client's log is
      `logs\client.log` there. The launcher's own files stay in
      `%APPDATA%\.cheatbreaker-rs` (the client, the jar's resources with
      CheatBreaker's, `launcher.json`); the signed-in accounts move to the
      game folder the first time, unless it has its own. `--gameDir` picks
      another folder; a `--root` alone still holds both.
- [x] **The options files' charset** — `GameSettings`, OptiFine, ShadersMod
      and CheatBreaker's `ConfigManager` read and write `options.txt`,
      `optionsof.txt`, `optionsshaders.txt` and the profiles through
      `FileReader` / `FileWriter`: the platform's charset (`file.encoding`,
      on Windows the user locale's ANSI code page, windows-1252 for the
      Western locales; Mojang's launcher passes no `-Dfile.encoding`). The
      port does the same (`charset.rs`: windows-1252 as Java's `MS1252`,
      other code pages through Windows, `?` for what the charset lacks),
      and reads a file that is valid UTF-8 as UTF-8, so the files it wrote
      before still read right. Before, a `§` in a resource pack's name came
      out as `Â§` in the Java client, and a file the Java client wrote with
      one was not UTF-8, so the port fell back to the default options and
      wrote over `optionsshaders.txt`.

### CheatBreaker launcher (2026-11-17)

Not part of the Java client: the reference client was started by Mojang's
launcher (and CheatBreaker's), which put the jar, the libraries and the
asset index in place and passed the session on the command line (`Main`).
`mc-launcher` does the same for the native client.

- [x] **One file to send** — `tools/package-launcher.ps1` builds the
      client and the launcher in release with the C runtime linked in
      (`+crt-static`, so no Visual C++ redistributable is needed) and
      `cb-pack` appends the client and CheatBreaker's resources to the
      launcher: `dist\CheatBreaker Launcher.exe`. The resources carried
      are the reference tree's files that Mojang's 1.7.10 jar lacks or has
      with other contents (line endings aside); Mojang's own files are
      never carried.
- [x] **Install** the client and the jar's resources with CheatBreaker's
      over them into `%APPDATA%\.cheatbreaker-rs`, and Mojang's asset
      index and its objects into the game folder (`.minecraft`, see
      above). Mojang's files come from Mojang's servers, or are copied
      from the player's `.minecraft` when it has them, and every one is
      checked against Mojang's SHA-1;
      eight downloads at once, three tries per address. What is in place
      and right is left alone; Repair checks every file's contents. A
      running client is moved aside, not overwritten.
- [x] **Sign-in** with the client's own Microsoft sign-in (device code,
      Xbox Live, XSTS, the Minecraft profile, so an account without the
      game is refused), saved in `mc-client-accounts.json` as the active
      account, which the client plays as; the token renewed before the
      game starts, a refused renewal asks to sign in again.
- [x] **Start** — the client without a console window, its output in
      the game folder's `logs\client.log`; one that stops at once is
      reported with its exit
      code and last line. The launcher closes when the game opens, or
      stays (a setting).
- [x] **The window** — painted on the CPU (no GPU needed to install the
      game) with CheatBreaker's panorama, logo and fonts; Portuguese or
      English by the system's language; settings (close on start, the
      game folder, repair). The executable's icon is made from
      CheatBreaker's logo at build time.
- [x] **Client**: `--assetsDir` and `--assetIndex` (`Main`'s options),
      so the asset index need not be a `.minecraft`'s.
- [x] **Tried as sent** — the packaged file installed into an empty
      folder from a `.minecraft` (`--install --no-download`) in about 3 s,
      and a second run found nothing to do; the installed client opened
      CheatBreaker's menu. The window, run on a desktop of its own, matched
      its `--snapshot` picture pixel for pixel, and Settings, closing the
      dialog and closing the window worked with the mouse. Repair put back
      a damaged object and a deleted file; a deleted client came back on
      the next start.
- Not done: updating the launcher itself (a new file has to be sent) and
      code signing (Windows SmartScreen warns about an unsigned program).
      Not yet tried live: the downloads from Mojang and a signed-in start
      (see COMPATIBILITY).

### Chat, mouse and Clear Glass (2026-11-17)

- [x] **The mouse as LWJGL's** — on Windows the look follows the cursor's
      moves, the cursor clipped to the window, blank and put back in the
      middle (`WindowsMouse.handleMouseMoved`, `centerCursor`), so the
      pointer speed and "Enhance pointer precision" count as they do in
      the Java client; the device's raw counts are used only elsewhere.
      Opening a screen puts the cursor back in the middle
      (`ungrabMouseCursor`), so the inventory no longer opens where the
      cursor was left.
- [x] **Chat click and hover events** — `ClickEvent` / `HoverEvent` read
      from the components (only the actions chat allows); `GuiChat` runs
      them (Run Command, Suggest Command, Open URL with
      `GuiConfirmOpenLink`, Open File; shift writes the text) and draws
      Show Text hovers; the system clipboard (`getClipboardString` /
      `setClipboardString`) and the text fields' Ctrl+C / Ctrl+V / Ctrl+X.
- [x] **CheatBreaker's Chat mod** (`ModuleChat`, `drawCustomChat`) — on
      the HUD at its own anchor with its width, heights and text scale, or
      in vanilla's spot moved by "Chat Height Position"; backgrounds,
      text colour, opacity, shadow and stripped colours, Smooth Chat, the
      own-name highlight and ding, Unlimited Chat, Clear Chat on Relog,
      the input field's background, "Chat is hidden", the editor's
      preview. The chat now outlives the worlds and the player's respawn
      (`ingameGUI`), and the chat options' sliders wrap it again
      (`func_146245_b`).
- [x] **Pack Tweaks' Clear Glass** — the resource-pack button's choice is
      kept in the profile's `[Pack Tweaks]` section and the chunks are
      meshed again with glass (and, for "ALL", stained glass) left out.
- [x] **Fire on burning entities** — `Render.renderEntityOnFire`, drawn
      by `doRenderShadowAndFire` for every entity that `isBurning`
      (`canRenderOnFire`; never a falling block): the `fire_layer_0/1`
      layers facing the camera, unlit, with the burning entity lit full
      bright (`RenderManager`'s 15728880). Items, falling blocks and
      projectiles keep `DataWatcher` 0's burning flag as other players
      do, so a player hit with Fire Aspect and a flame arrow show their
      flames; an arrow hidden by "Hide Grounded Arrows" still burns
      (`cancelRendering` only skips `doRender`). Pack Tweaks' "Fire on
      Entities" turns the flames off while the mod is on.

### Frame rate and single-player smoothness (2026-11-17)

- [x] **Chunk work off the frame** — meshing on worker threads from
      copies of the 3×3 chunks around a column; terrain generation and
      population on their own threads, population on a copy of the 6×6
      chunks around the chunk, merged back three-way (see
      [COMPATIBILITY.md](COMPATIBILITY.md#known-divergences)); chunk
      sections shared copy-on-write, so a copy costs a reference per
      section; FxHash for the chunk maps every block read goes through. In
      a 1000-block flight at 40 blocks a second no population fell back to
      the game thread.
- [x] **Chunk saves on a writer thread** (`ThreadedFileIOBase`) — the NBT
      built on the game thread and queued, compressed and written on
      `chunk-io`; queued chunks read back from the queue; stopping waits
      for the queue. A save costs the game thread 42 µs on average (18 µs
      median) instead of 269 µs.
- [x] **Frustum culling** (`ClippingHelperImpl`,
      `RenderGlobal.clipRenderersByFrustum`) of the chunk columns.
- [x] **The frame on the GPU** — every pipeline a frame can need made at
      start-up in parallel, so the first use of a state no longer stalls a
      frame; the per-frame vertex data (Tessellator, GUI, chunk offsets)
      written into buffers kept between frames instead of a new buffer per
      draw. `WGPU_BACKEND` picks the graphics API; the default stays
      wgpu's (Vulkan). Direct3D 12 as the default was dropped: it had only
      looked faster in capture mode's hidden window; in a window on screen
      (854×480, standing still, RTX 5060) Vulkan draws 3700–4300 fps and
      Direct3D 12 2500–2700.
- [x] **No CPU tuning** (2026-11-17) — the game thread's placement on
      chosen cores (`cpu.rs`, Windows' CPU sets, `MCRS_GAME_CPUS`) and the
      workers' below-normal priority are gone: every thread runs where and
      how the OS schedules it, as under the JVM.
- [x] **Fight frame rate** — `Tess` keeps `projection × modelview`, the
      normal matrix and the current normal in eye space until a matrix or
      the normal changes, packs a quad's colour once and works out the
      eye position only for fog: a 128-pixel sword's 514 quads
      (`renderItemIn2D`) went from 27.6 to 8.8 µs, a biped's from ~80 to
      ~50 ns a quad. `FontRenderer`'s character lookup is a table instead
      of a scan of `ascii.png`'s 256 characters, and `DrawList` keeps its
      matrix product and no longer allocates per quad: chat text went
      from 204 to 45 ns a character. Side by side on the same local fight
      (two bots in enchanted diamond armour with Sharpness swords, the
      player's options and 128-pixel FaZe pack, 1600×900, RTX 5060) the
      port draws ~2880 fps to the reference jar's ~2850 while they fight,
      ~2410–2580 to ~2200–2560 with chat lines showing and ~3300 to
      ~2900–3150 before the bots arrive; the jar also drew the
      enchantment glint, which the port did not have yet then.
- [x] **`MCRS_PROFILE=1`** prints the frame's spans every second (tick,
      streaming, population, reads, saves, meshing, upload, scene, world,
      GUI, submit, present, acquire) and notes such as textures loaded and
      populations redone; `MCRS_BENCH_MS` / `MCRS_BENCH_MOVE` run a timed
      flight with `--screenshot`.
- [x] **Measured** in capture mode (release build, render distance 4,
      Fancy graphics, smooth lighting, 1920×1080, i5-14600KF and RTX 5060,
      hidden window, so the present times are not a visible window's):
      flying at 40 blocks a second through new terrain, chunk streaming
      stays under 0.7 ms a frame and the terrain 320 blocks on is drawn
      whole; no population falls back to the game thread.
- Tried and dropped: building for x86-64-v3 (AVX2) made no measurable
  difference, so the release build stays portable.

### Tab player list and scoreboard (2026-11-17)

- [x] **Scoreboard packets** (`S3B`–`S3E` in `mc-protocol/src/play.rs`)
      with golden-byte tests; `S3E`'s player count only bounds a loop in
      Java, so a negative one reads no names.
- [x] **The client's scoreboard** (`scoreboard.rs`) — `Scoreboard`,
      `ScoreObjective`, `Score` and `ScorePlayerTeam`, filled by
      `NetHandlerPlayClient`'s four handlers with Java's quirks: an
      objective of a name already used takes the name over, removing it
      keeps the name's mapping, an `S3C` removal drops all the player's
      scores, a score for an unknown objective goes under Java's `null`
      key; `func_96534_i`'s order (a stable sort by points over the
      `HashMap`'s iteration order, emulated bucket by bucket); where a
      handler throws in Java (a missing team, a bad display slot) it stops
      there and logs. A new scoreboard with each `S01`, kept through `S07`.
- [x] **Tab player list** (the end of `GuiIngame.renderGameOverlay`) —
      while "List Players" is held on a server, or in single player with
      another player or a list objective: `currentServerMaxPlayers` slots
      in columns of 20 rows at most, names through `formatPlayerName`
      (team prefix and suffix), the list objective's yellow score where it
      fits (adding a 0 score, as `func_96529_a` does), ping bars; the list
      from `S38` (added, ping updated, removed) and `S01`'s max players.
- [x] **CheatBreaker Player List** (`cb/mods/player_list.rs`) — its 24
      settings, `render` (background, rows, ping-coloured rows, own-row
      and own-name highlights, ping as bars or numbers in dynamic or static
      colours), drawn by the mod at its anchor, or, while it is off the HUD,
      by `GuiIngame` in the vanilla spot; the editor's preview.
- [x] **CheatBreaker Scoreboard** (`cb/mods/scoreboard.rs`) — the sidebar
      (`renderObjective`: nothing past 15 scores, the width of the widest
      "name: score", the numbers in red or removed, the centred title,
      background, border, stripped colours) on `GuiDrawBypassDebugEvent`,
      and the editor's "CheatBreaker" preview while no sidebar objective is
      set. In both mods and vanilla's list, blending and the alpha test
      follow Java's GL calls (`drawRect` and `renderIcon` leave blending
      off, so the sidebar's title after its background is drawn unblended;
      the list's box is drawn before the alpha test comes back on).
- [x] **Seen in the release build** against the test server: `/scoreboard`
      objectives, scores and a red team from the console drew the sidebar
      and, with Tab held, vanilla's list with the list objective's scores
      and the team's red names; CheatBreaker's Player List drew it on the
      HUD at its anchor and, off the HUD, exactly where vanilla's goes. In
      single player Tab alone shows nothing. A score for a name longer than
      16 characters disconnects the client, as `S3C`'s 16-character read
      does in Java.
- Not ported: CheatBreaker users' logo and highlights in the list
  (`ProfileHandler`, fed by the WebSocket), the Nick Hider's names, a
  single-player world's `scoreboard.dat`, and `PacketServerRule`'s minimap
  rule (the Scoreboard's numbers follow its own setting).

### RShift mod menu (panels) (2026-11-16)

- [x] **Settings panel** (`ModuleListElement`, `gui/hud_editor/module_list.rs`)
      — the mod list (the "CheatBreaker Settings" row and a row per mod,
      with their highlight animations), the CheatBreaker settings page with
      "Apply to all text", and a mod's page: title, description, original
      creators, "Reset Settings" (which, as in CheatBreaker, also unbinds
      every mod's key bindings), "Reset Position", the minimap's notice and
      the setting widgets, laid out and scrolled as Java does, settings
      hidden by "Customization Level" or their condition left out.
- [x] **Setting widgets** (`gui/hud_editor/settings/`) — toggle, choice,
      label, the new slider (drag, Left Shift for whole numbers, the eased
      knob, icons and centre label), the colour picker (the saturation /
      brightness square, hue and opacity bars, CHROMA and SPEED, the chat,
      recent and favourite swatches), key binding capture (keys, mouse
      buttons, Backspace, bindings already in use), the potion exclusion
      grid, and the text fields with their edit box
      (`InputFieldElementPromptGui`).
- [x] **Profiles panel** (`ProfilesListElement`, `ProfileElement`,
      `gui/hud_editor/profiles.rs`) — the folder's `.cfg` files added as
      profiles, the rows in the order of Java's comparator (through the JDK
      TimSort port), selecting (saves the active profile, reads the new one,
      wraps the chat again), the arrows (swap the profiles' indexes),
      delete (the lower-case file), rename and "Add new profile"
      (`ProfileCreatorGui`), "Open Profiles Folder".
- [x] **Seen in the running client** — Right Shift ("Open Menu",
      `Minecraft.runTick`'s `keyBindOpenMenu` with the streamer-mode rule)
      and the pause menu's "Mods" button (with streamer mode's hold-down
      countdown) open `HudLayoutEditorGui` in game. Checked in the release
      build at 1280×720: the Mods panel, a mod's settings page, the
      CheatBreaker settings page, the profiles panel, and "Add to HUD"
      placing Key Strokes, which then shows in game.

### RShift mod menu (editor screen) (2026-11-16)

- [x] **`HudLayoutEditorGui`** (`gui/hud_editor/editor.rs`) — `initGui`'s
      buttons and panels, the panels sliding in and out a tick after a
      click, the logo's fade, the HUD mods' boxes with their size outline
      (the eye), cog and cross icons, dragging (the 2-unit edge unless the
      right button is held, the anchor taken from the section the mod is
      dropped in), snapping to other mods and the screen's middle with the
      guide lines and `showDebugOutput`, corner resizing round the opposite
      corner (the right button resets the scale), the selection box,
      Ctrl+A / Ctrl+X / Ctrl+R, Ctrl+Z / Ctrl+Y (50 deep), the arrow keys
      (Ctrl × 4, Shift ÷ 2, held: a unit a tick from the eleventh), the
      shortcut hints, Escape saving the profile, and the panels' comeback
      after the edit box, a profile name or "Add to HUD".
- [x] **`ModulePlaceGui`** (`gui/hud_editor/place.rs`) and the Mods panel
      (`ModulePreviewContainer` / `ModulePreviewElement`,
      `gui/hud_editor/preview.rs`).

### CheatBreaker global settings in the game (2026-11-16)

- [x] **Fullbright** — `GameSettings.getGamma` as CheatBreaker changes it:
      with "Enable FPS Boost" and "Fullbright" (both on by default) the
      lightmap's gamma is 100, so the world is lit as in the real client
      instead of with the vanilla gamma slider's darker curve; and
      `World.updateLightByType` returns at once (no light updates, on the
      client's world and the integrated server's).
- [x] **Slow chunk loading** (70 % by default) — `EntityRenderer`'s
      `chunkLoadTimer`: chunk meshes are rebuilt one frame in four while
      the FPS boost is on.
- [x] **FPS limits** — `Minecraft.getLimitFramerate` /
      `isFramerateLimitBelowMax`: "Main Menu FPS" on the title screen,
      "Use Custom FPS Limiter" / "Maximum FPS", "Limit When Game is
      Unfocused" / "Unfocused FPS".
- [x] **Container Background** — "CheatBreaker" draws the fading
      gradient of `GuiScreen.blurColor` / `blurColorOffSet` (restarted when
      a screen opens over the game), "Vanilla" the vanilla gradient, else
      nothing.
- [x] **Arrows** — "Hide Moving Arrows" and "Hide Grounded Arrows"
      (`RenderArrow.cancelRendering`); the arrows stuck in players
      (`RendererLivingEntity.renderArrowsStuckInEntity`, `DataWatcher` 9,
      placed by `new Random(entityId)` on the model's `boxList`), in the
      world and on the inventory's player, and "Hide Stuck Arrows".
- [x] **Entity Shadows** — `Render.renderShadow` / `func_147907_a` under
      players, items and falling blocks, drawn whatever the graphics
      setting as CheatBreaker does; `SimpleTexture` now reads a texture's
      `.mcmeta` (`blur` → linear filtering, `clamp` → clamped wrap, which
      the shadow needs) from the pack `FallbackResourceManager` picks.
- [x] **Show OptiFine Capes** — read from the settings instead of fixed
      on.

### Teleports on a server (2026-11-16)

- [x] **A server's world has every chunk** — `ChunkProviderClient.chunkExists`
      answers `true`, so `World.updateEntityWithOptionalForce`'s
      `checkChunksExist` never holds the client player (or anyone else) back:
      teleported where no chunk has arrived yet, the player sinks at 0.1 a
      tick (`moveEntityWithHeading`) and keeps sending its position, then
      falls normally once its chunk is there. The client used to freeze
      the player in the air until every chunk within 32 blocks had come.
      A missing chunk reads as `EmptyChunk` (no light), and the lighting
      and liquid / fire / block-collision checks pass near missing chunks
      as on the vanilla client. Single-player worlds keep the integrated
      server's rule (only loaded chunks exist). Run in the release build:
      teleported 3000 blocks away on a server, the player was falling a
      second later with 85 chunks in.

### Skins and capes (2026-11-16)

- [x] **`SkinManager.func_152790_a`** (`skins`) — authlib 1.5.21's
      `getTextures` on the manager's executor: the first `textures`
      property, its `SHA1withRSA` signature checked with
      `yggdrasil_session_pubkey.der` for other players (a missing or bad one
      gives nothing), commons-codec's lenient base64, the payload's `SKIN` /
      `CAPE` URLs kept only on `.minecraft.net` / `.mojang.com`; the client
      player's own profile filled from the session server
      (`fillProfileProperties(profile, false)`, `?unsigned=true`, kept six
      hours). Back on the game thread `func_152789_a` gives the skin, then the
      cape, `skins/<hash>`: a `ThreadDownloadImageData` read from
      `<gameDir>/assets/skins/<hash[0..2]>/<hash>` or downloaded on a
      "Texture Downloader #n" thread, Steve's texture until it arrives.
- [x] **`ImageBufferDownload`** — the 64×32 canvas (a 64×64 skin's lower
      half cut), `drawImage` through Java2D's premultiplied `mul8` / `div8`
      tables, the opaque head and body, the hat layer cleared only when it
      has no pixel under alpha 128.
- [x] **OptiFine capes** (`CapeUtils.downloadCape`, CheatBreaker's "Show
      OptiFine Capes", on by default) — `s.optifine.net/capes/<name>.png`
      for every player, `capeof/<name>`, `CapeImageBuffer`'s canvas doubled
      until the image fits; tried again while one is pending, never after a
      missing one. It comes before the profile's cape, both behind
      OptiFine's Show Capes option (`ofShowCapes`).
- [x] **`RenderPlayer.renderEquippedItems`' cape and ears** —
      `EntityPlayer`'s cape point trailing a quarter of the way each tick
      (snapping when ten blocks behind), the cape's lift, swing, walking bob
      and sneak tilt, `ModelBiped.bipedCloak` drawn without face culling;
      deadmau5's ears; hidden for an invisible player or with
      `DataWatcher` 16's bit 1 (a server's `C15` "show cape", single
      player's own option). Other players' skins and capes from `S0C`'s
      properties; the first-person arm and the inventory's player use the
      skin too.
- [x] `--skin-fixtures <dir>` answers the skin manager's requests from
      `<dir>/<host>/<path>` (tests make no network requests). Run in the
      release build: the client player's skin, hat layer and profile cape
      from the front and back, an OptiFine cape on it and on another player
      on a server (its skin Steve's: an offline server's profiles carry no
      textures), checked in screenshots.

### Combat, potion and item particles (2026-11-16)

- [x] **`EntityCritFX` / `EntityCrit2FX`** — `crit` (seen from 196
      blocks) and `magicCrit` (bluer, the next tile); the emitter's three
      bursts of `16 × multiplier` points inside the unit ball, thrown from
      the middle of the entity it follows. They come from `S0B` animations
      4 / 5 and from the player's own hits: `attackTargetEntityWithCurrentItem`'s
      critical test (falling, off the ground, no ladder, water, blindness or
      riding) and the enchantment bonus against players (`magicCrit`).
- [x] **`EntitySpellParticleFX`** — `spell` and `instantSpell` (tiles 128
      / 144 cycling down), `mobSpell` / `mobSpellAmbient` (the colour carried
      in the motion), `witchMagic`; OptiFine's Potion Particles switch.
- [x] **`EntityBreakingFX`** — `snowballpoof`, `slime` and
      `iconcrack_<id>[_<damage>]` on `EffectRenderer`'s item layer: a
      jittered quarter of the item's `getIconFromDamage` icon (a potion's
      bottle), half size, snow's gravity, lit where it is.
- [x] **The rest of `doSpawnParticle`'s simple kinds** — `note` (its
      colour from the note), `heart`, `angryVillager`, `happyVillager`,
      `explode` (OptiFine's Animated Explosion switch), `cloud` (drawn down
      to a player within 2 blocks), `wake`, `snowshovel`.
- [x] **Where they come from** — splash potions breaking (`playAuxSFX`
      2002: eight glass fragments, 100 swirls in `PotionHelper.func_77915_a`'s
      colour, crosses for instant effects, `game.potion.smash`), ender eyes
      (2003), eating (`updateItemUse`'s crumbs from the mouth every fourth
      of the last 25 ticks and 16 at the end, for the player and for other
      players on `S19PacketEntityStatus` 9), dying (`onDeathUpdate`'s 20
      puffs), other
      players' effect swirls (`DataWatcher` 7 / 8).
- [x] **CheatBreaker's Particles module** (`cb::particles`) — the settings
      logic: multipliers, forced crit bursts, hidden kinds, spell opacity;
      off by default, which is vanilla. Its menu is not ported yet.
      Run in the release build against a server: splash potions of healing
      and swiftness, a golden apple eaten, Speed II's swirls in third
      person and a falling hit on another player, checked in screenshots.

### Projectiles from a server (2026-11-16)

- [x] **`EntityThrowable` on a client world** (`entity::projectile`) —
      snowballs, eggs, ender pearls, splash potions and bottles o'
      enchanting from `S0E` 61 / 62 / 65 / 73 / 75: the block ray trace,
      `onImpact`'s client particles (`snowballpoof`, the pearl's 32
      `portal`), the turn towards the heading, drag, bubbles under water
      and each class's gravity (0.03, potions 0.05, bottles 0.07).
- [x] **`EntityArrow` on a client world** (`S0E` 60) — its shooter from the
      spawn data, the velocity at spawn, `S1C` 16's critical bit and the
      `crit` trail, sticking in blocks (pulled back 0.05, `arrowShake` 7,
      gone after 1200 ticks, loose again when the block changes), the
      entities it strikes (`canBeCollidedWith`, its shooter spared for 4
      ticks): another player takes it, the client player and falling
      blocks turn it back, a player in creative lets it through; soul sand
      under it.
- [x] **`EntityFishHook` on a client world** (`S0E` 90, only for a player)
      — `setPositionAndRotation2` over 3 ticks with the velocity restored,
      the flight between positions (`moveEntity`, the water fraction from
      five slices of `isAABBInMaterial`, the bob), `fishEntity` for its
      angler (`setDead` clears it).
- [x] **`RenderSnowball`, `RenderArrow`, `RenderFish`** — the billboards
      (a splash potion's liquid in `PotionHelper.func_77915_a`'s colour),
      the arrow with `GL_RESCALE_NORMAL`'s short normals (`Tess::rescale_normal`),
      the bobber and the sagging line from the rod (first person: beside
      the view, following the swing); each class's render distance.
- [x] **`EntityPlayer.getItemIcon`** — the cast rod while its hook is out
      and the bow's three pulling frames, for the client player (first and
      third person) and other players.

### Smooth lighting, mipmaps and fast leaves (2026-11-16)

- [x] **`renderStandardBlockWithAmbientOcclusion` / `…Partial`**
      (`mesh::cuboid_ao`) — each face's corners averaged from the layer it
      looks into, the diagonal block read only when light passes one layer
      beyond either edge (`getCanBlockGrass`, 1.7's quirk),
      `getAoBrightness` (a 0 takes the face's own), the darkness of
      `isBlockNormalCube` blocks (leaves, ice and glowstone included)
      scaled by OptiFine's Smooth Lighting level (`aoLightValueOpaque`),
      Maximum's interpolation across the sides of smaller boxes
      (`mixAoBrightness`), OptiFine's flat-lit glass; for every box drawn
      through `renderStandardBlock` while Smooth Lighting is on and the
      block gives off no light.
- [x] **Vertex brightness** — vanilla's `sky << 20 | block << 4`, looked up
      in the lightmap per fragment the way `GL_LINEAR` samples it (between
      the 16 levels); quads split along vanilla's diagonal.
- [x] **Mipmaps** — `TextureUtil.generateMipmapData` with OptiFine's
      `Mipmaps.alphaBlend`, as many levels as Mipmap Levels and the
      smallest texture allow (`TextureMap.loadTextureAtlas`), sampled
      `GL_NEAREST_MIPMAP_LINEAR`; changing the option uploads the atlas
      again.
- [x] **Fast leaves** — `BlockLeaves.isOpaqueCube` /
      `setGraphicsLevel`: with OptiFine's Trees on Fast (or Default and Fast
      graphics) leaves are opaque cubes with the `_opaque` textures.
      Changing Graphics, Smooth Lighting, its level, Grass or Trees rebuilds
      the chunks (`loadRenderers`).
      Run in the release build with the player's own options (Fast, Smooth
      Lighting Maximum, Mipmap Levels 4): opaque leaves shaded where they
      meet, the distance no longer grainy.

### Potion effects and attributes (2026-11-16)

- [x] **`ModifiableAttributeInstance` / `ServersideAttributeMap`**
      (`entity::attributes`) — the player's `maxHealth`,
      `knockbackResistance`, `movementSpeed` and `attackDamage` with
      `computeValue`'s three operations and the `RangedAttribute` clamp;
      modifiers kept in Java's `HashMap` / `HashSet` order (UUID hash
      buckets), names looked up case-insensitively and by description; the
      sprint boost as a modifier; `Attributes` read and written in
      `level.dat` (only saved modifiers, Java's numeric widening).
- [x] **`EntityLivingBase.activePotionsMap`** (`entity::effects`) — the
      effects in `HashMap` order; `addPotionEffect` (combine),
      `updatePotionEffects` (perform when ready, count down, expire on a
      server's world, `onChangedPotionEffect` every 600 ticks, the swirl
      colour, ambience and the invisible flag, `mobSpell` /
      `mobSpellAmbient` particles), `onNew/Changed/FinishedPotionEffect`
      (attribute modifiers, absorption, health boost), `ActiveEffects` in
      `level.dat`.
- [x] **What effects do** — speed and slowness (walk speed and the FOV
      through the attribute), fire resistance (no fire or lava damage),
      resistance (`applyPotionDamageCalculations`), jump boost, haste and
      mining fatigue (the arm swing), blindness (no sprint start, the fog),
      water breathing (no air loss, thinner water fog), night vision (the
      fog colour and the lightmap, in the shader and on the CPU), nausea
      (`timeInPortal`'s view warp), regeneration, poison, wither, hunger,
      saturation, instant health and harming, absorption, health boost.
- [x] **Getting effects** — drinking a potion (`ItemPotion.onEaten`'s
      copies), milk (`clearActivePotions`), golden apples (both kinds),
      raw chicken, rotten flesh, spider eyes, poisonous potatoes and
      pufferfish; on a server `S1D` / `S1E` / `S20` and the swirl colour
      and ambience (`DataWatcher` 7 / 8).
- [x] **Where they show** — `GuiIngame`'s poison, wither, hunger and
      regeneration hearts and food and the hearts of a raised max health;
      CheatBreaker's inventory effect list (`InventoryEffectRenderer`, on
      by `GlobalSettings.showPotionInfo` while the Potion Effects module is
      off) in the survival and creative inventories.
      Run in the release build: Swiftness II drunk from the hotbar walked
      11.72 blocks in two seconds against 8.37 without it (1.40×), the
      inventory listed Speed II and Fire Resistance with the bottles left
      behind; poison hearts, six effects listed in vanilla's order and
      spacing, night vision lighting a midnight forest and the nausea warp
      checked in screenshots.

### Online-mode servers and Microsoft accounts (2026-11-16)

- [x] **`CryptManager`** (`mc-protocol::crypt`) — the 128-bit shared key
      from the system's random source, `getServerIdHash` (SHA-1 over the
      server id in ISO-8859-1, the secret and the key) printed as Java's
      signed `BigInteger` hex, the server's X.509 key read for RSA PKCS#1
      v1.5 (`C01PacketEncryptionResponse`), AES/CFB8 with the secret as key
      and IV (AES-NI when the processor has it). Checked against the FIPS
      180 / FIPS 197 / SP 800-38A vectors and an OpenSSL key.
- [x] **`NetHandlerLoginClient.handleEncryptionRequest`**
      (`gui::multiplayer`) — authlib's `joinServer` (`POST
      sessionserver.mojang.com/session/minecraft/join`; an empty answer is
      success, `ForbiddenOperationException` an invalid session, no answer
      "servers unavailable", any other error its message), fatal unless the
      server is a LAN entry; then `C01`, and the connection
      (`net::Connection`) ciphered both ways from the next byte.
- [x] **Accounts** — CheatBreaker's account list logged in through
      Yggdrasil, which no longer exists, so accounts sign in with Microsoft
      (`auth`, `gui::login`): the device code from login.live.com shown in
      the game ("Open the sign-in page" opens microsoft.com/link), then Xbox
      Live, XSTS, `login_with_xbox` and the Minecraft profile (a 404 means
      the account doesn't own Java Edition); the token is renewed with the
      refresh token five minutes before it runs out. Saved in
      `mc-client-accounts.json` in the game directory (tokens protected with
      DPAPI for the Windows user), the last one played restored at start;
      the launcher's `--username` / `--uuid` / `--accessToken` /
      `--userType` give a session too. The account list (`AccountList`)
      shows the launcher's accounts (names only, from
      `launcher_accounts.json`), the saved ones and a "+ Microsoft account"
      row; picking one switches the session (`Minecraft.setSession`) or asks
      for its sign-in.
      Run in the release build against `tools/mpserver --online` (the
      reference server's online mode with a local session service,
      `onlinetest.ps1`): the server checked the very hash the client sent
      and the player reached the world through the cipher (joined through a
      LAN entry, which lets the session service's refusal of an offline
      session pass); joined directly, the real session server refused the
      offline session ("Failed to login: Invalid session (Try restarting
      your game)"). The sign-in screen got a real device code from
      Microsoft; the steps after it need an actual sign-in and have not been
      run.

### Server list (2026-11-16)

- [x] **`ServerAddress.getServerAddress`'s SRV lookup** (`dns.rs`) —
      `_minecraft._tcp.<host>` is asked whenever no port other than 25565
      is written; the first SRV record of the answer gives the port and the
      target, the target absolute with JNDI's trailing dot (connected to
      and sent in the handshake as vanilla does). Windows asks the system
      resolver (`DnsQuery_W`); elsewhere JNDI's `DnsClient` is followed:
      UDP to the `/etc/resolv.conf` servers, one second each, NXDOMAIN
      ending it, TCP for a truncated answer. Servers reachable only through
      their SRV record (another host or port) used to show "Can't connect
      to server." or time out, which left most of a real server list empty.
- [x] **`OldServerPinger`'s steps** — the entry stays blank while the
      address is looked up and the connection opens, reads "Pinging..."
      once it is open, then takes the info and the round trip. A refused
      or timed-out connection says "Can't connect to server." without the
      legacy ping, as vanilla's task does (the port tried a second
      connection); a missing pong keeps the info at −1; the pinger pool
      runs its queue in order.
      Run in the release build on a copy of a 17-server list: every live
      server answered with its MOTD, players, icon and version (1.21-only
      ones in red, as vanilla shows them), the two that are down said so,
      and joining one through its SRV record reached its login (an
      online-mode server, which an offline session can't pass; see
      Online-mode servers above).

### Fire (2026-11-16)

- [x] **`BlockFire`** (`game/fire.rs`) — `onBlockAdded`: a portal lit in
      an empty obsidian frame (`BlockPortal.func_150000_e` through
      `place::light_portal`, the frame measured by the existing
      `PortalSize`), else out without a solid top or anything beside it
      that burns, else updated in 30 to 39 ticks. `updateTick` (scheduled,
      and on random ticks): game rule `doFireTick`, netherrack's endless
      fire, rain on the fire or beside it putting it out, aging by
      `nextInt(3) / 2`, burning out with nothing to burn (or at age 15 on
      what doesn't burn), `func_149841_a` on the six blocks beside it
      (`func_149843_e`'s flammability, fire or air by its age, no fire in
      the rain), the spread into the air of the 3 × 3 × 6 blocks around it
      (`func_149845_m`'s encouragement, the difficulty, humid biomes,
      vanilla's rain check at the fire's z on the west side). Primed TNT is
      not ported, so TNT that catches burns away.
- [x] **Still lava** — `BlockStaticLiquid.updateTick` (already in
      `block::liquid`) now runs on random ticks, setting fire beside what
      burns.
- [x] **Lightning's fire** — `EntityLightningBolt`'s constructor (on
      Normal and Hard: the bolt's block and four drawn around it from its
      own random) and each flicker; not on a server's world.
      Played in the release build: a plank floor lit four times (two burning
      down to the dirt and spreading, two out after a plank or two), a
      tall-grass field lit nine times (still burning 15–25 s later in six),
      a 2 × 3 portal lit in an obsidian frame built in the game.

### Bone meal (2026-11-16)

- [x] **`ItemDye.func_150919_a`** — `place::can_fertilize` answers
      `IGrowable.func_149851_a` for the eight classes (and so whether the
      client's use swings or passes); the server's use takes one (put back
      in creative) and `Game::fertilize` runs `func_149852_a` /
      `func_149853_b` with `World.rand`: saplings (45 %, the mark or the
      tree), crops and stems (`getRandomIntegerInRange(rand, 2, 5)`), cocoa,
      grass (`BlockGrass.func_149853_b`'s 128 walks, tall grass or the
      biome's flower), mushrooms (40 %, `WorldGenBigMushroom(type)` with
      notifications, or the mushroom put back), tall grass and ferns into
      double plants (`func_149889_c`), double flowers dropping a copy; then
      `playAuxSFX(2005)`'s sparkles. Against a server the client only swings
      and the server grows. Played in the release build: on a superflat
      world's grass (tall grass, an oxeye daisy and a dandelion around), a
      sapling grown into an oak in two uses (the later clicks on its log
      taking none), tall grass into double tall grass; against the
      reference server a sapling grown into an oak, 62 left on both sides.

- [x] **`updateTick` of the blocks that grow, spread, melt and decay**
      (`game/block_tick.rs`), from a random tick (and the plant test of
      `BlockBush`): grass and mycelium spreading onto lit dirt and dying
      under opaque blocks; ice turning to water (gone in the Nether) and
      snow layers / snow blocks melting by block light; leaves decaying
      (`BlockLeaves.updateTick`'s distance search, kept per kind of leaves
      as `field_150128_a`) once `BlockLog.breakBlock` /
      `BlockLeaves.breakBlock` marked them; saplings marking then growing
      (`func_149878_d`: oak or big oak, spruce or 2×2 giant spruce, birch,
      jungle or 2×2 giant jungle, acacia, 2×2-only dark oak, through the
      shared tree generators, the saplings put back when there is no room);
      wheat, carrots and potatoes (`func_149864_n`'s rate), farmland wetting
      by water or rain and drying back to dirt, pumpkin and melon stems
      placing their fruit, nether wart, cocoa, mushrooms spreading (and
      their light test on neighbour changes), reeds and cactus growing to 3
      (a cactus breaking off beside a block), vines spreading up, across,
      around corners and down; flowers, tall grass, dead bushes, lily pads
      and double plants dropping when they can't stay.
- [x] **The server's light and reach** — `WorldServer.tick`'s
      `calculateSkylightSubtracted(1.0F)` before the clock moves (what the
      growth checks see at night); `activeChunkSet` following the view
      distance the integrated server copies from the render distance.
      Played in the release build: a superflat world of decaying leaves
      (≈ 60 % gone after a minute, saplings dropping 1 in 20) and one of dry
      farmland (most of it dirt again after a minute).

### Display ticks (2026-11-16)

- [x] **`randomDisplayTick`** — `WorldClient.doVoidFogParticles` (a
      thousand blocks within 16 a tick picked with the client world's
      `rand`, a fresh `Random` for the blocks; the void's dust low down in
      a world that isn't flat) and the display ticks of torches, redstone
      torches, lit furnaces, fire (and its crackle), water and lava (motes,
      sparks and pops, their sounds, drips through the block under them),
      leaves in the rain, redstone dust, powered repeaters, lit redstone
      ore, portals (and their hum), mycelium, ender chests, enchanting
      tables (glyphs from the bookshelves around), the end portal and
      brewing stands; after `updateEffects`' order in `runTick`, in single
      player and on a server.
- [x] **Particles** — `EntityFlameFX`, `EntityLavaFX` (with its smoke),
      `EntityReddustFX`, `EntityPortalFX`,
      `EntityEnchantmentTableParticleFX`, `EntityDropParticleFX`,
      `EntitySuspendFX`, `EntityAuraFX` (also `happyVillager`, the sparkles
      of a server's bone meal, effect 2005), `EntityBubbleFX`,
      `EntitySplashFX`, with their sizes, lifetimes and
      `getBrightnessForRender`; `doSpawnParticle`'s distance and setting
      limits and OptiFine's switches (`ofAnimatedFlame`, `ofAnimatedSmoke`,
      `ofAnimatedRedstone`, `ofPortalParticles`, `ofDrippingWaterLava`,
      `ofVoidParticles`, `ofWaterParticles`); what particles spawn while
      updating is updated in the same pass. Played in the release build in
      single player (a lit furnace, a torch, a redstone torch, fire on
      netherrack, by day and night, 32–50 particles live) and against the
      reference server (the same set from `/setblock`, plus lava, an
      enchanting table with bookshelves, an ender chest and mycelium).
- [x] **Redstone ore** — `BlockRedstoneOre`: hit (`onBlockClicked`, which
      the client's world runs only with no damage left from another block),
      walked on (`onEntityWalking`, with the step sound) or used
      (`onBlockActivated`, the click going on to the item in hand), it
      sparkles (`func_150186_m`) and lights up; `updateTick` from a random
      tick puts it out. Played in the release build (placed, hit, lit at
      night with its sparkles).

### Crafting and containers (2026-11-16)

- [x] **`CraftingManager`** — every recipe class (`RecipesTools`,
      `RecipesWeapons`, `RecipesIngots`, `RecipesFood` with CheatBreaker's
      two soups, `RecipesCrafting`, `RecipesArmor`, `RecipesDyes`, the
      constructor's own list) and the special recipes (`RecipesArmorDyes`,
      `RecipeBookCloning`, `RecipesMapCloning`, `RecipesMapExtending`,
      `RecipeFireworks`); the comparator's sort; `findMatchingRecipe` with
      the tool repair rule. Checked against the Java classes as an oracle:
      the 319-recipe list and 6838 grids (`tests/crafting_oracle.rs`).
- [x] **The inventory's 2×2 grid** — on the player (`inventoryContainer`),
      `onCraftMatrixChanged`, `SlotCrafting.onPickupFromSlot` (buckets
      given back), the result slot in every click mode; `S2F` / `S30` for
      slots 0–4. Played in the release build in single player and against
      the reference server (every click accepted).
- [x] **The crafting table** — `ContainerWorkbench` (slots,
      `transferStackInSlot`, `onContainerClosed`, `canInteractWith`) and
      `GuiCrafting` on the shared container port; `BlockWorkbench` opening
      it through `displayGUIWorkbench` with vanilla's window ids; `S2D`
      type 1, `S30` / `S2F` / `S32` for the window, `S2E`, `C0E` with the
      window's own transaction numbers, `C0D`; the screen closing for a
      dead player. Played in the release build in single player and
      against the reference server (15 of 15 clicks accepted; the server
      closing the window by distance; death).
- [x] **Chests** — `BlockChest` (`onBlockPlacedBy` and `onBlockAdded` →
      `func_149954_e` turning both halves, no third chest, a normal cube on
      top keeping either half shut, `breakBlock` spilling the stacks in
      10–30 parts), `TileEntityChest` in the chunk's tile-entity NBT
      (`Items`, `CustomName` from a named stack), `InventoryLargeChest`
      (the −X / −Z half first, "Large Chest"), `ContainerChest` / `GuiChest`
      for 3 and 6 rows through `displayGUIChest` with vanilla's window ids,
      `canInteractWith`, the lid count (`openInventory` /
      `closeInventory`, the 200-tick recount) with its open / close sounds
      from the leading half; `S2D` type 0, `S24` event 1. Played in the
      release build in single player (filled, saved and reloaded, the large
      chest, broken by hand) and against the reference server (a large
      chest: 3 of 3 clicks accepted, closed with `C0D`, reopened as window 2
      with transaction numbers from 1).
- [x] **The chest model** — `ModelChest` / `ModelLargeChest`,
      `TileEntityChestRenderer` (facing, the pair drawn by its −X / −Z
      half, the lid eased as `1 − (1 − f)³`, the trapped, Christmas and
      double textures) and `TileEntityEnderChestRenderer`, drawn after the
      entities from the chunk renderers' tile-entity lists
      (`WorldRenderer.tileEntityRenderers`, within 64 blocks, lit by the
      block's light); render type 22 makes no chunk geometry and no
      damage cracks; the item model (`TileEntityRendererChestHelper`) in
      slots, in the hand and dropped. Played in the release build in single
      player (a large chest, a trapped chest and an ender chest placed, a
      lid closing after the window shut) and against the reference server
      (the lid opened by `S24`).
- [x] **Furnaces** — `FurnaceRecipes` (the 22 smelting recipes and their
      experience) and `getItemBurnTime`; `BlockFurnace` (`onBlockPlacedBy`
      facing and name, `onBlockAdded` → `func_149930_e`, `func_149931_a`
      switching to `lit_furnace` and back with the tile entity kept,
      `breakBlock` spilling the stacks); `TileEntityFurnace` in the chunk's
      tile-entity NBT (`BurnTime`, `CookTime`, `Items`, `CustomName`; the
      fuel's full burn time recomputed from the fuel slot as `readFromNBT`
      does) and its `updateEntity` every tick (fuel lit only when something
      can smelt, a lava bucket's bucket left behind, a full output stopping
      it); `ContainerFurnace` / `GuiFurnace` through `displayGUIFurnace`
      (slots, `transferStackInSlot` sending what smelts to the input and
      fuel to the fuel slot, `SlotFurnace` paying the output's experience
      in every click mode, the flame and arrow while it burns); `S2D` type
      2 with `S31` progress. Played in the release build in single player
      (placed, fuelled by shift-clicks, 5 iron ore smelted, the ingots taken
      for 4 experience, saved and reloaded burning, burnt out to an unlit
      furnace that kept its coal, broken by hand spilling the coal) and
      against the reference server (its furnace's window with the progress
      bars, 2 of 2 clicks accepted, the server's experience collected).
- [x] **Dispensers and droppers (their inventory)** — `BlockDispenser` /
      `BlockDropper` (`onBlockPlacedBy` facing the six ways of
      `BlockPistonBase.func_150071_a` and the stack's name, `onBlockAdded` →
      `func_149938_m`, `onBlockActivated`, `breakBlock` spilling the stacks
      with the block's own `Random`); `TileEntityDispenser` /
      `TileEntityDropper` in the chunk's tile-entity NBT (`Trap` /
      `Dropper`, `Items` with `Slot & 255`, `CustomName` even when empty,
      "Dispenser" / "Dropper"); `ContainerDispenser` / `GuiDispenser`
      through `func_146102_a` with vanilla's window ids (the 3×3 slots,
      `transferStackInSlot`, `canInteractWith`); `S2D` types 3 and 10.
      Played in the release build in single player (placed facing the
      player, filled by a click and a shift-click, saved and reloaded, a
      dropper beside it, broken with a pickaxe spilling the stacks) and
      against the reference server (a `/setblock` dispenser's window, 2 of 2
      clicks accepted, the arrows taken kept by the server). What a powered
      one dispenses waits on redstone power (see Now).
- [x] **Ender chests (their inventory)** — `InventoryEnderChest` as the
      player's 27 slots, read and written as `EnderItems` in the `Player`
      compound (`loadInventoryFromNBT` / `saveInventoryToNBT`, `Slot & 255`)
      and kept through death (`clonePlayer`); `BlockEnderChest`
      (`onBlockActivated`: a normal cube on top keeps it shut, else
      `displayGUIChest` with "container.enderchest"; no stacks spilled when
      broken); `TileEntityEnderChest` in the chunk's tile-entity NBT
      (`EnderChest`) with its player count (`func_145969_a` /
      `func_145970_b`, the lid and its sounds) and `func_145971_a` closing
      the window out of reach or once the chest is gone. Played in the
      release build in single player (a save's `EnderItems` shown, a
      shift-click into one ender chest found again in a second, saved and
      reloaded) and against the reference server (its `S2D` type 0 window,
      1 of 1 click accepted, the server's ender inventory holding the
      stack).

### Multiplayer (2026-11-16)

Tested against the reference jar's own 1.7.10 server code with
`tools/mpserver` (see COMPATIBILITY: how multiplayer is tested).

- [x] **Protocol 5** — every play packet class decodes and encodes
      (`mc-protocol::play`, 39 tests incl. round trips of all of them),
      offline login, the reader thread with keep-alive replies and the kick
      reason, `GuiConnecting`, `GuiDownloadTerrain`, `GuiDisconnected`.
- [x] **World from packets** — `S21`/`S26` chunks, `S22`/`S23` block
      changes, explosions, effects, sounds and particles, time, weather and
      game-mode changes (`S2B`), spawn position, abilities.
- [x] **Local player** — `EntityClientPlayerMP`'s movement packets,
      sprint/sneak actions, digging and placing (`PlayerControllerMP`'s
      network half), attacking and using entities (`C02`), held item,
      health / food / XP updates, death and respawn (`C16`).
- [x] **Other players** — `EntityOtherPlayerMP` with the three-tick
      interpolation, head look, sneaking, equipment and armour, name tags,
      swing animations; dropped items and falling blocks from the server;
      lightning; other players' block-breaking cracks (`S25`).
- [x] **Player inventory sync** — `C0E` clicks with transaction numbers
      (`S32` / `C0F`), `C10` creative actions with the `detectAndSendChanges`
      snapshot, `C0D`, `S2F` / `S30`; the creative screen and the survival
      inventory replace each other when the game mode changes. 11/11
      survival clicks accepted live, creative sequence identical to vanilla.
- [x] Chat: `GuiNewChat` / `GuiChat` with `C01` and server messages.

### Single-player gameplay (2026-11-16)

- [x] **Player and physics** — `EntityPlayerSP` with the server-side
      halves of `EntityPlayer` / `EntityLivingBase` on one entity: WASD and
      mouse look, jump, sprint (key and double-tap), sneak with the ledge
      check, gravity, collisions, step-up, friction, ladders, webs,
      swimming and lava, creative double-tap flight, fall damage, drowning,
      fire and void damage. 20 Hz ticks with render interpolation.
- [x] **Player rendering** — `RenderPlayer` with the skin, walk / sneak /
      swing / hurt animations and head rotation; F5; the first-person hand
      and held item (`ItemRenderer`); the player in both inventory screens.
      Downloaded skins and capes: see "Skins and capes" above.
- [x] **Mining** — `PlayerControllerMP` + `ItemInWorldManager`: hardness
      and tool speed, the crack overlay, creative instant break, tool wear,
      `onBlockHarvested` side effects, drops with Fortune and Silk Touch,
      experience, exhaustion.
- [x] **Placement** — `Item.onItemUse` for every item that sets blocks,
      the client pre-check, `setBlock` flags, the
      `notifyBlocksOfNeighborChange` recursion; falling sand, gravel,
      anvils and the dragon egg; `World.extinguishFire`.
- [x] **Liquids** — `BlockDynamicLiquid` / `BlockStaticLiquid`: flow,
      settling, two sources making a third, lava + water making stone,
      cobblestone or obsidian, washing away torches and plants; buckets,
      lily pads and glass bottles (`onItemRightClick` with its own ray
      trace).
- [x] **Block ticks** — `WorldServer`'s pending updates with
      `TileTicks` in the chunk; the random-tick pass (`func_147456_g`:
      ice forming, snow settling, cauldrons filling, lightning at random
      columns, three random ticks per section).
- [x] **Items** — `EntityItem`: drops, merging, pickup, despawn, burning;
      Q / Ctrl+Q and throwing out of windows; death drops; `keepInventory`;
      the creative screen's throws with the server's limit (200, +20 a
      throw) and short despawn age (`processCreativeInventoryAction`).
- [x] **Inventory screens** — `GuiInventory` and `GuiContainerCreative`
      on a shared `GuiContainer` port: pick up, split, place, swap,
      shift-click, number keys, drop keys, pick block, the three-stage
      drag-spread (only on mouse motion), double-click collect; creative
      tabs, search field (`GuiTextField`), scrolling, the inventory tab and
      the destroy slot.
- [x] **Survival** — health, hunger and saturation, air, fire, hurt
      animation and camera shake, the flashing hearts, the death screen
      and respawn, experience, the game rules `keepInventory`,
      `naturalRegeneration`, `doTileDrops`, `doDaylightCycle`.
- [x] **Weather** — `World.updateWeather`, rain and snow sheets, splashes
      and smoke, the rain sound, thunderstorms with lightning bolts.
- [x] **Audio** — `SoundHandler` / `SoundManager` over `rodio`.
- [x] **Particles** — digging and breaking fragments, rain splashes, smoke
      (the display ticks' particles are listed above).
- [x] **Display** — VSync off and the frame rate unlimited by default, the
      Max Framerate slider as a real limit, the FPS counter in the title
      bar (see COMPATIBILITY: defaults).
- [x] **Fullscreen (F11)** — `Minecraft.func_152348_aa` and
      `toggleFullscreen`: the `key.fullscreen` binding on a key's first
      press, with or without a screen open (not the press `GuiControls` has
      just bound); the primary display in its desktop mode or in OptiFine's
      Fullscreen Mode (`Config.getDisplayModes` / `checkDisplayMode`);
      CheatBreaker's "Borderless Fullscreen" and "Unfullscreen when
      Unfocused"; the launch size back when it is left; the video option
      and `fullscreen:true` at start-up (2026-11-16). Checked in the
      release build with a hidden window (title screen and in game, both
      kinds); not yet watched on the real screen.
- [ ] **Screenshot key (F2)** — the other half of `func_152348_aa`:
      CheatBreaker's `ScreenShotHelper.saveScreenshot` (shutter sound,
      `screenshots/<date>.png`, the "Saved screenshot [Open] [Copy]
      [Upload]" chat line, "Copy Automatically") is not ported.
- [ ] **Item and achievement hovers in chat** — `SHOW_ITEM` (the stack's
      tooltip from its NBT) and `SHOW_ACHIEVEMENT` (the name, "Achievement"
      and the description) draw nothing yet; needs the achievements.
- [ ] **Chat mod leftovers** — Nick Hider's name in `drawCustomChat` and
      CheatBreaker's branded lines (`ChatLineWrapper` and the logo before
      them) wait on the Nick Hider mod and the WebSocket.
- [x] Capture mode drives the release build: `--hold NAME,ms`, `--press`,
      `--release`, `--move x,y`, `--key`, `--click`, `--rot`, `--pos`,
      `--look yaw,pitch` (also on a server); `--save` writes a `--world`
      save back on closing (otherwise it is only read).

### Earlier (2026-11-15)

- [x] `Chunk`, `RegionFile`, `RegionFileCache`, `AnvilChunkLoader`,
      validated on 38 745 real chunks with a full save round trip.
- [x] Block and item registries; saved worlds rendered; assets read from
      the user's files.
- [x] Title screen, world select, options (video, sounds, chat, language,
      every OptiFine page, shaders, CB resource packs), controls,
      multiplayer screens, pause menu, HUD.
- [x] World generation (biome layers, terrain, surface, caves, ravines,
      superflat) and overworld population, block-exact against 1.7.10;
      `GuiCreateWorld`; `level.dat`; chunk streaming, generation and saving.

## Now — what the game still lacks to play like vanilla

- [ ] **Container screens** — hoppers next (`S2D` type 9,
      `TileEntityHopper` pulling and pushing, which droppers also push
      into), then enchanting, brewing, anvils and beacons. The window
      plumbing is shared by the crafting table, chests, ender chests,
      furnaces and dispensers (window ids, per-window transaction numbers,
      the window's stacks on the player); other `S2D` types are still
      closed at once.
- [ ] **Mobs** — `EntityLiving`, AI tasks, `SpawnerAnimals` (also the
      world-gen pass), the mob renderers and models, melee damage to and
      from the player, knockback; `S0F` in multiplayer; then portals'
      random tick spawning zombie pigmen.
- [ ] **Primed TNT and explosions in single player** — `EntityTNTPrimed`
      (`BlockTNT.func_150114_a` from fire, redstone and flint and steel),
      `Explosion.doExplosionA` / `doExplosionB` on the integrated server's
      world, `RenderTNTPrimed`.
- [ ] **Boats and minecarts** (`ItemBoat.onItemRightClick`,
      `ItemMinecart.onItemUse`, the entities, their riding and their
      renderers).
- [ ] **Redstone** — power, torches, repeaters, comparators (also reading
      chests, furnaces and dispensers, `getComparatorInputOverride`),
      pistons, and `onBlockAdded` of torches / rails (their orientation,
      which a torch's random tick also runs for metadata 0); the random
      ticks of redstone torches, buttons, pressure plates, detector rails
      and tripwire;
      then a powered dispenser's `func_149941_e` (the random slot of
      `func_146017_i`, `BehaviorDefaultDispenseItem` and the
      `IBehaviorDispenseItem` registry of `Bootstrap`) and a dropper's push
      into the inventory in front of it.
- [ ] **Tile entities** — sign text (and `GuiEditSign`, `S33` / `S36`),
      skull type, `S35`; the other special renderers the chunk lists
      already collect (`TileEntitySignRenderer`, the mob spawner's spinning
      mob, `TileEntityRendererPiston`, the enchanting table's book,
      `RenderEndPortal`, the beacon beam, `TileEntitySkullRenderer`). The
      piston's moving block goes through `renderBlockAllFaces`, so it
      should use the chunks' mesher (Clear Glass hides moving glass too).
- [x] **Sky** — `RenderGlobal.renderSky` (the upper plane, the sunrise
      fan, the sun, the moon's phases, the stars, the void and the horizon
      plane, the End's box) and `renderClouds` / `renderCloudsFancy`, with
      OptiFine's Sky, Sun & Moon, Stars, Clouds and Cloud Height and
      CheatBreaker's Show Bottom Sky Layer.
- [ ] **Sky leftovers** — OptiFine's `CustomColorizer` sky / fog colours
      from resource packs; anaglyph colours.
- [ ] **Overlay leftovers** — the nether portal overlay
      (`func_130015_b`, which needs the client player's `timeInPortal`);
      Pack Tweaks' forced ("Static" / "Amplified") vignette and pumpkin
      overlay switch and opacity once the module is ported (the
      Fancy-graphics vignette and the pumpkin blur are done).
- [ ] **Rendering fidelity** — `renderBlockFire`, `renderBlockDoublePlant`
      (the sunflower head and the random offset), `EntityPickupFX`;
      OptiFine's Better Grass; the inventory's leaves icon in Fast
      graphics (`renderBlockAsItem` with the opaque texture); mipmaps for
      the item atlas.
- [ ] **The other particles** — `doSpawnParticle`'s names that spawn
      nothing yet: `largeexplode` / `hugeexplosion` (`EntityLargeExplodeFX`
      and the `EntityHugeExplodeFX` emitter), `fireworksSpark`
      (`EntityFireworkSparkFX`, and `EntityFireworkStarterFX` for
      `S19PacketEntityStatus` 17), `footstep` (`EntityFootStepFX`); a tool breaking
      (`renderBrokenItemStack`'s `iconcrack_` crumbs); other players'
      drowning bubbles (their air, `DataWatcher` 1, is not followed);
      OptiFine's `CustomColorizer` particle colours.
- [ ] **F3 debug screen** and single-player commands (`/weather`,
      `/toggledownfall`, `/gamemode`…).
- [ ] **`MusicTicker`** — the background music.
- [ ] Sleeping in beds (skips the night, resets the weather) and spawn
      points.
- [ ] **The integrated server's saves while playing** — every 900 ticks
      (`MinecraftServer.tick`: `saveAllPlayerData`, `saveAllWorlds`) and
      on pausing (`IntegratedServer.tick`, "Saving and pausing game...").
      A single-player world is saved only on leaving it, and chunks as they
      leave the loaded area, so a crash loses the rest of the session. The
      chunk writer thread keeps these saves off the frame but for building
      the NBT.

## Next

- [ ] **Multiplayer leftovers** — the other `S0E` objects (boats,
      minecarts, TNT, item frames, leash knots, eyes of ender, fireworks,
      fireballs, wither skulls, ender crystals), paintings (`S10`), XP orbs
      (`S11`), other entities'
      potion effects and attributes (the player's own are done), block
      actions (`S24`: note
      blocks, pistons; chests are done), maps (`S34`), statistics (`S37`), tab
      completion (`S3A` / `C14`), an arrow's team check
      (`canAttackPlayer`), riding
      (`S1B` / `C0C`), the end credits and demo screens (`S2B` 4 / 5).
- [ ] **Inventory leftovers** — the potion and enchanted-book creative
      entries, search by every tooltip line, mount health / jump bars,
      touchscreen mode; the firework charge's overlay pass
      (`ItemFireworkCharge`, a multi-pass item drawn single-pass here).
- [ ] **Potion leftovers** — equipment attribute modifiers (a sword's
      attack damage) in single player, the protection enchantments' share
      of the damage cut, throwing splash potions in single player
      (`EntityPotion`), `EntityRenderer`'s boss colour and the End's
      lightmap, the torch flicker of the lightmap.
- [ ] **Population leftovers** — structures inside `populate`
      (`mapFeaturesEnabled`: mineshafts, villages, strongholds, temples)
      and the village flag that skips lakes; `ChunkProviderFlat.populate`;
      the bonus chest.
- [ ] **Sky light across chunks** — generated chunks only have their own
      column sky light; population changes light only chunk-locally too.
- [ ] **Performance leftovers** — population reads every block through a
      hash lookup (a chunk with springs makes ~1 M reads, ~20 ms, on the
      population thread); frustum culling per 16-block render chunk
      (`WorldRenderer.isInFrustum`) rather than per column, and Advanced
      OpenGL's occlusion queries (`advancedOpengl`, OptiFine's
      `ofOcclusionFancy`), which only pay off at long render distances; the
      tile-entity list rebuilt from every chunk each frame; a benchmark
      with a visible window (`MCRS_BENCH_MS` runs in capture mode, whose
      hidden window can't compare graphics APIs or present costs); every
      vertex of entities and held items is still transformed on the CPU
      (`Tess`) where 1.7.10 leaves it to the GPU and keeps models in
      display lists: a player in armour holding a 128-pixel sword costs
      ~30 µs a frame, half of it the sword.
- [ ] **`GuiCreateFlatWorld` / `GuiFlatPresets`** — the Customize button.
- [ ] **Apply the remaining OptiFine options to rendering** as the features
      they control land.
- [ ] **Shader pipeline** — `Shaders` / `ShadersRender` (GLSL → WGSL via
      naga, G-buffers, shadow pass), then `GuiShaderOptions`.
- [ ] **CheatBreaker global settings still without effect** — Hotbar
      Scale, GUI Blur (the blur shader), Hide Foliage, Hide Placed Skulls,
      Show Achievements, the audio / radio and
      Discord settings; Pack Tweaks' Red String ("Colored String", kept in
      the profile: it needs `renderBlockTripWire`). Clear Glass is done.
- [ ] **Mod menu leftovers** — the bug report's text field and sending
      (`DebugInfoHandler.ReportThatBug`; the button and its toggle are
      done), Shift+Tab's `OverlayGui`, the Cooldowns preview in the Mods
      panel (the mod is not ported), and the editor's "GUI Blur".
- [ ] **Skin leftovers** — the account list's and friend list's heads
      (`CheatBreaker.getHeadIcon`: `minotar.net/helm/<name>/32.png`,
      Steve's until then), `--assetsDir` (the cache is always under
      `<gameDir>/assets`), CheatBreaker's own capes and wings (its WebSocket
      cosmetics, "Show CheatBreaker Capes") and `ModuleNickHider`.

## Later

- [ ] **The Nether and the End** — `WorldProviderHell` / `WorldProviderEnd`
      and their generators, `Teleporter`, `BlockPortal.onEntityCollidedWithBlock`
      (`timeInPortal`, the portal overlay), the Nether's lava rules; a lit
      portal takes no one anywhere yet.
- [ ] CheatBreaker HUD modules, cosmetics, friends, emotes (excluding
      `StaffMod`).
- [ ] WebSocket client for the CheatBreaker backend.
- [ ] Achievements and statistics (`StatFileWriter`, the toast).
- [ ] Reference screenshots from the Java client: the reference jar is
      built (`..\Tellinq-CB-1.7.10\target\CheatBreaker-Production.jar`) and
      its server half runs in `tools/mpserver`; running its client needs
      the LWJGL 2 natives and launcher arguments, not set up yet.

## Blocked

- [~] **Asset extraction** — a vanilla `1.7.10.jar` exists in the local
      install and is read at runtime; do not redistribute. `run/` is still
      empty, so the original launch configuration is not recoverable.

## Not planned

- CheatBreaker `StaffMod` family (anti-cheat evasion).
- CheatBreaker's checksum layer on encrypted CheatBreaker servers
  (`NetworkManager.enableEncryption` adds `CB|INIT`, `CB|PING` /
  `CB|PONG`, `CBOutboundChannel`, `CBChannelInboundHandlerAdap` and
  `CBPingInboundHandler` when the server pinged as protocol −1332): only
  CheatBreaker's own servers, now gone, spoke it. The encryption itself
  is ported.
- Twitch streaming, OBS capture.
- Mojang Realms.
- The obfuscation tooling in `obf/` — the checked-in source is already a
  deobfuscated remap, so it has no bearing on the port.
