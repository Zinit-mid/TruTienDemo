# Thay đổi

## 0.5.1

- Quét lại sẽ xóa khỏi thư viện các mục không còn trong nguồn. Mục trong tệp hoặc thư mục không đọc được ở lượt đó được giữ lại. Thêm nút **Dọn mục mất nguồn** trong Cài đặt.
- ID mục ZIP theo tên mục, không theo thứ tự trong gói, nên sửa gói không làm nhân đôi thư viện. Đường dẫn Windows không còn tiền tố `\\?\`.
- Thư viện lên schema 2, tự nâng cấp và lưu bản sao `thu-vien.sqlite3.v1.bak` trước khi chuyển.
- Xuất glTF có tệp phụ vào thư mục riêng, mang theo `.bin` và texture theo đúng đường dẫn tương đối. Manifest ghi SHA-256 của từng tệp phụ.
- Giao diện không còn kiểm tra đĩa mỗi khung hình, không chờ tới 6 giây khi thư viện bận. Sao lưu chạy nền. Thanh tỷ lệ giao diện chỉ áp dụng khi thả chuột.
- Khung xem 3D dùng lại dữ liệu đã dựng khi tư thế và góc nhìn không đổi. Khung lưới vẽ bằng OpenGL và bỏ cạnh trùng.
- Xuất tính SHA-256 trong lúc ghi, đọc metadata GLB chỉ từ chunk JSON, mở mỗi gói ZIP một lần cho cả tác vụ.
- Sửa thông báo "0 MiB" khi xem trước JSON lớn. Dòng hỏng trong thư viện được bỏ qua thay vì làm hỏng cả thư viện. Ảnh lớn xem trước mịn hơn.
- CI dùng Rust cố định trong rust-toolchain.toml, có cache, ghim action theo SHA và kiểm tra MSRV 1.89.
- Mục trong Godot PCK cũng được dọn khi quét lại; gói không đọc được danh mục thì giữ nguyên các mục cũ.

## 0.5.0

- Xem và chuyển đổi texture CTEX rời hoặc trong PCK/ZIP.
- Đọc PNG/WebP nhúng, pixel 8-bit và BC1–BC5/BC7. Ảnh đầu ra dùng mipmap lớn nhất.
- Bổ sung CTEX có PNG nhúng vào gói PCK mẫu.

## 0.4.0

- Đọc danh mục PCK độc lập format 2–4, hiển thị phiên bản Godot và nguồn res://.
- Xem ảnh, GLB/glTF và xuất tệp nguyên bản trực tiếp từ PCK.
- Kiểm tra độ dài, đường dẫn và MD5 khi đọc mục. Có PCK mẫu để thử.

## 0.3.0

- Xem bề mặt GLB/glTF có màu vật liệu, texture màu gốc PNG/JPEG và màu đỉnh khi phát chuyển động.
- Hiển thị bằng OpenGL với kiểm tra độ sâu, alpha mask, alpha blend và chế độ khung lưới.
- GLB mẫu có texture PNG nhúng, hai xương và bốn clip.

## 0.2.0

- Chọn clip, phát, tạm dừng, tua, lặp và đổi tốc độ GLB/glTF.
- Xem lưới biến dạng theo xương và bật lớp hiển thị bộ xương.
- Kèm GLB mẫu có hai xương và bốn clip.

## 0.1.0

- Thư viện tài nguyên cục bộ với SQLite, bộ lọc, yêu thích, nhóm thủ công và SHA-256.
- Quét tệp lẻ, thư mục, mục ZIP và nhận diện định dạng từ nội dung.
- Xem ảnh, chuyển định dạng, tách lưới sprite và xem lưới glTF/GLB tĩnh.
- Tác vụ nền có tạm dừng/hủy, nhật ký, manifest JSON và build Windows.
