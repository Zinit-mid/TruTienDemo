# Game Development Studio 0.19.0

Mở **Thư viện → Game Development Studio → Mở trình chỉnh sửa 3D**. Trình duyệt mặc định phải hỗ trợ WebGL 2. Có thể lưu HTML để dùng trên máy khác. Mọi thao tác diễn ra cục bộ. Lưu bản xuất trước khi đóng cửa sổ hoặc đổi tệp. Khi sửa GLB quan trọng, giữ bản gốc và kiểm tra lại trong game vì xuất lại GLB có thể thay đổi cấu trúc và loại bỏ phần mở rộng không hỗ trợ.

## Lượt thử với An

1. Mở GLB tự chứa. Kéo để xoay, cuộn để thu phóng, chuột phải để dịch. Nếu đang xem tài nguyên từ gói trong thư viện, xuất GLB ra đĩa trước.
2. Trong Nhân vật, bật bộ xương, chọn một xương và dừng clip để sửa tỷ lệ. Lưới có morph sẽ hiện thanh chỉnh. Không tạo mới tóc, khuôn mặt hay bộ xương.
3. Dùng Chuyển động để tua, đổi tốc độ và xem tư thế gốc. Chuyển xương nhận thêm một GLB có clip, ghép theo tên sau khi bỏ tiền tố mixamorig, bỏ qua tên trùng hoặc không khớp. Chuyển xoay theo tư thế gốc, không chuyển chuyển dịch gốc, scale hay IK. Với rig khác hệ trục, cần kiểm tra lại từng khớp.
4. Phối động tác lấy mẫu hai clip ở 30 Hz, đồng bộ theo phần trăm thời lượng. Clip mới có tên riêng và được đưa vào bản xuất. Không phối trọng số morph.
5. Tóc và vải mô phỏng lò xo theo độ cao cục bộ Y. Chọn đúng lưới riêng qua tên vật liệu, chỉnh lực gió và độ cứng rồi bật mô phỏng. Tạo clip gió ghi bốn giây vào một morph mới trên lưới chưa có morph. Không xử lý va chạm. Nếu chỉ bật xem thử, biến dạng dừng khi xuất. Game phải có mã phát clip mới để thấy chuyển động.
6. Gắn phụ kiện GLB tĩnh vào xương trong Trang bị. Trong Bản đồ, đặt thêm công trình GLB tĩnh bằng XYZ, góc xoay radian và tỷ lệ. Đây là bố trí cảnh, chưa tạo địa hình, va chạm hay nhiệm vụ. Tránh gắn trùng kiếm và đèn mà Game-Demo đã tạo bằng mã.
7. Vật liệu chỉnh màu nhân với ảnh gốc, độ nhám và ánh kim. Tối ưu giới hạn độ phân giải đầu ra và gộp đỉnh trùng thuộc tính. Tối ưu không bảo đảm giảm dung lượng vì tệp được mã hóa lại.
8. Xuất GLB hoặc Gói Game-Demo. ZIP có manifest.json, README.txt và hero.glb nếu khớp tên kiểm tra cơ bản, hoặc scene.glb nếu thêm công trình hay thiếu tên. Chỉ thay hero.glb trong bản sao dự án sau khi sao lưu. Chạy npm run build trong Game-Demo, kiểm tra Idle, Walk, xương tay và đèn. Không tự đẩy lên GitHub.

Mỗi tệp tối đa 128 MiB. Ưu tiên GLB 2.0 tự chứa, ảnh PNG/JPEG, không cần giải nén Draco hoặc KTX2 bên ngoài. Không nạp URL ngoài. Kiểm tra lại model xuất vì màu, vật liệu, node và kênh tùy biến có thể thay đổi. Gói xuất không chứa engine, mã nguồn trò chơi hoặc các giấy phép của tệp đầu vào.

## Phát triển

Trong development chạy npm ci, npm test, npm run build. Đưa studio.html đã dựng vào cùng commit với mã nguồn. Rust nhúng tệp này bằng include_bytes!, người dùng cuối không cài Node.js. Không lưu mô hình thử vào Git. Sau khi dựng lại chạy kiểm thử Rust theo AGENTS.md.
