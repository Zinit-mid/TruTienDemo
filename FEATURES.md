# Phạm vi hỗ trợ

Game Development Studio nhận GLB tự chứa, hỗ trợ chỉnh tỷ lệ và vật liệu, chuyển kênh xoay, phối clip, thử gió, gắn vật thể tĩnh và xuất ZIP. Chi tiết trong [hướng dẫn](development/README.md).


| Loại | Nhận diện / liệt kê | Xem trước | Xuất |
|---|---|---|---|
| Tệp rời, thư mục | Tự tìm vùng dữ liệu Unity trong một hoặc nhiều thư mục cài, tìm thêm gói UnityFS, SerializedFile, PCK và ZIP bên ngoài vùng dữ liệu, lọc theo thư mục nguồn, chọn nhiều tệp, kéo thả, hủy/tạm dừng, lưu tác vụ | Theo định dạng | Nguyên bản hoặc chuyển định dạng ảnh |
| ZIP | Chữ ký, thư mục trung tâm, mục Stored/Deflate | Đọc trực tiếp một lớp ZIP | Từng mục, không ghi đè |
| RAR4/RAR5 | Chữ ký, danh mục khi bấm Trích xuất | Từng tệp được nạp vào thư viện sau khi giải nén. Tự mở ảnh đầu tiên tương thích | Giữ cấu trúc thư mục và từng tệp nguyên bản |
| PNG, JPEG, WebP, TGA, DDS, BMP, GIF | Chữ ký hoặc trường đầu tệp | RGBA, GIF khung đầu, tương thích tùy codec | PNG, WebP, JPEG nền trắng, TGA hoặc nguyên bản |
| KTX 2 | Chữ ký KTX2 | R8/RG8, hướng ảnh KTXorientation, RGB/BGR/RGBA/BGRA8 và BC1–BC5/BC7 lưu thô hoặc Zstandard | PNG, WebP, JPEG, TGA hoặc nguyên bản |
| KTX 1 | Chữ ký KTX 1 | Texture 2D đơn little-endian, áp dụng hướng ảnh KTXorientation, RGB/RGBA8 và BC1–BC5/BC7 tương thích | PNG, WebP, JPEG, TGA hoặc nguyên bản |
| QOI | Chữ ký qoif | RGBA, giữ alpha | PNG, WebP, JPEG, TGA hoặc nguyên bản |
| PCX | Đầu tệp, kích thước và bố cục kênh màu | Ảnh bảng màu hoặc RGB, gồm PCX nén RLE | PNG, WebP, JPEG, TGA hoặc nguyên bản |
| Chỉnh ảnh 2D | Ảnh tương thích trong thư viện | Bỏ nền màu nối mép, cắt viền trong suốt, đổi chiều rộng và cao bằng điểm ảnh gần nhất | PNG mới và JSON kích thước, vùng cắt, SHA-256 |
| Godot CTEX | Chữ ký GST2 | PNG/WebP nhúng, pixel 8-bit và BC1–BC5/BC7. Dùng mipmap lớn nhất | PNG, WebP, TGA, JPEG hoặc nguyên tệp CTEX |
| Sprite lưới đều | Người dùng nhập hàng, cột, viền từng mép, khoảng cách giữa các ô và chọn đoạn khung bằng số hoặc bấm trực tiếp trên lưới | FPS, timeline, từng khung, phát xuôi, ngược hoặc qua lại, lặp hoặc một lần. Lưu và nạp cấu hình theo từng ảnh. Xem trước và sửa từng động tác trong bộ Godot | PNG và JSON có pivot, alpha, khung bao, thời gian. SpriteFrames và AnimatedSprite2D cho Godot 4 hỗ trợ PNG riêng hoặc atlas nhiều trang với giới hạn kích thước tùy chọn |
| Atlas TexturePacker | JSON Hash hoặc Array, một hoặc nhiều trang liên kết, khung chữ nhật hoặc đa giác có thể xoay và cắt viền | Sheet lưới đã phục hồi với các khung được chọn sẵn | Sheet PNG, ánh xạ tên khung JSON, cùng các đầu ra của sprite lưới |
| Bộ sprite Bevy 0.19.1 | Bộ chuyển động từ sprite lưới đều, kể cả sheet dựng từ GLB/glTF | FPS và thứ tự khung đã xem trước | PNG, JSON vùng ảnh và module Rust phát sprite với điểm gốc ở giữa cạnh dưới |
| Atlas Game Asset Studio | Manifest Godot schema 3 hoặc 4 và các PNG của bộ atlas | Sheet và các clip được khôi phục theo thứ tự phát, FPS và chế độ lặp đã lưu | Sheet PNG, ánh xạ khung JSON và xuất lại bộ Godot |
| Sprite nhiều hướng từ GLB/glTF | Tư thế gốc hoặc một hay nhiều clip vị trí, xoay, tỷ lệ, morph target vị trí và skin tương thích | Sheet lưới 4/8/16/32 hướng, nền trong suốt dùng chung camera, với một động tác riêng cho mỗi clip và hướng. Có thể bù X/Z theo node gốc | PNG và JSON góc nhìn, thời gian, độ dời X/Z khi chọn node gốc. Các động tác có thể xuất chung sang Godot 4 |
| GLTF và GLB | Header, sau đó xác thực glTF 2.0 khi đọc | Phát clip, kiểm tra xương và metadata. Xem vật liệu và texture màu gốc PNG/JPEG | Tệp gốc và danh sách phụ thuộc. GLB tự chứa giữ nguyên dữ liệu |
| JSON | Nhận diện đầu tài liệu | Dạng văn bản đã định dạng | Nguyên bản |
| WAV, OGG, FLAC, MP3 | Chữ ký. Nhận MP3 không ID3 khi đuôi là .mp3 | Windows phát tối đa 20 giây đầu từ WAV PCM/ADPCM, OGG Vorbis hoặc Opus, FLAC và MP3 mono/stereo | WAV PCM 16-bit hoặc nguyên bản |
| Âm thanh Godot 4 | AudioStreamWAV/MP3 dạng RSRC hoặc RSCC nén Zstandard | PCM 8/16-bit và MP3 mono/stereo bên trong tài nguyên | WAV PCM 16-bit hoặc nguyên bản |
| Tài nguyên nhị phân Godot 4 | RSRC và RSCC Zstandard, format 4–6 | Lớp gốc, phiên bản, tối đa 96 mục nhúng và 96 đường dẫn phụ thuộc, kể cả PackedScene | Nguyên bản |
| Unity AudioClip Windows 2020.3–2022.3 | Class ID 83, dữ liệu trong .resS/.resource | WAV, MP3, FLAC, OGG tương thích và FSB5 phiên bản 1 dùng PCM 16-bit một luồng | WAV PCM 16-bit hoặc đối tượng gốc |
| Texture 2D Messiah | Chữ ký 02 02 02 01 | Mipmap ZSTD không mã hóa lớn nhất, RGBA8, L8, A8 và BC1–BC5/BC7 | PNG, WebP, TGA, JPEG hoặc nguyên tệp texture |
| Mesh tĩnh Messiah | Chữ ký .MESSIAH và subtype 8 | Một khối hình học, chỉ mục 16 bit, bản ghi subgrid 16–128 byte căn chỉnh 4 byte, trailer 52 byte; hỗ trợ P3F, N4B, C4B và tối đa hai T2F | GLB có subgrid, pháp tuyến, màu đỉnh, UV và tiếp tuyến T4H_B4H hợp lệ khi có; hoặc nguyên bản |
| Messiah MPKINFO v3 và MPK | Tìm chỉ mục cùng bộ, tách phần theo số và đặt tên bằng mã tệp | Xem tệp rời và mục nén ZZZ4 hoặc ZSTD có định dạng bên trong được hỗ trợ | Xuất nội dung đã giải nén hoặc lưu byte gốc của khối chưa đọc được |
| Valve VPK v1/v2 | Chữ ký, phiên bản, danh mục, dữ liệu nhúng hoặc phần đánh số | Tệp có định dạng app hỗ trợ, gồm texture VTF 2D | Từng tệp nguyên bản hoặc chuyển đổi ảnh, kiểm tra CRC-32 khi đọc hết mục |
| Quake PAK | Chữ ký PACK và danh mục không nén | Tệp có định dạng app hỗ trợ | Từng tệp nguyên bản hoặc chuyển đổi ảnh |
| Valve VTF 7.0–7.5 | Chữ ký VTF và kiểu pixel | Mipmap lớn nhất, khung đầu của ảnh 2D RGBA/BGRA/RGB/BGR hoặc DXT1/3/5 | PNG, WebP, TGA, JPEG hoặc nguyên bản |
| Godot PCK độc lập format 2–4 | Chữ ký, phiên bản Godot, số mục và tên nguồn res:// | Xem ảnh và GLB/glTF theo khả năng định dạng | Từng tệp nguyên bản hoặc chuyển định dạng ảnh đã hỗ trợ |
| UnityFS format 6–8 | Phiên bản Unity, phiên bản gói, số mục và đường dẫn | Xem ảnh và GLB/glTF khi gói chứa trực tiếp các tệp đó | Tệp nguyên bản, gồm SerializedFile, hoặc PNG/WebP nếu định dạng ảnh được hỗ trợ |
| Unity SerializedFile format 17–22 | Phiên bản Unity, nền tảng, Class ID, Path ID, kích thước và loại đối tượng | Thông tin đối tượng | Tệp cha nguyên bản hoặc từng đối tượng dạng .unityobj |
| Unity Texture2D Windows 2020.3–2022.3 | Đối tượng Class ID 28 trong SerializedFile, dữ liệu nhúng hoặc tệp .resS/.resource | Xem ảnh 2D và alpha | PNG, WebP, JPEG, TGA hoặc đối tượng gốc |
| Unity Mesh Windows 2020.3–2022.3 | Class ID 43, mesh dạng tam giác có đỉnh nhúng hoặc lưu ở .resS/.resource | Mô hình 3D và các điểm xương ở bind pose | GLB giữ vị trí, pháp tuyến, UV0, submesh và skin được hỗ trợ, hoặc .unityobj nguyên bản |
| Unity AnimationClip Legacy | Vị trí, xoay quaternion thường hoặc nén, Euler và tỷ lệ từ cùng SerializedFile, ghép theo đường dẫn xương | Phát trên mesh có skin | GLB kèm curve CUBICSPLINE hoặc quaternion LINEAR từ khóa nén hay Euler, hoặc .unityobj nguyên bản |
| Unity Generic StreamedClip, DenseClip và ConstantClip | Vị trí, xoay quaternion hoặc Euler ZXY, và tỷ lệ có binding Transform trùng CRC32 đường dẫn trong cùng SerializedFile | Phát trên mesh có skin | GLB giữ đoạn cubic, bước nhảy, mốc lấy mẫu và kênh cố định, hoặc .unityobj nguyên bản |
| Unreal UASSET và một số gói khác | Một số chữ ký, ghi rõ hạn chế | Chưa có bộ đọc | Gói nguyên bản |
| Nhân vật, quái, Boss, vũ khí, trang bị, hiệu ứng, bản đồ | Nhóm thủ công | Theo định dạng của tệp | Theo nhóm đã gán |

Chế độ xuất **Tự động** chọn PNG cho ảnh, GLB cho Mesh Unity và nguyên bản cho các loại khác. Khi bộ đọc không chuyển đổi được ảnh hoặc Mesh Unity, app thử lưu byte nguồn và báo lý do.

Giới hạn ảnh là 128 MiB đầu vào, 8.192 px mỗi chiều và 32 megapixel. ZIP bỏ qua liên kết tượng trưng, đường dẫn vượt gói, mục vượt 4 GiB hoặc tỷ lệ giải nén bất thường. Các gói lồng nhau được liệt kê như tệp. Phần xem 3D dựng tối đa 200.000 tam giác. OpenGL hiển thị vật liệu PBR metallic/roughness, normal map, texture phát sáng (emissive), màu đỉnh, UV, bộ lọc texture, bề mặt hai mặt, vật liệu unlit và các chế độ alpha OPAQUE/MASK/BLEND với sắp xếp trong suốt theo độ sâu tam giác. Có thể chuyển sang khung lưới. Bộ phát dùng LINEAR, STEP và CUBICSPLINE cho các kênh di chuyển, xoay, tỷ lệ và trọng số morph. App dùng tối đa 256 morph target mỗi primitive, áp dụng độ dời POSITION, NORMAL và TANGENT trước skin và giữ trọng số mặc định của node hoặc mesh. Texture PNG/JPEG có thể nằm trong GLB, data URI hoặc tệp tương đối trong thư mục, ZIP, PCK, UnityFS và gói PAK/VPK. Một texture tối đa 4.096 px mỗi chiều và 24 MiB khi nén. Kết quả xuất mô hình có texture hoặc buffer ngoài cần mang các tệp phụ theo đường dẫn tham chiếu.

Valve VPK và Quake PAK đọc tối đa 200.000 mục và 4 GiB mỗi mục. Danh mục và tên sau khi ghép của VPK có giới hạn 64 MiB. VPK chưa đọc biến thể Respawn hoặc giải mã VTex của Source 2. VTF chưa hiển thị cubemap và texture 3D.

PCK đọc tối đa 200.000 mục, 64 MiB danh mục, 4.096 byte đường dẫn và 4 GiB mỗi tệp. App kiểm tra MD5 của từng mục khi có trong danh mục và đọc hết tệp. PCK nhúng trong EXE, gói sparse, dữ liệu mã hóa và bản vá delta chưa hỗ trợ. CTEX dạng Basis Universal, ETC, ASTC, BC6/HDR và các kiểu pixel khác chưa giải mã. CTEX chưa hỗ trợ và tệp Godot như RES, SCN có thể lưu ở dạng gốc. glTF dùng texture hoặc buffer rời cần các tệp đó theo đường dẫn tham chiếu khi mang ra ngoài gói.

UnityFS hỗ trợ gói độc lập với danh mục kết hợp, lưu thô hoặc nén LZ4/LZ4HC. Giới hạn 16 MiB cho danh mục, 64 MiB cho mỗi khối và 200.000 mục hoặc khối. UnityFS nén LZMA và gói mã hóa chưa hỗ trợ. SerializedFile được giới hạn ở 32 MiB metadata và tối đa 200.000 mục mỗi bảng. Dữ liệu .unityobj giữ nguyên byte của đối tượng và có thể cần thêm tài nguyên tham chiếu. Chưa hỗ trợ định dạng SerializedFile ngoài 17–22.

Texture2D hỗ trợ Alpha8, R8, RGB24, RGBA32, ARGB32, BGRA32, RGB565, DXT1/BC1, DXT5/BC3 và BC4/BC5/BC7. App dùng mipmap lớn nhất và giữ alpha khi xuất PNG/WebP/TGA. Giới hạn 128 MiB cho dữ liệu đọc và 32 megapixel. Chưa hỗ trợ ASTC, ETC, Crunch, HDR, texture đã bỏ mipmap lớn, big-endian hoặc platform blob.

Unity Mesh hỗ trợ chỉ mục 16/32 bit, nhiều submesh có baseVertex và kênh tọa độ Float32/Float16. Giới hạn một triệu đỉnh, ba triệu chỉ mục và 128 MiB dữ liệu đọc từ tệp đi kèm. Tệp đi kèm phải nằm trong cùng UnityFS hoặc theo đường dẫn tương đối bên dưới thư mục của .assets rời. Skin hỗ trợ tối đa 4.096 xương với bốn ảnh hưởng mỗi đỉnh, trọng số Float32/Float16 hoặc UNorm8/UNorm16 và ma trận bind có thể tách thành dịch chuyển, xoay và tỷ lệ. Tên và quan hệ xương được lấy từ SkinnedMeshRenderer, Transform và GameObject trong cùng SerializedFile khi xác định được một cây xương duy nhất. App giữ xương cha gần nhất có trong skin, gộp Transform trung gian và tính lại biến đổi cục bộ từ bind pose. Giới hạn 512 renderer và 64 MiB dữ liệu đối tượng cảnh mỗi lần tìm. Khi thiếu tham chiếu hợp lệ, app xuất xương với tên tự động ở bind pose. Với Unity 2022.3, app chuyển màu cơ bản và nhúng một PNG khi SkinnedMeshRenderer (hoặc MeshRenderer tĩnh ghép qua MeshFilter), Material và Texture2D cùng SerializedFile. Tỷ lệ và độ lệch UV được lưu trực tiếp trong UV0 riêng của từng submesh. Các submesh có cùng biến đổi dùng chung UV0. Giới hạn 64 MiB UV0 bổ sung mỗi mesh. GLB giữ chế độ lấy mẫu Repeat, Clamp và Mirror của Texture2D trên từng trục U/V. MirrorOnce và các giá trị khác dùng Repeat trên trục tương ứng. Chưa hỗ trợ shader tùy chỉnh, alpha mode, tham chiếu qua SerializedFile khác, mesh nén, số ảnh hưởng biến thiên hoặc blend shape.

Hàng đợi lưu các lượt quét, nhập, xuất, dựng sprite và tính checksum vào SQLite. App chạy từng lượt theo thứ tự thêm, cho phép bỏ lượt chờ và mở thư mục đích của 16 kết quả gần nhất.

Mục **Cài đặt** tạo và khôi phục bản sao SQLite. App kiểm tra bản sao trước khi áp dụng, tạo bản dự phòng của thư viện hiện tại và nạp lại danh mục, cài đặt, cấu hình sprite và hàng đợi sau khi hoàn tất.

Mục **Game đã cài** trên Windows đọc thư viện Steam và manifest Epic Games. Có thể tìm theo tên hoặc launcher, chọn từng thư mục đưa vào hàng đợi quét và lọc kết quả theo game.

Mục **Cài đặt** kiểm tra bản phát hành ổn định trên GitHub, tải MSI hoặc ZIP và đối chiếu dung lượng cùng SHA-256. **Cài cập nhật** sao lưu SQLite, kiểm tra lại MSI và mở Windows Installer. Bộ cài tạo lối mở trong Start Menu và giữ dữ liệu thư viện riêng. Mục **Cài đặt** cũng hỗ trợ cấu hình đường dẫn **XCE CLI** cài riêng trên máy để tạo mẫu nhân vật GLB (`real-female`, `real-male`, `male`, `creature`, 20–256 xương) qua hàng đợi nền và tự nạp kết quả vào thư viện.

Các phần còn thiếu gồm bộ đọc Unreal, tái tạo cây node và thuộc tính của cảnh PackedScene và các codec Unity AudioClip đóng gói bởi FMOD ngoài PCM 16-bit.

Quét thông minh giữ gói đã nhận diện và ứng viên theo đuôi PAK, UCAS, UTOC, BND, BHD, BDT, CPK, ARC, WAD chưa xác minh. Ứng viên chỉ có thể lưu nguyên bản, không bảo đảm đọc nội dung.
