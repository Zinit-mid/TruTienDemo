# Tiến độ

0.19.0 · Thêm studio 3D ngoại tuyến. Xem development/README.md. Còn kiểm tra thực tế trên Windows, rig khác hệ trục, va chạm tóc/vải và mã nạp bản đồ trong Game-Demo.


- KTX2 hỗ trợ hướng ảnh và kênh R8/RG8.

- Bổ sung KTX2 Zstandard; Basis, ETC và ASTC vẫn chưa hỗ trợ.

- Thêm KTX2 2D không supercompression; chưa hỗ trợ Basis, ETC, ASTC, texture array hay cubemap.

- Bổ sung KTX 1 cho texture 2D, chưa hỗ trợ KTX2 supercompression, ETC, ASTC hoặc Basis Universal.

- Thêm bộ đọc ảnh QOI với giới hạn kích thước và bảo toàn alpha, chờ CI Windows.

- Quét và xuất từng mục của Quake PAK và Valve VPK v1/v2. Khung xem và xuất PNG đọc texture VTF 2D tương thích.

- Bộ chuyển động 2D dùng chung thiết lập để xuất cảnh Godot hoặc ảnh và module Rust Bevy 0.19.1.

- Luồng cập nhật tự tạo bản sao SQLite trong thư mục `sao-luu-cap-nhat` trước khi mở Windows Installer.
- Luồng 2D có chỉnh ảnh thành bản PNG riêng với vùng cắt, màu nền nối mép và đổi kích thước. Kiểm thử bộ cài mở rộng sang tình huống nâng cấp gặp lỗi giữa chừng.
- Luồng 2D có trích xuất RAR4/RAR5, tự nạp kết quả và mở ảnh, ảnh thu nhỏ nạp theo vùng nhìn và PCX. Bộ dựng sprite GLB/glTF hỗ trợ 4/8/16/32 hướng và giữ góc chính xác trong manifest.
- Repo bắt đầu từ nhánh main đã dọn bản demo Python, dùng cùng địa chỉ GitHub cho Game Asset Studio.
- Giai đoạn 0 hoàn tất cho phạm vi ZIP, ảnh và glTF. Dùng SQLite nhúng, eframe desktop, bộ kiểm thử tạo fixture trong thư mục tạm và Cargo.lock.
- Giai đoạn 1 triển khai giao diện, quét / xem / xuất thực tế, sprites, tác vụ nền, nhật ký, SHA-256, phân loại và sao lưu.
- Giai đoạn 2 đã phát clip xương glTF/GLB trên khung lưới và bề mặt có texture màu gốc. GLB gốc giữ đầy đủ dữ liệu khi xuất. Adapter engine đầu tiên đọc Godot PCK. Đã xem và xuất ảnh từ CTEX với các kiểu phổ biến. Đã đọc danh mục và xuất tệp bên trong UnityFS không nén hoặc nén LZ4. Đã lập chỉ mục và xuất byte từng đối tượng Unity SerializedFile. Đã xem trước và xuất ảnh từ Texture2D Unity với các kiểu phổ biến. Đã xem và xuất GLB từ Mesh Unity tĩnh có đỉnh nhúng. Đã đọc đỉnh Mesh lưu ngoài trong .resS/.resource. Đã xuất GLB giữ trọng số và bind pose từ Unity Mesh. Đã giữ tên và quan hệ xương khi có đủ dữ liệu cảnh cùng SerializedFile. Đã phát và xuất clip Legacy không nén trên Unity Mesh. Đã phát và xuất clip Generic dùng DenseClip/ConstantClip. Đã phát và xuất StreamedClip với khóa thưa và kênh trộn cùng DenseClip/ConstantClip. Đã phát và xuất xoay Euler trong clip Legacy, giữ thứ tự trục và số vòng xoay. Đã mở rộng Euler sang clip Generic có khóa thưa, lấy mẫu đều hoặc kênh cố định. Đã phát và xuất khóa quaternion nén Legacy. Nút + Thư mục tự tìm dữ liệu khi chọn thư mục cài game hoặc thư mục cha chứa nhiều game. Thư viện lưu thư mục nguồn để lọc khi xem và xuất. Chế độ xuất tự động chọn định dạng theo từng mục trong danh sách. Đã nối vật liệu màu cơ bản và Texture2D nội bộ của SkinnedMeshRenderer Unity 2022.3 vào GLB, gồm tỷ lệ và độ lệch UV riêng theo submesh cùng chế độ lấy mẫu Repeat, Clamp và Mirror theo trục.
- Đã đọc chỉ mục Messiah MPKINFO v3 và xuất các mục có vị trí vật lý trong MPK. Đã giải nén mục ZZZ4 có một khối LZ4 hoặc mục ZSTD không mã hóa và xuất texture 2D Messiah từ mipmap ZSTD không mã hóa. Đã xem và xuất GLB cho mesh tĩnh Messiah subtype 8 với bản ghi subgrid có độ dài biến thiên.
- Giai đoạn 3–5 còn nằm trong [phạm vi tiếp theo](FEATURES.md). Trạng thái nghiệm thu nằm ở [TEST_REPORT.md](TEST_REPORT.md).
