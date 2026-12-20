# Game Asset Studio

**Mới ở 0.19.0** · Chọn Game Development Studio bên trái để mở trình sửa GLB ngoại tuyến trong trình duyệt. Xem [hướng dẫn và giới hạn](development/README.md).


Ứng dụng desktop Rust tiếng Việt để quét, xem trước và xuất tài nguyên game mà bạn có quyền sử dụng. Xử lý tài nguyên offline trên Windows 10/11 x64. Ứng dụng hỗ trợ tệp rời, ZIP, Godot PCK, UnityFS, ảnh 2D, lưới sprite và xem chuyển động glTF/GLB có texture. Xem [phạm vi hỗ trợ](FEATURES.md) trước khi nhập định dạng riêng của engine.

## Cài trên Windows

Tải bộ cài MSI Windows x64 tại [Releases](https://github.com/Zinit-mid/TruTienDemo/releases). Mở tệp, bấm **Browse…** để chọn thư mục tài khoản Windows của bạn có quyền ghi, rồi bấm **Install**. Khi hiện **Finish**, mở **Game Asset Studio** trong Start Menu. Bộ cài từ 0.18.45 tích hợp C runtime. Có thể gỡ app từ danh sách ứng dụng đã cài của Windows. Dữ liệu thư viện nằm trong `%LOCALAPPDATA%\GameAssetStudio` và được giữ khi nâng cấp hoặc gỡ app.

Trong **Cài đặt → Kiểm tra cập nhật**, chọn **Tải bộ cài Windows…** khi có bản mới. Sau khi app kiểm tra dung lượng và SHA-256, chọn **Cài cập nhật**. App lưu bản dự phòng SQLite vào `sao-luu-cap-nhat` cạnh thư viện, sau đó đóng cửa sổ để Windows Installer nâng cấp tại thư mục đã chọn. Mở lại app từ Start Menu sau khi cài xong. Khi cần dùng bản dự phòng, chọn **Cài đặt → Khôi phục thư viện…**. Nếu Windows Installer báo lỗi, nhật ký cài đặt có tên `MSI*.log` trong `%TEMP%`.

ZIP portable có sẵn trong cùng trang phát hành. Giải nén rồi mở **Game-Asset-Studio.exe** để chạy bản portable.

## Dùng ứng dụng

1. Bấm **+ Thư mục** rồi chọn thư mục cài game. Bấm **+ Tệp / Gói** để chọn trực tiếp tài nguyên. Bạn cũng có thể kéo tệp và thư mục vào cửa sổ.
2. Tìm theo tên, định dạng hoặc nguồn. Mục **Ảnh thu nhỏ** tải ảnh theo các dòng đang hiện. Bấm ảnh hoặc tên để mở khung xem trước. Dùng ô chọn bên trái để xuất nhiều tệp. App xem được PCX dùng bảng màu hoặc RGB và có thể chuyển sang PNG.
3. Với ảnh lưới sprite, bật **Xem chuyển động theo lưới sprite**. Nhập hàng, cột và FPS, rồi xem trước hoặc xuất từng đoạn chuyển động theo hướng dẫn bên dưới.
4. Chọn định dạng đầu ra và bấm **Xuất tài nguyên**. Ứng dụng tạo thư mục GameAssets-… với thư mục theo nhóm và manifest.json.
   Với danh sách gồm nhiều loại tài nguyên, chọn **Tự động** để xuất ảnh sang PNG, Mesh Unity hoặc mesh tĩnh Messiah tương thích sang GLB và sao chép nguyên bản các tệp khác. Ảnh PNG có sẵn được giữ nguyên byte. Khi không chuyển đổi được ảnh hoặc mesh, app thử xuất nguyên bản và ghi lý do vào nhật ký cùng trường `fallback` trong manifest.
5. Xem **Nhật ký** để kiểm tra tệp có lỗi. Tính **SHA-256** để phát hiện tệp trùng nội dung. Mục **Cài đặt** cho phép sao lưu thư viện.

### Hàng đợi tác vụ

Bạn có thể thêm lượt quét, nhập atlas, tính SHA-256, xuất tài nguyên hoặc dựng sprite trong khi app đang xử lý. App lưu cấu hình và thư mục đích của từng lượt rồi chạy theo thứ tự đã thêm. Mở **Hàng đợi tác vụ** để bỏ một lượt đang chờ, tạm dừng sau lượt hiện tại hoặc mở thư mục xuất từ kết quả gần đây.

Khi mở lại app, chọn **Chạy tiếp** hoặc **Bỏ tác vụ** nếu có lượt dang dở. Nếu chỉ còn các lượt đang chờ, bấm **Chạy hàng đợi**. Một lượt lỗi cần được chạy lại hoặc bỏ qua trước khi app chuyển sang lượt kế tiếp.

### Chỉnh ảnh 2D

Chọn ảnh và mở **Chỉnh ảnh 2D** trong khung xem trước. Bật **Bỏ nền màu nối với mép** để chọn màu và dung sai trên mỗi kênh RGB. App xóa phần cùng màu liên thông từ mép, rồi **Cắt viền trong suốt** nếu được chọn. **Đổi kích thước** dùng điểm ảnh gần nhất để giữ cạnh nét của sprite. Bấm **Lưu ảnh đã chỉnh…**. App tạo `Anh-da-chinh.png`, mở ảnh mới trong thư viện và ghi kích thước, vùng cắt trên ảnh gốc cùng SHA-256 vào `image-edit.json`.

### Trích xuất gói RAR

Chọn tệp `.rar` trong thư viện hoặc mở bằng **+ Tệp / Gói**. Bấm **Trích xuất** ở khung **Xem trước**, rồi chọn nơi lưu. App tạo thư mục `GameAssets-…`, giữ cấu trúc tệp bên trong, nạp kết quả vào thư viện và mở ảnh đầu tiên. Bấm từng ảnh trong danh sách để xem trước. Nếu kết quả chỉ có tệp gói như `.pak`, khả năng xem ảnh phụ thuộc vào định dạng của gói đó.

Mở **Nhật ký tác vụ** để xem mục bị lỗi, đường dẫn không hợp lệ hoặc mục cần mật khẩu. Giới hạn là 100.000 tệp, 4 GiB mỗi tệp, 16 GiB tổng đầu ra và từ điển giải nén 256 MiB. App giữ tệp đã có nếu không thể xác nhận nội dung trùng với mục đang trích xuất.

### Nghe thử và xuất âm thanh

Mở WAV, MP3, FLAC, OGG Vorbis hoặc OGG Opus bằng **+ Tệp / Gói**, rồi chọn tệp trong **Âm thanh**. Trên Windows, bấm **Nghe thử** để phát tối đa 20 giây đầu. Khi đổi tài nguyên, app dừng đoạn đang phát.

Bấm **Xuất WAV…** ở khung xem, hoặc chọn **WAV** trên thanh công cụ để xuất hàng loạt. Đầu ra là WAV PCM 16-bit, giữ số kênh mono hoặc stereo và dùng 48 kHz cho Opus. App xuất cả đoạn và hỗ trợ các tệp âm thanh đọc được từ gói.

Với Godot 4, app đọc tài nguyên nhị phân của lớp `AudioStreamWAV` dùng PCM 8/16-bit và `AudioStreamMP3`, gồm tệp RSRC và RSCC nén Zstandard. App đọc được các tệp `.sample` và `.mp3str` nằm trong PCK. Với Unity Windows 2020.3–2022.3, app đọc `AudioClip` có tệp dữ liệu đi kèm chứa WAV, MP3, FLAC, OGG hoặc FSB5 PCM 16-bit một luồng. Chọn **Nguyên bản** để lưu byte nguồn của đối tượng có codec khác.

### Xuất chuyển động 2D từ sprite sheet

Gói Windows có sẵn **Mau-Sprite.png**, một sprite sheet robot nền trong suốt. Chọn lưới **4 cột × 2 hàng**, dùng khung **1–4** cho `idle` và **5–8** cho `run`. Sau khi xuất, bấm **Mở thư mục xuất** ở thanh trạng thái để lấy cả thư mục đưa vào Godot.

1. Mở ảnh lưới đều và bật **Xem chuyển động theo lưới sprite**. Nhập số hàng, số cột và FPS. Nếu sheet có chừa viền hoặc khoảng đệm giữa các khung, mở **Viền và khoảng cách (px)** và nhập số pixel cho từng mép, khoảng cách cột và hàng. App cắt theo kích thước ảnh nguồn. Khi đã thêm chuyển động vào bộ, bỏ các động tác đó trước khi đổi lưới hoặc viền.
2. Bật **Chọn đoạn khung** và nhập khoảng khung cần dùng. App đếm từ 1, từ trái sang phải rồi xuống hàng. Ví dụ, sheet 2 hàng × 4 cột có thể xuất khung 1–4 thành `idle` và khung 5–8 thành `run` trong hai lượt. Nhập **Tên chuyển động** và bật **Phát một lần** cho đòn đánh hoặc hiệu ứng nếu cần.
3. Bấm **Tách khung PNG + JSON**. PNG giữ alpha. `manifest.json` lưu tên, FPS, thời gian, pivot ở giữa mép dưới và vùng pixel có nội dung. Khi chọn đoạn khung, trường `source_index` là chỉ số khung gốc bắt đầu từ 0.
4. Với Godot 4, bật **Tạo cảnh cho Godot 4** trước khi xuất. Chép cả thư mục đầu ra vào dự án rồi kéo `AnimatedSprite2D.tscn` vào cảnh 2D. `SpriteFrames.tres` giữ tham chiếu tương đối đến thư mục `Animations`, tên clip, FPS và chế độ lặp. Node đã đặt gốc ở giữa mép dưới. Có thể gọi `play()` trong game để chạy clip.

Để gom nhiều động tác, đặt tên và chọn đoạn khung cho từng động tác, rồi bấm **Thêm vào bộ chuyển động**. Có thể đặt FPS và bật **Phát một lần** riêng cho mỗi động tác. Để sửa một động tác trong bộ, bấm **Xem / Sửa** ở dòng tương ứng. Chỉnh tên, đoạn khung, FPS hoặc chế độ lặp rồi bấm **Cập nhật động tác** để giữ nguyên vị trí trong danh sách. **Hủy sửa** khôi phục phần xem trước trước khi sửa. Bấm **Xuất bộ chuyển động Godot** để tạo một `AnimatedSprite2D.tscn` chứa cả bộ. Trong game, gọi `play("run")` hoặc tên động tác bạn đã đặt. Nếu các động tác dùng chung khung, app chỉ xuất PNG của khung đó một lần. File JSON dùng schema 2 và tham chiếu các khung bằng chỉ số nguồn bắt đầu từ 0.

Với Bevy 0.19.1, bấm **Xuất bộ chuyển động Bevy** để lưu ảnh `sheet.png`, manifest `bevy-sprites.json` và module Rust `sprite_pack.rs`. Làm theo ví dụ trong `README.md` của thư mục xuất để nạp PNG và chọn động tác theo tên. Module giữ điểm gốc ở giữa cạnh dưới và dừng ở khung cuối đối với động tác phát một lần.

Bật **Xuất Godot dạng atlas** trước khi xuất cả bộ. **Cạnh tối đa của trang** mặc định là **Tự động**. Chọn từ **512** đến **8.192 px** để giới hạn kích thước mỗi PNG. App gọi trang duy nhất là `SpriteAtlas.png` và đánh số `SpriteAtlas-001.png`, `SpriteAtlas-002.png` khi cần nhiều trang. Với khung lớn hơn giới hạn đã chọn, hãy chọn trang lớn hơn để giữ nguyên kích thước khung.

Chép cả thư mục đầu ra vào dự án Godot rồi mở `AnimatedSprite2D.tscn`. Các clip giữ thứ tự khung, FPS và chế độ lặp, kể cả khi một clip dùng nhiều trang. Manifest ghi `atlas_rect`, `source_rect` và đường dẫn PNG của từng khung. Một trang dùng schema 3 với mục `atlas`. Nhiều trang dùng schema 4 với danh sách `atlases`. Khi bỏ chọn atlas, bộ xuất dùng các PNG riêng và manifest schema 2.

Bấm **Lưu cấu hình sprite** để giữ lưới, viền, đoạn khung hiện tại và các chuyển động đã thêm cho ảnh đang mở. App nạp lại cấu hình khi bạn chọn ảnh đó lần sau, kể cả sau khi khởi động lại. Bấm **Nạp cấu hình đã lưu** nếu muốn bỏ các thay đổi vừa chỉnh. Nếu kích thước ảnh nguồn thay đổi, hãy thiết lập lại lưới rồi lưu cấu hình mới.

Bật **Hiện lưới và chọn khung** để bấm trực tiếp trên sprite sheet. Bấm ô đầu rồi ô cuối của động tác. Vùng được tô là đoạn sẽ dùng khi phát thử, xuất PNG hoặc thêm vào bộ chuyển động. Viền và khoảng đệm nằm ngoài các ô chọn. Ô **Từ khung** và **Đến khung** vẫn có thể chỉnh bằng số.

Chọn **Phát xuôi**, **Phát ngược** hoặc **Phát qua lại** cho từng động tác. Ví dụ, ba khung 1–3 khi phát qua lại sẽ lặp theo thứ tự **1, 2, 3, 2**. Nếu bật **Phát một lần**, app phát **1, 2, 3, 2, 1** rồi dừng. PNG xuất lẻ được đánh số theo thứ tự phát. Bộ Godot dùng lại PNG của cùng một khung, kể cả khi động tác đi qua khung đó hai lần.

### Nhập atlas

Bấm **+ Atlas**, chọn `Mau-Atlas.json` trong gói Windows và chọn thư mục đầu ra. Để thử atlas riêng, đặt JSON TexturePacker dạng **Hash** hoặc **Array** cạnh PNG có tên trong `meta.image`. App phục hồi viền trong suốt đã cắt và dựng thẳng các khung đã xoay 90° theo chiều kim đồng hồ.

Với atlas TexturePacker nhiều trang, giữ các JSON liên kết qua `meta.related_multi_packs` và các PNG trong cùng thư mục, rồi chọn JSON của trang muốn đọc đầu tiên. JSON dạng Array giữ thứ tự trong tệp và JSON dạng Hash xếp theo tên khung.

Khung đa giác dùng `vertices`, `verticesUV` và `triangles` để phục hồi sprite theo đường viền. Phần bên ngoài đa giác được giữ trong suốt. `Mau-Atlas.json` có một khung chữ nhật và một khung đa giác đã xoay để thử.

Để nhập lại bộ atlas Godot đã xuất từ Game Asset Studio, chọn `manifest.json` của bộ một hoặc nhiều trang. Giữ các PNG cùng thư mục với manifest. App khôi phục tên clip, thứ tự phát, FPS và chế độ lặp.

Sau khi nhập, app tự mở `Sprite-Atlas.png` với lưới và vùng khung đã chọn. Các khung có kích thước gốc khác nhau được căn giữa ngang và sát đáy trong ô. Tệp `atlas-frames.json` ghi tên, thứ tự và vị trí từng khung. Có thể phát thử, tách PNG hoặc xuất sang Godot.

### Tạo sprite nhiều hướng từ mô hình 3D

Mở `Mau-Chuyen-Dong.glb` từ gói mẫu hoặc một GLB/glTF tương thích. Chọn **Tư thế gốc** hoặc một clip, rồi mở **Sprite 2D nhiều hướng**. Chọn **4, 8, 16 hoặc 32 hướng**, kích thước ô **64**, **128** hoặc **256 px**, FPS và góc nhìn từ trên. Bấm **Dựng sprite từ mô hình** và chọn thư mục lưu. Manifest `sprite-3d.json` ghi góc của từng hướng theo độ, ví dụ `11.25` cho bước quay của bộ 32 hướng.

App dựng `Sprite-3D.png` nền trong suốt với cùng kích thước và vị trí camera trong cả lượt. `sprite-3d.json` ghi góc xoay và các mốc thời gian. Chế độ lặp lấy mẫu từ đầu đến trước mốc kết thúc. Khi bỏ chọn **Lặp**, app lấy thêm tư thế cuối. Sau khi dựng, sheet tự mở với các động tác `huong_000`, `huong_090` hoặc những góc tương ứng. Bấm **Xuất bộ chuyển động Godot** để xuất tất cả thành một `AnimatedSprite2D.tscn`.

Bộ dựng dùng phép chiếu trực giao, ánh sáng đơn giản, màu và texture màu cơ bản với bộ lọc gần nhất. Giới hạn 512 khung, 32 megapixel mỗi sheet và cùng giới hạn hình học của phần xem trước. Với mô hình hoặc động tác lớn, giảm FPS, kích thước ô hoặc số hướng.

Mở **Chọn nhiều clip** để đánh dấu các động tác cần dựng. Bật hoặc tắt **Lặp clip** riêng cho từng động tác. Các clip đã chọn dùng cùng camera, tỷ lệ, góc nhìn và FPS. Khi xuất Godot, tên sẽ có dạng `Lift_huong_000`, còn JSON lưu mốc thời gian và đoạn khung riêng cho mỗi clip. Giới hạn 512 khung tính chung cho cả bộ và mọi hướng. Khi danh sách chọn trống, app dùng clip đang xem hoặc tư thế gốc.

Dùng **Giữ nhân vật tại chỗ** và chọn node gốc nếu game sẽ điều khiển vị trí nhân vật. App bù phần dịch chuyển X/Z của node so với tư thế gốc trong toàn bộ sheet. Chiều cao Y và chuyển động xoay vẫn được giữ. JSON ghi từng cặp `[X, Z]` trong `root_motion_xz`, dùng đơn vị của mô hình và cùng thứ tự với `sample_seconds`. Các cặp này thể hiện độ dời tích lũy so với tư thế gốc, trước khi app đổi sang tọa độ pixel. Để thử, mở `Mau-Root-Motion.glb`, chọn clip **RunRoot** và node **RigRoot (#1)**.

### Tự tìm dữ liệu từ thư mục cài game

Trên Windows, mở **Game đã cài** ở thanh bên để tìm game Steam hoặc Epic Games. Danh sách đọc từ dữ liệu cài đặt trên máy, kể cả thư viện Steam ở ổ khác. Tìm theo tên hoặc launcher rồi bấm **Quét game**. App quét thư mục đã chọn theo cài đặt hiện tại và lọc danh mục theo game đó. Bấm **Tìm lại** sau khi cài hoặc chuyển game sang ổ khác.

**+ Thư mục** chấp nhận thư mục cài game hoặc thư mục cha chứa nhiều game. Kéo thư mục vào app cũng dùng chế độ tự tìm dữ liệu game khi chế độ này đang bật. App tự nhận diện thư mục Unity `*_Data` ở các cấp bên dưới thư mục đã chọn, kể cả `StreamingAssets`. Bên ngoài `*_Data` của một bản cài Unity, app tiếp tục tìm UnityFS, SerializedFile, Godot PCK độc lập và ZIP, kể cả gói UnityFS đổi đuôi. Ở các nhánh khác, app quét các định dạng nhận diện được như ảnh và GLB. Nhật ký ghi thư mục đã quét, các thư mục Unity tìm được và cảnh báo khi không tìm thấy mục nào.

Sau khi quét, mở **Thư mục nguồn** phía trên ô tìm kiếm và chọn thư mục game để xem các tài nguyên thuộc đường dẫn đó. Có thể chọn thư mục thủ công cho dữ liệu đã quét ở bản trước. **Chọn mục đang hiện** chọn các mục khớp cả thư mục, nhóm và từ khóa. Khi đổi thư mục, app bỏ chọn các mục cũ. Chọn **Tất cả thư mục** để xem lại cả thư viện. Tắt **Tự tìm dữ liệu game** trong **Cài đặt** để dùng **+ Thư mục** quét toàn bộ tệp.

### Đọc gói MPK của Messiah

Chọn **+ Thư mục** để quét thư mục cài game, hoặc **+ Tệp / Gói** để mở `Resources.mpkinfo` hay một phần như `Resources1.mpk`. Giữ chỉ mục MPKINFO v3 và các phần mang cùng tên gốc trong cùng thư mục. Khi có nhiều bộ trùng tiền tố, app ưu tiên tên khớp hoàn toàn rồi đến tiền tố hợp lệ dài nhất. Trong **Nhật ký**, app báo tên gói thiếu chỉ mục và số phần còn thiếu của mỗi chỉ mục. Khi đọc được chỉ mục, app ghi đường dẫn bộ MPK, số mục đã lập chỉ mục, số mô hình 3D và ảnh hoặc texture nhận diện qua chữ ký, cùng số mục chưa nhận diện được nội dung. Bấm **Mở mô hình 3D** hoặc **Mở ảnh và texture** ngay dưới dòng kết quả của bộ MPK để lọc đúng các phần thuộc bộ đó. Bấm **Bỏ lọc gói** để quay lại kết quả theo thư mục. Bấm **Xuất 3D và ảnh** ngay trong Nhật ký để xuất chung mô hình, ảnh và texture đã nhận diện của bộ đó. Sau khi xuất xong, bấm **Lần quét MPK gần nhất** trong Nhật ký để chọn bộ khác. Lượt quét này vẫn còn khi mở lại app. Chọn thư mục lưu một lần. Mesh và texture tương thích được chuyển sang GLB và PNG. App giữ tệp ở định dạng gốc nếu không chuyển được và ghi lý do vào Nhật ký cùng manifest. Xem hoặc xuất từng tài nguyên để xác nhận app đọc được. App dùng mã tệp làm tên và nhận diện ảnh, GLB hoặc âm thanh tương thích từ đầu dữ liệu. **Nguyên bản** lưu nội dung của mục, sau khi giải nén nếu mục dùng ZZZ4 hoặc ZSTD tương thích.

Mở `Mau-Messiah.mpkinfo` trong gói mẫu để thử với ảnh PNG, texture Messiah và dữ liệu nhị phân. Mỗi lượt mở MPKINFO hoặc một phần MPK liệt kê tối đa 100.000 mục. Nếu chạm giới hạn khi mở chỉ mục, mở riêng phần cần xem. App đọc mục có vị trí vật lý và tự giải nén khối ZZZ4 (một khối LZ4) hoặc ZSTD không mã hóa (một khung Zstandard), tối đa 64 MiB cho mỗi mục. Quá giới hạn quét thử 512 MiB mỗi lượt, hoặc gặp khối lỗi, app giữ mục tương ứng dưới dạng .zzz4 hoặc .zstd. Gói mẫu bọc texture BC1 trong một khối ZSTD để thử luồng này. EZST, bảng vá MPKDB và vị trí ảo vẫn chưa được giải mã.

Để thử mô hình tĩnh, mở **Mau-Messiah.mpkinfo**, vào **Mô hình 3D** và chọn **0000000000445566.mesh**. Chọn **GLB** hoặc **Tự động** để xuất. App đọc subtype 8 có một khối hình học, chỉ mục 16 bit, bản ghi subgrid 16–128 byte căn chỉnh 4 byte và trailer 52 byte. App xác định độ dài bản ghi subgrid từ kích thước các bộ đệm và trailer, rồi kiểm tra cả hai thứ tự bộ đệm đỉnh và chỉ mục. App chỉ chuyển đổi khi tìm được một bố cục hợp lệ. GLB giữ màu đỉnh, pháp tuyến và UV khi có. Luồng T4H_B4H hợp lệ được chuyển thành tiếp tuyến glTF, gồm cả dấu xác định chiều binormal. Khung tiếp tuyến lỗi bị bỏ riêng và hình học vẫn xuất được. Vật liệu, xương, chuyển động và nhiều khối LOD cần bộ đọc riêng.

Để xem ảnh riêng của engine, mở mục **Hình ảnh 2D** rồi chọn tệp có định dạng **MESSIAH TEXTURE**. App lấy mipmap ZSTD không mã hóa có độ phân giải lớn nhất trong tệp và hỗ trợ RGBA8, L8, A8, BC1–BC5 và BC7. Chọn **PNG** hoặc **Tự động** để lưu ảnh. Khi chỉ có khối EZST hoặc thiếu pixel cục bộ, **Nguyên bản** giữ tệp texture.

### Mở AssetBundle UnityFS

Chọn **Tệp / Gói** và mở **Mau-Unity.bundle** đính kèm. Chọn **Bang-Mau.png** để xem ảnh hoặc **Mau-Chuyen-Dong.glb** để xem mô hình và bốn clip. Chọn **Nguyên bản** khi xuất để giữ nguyên dữ liệu của từng tệp. App mở UnityFS format 6–8 không nén hoặc nén LZ4/LZ4HC.

### Xem danh mục đối tượng Unity SerializedFile

Mở **Mau-Unity-Doi-Tuong.bundle** để xem ba mục **Mesh-105**, **Texture2D-206** và **AnimationClip-307**. Chọn một mục để xem Class ID, Path ID, kích thước và nguồn. Đánh dấu các mục cần lưu, chọn **Nguyên bản** rồi bấm **Xuất tài nguyên**. Có thể mở tệp SerializedFile rời hoặc quét tệp được đánh dấu là SerializedFile trong UnityFS.

App xuất từng đối tượng thành tệp nhị phân **.unityobj** và vẫn cho lưu toàn bộ SerializedFile. Dữ liệu có thể tham chiếu tới tệp khác trong gói. Gói mẫu dùng dữ liệu đối tượng giả lập để kiểm tra danh mục và xuất tệp.

### Xem trước và xuất texture Unity

Mở **Mau-Unity-Texture.bundle**. Chọn **Texture2D-206** để xem ảnh nhúng hoặc **Texture2D-207** để xem ảnh lấy từ tệp .resS trong gói. Đánh dấu ảnh cần lưu, chọn **PNG** và bấm **Xuất tài nguyên** để giữ độ trong suốt. **Nguyên bản** xuất các byte của đối tượng dưới dạng .unityobj. Nếu ảnh lưu ở tệp phụ, giữ cả tệp phụ để dùng lại dữ liệu gốc.

Hỗ trợ kết cấu 2D một ảnh từ bản build Windows Unity 2020.3–2022.3. Xem [phạm vi hỗ trợ](FEATURES.md) để biết các kiểu nén và giới hạn.

### Xem và xuất mô hình Unity Mesh

Mở **Mau-Unity-Mesh.bundle**. Chọn **Mesh-105** để thử đỉnh nhúng hoặc **Mesh-106** để thử đỉnh đọc từ tệp .resS trong gói. Kéo chuột trên khung xem để xoay mô hình. Đánh dấu mesh, chọn **GLB** rồi bấm **Xuất tài nguyên**. Mẫu có hai submesh và có thể mở trong Godot hoặc Blender sau khi xuất. Chọn **Nguyên bản** để lưu dữ liệu .unityobj.

Bản này hỗ trợ mesh dạng tam giác từ bản build Windows Unity 2020.3–2022.3. Đỉnh có thể nằm trong đối tượng, trong .resS/.resource của cùng gói UnityFS hoặc cạnh tệp .assets rời theo đường dẫn tương đối. GLB giữ vị trí, pháp tuyến, UV0 và các submesh. Khi xuất .unityobj, giữ cả tệp đi kèm nếu muốn dùng lại dữ liệu gốc.

Chọn **Mesh-107** và bật **Hiện bộ xương** để thử mẫu có skin. GLB giữ chỉ số và trọng số xương (tối đa bốn ảnh hưởng mỗi đỉnh), cùng inverse bind matrix. Khi SkinnedMeshRenderer, Transform và GameObject nằm trong cùng SerializedFile, app giữ tên xương và nối từng xương với xương cha gần nhất có trọng số. Các Transform trung gian không thuộc skin được gộp vào biến đổi cục bộ khi xuất GLB. Nếu thiếu dữ liệu cảnh hợp lệ hoặc có nhiều cây xương khác nhau cùng dùng mesh, app dựng xương từ bind pose với tên tự động. Bản Unity 2022.3 hỗ trợ vật liệu màu cơ bản qua SkinnedMeshRenderer. App gắn đúng slot submesh và nhúng PNG từ Texture2D nội bộ cho `_BaseMap` hoặc `_MainTex` và giữ tỷ lệ và độ lệch UV riêng cho từng submesh. Bật **Hiện vật liệu và texture** trên **Mesh-107** để xem họa tiết lặp đối xứng theo trục U và giữ màu mép theo trục V trên bề mặt đầu, cùng màu xanh trên bề mặt còn lại. App giữ chế độ Repeat, Clamp và Mirror của texture theo từng trục. MirrorOnce và các giá trị khác dùng Repeat. Vật liệu dùng màu tint, hiển thị hai mặt và chế độ opaque. Shader tùy chỉnh, alpha mode, normal map, MeshRenderer tĩnh và tham chiếu vật liệu hoặc texture qua tệp khác chưa được chuyển đổi. Mesh nén, skin có số ảnh hưởng biến thiên và blend shape chưa được chuyển đổi.

### Phát và xuất AnimationClip Unity

Trong **Mau-Unity-Mesh.bundle**, mở **Mesh-107**, chọn **ReachPacked**, **EulerStream**, **EulerDense**, **EulerStep**, **EulerConstant** hoặc **SpinEuler** rồi bấm **Phát**. Chọn **GLB** rồi xuất Mesh-107 để lưu mô hình, skin và clip cùng tệp. App hỗ trợ curve vị trí, xoay và tỷ lệ của AnimationClip Legacy từ cùng SerializedFile. App chỉ gắn clip khi xác định được đường dẫn đích duy nhất và hệ tọa độ cục bộ phù hợp bind pose.

**ReachPacked** minh họa quaternion nén trong clip Legacy. App giải mã khóa xoay và mốc thời gian rồi phát hoặc xuất GLB với nội suy quaternion LINEAR. Các tiếp tuyến đóng gói của Unity chưa được tái tạo nên tư thế giữa hai khóa có thể khác bản gốc.

**SpinEuler** minh họa xoay một vòng đủ 360°. App đọc thứ tự trục ghi trong clip Legacy, lấy mẫu thích ứng theo chuyển động và xuất khóa quaternion với nội suy LINEAR. Đường cong Euler cần tiếp tuyến hữu hạn, không có trọng số và dùng chế độ ngoại suy mặc định.

Các clip mẫu **EulerStream**, **EulerDense**, **EulerStep** và **EulerConstant** minh họa xoay Euler trong Unity Generic. App chuyển theo thứ tự ZXY để xuất quaternion, giữ vòng xoay qua 360° và xuất STEP cho kênh thưa dạng bước nhảy. Clip chỉ có ConstantClip dùng mốc bắt đầu và kết thúc ghi trong clip.

**ReachStream** minh họa clip Generic kết hợp đường cong thưa (StreamedClip), mẫu theo khung (DenseClip) và kênh cố định (ConstantClip). App ghép các kênh theo CRC32 đường dẫn xương. GLB dùng CUBICSPLINE hoặc STEP cho kênh thưa và LINEAR cho kênh lấy mẫu hoặc cố định. Một thuộc tính Transform phải dùng cùng kiểu nội suy cho các thành phần có chuyển động. Các thành phần quaternion cubic phải dùng chung mốc thời gian. Root motion riêng, kênh discrete, các định dạng nén khác, Humanoid, weighted tangent và kênh điều khiển vật liệu hoặc đối tượng khác chưa hỗ trợ. **Nguyên bản** vẫn xuất được byte của AnimationClip.

### Gói Valve VPK và Quake PAK

- Mở **+ Tệp / Gói** và chọn tệp VPK hoặc Quake PAK, hoặc dùng **+ Thư mục** để quét thư mục game. Với Valve VPK nhiều phần, đặt `*_dir.vpk` cùng các phần `*_000.vpk`, `*_001.vpk`… Có thể chọn một phần để app tìm chỉ mục cùng tên.
- Chọn mục trong thư viện và bấm **Xuất tài nguyên**. Chế độ **Tự động** chuyển texture Valve VTF 2D tương thích sang PNG. Chế độ **Nguyên bản** giữ byte của mục. Nhật ký báo phần VPK thiếu, mục sai giới hạn và sai CRC-32.
- Quake PAK được nhận bằng chữ ký `PACK` và kiểm tra danh mục. Các biến thể `.pak` khác cần bộ đọc riêng.

### Mở gói Godot PCK

Chọn **Tệp / Gói**, mở **Mau-Godot.pck** đính kèm và đợi quét. Tìm **Texture-Tu-Godot.ctex**, **Bang-Mau.png** hoặc **Mau-Chuyen-Dong.glb** để xem. Đánh dấu mục cần lưu rồi chọn xuất nguyên bản. Cột nguồn và tệp manifest ghi đường dẫn res:// trong gói. Hỗ trợ PCK độc lập format 2–4 với danh mục và mục đọc được không mã hóa.

Chọn tệp nhị phân `.res` hoặc `.scn` để xem lớp gốc, tài nguyên nhúng và đường dẫn phụ thuộc. App đọc header Godot 4 format 4–6, gồm RSCC nén Zstandard. Với cảnh `PackedScene`, chọn **Nguyên bản** để lấy tệp cảnh và lưu các phụ thuộc theo đường dẫn được liệt kê.

### Xuất texture CTEX thành ảnh

Chọn một texture **CTEX** trong danh mục. Đánh dấu tệp, chọn **PNG** ở nút định dạng cạnh **Xuất tài nguyên**, rồi bấm **Xuất tài nguyên**. Ảnh dùng mức mipmap có độ phân giải lớn nhất và giữ alpha khi định dạng đầu ra hỗ trợ. Chọn **Nguyên bản** để lưu gói texture CTEX.

### Xem chuyển động 3D

Chọn một tệp GLB/glTF trong thư viện. Trong khung **Xem trước**, chọn tên clip thay cho **Tư thế gốc**, rồi bấm **Phát** hoặc kéo thanh thời gian. Bật **Hiện bộ xương** để đối chiếu khớp với lưới đang biến dạng. Bật **Hiện vật liệu và texture** để xem màu trên mô hình. Bản Windows kèm **Mau-Chuyen-Dong.glb** với texture PNG nhúng và bốn clip. Texture rời của glTF cần nằm đúng đường dẫn được tham chiếu trong tệp.

Clip GLB/glTF có kênh trọng số morph dùng được trong phần xem trước và **Sprite 2D nhiều hướng**. App cập nhật vị trí đỉnh theo trọng số của node hoặc theo clip đang phát. App hỗ trợ STEP, LINEAR và CUBICSPLINE cho trọng số.

### Sao lưu và khôi phục thư viện

Trong **Cài đặt**, chọn **Sao lưu thư viện** để tạo tệp `thu-vien-….sqlite3`. Khi cần khôi phục, chọn **Khôi phục thư viện…** rồi chọn tệp sao lưu. Sau khi bạn xác nhận, app kiểm tra tệp và lưu thư viện hiện tại trong thư mục `sao-luu-truoc-khoi-phuc` cạnh cơ sở dữ liệu. App nạp lại thư viện ngay sau khi hoàn tất. Có thể chọn bản dự phòng này để quay lại trạng thái trước lần khôi phục.

SQLite lưu danh mục, đường dẫn nguồn, phân loại, mục yêu thích, cài đặt, cấu hình sprite, checksum, tác vụ đang chạy, hàng đợi và 16 kết quả gần nhất. Tệp tài nguyên được đọc từ các đường dẫn nguồn. Trên Windows, dữ liệu thư viện nằm trong %LOCALAPPDATA%\GameAssetStudio. Các lần quét lập chỉ mục lại bằng ID ổn định. Khi xuất lại cùng tác vụ, tệp đích giống hệt được chấp nhận và tệp đích khác dữ liệu gây cảnh báo.

## Build từ mã nguồn

Cần Rust stable và công cụ build C. Trên Windows dùng Visual Studio Build Tools với Desktop development with C++ và Windows SDK.

    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets --locked -- -D warnings
    cargo test --workspace --locked
    cargo build --release --locked

Bản build nằm ở target/release/game-asset-studio.exe. Các crate nằm trong Cargo.lock, xem thông tin giấy phép và backend trong [DEPENDENCIES.md](DEPENDENCIES.md).

## Duy trì dự án

Đọc [AGENTS.md](AGENTS.md), [HANDOFF.md](HANDOFF.md) và [PROGRESS.md](PROGRESS.md) trước khi tiếp tục. [TEST_REPORT.md](TEST_REPORT.md) ghi môi trường và bằng chứng nghiệm thu. Mã nguồn và bộ kiểm thử dùng fixture tự tạo, có thể chạy mà không cần tệp của game thương mại.
