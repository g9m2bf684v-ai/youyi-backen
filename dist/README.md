# dist

Binary Linux dự phòng mà `install.sh` tải từ `main/dist` khi chưa có release
hoặc release cũ hơn installer. Đây cũng là nguồn cập nhật cho các bản
`youyi update` cũ.

- `youyi-linux-amd64`, `youyi-linux-arm64`: build tĩnh musl từ đúng commit
  `chore: release 1.1.0`, `strip` + LTO.
- `SHA256SUMS`: dùng bởi `install.sh` để xác thực.

Khi phát hành phiên bản mới (1.1.0), cập nhật hai binary này cùng release để
`youyi update` luôn nhận bản mới nhất.
