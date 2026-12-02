# Bàn giao

- Mục tiêu hiện tại là công cụ nhập, kiểm tra và xuất tài nguyên với ưu tiên nhân vật và chuyển động.
- v0.2 có fixture GLB với hai xương, trọng số pha trộn và bốn clip. tests/pipeline.rs so sánh tư thế tại các thời điểm và kiểm tra xuất nguyên GLB rồi đọc lại. Xem src/model/motion.rs và examples/motion_sample.rs.
- Mốc tiếp theo ưu tiên texture/material trong khung xem và xác minh các tệp GLB có texture nhúng. Adapter engine cần fixture được phép sử dụng.
- Lõi không phụ thuộc vào UI. Giữ sự phân biệt giữa nhận diện định dạng và đọc được nội dung.
- Đọc REPO_MAP.md khi tìm nhánh xử lý, FEATURES.md khi thay đổi phạm vi, TEST_REPORT.md khi đánh giá kết quả và kiểm tra Git HEAD thực tế khi bắt đầu.
