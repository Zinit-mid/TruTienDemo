# Kiểm thử v0.1.0

Đã chạy cargo fmt, cargo clippy với toàn bộ cảnh báo là lỗi và cargo test --workspace --locked trên Linux x86_64, Rust stable 1.100.1. Tệp kiểm thử là fixture do test tự tạo.

| ID | Ưu tiên | Bài kiểm tra | Kết quả quan sát |
|---|---|---|---|
| T01–T04 | P0 | Quét đường dẫn tiếng Việt và gói ZIP | PASS. Nhận dạng PNG từ chữ ký. Bỏ mục ../ và gói hỏng, tiếp tục quét. Đối chiếu bytes nguồn. |
| T05 | P0 | Tách sprite PNG và chuyển WebP | PASS. Kiểm tra kích thước, màu RGBA, alpha, pivot, khung bao, thời điểm và từ chối lưới sai. |
| T06–T08 | P0 | Đọc GLB, metadata clip và xuất lại | PASS cho lưới tĩnh và giữ bytes/clip; chưa kiểm thử animation chạy trên skeleton hoặc nhập engine khác. |
| T12, T16 | P0 | Xuất tiếp khi mất nguồn và chống ghi đè | PASS. Manifest ghi lỗi từng tệp, SHA-256 và đường dẫn. Đích đã đổi được bảo toàn. |
| T13, T15 | P0/P1 | SQLite, khôi phục tác vụ quét và tệp trùng | PASS cho hủy hợp tác, nạp lại job sau mở DB, yêu thích, phân nhóm, hash và bản sao DB. |
| T09, T10, T11, T14, T17, T19 | P0/P1 | Render đa hướng, attachment, chuyển âm thanh, sự cố, benchmark và updater | Chưa nghiệm thu hoặc ngoài phạm vi v0.1.0. |
| T18, T20 | P0 | UI Windows và máy Windows sạch | Chưa kiểm thử tương tác trên Windows thật. Ghi kết quả Windows CI theo lượt chạy cụ thể. |

Mã kiểm thử nằm ở tests/pipeline.rs. Một dòng có nhiều ID chỉ xác minh phần mô tả tại chính dòng đó.
