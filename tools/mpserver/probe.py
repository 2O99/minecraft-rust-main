#!/usr/bin/env python3
"""Minimal Minecraft 1.7.10 (protocol 5) client used to check MpTestServer.

Handshake(protocol 5, next state 2) + LoginStart -> LoginSuccess, then reads PLAY packets for a few
seconds, printing each packet id and length (JoinGame, PlayerPosLook, ChunkData, MapChunkBulk, ...
are decoded), answers KeepAlive with the same id, sends a chat message, waits for the server to echo
it back (so it was processed) and disconnects.

Frames are VarInt length | VarInt packet id | payload; 1.7.10 has no compression.
Exit code 0 when JoinGame, PlayerPosLook and at least one chunk packet arrived and the chat echo was seen.

usage: python -I probe.py [--host 127.0.0.1] [--port 25565] [--name Probe] [--seconds 3]
                          [--chat "hello from probe"] [--quiet]
       python -I probe.py --status [--port 25565]     (server list ping only)
"""
import argparse
import json
import socket
import struct
import sys
import time
import zlib

PLAY_NAMES = {
    0x00: "KeepAlive", 0x01: "JoinGame", 0x02: "Chat", 0x03: "TimeUpdate", 0x04: "EntityEquipment",
    0x05: "SpawnPosition", 0x06: "UpdateHealth", 0x07: "Respawn", 0x08: "PlayerPosLook",
    0x09: "HeldItemChange", 0x0A: "UseBed", 0x0B: "Animation", 0x0C: "SpawnPlayer", 0x0D: "CollectItem",
    0x0E: "SpawnObject", 0x0F: "SpawnMob", 0x10: "SpawnPainting", 0x11: "SpawnExperienceOrb",
    0x12: "EntityVelocity", 0x13: "DestroyEntities", 0x14: "Entity", 0x15: "EntityRelMove",
    0x16: "EntityLook", 0x17: "EntityLookRelMove", 0x18: "EntityTeleport", 0x19: "EntityHeadLook",
    0x1A: "EntityStatus", 0x1B: "AttachEntity", 0x1C: "EntityMetadata", 0x1D: "EntityEffect",
    0x1E: "RemoveEntityEffect", 0x1F: "SetExperience", 0x20: "EntityProperties", 0x21: "ChunkData",
    0x22: "MultiBlockChange", 0x23: "BlockChange", 0x24: "BlockAction", 0x25: "BlockBreakAnim",
    0x26: "MapChunkBulk", 0x27: "Explosion", 0x28: "Effect", 0x29: "SoundEffect", 0x2A: "Particle",
    0x2B: "ChangeGameState", 0x2C: "SpawnGlobalEntity", 0x2D: "OpenWindow", 0x2E: "CloseWindow",
    0x2F: "SetSlot", 0x30: "WindowItems", 0x31: "WindowProperty", 0x32: "ConfirmTransaction",
    0x33: "UpdateSign", 0x34: "Maps", 0x35: "UpdateTileEntity", 0x36: "SignEditorOpen",
    0x37: "Statistics", 0x38: "PlayerListItem", 0x39: "PlayerAbilities", 0x3A: "TabComplete",
    0x3B: "ScoreboardObjective", 0x3C: "UpdateScore", 0x3D: "DisplayScoreboard", 0x3E: "Teams",
    0x3F: "PluginMessage", 0x40: "Disconnect",
}
GAMEMODES = {0: "survival", 1: "creative", 2: "adventure"}
DIFFICULTIES = {0: "peaceful", 1: "easy", 2: "normal", 3: "hard"}


def varint(n):
    n &= 0xFFFFFFFF
    out = bytearray()
    while True:
        b = n & 0x7F
        n >>= 7
        if n:
            out.append(b | 0x80)
        else:
            out.append(b)
            return bytes(out)


def mc_string(s):
    b = s.encode("utf-8")
    return varint(len(b)) + b


class Reader:
    """Cursor over one packet body."""

    def __init__(self, data):
        self.data = data
        self.pos = 0

    def take(self, n):
        if self.pos + n > len(self.data):
            raise ValueError("packet too short")
        b = self.data[self.pos:self.pos + n]
        self.pos += n
        return b

    def varint(self):
        result = shift = 0
        while True:
            b = self.take(1)[0]
            result |= (b & 0x7F) << shift
            if not b & 0x80:
                break
            shift += 7
            if shift > 35:
                raise ValueError("VarInt too big")
        return result - (1 << 32) if result & (1 << 31) else result

    def string(self):
        return self.take(self.varint()).decode("utf-8", "replace")

    def unpack(self, fmt):
        return struct.unpack(">" + fmt, self.take(struct.calcsize(">" + fmt)))

    def rest(self):
        return self.data[self.pos:]


class Connection:
    def __init__(self, host, port):
        self.sock = socket.create_connection((host, port), timeout=10)
        self.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        self.buf = bytearray()

    def send(self, packet_id, payload=b""):
        body = varint(packet_id) + payload
        self.sock.sendall(varint(len(body)) + body)

    def _frame(self):
        """A complete frame from the buffer, or None."""
        length = shift = 0
        for i in range(min(len(self.buf), 5)):
            b = self.buf[i]
            length |= (b & 0x7F) << shift
            shift += 7
            if not b & 0x80:
                start = i + 1
                if len(self.buf) < start + length:
                    return None
                body = bytes(self.buf[start:start + length])
                del self.buf[:start + length]
                return body
        if len(self.buf) >= 5:
            raise ValueError("bad frame length")
        return None

    def read_packet(self, deadline):
        """(id, Reader, frame length) or None when the deadline passes. Raises EOFError on close."""
        while True:
            body = self._frame()
            if body is not None:
                r = Reader(body)
                return r.varint(), r, len(body)
            left = deadline - time.monotonic()
            if left <= 0:
                return None
            self.sock.settimeout(min(left, 0.25))
            try:
                chunk = self.sock.recv(1 << 16)
            except socket.timeout:
                continue
            if not chunk:
                raise EOFError("server closed the connection")
            self.buf += chunk

    def close(self):
        """Half-close, read until the server closes too (max 2 s), then close: no TCP reset."""
        try:
            self.sock.shutdown(socket.SHUT_WR)
            self.sock.settimeout(0.25)
            end = time.monotonic() + 2
            while time.monotonic() < end:
                try:
                    if not self.sock.recv(1 << 16):
                        break
                except socket.timeout:
                    continue
        except OSError:
            pass
        self.sock.close()


def chat_text(raw):
    """Flatten a chat JSON component to plain text (good enough for logs)."""
    try:
        obj = json.loads(raw)
    except ValueError:
        return raw

    def flat(c):
        if isinstance(c, str):
            return c
        if not isinstance(c, dict):
            return str(c)
        s = c.get("text", "")
        if "translate" in c:
            args = [flat(a) for a in c.get("with", [])]
            s += "%s(%s)" % (c["translate"], ", ".join(args))
        for extra in c.get("extra", []):
            s += flat(extra)
        return s

    return flat(obj)


def describe(pid, r):
    """Decode the interesting fields of a PLAY packet. r is positioned after the id."""
    if pid == 0x00:
        return "id=%d" % r.unpack("i")
    if pid == 0x01:
        eid, gm, dim, diff, maxp = r.unpack("iBbBB")
        level = r.string()
        return "entityId=%d gamemode=%s hardcore=%s dimension=%d difficulty=%s maxPlayers=%d levelType=%s" % (
            eid, GAMEMODES.get(gm & 7, gm & 7), bool(gm & 8), dim, DIFFICULTIES.get(diff, diff), maxp, level)
    if pid == 0x02:
        return "text=%r" % chat_text(r.string())
    if pid == 0x03:
        age, tod = r.unpack("qq")
        return "worldAge=%d timeOfDay=%d" % (age, tod)
    if pid == 0x05:
        return "x=%d y=%d z=%d" % r.unpack("iii")
    if pid == 0x06:
        hp, food, sat = r.unpack("fhf")
        return "health=%.1f food=%d saturation=%.1f" % (hp, food, sat)
    if pid == 0x08:
        x, y, z, yaw, pitch, ground = r.unpack("dddff?")
        return "x=%.3f y=%.3f (eyes; feet=%.3f) z=%.3f yaw=%.1f pitch=%.1f onGround=%s" % (
            x, y, y - 1.62, z, yaw, pitch, ground)
    if pid == 0x09:
        return "slot=%d" % r.unpack("b")
    if pid == 0x1F:
        bar, level, total = r.unpack("fhh")
        return "bar=%.2f level=%d total=%d" % (bar, level, total)
    if pid == 0x21:
        cx, cz, full, primary, add, size = r.unpack("ii?HHi")
        return "chunk=(%d,%d) groundUp=%s sections=0x%04x add=0x%04x compressed=%d" % (cx, cz, full, primary, add, size)
    if pid == 0x26:
        count, size, sky = r.unpack("hi?")
        data = r.take(size)
        coords = [r.unpack("iiHH") for _ in range(count)]
        try:
            raw = len(zlib.decompress(data))
        except zlib.error:
            raw = -1
        cs = " ".join("(%d,%d)" % (c[0], c[1]) for c in coords[:6]) + (" ..." if count > 6 else "")
        return "chunks=%d skylight=%s compressed=%d raw=%d %s" % (count, sky, size, raw, cs)
    if pid == 0x2B:
        reason, value = r.unpack("Bf")
        return "reason=%d value=%.2f" % (reason, value)
    if pid == 0x2F:
        window, slot = r.unpack("bh")
        item = r.unpack("h")[0]
        if item >= 0:
            count, damage = r.unpack("bh")
            return "window=%d slot=%d item=%d x%d damage=%d" % (window, slot, item, count, damage)
        return "window=%d slot=%d empty" % (window, slot)
    if pid == 0x30:
        window, n = r.unpack("bh")
        return "window=%d slots=%d" % (window, n)
    if pid == 0x38:
        name = r.string()
        online, ping = r.unpack("?h")
        return "name=%s online=%s ping=%d" % (name, online, ping)
    if pid == 0x39:
        flags, fly, walk = r.unpack("bff")
        return "flags=0x%02x flySpeed=%.3f walkSpeed=%.3f" % (flags & 0xFF, fly, walk)
    if pid == 0x3F:
        channel = r.string()
        n = r.unpack("h")[0]
        return "channel=%s data=%r" % (channel, r.take(n))
    if pid == 0x40:
        return "reason=%s" % chat_text(r.string())
    return ""


def status_ping(host, port):
    """Server list ping: Handshake(next=1), StatusRequest -> StatusResponse JSON, Ping(long) -> Pong."""
    conn = Connection(host, port)
    conn.send(0x00, varint(5) + mc_string(host) + struct.pack(">H", port) + varint(1))
    conn.send(0x00)  # StatusRequest
    p = conn.read_packet(time.monotonic() + 10)
    if p is None or p[0] != 0x00:
        print("FAIL: no StatusResponse")
        return 1
    print("<- StatusResponse %s" % p[1].string())
    sent = int(time.time() * 1000)
    t = time.monotonic()
    conn.send(0x01, struct.pack(">q", sent))  # Ping
    p = conn.read_packet(time.monotonic() + 10)
    ok = p is not None and p[0] == 0x01 and p[1].unpack("q")[0] == sent
    print("<- Pong %s after %.1f ms" % ("ok" if ok else "MISSING/WRONG", (time.monotonic() - t) * 1000))
    conn.close()
    return 0 if ok else 1


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--host", default="127.0.0.1")
    ap.add_argument("--port", type=int, default=25565)
    ap.add_argument("--name", default="Probe")
    ap.add_argument("--seconds", type=float, default=3.0, help="how long to read PLAY packets")
    ap.add_argument("--chat", default="hello from probe")
    ap.add_argument("--quiet", action="store_true", help="only print decoded packets and the summary")
    ap.add_argument("--status", action="store_true", help="only do a server list ping (next state 1) and exit")
    a = ap.parse_args()

    if a.status:
        return status_ping(a.host, a.port)

    t0 = time.monotonic()
    conn = Connection(a.host, a.port)
    print("connected to %s:%d" % (a.host, a.port))
    conn.send(0x00, varint(5) + mc_string(a.host) + struct.pack(">H", a.port) + varint(2))  # Handshake
    conn.send(0x00, mc_string(a.name))  # LoginStart
    print("-> Handshake(protocol=5, next=login) + LoginStart(%s)" % a.name)

    # LOGIN state
    while True:
        p = conn.read_packet(time.monotonic() + 15)
        if p is None:
            print("FAIL: no LoginSuccess within 15s")
            return 1
        pid, r, n = p
        if pid == 0x02:
            uuid, name = r.string(), r.string()
            print("<- LoginSuccess uuid=%s name=%s" % (uuid, name))
            break
        if pid == 0x00:
            print("FAIL: login disconnect: %s" % chat_text(r.string()))
            return 1
        if pid == 0x01:
            print("FAIL: server asked for encryption (online mode?)")
            return 1
        print("<- unexpected LOGIN packet 0x%02X len=%d" % (pid, n))

    # PLAY state
    seen = {}
    order = []
    keepalives = 0
    echoed = False
    start = time.monotonic()

    def handle(pid, r, n):
        nonlocal keepalives
        t = time.monotonic() - start
        seen[pid] = seen.get(pid, 0) + 1
        order.append((t, pid))
        try:
            info = describe(pid, r)
        except Exception as e:  # noqa: BLE001 - keep reading even if a decoder is wrong
            info = "(decode error: %s)" % e
        if pid == 0x00:  # answer KeepAlive with the same id
            ka = struct.unpack(">i", r.data[1:5])[0] if len(r.data) >= 5 else 0
            conn.send(0x00, struct.pack(">i", ka))
            keepalives += 1
            info += " -> answered"
        name = PLAY_NAMES.get(pid, "?")
        if not a.quiet or info:
            print("[%7.3fs] 0x%02X %-18s len=%-6d %s" % (t, pid, name, n, info))
        if pid == 0x40:
            raise EOFError("disconnected by server")

    try:
        deadline = start + a.seconds
        while True:
            p = conn.read_packet(deadline)
            if p is None:
                break
            handle(*p)

        conn.send(0x01, mc_string(a.chat))  # C01 ChatMessage
        print("-> Chat %r" % a.chat)
        # The server handles queued packets on its next tick only while the connection is still open,
        # so wait for the broadcast of our own message before closing.
        deadline = time.monotonic() + 5
        while not echoed:
            p = conn.read_packet(deadline)
            if p is None:
                break
            pid, r, n = p
            if pid == 0x02:
                peek = Reader(r.data)
                peek.varint()
                echoed = a.chat in chat_text(peek.string())
            handle(pid, r, n)
        print("<- chat echo %s" % ("received" if echoed else "NOT received"))
    except EOFError as e:
        print("connection ended: %s" % e)
    finally:
        conn.close()
        print("disconnected after %.2fs" % (time.monotonic() - t0))

    first = [pid for t, pid in order if t <= 1.0]
    print("summary: %d packets, %d kinds, %d keep-alives answered" % (len(order), len(seen), keepalives))
    print("counts: " + " ".join("0x%02X:%d" % (k, seen[k]) for k in sorted(seen)))
    print("first 1.0s ids: " + " ".join("%02X" % pid for pid in first))
    checks = {
        "JoinGame": 0x01 in seen,
        "PlayerPosLook": 0x08 in seen,
        "chunks (0x26/0x21)": 0x26 in seen or 0x21 in seen,
        "chat echo": echoed,
    }
    print("checks: " + ", ".join("%s=%s" % (k, "ok" if v else "MISSING") for k, v in checks.items()))
    return 0 if all(checks.values()) else 1


if __name__ == "__main__":
    sys.exit(main())
