#!/usr/bin/env python3
"""End-to-end test for the panel "指定DNS服务器进行解析" action.

The mock V2Node panel sends a legacy Xray `routes` entry whose `action` is
`dns` and whose `match` contains `domain:echo.test`. The node must resolve that
name through the upstream in `action_value` (a local UDP DNS server) instead of
the system resolver, then connect to the returned address.

Usage: python3 tests/e2e_v2node_dns.py [path-to-youyi-binary] [v2node|v2board]

`v2board` exercises the classic UniProxy interface, which normalizes the same
`routes` array through a different adapter.
"""

import json
import os
import socket
import struct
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

NODE_ID = 123
NODE_PORT = 24447
ECHO_PORT = 28080
PANEL_PORT = 18085
DNS_PORT = 15354
TOKEN = "v2node-dns-token"
USER_UUID = "2d0f0c1e-6a3e-4c3f-9d9c-2f0b6f2b1a46"

config_requests = []
queries = []
lock = threading.Lock()
INTERFACE = "v2node"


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
        if path.endswith("/api/v2/server/config") or path.endswith("/UniProxy/config"):
            with lock:
                config_requests.append(query)
            routes = [
                {
                    "id": 1,
                    "match": ["domain:echo.test"],
                    "action": "dns",
                    "action_value": f"127.0.0.1:{DNS_PORT}",
                }
            ]
            if INTERFACE == "v2board":
                assert query.get("node_type") == "vless", query
                self._reply({
                    "server_port": NODE_PORT,
                    "network": "tcp",
                    "tls": 0,
                    "base_config": {"pull_interval": 10, "push_interval": 10},
                    "routes": routes,
                })
            else:
                assert query.get("node_type") == "v2node", query
                self._reply({
                    "protocol": "vless",
                    "server_port": NODE_PORT,
                    "network": "tcp",
                    "tls": 0,
                    "base_config": {"pull_interval": 10, "push_interval": 10},
                    "routes": routes,
                })
        elif path.endswith("/UniProxy/user"):
            self._reply({"users": [
                {"id": 1, "uuid": USER_UUID, "speed_limit": 0, "device_limit": 0},
            ]})
        else:
            self._reply({"message": "not found"}, 404)

    def do_POST(self):
        length = int(self.headers.get("Content-Length", "0"))
        self.rfile.read(length)
        self._reply({"data": True})


def dns_server(stop):
    """Answer A queries with 127.0.0.1; record every queried name."""
    server = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    server.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    server.bind(("127.0.0.1", DNS_PORT))
    server.settimeout(0.2)
    while not stop.is_set():
        try:
            packet, peer = server.recvfrom(2048)
        except socket.timeout:
            continue
        if len(packet) < 12:
            continue
        index = 12
        labels = []
        while packet[index] != 0:
            length = packet[index]
            index += 1
            labels.append(packet[index:index + length].decode("ascii", "replace"))
            index += length
        index += 1
        qtype, _ = struct.unpack("!HH", packet[index:index + 4])
        question_end = index + 4
        name = ".".join(labels)
        with lock:
            queries.append(name)
        identifier, _ = struct.unpack("!HH", packet[:4])
        answers = 1 if qtype == 1 else 0
        header = struct.pack("!HHHHHH", identifier, 0x8180, 1, answers, 0, 0)
        answer = b""
        if qtype == 1:
            answer = b"\xc0\x0c" + struct.pack("!HHIH", 1, 1, 60, 4)
            answer += socket.inet_aton("127.0.0.1")
        server.sendto(header + packet[12:question_end] + answer, peer)
    server.close()


def vless_header(domain, port):
    request = bytearray()
    request.append(0)
    request += uuid.UUID(USER_UUID).bytes
    request.append(0)  # addons
    request.append(1)  # TCP
    request += port.to_bytes(2, "big")
    request.append(2)  # domain address
    request.append(len(domain))
    request += domain.encode()
    return bytes(request)


def main():
    global INTERFACE
    if len(sys.argv) > 2:
        INTERFACE = sys.argv[2]
    assert INTERFACE in ("v2node", "v2board"), INTERFACE
    binary = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else "target/debug/youyi")
    panel = ThreadingHTTPServer(("127.0.0.1", PANEL_PORT), PanelHandler)
    panel.daemon_threads = True
    threading.Thread(target=panel.serve_forever, daemon=True).start()
    stop = threading.Event()
    threading.Thread(target=echo_server, args=(stop,), daemon=True).start()
    threading.Thread(target=dns_server, args=(stop,), daemon=True).start()

    work = tempfile.mkdtemp(prefix="youyi-v2node-dns-")
    config = os.path.join(work, "youyi.yaml")
    with open(config, "w") as file:
        interface = "v2board" if INTERFACE == "v2board" else "v2node"
        node_type = "\n    node_type: vless" if interface == "v2board" else ""
        file.write(f"""schema_version: 2
logging:
  level: info
remote_configs:
  panel:
    interface: {interface}
    url: "http://127.0.0.1:{PANEL_PORT}"
    token: "{TOKEN}"
    node_ids: [{NODE_ID}]{node_type}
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
        wait_until(
            lambda: any("panel DNS rule(s)" in line for line in logs),
            20,
            "the panel DNS rules to be applied",
        )

        client = socket.create_connection(("127.0.0.1", NODE_PORT), timeout=10)
        with client:
            client.sendall(vless_header("echo.test", ECHO_PORT) + b"dns-rule")
            echoed = b""
            deadline = time.time() + 10
            while len(echoed) < len(b"echo:dns-rule") and time.time() < deadline:
                chunk = client.recv(4096)
                if not chunk:
                    break
                echoed += chunk
        if echoed[:2] == b"\x00\x00":
            echoed = echoed[2:]
        assert echoed == b"echo:dns-rule", f"unexpected echo {echoed!r}"

        with lock:
            names = list(queries)
        assert "echo.test" in names, f"custom DNS was not queried: {names}"
        assert all(name == "echo.test" for name in names), f"unexpected queries {names}"
        print(f"\nPASS [{INTERFACE}]: 指定DNS服务器进行解析 -> custom DNS upstream -> echo")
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
