# Phát hành youyi-backen lên GitHub

Tài liệu ngắn cho người duy trì repo. Sau khi làm xong, lệnh cài một dòng sẽ
hoạt động ngay:

```bash
curl -fsSL https://raw.githubusercontent.com/g9m2bf684v-ai/youyi-backen/main/install.sh | bash -s -- install \
  --panel-url=https://panel.example.com \
  --api-key=<server_token> \
  --node-id=266 \
  --node-type=vless \
  --panel-type=v2board-uniproxy \
  --cert-mode=none
```

## Cách 1: chỉ cần đẩy `main` (nhanh nhất)

Installer có sẵn hai nguồn tải binary:

1. GitHub Releases (`v1.0.0`, ...).
2. Thư mục `dist/` trên nhánh `main` (dùng khi chưa có release).

Nếu trong repo đã có:

```
dist/youyi-linux-amd64
dist/youyi-linux-arm64
dist/SHA256SUMS
```

thì chỉ cần push `main` là lệnh cài chạy được (installer tự chuyển sang `dist/`
khi chưa có release). Có thể ép dùng `dist/` bằng `--beta`.

Tạo `SHA256SUMS`:

```bash
(cd dist && sha256sum youyi-linux-* > SHA256SUMS)
```

## Cách 2: phát hành chính thức bằng GitHub Actions

1. Sửa version trong `Cargo.toml` nếu cần:

   ```toml
   [workspace.package]
   version = "1.1.0"
   ```

2. Push `main`, sau đó tạo tag trùng version:

   ```bash
   git tag v1.1.0
   git push origin v1.1.0
   ```

3. Workflow `.github/workflows/build.yml` sẽ:
   - build `youyi-linux-amd64` và `youyi-linux-arm64`;
   - chạy smoke test: `youyi check`, `install.sh --dry-run`, cài systemd thật,
     `add`, `update`;
   - tạo release `v1.1.0` kèm `SHA256SUMS`, `install.sh`, `LICENSE`.

4. Kiểm tra:

   ```bash
   curl -fsSL https://github.com/g9m2bf684v-ai/youyi-backen/releases/latest
   ```

## Nếu GitHub Actions bị tắt hoặc không có mạng tới GitHub

- Build trên máy có Rust 1.92+:

  ```bash
  cargo build --release -p oxrift
  cp target/release/youyi dist/youyi-linux-amd64   # đúng kiến trúc
  ```

- Hoặc build bằng Docker/Linux rồi upload `dist/`.
- VPS không vào được GitHub: dùng `--mirror=https://ghproxy.com` hoặc tải
  binary thủ công và `--local-binary=/path/to/youyi`.

## Kiểm tra trước khi giao cho khách

```bash
# 1. Cú pháp installer
bash -n install.sh

# 2. Cấu hình sinh ra hợp lệ
bash install.sh install --panel-url=https://panel.example.com --api-key=test \
  --node-id=266 --node-type=vless --panel-type=v2board-uniproxy --cert-mode=none --dry-run

# 3. Binary chạy được
./dist/youyi-linux-amd64 --version     # youyi 1.0.0
```
