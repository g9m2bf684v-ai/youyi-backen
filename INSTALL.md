# Hướng dẫn cài đặt Youyi-Backend

Tài liệu này dành cho quản trị VPS: cài node, nối panel V2Board/Xboard/V3Board
hoặc V2Node, quản trị service và xử lý sự cố.

## 1. Yêu cầu

| Mục | Yêu cầu |
| --- | --- |
| Hệ điều hành | Linux x86_64 hoặc ARM64 |
| Init | systemd (khuyến nghị) hoặc OpenRC |
| Quyền | root |
| Lệnh | `curl`, `sha256sum` (tự cài qua apt/dnf/yum/apk nếu thiếu); `openssl` nếu dùng `--self-signed` |
| Mạng | Truy cập được GitHub (hoặc dùng `--mirror` / `--local-binary`) |
| Panel | Có token node và node ID; API node của panel phải bật |

Kiểm tra nhanh:

```bash
uname -m           # x86_64 hoặc aarch64
systemctl --version
curl -I https://github.com
```

## 2. Cài đặt

### 2.1 Panel kiểu cũ (V2Board / Xboard / V3Board)

```bash
curl -fsSL https://raw.githubusercontent.com/g9m2bf684v-ai/youyi-backen/main/install.sh | bash -s -- install \
  --panel-url=https://panel.example.com \
  --api-key=<server_token> \
  --node-id=266 \
  --node-type=vless \
  --panel-type=v2board-uniproxy \
  --cert-mode=none
```

Sau khi chạy, installer:

1. Tải binary bạn cần (`youyi-linux-amd64` hoặc `youyi-linux-arm64`) và kiểm tra SHA-256.
2. Cài vào `/usr/local/lib/youyi/youyi`, tạo lệnh quản trị `/usr/local/bin/youyi`.
3. Sinh `/etc/youyi/config.yaml` và `/etc/youyi/nodes.conf`.
4. Tạo user hệ thống `youyi`, unit `youyi.service`, bật khởi động cùng máy.
5. Kiểm tra cấu hình bằng `youyi check` trước khi chạy service.

### 2.2 Panel V2Node (cú pháp mới, khuyến nghị)

```bash
curl -fsSLo youyi-install.sh https://raw.githubusercontent.com/g9m2bf684v-ai/youyi-backen/main/install.sh
bash youyi-install.sh --interface v2node \
  --api-host 'https://panel.example.com' \
  --node-id '122' \
  --api-key '<server_token>'
```

`--interface` mặc định là `v2node`, `--api-host` tự bỏ dấu `/` cuối. Cách gọi
cũ (`--panel-url` + `--panel-type=v2node`) vẫn được giữ để các server đã cài
chạy lại script không bị lỗi.

## 3. Bảng tham số

| Tham số | Ý nghĩa |
| --- | --- |
| `install` | Cài mới hoặc cập nhật cấu hình (mặc định) |
| `add` | Thêm node, giữ nguyên node đang chạy |
| `update` | Thay binary, giữ cấu hình |
| `start`/`stop`/`restart`/`status` | Điều khiển service |
| `log [-f]` | Xem log (journalctl) |
| `config` | In cấu hình hiện tại |
| `uninstall [--purge]` | Gỡ đặt; `--purge` xoá cả `/etc/youyi` và user |
| `--interface=TYPE` | `v2node` (mặc định), `v2board` (UniProxy per-protocol), `auto` (V2Node trước, fallback UniProxy) |
| `--api-host=URL` | URL panel, bắt buộc HTTPS; tự bỏ `/` cuối. Alias: `--panel-url`, `--url` |
| `--api-key=KEY` | Token node. Alias: `--panel-key`, `--token` |
| `--node-id=ID` | ID node; nhiều ID cách nhau dấu phẩy |
| `--node-type=TYPE` | `vless`, `vmess`, `trojan`, `shadowsocks`, `hysteria2`, `tuic`, `anytls`, `mieru` |
| `--panel-type=TYPE` | Cách gọi cũ: `v2board-uniproxy` = UniProxy; `v2board` = auto; `v2node` = V2Node; alias: `xboard`, `v3board`, `xiaov2board` |
| `--cert-mode=none` | Không quản lý cert (REALITY hoặc không TLS) |
| `--cert-mode=file` | Dùng cert có sẵn trên máy (node thường) |
| `--cert-file` / `--key-file` | Đường dẫn cert/key (mặc định `/etc/youyi/cert/{cert,key}.pem`) |
| `--server-name=NAME` | Common Name/SAN khi tạo self-signed certificate |
| `--listen=ADDR` | Được chấp nhận để tương thích nhưng bị bỏ qua (port do panel quyết định) |
| `--check-interval=SEC` | Chu kỳ lấy cấu hình node (`pull_interval`, ≥10) |
| `--submit-interval=SEC` | Chu kỳ gửi traffic (`push_interval`, ≥10) |
| `--set KEY=VALUE` | `max_user_staleness`, `pull_interval`, `push_interval` |
| `--self-signed` | Tạo cert self-signed khi cert-mode=file mà thiếu file |
| `--allow-missing-cert` | Vẫn cài dù thiếu cert (service có thể lỗi TLS) |
| `--no-start` | Không khởi động service |
| `--force` | Ghi đè node đã có |
| `--dry-run` | In cấu hình, không thay đổi hệ thống |
| `--version=vX.Y.Z` | Bản phát hành cần cài |
| `--beta` | Dùng binary trong `dist/` trên nhánh `main` |
| `--repo=OWNER/NAME` | Repo GitHub khác (mặc định `g9m2bf684v-ai/youyi-backen`) |
| `--mirror=URL` | Tiền tố mirror GitHub, ví dụ `https://ghproxy.com` |
| `--download-url=URL` | Tải binary từ URL tuỳ ý |
| `--local-binary=PATH` | Cài binary có sẵn trên máy |

Mọi tham số nhận cả dạng `--flag=value` và `--flag value`.

## 4. Panel và node

### 4.1 Panel kiểu cũ

Installer ghi:

```yaml
remote_configs:
  node_266:
    interface: auto        # tự chọn V2Node hoặc UniProxy
    url: "https://panel.example.com"
    token: "..."
    node_ids: [266]
    node_type: vless       # dùng cho fallback UniProxy
```

Node lấy từ panel: `server_port`, `network`, `tls`/`security`, `tls_settings`,
`network_settings`, `flow`, `cipher`, `server_key`, `obfs`, `up_mbps`,
`down_mbps`, `ignore_client_bandwidth`, `congestion_control`, `zero_rtt`,
`padding_scheme`, `mtu`, `traffic_pattern`, `base_config`.

Giá trị `network` hỗ trợ: `tcp`, `raw`, `ws`, `grpc`, `h2`/`http`,
`httpupgrade`, `kcp`/`mkcp`, `xhttp`. `tls`: `0` (không), `1` (TLS),
`2` (REALITY, đọc `private_key`, `dest`/`target`, `short_ids`, `server_port`).

Lưu ý:

- Route Xray do panel gửi xuống (`routes`) bị bỏ qua, node chạy direct.
- Shadowsocks simple-obfs và ShadowsocksR chưa hỗ trợ.
- Port hopping (Hysteria2 `ports`) chưa hỗ trợ.
- VLESS Vision (`xtls-rprx-vision`) hỗ trợ khi REALITY/TLS.

### 4.1.1 Tự nhận diện API và hot-reload chứng chỉ

- `--panel-type=v2board-uniproxy` (khuyến nghị cho node thường) ghi
  `interface: v2board` và chỉ gọi `/api/v1/server/UniProxy/config?node_type=...`.
- `--panel-type=v2board` ghi `interface: auto`: thử `/api/v2/server/config`
  trước, fallback UniProxy. **Cảnh báo:** nếu panel có row V2Node cho cùng node
  ID nhưng cấu hình khác (ví dụ V2Node báo TLS, UniProxy báo REALITY), auto sẽ
  chọn V2Node và sinh cert self-signed. Với REALITY/node thường hãy dùng
  `v2board-uniproxy`.
- `interface: v2node` ép V2Node.
- Với `--cert-mode=file`, youyi đọc lại cặp PEM mỗi chu kỳ. Khi nội dung file
  thay đổi (gia hạn cert), adapter bỏ qua ETag để lấy cấu hình đầy đủ và runtime
  hoán đổi TLS identity tại chỗ: kết nối mới dùng cert mới, kết nối đang mở giữ
  nguyên. Không cần restart service.

### 4.2 Panel V2Node

Cài bằng `--panel-type=v2node`, **không** truyền `--node-type`:

```bash
curl -fsSL .../install.sh | bash -s -- install \
  --panel-url=https://panel.example.com --api-key=TOKEN \
  --node-id=122 --panel-type=v2node
```

```yaml
remote_configs:
  node_122:
    interface: v2node
    url: "https://panel.example.com"
    token: "..."
    node_ids: [122]
```

Nếu panel chỉ gửi `server_name` mà không kèm cert (thường gặp với AnyTLS),
truyền cert local ngay khi cài:

```bash
bash install.sh install \
  --panel-url=https://panel.example.com --api-key=<token> \
  --node-id=122 --panel-type=v2node \
  --cert-mode=file \
  --cert-file=/etc/youyi/cert/122/cert.pem \
  --key-file=/etc/youyi/cert/122/key.pem
```

Installer sinh cấu hình:

```yaml
  node_122:
    interface: v2node
    ...
    tls:
      cert_file: "/etc/youyi/cert/122/cert.pem"
      key_file: "/etc/youyi/cert/122/key.pem"
```

Cert local sẽ thay cho cert panel gửi (nếu có). Với node v2node dùng REALITY
(`tls=2`), cert local bị bỏ qua vì REALITY không dùng certificate.

V2Node gửi protocol, TLS, routing, DNS, geodata... xuống node. Có thể thêm
nhiều ID trong một binding bằng tay nếu muốn dùng chung kết nối:

```yaml
    node_ids: [122, 123]
```

### 4.3 TLS và certificate

| Panel báo | Installer | Kết quả |
| --- | --- | --- |
| `tls=0` | `--cert-mode=none` | Không TLS |
| `tls=2` (REALITY) | `--cert-mode=none` | Dùng REALITY, không cần cert |
| `tls=1` | `--cert-mode=none` | Node tự sinh cert self-signed trong `.youyi-cache/certificates/` |
| `tls=1` | `--cert-mode=file` | Dùng cert/key chỉ định (Let's Encrypt, acme.sh, certbot...) |
| `tls=1` | `--cert-mode=file --self-signed` | Sinh cert self-signed vào đường dẫn chỉ định |

Với panel v2node (`--panel-type=v2node`), mặc định TLS do panel quyết định: cert
panel gửi xuống, hoặc youyi tự sinh self-signed. Nếu panel chỉ gửi `server_name`
(không kèm cert), có thể truyền `--cert-mode=file --cert-file=... --key-file=...`
để youyi dùng cert local cho node v2node đó.

Khi dùng cert thật, giữ đường dẫn ổn định và cấp quyền đọc cho user `youyi`:

```bash
install -m 0640 -o root -g youyi /path/cert.pem /etc/youyi/cert/cert.pem
install -m 0600 -o root -g youyi /path/key.pem  /etc/youyi/cert/key.pem
youyi restart
```

`--cert-mode=http` và `--cert-mode=dns` chưa tích hợp ACME. Dùng acme.sh hoặc
certbot để lấy cert, sau đó cài với `--cert-mode=file`.

## 5. Nhiều node trên một VPS

Mỗi node là một binding riêng trong `remote_configs`:

```bash
curl -fsSL .../install.sh | bash -s -- add \
  --node-id=225 --node-type=hysteria2 --panel-type=v2board-uniproxy --cert-mode=file \
  --cert-file=/etc/youyi/cert/cert.pem --key-file=/etc/youyi/cert/key.pem
```

Hoặc truyền nhiều ID cùng giao thức ngay từ đầu:

```bash
... --node-id=266,267 --node-type=vless
```

Node mới phải có cổng khác node cũ (panel cấu hình), nếu không service báo
`conflicting listeners` khi khởi động.

### Ví dụ: đang chạy VLESS, thêm AnyTLS với cert thật

Trong panel tạo thêm node **AnyTLS** (ví dụ ID 238):
- cổng riêng, khác cổng VLESS đang chạy;
- bật TLS, `server_name`/SNI đúng domain sẽ dùng;
- gán cho đúng server này, dùng cùng server token.

Chuẩn bị cert thật cho domain đó. Nếu đã có cert (Let's Encrypt, wildcard...),
copy vào thư mục riêng của node:

```bash
install -d -m 0750 -o root -g youyi /etc/youyi/cert/238
install -m 0640 -o root -g youyi /duong/dan/fullchain.pem /etc/youyi/cert/238/cert.pem
install -m 0600 -o root -g youyi /duong/dan/privkey.pem   /etc/youyi/cert/238/key.pem
```

Nếu chưa có cert, lấy bằng certbot (cần domain trỏ về VPS, mở port 80):

```bash
certbot certonly --standalone -d anytls.example.com
install -m 0640 -o root -g youyi /etc/letsencrypt/live/anytls.example.com/fullchain.pem /etc/youyi/cert/238/cert.pem
install -m 0600 -o root -g youyi /etc/letsencrypt/live/anytls.example.com/privkey.pem   /etc/youyi/cert/238/key.pem
```

hoặc acme.sh:

```bash
acme.sh --issue --standalone -d anytls.example.com
acme.sh --install-cert -d anytls.example.com \
  --fullchain-file /etc/youyi/cert/238/cert.pem \
  --key-file       /etc/youyi/cert/238/key.pem
chown root:youyi /etc/youyi/cert/238/cert.pem /etc/youyi/cert/238/key.pem
chmod 0640 /etc/youyi/cert/238/cert.pem
chmod 0600 /etc/youyi/cert/238/key.pem
```

Thêm node (nếu 238 chưa có trong cấu hình):

```bash
curl -fsSL https://raw.githubusercontent.com/g9m2bf684v-ai/youyi-backen/main/install.sh -o /tmp/youyi.sh

bash /tmp/youyi.sh add \
  --node-id=238 \
  --node-type=anytls \
  --panel-type=v2board-uniproxy \
  --cert-mode=file \
  --cert-file=/etc/youyi/cert/238/cert.pem \
  --key-file=/etc/youyi/cert/238/key.pem
```

Nếu node 238 đã có trong `/etc/youyi/nodes.conf` (từ lần chạy lỗi trước), dùng
`install` với cùng tham số để cập nhật tại chỗ, hoặc `add --force`:

```bash
bash /tmp/youyi.sh add --force --node-id=238 --node-type=anytls \
  --panel-type=v2board-uniproxy --cert-mode=file \
  --cert-file=/etc/youyi/cert/238/cert.pem \
  --key-file=/etc/youyi/cert/238/key.pem
```

Lưu ý:
- AnyTLS bắt buộc TLS. Cert phải khớp domain/SNI mà panel phát cho client.
- Có thể dùng chung cert giữa VLESS và AnyTLS nếu cùng domain; trỏ cả hai node
  vào cùng đường dẫn.
- Không dùng `--self-signed` khi đã có cert thật.
- Cert được đọc lại mỗi chu kỳ: sau khi renew, chỉ cần ghi đè file; kết nối mới
  dùng cert mới, kết nối đang chạy không bị ngắt, không cần restart.
- VLESS REALITY không dùng cert: nếu node VLESS của bạn là REALITY thì cứ để
  `--cert-mode=none`; chỉ node AnyTLS mới cần cert.

Kiểm tra:

```bash
youyi config | grep -A8 node_238
youyi log -f        # phải thấy 2 dòng listening trên 2 cổng khác nhau
ss -ltnp | grep -E ':<port_vless>|:<port_anytls>'
```

### Trộn node thường (UniProxy) và v2node trên cùng VPS

Một process có thể phục vụ đồng thời node thường và node v2node, miễn mỗi node
có ID và cổng riêng. Ví dụ đang chạy VLESS kiểu UniProxy (node 237), thêm node
v2node (node 300):

```bash
bash /tmp/youyi.sh add \
  --node-id=300 \
  --panel-type=v2node
```

- Không truyền `--node-type` cho v2node.
- Mặc định TLS của v2node do panel quyết định. Nếu panel chỉ gửi `server_name`
  và bạn có cert riêng, thêm `--cert-mode=file --cert-file=... --key-file=...`
  (v1.1.0 hỗ trợ cert local cho cả v2node).
- `add` dùng lại panel URL/token đang lưu; hiện dùng chung một token cho các node.
- Cấu hình sẽ có `node_237` (`interface: v2board`) và `node_300`
  (`interface: v2node`); cả hai chạy trong cùng service.

## 6. Quản trị

```bash
youyi status
youyi log -f
youyi config
youyi restart
youyi uninstall          # giữ /etc/youyi
youyi uninstall --purge  # xoá cấu hình + user youyi
```

Các lệnh trên chạy qua wrapper `/usr/local/bin/youyi`; lõi thật nằm ở
`/usr/local/lib/youyi/youyi` nên `youyi run --config FILE` và
`youyi check --config FILE` vẫn hoạt động như binary gốc.

File quan trọng:

| Đường dẫn | Nội dung |
| --- | --- |
| `/etc/youyi/config.yaml` | Cấu hình binding panel (0640 root:youyi) |
| `/etc/youyi/nodes.conf` | Trạng thái installer (danh sách node) |
| `/etc/youyi/cert/` | Certificate mặc định |
| `/etc/youyi/.youyi-cache/` | Cert tự sinh, traffic chờ gửi, geo cache |
| `/etc/systemd/system/youyi.service` | Unit systemd |
| `/var/log/...` | Không dùng; log nằm trong journald |

## 7. Cập nhật và quay lui

Cập nhật lên bản mới nhất:

```bash
youyi update
```

Chỉ định bản cụ thể:

```bash
youyi update --version=v1.0.0
```

Quay lui: giữ lại binary cũ trước khi cập nhật, sau đó cài lại bằng
`--local-binary`:

```bash
cp /usr/local/lib/youyi/youyi /root/youyi.backup
youyi update
# nếu lỗi:
bash install.sh install --local-binary=/root/youyi.backup \
  --panel-url=... --api-key=... --node-id=... --node-type=... --panel-type=...
```

Cấu hình luôn được giữ khi update. `install` với cùng node ID sẽ cập nhật node
đó tại chỗ; `--force` dùng khi muốn thay hoàn toàn.

## 8. Nguồn tải binary

Thứ tự ưu tiên:

1. `--local-binary=PATH`
2. `--download-url=URL`
3. GitHub Releases: `https://github.com/<repo>/releases/download/<tag>/youyi-linux-<arch>`
4. Binary đóng sẵn: `https://raw.githubusercontent.com/<repo>/main/dist/youyi-linux-<arch>`

Mỗi nguồn đều kiểm tra `SHA256SUMS` khi có. Nếu mạng không vào được GitHub:

```bash
# dùng mirror
... | bash -s -- install ... --mirror=https://ghproxy.com

# hoặc tải thủ công rồi cài
curl -fL -o youyi https://.../youyi-linux-amd64
... | bash -s -- install ... --local-binary=./youyi
```

## 9. Phát hành bản mới (dành cho maintainer)

Repo dùng GitHub Actions (`.github/workflows/build.yml`):

1. Sửa version trong `Cargo.toml` (`[workspace.package] version`).
2. Commit và push `main`.
3. Tạo tag trùng version: `git tag v1.0.0 && git push origin v1.0.0`.
4. Workflow build amd64/arm64, chạy smoke test installer trên Ubuntu, tạo
   release với `youyi-linux-amd64`, `youyi-linux-arm64`, `SHA256SUMS`,
   `install.sh`, `LICENSE`.

Muốn cài ngay không cần release, đặt binary vào `dist/` và `dist/SHA256SUMS`
rồi dùng `--beta`:

```bash
(cd dist && sha256sum youyi-linux-* > SHA256SUMS)
```

## 10. Xử lý sự cố

| Hiện tượng | Kiểm tra |
| --- | --- |
| `The service did not stay up` | `youyi log -n 100`; thường do cổng trùng hoặc panel trả lỗi cấu hình |
| `panel returned HTTP 404` | Sai `--node-type`, `--node-id` hoặc panel chưa bật node API |
| `panel rejected node ... token` | Token hết hạn/sai; tạo lại token trong panel rồi `install` lại |
| `HTTP 409` (V2Node) | Node bị gán sai/không gán routing policy |
| Client TLS `certificate verify failed` | Node dùng cert self-signed; bật REALITY, hoặc cấp cert thật với `--cert-mode=file` |
| `Could not download youyi-linux-*` | GitHub bị chặn: dùng `--mirror` hoặc `--local-binary` |
| `The downloaded binary cannot run on this server` | Thường do `/tmp` mount `noexec`: chạy lại với `TMPDIR=/root` (bản mới tự dò thư mục chạy được). Kiểm tra thủ công: `curl -fL -o /root/youyi <url release> && chmod +x /root/youyi && /root/youyi --version` |
| Lệnh một dòng chạy xong **không in gì** | Kiểm tra bằng cách tải script rồi chạy trực tiếp: `curl -fsSL .../install.sh -o /tmp/youyi.sh && bash /tmp/youyi.sh install ...`. Nếu cách này chạy được, bản `install.sh` trên repo còn lỗi cũ (piped mode) — cập nhật lại file |
| Không thấy traffic trên panel | Kiểm tra `--check-interval`/`--submit-interval`, log `traffic report`; panel phải đúng node ID |
| Đổi domain/port nhưng node không đổi | Panel chưa cập nhật node; chờ chu kỳ `pull_interval` hoặc `youyi restart` |

Kiểm tra cấu hình trước khi restart:

```bash
youyi check --config /etc/youyi/config.yaml
```

Xem log có lọc:

```bash
journalctl -u youyi -n 200 --no-pager
journalctl -u youyi -f | grep -iE 'error|warn|traffic|panel'
```

## 11. Bảo mật

- `config.yaml` chứa token node → giữ `0640 root:youyi`.
- Service chạy user `youyi`, chỉ giữ `CAP_NET_BIND_SERVICE`.
- Không chạy binary bằng root trực tiếp; luôn dùng systemd.
- REALITY/TLS: không dùng chung private key giữa các node.
- Certificate tự sinh nằm trong `.youyi-cache/certificates/` — backup nếu cần.

## 12. Giới hạn hiện tại

- Không hỗ trợ panel Gvboard native (machine enroll), PPanel, SSPanel.
- Không hỗ trợ ShadowsocksR, simple-obfs, Hysteria v1.
- Không có ACME tự động (`http`/`dns`).
- Không áp dụng route/rule Xray do panel kiểu cũ gửi xuống.
- Không hỗ trợ port hopping cho Hysteria2/TUIC.
