# Bàn giao

- Mục tiêu hiện tại là công cụ nhập, kiểm tra và xuất tài nguyên với ưu tiên nhân vật và chuyển động.
- v0.3 mở rộng fixture GLB có hai xương và bốn clip với PNG nhúng. Lõi đọc vật liệu trong src/model/appearance.rs và tư thế trong src/model/motion.rs. Khung xem OpenGL nằm ở src/model_view.rs.
- Mốc tiếp theo khảo sát adapter engine cho gói được phép sử dụng. Đọc một fixture tự tạo qua metadata trước khi hỗ trợ xuất từng tài nguyên. Xem phạm vi UV, texture và PBR hiện tại trong FEATURES.md.
- Lõi không phụ thuộc vào UI. Giữ sự phân biệt giữa nhận diện định dạng và đọc được nội dung.
- Đọc REPO_MAP.md khi tìm nhánh xử lý, FEATURES.md khi thay đổi phạm vi, TEST_REPORT.md khi đánh giá kết quả và kiểm tra Git HEAD thực tế khi bắt đầu.
