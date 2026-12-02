# Game Asset Studio

- App Rust desktop cho Windows x64, offline và UI tiếng Việt.
- Bắt đầu mỗi phiên bằng git status, HANDOFF.md và PROGRESS.md. Chọn module qua REPO_MAP.md, rg và rust-analyzer. Chỉ đọc phần mã và log liên quan.
- src/studio.rs là UI. src/jobs.rs quản lý tác vụ và xuất. src/source.rs quản lý probe, quét và đọc chỉ đọc. src/media.rs xử lý ảnh/sprite. src/model.rs xử lý glTF. src/catalog.rs quản lý SQLite.
- Chỉ triển khai định dạng có fixture riêng hoặc được cấp phép. Tệp game thương mại, tệp trích xuất, khóa và bộ cài công cụ phụ ở ngoài Git. Backend phải báo riêng nhận diện, mở, xem trước và xuất.
- Chạy cargo fmt, cargo clippy --workspace --all-targets --locked -- -D warnings và cargo test --workspace --locked. Ghi kết quả thật vào TEST_REPORT.md và chỉ cập nhật tài liệu bị ảnh hưởng.
- Không đọc hoặc đóng gói target, .git, cache, log và tệp nhị phân vào ngữ cảnh. Chỉ sử dụng bản đồ repo, Serena hoặc Repomix chọn lọc khi có lợi cho tác vụ.
