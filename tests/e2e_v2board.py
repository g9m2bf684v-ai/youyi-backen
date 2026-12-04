#!/usr/bin/env python3
"""End-to-end test: classic V2Board panel -> managed VLESS node -> proxy.

Starts a mock classic panel (UniProxy endpoints) and a TCP echo target, runs
the built binary with an `interface: v2board` config, then speaks VLESS to the
node and checks the echoed bytes and the traffic report.

Usage: python3 tests/e2e_v2board.py [path-to-youyi-binary]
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

NODE_ID = 266
NODE_PORT = 24443
ECHO_PORT = 28080
PANEL_PORT = 18082
TOKEN = 'test"token\\value'
USER_UUID = "8d0f0c1e-6a3e-4c3f-9d9c-2f0b6f2b1a44"

config_requests = []
user_requests = []
push_bodies = []
alive_bodies = []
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
        query = {key: value[0] for key, value in parse_qs(parsed.query).items()}
        return parsed.path, query

    def do_GET(self):
        path, query = self._query()
        assert query.get("token") == TOKEN, query
        assert query.get("node_id") == str(NODE_ID), query
        if path.endswith("/UniProxy/config"):
            assert query.get("node_type") == "vless", query
            with lock:
                config_requests.append(query)
            self._reply({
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
        assert query.get("token") == TOKEN, query
        assert query.get("node_type") == "vless", query
        if path.endswith("/UniProxy/push"):
            with lock:
                push_bodies.append(body)
        elif path.endswith("/UniProxy/alive"):
            with lock:
                alive_bodies.append(body)
        else:
            self._reply({"message": "not found"}, 404)
            return
        self._reply({"data": True})


def echo_server(stop):
    server = socket.socket()
    server.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    server.bind(("127.0.0.1", ECHO_PORT))
    server.listen(8)
    server.settimeout(0.2)
    while not stop.is_set():
        try:
            conn, _ = server.accept()
        except socket.timeout:
            continue
        thread = threading.Thread(target=echo_conn, args=(conn,), daemon=True)
        thread.start()
    server.close()


def echo_conn(conn):
    with conn:
        while True:
            data = conn.recv(65536)
            if not data:
                return
            conn.sendall(b"echo:" + data)


def vless_header():
    request = bytearray()
    request.append(0)  # version
    request += uuid.UUID(USER_UUID).bytes
    request.append(0)  # no addons / flow
    request.append(1)  # TCP command
    request += ECHO_PORT.to_bytes(2, "big")
    request.append(1)  # IPv4
    request += socket.inet_aton("127.0.0.1")
    return bytes(request)


def wait_until(predicate, timeout, description):
    deadline = time.time() + timeout
    while time.time() < deadline:
        if predicate():
            return True
        time.sleep(0.1)
    raise AssertionError(f"timed out waiting for {description}")


def main():
    binary = sys.argv[1] if len(sys.argv) > 1 else "target/debug/youyi"
    binary = os.path.abspath(binary)
    assert os.access(binary, os.X_OK), f"missing binary {binary}"

    panel = ThreadingHTTPServer(("127.0.0.1", PANEL_PORT), PanelHandler)
    panel.daemon_threads = True
    threading.Thread(target=panel.serve_forever, daemon=True).start()
    stop = threading.Event()
    threading.Thread(target=echo_server, args=(stop,), daemon=True).start()

    work = tempfile.mkdtemp(prefix="youyi-e2e-")
    config = os.path.join(work, "youyi.yaml")
    with open(config, "w") as file:
        file.write(f"""schema_version: 2
logging:
  level: info
remote_configs:
  panel:
    interface: v2board
    url: "http://127.0.0.1:{PANEL_PORT}"
    token: "test\\"token\\\\value"
    node_ids: [{NODE_ID}]
    node_type: vless
    pull_interval: 10
    push_interval: 10
""")
    with open(config) as file:
        text = file.read()
    assert 'token: "test\\"token\\\\value"' in text, text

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
        wait_until(
            lambda: any("listening on" in line for line in logs),
            20,
            "the managed listener",
        )
        assert config_requests, "panel config was never requested"
        assert user_requests, "panel user list was never requested"

        client = socket.create_connection(("127.0.0.1", NODE_PORT), timeout=10)
        with client:
            client.sendall(vless_header() + b"hello-vless")
            echoed = b""
            deadline = time.time() + 10
            while len(echoed) < len(b"echo:hello-vless") and time.time() < deadline:
                chunk = client.recv(4096)
                if not chunk:
                    break
                echoed += chunk
        # VLESS answers with a two-byte response header before the payload.
        if echoed[:2] == b"\x00\x00":
            echoed = echoed[2:]
        assert echoed == b"echo:hello-vless", f"unexpected echo {echoed!r}"

        wait_until(lambda: push_bodies, 25, "a traffic report")
        with lock:
            report = push_bodies[-1]
        assert "1" in report, report
        uploaded, downloaded = report["1"]
        assert uploaded > 0 and downloaded > 0, report

        print("\nPASS: classic v2board panel -> VLESS node -> echo -> traffic report")
        print("  config query:", config_requests[0])
        print("  users query :", user_requests[0])
        print("  traffic     :", report)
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
