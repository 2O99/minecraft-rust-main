#!/usr/bin/env python3
"""End-to-end check of MpTestServer, and an example of driving its console through stdin.

Starts run.bat with a stdin pipe, waits for "READY <port>", runs probe.py, sends console commands
while the probe is online (time set / give / gamemode / say), checks the JOIN / CHAT / LEAVE events, then sends
"stop" and expects a clean exit (exit code 0, "STOPPED").

usage: python -I selftest.py [--port 0] [-- extra MpTestServer args, e.g. --world-type flat]
"""
import argparse
import os
import queue
import re
import subprocess
import sys
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=0, help="server port (0 = any free port)")
    ap.add_argument("--name", default="Probe")
    ap.add_argument("--all-packets", action="store_true", help="let probe.py print every packet, not only decoded ones")
    ap.add_argument("server_args", nargs="*", help="extra MpTestServer arguments (after --)")
    a = ap.parse_args()

    cmd = ["cmd.exe", "/c", os.path.join(HERE, "run.bat"), "--port", str(a.port)] + a.server_args
    print("starting: " + " ".join(cmd), flush=True)
    t_start = time.monotonic()
    server = subprocess.Popen(cmd, cwd=HERE, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              stderr=subprocess.STDOUT)
    lines = queue.Queue()
    log = []

    def pump():
        for raw in iter(server.stdout.readline, b""):
            line = raw.decode("utf-8", "replace").rstrip("\r\n")
            log.append(line)
            lines.put(line)
            print("S| " + line, flush=True)
        lines.put(None)

    threading.Thread(target=pump, daemon=True).start()

    def send(command):
        print("C> " + command, flush=True)
        server.stdin.write((command + "\n").encode("utf-8"))
        server.stdin.flush()

    def wait_for(pattern, timeout):
        deadline = time.monotonic() + timeout
        rx = re.compile(pattern)
        for line in log:
            m = rx.search(line)
            if m:
                return m
        while time.monotonic() < deadline:
            try:
                line = lines.get(timeout=0.2)
            except queue.Empty:
                continue
            if line is None:
                return None
            m = rx.search(line)
            if m:
                return m
        return None

    ok = True
    try:
        m = wait_for(r"^READY (\d+)$", 300)
        if not m:
            print("FAIL: server never printed READY", flush=True)
            return 1
        port = int(m.group(1))
        print("server ready on port %d after %.1fs" % (port, time.monotonic() - t_start), flush=True)

        probe_cmd = [sys.executable, "-I", os.path.join(HERE, "probe.py"), "--port", str(port), "--name", a.name]
        if not a.all_packets:
            probe_cmd.append("--quiet")
        probe = subprocess.Popen(probe_cmd, cwd=HERE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)

        probe_log = []

        def probe_pump():
            for raw in iter(probe.stdout.readline, b""):
                line = raw.decode("utf-8", "replace").rstrip("\r\n")
                probe_log.append(line)
                print("P| " + line, flush=True)

        pt = threading.Thread(target=probe_pump, daemon=True)
        pt.start()
        if wait_for(r"^EVENT JOIN %s " % re.escape(a.name), 30):
            time.sleep(0.5)
            send("time set 0")
            send("give %s 326 1" % a.name)
            send("gamemode 1 %s" % a.name)
            send("say hi from the console")
        probe_rc = probe.wait(timeout=60)
        pt.join(5)
        print("probe exit code %d" % probe_rc, flush=True)
        ok &= probe_rc == 0

        for what, pattern in [("join event", r"^EVENT JOIN %s " % re.escape(a.name)),
                              ("chat event", r"^EVENT CHAT %s: hello from probe$" % re.escape(a.name)),
                              ("leave event", r"^EVENT LEAVE %s$" % re.escape(a.name)),
                              ("time command", r"Set the time to 0"),
                              ("give command", r"Given .* to %s" % re.escape(a.name))]:
            found = wait_for(pattern, 10) is not None
            print("check %-13s %s" % (what, "ok" if found else "MISSING"), flush=True)
            ok &= found
        # /gamemode run from the console prints nothing there (vanilla); the client gets ChangeGameState(3, 1).
        found = any(re.search(r"0x2B ChangeGameState .*reason=3 value=1\.00", l) for l in probe_log)
        print("check %-13s %s" % ("gamemode cmd", "ok" if found else "MISSING"), flush=True)
        ok &= found

        send("stop")
        try:
            rc = server.wait(timeout=120)
        except subprocess.TimeoutExpired:
            print("FAIL: server did not exit after stop", flush=True)
            return 1
        stopped = wait_for(r"^STOPPED$", 5) is not None
        print("server exit code %d, STOPPED line %s" % (rc, "seen" if stopped else "MISSING"), flush=True)
        ok &= rc == 0 and stopped
        print("SELFTEST " + ("PASSED" if ok else "FAILED"), flush=True)
        return 0 if ok else 1
    finally:
        if server.poll() is None:  # only our own process tree (cmd.exe -> java.exe)
            subprocess.call(["taskkill", "/PID", str(server.pid), "/T", "/F"])


if __name__ == "__main__":
    sys.exit(main())
