# Phạm vi v0.1

| Loại | Nhận diện / liệt kê | Xem trước | Xuất |
|---|---|---|---|
| Tệp rời, thư mục | Chọn nhiều tệp, kéo thả, hủy/tạm dừng, lưu tác vụ | Theo định dạng | Nguyên bản hoặc chuyển định dạng ảnh |
| ZIP | Chữ ký, thư mục trung tâm, mục Stored/Deflate | Đọc trực tiếp một lớp ZIP | Từng mục, không ghi đè |
| PNG, JPEG, WebP, TGA, DDS, BMP, GIF | Chữ ký hoặc trường đầu tệp | RGBA, GIF khung đầu, tương thích tùy codec | PNG, WebP, JPEG nền trắng, TGA hoặc nguyên bản |
| Sprite lưới đều | Người dùng nhập số hàng/cột | Phát lặp, FPS, timeline, từng khung | PNG và JSON có pivot, alpha, khung bao, thời gian |
| GLTF và GLB | Header, sau đó xác thực glTF 2.0 khi đọc | Lưới tam giác tĩnh, kiểm tra metadata mesh, rig, clip và tệp phụ | Tệp gốc và danh sách phụ thuộc. GLB tự chứa giữ nguyên dữ liệu |
| JSON | Nhận diện đầu tài liệu | Dạng văn bản đã định dạng | Nguyên bản |
| WAV, OGG, FLAC, MP3 có ID3 | Chữ ký | Chưa có nghe thử | Nguyên bản |
| UnityFS, Godot PCK, Unreal UASSET và một số gói khác | Một số chữ ký, ghi rõ hạn chế | Chưa có bộ đọc | Gói nguyên bản |
| Nhân vật, quái, Boss, vũ khí, trang bị, hiệu ứng, bản đồ | Nhóm thủ công | Theo định dạng của tệp | Theo nhóm đã gán |

Giới hạn ảnh là 128 MiB đầu vào, 8.192 px mỗi chiều và 32 megapixel. ZIP bỏ qua liên kết tượng trưng, đường dẫn vượt gói, mục vượt 4 GiB hoặc tỷ lệ giải nén bất thường. Các gói lồng nhau được liệt kê như tệp. Phần xem 3D chỉ dựng tam giác tĩnh và tối đa 40.000 cạnh. Kết quả xuất mô hình có texture hoặc buffer ngoài cần mang các tệp phụ theo đường dẫn tham chiếu.

Các phần còn thiếu gồm adapter Unity/Unreal/Godot, chuyển động xương 3D, texture/material viewport, atlas có frame xoay, render 3D thành sprite đa hướng, nghe/chuyển âm thanh, phát hiện thư viện Steam/Epic, hàng đợi nhiều tác vụ, khôi phục bản sao thư viện ngay trong UI, updater tự cài và bộ cài Windows.
