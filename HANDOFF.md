# Bàn giao

- Mục tiêu hiện tại là công cụ nhập, kiểm tra và xuất tài nguyên với ưu tiên nhân vật và chuyển động.
- v0.3 mở rộng fixture GLB có hai xương và bốn clip với PNG nhúng. Lõi đọc vật liệu trong src/model/appearance.rs và tư thế trong src/model/motion.rs. Khung xem OpenGL nằm ở src/model_view.rs.
- v0.4 đọc Godot PCK độc lập format 2–4. Parser danh mục nằm trong src/source/pck.rs. src/source.rs lập chỉ mục và kiểm tra MD5 khi đọc. v0.5 giải mã texture CTEX phổ biến trong src/media/ctex.rs. v0.6 mở danh mục UnityFS và xuất tệp bên trong bằng src/source/unity.rs. v0.7 đọc danh mục và xuất byte từng đối tượng SerializedFile trong src/source/serialized.rs. v0.8 giải mã Texture2D trên bản build Windows Unity 2020.3–2022.3 trong src/media/unity_texture.rs. v0.9 xem trước và xuất GLB cho Mesh Unity tĩnh có đỉnh nhúng trong src/model/unity_mesh.rs. v0.10 đọc đỉnh Mesh trong .resS/.resource qua m_StreamData. v0.11 giữ bind pose và trọng số khi xuất Unity Mesh với bốn ảnh hưởng mỗi đỉnh. Tiếp theo khảo sát dữ liệu Transform và SkinnedMeshRenderer để khôi phục tên và cây xương gốc trên mẫu tự tạo hoặc được cấp phép.
- Lõi không phụ thuộc vào UI. Giữ sự phân biệt giữa nhận diện định dạng và đọc được nội dung.
- Đọc REPO_MAP.md khi tìm nhánh xử lý, FEATURES.md khi thay đổi phạm vi, TEST_REPORT.md khi đánh giá kết quả và kiểm tra Git HEAD thực tế khi bắt đầu.
