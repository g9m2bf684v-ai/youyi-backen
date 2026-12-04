#!/usr/bin/env python3
"""Auto panel interface: one command, both panel APIs.

Scenario A: the panel serves /api/v2/server/config (V2Node).
Scenario B: only /api/v1/server/UniProxy/config answers (classic).

Both use `interface: auto` with `node_type: vless`; the adapter must pick the
working API without any extra flag.
"""

import json
import os
import socket
import subprocess
import sys
import tempfile
import threading
import time
import uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlparse

sys.path.insert(0, os.path.dirname(__file__))
from e2e_v2board import echo_server, wait_until  # noqa: E402

PANEL_PORT = 18085
TOKEN = "auto-token"
USER_UUID = "3d0f0c1e-6a3e-4c3f-9d9c-2f0b6f2b1a47"
NODE_ID = 300

state = {"mode": "v2node", "v2_configs": 0, "classic_configs": 0}
lock = threading.Lock()


class PanelHandler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *args):
        pass

    def _reply(self, payload, status=200):
        body = json.dumps(payload).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        parsed = urlparse(self.path)
        query = {k: v[0] for k, v in parse_qs(parsed.query).items()}
        assert query.get("token") == TOKEN, query
        if parsed.path.endswith("/api/v2/server/config"):
            with lock:
                state["v2_configs"] += 1
            if state["mode"] == "v2node":
                self._reply({
                    "protocol": "vless",
                    "server_port": 24447,
                    "network": "tcp",
                    "tls": 0,
                    "base_config": {"pull_interval": 10, "push_interval": 10},
                })
            else:
                self._reply({"message": "not found"}, 404)
        elif parsed.path.endswith("/UniProxy/config"):
            with lock:
                state["classic_configs"] += 1
            if state["mode"] == "classic":
                assert query.get("node_type") == "vless", query
                self._reply({
                    "server_port": 24448,
                    "network": "tcp",
                    "tls": 0,
                    "base_config": {"pull_interval": 10, "push_interval": 10},
                })
            else:
                self._reply({"message": "not found"}, 404)
        elif parsed.path.endswith("/UniProxy/user"):
            self._reply({"users": [
                {"id": 1, "uuid": USER_UUID, "speed_limit": 0, "device_limit": 0},
            ]})
        else:
            self._reply({"message": "not found"}, 404)

    def do_POST(self):
        length = int(self.headers.get("Content-Length", "0"))
        self.rfile.read(length)
        self._reply({"data": True})


def vless_header(port):
    request = bytearray([0]) + uuid.UUID(USER_UUID).bytes + bytes([0, 1])
    request += port.to_bytes(2, "big") + bytes([1]) + socket.inet_aton("127.0.0.1")
    return bytes(request)


def run_case(binary, mode, node_port, work):
    with lock:
        state["mode"] = mode
        state["v2_configs"] = 0
        state["classic_configs"] = 0

    config = os.path.join(work, f"{mode}.yaml")
    with open(config, "w") as file:
        file.write(f"""schema_version: 2
logging:
  level: info
remote_configs:
  panel:
    interface: auto
    url: "http://127.0.0.1:{PANEL_PORT}"
    token: "{TOKEN}"
    node_ids: [{NODE_ID}]
    node_type: vless
""")
    process = subprocess.Popen(
        [binary, "run", "--config", config],
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
    )
    logs = []

    def pump():
        for line in process.stdout:
            logs.append(line.rstrip())
            print(f"  [{mode}]", line.rstrip())

    threading.Thread(target=pump, daemon=True).start()
    try:
        wait_until(lambda: any("listening on" in line for line in logs), 20,
                   f"the {mode} listener")
        client = socket.create_connection(("127.0.0.1", node_port), timeout=10)
        with client:
            client.sendall(vless_header(28080) + b"auto")
            echoed = b""
            deadline = time.time() + 10
            while len(echoed) < len(b"echo:auto") and time.time() < deadline:
                chunk = client.recv(4096)
                if not chunk:
                    break
                echoed += chunk
        if echoed[:2] == b"\x00\x00":
            echoed = echoed[2:]
        assert echoed == b"echo:auto", f"unexpected echo {echoed!r}"
        with lock:
            v2 = state["v2_configs"]
            classic = state["classic_configs"]
        if mode == "v2node":
            assert v2 > 0 and classic == 0, (v2, classic)
        else:
            assert v2 > 0 and classic > 0, (v2, classic)
        print(f"  [{mode}] v2node requests={v2}, classic requests={classic}")
    finally:
        process.terminate()
        try:
            process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            process.kill()


def main():
    binary = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else "target/debug/youyi")
    panel = ThreadingHTTPServer(("127.0.0.1", PANEL_PORT), PanelHandler)
    panel.daemon_threads = True
    threading.Thread(target=panel.serve_forever, daemon=True).start()
    stop = threading.Event()
    threading.Thread(target=echo_server, args=(stop,), daemon=True).start()
    work = tempfile.mkdtemp(prefix="youyi-auto-")
    try:
        run_case(binary, "v2node", 24447, work)
        run_case(binary, "classic", 24448, work)
        print("\nPASS: interface auto selects V2Node or UniProxy automatically")
    finally:
        stop.set()
        panel.shutdown()
        panel.server_close()


if __name__ == "__main__":
    main()
