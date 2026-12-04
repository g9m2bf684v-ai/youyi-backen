#!/usr/bin/env python3
"""End-to-end test for the v2node interface (regression guard).

Same shape as e2e_v2board.py but the config comes from `/api/v2/server/config`
and the binding uses `interface: v2node`.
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

NODE_ID = 122
NODE_PORT = 24444
ECHO_PORT = 28081
PANEL_PORT = 18083
TOKEN = "v2node-token"
USER_UUID = "1d0f0c1e-6a3e-4c3f-9d9c-2f0b6f2b1a45"

config_requests = []
user_requests = []
push_bodies = []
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

    def _query(self):
        parsed = urlparse(self.path)
        return parsed.path, {k: v[0] for k, v in parse_qs(parsed.query).items()}

    def do_GET(self):
        path, query = self._query()
        assert query.get("token") == TOKEN, query
        assert query.get("node_id") == str(NODE_ID), query
        if path.endswith("/api/v2/server/config"):
            assert query.get("node_type") == "v2node", query
            with lock:
                config_requests.append(query)
            self._reply({
                "protocol": "vless",
                "server_port": NODE_PORT,
                "network": "tcp",
                "tls": 0,
                "base_config": {"pull_interval": 10, "push_interval": 10},
            })
        elif path.endswith("/UniProxy/user"):
            with lock:
                user_requests.append(query)
            self._reply({"users": [
                {"id": 1, "uuid": USER_UUID, "speed_limit": 0, "device_limit": 0},
            ]})
        else:
            self._reply({"message": "not found"}, 404)

    def do_POST(self):
        path, query = self._query()
        length = int(self.headers.get("Content-Length", "0"))
        body = json.loads(self.rfile.read(length) or b"{}")
        if path.endswith("/UniProxy/push"):
            with lock:
                push_bodies.append(body)
        self._reply({"data": True})


def vless_header():
    request = bytearray()
    request.append(0)
    request += uuid.UUID(USER_UUID).bytes
    request.append(0)
    request.append(1)
    request += 28080 .to_bytes(2, "big")
    request.append(1)
    request += socket.inet_aton("127.0.0.1")
    return bytes(request)


def main():
    binary = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else "target/debug/youyi")
    panel = ThreadingHTTPServer(("127.0.0.1", PANEL_PORT), PanelHandler)
    panel.daemon_threads = True
    threading.Thread(target=panel.serve_forever, daemon=True).start()
    stop = threading.Event()
    threading.Thread(target=echo_server, args=(stop,), daemon=True).start()

    work = tempfile.mkdtemp(prefix="youyi-v2node-")
    config = os.path.join(work, "youyi.yaml")
    with open(config, "w") as file:
        file.write(f"""schema_version: 2
logging:
  level: info
remote_configs:
  panel:
    interface: v2node
    url: "http://127.0.0.1:{PANEL_PORT}"
    token: "{TOKEN}"
    node_ids: [{NODE_ID}]
""")

    process = subprocess.Popen(
        [binary, "run", "--config", config],
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
    )
    logs = []

    def pump():
        for line in process.stdout:
            logs.append(line.rstrip())
            print("  node:", line.rstrip())

    threading.Thread(target=pump, daemon=True).start()
    try:
        wait_until(lambda: any("listening on" in line for line in logs), 20, "the v2node listener")
        assert config_requests, "v2 config was never requested"
        wait_until(lambda: user_requests, 20, "the v2node user list")

        client = socket.create_connection(("127.0.0.1", NODE_PORT), timeout=10)
        with client:
            client.sendall(vless_header() + b"v2node")
            echoed = b""
            deadline = time.time() + 10
            while len(echoed) < len(b"echo:v2node") and time.time() < deadline:
                chunk = client.recv(4096)
                if not chunk:
                    break
                echoed += chunk
        if echoed[:2] == b"\x00\x00":
            echoed = echoed[2:]
        assert echoed == b"echo:v2node", f"unexpected echo {echoed!r}"

        wait_until(lambda: push_bodies, 25, "a traffic report")
        print("\nPASS: v2node config -> VLESS node -> echo -> traffic report")
    finally:
        process.terminate()
        try:
            process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            process.kill()
        stop.set()
        panel.shutdown()
        panel.server_close()


if __name__ == "__main__":
    main()
