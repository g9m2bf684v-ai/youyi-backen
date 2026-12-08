# Hướng dẫn sử dụng Youyi-Backend

Tài liệu vận hành đầy đủ: cài đặt, panel, chứng chỉ, nhiều node, quản trị, xử lý
sự cố và phát hành lên GitHub.

- Phiên bản binary trong gói: **1.1.0**
- Lõi: [Oxrift](https://github.com/hajidishu/oxrift) (GPL-3.0), data plane giữ nguyên
- Chạy 1 process duy nhất, không có daemon phụ

---

## 1. Yêu cầu

| Mục | Yêu cầu |
| --- | --- |
| VPS | Linux x86_64 hoặc ARM64, root |
| Init | systemd (khuyến nghị) hoặc OpenRC |
| Panel | V2Board/Xboard/V3Board (UniProxy) hoặc V2Node |
| Token | Server token của node trong panel |
| Mạng | VPS vào được GitHub, hoặc dùng `--mirror` / `--local-binary` |
| Domain/cert | Chỉ cần khi node dùng TLS thật (không cần cho REALITY) |

Kiểm tra nhanh:

```bash
uname -m
systemctl --version
curl -I https://github.com
```

---

## 2. Cài đặt một dòng

### 2.1 Node thường — UniProxy (khuyến nghị cho VLESS/REALITY)

```bash
curl -fsSL https://raw.githubusercontent.com/g9m2bf684v-ai/youyi-backen/main/install.sh | bash -s -- install \
  --panel-url=https://shandianyunbvcxz.top \
  --api-key=<TOKEN THẬT> \
  --node-id=237 \
  --node-type=vless \
  --panel-type=v2board-uniproxy
```

REALITY **không cần cert**, không truyền `--cert-mode`.

### 2.2 Node thường — TLS/AnyTLS có cert thật

```bash
install -d -m 0750 -o root -g youyi /etc/youyi/cert/238
install -m 0640 -o root -g youyi /duong/dan/fullchain.pem /etc/youyi/cert/238/cert.pem
install -m 0600 -o root -g youyi /duong/dan/privkey.pem   /etc/youyi/cert/238/key.pem

curl -fsSL https://raw.githubusercontent.com/g9m2bf684v-ai/youyi-backen/main/install.sh | bash -s -- install \
  --panel-url=https://shandianyunbvcxz.top \
  --api-key=<TOKEN THẬT> \
  --node-id=238 \
  --node-type=anytls \
  --panel-type=v2board-uniproxy \
  --cert-mode=file \
  --cert-file=/etc/youyi/cert/238/cert.pem \
  --key-file=/etc/youyi/cert/238/key.pem
```

### 2.3 V2Node API

```bash
curl -fsSL https://raw.githubusercontent.com/g9m2bf684v-ai/youyi-backen/main/install.sh | bash -s -- install \
  --panel-url=https://shandianyunbvcxz.top \
  --api-key=<TOKEN THẬT> \
  --node-id=122 \
  --panel-type=v2node
```

Không truyền `--node-type`; protocol/TLS do panel gửi xuống.

### 2.4 Auto (chỉ khi bạn chắc panel không có row V2Node khác cấu hình)

`--panel-type=v2board` thử V2Node trước rồi fallback UniProxy. Nếu panel có cả
hai row cho cùng node ID nhưng cấu hình khác (ví dụ V2Node báo TLS còn UniProxy
báo REALITY), auto có thể chọn nhầm và sinh cert self-signed. Với REALITY/node
thường, dùng `v2board-uniproxy`.

### 2.5 Cài đặt làm gì?

1. Tạo user hệ thống `youyi`, thư mục `/etc/youyi`, `/etc/youyi/cert`.
2. Ghi `/etc/youyi/config.yaml` (0640 root:youyi) và `/etc/youyi/nodes.conf`.
3. Tải binary, kiểm SHA-256, cài `/usr/local/lib/youyi/youyi`.
4. Tạo wrapper quản trị `/usr/local/bin/youyi`.
5. Tạo `youyi.service` (`LimitNOFILE=1048576`, `Restart=always`), enable + start.

---

## 3. Tham số

| Tham số | Ý nghĩa |
| --- | --- |
| `--panel-url=URL` | Panel, bắt buộc HTTPS (alias `--api-host`, `--url`) |
| `--api-key=KEY` | Server token (alias `--token`, `--panel-key`) |
| `--node-id=ID[,ID]` | Node ID, nhiều ID cách nhau dấu phẩy |
| `--node-type=TYPE` | `vless`, `vmess`, `trojan`, `shadowsocks`, `hysteria2`, `tuic`, `anytls`, `mieru` |
| `--panel-type=TYPE` | `v2board-uniproxy` (UniProxy), `v2node` (API v2), `v2board` (auto) |
| `--cert-mode=none\|file` | `file` dùng cert local; `none` để panel/self-signed |
| `--cert-file`, `--key-file` | Đường dẫn PEM |
| `--server-name=NAME` | CN/SAN khi tạo self-signed |
| `--check-interval=SEC` | Chu kỳ poll config (≥10) |
| `--submit-interval=SEC` | Chu kỳ gửi traffic (≥10) |
| `--multi` | Thêm node mới, giữ node cũ |
| `--force` | Ghi đè node đã có |
| `--dry-run` | In cấu hình, không thay đổi hệ thống |
| `--version=vX.Y.Z` | Cài bản cụ thể |
| `--beta` | Dùng binary trong `dist/` trên `main` |
| `--mirror=URL` | Mirror GitHub (khi VPS bị chặn) |
| `--local-binary=PATH` | Cài binary có sẵn |
| `--self-signed` | Tạo self-signed khi `--cert-mode=file` thiếu file |

Tham số tương thích bản Oxrift cũ: `--interface v2node`, `bash install.sh v1.1.0 ...`.

Không truyền `--panel-type`:
- có `--node-type` → UniProxy
- không có `--node-type` → V2Node

---

## 4. Panel và node

### 4.1 UniProxy (node thường)

Gọi `/api/v1/server/UniProxy/config|user|push|alive?node_type=...&node_id=...&token=...`.

Panel gửi: cổng, network (`tcp`, `ws`, `grpc`, `h2`, `httpupgrade`, `kcp`,
`xhttp`), TLS (`0/1/2`), `tls_settings`, `network_settings`, `flow`, `cipher`,
`server_key`, `obfs`, `up_mbps`, `down_mbps`, `ignore_client_bandwidth`,
`congestion_control`, `zero_rtt_handshake`, `padding_scheme`, `mtu`,
`traffic_pattern`, `base_config`.

- `tls=0`: không TLS
- `tls=1`: TLS; dùng cert panel gửi, cert local, hoặc self-signed
- `tls=2`: REALITY; cần `private_key`, `dest`/`target`, `short_ids`

### 4.2 V2Node

Gọi `/api/v2/server/config` + `/api/v1/server/UniProxy/user|push|alive` với
`node_type=v2node`. Panel quyết định protocol/TLS/routing/DNS.

### 4.3 DNS theo quy tắc (指定DNS服务器进行解析)

Youyi đọc trực tiếp mảng `routes` mà panel gửi xuống (cả UniProxy lẫn V2Node) và
chuyển quy tắc có `action` = `dns` thành `dns.rules` nội bộ. Tên miền khớp
`match` sẽ được phân giải bằng đúng DNS server trong `action_value`; tên miền
không khớp vẫn dùng DNS mặc định (system) hoặc `direct_nameserver` của policy.

`action_value` nhận các dạng panel thường lưu:

| Giá trị | Cách hiểu |
| --- | --- |
| `1.1.1.1` | UDP DNS, cổng 53 |
| `8.8.8.8:53` | UDP DNS, cổng chỉ định |
| `tcp://1.1.1.1`, `tls://dot.example.org` | DNS qua TCP hoặc DoT |
| `https://dns.google/dns-query` | DoH |
| `https+local://doh.pub/dns-query` | DoH (bỏ hậu tố `+local`) |
| `1.1.1.1,8.8.8.8` | Nhiều upstream; 8.12 truy vấn song song và dùng đáp án hợp lệ đầu tiên |
| `localhost`, `system` | DNS của hệ điều hành |

Các tiền tố `match` được hỗ trợ: `domain:` (mặc định), `full:`, `keyword:`,
`regexp:`, `geosite:`. `geosite:` cần panel cấp thêm `geodata.geosite`; nếu
không có, quy tắc đó được bỏ qua kèm cảnh báo trong log. Các action khác
(`block`, `route`, `default_out`...) không có tương đương Oxrift nên vẫn cần
khai báo lại trong policy Oxrift; Youyi ghi log một lần mỗi lần đồng bộ.

Quy tắc DNS được cập nhật cùng lúc với cấu hình node: kết nối đang chạy giữ
DNS cũ, kết nối mới dùng DNS mới, không cần restart.

### 4.4 Cấu hình sinh ra

```yaml
schema_version: 2
logging:
  level: info
remote_configs:
  node_237:
    interface: v2board
    url: "https://panel.example.com"
    token: "..."
    node_ids: [237]
    node_type: vless
  node_238:
    interface: v2board
    url: "https://panel.example.com"
    token: "..."
    node_ids: [238]
    node_type: anytls
    tls:
      cert_file: "/etc/youyi/cert/238/cert.pem"
      key_file: "/etc/youyi/cert/238/key.pem"
```

---

## 5. Chứng chỉ

| Tình huống | Cách làm |
| --- | --- |
| REALITY | `--cert-mode=none`, không cần cert |
| TLS, panel gửi cert | Không cần cờ cert |
| TLS, self-signed | `--cert-mode=none` hoặc `file --self-signed` |
| TLS, cert thật | `--cert-mode=file --cert-file ... --key-file ...` |

Cert thật phải:
- khớp domain/SNI panel phát cho client;
- đọc được bởi user `youyi` (`0640 root:youyi` cert, `0600` key).

Lấy cert bằng certbot:

```bash
certbot certonly --standalone -d anytls.example.com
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

Hot-reload: thay file PEM, youyi phát hiện trong chu kỳ poll (≤60s), kết nối mới
dùng cert mới, kết nối đang chạy không bị ngắt. Không cần restart.

Self-signed được lưu 1 file nhỏ/node trong `/etc/youyi/.youyi-cache/certificates/`
để cert ổn định qua restart (không có daemon, không thêm RAM).

---

## 6. Nhiều node trên một VPS

Mỗi node là một entry `remote_configs`, cần **cổng riêng** trong panel. Chạy lại
`install` với node ID mới hoặc dùng `add`:

```bash
curl -fsSL https://raw.githubusercontent.com/g9m2bf684v-ai/youyi-backen/main/install.sh -o /tmp/youyi.sh

# thêm AnyTLS 238 (cert thật)
bash /tmp/youyi.sh add \
  --node-id=238 --node-type=anytls --panel-type=v2board-uniproxy \
  --cert-mode=file \
  --cert-file=/etc/youyi/cert/238/cert.pem \
  --key-file=/etc/youyi/cert/238/key.pem
```

Nếu node đã có trong `nodes.conf`: dùng `install` với cùng ID hoặc `add --force`.

Kiểm tra:

```bash
youyi config | grep -E 'node_|interface|node_type'
youyi log -f
ss -ltnp | grep youyi
```

---

## 7. Quản trị

```bash
youyi status
youyi log -f
youyi config
youyi restart
youyi update
youyi uninstall            # giữ /etc/youyi
youyi uninstall --purge    # xoá cấu hình + user
```

| Đường dẫn | Nội dung |
| --- | --- |
| `/etc/youyi/config.yaml` | Cấu hình panel/node (0640 root:youyi) |
| `/etc/youyi/nodes.conf` | Danh sách node installer quản lý |
| `/etc/youyi/cert/` | Cert mặc định / theo node |
| `/etc/youyi/.youyi-cache/` | Cert tự sinh, traffic journal, geo cache |
| `/usr/local/lib/youyi/youyi` | Binary lõi |
| `/usr/local/bin/youyi` | Wrapper quản trị |
| `/etc/systemd/system/youyi.service` | Unit systemd |

Kiểm tra cấu hình trước khi restart:

```bash
youyi check --config /etc/youyi/config.yaml
```

---

## 8. Nâng cấp / quay lui

```bash
youyi update
youyi update --version=v1.1.0
```

Quay lui:

```bash
cp /usr/local/lib/youyi/youyi /root/youyi.backup
youyi update
# nếu lỗi, cài lại bản cũ:
bash /tmp/youyi.sh install --local-binary=/root/youyi.backup ... (các tham số node)
```

`install` cùng node ID cập nhật tại chỗ; `--force` khi muốn thay hoàn toàn.

---

## 9. Xử lý sự cố

| Hiện tượng | Nguyên nhân / cách xử lý |
| --- | --- |
| Lệnh một dòng không in gì | Tải script rồi chạy trực tiếp để thấy lỗi; kiểm tra VPS vào được GitHub |
| `The downloaded binary cannot run` | Xem kiến trúc/`file`; dùng `--local-binary` nếu cần |
| `panel returned HTTP 500` | Sai token, node ID hoặc `node_type`; thử `v2board-uniproxy` |
| `token is error` / `server is not exist` | Token/node không khớp panel |
| REALITY nhưng log `generated node TLS certificate` | Panel trả `tls=1` hoặc auto chọn V2Node; dùng `v2board-uniproxy`, kiểm tra security panel = REALITY |
| `bind ... Address in use` | Process cũ/Elise giữ cổng: `ss -ltnp`, stop dịch vụ cũ |
| `permission denied` khi đọc cert | `chown root:youyi`, `chmod 0640/0600` |
| Client TLS lỗi cert | Cert self-signed hoặc sai SNI; dùng cert thật hoặc REALITY |
| Node không online | `youyi log -f`; kiểm tra port/firewall, node đã gán server |
| Đổi cert không có hiệu lực | Chờ chu kỳ poll hoặc kiểm tra lại đường dẫn trong `config.yaml` |
| Quy tắc `指定DNS服务器进行解析` không có tác dụng | `youyi log -f` xem cảnh báo `ignoring legacy ...`; kiểm tra `action_value` có dạng được hỗ trợ, và với `geosite:` phải có `geodata` |

Log hữu ích:

```bash
journalctl -u youyi -n 200 --no-pager
journalctl -u youyi -f
```

---

## 10. Đưa lên GitHub (repo mới)

### 10.1 Tạo repo

Tạo repo tên **`youyi-backen`**, nhánh `main`. Nếu dùng tên/owner khác, sửa
`DEFAULT_REPO` trong `install.sh` hoặc truyền `--repo=OWNER/NAME`.

### 10.2 Upload

Cách A — GitHub Desktop:

1. Giải nén `youyi-backen.zip`.
2. Tạo repo mới, chép **nội dung** thư mục `youyi-backen/` vào.
3. Commit + Push.

Cách B — dòng lệnh (repo mới, rỗng):

```bash
cd youyi-backen
git init -b main
git add -A
git commit -m "youyi-backend v1.1.0"
git remote add origin https://github.com/<USER>/youyi-backen.git
git push -u origin main
```

Cách C — GitHub web: tạo repo → **Add file → Upload files** → kéo nội dung
thư mục vào (giữ cấu trúc). Binary trong `dist/` dưới 25 MB nên upload được.

### 10.3 Tạo release

Khuyến nghị tạo release `v1.1.0`:

- Vào **Releases → Draft a new release**.
- Tag `v1.1.0`.
- Upload:
  - `dist/youyi-linux-amd64`
  - `dist/youyi-linux-arm64`
  - `dist/SHA256SUMS`
  - `install.sh`
  - `LICENSE`

Nếu chưa tạo release, installer v1.1.0 tự phát hiện không có release mới và tải
binary từ `dist/` trên `main` — vẫn cài được.

Nếu dùng GitHub Actions: `.github/workflows/build.yml` sẽ tự build và tạo release
khi push tag `v1.1.0` (cần bật Actions).

### 10.4 Kiểm tra sau upload

```bash
curl -fsSL https://raw.githubusercontent.com/<USER>/youyi-backen/main/install.sh | bash -s -- --help | head -2
```

Phải thấy `Youyi-Backend installer / manager...`.

---

## 11. Bảo mật & giới hạn

- `config.yaml` chứa token → `0640 root:youyi`; không commit file này lên GitHub.
- Service chạy user `youyi`, chỉ giữ `CAP_NET_BIND_SERVICE`.
- Không chạy binary bằng root trực tiếp.
- Không chia sẻ private key REALITY/cert giữa các node.
- Chưa hỗ trợ: ShadowsocksR, simple-obfs, Hysteria v1, port hopping, ACME tự
  động (`http`/`dns`), Gvboard native/PPanel/SSPanel.
- Route Xray do panel classic gửi xuống bị bỏ qua (node chạy direct).
- Không build sẵn Windows `.exe`; source vẫn portable.
- Config dùng `remote_configs` (không phải key `nodes:`); installer quản lý danh
  sách node trong `/etc/youyi/nodes.conf`.
