# Sửa lỗi tính năng “指定DNS服务器进行解析” trong youyi-backen

Tài liệu này ghi lại nguyên nhân, phạm vi thay đổi và cách kiểm chứng bản vá cho
tính năng định tuyến DNS theo quy tắc (panel hiển thị **“指定DNS服务器进行解析”**,
`action = "dns"`). Bản vá áp dụng cho cả hai giao diện panel: **V2Node**
(`/api/v2/server/config`) và **V2Board UniProxy**
(`/api/v1/server/UniProxy/config`).

## 1. Nguyên nhân

### 1.1. v2node (Go) xử lý như thế nào

- `api/v2board/node.go` khai báo `Route { Id, Match, Action, ActionValue }`; panel
  gửi `routes: [{id, match: [...], action: "dns", action_value: "..."}]`.
- `core/custom.go` (nhánh `case "dns"`) tạo một `dns.NameServerConfig` với
  `Domains = route.Match` và `SkipFallback = true`, rồi ghép vào DNS app của Xray.
- `core/outbound.go` đặt outbound `freedom` với `DomainStrategy: "UseIPv4v6"`,
  nên Xray phân giải đích qua DNS app nội bộ; DNS app chọn đúng upstream theo
  `match` đã khai báo. Xray chấp nhận `1.1.1.1`, `8.8.8.8:53`, `tcp://…`,
  `https://…/dns-query`, `https+local://…` trong `action_value`.

### 1.2. youyi-backen (Rust) đánh rơi quy tắc ở đâu

1. **`crates/panel-adapters/src/v2board.rs`** — khi chuẩn hoá cấu hình UniProxy,
   adapter gán cứng `"routes": []`. Toàn bộ mảng `routes` (gồm cả `action = dns`)
   bị bỏ ngay từ tầng đọc panel.
2. **`crates/panel-adapters/src/v2node.rs`** — `routes` có được deserialize
   nhưng ngay sau đó bị chặn:
   `ensure!(self.routes.is_empty(), "panel returned legacy Xray routes; ...")`.
   Không có bất kỳ đoạn mã nào chuyển `action = "dns"` / `action_value` thành cấu
   hình DNS của youyi.
3. **`crates/proxy-core/src/dns/*`** — lõi đã có đầy đủ: `Dns.rules` theo
   domain → nameserver, cache TTL (`dns/cache.rs`), DoH/DoT/UDP/TCP
   (`dns/upstream.rs`, `dns/doh.rs`). Nhưng:
   - không có đường nào tạo `Dns` từ quy tắc panel (chỉ từ `oxrift_routing.dns`);
   - mỗi rule chỉ tham chiếu được **một** nameserver;
   - DNS rule không hỗ trợ `geosite`;
   - khi không có `Dns` (`Resolver.state = None`), `Resolver::target` rơi thẳng
     về resolver hệ thống — đúng với triệu chứng “không có tác dụng”.
4. **`apps/proxy/src/runtime/managed/policy.rs`** — policy chỉ được dựng từ
   `oxrift_routing`. Tầng relay/`Router` không có lỗi: DNS được tra tại
   `Router::connect` → `Resolver::tcp`, và mỗi kết nối đang chạy giữ `Arc<Router>`
   cũ nên cập nhật cấu hình không làm rớt kết nối.

Tóm lại: **thiếu tầng chuyển đổi quy tắc panel → DNS policy**, không phải lỗi
của relay hay của bộ phân giải.

## 2. Thay đổi

### Panel adapter

| Tệp | Thay đổi |
| --- | --- |
| `crates/panel-adapters/src/legacy.rs` (mới) | Đọc và chuyển `routes` kiểu Xray: `action = dns` → `dns.rules`; `domain:`/`full:`/`keyword:`/`regexp:`/`geosite:`; chuẩn hoá `action_value`; gộp vào policy Oxrift đang gán; log cảnh báo cho action chưa hỗ trợ. |
| `crates/panel-adapters/src/v2node.rs` | Bỏ chặn `routes`; gộp DNS rule vào `RoutingPolicy`; nếu panel trả định dạng Oxrift mà lược `routes`, gọi thêm một lần `/api/v2/server/config` không kèm tham số format (chỉ khi cấu hình node thay đổi) để lấy lại quy tắc. |
| `crates/panel-adapters/src/v2board.rs` | Truyền `routes` của panel qua bước chuẩn hoá thay vì `[]`. |
| `crates/panel-adapters/src/lib.rs` | Khai báo module `legacy`. |

`action_value` được chấp nhận ở các dạng:

| Panel nhập | youyi dùng |
| --- | --- |
| `1.1.1.1` | `udp://1.1.1.1:53` |
| `8.8.8.8:53` | `udp://8.8.8.8:53` |
| `[2606:4700:4700::1111]:53` | `udp://[2606:4700:4700::1111]:53` |
| `tcp://1.1.1.1`, `tls://dot.example.org` | giữ nguyên (cổng 53/853) |
| `https://dns.google/dns-query` | giữ nguyên (DoH) |
| `https+local://doh.pub/dns-query` | `https://doh.pub/dns-query` |
| `1.1.1.1,8.8.8.8` | hai nameserver, thử lần lượt |
| `localhost`, `system`, `os` | `system` |

Mỗi entry trong `match` sinh một `DnsRule` riêng vì Xray coi các entry là **hoặc**
(OR), còn youyi kết hợp nhiều điều kiện trong một rule theo kiểu **và** (AND).
Cách này giữ đúng ngữ nghĩa OR mà không đổi semantics của `Selector`.

### Phạm vi panel và giao thức

Panel gvboard (Go) trả `routes` cho **cả hai** endpoint: `UniConfig`
(`/api/v1/server/UniProxy/config`) và `V2Config` (`/api/v2/server/config`) đều
gọi `withRoutes` (`internal/nodeapi/config.go`). Panel bỏ qua tham số
`routing_format=oxrift-v1`, nên youyi luôn nhận `routes` dạng Xray — đúng đường
đã sửa. Trường `match` có thể là **mảng** hoặc **chuỗi** (một số bản ghi cũ);
adapter chấp nhận cả hai, còn `match` dạng object bị bỏ qua (không biến thành
resolver mặc định).

| Chế độ cài | Adapter | Kết quả |
| --- | --- | --- |
| `--panel-type=v2board-uniproxy` (node thường) | `v2board.rs` → `normalize` → `legacy` | `routes` được giữ nguyên và chuyển thành `dns.rules` |
| `--panel-type=v2board` (auto) | `auto.rs` chọn V2Node hoặc UniProxy | cả hai nhánh đều qua cùng bước chuyển đổi |
| `--panel-type=v2node` | `v2node.rs` | `routes` được gộp vào policy; `oxrift_routing` (nếu có) vẫn được giữ |

Mọi giao thức inbound đều đi qua `Router` của `proxy-core`, nơi gọi
`Resolver` (áp dụng DNS rule) trước khi dial:

| Giao thức | TCP | UDP |
| --- | --- | --- |
| VLESS | `connections.rs` → `router.connect` | XUDP `xudp.rs` / `xudp/global.rs` → `router.udp`; UDP native → `resolver.udp` (sau `validate_direct_udp`) |
| VMess | `connections.rs` → `router.connect` | `connections.rs` → `router.udp` |
| Trojan | `connections.rs` → `router.connect` | `connections.rs` → `router.udp` |
| Shadowsocks | `connections.rs` → `router.connect` | `datagrams.rs` → `resolver.udp` (sau `validate_direct_udp`) |
| Hysteria2 / TUIC | `quic/mod.rs` → `router.connect` | `quic/datagrams.rs` → `resolver.udp_address` (sau `validate_direct_udp`) |
| AnyTLS | `anytls.rs` → `router.connect` | `anytls.rs` → `router.udp` |
| Mieru | `mieru.rs` → `router.connect` | `stream_udp.rs` → `router.udp` |
| SOCKS5 (nếu bật) | `connections.rs` → `router.connect` | `socks_udp.rs` → `router.udp_for_association` |

Không còn lời gọi `tokio::net::lookup_host` nào trong đường outbound của
giao thức; resolver hệ thống chỉ dùng khi panel không gửi `dns` (hành vi cũ),
để phân giải địa chỉ của chính server proxy, hoặc bootstrap cho upstream DNS.

### Proxy config & core

| Tệp | Thay đổi |
| --- | --- |
| `crates/proxy-config/src/dns.rs` | `DnsRule.nameservers` (danh sách, thử lần lượt), `DnsRule.geosite`, `nameserver` thành tuỳ chọn (dùng một trong hai). |
| `crates/proxy-core/src/dns/config.rs` | Biên dịch rule với nhiều upstream, hỗ trợ GeoSite, `RuleMatcher` cho phép domain **hoặc** geosite. |
| `crates/proxy-core/src/dns/mod.rs` | `Resolver::new` nhận `GeoData`; `target()` thử lần lượt các upstream của rule; thêm `validate_upstream()` cho adapter kiểm tra trước. |
| `crates/proxy-core/src/routing.rs` | Truyền `GeoData` vào resolver. |
| `crates/proxy-core/src/routing/geodata/mod.rs` | `resolve_site` / `matches_site` (đọc snapshot, an toàn khi dữ liệu được refresh). |

### Tài liệu

`docs/dns.md`, `docs/panels/v2node.md`, `HUONG-DAN-SU-DUNG.md`.

## 3. Tác động RAM / CPU

- Không thêm thread, task nền hay buffer mới. Rule được biên dịch một lần mỗi lần
  panel đổi cấu hình (đã chạy trong `spawn_blocking` sẵn có).
- Tra rule là quét chuỗi trên danh sách nhỏ (chỉ các rule `action = dns`), cache
  TTL dùng lại nguyên `dns/cache.rs` (mặc định 4096 entry).
- `Resolver::target` mượn thẳng slice upstream của rule (`&[usize]`) thay vì
  clone `Vec` cho mỗi kết nối, kể cả khi cache hit — không thêm cấp phát.
- Fallback nhiều upstream chỉ chạy khi upstream trước lỗi/không trả IP.
- Kết nối đang chạy giữ `Arc<Router>` cũ; kết nối mới dùng policy mới — không
  restart, không rớt kết nối.

## 4. Kiểm chứng

```bash
cargo check --workspace          # 0 error
cargo test --workspace           # 27 test, 0 failed
```

Kết quả trên máy build: **22 test panel-adapters + 5 test proxy-core, 100% PASS**
(gồm test mô phỏng payload 380+ quy tắc, các định dạng `action_value`, gộp policy,
và test phân giải thật với hai DNS server UDP nội bộ: domain khớp đi đúng
upstream, domain không khớp đi DNS mặc định, danh sách upstream có fallback).

Ngoài unit test, một bài end-to-end mới (`tests/e2e_dns_rule.py`) dựng panel
giả gửi `routes` có `action: dns`, một DNS server UDP nội bộ, rồi bắt node kết
nối tới `echo.test`; test xác nhận DNS server tuỳ chỉnh nhận đúng truy vấn và
kết nối thành công:

```bash
python3 tests/e2e_dns_rule.py target/release/youyi v2node
python3 tests/e2e_dns_rule.py target/release/youyi v2board
# node: INFO applying 1 panel DNS rule(s) with 1 custom upstream(s)
# PASS [v2node]: 指定DNS服务器进行解析 -> custom DNS upstream -> echo
# PASS [v2board]: 指定DNS服务器进行解析 -> custom DNS upstream -> echo
```

Cả 4 bài e2e cũ (`e2e_v2board`, `e2e_v2node`, `e2e_v2node_tls`, `e2e_auto`) cũng
chạy lại trên binary release và đều PASS.

Trên node thật:

```bash
journalctl -u youyi -f | grep -i "panel DNS"
# applying N panel DNS rule(s) with M custom upstream(s)
```

Nếu thấy `skipping legacy DNS match …` thì entry đó không có tương đương
(`geoip:`, hoặc `geosite:` khi panel không cấu hình `geodata.geosite`).
Các action `block` / `route` / `default_out` vẫn cần khai báo lại trong policy
Oxrift; node ghi log một lần mỗi lần đồng bộ.

## 5. Giới hạn đã biết

- `geosite:` trong DNS rule cần `geodata.geosite` (panel gửi kèm policy Oxrift).
  Không có nguồn dữ liệu thì entry bị bỏ qua kèm cảnh báo, không làm hỏng node.
- `quic://` (DoQ) và `h2c://` chưa được hỗ trợ; entry bị bỏ qua và ghi log, các
  upstream còn lại trong cùng `action_value` vẫn hoạt động.
- `https+local://` được chuyển thành `https://` (youyi luôn xác thực chứng chỉ).
- Các action Xray khác (`block`, `block_ip`, `route`, `route_ip`, `default_out`,
  `protocol`) chưa được chuyển đổi; trước bản vá chúng cũng bị bỏ qua (v2board)
  hoặc làm hỏng đồng bộ (v2node).

## 6. Build bản phát hành

```bash
cargo build --locked --release -p oxrift
```

`Cargo.toml` đã đặt `opt-level = 3`, `lto = true`, `codegen-units = 1`,
`strip = true`. Bản build kiểm chứng trên máy phát triển (macOS arm64) cho ra
`youyi` 16 MB, `youyi 1.0.2`, kèm trong gói tại `dist/youyi-macos-arm64`. CI (`.github/workflows`) build `youyi-linux-amd64` và
`youyi-linux-arm64`; **các tệp trong `dist/` của bản zip gốc là build cũ trước
bản vá và đã được loại bỏ khỏi gói bàn giao** — hãy chạy CI (hoặc build trên
Linux) rồi cập nhật `dist/` + `SHA256SUMS` trước khi phát hành, vì `install.sh`
có thể tải binary từ `dist/` trên nhánh `main`.
