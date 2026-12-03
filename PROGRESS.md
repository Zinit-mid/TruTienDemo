# Tiến độ

- Repo bắt đầu từ nhánh main đã dọn bản demo Python, dùng cùng địa chỉ GitHub cho Game Asset Studio.
- Giai đoạn 0 hoàn tất cho phạm vi ZIP, ảnh và glTF. Dùng SQLite nhúng, eframe desktop, bộ kiểm thử tạo fixture trong thư mục tạm và Cargo.lock.
- Giai đoạn 1 triển khai giao diện, quét / xem / xuất thực tế, sprites, tác vụ nền, nhật ký, SHA-256, phân loại và sao lưu.
- Giai đoạn 2 đã phát clip xương glTF/GLB trên khung lưới và bề mặt có texture màu gốc. GLB gốc giữ đầy đủ dữ liệu khi xuất. Adapter engine đầu tiên đọc Godot PCK. Đã xem và xuất ảnh từ CTEX với các kiểu phổ biến. Đã đọc danh mục và xuất tệp bên trong UnityFS không nén hoặc nén LZ4. Đã lập chỉ mục và xuất byte từng đối tượng Unity SerializedFile. Đã xem trước và xuất ảnh từ Texture2D Unity với các kiểu phổ biến. Đã xem và xuất GLB từ Mesh Unity tĩnh có đỉnh nhúng. Đã đọc đỉnh Mesh lưu ngoài trong .resS/.resource. Đã xuất GLB giữ trọng số và bind pose từ Unity Mesh. Đã giữ tên và quan hệ xương khi có đủ dữ liệu cảnh cùng SerializedFile. Đã phát và xuất clip Legacy không nén trên Unity Mesh. Đã phát và xuất clip Generic dùng DenseClip/ConstantClip. Đã phát và xuất StreamedClip với khóa thưa và kênh trộn cùng DenseClip/ConstantClip.
- Giai đoạn 3–5 còn nằm trong [phạm vi tiếp theo](FEATURES.md). Trạng thái nghiệm thu nằm ở [TEST_REPORT.md](TEST_REPORT.md).
