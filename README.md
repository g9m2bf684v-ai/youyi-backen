# Youyi-Backend

Node backend viết bằng Rust trên lõi [Oxrift](https://github.com/hajidishu/oxrift)
(GPL-3.0): VLESS, VMess, Trojan, Shadowsocks, Hysteria2, TUIC, AnyTLS, Mieru.
Một binary dùng cho cả **UniProxy** (node thường) và **V2Node API**:
- Node thường/REALITY: `--panel-type=v2board-uniproxy` (khuyến nghị).
- V2Node: `--panel-type=v2node`.
- Auto: `--panel-type=v2board` (thử V2Node trước, fallback UniProxy).

- Data plane giữ nguyên 100% lõi Oxrift: Tokio runtime, buffer pooling, QUIC,
  TLS/REALITY, routing, DNS. Không thêm tiến trình nền, không thêm RSS/CPU khi
  không dùng tính năng mới.
- Release profile: `opt-level = 3`, `lto = true`, `codegen-units = 1`,
  `strip = true` để binary nhỏ nhất có thể.

> **Bản cập nhật này** đã gộp lõi Oxrift 8.12 (DNS DoH3/DoQ, fake-IP, Snell,
> NaïveProxy, MASQUE, UoT, TUN, system proxy, REDIRECT/TPROXY, rule-sets…).
> Xem [CAP-NHAT-8.12.md](CAP-NHAT-8.12.md) để biết phần nào được giữ nguyên và
> cách nâng cấp binary không gián đoạn.

## Cài đặt một dòng

Chạy bằng `root` trên VPS Linux (x86_64/ARM64, systemd hoặc OpenRC/Alpine).
Lệnh chuẩn cho node **v2node** (tương thích cú pháp Oxrift):

```bash
curl -fsSLo youyi-install.sh https://raw.githubusercontent.com/g9m2bf684v-ai/youyi-backen/main/install.sh
bash youyi-install.sh --interface v2node \
  --api-host 'https://panel.example.com' \
  --node-id '12' \
  --api-key '<server_token THẬT>'
```

Node thường (UniProxy: VLESS/REALITY, VMess, Trojan, AnyTLS...) dùng
`--interface v2board` kèm `--node-type`; chế độ auto dùng `--interface auto`:

```bash
bash youyi-install.sh --interface v2board \
  --api-host 'https://panel.example.com' --node-id '266' \
  --node-type vless --api-key '<server_token>'
```

Có cert riêng cho node TLS/AnyTLS:

```bash
mkdir -p /etc/youyi/cert
# copy cert/key vào /etc/youyi/cert/cert.pem và /etc/youyi/cert/key.pem

curl -fsSL https://raw.githubusercontent.com/g9m2bf684v-ai/youyi-backen/main/install.sh | bash -s -- install \
  --panel-url=https://panel.example.com \
  --api-key=<server_token> \
  --node-id=266 \
  --node-type=anytls \
  --panel-type=v2board-uniproxy \
  --cert-mode=file \
  --cert-file=/etc/youyi/cert/cert.pem \
  --key-file=/etc/youyi/cert/key.pem
```

Installer sẽ:

1. Ghi giao diện tương ứng: `v2board-uniproxy` → `interface: v2board`
   (`/api/v1/server/UniProxy/*`); `v2node` → `interface: v2node`;
   `v2board` → `interface: auto` (V2Node trước, fallback UniProxy).
2. Tạo `/etc/youyi/cert`, `/etc/youyi/config.yaml` (0640 `root:youyi`),
   `/etc/youyi/nodes.conf`, user `youyi`, unit `youyi.service`
   (`LimitNOFILE=1048576`, `Restart=always`), lệnh quản trị `/usr/local/bin/youyi`.

| `--panel-type` | Ý nghĩa |
| --- | --- |
| `v2board-uniproxy` (khuyến nghị cho node thường) | UniProxy per-protocol: VLESS/REALITY, VMess, Trojan, AnyTLS... |
| `v2board` | Auto: thử V2Node trước, fallback UniProxy |
| `v2node` | Chỉ V2Node API (không cần `--node-type`) |

> **Quan trọng:** nếu panel có cả row V2Node và node UniProxy cho cùng node ID
> nhưng cấu hình khác nhau (ví dụ V2Node báo TLS còn UniProxy báo REALITY), auto
> `v2board` có thể chọn V2Node và sinh cert self-signed. Khi dùng REALITY hoặc
> node thường, hãy chỉ định `--panel-type=v2board-uniproxy`.
> Không truyền `--panel-type` mà có `--node-type` cũng mặc định UniProxy.

### Tham số chính

| Tham số | Ý nghĩa |
| --- | --- |
| `--interface=TYPE` | `v2node` (mặc định) / `v2board` / `auto` |
| `--api-host=URL` | Panel, bắt buộc HTTPS; tự bỏ dấu `/` cuối (alias `--panel-url`, `--url`) |
| `--api-key=KEY` | Server token của node (alias `--token`) |
| `--node-id=ID[,ID]` | Node ID, có thể nhiều ID |
| `--node-type=TYPE` | `vless`, `vmess`, `trojan`, `shadowsocks`, `hysteria2`, `tuic`, `anytls`, `mieru` |
| `--cert-mode=none\|file` | `file` dùng cert local; `none` để panel quyết định/self-signed |
| `--cert-file`, `--key-file` | Đường dẫn PEM khi `--cert-mode=file` |
| `--multi` | Thêm node mới, giữ các node đang chạy |
| `--force` | Ghi đè node đã có trong cấu hình |
| `--check-interval`, `--submit-interval` | Chu kỳ poll config / gửi traffic (giây) |
| `--version=vX.Y.Z`, `--beta` | Chọn bản binary (release hoặc `dist/` trên main) |
| `--dry-run` | In cấu hình rồi thoát |

Chạy lại `install` với `--node-id` mới sẽ tự thêm node, không ghi đè node cũ.
`add` là cách tương đương cho node bổ sung.

## Quản trị

```bash
youyi start | stop | restart | status
youyi log -f
youyi config
youyi update
youyi uninstall          # giữ /etc/youyi
youyi uninstall --purge  # xoá cấu hình + user hệ thống
```

Các lệnh này chạy qua wrapper `/usr/local/bin/youyi`; binary lõi ở
`/usr/local/lib/youyi/youyi`. Wrapper chỉ là shell, không chạy nền.

Thêm node thứ hai:

```bash
curl -fsSL https://raw.githubusercontent.com/g9m2bf684v-ai/youyi-backen/main/install.sh | bash -s -- add \
  --node-id=225 --node-type=hysteria2 --panel-type=v2board-uniproxy \
  --cert-mode=file --cert-file=/etc/youyi/cert/cert.pem --key-file=/etc/youyi/cert/key.pem
```

## Cấu hình

File chính: `/etc/youyi/config.yaml` (bản cũ `/etc/youyi/youyi.yaml` được tự
động đổi tên khi cài lại). Mỗi node là một entry trong `remote_configs`:

```yaml
schema_version: 2

remote_configs:
  node_266:
    interface: v2board       # UniProxy; dùng "auto"/"v2node" nếu cần
    url: "https://panel.example.com"
    token: "..."
    node_ids: [266]
    node_type: vless

  node_155:
    interface: v2node        # ép V2Node API
    url: "https://panel.example.com"
    token: "..."
    node_ids: [155]
    tls:                     # cert local (thay cho cert panel gửi)
      cert_file: "/etc/youyi/cert/155/cert.pem"
      key_file: "/etc/youyi/cert/155/key.pem"
```

- `interface: auto` thử V2Node trước; nếu panel không có API đó thì dùng
  `node_type` để gọi UniProxy.
- `interface: v2board` = chỉ UniProxy; `interface: v2node` = chỉ V2Node.
- Cert local được đọc lại mỗi chu kỳ; khi file được gia hạn, kết nối mới dùng
  cert mới, kết nối đang chạy không bị ngắt.
- Không truyền cert local: dùng cert panel gửi; nếu panel chỉ gửi `server_name`
  thì node tự sinh self-signed (lưu trong `/etc/youyi/.youyi-cache/certificates/`,
  một file nhỏ mỗi node để cert ổn định qua restart).

Kiểm tra và nạp lại:

```bash
youyi check --config /etc/youyi/config.yaml
youyi restart
```

## Panel và tài nguyên

| Panel | Cách dùng |
| --- | --- |
| V2Board / Xboard / V3Board — node thường | `--panel-type=v2board-uniproxy` (khuyến nghị) |
| V2Node | `--panel-type=v2node` (hoặc `v2board` để auto) |
| Gvboard native / PPanel / SSPanel | chưa hỗ trợ |

Về tài nguyên: lõi mạng không đổi so với Oxrift. Phần thêm chỉ là adapter panel,
đọc file cert mỗi chu kỳ (2 file nhỏ) và các task quản lý node. Không có daemon
phụ, không polling dày thêm. Mỗi node là một binding; nhiều node = nhiều listener
và task sync như thiết kế multi-node của Oxrift.

## Tự build

```bash
cargo build --release -p oxrift
./target/release/youyi --version
```

GitHub Actions build amd64/arm64, chạy e2e (UniProxy, V2Node, auto, TLS cert
local) và tạo release khi push tag `vX.Y.Z`.

## Giấy phép

Lõi Oxrift: GPL-3.0. Xem [LICENSE](LICENSE).
