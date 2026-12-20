# Thay đổi

## 0.19.0

- Thêm Game Development Studio trong thư viện. Mở và lưu công cụ WebGL 2 dùng ngoại tuyến.
- Chỉnh tỷ lệ, morph và vật liệu, chuyển xoay theo tên xương, phối clip, thử gió, gắn GLB tĩnh và bố trí cảnh.
- Gộp đỉnh trùng, giới hạn ảnh, nạp kiểm tra lại GLB trước khi tải và đóng gói ZIP cho Game-Demo.


## 0.18.68

- Nâng giới hạn dựng lưới 3D từ 13.333 lên **200.000 tam giác** (hỗ trợ đầy đủ nhân vật đa lưới 60k–150k tam giác cho cả xem 3D và dựng sprite 4/8/16/32 hướng).
- Nâng cấp khung xem OpenGL 3D lên **PBR metallic/roughness** (Cook-Torrance GGX), hỗ trợ **normal map**, **texture phát sáng (emissive)** và độ dời **`NORMAL`/`TANGENT`** của morph target.
- Hỗ trợ nạp tệp phụ glTF (`.bin`, texture) bên trong gói **Quake PAK / Valve VPK**.
- Hỗ trợ vật liệu cơ bản và `Texture2D` cho **Unity `MeshRenderer` tĩnh** ghép qua `MeshFilter` trong cùng `SerializedFile`.
- Hỗ trợ metadata hướng ảnh **`KTXorientation`** cho **KTX 1**.
- Bổ sung cổng gọi **công cụ ngoài XCE CLI** trong **Cài đặt** để tạo nhân vật GLB theo mẫu (`real-female`, `real-male`, `male`, `creature`) và bậc xương (`20`–`256`), rồi tự động nạp vào thư viện SQLite.

## 0.18.67

- Hỗ trợ nhận diện, quét và trích xuất gói **Godot PCK nhúng trong tệp `.exe`** (kiểm tra trailer `GDPC` cuối tệp và cờ `RELATIVE_BASE`).

## 0.18.66

- Hiển thị sẵn thông số lưới sprite Kingsoft **SPR** (số khung hình, số hướng, lưới cột×hàng, kích thước ô) trong khung Xem trước để dễ cắt sprite sheet sang Godot/Bevy.

## 0.18.65

- Hỗ trợ nhận diện, xem trước và xuất PNG/sprite sheet cho định dạng ảnh động Kingsoft **SPR** (`SPR\0`, bảng màu 24-bit, RLE alpha, nhiều hướng/khung hình) trong các gói PAK Kiếm Thế.
- Bỏ qua thư mục `__MACOSX` và tệp rác `._*` khi quét thư mục.
- Tự động phân loại các mục chưa nhận diện trong gói `PACK INDEX16` theo nhóm gói (`map_*` → Bản đồ và môi trường, `audio*` → Âm thanh, `setting`/`script`/`task_publish`/`l10n`/`misc` → Dữ liệu).

## 0.18.64

- Đưa nút **Cập nhật** lên thanh đầu trang ngay cạnh mục **Tự động** để kiểm tra và tự tải + cài đặt bản mới trực tiếp.

## 0.18.63

- PACK INDEX16 hỗ trợ giải nén cờ UCL NRV2B (`0x20`/`0x01`) với giới hạn bộ nhớ và kiểm tra kích thước đầu ra, tương thích ngược thư viện SQLite cũ; giữ an toàn các cờ nén chưa xác minh (`0x10`).
- Bổ sung kiểm thử end-to-end cho MPK khung Zstandard chuẩn chứa PNG và mesh tĩnh Messiah.
- Tối ưu cập nhật SHA-256 theo batch transaction khi xuất nguyên bản hàng loạt và sửa cắt tiền tố tên bản sao lưu SQLite an toàn hơn.

## 0.18.62

- MPK hỗ trợ khung Zstandard chuẩn có khai báo kích thước, kiểm tra giới hạn và dữ liệu lỗi.
- PACK INDEX16 hiển thị số mục theo cờ nén chưa hỗ trợ; không đánh dấu các mục này là đã giải nén.

## 0.18.61

- Ưu tiên nhận diện PACK INDEX16 hợp lệ trước Quake PAK, sửa nhãn nguồn.
- Hỗ trợ tên phần MPK đánh số có đệm 0 và thêm kiểm thử hồi quy.

## 0.18.60

- Cập nhật trực tiếp trong ứng dụng: tải bộ cài, xác minh SHA-256, sao lưu thư viện và mở Windows Installer.

## 0.18.59

- Bộ cài MSI có tùy chọn tạo biểu tượng Desktop và giữ lựa chọn khi nâng cấp.
- Kiểm thử tạo, giữ và gỡ shortcut, giữ thư mục cài và dữ liệu thư viện.
- KTX2 hỗ trợ BC1 RGB UNORM và sRGB.

## 0.18.58

- KTX2 đọc R8/RG8 và metadata hướng ảnh, tự lật ảnh khi cần.

## 0.18.57

- Đọc mipmap KTX2 nén Zstandard, giới hạn bộ nhớ và kiểm tra kích thước giải nén.

## 0.18.56

- Xem và xuất texture KTX2 2D RGB/BGR/RGBA/BGRA8 và BC1–BC5/BC7 không supercompression.

## 0.18.55

- Đọc texture KTX 1 dạng 2D, RGB/RGBA8 và BC1–BC5/BC7 tương thích. Xem mipmap lớn nhất theo thứ tự hàng lưu trữ, xuất PNG và giữ alpha.

## 0.18.54

- Đọc ảnh QOI theo chữ ký, hiển thị ảnh RGBA và xuất PNG, WebP, JPEG hoặc TGA. Kiểm tra giới hạn kích thước, số điểm ảnh và dữ liệu bị cắt.

## 0.18.53

- Quét thông minh giữ các gói nhận diện được và liệt kê ứng viên PAK, UCAS, UTOC, BND, BHD, BDT, CPK, ARC, WAD chưa xác minh; không coi đó là nội dung đã giải mã.

- Đọc danh mục Valve VPK v1/v2, ghép dữ liệu trong chỉ mục với phần `_000.vpk` trở đi và kiểm tra CRC-32 khi đọc hết từng mục.
- Đọc gói Quake PAK theo chữ ký PACK và danh mục. Chọn, xem và xuất từng mục trong thư viện.
- Xem và xuất PNG từ texture Valve VTF 2D dùng RGBA, BGRA, RGB, BGR hoặc DXT1/3/5 tương thích.

## 0.18.52

- **Xuất bộ chuyển động Bevy** tạo PNG, JSON và module Rust cho Bevy 0.19.1, giữ FPS, thứ tự khung và chế độ lặp của từng động tác.

## 0.18.51

- **Cài cập nhật** tự sao lưu thư viện SQLite trước khi mở Windows Installer. App báo lỗi và giữ cửa sổ mở nếu gặp lỗi sao lưu.

## 0.18.50

- Thêm **Chỉnh ảnh 2D** để bỏ nền màu nối với mép, cắt viền trong suốt và đổi kích thước. Lưu PNG mới kèm tọa độ cắt và nạp ảnh kết quả vào thư viện.
- Kiểm thử Windows tự gây lỗi ở gói nâng cấp thử nghiệm để đối chiếu việc khôi phục bản đang cài, thư mục và dữ liệu thư viện mẫu.

## 0.18.49

- Hiển thị ảnh thu nhỏ theo từng dòng trong thư viện. App nạp ảnh khi cuộn tới và cho phép tắt bằng ô **Ảnh thu nhỏ**.
- Đọc PCX có bảng màu hoặc RGB, kể cả trong gói đã hỗ trợ. Có thể xem trước và xuất PNG.
- Dựng sprite 16 hoặc 32 hướng từ GLB/glTF với góc chia đều và giữ tên của các hướng 4/8 trước đây.

## 0.18.48

- Thêm nút **Trích xuất** khi chọn tệp RAR. App giải nén, nạp từng tệp vào thư viện và chuyển ngay sang thư mục kết quả.
- Tự mở ảnh đầu tiên đọc được. Bấm từng tệp ảnh để xem ở khung **Xem trước**.

## 0.18.47

- Bộ cài MSI có màn hình chọn thư mục, nút **Browse…**, tiến độ và thông báo hoàn tất.
- Các lần cập nhật dùng lại thư mục cài đã chọn. Windows Installer ghi nhật ký khi cài và hiển thị lỗi trong luồng cập nhật.

## 0.18.46

- Xem lớp gốc, phiên bản, tài nguyên nhúng và đường dẫn phụ thuộc của tệp Godot 4 nhị phân `.res` và `.scn`, kể cả trong PCK.
- Nghe thử và xuất WAV từ AudioStreamWAV hoặc AudioStreamMP3 được lưu bằng Zstandard trong tài nguyên Godot RSCC.

## 0.18.45

- Tích hợp C runtime vào bản Windows để bộ cài dùng được trên máy chưa có Visual C++ Redistributable.

## 0.18.44

- Xem và dựng sprite từ GLB/glTF có morph target vị trí. Clip dùng được cả khi chỉ có kênh trọng số morph.
- Kiểm thử nâng cấp MSI từ bộ cài 0.18.42 đã phát hành trên GitHub.

## 0.18.43

- Nghe thử và xuất WAV từ OGG Opus mono/stereo, giữ đúng phần mẫu đầu và cuối.
- Đọc tài nguyên âm thanh Godot 4 chưa nén của lớp AudioStreamWAV PCM 8/16-bit và AudioStreamMP3.
- Thêm đọc Unity AudioClip có .resS/.resource đi kèm, bao gồm FSB5 PCM 16-bit một luồng.

## 0.18.42

- Có bộ cài MSI Windows x64 theo tài khoản người dùng, tạo lối mở trong Start Menu và giữ thư viện khi nâng cấp hoặc gỡ cài đặt.
- Nút **Kiểm tra cập nhật** nhận diện gói MSI, xác minh SHA-256 và mở Windows Installer qua nút **Cài cập nhật**.

## 0.18.41

- Thêm **Kiểm tra cập nhật** trong **Cài đặt** để xem bản ổn định mới nhất và tải ZIP Windows x64 từ GitHub.
- Kiểm tra dung lượng và SHA-256 trước khi lưu, sau đó có thể mở thư mục chứa gói tải về.

## 0.18.40

- Thêm **Game đã cài** để tìm thư mục game từ thư viện Steam và Epic Games trên Windows, kể cả thư viện Steam trên ổ khác.
- Chọn **Quét game** để đưa thư mục cài vào hàng đợi quét và lọc danh mục theo game đó.

## 0.18.39

- Thêm **Khôi phục thư viện…** trong **Cài đặt**. App kiểm tra bản sao SQLite, tự tạo bản dự phòng rồi nạp lại thư viện, cài đặt và hàng đợi ngay trong cửa sổ hiện tại.
- Đọc được bản sao cũ tạo trước khi có hàng đợi tác vụ.

## 0.18.38

- Lưu nhiều lượt quét, nhập và xuất vào hàng đợi SQLite rồi tự chạy lần lượt. Có thể bỏ lượt đang chờ, tạm dừng hàng đợi và tiếp tục sau khi mở lại app.
- Mở thư mục đầu ra của 16 lượt gần nhất trong **Hàng đợi tác vụ**.

## 0.18.37

- Nghe thử WAV, MP3, FLAC và OGG Vorbis mono hoặc stereo trong thư viện Windows. App phát tối đa 20 giây đầu và dừng khi đổi tài nguyên.
- Xuất cả đoạn sang WAV PCM 16-bit từ tệp rời hoặc mục trong gói. Có thể xuất một tệp từ khung xem hoặc chọn WAV để xuất hàng loạt.

## 0.18.36

- Nhập khung đa giác từ atlas TexturePacker JSON Hash và Array. App phục hồi cả khung cắt viền, khung xoay và alpha, đồng thời giữ trong suốt vùng ngoài đa giác.
- Gói Windows có atlas mẫu kết hợp một khung chữ nhật và một khung đa giác đã xoay.

## 0.18.35

- Nhập lại bộ atlas Godot đã xuất bằng cách chọn `manifest.json` trong **+ Atlas**. App dựng lại sheet và giữ tên clip, thứ tự phát, FPS và chế độ lặp.
- Nhập atlas TexturePacker JSON Hash hoặc Array có nhiều trang liên kết. App giữ thông tin cắt viền, xoay và vị trí khung trên từng trang.

## 0.18.34

- Chọn cạnh tối đa cho mỗi trang atlas Godot, từ 512 đến 8.192 px. App tự chia PNG khi cần và giữ toàn bộ clip trong cùng một cảnh.
- JSON ghi danh sách trang và vùng ảnh của từng khung. Xuất một trang vẫn dùng tên `SpriteAtlas.png`.

## 0.18.33

- Thêm **Xuất Godot dạng atlas** để gom các khung trong bộ chuyển động vào một `SpriteAtlas.png`. Các clip chia sẻ những vùng ảnh dùng chung.
- JSON của bộ atlas ghi tọa độ trên ảnh gốc và ảnh atlas. Tùy chọn xuất được lưu khi mở lại ứng dụng.

## 0.18.32

- Giữ nhân vật tại chỗ khi dựng sprite GLB/glTF. Chọn node gốc để bù dịch chuyển ngang X/Z và giữ chuyển động dọc.
- Ghi độ dời X/Z đã tách vào JSON theo từng khung lấy mẫu. Gói Windows có mô hình mẫu `Mau-Root-Motion.glb`.

## 0.18.31

- Chọn nhiều clip GLB/glTF để dựng chung một sheet sprite 4 hoặc 8 hướng. Các clip dùng chung camera, kích thước ô và FPS.
- Chỉnh lặp riêng từng clip. Bộ chuyển động Godot dùng tên clip kèm hướng và xử lý tên clip trùng nhau.

## 0.18.30

- Dựng sprite 2D 4 hoặc 8 hướng từ tư thế hoặc chuyển động GLB/glTF với nền trong suốt.
- Tự mở sheet và tạo sẵn một động tác Godot cho mỗi hướng. JSON ghi góc nhìn, mốc thời gian và đoạn khung.

## 0.18.29

- Nhập atlas TexturePacker JSON Hash hoặc JSON Array kèm một PNG. Phục hồi khung xoay 90° theo chiều kim đồng hồ và nền trong suốt đã cắt.
- Tự mở sheet đã phục hồi khi nhập xong để xem trước, đặt tên động tác và xuất Godot. Gói Windows kèm một atlas robot mẫu.

## 0.18.28

- Phát xuôi, phát ngược hoặc phát qua lại theo từng động tác sprite. Xem trước, tách PNG và cảnh Godot dùng cùng thứ tự khung.
- Chế độ qua lại lặp không giữ khung ở hai đầu thêm một nhịp. Khi phát một lần, động tác trở về khung gốc rồi dừng.

## 0.18.27

- Mở thư mục xuất trực tiếp từ thanh trạng thái hoặc nhật ký.
- Gói Windows kèm sprite sheet mẫu có hai chuyển động và mã SHA-256 cho từng tệp.
- Kiểm thử qua giao diện sprite mô phỏng, từ mở ảnh đến sửa, lưu và xuất bộ chuyển động Godot.

## 0.18.26

- Mở lại từng động tác trong bộ Godot để xem trước và chỉnh tên, đoạn khung, FPS hoặc chế độ lặp. Có thể hủy sửa để khôi phục phần xem trước.

## 0.18.25

- Hiện lưới trên sprite sheet và chọn đoạn khung bằng cách bấm ô đầu, rồi ô cuối. Vùng chọn dùng chung cho xem trước, PNG và bộ chuyển động Godot.
- Phép chọn bám theo tọa độ cắt, kể cả sprite sheet có viền hoặc khoảng cách giữa các ô.

## 0.18.24

- Lưu cấu hình sprite theo từng ảnh, gồm lưới, viền, khoảng đệm, đoạn khung, FPS, chế độ lặp và danh sách động tác Godot.
- Ảnh được nạp lại với cấu hình đã lưu khi mở. Có thể khôi phục cấu hình bằng nút Nạp cấu hình đã lưu. App cảnh báo khi ảnh nguồn đổi kích thước.

## 0.18.23

- Cắt sprite sheet có viền ngoài bất đối xứng và khoảng đệm giữa các ô. Xem trước, PNG và cảnh Godot dùng cùng tọa độ cắt theo ảnh nguồn.
- Manifest ghi cấu hình viền và khoảng cách khi được dùng. Tác vụ tạo từ các phiên bản cũ mặc định dùng lưới không có viền hay khoảng đệm.

## 0.18.22

- Gom nhiều chuyển động từ cùng một sprite sheet vào một cảnh Godot 4. Mỗi động tác có tên, đoạn khung, FPS và chế độ lặp riêng.
- Các động tác dùng chung khung sẽ tham chiếu cùng một PNG. Manifest của bộ chuyển động dùng schema 2.

## 0.18.21

- Tách một đoạn khung từ lưới sprite, đặt tên chuyển động, xem trước phát một lần hoặc lặp và xuất PNG trong suốt kèm JSON.
- Tùy chọn xuất SpriteFrames và cảnh AnimatedSprite2D cho Godot 4. Cảnh giữ tên clip, FPS, chế độ lặp và gốc ở giữa mép dưới.

## 0.18.20

- Nhật ký giữ riêng lần quét MPK gần nhất sau khi xuất hoặc chạy tác vụ khác. Dùng mục Lần quét MPK gần nhất để quay lại mở hoặc xuất từng bộ mà không cần quét lại.
- Kết quả quét đã lưu giữ nguyên các nút mở và xuất sau khi khởi động lại ứng dụng. Tác vụ gần nhất vẫn hiện kết quả và đường dẫn đầu ra.

## 0.18.19

- Thêm nút Xuất 3D và ảnh ngay tại từng bộ MPK trong Nhật ký. Chọn thư mục đích một lần để xuất các mô hình và ảnh đã nhận diện của bộ đó.
- Dùng chế độ Tự động. Mesh tương thích xuất GLB, ảnh và texture tương thích xuất PNG. Tệp phù hợp dạng gốc được giữ nguyên. Nhật ký và manifest ghi lý do nếu chuyển đổi thất bại.

## 0.18.18

- Mở mô hình 3D hoặc ảnh và texture ngay từ dòng kết quả MPK trong Nhật ký tác vụ. Bộ lọc chỉ lấy tài nguyên trong các phần MPK thuộc bộ đã chọn, kể cả khi có nhiều bộ cùng thư mục.
- Hiện tên bộ đang lọc phía trên danh sách để bỏ lọc khi cần. Nút trong Nhật ký còn dùng được sau khi mở lại app nếu lượt quét vẫn là tác vụ gần nhất.

## 0.18.17

- Nhật ký quét ghi đường dẫn từng chỉ mục hoặc gói MPK đã mở và số mục được lập chỉ mục, số mô hình 3D và ảnh hoặc texture nhận diện qua chữ ký, cùng số mục chưa nhận diện được nội dung.
- Kéo thả thư mục hoặc mở từ dòng lệnh dùng cùng chế độ tự tìm dữ liệu game với nút + Thư mục. Khi kéo nhiều thư mục hoặc trộn thư mục và tệp, app hiện kết quả của tất cả nguồn.

## 0.18.16

- Quét thư mục cài game ghép mỗi gói MPK với đúng chỉ mục MPKINFO theo tên khớp dài nhất, kể cả khi nhiều bộ trùng tiền tố. Mở MPK hoặc MPKINFO trực tiếp dùng cùng quy tắc.
- Nhật ký báo tên gói MPK thiếu chỉ mục ngay khi quét thư mục cha. Các bộ có chỉ mục vẫn được quét tiếp.

## 0.18.15

- Xuất thuộc tính TANGENT của mesh tĩnh Messiah từ luồng T4H_B4H. Chuẩn hóa tiếp tuyến và tính dấu theo binormal.
- Mesh có dữ liệu tiếp tuyến không hợp lệ vẫn xem và xuất được hình học. Gói MPK mẫu chứa hai subgrid với hai dấu tiếp tuyến.

## 0.18.14

- Đọc bảng subgrid của mesh tĩnh Messiah với bản ghi 16–128 byte căn chỉnh 4 byte. Tính độ dài từ bố cục tệp và kiểm tra phạm vi chỉ mục trước khi xuất GLB.
- Gói MPK mẫu dùng bản ghi 48 byte. Kiểm thử tiếp tục bao phủ bố cục 32 byte và thêm trường hợp 16 byte.

## 0.18.13

- Báo lý do khi bỏ clip, track hoặc cây xương cảnh của Mesh Unity. Lý do hiện trong cảnh báo tác vụ xuất và `asset.extras.gameAssetStudioNotes` của GLB.
- Giữ clip khi có track cho đối tượng không phải xương, kể cả đường dẫn rỗng của gốc animation. Chỉ bỏ các track đó.
- Xương có Transform cha là xương cha dùng tư thế trong cảnh làm tư thế nghỉ, nên clip không còn bị bỏ khi tư thế cảnh khác bind pose.
- Mesh dùng chung bởi nhiều SkinnedMeshRenderer lấy cây xương của renderer đầu tiên thay vì rơi về bind pose. Báo số AnimationClip bị bỏ vì vượt 4 MiB hoặc giới hạn 64 clip.
- Quét MPK giải nén mục ZSTD theo luồng và chỉ giữ phần đầu để nhận diện, không còn giữ toàn bộ dữ liệu trong bộ nhớ.
- Lỗi đọc đĩa ở một mục hoặc một gói MPK chỉ bỏ qua mục đó và ghi cảnh báo, không dừng cả lượt quét.

## 0.18.12

- Xem và xuất GLB cho mesh tĩnh Messiah subtype 8 có một khối hình học tương thích. Giữ chỉ mục, subgrid, pháp tuyến, màu đỉnh và UV khi có.
- Thêm mesh tĩnh hai subgrid vào gói MPK mẫu. Bố cục không xác minh được vẫn có thể xuất nguyên bản.

## 0.18.11

- Giải nén mục ZSTD không mã hóa trong MPK, kể cả khi nội dung bên trong là texture Messiah có mipmap ZSTD.
- Kiểm tra kích thước và checksum khi có. Khối lỗi, thừa byte hoặc vượt giới hạn vẫn xuất được ở dạng lưu trữ.

## 0.18.10

- Nhận diện texture 2D Messiah trong MPK hoặc ở dạng tệp rời. Xem trước và xuất PNG từ mipmap ZSTD không mã hóa, hỗ trợ RGBA8, L8, A8, BC1–BC5 và BC7.
- Mở rộng gói mẫu MPK với texture BC1.

## 0.18.9

- Giải nén ZZZ4 dạng một khối LZ4 trong MPK, tự nhận diện ảnh hoặc dữ liệu bên trong. Giữ byte lưu trữ nếu khối lỗi hoặc vượt giới hạn.

## 0.18.8

- Đọc chỉ mục Messiah MPKINFO v3 khi quét thư mục hoặc chọn một phần MPK. Kiểm tra phạm vi từng mục, xem tệp rời đã hỗ trợ và xuất byte lưu trữ.
- Thêm bộ gói mẫu MPK do dự án tạo để thử ảnh và xuất dữ liệu.

## 0.18.7

- Giữ chế độ lấy mẫu Repeat, Clamp và Mirror của Texture2D theo từng trục U/V khi xem trước và xuất GLB của Unity Mesh. Gói mẫu Mesh-107 dùng Mirror trên U và Clamp trên V.

## 0.18.6

- Giữ tỷ lệ và độ lệch UV của texture màu Unity 2022.3 theo từng submesh, cả khi xem trước và xuất GLB.
- Dùng chung ảnh PNG nhúng giữa nhiều vật liệu tham chiếu cùng Texture2D. Mẫu Mesh-107 có họa tiết lặp và lệch UV.

## 0.18.5

- Gắn vật liệu màu cơ bản và nhúng Texture2D dưới dạng PNG vào GLB của Unity 2022.3 khi SkinnedMeshRenderer, Material và texture ở cùng SerializedFile.
- Mẫu Mesh-107 có một submesh dùng ảnh và một submesh dùng màu tint.

## 0.18.4

- Thêm định dạng xuất Tự động cho danh sách gồm nhiều loại tài nguyên.
- Chuyển ảnh hỗ trợ sang PNG và Mesh Unity sang GLB. Nếu không giải mã được, lưu nguyên bản và ghi lý do trong nhật ký và manifest.

## 0.18.3

- Thêm bộ lọc Thư mục nguồn để xem và xuất tài nguyên của từng thư mục sau khi quét chung nhiều game.
- Lưu thư mục Unity và Godot tìm được vào thư viện. Hỗ trợ chọn thư mục thủ công và lưu bộ lọc khi mở lại app.

## 0.18.2

- Tự tìm các thư mục Unity khi chọn thư mục cha chứa nhiều game.
- Tìm gói tài nguyên bên ngoài thư mục Unity `*_Data`, kể cả gói UnityFS đổi phần mở rộng.

## 0.18.1

- Nút + Thư mục tự tìm vùng dữ liệu Unity hoặc quét đệ quy để nhận diện gói và tài nguyên trong thư mục cài game.
- Nhật ký ghi đường dẫn đã chọn và thông báo khi không tìm thấy dữ liệu. Cài đặt cho phép quay lại quét toàn bộ tệp.

## 0.18.0

- Phát và xuất GLB từ đường cong quaternion nén của Unity Legacy.
- Khôi phục mốc thời gian dạng delta và xuất nội suy LINEAR qua các khóa giải mã. Thêm clip mẫu ReachPacked.

## 0.17.0

- Phát và xuất GLB cho binding xoay Euler trong Unity Generic StreamedClip, DenseClip và ConstantClip.
- Giữ nội suy STEP cho bước nhảy, chuyển cubic và mẫu theo khung thành quaternion liên tục và hỗ trợ clip chỉ có ConstantClip.
- Thêm bốn clip Euler Generic vào gói mẫu Mesh-107.

## 0.16.0

- Phát và xuất GLB cho đường cong xoay Euler trong Unity AnimationClip Legacy không nén.
- Lấy mẫu quaternion theo độ thay đổi của góc để giữ thứ tự trục và chuyển động nhiều vòng. Gói Mesh-107 mẫu có clip SpinEuler.

## 0.15.0

- Phát và xuất GLB cho Unity Generic StreamedClip có khóa thưa, nội suy cubic hoặc STEP.
- Đọc clip chứa đồng thời kênh StreamedClip, DenseClip và ConstantClip. Gói Mesh-107 mẫu có clip ReachStream.

## 0.14.0

- Thêm phát và xuất GLB cho clip Unity Generic có DenseClip và kênh ConstantClip.
- Ghép binding Transform theo CRC32 đường dẫn xương, giữ mốc lấy mẫu và nội suy tuyến tính.
- Gói Mesh-107 mẫu có cả ReachDense và Reach.

## 0.13.0

- Phát AnimationClip Unity Legacy không nén trên mesh có skin và xuất cùng GLB.
- Giữ curve vị trí, xoay quaternion và tỷ lệ bằng nội suy cubic. Ghép clip theo đường dẫn Transform từ cùng SerializedFile.
- Gói Mesh-107 mẫu có clip Reach.

## 0.12.0

- Giữ tên xương và quan hệ xương cha gần nhất trong skin khi đọc đủ dữ liệu cảnh từ cùng SerializedFile.
- Tính lại biến đổi cục bộ từ bind pose. Tiếp tục xuất skin với tên tự động nếu thiếu cây xương phù hợp.
- Gói Mesh-107 mẫu có các xương Hips và Forearm.

## 0.11.0

- Xuất GLB giữ inverse bind matrix, chỉ mục xương và trọng số cho Unity Mesh với tối đa bốn ảnh hưởng mỗi đỉnh.
- Xem các điểm xương dựng ở bind pose. Thêm Mesh-107 có hai xương vào gói mẫu.

## 0.10.0

- Xem và xuất GLB từ mesh tĩnh có dữ liệu đỉnh lưu ở .resS/.resource trong UnityFS hoặc cạnh .assets.
- Đọc đúng dải byte theo m_StreamData, báo lỗi nếu thiếu tệp hoặc dải đọc vượt kích thước.
- Cập nhật gói mẫu với một mesh có đỉnh nhúng và một mesh có đỉnh lưu ngoài.

## 0.9.0

- Xem và xuất GLB từ Mesh tĩnh của bản build Windows Unity 2020.3–2022.3.
- Chuyển vị trí, pháp tuyến, UV0 và chỉ mục 16/32 bit, giữ ranh giới submesh.
- Thêm gói Unity Mesh mẫu có hai submesh.

## 0.8.0

- Xem và xuất PNG từ Texture2D cho bản build Windows Unity 2020.3–2022.3.
- Đọc pixel nhúng và dữ liệu từ tệp .resS hoặc .resource. Hỗ trợ định dạng thô phổ biến cùng DXT1/DXT5 và BC4/BC5/BC7.
- Bổ sung gói mẫu để đối chiếu chiều ảnh và alpha.

## 0.7.0

- Đọc danh mục Unity SerializedFile format 17–22 từ tệp rời hoặc UnityFS.
- Hiển thị loại đối tượng, Class ID, Path ID và kích thước. Xuất byte từng đối tượng dưới dạng .unityobj.
- Bổ sung gói mẫu có danh mục Mesh, Texture2D và AnimationClip.

## 0.6.0

- Đọc danh mục và xuất từng tệp trong UnityFS format 6–8 không nén hoặc nén LZ4/LZ4HC.
- Hiển thị phiên bản Unity, nhận dạng tệp SerializedFile và xem trước ảnh hoặc GLB/glTF có sẵn trong gói.
- Thêm gói UnityFS mẫu chứa PNG và GLB có bốn clip.

## 0.5.0

- Xem và chuyển đổi texture CTEX rời hoặc trong PCK/ZIP.
- Đọc PNG/WebP nhúng, pixel 8-bit và BC1–BC5/BC7. Ảnh đầu ra dùng mipmap lớn nhất.
- Bổ sung CTEX có PNG nhúng vào gói PCK mẫu.

## 0.4.0

- Đọc danh mục PCK độc lập format 2–4, hiển thị phiên bản Godot và nguồn res://.
- Xem ảnh, GLB/glTF và xuất tệp nguyên bản trực tiếp từ PCK.
- Kiểm tra độ dài, đường dẫn và MD5 khi đọc mục. Có PCK mẫu để thử.

## 0.3.0

- Xem bề mặt GLB/glTF có màu vật liệu, texture màu gốc PNG/JPEG và màu đỉnh khi phát chuyển động.
- Hiển thị bằng OpenGL với kiểm tra độ sâu, alpha mask, alpha blend và chế độ khung lưới.
- GLB mẫu có texture PNG nhúng, hai xương và bốn clip.

## 0.2.0

- Chọn clip, phát, tạm dừng, tua, lặp và đổi tốc độ GLB/glTF.
- Xem lưới biến dạng theo xương và bật lớp hiển thị bộ xương.
- Kèm GLB mẫu có hai xương và bốn clip.

## 0.1.0

- Thư viện tài nguyên cục bộ với SQLite, bộ lọc, yêu thích, nhóm thủ công và SHA-256.
- Quét tệp lẻ, thư mục, mục ZIP và nhận diện định dạng từ nội dung.
- Xem ảnh, chuyển định dạng, tách lưới sprite và xem lưới glTF/GLB tĩnh.
- Tác vụ nền có tạm dừng/hủy, nhật ký, manifest JSON và build Windows.
