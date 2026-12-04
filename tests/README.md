# Tests

## Unit tests

```bash
cargo test -p panel-adapters
```

The `v2board` module tests normalize classic UniProxy node configs (VLESS
REALITY, WebSocket + TLS, local certificates, Trojan, Hysteria2, Shadowsocks)
and check panel error handling.

## End-to-end tests

Both scripts start a mock panel and a TCP echo target, run the real binary and
speak VLESS to it:

```bash
cargo build -p oxrift
python3 tests/e2e_v2board.py target/debug/youyi
python3 tests/e2e_v2node.py target/debug/youyi
python3 tests/e2e_v2node_tls.py target/debug/youyi
python3 tests/e2e_auto.py target/debug/youyi
```

`e2e_v2board.py` exercises `interface: v2board` (classic
`/api/v1/server/UniProxy/*` endpoints), including a token with quotes and a
backslash. `e2e_v2node.py` guards the existing v2node path.
`e2e_v2node_tls.py` checks that a v2node panel which sends only `server_name`
uses the local PEM files from the binding (the AnyTLS/Hysteria2 case).
`e2e_auto.py` runs the same `interface: auto` binding against a V2Node-only
panel and a classic-only panel, asserting the adapter picks the right API.

Both verify the proxied payload and that a traffic report reaches the panel.
