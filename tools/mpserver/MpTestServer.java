import com.cheatbreaker.client.CheatBreaker;
import com.cheatbreaker.client.config.GlobalSettings;
import com.cheatbreaker.client.event.EventBus;
import com.cheatbreaker.client.module.ModuleManager;
import com.cheatbreaker.client.module.data.Setting;
import com.cheatbreaker.client.module.impl.normal.vanilla.ModuleParticles;
import com.cheatbreaker.client.module.impl.staff.impl.StaffModuleProjectileModifiers;
import com.cheatbreaker.client.module.impl.staff.impl.StaffModuleXray;
import com.mojang.authlib.Agent;
import com.mojang.authlib.GameProfile;
import com.mojang.authlib.GameProfileRepository;
import com.mojang.authlib.ProfileLookupCallback;
import com.mojang.authlib.exceptions.AuthenticationException;
import com.mojang.authlib.exceptions.AuthenticationUnavailableException;
import com.mojang.authlib.minecraft.MinecraftProfileTexture;
import com.mojang.authlib.minecraft.MinecraftSessionService;
import io.netty.channel.ChannelFuture;
import net.minecraft.client.Minecraft;
import net.minecraft.client.settings.GameSettings;
import net.minecraft.crash.CrashReport;
import net.minecraft.entity.player.EntityPlayerMP;
import net.minecraft.init.Bootstrap;
import net.minecraft.network.EnumConnectionState;
import net.minecraft.network.NetHandlerPlayServer;
import net.minecraft.network.NetworkManager;
import net.minecraft.network.NetworkSystem;
import net.minecraft.network.Packet;
import net.minecraft.network.play.client.C0DPacketCloseWindow;
import net.minecraft.network.play.client.C0EPacketClickWindow;
import net.minecraft.network.play.client.C10PacketCreativeInventoryAction;
import net.minecraft.network.play.server.S32PacketConfirmTransaction;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.management.ServerConfigurationManager;
import net.minecraft.server.network.NetHandlerHandshakeTCP;
import net.minecraft.src.Config;
import net.minecraft.util.ChatComponentTranslation;
import net.minecraft.util.ChunkCoordinates;
import net.minecraft.util.CryptManager;
import net.minecraft.util.IChatComponent;
import net.minecraft.world.EnumDifficulty;
import net.minecraft.world.WorldServer;
import net.minecraft.world.WorldSettings;
import net.minecraft.world.WorldType;
import org.apache.logging.log4j.LogManager;
import org.apache.logging.log4j.Logger;
import sun.misc.Unsafe;

import java.io.BufferedReader;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStreamReader;
import java.io.RandomAccessFile;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.Proxy;
import java.net.SocketAddress;
import java.nio.charset.StandardCharsets;
import java.nio.file.FileVisitResult;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.SimpleFileVisitor;
import java.nio.file.attribute.BasicFileAttributes;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Random;
import java.util.concurrent.ConcurrentLinkedQueue;

/**
 * Headless Minecraft 1.7.10 multiplayer server (protocol 5) for testing a client.
 *
 * Everything game related (worlds, chunk generation/storage, entities, the network stack, login,
 * play handler, commands) is the code in the CheatBreaker 1.7.10 jar: this class is only the
 * MinecraftServer subclass that the jar lacks (it has IntegratedServer but no DedicatedServer),
 * a ServerConfigurationManager subclass, a console, and stubs for the client-only singletons that
 * CheatBreaker/OptiFine hooks read from shared code (see installClientStubs).
 *
 * Machine-readable lines on stdout (no timestamp prefix):
 *   READY &lt;port&gt;              the first server tick ran; the port accepts connections
 *   EVENT JOIN &lt;name&gt; ...      a player finished logging in
 *   EVENT CHAT &lt;name&gt;: &lt;msg&gt;  a player chat message (not commands)
 *   EVENT LEAVE &lt;name&gt;         a player left
 *   STOPPED                    worlds and players saved, process exiting (code 0)
 */
public class MpTestServer extends MinecraftServer {
    private static final Logger LOG = LogManager.getLogger("MpTestServer");

    static final String USAGE =
        "usage: MpTestServer [port] [gamemode] [world-type] [seed] [options]\n"
        + "  --port N              TCP port (default 25565; 0 = pick a free one, see READY line)\n"
        + "  --host ADDR           bind address (default 127.0.0.1)\n"
        + "  --gamemode M          survival|creative|adventure or 0|1|2 (default survival)\n"
        + "  --world-type T        default|flat|largeBiomes|amplified (default default)\n"
        + "  --seed S              number or text (default random); only used when the world is created\n"
        + "  --generator STR       flat world preset, e.g. 2;7,2x3,2;1; (default: vanilla flat preset)\n"
        + "  --world NAME          world folder inside the server folder (default world)\n"
        + "  --reset               delete that world folder first (it must contain level.dat)\n"
        + "  --view-distance N     chunks (default 10, clamped to 3..32)\n"
        + "  --difficulty D        peaceful|easy|normal|hard or 0..3 (default easy)\n"
        + "  --max-players N       (default 8)\n"
        + "  --prepare-radius B    blocks around spawn generated before READY (default 192 = vanilla)\n"
        + "  --motd TEXT           server list message\n"
        + "  --no-commands         only ops may run commands (default: every player may)\n"
        + "  --no-force-gamemode   returning players keep the game mode saved in their player data\n"
        + "  --no-flight           kick players that float, like vanilla allow-flight=false\n"
        + "  --no-monsters / --no-animals / --no-pvp / --no-structures\n"
        + "  --console-file FILE   also run command lines appended to FILE (it is emptied at start)\n"
        + "  --stop-on-eof         stop the server when stdin is closed\n"
        + "  --online              online mode: encryption on; a local session service lets every\n"
        + "                        join through and prints EVENT AUTH <name> <serverHash>\n"
        + "Console commands are read from stdin (and --console-file); 'stop' saves and exits.";

    /** Command-line options. */
    static final class Options {
        String host = "127.0.0.1";
        int port = 25565;
        WorldSettings.GameType gameMode = WorldSettings.GameType.SURVIVAL;
        WorldType worldType = WorldType.DEFAULT;
        String seed = "";
        String generator = "";
        String world = "world";
        boolean reset;
        int viewDistance = 10;
        EnumDifficulty difficulty = EnumDifficulty.EASY;
        int maxPlayers = 8;
        int prepareRadius = 192;
        String motd = "MpTestServer (1.7.10)";
        boolean commandsForAll = true;
        boolean forceGameMode = true;
        boolean allowFlight = true;
        boolean monsters = true;
        boolean animals = true;
        boolean pvp = true;
        boolean structures = true;
        String consoleFile;
        boolean stopOnEof;
        boolean online;
        boolean help;
        File dir = new File(".").getAbsoluteFile().getParentFile();

        static Options parse(String[] args) {
            Options o = new Options();
            String[] positional = {"port", "gamemode", "world-type", "seed"};
            int pos = 0;
            for (int i = 0; i < args.length; i++) {
                String a = args[i];
                String key;
                String val = null;
                if (a.startsWith("--")) {
                    key = a.substring(2);
                    int eq = key.indexOf('=');
                    if (eq >= 0) {
                        val = key.substring(eq + 1);
                        key = key.substring(0, eq);
                    }
                    if (o.flag(key)) {
                        if (val != null) throw new IllegalArgumentException("--" + key + " takes no value");
                        continue;
                    }
                    if (val == null) {
                        if (i + 1 >= args.length) throw new IllegalArgumentException("missing value for --" + key);
                        val = args[++i];
                    }
                } else if (a.equals("-h") || a.equals("/?")) {
                    o.help = true;
                    continue;
                } else {
                    if (pos >= positional.length) throw new IllegalArgumentException("unexpected argument: " + a);
                    key = positional[pos++];
                    val = a;
                }
                o.option(key, val);
            }
            return o;
        }

        private boolean flag(String key) {
            switch (key) {
                case "help": help = true; return true;
                case "reset": reset = true; return true;
                case "stop-on-eof": stopOnEof = true; return true;
                case "online": online = true; return true;
                case "no-commands": commandsForAll = false; return true;
                case "no-force-gamemode": forceGameMode = false; return true;
                case "no-flight": allowFlight = false; return true;
                case "no-monsters": monsters = false; return true;
                case "no-animals": animals = false; return true;
                case "no-pvp": pvp = false; return true;
                case "no-structures": structures = false; return true;
                default: return false;
            }
        }

        private void option(String key, String val) {
            try {
                switch (key) {
                    case "port":
                        port = Integer.parseInt(val);
                        if (port < 0 || port > 65535) throw new IllegalArgumentException("bad port " + val);
                        break;
                    case "host": host = val; break;
                    case "gamemode": case "game-mode": case "mode": gameMode = parseGameMode(val); break;
                    case "world-type": case "level-type": case "type":
                        worldType = WorldType.parseWorldType(val);
                        if (worldType == null) throw new IllegalArgumentException("unknown world type " + val);
                        break;
                    case "seed": seed = val; break;
                    case "generator": case "generator-settings": generator = val; break;
                    case "world": case "level-name": world = val; break;
                    case "view-distance": viewDistance = Integer.parseInt(val); break;
                    case "difficulty": difficulty = parseDifficulty(val); break;
                    case "max-players": maxPlayers = Integer.parseInt(val); break;
                    case "prepare-radius": prepareRadius = Integer.parseInt(val); break;
                    case "motd": motd = val; break;
                    case "console-file": consoleFile = val; break;
                    default: throw new IllegalArgumentException("unknown option --" + key);
                }
            } catch (NumberFormatException e) {
                throw new IllegalArgumentException("--" + key + ": not a number: " + val);
            }
        }

        static WorldSettings.GameType parseGameMode(String s) {
            switch (s.toLowerCase()) {
                case "0": case "s": case "survival": return WorldSettings.GameType.SURVIVAL;
                case "1": case "c": case "creative": return WorldSettings.GameType.CREATIVE;
                case "2": case "a": case "adventure": return WorldSettings.GameType.ADVENTURE;
                default: throw new IllegalArgumentException("unknown game mode " + s);
            }
        }

        static EnumDifficulty parseDifficulty(String s) {
            switch (s.toLowerCase()) {
                case "0": case "p": case "peaceful": return EnumDifficulty.PEACEFUL;
                case "1": case "e": case "easy": return EnumDifficulty.EASY;
                case "2": case "n": case "normal": return EnumDifficulty.NORMAL;
                case "3": case "h": case "hard": return EnumDifficulty.HARD;
                default: throw new IllegalArgumentException("unknown difficulty " + s);
            }
        }
    }

    // ------------------------------------------------------------------------------------------
    // Offline auth: no Mojang web requests at all (PlayerProfileCache would otherwise query
    // api.mojang.com for every unknown name, e.g. for /op or player heads, even in offline mode).

    static final GameProfileRepository OFFLINE_PROFILES = new GameProfileRepository() {
        public void findProfilesByNames(String[] names, Agent agent, ProfileLookupCallback callback) {
            for (String name : names) {
                callback.onProfileLookupFailed(new GameProfile(null, name), new Exception("offline test server"));
            }
        }
    };

    static final MinecraftSessionService OFFLINE_SESSIONS = new MinecraftSessionService() {
        public void joinServer(GameProfile profile, String token, String serverId) throws AuthenticationException {
            throw new AuthenticationUnavailableException("offline test server");
        }

        public GameProfile hasJoinedServer(GameProfile profile, String serverId) throws AuthenticationUnavailableException {
            throw new AuthenticationUnavailableException("offline test server");
        }

        public Map<MinecraftProfileTexture.Type, MinecraftProfileTexture> getTextures(GameProfile profile, boolean secure) {
            return new HashMap<MinecraftProfileTexture.Type, MinecraftProfileTexture>();
        }

        public GameProfile fillProfileProperties(GameProfile profile, boolean secure) {
            return profile;
        }
    };

    /** --online: the vanilla encrypted login, with hasJoinedServer answered locally. */
    static final MinecraftSessionService TEST_SESSIONS = new MinecraftSessionService() {
        public void joinServer(GameProfile profile, String token, String serverId) throws AuthenticationException {
            throw new AuthenticationUnavailableException("test session service");
        }

        public GameProfile hasJoinedServer(GameProfile profile, String serverId) {
            stdout("EVENT AUTH " + profile.getName() + " " + serverId);
            java.util.UUID id = java.util.UUID.nameUUIDFromBytes(("OfflinePlayer:" + profile.getName()).getBytes(StandardCharsets.UTF_8));
            return new GameProfile(id, profile.getName());
        }

        public Map<MinecraftProfileTexture.Type, MinecraftProfileTexture> getTextures(GameProfile profile, boolean secure) {
            return new HashMap<MinecraftProfileTexture.Type, MinecraftProfileTexture>();
        }

        public GameProfile fillProfileProperties(GameProfile profile, boolean secure) {
            return profile;
        }
    };

    // ------------------------------------------------------------------------------------------

    final Options opts;
    final ConcurrentLinkedQueue<String> pendingCommands = new ConcurrentLinkedQueue<String>();
    private int boundPort;
    private volatile boolean announcedReady;
    private volatile boolean startFailed;
    private volatile boolean crashed;
    volatile boolean stoppedCleanly;
    volatile boolean exiting;

    MpTestServer(Options o) {
        super(o.dir, Proxy.NO_PROXY); // the "saves" folder is the server folder: worlds live in <dir>/<world>
        this.opts = o;
        setFolderName(o.world);
        setWorldName(o.world);
        setBuildLimit(256);
        setDemo(false);
        canCreateBonusChest(false);
        func_152361_a(new MpPlayerList(this));
        try {
            setField(this, MinecraftServer.class, "field_147144_o", new MpNetworkSystem(this));
        } catch (Exception e) {
            throw new IllegalStateException("could not install the network system", e);
        }
    }

    /** DedicatedServer.startServer, minus server.properties/GUI/query/rcon. */
    @Override
    protected boolean startServer() throws IOException {
        LOG.info("Starting MpTestServer: Minecraft 1.7.10 server code from the CheatBreaker jar (protocol 5, offline mode)");
        setOnlineMode(opts.online);
        if (opts.online) LOG.info("Online mode: logins are encrypted (local session service)");
        setCanSpawnAnimals(opts.animals);
        setCanSpawnNPCs(true);
        setAllowPvp(opts.pvp);
        setAllowFlight(opts.allowFlight);
        setMOTD(opts.motd);
        func_143006_e(0); // no idle kick
        LOG.info("Generating keypair");
        setKeyPair(CryptManager.createNewKeyPair());
        LOG.info("Starting Minecraft server on " + opts.host + ":" + opts.port);
        try {
            func_147137_ag().addLanEndpoint(InetAddress.getByName(opts.host), opts.port);
        } catch (Throwable t) { // netty rethrows BindException undeclared
            LOG.warn("**** FAILED TO BIND TO PORT!");
            LOG.warn("The exception was: " + t);
            startFailed = true;
            return false;
        }
        boundPort = findBoundPort();
        if (opts.reset) {
            resetWorldFolder();
        }

        long seed = new Random().nextLong();
        if (opts.seed.length() > 0) {
            try {
                long parsed = Long.parseLong(opts.seed);
                if (parsed != 0L) seed = parsed;
            } catch (NumberFormatException e) {
                seed = opts.seed.hashCode();
            }
        }
        long t0 = System.nanoTime();
        loadAllWorlds(getFolderName(), getWorldName(), seed, opts.worldType, opts.generator);
        WorldServer overworld = worldServers[0];
        ChunkCoordinates spawn = overworld.getSpawnPoint();
        LOG.info(String.format(Locale.ROOT, "Done (%.3fs)! world=%s type=%s seed=%d spawn=%d,%d,%d gamemode=%s difficulty=%s view-distance=%d",
            (System.nanoTime() - t0) / 1e9, new File(opts.dir, getFolderName()), overworld.getWorldInfo().getTerrainType().getWorldTypeName(),
            overworld.getSeed(), spawn.posX, spawn.posY, spawn.posZ, opts.gameMode.getName(), overworld.difficultySetting,
            getConfigurationManager().getViewDistance()));
        return true;
    }

    /** Vanilla's spawn-area preparation with a configurable radius (vanilla: 192 blocks = 625 chunks). */
    @Override
    protected void initialWorldChunkLoad() {
        int radius = Math.max(0, opts.prepareRadius);
        int side = 2 * (radius / 16) + 1;
        int done = 0;
        setUserMessage("menu.generatingTerrain");
        LOG.info("Preparing start region for level 0 (" + side * side + " chunks)");
        WorldServer world = worldServers[0];
        ChunkCoordinates spawn = world.getSpawnPoint();
        long last = getSystemTimeMillis();
        for (int dx = -radius; dx <= radius && isServerRunning(); dx += 16) {
            for (int dz = -radius; dz <= radius && isServerRunning(); dz += 16) {
                long now = getSystemTimeMillis();
                if (now - last > 1000L) {
                    outputPercentRemaining("Preparing spawn area", done * 100 / (side * side));
                    last = now;
                }
                ++done;
                world.theChunkProviderServer.loadChunk(spawn.posX + dx >> 4, spawn.posZ + dz >> 4);
            }
        }
        clearCurrentTask();
    }

    /** Like DedicatedServer: run queued console commands on the server thread after each tick. */
    @Override
    public void updateTimeLightAndEntities() {
        super.updateTimeLightAndEntities();
        if (!announcedReady) {
            announcedReady = true;
            stdout("READY " + boundPort);
        }
        String line;
        while ((line = pendingCommands.poll()) != null) {
            executeConsoleLine(line);
        }
    }

    private void executeConsoleLine(String raw) {
        String line = raw.replace("﻿", "").trim();
        if (line.isEmpty() || line.startsWith("#")) return;
        stdout("> " + line);
        try {
            String[] w = line.split("\\s+");
            if (w[0].equals("setslot") && w.length >= 5) {
                // setslot <player> <inventory index> <item id> <count> [damage [ench:lvl ...]]: puts the
                // stack straight in (vanilla /give throws it at the player's feet).
                EntityPlayerMP pl = getConfigurationManager().func_152612_a(w[1]);
                if (pl == null) {
                    stdout("SETSLOT no player " + w[1]);
                    return;
                }
                int count = Integer.parseInt(w[4]);
                net.minecraft.item.ItemStack s = count <= 0 ? null : new net.minecraft.item.ItemStack(
                    net.minecraft.item.Item.getItemById(Integer.parseInt(w[3])), count, w.length > 5 ? Integer.parseInt(w[5]) : 0);
                // [enchantment:level ...] after the damage; slots 36-39 are the armour (boots first).
                for (int i = 6; s != null && i < w.length; i++) {
                    String[] e = w[i].split(":");
                    s.addEnchantment(net.minecraft.enchantment.Enchantment.enchantmentsList[Integer.parseInt(e[0])], Integer.parseInt(e[1]));
                }
                pl.inventory.setInventorySlotContents(Integer.parseInt(w[2]), s);
                stdout("SETSLOT " + w[1] + " " + w[2] + "=" + MpPlayHandler.stack(s));
                return;
            }
            getCommandManager().executeCommand(this, line); // output arrives via addChatMessage (logged)
        } catch (Throwable t) {
            LOG.error("Console command failed: " + line, t);
        }
    }

    @Override public boolean canStructuresSpawn() { return opts.structures; }
    @Override public WorldSettings.GameType getGameType() { return opts.gameMode; }
    @Override public EnumDifficulty func_147135_j() { return opts.difficulty; }
    @Override public boolean isHardcore() { return false; }
    @Override public int func_110455_j() { return 4; }             // op permission level
    @Override public boolean func_152363_m() { return true; }      // broadcast rcon output to ops
    @Override public boolean isDedicatedServer() { return true; }  // also registers stop/save-all/op/kick/list/...
    @Override public boolean isCommandBlockEnabled() { return true; }
    @Override public String shareToLAN(WorldSettings.GameType type, boolean cheats) { return ""; }
    @Override public boolean isSnooperEnabled() { return false; }  // never contact snoop.minecraft.net
    @Override public boolean getForceGamemode() { return opts != null && opts.forceGameMode; }
    @Override protected boolean allowSpawnMonsters() { return opts.monsters; }
    @Override protected File getDataDirectory() { return opts.dir; }
    @Override public GameProfileRepository func_152359_aw() { return OFFLINE_PROFILES; }
    @Override public MinecraftSessionService func_147130_as() { return opts != null && opts.online ? TEST_SESSIONS : OFFLINE_SESSIONS; }

    @Override
    protected void finalTick(CrashReport report) {
        if (report != null) {
            crashed = true;
            LOG.error("Server crashed: " + report.getDescription() + ": " + report.getCrashCause());
        }
    }

    @Override
    public void stopServer() {
        super.stopServer();
        stoppedCleanly = true;
    }

    /** Called last by MinecraftServer.run(); the File IO thread is not a daemon, so exit like DedicatedServer. */
    @Override
    protected void systemExitNow() {
        exiting = true;
        int code = crashed || startFailed || !stoppedCleanly ? 1 : 0;
        stdout(code == 0 ? "STOPPED" : "STOPPED (exit code " + code + ")");
        System.exit(code);
    }

    private int findBoundPort() {
        try {
            Field f = NetworkSystem.class.getDeclaredField("endpoints");
            f.setAccessible(true);
            List<?> endpoints = (List<?>) f.get(func_147137_ag());
            synchronized (endpoints) {
                for (Object o : endpoints) {
                    SocketAddress a = ((ChannelFuture) o).channel().localAddress();
                    if (a instanceof InetSocketAddress) return ((InetSocketAddress) a).getPort();
                }
            }
        } catch (Exception e) {
            LOG.warn("Could not read the bound port: " + e);
        }
        return opts.port;
    }

    private void resetWorldFolder() throws IOException {
        File base = opts.dir.getCanonicalFile();
        File worldDir = new File(base, getFolderName()).getCanonicalFile();
        if (!worldDir.exists()) return;
        if (!base.equals(worldDir.getParentFile()) || !new File(worldDir, "level.dat").isFile()) {
            LOG.warn("--reset: " + worldDir + " is not a world folder directly inside " + base + "; not deleting it");
            return;
        }
        LOG.info("--reset: deleting " + worldDir);
        Files.walkFileTree(worldDir.toPath(), new SimpleFileVisitor<Path>() {
            @Override
            public FileVisitResult visitFile(Path file, BasicFileAttributes attrs) throws IOException {
                Files.delete(file);
                return FileVisitResult.CONTINUE;
            }

            @Override
            public FileVisitResult postVisitDirectory(Path d, IOException e) throws IOException {
                if (e != null) throw e;
                Files.delete(d);
                return FileVisitResult.CONTINUE;
            }
        });
    }

    static synchronized void stdout(String line) {
        System.out.println(line);
        System.out.flush();
    }

    static String text(Object o) {
        return o instanceof IChatComponent ? ((IChatComponent) o).getUnformattedText() : String.valueOf(o);
    }

    /** A disconnect reason as text; an untranslated key is shown with its arguments. */
    static String reason(IChatComponent c) {
        if (c == null) return "(no reason)";
        String s = c.getUnformattedText();
        if (c instanceof ChatComponentTranslation) {
            ChatComponentTranslation t = (ChatComponentTranslation) c;
            if (s.isEmpty() || s.equals(t.getKey())) {
                StringBuilder b = new StringBuilder(t.getKey());
                for (Object a : t.getFormatArgs()) b.append(' ').append(text(a));
                return b.toString();
            }
        }
        return s;
    }

    // ------------------------------------------------------------------------------------------

    /**
     * The jar's NetworkSystem (same TCP pipeline and handlers). Its tick also logs connections that
     * die before the login handler takes over: vanilla's handshake handler drops those silently,
     * e.g. a malformed or unknown handshake packet ("Internal Exception: ...").
     */
    static final class MpNetworkSystem extends NetworkSystem {
        private final List<?> managers;

        MpNetworkSystem(MinecraftServer server) throws Exception {
            super(server);
            Field f = NetworkSystem.class.getDeclaredField("networkManagers");
            f.setAccessible(true);
            managers = (List<?>) f.get(this);
        }

        @Override
        public void networkTick() {
            synchronized (managers) {
                for (Object o : managers) {
                    NetworkManager m = (NetworkManager) o;
                    if (!m.isChannelOpen() && m.getNetHandler() instanceof NetHandlerHandshakeTCP) {
                        LOG.info("Connection from " + m.getSocketAddress() + " closed during the handshake: " + reason(m.getExitMessage()));
                    }
                }
            }
            super.networkTick(); // removes closed connections, runs the login/play handlers
        }
    }

    // ------------------------------------------------------------------------------------------

    /** The player list: ServerConfigurationManager is abstract; this is a DedicatedPlayerList without the files. */
    static final class MpPlayerList extends ServerConfigurationManager {
        MpPlayerList(MpTestServer server) {
            super(server);
            func_152611_a(server.opts.viewDistance);
            this.maxPlayers = server.opts.maxPlayers;
            setWhiteListEnabled(false);
            setCommandsAllowedForAll(server.opts.commandsForAll);
            if (server.opts.forceGameMode) {
                func_152604_a(server.opts.gameMode); // applied to every player at login
            }
        }

        @Override
        public void playerLoggedIn(EntityPlayerMP player) {
            super.playerLoggedIn(player);
            stdout(String.format(Locale.ROOT, "EVENT JOIN %s uuid=%s eid=%d pos=%.3f,%.3f,%.3f gamemode=%s", player.getCommandSenderName(),
                player.getUniqueID(), player.getEntityId(), player.posX, player.posY, player.posZ,
                player.theItemInWorldManager.getGameType().getName()));
        }

        @Override
        public void playerLoggedOut(EntityPlayerMP player) {
            super.playerLoggedOut(player);
            StringBuilder inv = new StringBuilder();
            for (int i = 0; i < player.inventory.mainInventory.length; i++) {
                net.minecraft.item.ItemStack s = player.inventory.mainInventory[i];
                if (s != null) inv.append(' ').append(i).append('=').append(net.minecraft.item.Item.getIdFromItem(s.getItem()))
                    .append('x').append(s.stackSize);
            }
            StringBuilder ender = new StringBuilder();
            net.minecraft.inventory.InventoryEnderChest ec = player.getInventoryEnderChest();
            for (int i = 0; i < ec.getSizeInventory(); i++) {
                net.minecraft.item.ItemStack s = ec.getStackInSlot(i);
                if (s != null) ender.append(' ').append(i).append('=').append(net.minecraft.item.Item.getIdFromItem(s.getItem()))
                    .append('x').append(s.stackSize);
            }
            stdout(String.format(Locale.ROOT, "EVENT LEAVE %s pos=%.3f,%.3f,%.3f yaw=%.1f pitch=%.1f health=%.1f held=%d inv=[%s ] ender=[%s ]",
                player.getCommandSenderName(), player.posX, player.posY, player.posZ, player.rotationYaw,
                player.rotationPitch, player.getHealth(), player.inventory.currentItem, inv, ender));
        }

        @Override
        public void updateTimeAndWeatherForPlayer(EntityPlayerMP player, WorldServer world) {
            // Called by initializeConnectionToPlayer right after setPlayerLocation: the login's
            // handler has all its state by now.
            if (!(player.playerNetServerHandler instanceof MpPlayHandler)) {
                try {
                    MpPlayHandler.install(player);
                } catch (Exception e) {
                    LOG.error("Cannot install the logging play handler", e);
                }
            }
            super.updateTimeAndWeatherForPlayer(player, world);
        }

        @Override
        public void func_148544_a(IChatComponent message, boolean isChat) {
            super.func_148544_a(message, isChat); // logs it and sends it to every player
            if (message instanceof ChatComponentTranslation) {
                ChatComponentTranslation t = (ChatComponentTranslation) message;
                Object[] args = t.getFormatArgs();
                if ("chat.type.text".equals(t.getKey()) && args.length >= 2) {
                    stdout("EVENT CHAT " + text(args[0]) + ": " + text(args[1]));
                }
            }
        }
    }

    /**
     * The jar's play handler, reporting the container packets a client sends: EVENT CLICK (C0E),
     * EVENT CREATIVE (C10), EVENT CLOSE (C0D), and EVENT TRANSACTION for each S32 the server
     * answers a click with (accepted=false: its slotClick returned another stack than the client).
     */
    static final class MpPlayHandler extends NetHandlerPlayServer {
        MpPlayHandler(MinecraftServer s, NetworkManager m, EntityPlayerMP p) {
            super(s, m, p); // never runs: install() copies the handler the login made
        }

        static void install(EntityPlayerMP player) throws Exception {
            NetHandlerPlayServer old = player.playerNetServerHandler;
            MpPlayHandler h = blank(MpPlayHandler.class);
            for (Field f : NetHandlerPlayServer.class.getDeclaredFields()) {
                if (Modifier.isStatic(f.getModifiers())) continue;
                f.setAccessible(true);
                f.set(h, f.get(old));
            }
            old.netManager.setNetHandler(h);
            player.playerNetServerHandler = h;
        }

        static String stack(net.minecraft.item.ItemStack s) {
            return s == null ? "-" : net.minecraft.item.Item.getIdFromItem(s.getItem()) + ":" + s.getItemDamage() + "x" + s.stackSize;
        }

        @Override
        public void sendPacket(Packet p) {
            if (p instanceof S32PacketConfirmTransaction) {
                S32PacketConfirmTransaction t = (S32PacketConfirmTransaction) p;
                stdout(String.format(Locale.ROOT, "EVENT TRANSACTION window=%d action=%d accepted=%b",
                    t.func_148889_c(), t.func_148890_d(), t.func_148888_e()));
            }
            super.sendPacket(p);
        }

        @Override
        public void processClickWindow(C0EPacketClickWindow p) {
            stdout(String.format(Locale.ROOT, "EVENT CLICK window=%d slot=%d button=%d mode=%d action=%d item=%s",
                p.func_149548_c(), p.func_149544_d(), p.func_149543_e(), p.func_149542_h(), p.func_149547_f(),
                stack(p.func_149546_g())));
            super.processClickWindow(p);
        }

        @Override
        public void processCreativeInventoryAction(C10PacketCreativeInventoryAction p) {
            stdout(String.format(Locale.ROOT, "EVENT CREATIVE slot=%d item=%s", p.func_149627_c(), stack(p.func_149625_d())));
            super.processCreativeInventoryAction(p);
        }

        @Override
        public void processCloseWindow(C0DPacketCloseWindow p) {
            stdout("EVENT CLOSE");
            super.processCloseWindow(p);
        }
    }

    // ------------------------------------------------------------------------------------------
    // Client-only state that CheatBreaker / OptiFine hooks read from code the server runs.

    private static final Unsafe UNSAFE;

    static {
        try {
            Field f = Unsafe.class.getDeclaredField("theUnsafe");
            f.setAccessible(true);
            UNSAFE = (Unsafe) f.get(null);
        } catch (Exception e) {
            throw new ExceptionInInitializerError(e);
        }
    }

    /** An instance whose constructor never ran: every field is null / 0 / false. */
    @SuppressWarnings("unchecked")
    static <T> T blank(Class<T> c) throws InstantiationException {
        return (T) UNSAFE.allocateInstance(c);
    }

    static void setField(Object target, Class<?> owner, String name, Object value) throws Exception {
        Field f = owner.getDeclaredField(name);
        f.setAccessible(true);
        if (Modifier.isStatic(f.getModifiers()) && Modifier.isFinal(f.getModifiers())) {
            UNSAFE.putObjectVolatile(UNSAFE.staticFieldBase(f), UNSAFE.staticFieldOffset(f), value);
        } else {
            f.set(Modifier.isStatic(f.getModifiers()) ? null : target, value);
        }
    }

    static Setting setting(String name, Object value) throws Exception {
        Setting s = new Setting(name);
        setField(s, Setting.class, "value", value);
        return s;
    }

    /**
     * Hooks the server reaches (all would otherwise throw NullPointerException):
     *  - Profiler.startSection: Config.getGameSettings().showDebugInfo (OptiFine) - every tick;
     *    PlayerManager: Config.isLazyChunkLoading(); CrashReporter: gameSettings.snooperEnabled.
     *  - World.updateLightByType: CheatBreaker globalSettings enableFpsBoost && fullBright -> skip all
     *    light updates (both default to true in the client!). Here both are false = vanilla lighting.
     *  - Block.getLightValue / getRenderBlockPass: moduleManager.staffModuleXray.shouldRender.
     *  - Block.addCollisionBoxesToList: CheatBreaker eventBus.handleEvent(CollisionEvent).
     *  - Entity.onEntityUpdate (sprinting): moduleManager.particlesMod.isEnabled().
     *  - EntityPotion gravity/speed/offset: moduleManager.potionAbuse.isEnabled().
     *  - EntityPlayer.attackTargetEntityWithCurrentItem: Minecraft.getMinecraft().isSingleplayer() and
     *    particlesMod.attacking/damaged settings.
     * Every module is disabled, so each hook takes its vanilla branch.
     */
    static void installClientStubs() throws Exception {
        // Minecraft.getMinecraft() != null, isSingleplayer() == false. Its static init only allocates.
        Minecraft mc = blank(Minecraft.class);
        // NetworkManager.enableEncryption (--online): currentServerData.isCheatBreakerServer() decides whether
        // the CB|INIT / CB|PING checksum layer goes on. version 0 = a plain server = the vanilla pipeline.
        mc.currentServerData = new net.minecraft.client.multiplayer.ServerData("test", "localhost");
        setField(null, Minecraft.class, "theMinecraft", mc);
        // OptiFine settings: showDebugInfo, ofLazyChunkLoading, snooperEnabled all false. Not initGameSettings():
        // that queries the LWJGL display.
        setField(null, Config.class, "gameSettings", blank(GameSettings.class));

        GlobalSettings globalSettings = blank(GlobalSettings.class);
        globalSettings.enableFpsBoost = setting("Enable FPS Boost", Boolean.FALSE);
        globalSettings.fullBright = setting("Fullbright", Boolean.FALSE);
        setField(globalSettings, GlobalSettings.class, "settingsList", new ArrayList<Setting>());

        ModuleParticles particles = blank(ModuleParticles.class); // enabled == false
        particles.sprintingParticles = setting("Show Sprinting Particles", Boolean.TRUE);
        particles.blockBreakingParticles = setting("Show Block Breaking Particles", Boolean.TRUE);
        particles.damaged = setting("Show When Damaged", "Vanilla");
        particles.attacking = setting("Show When Attacking", "Vanilla");
        particles.critParticles = setting("Crit Particles", "Vanilla");
        particles.critParticlesMultiplier = setting("Crit Multiplier", 1.0F);
        particles.sharpnessParticles = setting("Sharpness Particles", "Vanilla");
        particles.sharpnessParticlesMultiplier = setting("Sharpness Multiplier", 1.0F);
        setField(particles, ModuleParticles.class.getSuperclass(), "settingsList", new ArrayList<Setting>());

        StaffModuleXray xray = blank(StaffModuleXray.class); // enabled == false -> shouldRender(id, v) == v
        setField(xray, StaffModuleXray.class, "blocks", new ArrayList<Integer>());
        StaffModuleProjectileModifiers projectiles = blank(StaffModuleProjectileModifiers.class); // disabled

        ModuleManager modules = blank(ModuleManager.class);
        setField(modules, ModuleManager.class, "playerMods", new ArrayList<Object>());
        setField(modules, ModuleManager.class, "staffMods", new ArrayList<Object>());
        setField(modules, ModuleManager.class, "particlesMod", particles);
        setField(modules, ModuleManager.class, "potionAbuse", projectiles);
        setField(modules, ModuleManager.class, "staffModuleXray", xray);

        CheatBreaker cb = blank(CheatBreaker.class);
        setField(cb, CheatBreaker.class, "globalSettings", globalSettings);
        setField(cb, CheatBreaker.class, "eventBus", new EventBus()); // no listeners: nothing cancels collisions
        setField(cb, CheatBreaker.class, "moduleManager", modules);
        setField(null, CheatBreaker.class, "instance", cb);

        // Fail fast if a field name or behaviour differs in this build of the jar.
        if (Minecraft.getMinecraft() == null || Minecraft.getMinecraft().isSingleplayer()
            || Config.getGameSettings() == null || Config.isLazyChunkLoading()
            || (Boolean) CheatBreaker.getInstance().getGlobalSettings().enableFpsBoost.getValue()
            || !CheatBreaker.getInstance().getModuleManager().staffModuleXray.shouldRender(1, true)
            || CheatBreaker.getInstance().getModuleManager().particlesMod.isEnabled()
            || CheatBreaker.getInstance().getModuleManager().potionAbuse.isEnabled()) {
            throw new IllegalStateException("client stubs did not take effect");
        }
    }

    // ------------------------------------------------------------------------------------------

    /** Feeds lines appended to a file into the console queue (for shells that cannot keep a stdin pipe open). */
    static void startConsoleFileReader(final MpTestServer server, final File file) throws IOException {
        new FileOutputStream(file).close(); // create / empty it
        Thread t = new Thread("Console file reader") {
            @Override
            public void run() {
                long pos = 0;
                ByteArrayOutputStream partial = new ByteArrayOutputStream();
                while (true) {
                    try {
                        long len = file.length();
                        if (len < pos) { // truncated or replaced
                            pos = 0;
                            partial.reset();
                        }
                        if (len > pos) {
                            RandomAccessFile raf = new RandomAccessFile(file, "r");
                            try {
                                raf.seek(pos);
                                byte[] buf = new byte[(int) Math.min(len - pos, 1 << 20)];
                                raf.readFully(buf);
                                pos += buf.length;
                                for (byte b : buf) {
                                    if (b == '\n') {
                                        server.pendingCommands.add(new String(partial.toByteArray(), StandardCharsets.UTF_8).replace("\r", ""));
                                        partial.reset();
                                    } else {
                                        partial.write(b);
                                    }
                                }
                            } finally {
                                raf.close();
                            }
                        }
                        Thread.sleep(100L);
                    } catch (InterruptedException e) {
                        return;
                    } catch (IOException e) {
                        try {
                            Thread.sleep(500L);
                        } catch (InterruptedException e2) {
                            return;
                        }
                    }
                }
            }
        };
        t.setDaemon(true);
        t.start();
    }

    public static void main(String[] args) throws Exception {
        System.setProperty("java.awt.headless", "true"); // CrashReport.makeCrashReport touches the clipboard / dialogs
        final Options opts;
        try {
            opts = Options.parse(args);
        } catch (IllegalArgumentException e) {
            System.err.println("MpTestServer: " + e.getMessage());
            System.err.println(USAGE);
            System.exit(2);
            return;
        }
        if (opts.help) {
            System.out.println(USAGE);
            return;
        }

        installClientStubs();
        Bootstrap.func_151354_b(); // blocks, items, stats, dispenser behaviours (MinecraftServer.main does this)
        try {
            // Loaded on the first connection otherwise, where a missing library (it needs trove4j) only
            // shows up as a silently closed socket.
            EnumConnectionState.HANDSHAKING.func_150757_a(false);
        } catch (Throwable t) {
            System.err.println("MpTestServer: the protocol classes do not load (incomplete classpath? see mpenv.bat): " + t);
            System.exit(1);
            return;
        }

        final MpTestServer server = new MpTestServer(opts);
        Runtime.getRuntime().addShutdownHook(new Thread("MpTestServer shutdown") {
            @Override
            public void run() {
                if (server.exiting) return;
                server.initiateShutdown(); // e.g. Ctrl+C: let the server thread save and stop
                long deadline = System.currentTimeMillis() + 30000L;
                while (!server.stoppedCleanly && !server.exiting && System.currentTimeMillis() < deadline) {
                    try {
                        Thread.sleep(50L);
                    } catch (InterruptedException e) {
                        return;
                    }
                }
            }
        });
        if (opts.consoleFile != null) {
            startConsoleFileReader(server, new File(opts.consoleFile).getAbsoluteFile());
        }
        server.startServerThread();

        BufferedReader in = new BufferedReader(new InputStreamReader(System.in, StandardCharsets.UTF_8));
        try {
            for (String line; (line = in.readLine()) != null; ) {
                server.pendingCommands.add(line);
            }
        } catch (IOException ignored) {
            // stdin unusable: keep running
        }
        if (opts.stopOnEof && !server.exiting) {
            LOG.info("stdin closed; stopping the server (--stop-on-eof)");
            server.initiateShutdown();
        }
    }
}
