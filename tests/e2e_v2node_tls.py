#!/usr/bin/env python3
"""v2node + AnyTLS-style TLS with a local certificate.

The mock panel sends tls=1 with only a server_name (no certificate), which is
what panels do when the node is expected to own the certificate (AnyTLS,
Hysteria2, TLS nodes). The binding points at local PEM files, so the adapter
must inject them. VLESS is used as the probe protocol because TLS + local cert
is what this test covers; AnyTLS framing itself is tested elsewhere.
"""

import json
import os
import socket
import ssl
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

NODE_ID = 155
NODE_PORT = 24446
PANEL_PORT = 18084
TOKEN = "v2node-tls"
USER_UUID = "2d0f0c1e-6a3e-4c3f-9d9c-2f0b6f2b1a46"

config_requests = []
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
        if path.endswith("/api/v2/server/config"):
            with lock:
                config_requests.append(query)
            self._reply({
                "protocol": "vless",
                "server_port": NODE_PORT,
                "network": "tcp",
                "tls": 1,
                "tls_settings": {"server_name": "localhost"},
                "base_config": {"pull_interval": 10, "push_interval": 10},
            })
        elif path.endswith("/UniProxy/user"):
            self._reply({"users": [
                {"id": 1, "uuid": USER_UUID, "speed_limit": 0, "device_limit": 0},
            ]})
        else:
            self._reply({"message": "not found"}, 404)

    def do_POST(self):
        path, _ = self._query()
        length = int(self.headers.get("Content-Length", "0"))
        body = json.loads(self.rfile.read(length) or b"{}")
        if path.endswith("/UniProxy/push"):
            with lock:
                push_bodies.append(body)
        self._reply({"data": True})


def main():
    binary = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else "target/debug/youyi")
    work = tempfile.mkdtemp(prefix="youyi-v2node-tls-")
    cert = os.path.join(work, "cert.pem")
    key = os.path.join(work, "key.pem")
    conf = os.path.join(work, "req.cnf")
    with open(conf, "w") as file:
        file.write("""[req]
distinguished_name = dn
x509_extensions = v3
prompt = no
[dn]
CN = localhost
[v3]
subjectAltName = DNS:localhost
basicConstraints = CA:FALSE
keyUsage = digitalSignature,keyEncipherment
extendedKeyUsage = serverAuth
""")
    subprocess.run(
        ["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
         "-keyout", key, "-out", cert, "-config", conf],
        check=True, capture_output=True,
    )

    panel = ThreadingHTTPServer(("127.0.0.1", PANEL_PORT), PanelHandler)
    panel.daemon_threads = True
    threading.Thread(target=panel.serve_forever, daemon=True).start()
    stop = threading.Event()
    threading.Thread(target=echo_server, args=(stop,), daemon=True).start()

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
    tls:
      cert_file: "{cert}"
      key_file: "{key}"
""")
    process = subprocess.Popen(
        [binary, "run", "--config", config],
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
    )
    logs = []

    def pump():
        for line in process.stdout:
            logs.append(line.rstrip())
            print("  node:", line.rstrip())

    threading.Thread(target=pump, daemon=True).start()
    try:
        wait_until(lambda: any("listening on" in line for line in logs), 20, "the TLS listener")

        context = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
        context.check_hostname = False
        context.verify_mode = ssl.CERT_NONE
        raw = socket.create_connection(("127.0.0.1", NODE_PORT), timeout=10)
        with context.wrap_socket(raw, server_hostname="localhost") as client:
            request = bytearray([0]) + uuid.UUID(USER_UUID).bytes + bytes([0, 1])
            request += (28080).to_bytes(2, "big") + bytes([1]) + socket.inet_aton("127.0.0.1")
            client.sendall(bytes(request) + b"hello-tls")
            echoed = b""
            deadline = time.time() + 10
            while len(echoed) < len(b"echo:hello-tls") and time.time() < deadline:
                chunk = client.recv(4096)
                if not chunk:
                    break
                echoed += chunk
        if echoed[:2] == b"\x00\x00":
            echoed = echoed[2:]
        assert echoed == b"echo:hello-tls", f"unexpected echo {echoed!r}"
        print("\nPASS: v2node TLS with a local certificate")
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
