# Cập nhật installer YouYi 1.1.0 — cú pháp Oxrift mới

## 1. Cờ tham số mới (tương thích ngược)

| Cờ | Giá trị | Ghi chú |
|---|---|---|
| `--interface` | `v2node` (mặc định), `v2board`, `auto` | `v2board` = UniProxy per-protocol; `auto` = thử V2Node rồi fallback |
| `--api-host` | URL panel | Alias cũ `--panel-url`, `--url`, `--host`; tự bỏ toàn bộ `/` cuối |
| `--node-id` | `12` hoặc `12,13` | Giữ nguyên |
| `--api-key` | token | Alias cũ `--token`, `--panel-key`, `--key` |
| `--node-type` | `vless`… | Bắt buộc với `--interface v2board`; tuỳ chọn với `auto` |
| `--panel-type` | `v2board-uniproxy`, `v2board`, `v2node` | Cách gọi cũ, vẫn hoạt động |

Lệnh chuẩn mới:

```bash
curl -fsSLo youyi-install.sh https://raw.githubusercontent.com/g9m2bf684v-ai/youyi-backen/main/install.sh
bash youyi-install.sh --interface v2node \
  --api-host 'https://panel.example.com' \
  --node-id '12' \
  --api-key '<server_token>'
```

Tương thích server cũ (không cần đổi lệnh đã lưu):

```bash
bash install.sh install --panel-url https://panel.example.com \
  --api-key <token> --node-id 266 --node-type vless --panel-type v2board-uniproxy
```

## 2. Thay đổi trong script

- `--interface v2board` ánh xạ `interface: v2board` (UniProxy), khác với
  `--panel-type v2board` cũ (ánh xạ `interface: auto`). Đây là chủ ý để giữ
  tương thích ngược.
- `--api-host` được chuẩn hoá bỏ `/` cuối trước khi ghi YAML và so sánh state.
- Tự cài `curl`/`ca-certificates`/`coreutils` qua `apt-get`, `dnf`, `yum`, `apk`
  khi thiếu.
- Alpine/BusyBox: fallback `addgroup`/`adduser`, `su -s /bin/sh` thay `runuser`;
  OpenRC (`rc-service`, `/etc/init.d/youyi`) và systemd đều được hỗ trợ.
- Wrapper `/usr/local/bin/youyi` tự nhận systemd/OpenRC cho start/stop/status/log/uninstall.
- `scripts/install.sh` được đồng bộ **cùng nội dung** với `install.sh` gốc.

## 3. Upload file install.sh lên GitHub Raw

```bash
cd youyi-backen
git add install.sh scripts/install.sh README.md INSTALL.md CAP-NHAT-INSTALLER.md
git commit -m "feat(installer): Oxrift-compatible --interface/--api-host flags"
git push origin main
```

Sau khi push, URL thô:

```text
https://raw.githubusercontent.com/g9m2bf684v-ai/youyi-backen/main/install.sh
```

Kiểm tra:

```bash
curl -fsSL https://raw.githubusercontent.com/g9m2bf684v-ai/youyi-backen/main/install.sh | head -5
```

## 4. Upload lên Cloudflare R2 / self-host

```bash
# Upload file và đặt Content-Type text/x-shellscript, Cache-Control no-store
aws s3 cp install.sh s3://<bucket>/youyi/install.sh \
  --endpoint-url https://<account>.r2.cloudflarestorage.com \
  --content-type 'text/x-shellscript' \
  --cache-control 'no-store'
```

Hoặc dùng dashboard R2 → Upload → Custom domain, rồi kiểm tra:

```bash
curl -fsSL https://<r2-domain>/youyi/install.sh | head -5
```

Trong gvboard: **Admin → 系统配置 → 节点 → 节点一键安装脚本 URL** dán URL R2
này; lệnh `一键安装指令` sẽ dùng ngay, không cần restart.

## 5. Cập nhật VPS đang chạy

```bash
# Tải installer mới, chỉ thay binary + restart, giữ nguyên config
sudo bash install.sh update

# Hoặc cài lại cấu hình theo cú pháp mới (idempotent)
sudo bash youyi-install.sh install \
  --interface v2node \
  --api-host 'https://panel.example.com' \
  --node-id '12' \
  --api-key '<server_token>'
```

Kiểm tra:

```bash
youyi --version
youyi status
youyi log -n 50
```

## 6. Kiểm thử đã chạy

| Kiểm tra | Kết quả |
|---|---|
| `bash -n install.sh` / `scripts/install.sh` | PASS |
| Dry-run `--interface v2node --api-host 'https://panel.example.com/' --node-id 12 --api-key test_key` | `interface: v2node`, URL đã bỏ `/` |
| Dry-run `--interface v2board --node-type vless` | `interface: v2board` |
| Dry-run `--interface auto --node-type vless` | `interface: auto` |
| Legacy `--panel-type v2board` | `interface: auto` (tương thích) |
| `cargo test --workspace` | 28/28 PASS |
