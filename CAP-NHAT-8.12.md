# YouYi-Backend 1.1.0 — Gộp lõi Oxrift 8.12 (`oxrift-main8.12`)

Tài liệu này đi kèm repo `youyi-backen` (nhánh `main`) và gói `youyi-backen-updated.zip`. Nó tóm tắt phần **đối chiếu
(diff)**, các xung đột đã xử lý, những gì được **giữ nguyên 100%** từ YouYi, kết
quả kiểm thử và quy trình nâng cấp binary trên node đang chạy.

- Lõi upstream: `oxrift-main8.12` (workspace `0.0.3`, commit `297de25e0da27e704910c745d518c2478e1f6cf2`).
- Bản đích: `youyi-backen` (`1.0.6`, dòng Oxrift `0.0.2` + mở rộng panel/DNS/AnyTLS).
- Kết quả: workspace `1.1.0`, Rust edition 2024, MSRV 1.92.
- Binary: `youyi` (`dist/youyi-linux-amd64`, `dist/youyi-linux-arm64`, tĩnh, musl).

---

## 1. Tổng quan đối chiếu

Hai workspace dùng chung một gốc Oxrift. `oxrift-main8.12` không chỉ sửa vài
file: gần như toàn bộ data plane được nâng cấp, thêm ~40 module mới, đổi
`h3` sang bản git có CONNECT-IP, thêm `smoltcp`/`tun-rs`/`ipnet`… Vì vậy cách
hợp nhất an toàn là:

> **Lấy `oxrift-main8.12` làm nền mới, rồi tái áp dụng toàn bộ phần mở rộng
> YouYi lên trên.**

Không chọn cách "vá từng file YouYi" vì bản 8.12 đã thay đổi chữ ký hàm, schema
và cấu trúc runtime; vá ngược sẽ mất tính năng mới hoặc sinh lỗi khó lần.

### Module mới của 8.12 đã có trong bản gộp

| Nhóm | Module / tính năng |
| --- | --- |
| DNS | `dns/doh3.rs`, `dns/doq.rs`, `dns/fake_ip.rs`, `dns/query.rs`, `dns/quic.rs`, `dns/quic/`, `dns/service.rs`, `dns/system.rs`; `fallback_nameserver`, `fallback_filter`, `routing.resolve_destination` |
| Giao thức | `protocol/snell.rs` (+ `snell/`), `protocol/naive.rs` (+ `naive/`), `protocol/masque.rs` (+ `masque/`), `protocol/http_proxy.rs`, `protocol/uot.rs`, `protocol/xudp.rs` |
| Routing | `routing/rule_sets.rs`, `proxy_config::RuleProvider`, runtime `rule_providers.rs` |
| Security | `security/trust_anchor_ids.rs` |
| Transport | `transport/h3_datagram.rs`, `transport/h3_qpack_backend.rs` |
| Runtime | `tun/`, `transparent/` (Linux REDIRECT/TPROXY), `system_proxy/`, `http.rs`, `http3.rs`, `config_source.rs`, `control_egress.rs` |
| Config | `proxy_config::Tun`, `TunDnsMode`, `UdpOverTcp`, `UotVersion`, `RuleProvider`, `FakeIp` |
| Khác | `proxy-core::network` (bypass/splice Linux), `relay/stream_udp.rs` dùng chung, VMess XUDP, HTTP/SOCKS5 auth |

Chi tiết theo release note 8.12: Snell v6 `unshaped`; NaïveProxy thuần Rust
(không cần `libcronet`); MASQUE CONNECT-IP qua HTTP/2 và HTTP/3; UDP over TCP
v1/v2; TUN Windows/Linux; Windows system proxy; Linux `splice()` zero-copy;
HTTP/SOCKS5 inbound–outbound có username/password.

## 1b. Các fix 1.0.3–1.0.6 được giữ lại

Bản 1.1.0 không chỉ thay lõi mà còn gộp các fix phát hành sau 1.0.2:

| Fix | Nội dung |
| --- | --- |
| DNS theo panel (`指定DNS服务器进行解析`) | `legacy.rs` chuyển `routes[].action = "dns"` thành `dns.rules`; nhận `1.1.1.1`, `8.8.8.8:53`, `tcp://`, `tls://`, `https://`, `https+local://`, nhiều upstream và `geosite:` |
| Body cache | `body_cache.rs` so sánh body thô để panel/CDN không trả 304 vẫn không rebuild routing/DNS mỗi vòng poll |
| Flow thừa | Bỏ qua `flow` còn sót khi protocol không phải VLESS thay vì từ chối node |
| Sync ổn định | `auto` dùng `probe()` **không ghi body-cache** khi chọn API, tránh race `node()`/`users()` làm listener không được apply (phát hiện khi stress-test, đã sửa) |
| Installer | Nhận release tag cả `1.2.3` lẫn `v1.2.3` |

---

## 2. Phần YouYi được bảo toàn

| Hạng mục | Trạng thái trong bản gộp |
| --- | --- |
| `crates/panel-adapters/src/v2board.rs` | Giữ nguyên; thêm tham số `proxy` (control-egress) vào constructor |
| `crates/panel-adapters/src/auto.rs` | Giữ nguyên; `V2Node`/`V2Board` nhận thêm `proxy` |
| `crates/panel-adapters/src/identity.rs` | Giữ nguyên (local PEM, fingerprint, hot-swap TLS) |
| `crates/panel-adapters/src/v2node.rs` | Giữ `LocalIdentity`, `decode_node`, `apply_local_identity`, 2 unit test; `new()` nhận thêm `proxy` của 8.12 |
| `crates/panel-adapters/src/lib.rs` | Giữ `mod auto/identity/v2board`, `pub use AutoPanel/V2Board`; trait `Panel` không đổi |
| `crates/proxy-core/src/protocol/anytls/udp.rs` | **Giữ nguyên file**, khai báo `pub mod udp`; framing magic host `sp.v2.udp-over-tcp.arpa` trùng khít UoT v2 của 8.12 |
| `crates/proxy-config/src/schema.rs` | Giữ `RemoteConfig::{V2board,Auto}`, `ClassicBinding`, `AutoBinding`, `LocalTls`, `PanelBinding.tls` |
| `crates/proxy-config/src/load.rs` | Giữ validate `node_type`, `pull/push_interval`, `tls` cho panel YouYi |
| `apps/proxy/src/main.rs` | Giữ management wrapper (`install/add/update/...` → `/usr/local/bin/youyi`), tên `youyi` |
| `apps/proxy/src/runtime/mod.rs` | Giữ nhánh dựng `AutoPanel`, `V2Board`, `V2Node` + local identity |
| `apps/proxy/src/runtime/anytls.rs` | Dùng UoT v2 của 8.12 — **cùng wire format** với magic host YouYi, nên client cũ vẫn chạy |
| `apps/proxy/src/logging.rs` | Giữ filter `youyi::`, `oxrift::`, `panel_adapters::` |
| Cache | Giữ `.youyi-cache` (không đổi sang `.oxrift-cache`) để không mất geodata/cert/traffic cache |
| Đóng gói | Giữ `install.sh`, `INSTALL.md`, `PUBLISH.md`, `HUONG-DAN-SU-DUNG.md`, `tests/`, `dist/`, tên binary `youyi-linux-amd64|arm64` |

### Tương thích AnyTLS UDP và XUDP

- `anytls/udp.rs` (YouYi) và `protocol/uot.rs` (8.12) dùng **cùng host**
  `sp.v2.udp-over-tcp.arpa`, cùng framing `[u16 length][payload]`. Vì vậy node
  đã cập nhật vẫn phục vụ client YouYi cũ, đồng thời nhận client UoT v2 mới.
- `vless/xudp.rs` của YouYi đã được upstream chuyển thành `protocol/xudp.rs`.
  Bản 8.12 chỉ khác ở `receive()` trả thêm `Destination`; **wire format không
  đổi**. Bản gộp dùng module upstream để tránh trùng lặp, runtime XUDP vẫn hoạt
  động như cũ.

---

## 3. Xung đột trực tiếp và cách xử lý

| File | Xung đột | Cách xử lý |
| --- | --- | --- |
| `apps/proxy/src/main.rs` | YouYi thêm management wrapper; 8.12 đổi main | Giữ wrapper + đổi usage/version sang `youyi` |
| `apps/proxy/src/runtime/mod.rs` | 8.12 thêm TUN/system-proxy/control-egress; YouYi thêm 3 loại panel | Lấy 8.12, chèn lại 3 nhánh panel; truyền `proxy.clone()` |
| `apps/proxy/src/runtime/managed.rs` | 8.12 thêm `proxy`, `tproxy`, `snell`, `masque`, `naive`, `udp_over_tcp`, `credentials` | Lấy 8.12; đổi cache `.youyi-cache` |
| `crates/panel-adapters/src/v2node.rs` | 8.12 đổi `new(url, token, proxy)`; YouYi đổi sang `identity_files` | Hợp nhất thành `new(url, token, proxy, identity_files)` |
| `crates/panel-adapters/src/v2node/routing.rs` | 8.12 thêm secret Snell/MASQUE | Lấy 8.12 |
| `crates/proxy-config/src/schema.rs` | 8.12 thêm TUN/rule-provider/protocol; YouYi thêm panel | Lấy 8.12 + chèn panel types |
| `crates/proxy-config/src/load.rs` | 8.12 validate TUN/system-proxy; YouYi validate panel | Lấy 8.12 + 3 nhánh panel |
| `crates/proxy-core/src/protocol/anytls/mod.rs` | 8.12 dùng `uot::version`; YouYi dùng magic host | Lấy 8.12, giữ `pub mod udp` |
| `Cargo.toml` (workspace) | 8.12 dùng `h3` git, `smoltcp`; YouYi ghim `h3 0.0.8` | Lấy 8.12; giữ version `1.0.2` + release profile YouYi |
| `apps/proxy/Cargo.toml` | 8.12 thêm `tun-rs`/`socket2`; YouYi đặt binary `youyi` | Lấy 8.12 + `[[bin]] name = "youyi"` |
| `crates/panel-adapters/Cargo.toml` | YouYi dùng `log` | Thêm `log.workspace = true` |

---

## 4. Kiểm thử và build

| Bước | Kết quả |
| --- | --- |
| `cargo check --workspace` | PASS |
| `cargo test --workspace` | PASS — 28 test (24 panel-adapters, 4 proxy-core) |
| `python3 tests/e2e_v2node.py` | PASS — config → VLESS → echo → traffic report |
| `python3 tests/e2e_v2board.py` | PASS — UniProxy, token có quote/backslash |
| `python3 tests/e2e_v2node_tls.py` | PASS — local cert thay cert panel |
| `python3 tests/e2e_auto.py` | PASS — auto chọn V2Node hoặc UniProxy (stress 6/6 sau khi sửa race) |
| `python3 tests/e2e_dns_rule.py ... v2node` | PASS — DNS rule panel → custom upstream |
| `python3 tests/e2e_dns_rule.py ... v2board` | PASS — DNS rule qua UniProxy |
| `bash install.sh ... --dry-run` + `youyi check` | PASS cho `v2board-uniproxy`, `v2board` (auto), `v2node` |
| `cargo zigbuild --release --target {x86_64,aarch64}-unknown-linux-musl` | PASS — binary tĩnh, đã strip |

SHA-256 của binary (khớp `dist/SHA256SUMS`):

| Binary | SHA-256 |
| --- | --- |
| `youyi-linux-amd64` | `8e0e189aaa0b07236917e89f2a4b2dfc93d34f12ec260f65eebca8ef93170366` |
| `youyi-linux-arm64` | `db568dc56af75111dc1a88b20c2152c0e7d2487fa087ab3efc4c5136e2d999d3` |

Cả hai đều là ELF **statically linked** (musl), đã `strip`; chạy trực tiếp trên
Linux x86_64/ARM64 không cần thư viện hệ thống.

---

## 5. Nâng cấp binary trên node đang chạy

### 5.1. Cách nhanh (một node)

```bash
# 1. Tải gói mới và giải nén
unzip youyi-backen-updated.zip -d youyi-backen-updated
cd youyi-backen-updated

# 2. Chọn binary đúng kiến trúc
uname -m     # x86_64 -> amd64, aarch64 -> arm64

# 3. Cập nhật tại chỗ: thay binary, giữ nguyên /etc/youyi/config.yaml
sudo bash install.sh update --local-binary "$PWD/dist/youyi-linux-amd64"

# 4. Kiểm tra
sudo systemctl status youyi --no-pager
sudo /usr/local/bin/youyi --version
sudo journalctl -u youyi -n 50 --no-pager
```

`install.sh update` chỉ thay binary và restart service; **không ghi lại cấu
hình**, không đổi token/node id/cert. Đây là đường nâng cấp khuyến nghị.

### 5.2. Giữ kết nối hiện tại (không gián đoạn)

Binary xử lý `SIGTERM` theo hướng **graceful drain**: ngừng nhận kết nối mới,
chờ các phiên đang mở kết thúc rồi mới thoát. Tuy nhiên trong 1–2 giây systemd
restart, kết nối **mới** có thể bị từ chối. Để thực sự không gián đoạn:

1. **Nhiều node / có LB** (khuyến nghị): rút từng node khỏi LB → `install.sh
   update` → health-check → đưa lại vào LB. Lặp cho node kế tiếp. Khách đang
   kết nối qua node khác không bị ảnh hưởng.
2. **Một node**: chạy trong cửa sổ ít tải. Có thể tăng thời gian drain:
   ```bash
   sudo systemctl edit youyi
   # [Service]
   # TimeoutStopSec=30
   sudo systemctl daemon-reload
   ```
   Các phiên TCP/QUIC đang truyền dữ liệu sẽ hoàn tất; chỉ kết nối mới trong
   lúc restart là bị ảnh hưởng.
3. **Không bao giờ** chạy `install.sh install` đè lên node đang chạy nếu chỉ
   muốn nâng cấp binary — lệnh đó sẽ render lại config.

### 5.3. Rollback

```bash
# Giữ bản cũ trước khi nâng cấp
sudo cp /usr/local/bin/youyi /usr/local/bin/youyi.bak-1.0.2

# Rollback
sudo install -m 0755 /usr/local/bin/youyi.bak-1.0.2 /usr/local/bin/youyi
sudo systemctl restart youyi
```

Cấu hình `1.0.2` tương thích ngược; không cần sửa YAML khi rollback.

---

## 6. Lưu ý vận hành

- **Không dùng chung** `--panel-type=v2board` (auto) cho node REALITY nếu panel
  có cả row V2Node và UniProxy khác cấu hình; hãy chỉ định
  `--panel-type=v2board-uniproxy` như tài liệu YouYi.
- Cache mới vẫn ở `.youyi-cache`; geodata/rule-provider tải lại lần đầu có thể
  chậm hơn vài giây.
- Các tính năng mới (TUN, system proxy, REDIRECT/TPROXY) chỉ hoạt động khi cấu
  hình `config.yaml` khai báo `tun:` / `system_proxy:` / inbound tương ứng.
  Node panel hiện tại không tự bật các tính năng này, nên hành vi cũ không đổi.
- Trên Linux, `splice()` được bật qua `relay.splice: true` (mặc định của 8.12).
  Nếu gặp sự cố với một số kernel, đặt `relay.splice: false`.
