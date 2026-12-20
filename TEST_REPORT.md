# Kiểm thử 0.19.0

- Trình sửa dùng Three.js, Chromium headless, Linux x86_64. Kiểm tra WebGL với An 0.3 từ dự án Game-Demo, không đưa model vào kho. Hiển thị 96.748 tam giác, 80 xương, hai clip. Một lượt tự động giới hạn 25 giây hết thời gian chờ tải xuống. Lượt đầy đủ xuất được ZIP bốn clip. Lượt kiểm tra xử lý dữ liệu tạm dừng vẽ nền để thử thêm clip gió.
- ZIP thử thứ hai đọc lại được hero.glb, manifest.json, README.txt. Giữ tên mixamorig:LeftHand, mixamorig:RightHand, 80 xương, Idle_Rig và Walk_Rig. Có thêm clip chuyển xoay cùng rig, clip phối và clip morph gió. Tệp xuất nạp được trong bản sao trình xem An bằng Babylon.js, thử Đi bộ và quan sát ảnh kết quả.
- Thử GLB tam giác tự tạo làm phụ kiện và công trình. Đọc lại scene.glb, kiểm tra manifest đặt cờ ở RightHand và vật thể ở [3, 0, 0]. Đã thử gộp đỉnh, 54.128 xuống 54.112 trên lưới xử lý. Không đo khả năng tăng tốc FPS.
- Ba bài kiểm thử Node đạt, gồm bù xoay tư thế gốc, bỏ qua tên xương trùng và phối quaternion. Chưa thử rig khác thực tế, thiết bị cảm ứng, MSI và trình duyệt mặc định Windows.
- Rust Linux 1.100.1 · cargo fmt --all -- --check, cargo clippy --workspace --all-targets --locked -- -D warnings và cargo test --workspace --locked đạt. Tổng 127 bài Rust.

# Kiểm thử v0.18.68 (Linux x86_64)

- `cargo fmt`, `cargo clippy --workspace --all-targets --locked -- -D warnings` (0 cảnh báo) và `cargo test --workspace --locked`: 126 bài kiểm thử đạt (36 unit lib, 14 unit main, 1 godot_resource, 69 pipeline, 1 qoi, 5 stored_archive).
- Bổ sung cổng gọi công cụ ngoài XCE CLI (`src/jobs/xce.rs`, `Job::ProduceXce`, cấu hình `xce_cli` và tạo nhân vật trong Cài đặt `src/studio.rs`) kèm 3 bài kiểm thử (`builds_xce_cli_args_and_omits_rig_bones_for_creature`, `finds_glb_from_stdout_json_within_target_only`, `produce_xce_runs_cli_imports_glb_and_reports_errors`).
- Bao gồm toàn bộ thay đổi đã qua CI Windows x64 ở PR #27 (nâng giới hạn 200.000 tam giác, PBR/normal/morph 3D, `MeshRenderer` tĩnh Unity, tệp phụ glTF PAK/VPK, `KTXorientation` KTX 1; [Lượt CI PR #27](https://github.com/Zinit-mid/TruTienDemo/actions/runs/50451504565)).
- Windows x64 CI cho `v0.18.68` (gồm cổng XCE CLI): đã qua `Format`, `Lint`, `Tests`, `Build and checksum`, `Build and test MSI` và smoke test mở app Windows với sprite mẫu. [Lượt CI Windows x64 v0.18.68](https://github.com/Zinit-mid/TruTienDemo/actions/runs/50465006700).

# Kiểm thử v0.18.67 (Linux x86_64)

- `cargo fmt`, `cargo clippy --workspace --all-targets --locked -- -D warnings` (0 cảnh báo) và `cargo test --workspace --locked`: 118 bài kiểm thử đạt (thêm `source::pck::tests::opens_embedded_pck_with_relative_base_in_exe`).

# Kiểm thử v0.18.65 – v0.18.66 (Linux x86_64)

- `cargo fmt`, `cargo clippy --workspace --all-targets --locked -- -D warnings` (0 cảnh báo) và `cargo test --workspace --locked`: 117 bài kiểm thử đạt (28 unit lib, 14 unit main, 1 godot_resource, 69 pipeline, 1 qoi, 4 stored_archive).
- Bổ sung bộ giải mã Kingsoft `SPR` (`SPR\0`, bảng màu 24-bit, RLE alpha, tự ghép sprite sheet nhiều hướng/khung hình) kèm thông số lưới trong Xem trước, lọc bỏ `__MACOSX`/`._*` và phân loại tự động gói `PACK INDEX16`.

# Kiểm thử sau v0.18.62 (Linux x86_64)

- `cargo fmt`, `cargo clippy --workspace --all-targets --locked -- -D warnings` (0 cảnh báo) và `cargo test --workspace --locked`: 114 bài kiểm thử đạt (25 unit lib, 14 unit main, 1 godot_resource, 69 pipeline, 1 qoi, 4 stored_archive).
- Bổ sung giải nén UCL NRV2B (`0x20` / `0x01`) cho `PACK INDEX16` với kiểm tra kích thước đầu ra, giới hạn bộ nhớ 64 MiB, giữ tương thích ngược JSON SQLite cũ (`stored_size`/`compression` mặc định `None`), bỏ qua an toàn cờ chưa xác minh (`0x10`). Chưa nghiệm thu trên `setting.pak` thật hoặc máy Windows thật.
- Bổ sung ca tích hợp end-to-end `messiah_mpk_standard_zstd_end_to_end_image_and_mesh` cho khung Zstandard chuẩn (`28 b5 2f fd`) chứa PNG và mesh tĩnh Messiah (quét, xem trước, xuất nguyên bản, đối chiếu byte và hash SQLite theo batch, giữ nguyên khung bị cắt ngắn).
- Sửa `catalog::backup` dùng `strip_prefix(".backup-")` thay vì cắt chuỗi `[8..]` và gom cập nhật hash theo transaction trong `jobs::export`.

# Kiểm thử v0.18.58

- Fixture KTX2 R8/RG8, lật ngang và metadata lỗi. CI lần đầu dừng ở Rustfmt; đã sửa định dạng và chạy lại.

# Kiểm thử v0.18.57

- Fixture KTX2 Zstandard tự tạo đối chiếu RGBA và kích thước khai báo sai. Windows x64 qua format, Clippy, tests, build, MSI, smoke test và phát hành. [CI](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47609755299).

# Kiểm thử v0.18.56

- Fixture KTX2 tự tạo đối chiếu RGBA, BGR, BC1, offset sai, dữ liệu thiếu và supercompression chưa hỗ trợ. CI riêng bị hủy khi cập nhật 0.18.57; ca kiểm thử được giữ và chạy ở 0.18.57.

# Kiểm thử v0.18.55

- Fixture KTX 1 tự tạo: RGBA, RGB có đệm hàng, BC1, dữ liệu thiếu và texture 3D không hỗ trợ. Windows x64 đã qua format, Clippy, tests, build, kiểm thử MSI và smoke test; phát hành thành công. [CI](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47603601778).

# Kiểm thử v0.18.54

- Thêm fixture QOI tự tạo cho mọi loại chunk, alpha, dữ liệu thiếu, vượt kích thước và thừa pixel. Windows x64: 100 bài kiểm thử đạt, MSI và ZIP đã phát hành. [CI](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47586077707).

# Kiểm thử v0.18.53

- Windows x64: format, Clippy và 98 bài kiểm thử đều đạt. Build release, checksum SHA-256, kiểm thử MSI và chạy ứng dụng với sprite mẫu đều thành công. MSI và ZIP đã phát hành tại v0.18.53. [Lượt CI](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47580542031).
- Ca quét thư mục hỗn hợp xác minh giữ gói nhận diện và ứng viên chưa xác minh, phân biệt PAK không rõ định dạng với Quake PAK.

- Ba ca tích hợp dùng fixture tự tạo để đối chiếu byte mục Quake PAK, VPK v1 nhúng, VPK v2 nhiều phần và pixel VTF xuất PNG.
- Ca sai dữ liệu kiểm tra mục vượt vùng, đường dẫn đi lên, thiếu phần, CRC-32 sai, nguồn bị đổi và offset VTF không hợp lệ.
- Chưa nghiệm thu trên thư viện game thương mại.

## Kết quả v0.18.52

- Ca giao diện xuất cùng bộ clip sang Godot và Bevy, đối chiếu FPS, thứ tự khung, chế độ lặp, vùng ảnh và từng pixel PNG theo nguồn.
- Bevy 0.19.1 headless biên dịch module từ đầu ra, đọc PNG qua `AssetServer` và xác minh alpha, điểm gốc, vùng có viền và khoảng đệm, tên tiếng Việt có dấu ngoặc kép, clip lặp ở 8 FPS và clip dừng ở khung cuối.

## Kết quả v0.18.51

- Linux x86_64 đã qua format, Clippy và 93 bài kiểm thử, gồm ca Godot 4.7.2 headless.
- Kiểm thử bản sao SQLite đối chiếu dữ liệu khi thư viện gốc vẫn đang mở, thử thiếu thư viện, đường dẫn sao lưu bị chiếm và MSI bị đổi byte.

## Kết quả v0.18.50

- Linux x86_64 đã qua format, Clippy và 92 bài kiểm thử, gồm ca Godot 4.7.2 headless.
- Ca giao diện chặn xóa màu cùng sắc bị bao kín trong nhân vật, giữ alpha của pixel bán trong suốt và đối chiếu từng pixel sau khi cắt 7 × 7 xuống 3 × 3 rồi đổi thành 6 × 6. PNG mới tự mở trong thư viện. Byte nguồn và vùng cắt trên manifest được đối chiếu.
- Quy trình Windows dựng một MSI thử riêng với lỗi sau bước gỡ bản cũ. Test kiểm tra đúng lỗi đã gây, phiên bản và checksum chương trình sau khôi phục, lối mở Start Menu và tệp thư viện mẫu. MSI phát hành được dựng riêng bằng cấu hình bình thường.

- Log Windows xác nhận bộ cài khôi phục bản 0.18.50, đích lối mở và tệp thư viện mẫu rồi nâng cấp thành công trong lần thử kế tiếp. [Lượt chạy Windows](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47538022757)

## Kết quả v0.18.49

- Linux x86_64 đã qua format, Clippy và 91 bài kiểm thử, gồm ca Godot 4.7.2 headless.
- PCX bảng màu trong ZIP và PCX RGB rời cho đúng màu, kích thước và alpha đầu ra. PNG xuất lại khớp từng pixel. Ảnh PCX thiếu dòng bị từ chối dù vẫn có bảng màu.
- Ảnh thu nhỏ được tạo ở luồng nền. Mẫu 180 × 90 px thu còn 72 × 36 px.
- Kiểm thử giao diện chọn 16 và 32 hướng, kiểm tra mỗi góc và khoảng chỉ số khung trong manifest, giữ chế độ phát một lần. Các ca 4/8 hướng tiếp tục dùng tên và kiểu số góc trước đây.

## Kết quả v0.18.48

- Linux x86_64 đã qua format, Clippy và 88 bài kiểm thử, gồm ca Godot 4.7.2 headless.
- Tác vụ RAR4 và RAR5 giải nén kho có dữ liệu thực sự được nén, giữ nguyên byte PNG, tệp `.pak` mẫu và kho nguồn. App lọc đúng thư mục kết quả, xóa từ khóa cũ và hiện ảnh trong khung xem trước.
- Bộ kiểm tra tên mục từ chối đường dẫn tuyệt đối, dấu đi lên thư mục cha, luồng tệp NTFS và tên thiết bị dành riêng của Windows.

## Kết quả v0.18.47

- Linux x86_64 đã qua format, Clippy và 86 bài kiểm thử, gồm nạp cảnh sprite bằng Godot 4.7.2 headless.
- Windows đã mở bộ cài ở giao diện đầy đủ, bấm Browse, chọn thư mục có dấu cách rồi bấm Install và Finish. Kiểm tra cả cài mới và chuyển bản 0.18.46 đã phát hành từ thư mục mặc định sang thư mục tự chọn.
- Ca nâng cấp ở chế độ của nút Cài cập nhật đã giữ thư mục đã lưu, kiểm tra đích của lối mở Start Menu và giữ tệp mẫu của thư viện qua cả nâng cấp lẫn gỡ cài đặt. Xem [lượt chạy trên Windows](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47531496710).

## Kết quả v0.18.46

- Linux x86_64 đã qua format, Clippy và 86 bài kiểm thử, gồm nạp cảnh sprite bằng Godot 4.7.2 headless.
- Godot 4.7.2 tạo cảnh PackedScene nhúng QuadMesh, tham chiếu một tệp âm thanh và lưu cả RSRC lẫn RSCC. App đọc đúng danh sách, kiểm tra bản trong PCK và giữ nguyên byte của tệp cảnh.
- Ca âm thanh đối chiếu từng byte của 13.000 byte PCM từ tệp nén nhiều khối, kể cả trong PCK. Ca RSCC tổng hợp kiểm tra khối cuối rỗng, bảng khối sai, tệp thiếu phần đuôi và hủy tác vụ.

## Kết quả v0.18.45

- Linux x86_64 đã qua format, Clippy và 84 bài kiểm thử, gồm nạp cảnh sprite bằng Godot 4.7.2 headless.
- Quy trình Windows dùng `dumpbin` kiểm tra bản phát hành không nạp C runtime động và tiếp tục thử cài, nâng cấp và gỡ MSI.

## Kết quả v0.18.44

- Linux x86_64 đã qua format, Clippy và 84 bài kiểm thử, gồm nạp cảnh sprite bằng Godot 4.7.2 headless.
- Ca GLB dùng hai morph target, hai node dùng chung mesh và cả ba kiểu nội suy. Đối chiếu tọa độ khi node ghi đè trọng số mesh, sau đó dựng PNG và xác nhận hình thay đổi giữa hai khung của cùng clip.
- Quy trình Windows kiểm tra SHA-256 của bộ cài 0.18.42 trên GitHub trước khi cài, rồi xác minh nâng cấp, lối mở Start Menu, tệp dữ liệu và gỡ cài đặt.

## Kết quả v0.18.43

- Linux x86_64 đã chạy 83 bài kiểm thử, gồm nạp cảnh sprite bằng Godot 4.7.2 headless.
- Mẫu Opus stereo 48 kHz tạo bằng FFmpeg giải mã đúng 48.144 khung và có tín hiệu. Ca kiểm thử mono/stereo kiểm tra số mẫu bị bỏ đầu luồng và điểm kết thúc.
- Godot 4.7.2 tạo tài nguyên AudioStreamWAV và AudioStreamMP3 nhị phân. WAV xuất ra khớp từng byte PCM nguồn, MP3 giữ đúng tần số lấy mẫu và số kênh.
- Ca Unity tự tạo AudioClip và tệp luồng FSB5 PCM16 kiểm tra offset, thứ tự mẫu stereo, giữ nguyên nguồn và từ chối codec FSB chưa hỗ trợ.

## Kết quả v0.18.42

- Linux x86_64 đã qua format, Clippy và 80 bài kiểm thử, gồm nạp cảnh sprite bằng Godot 4.7.2 headless.
- Ca cập nhật chọn đúng MSI hoặc ZIP theo thông tin phát hành và kiểm tra lại SHA-256 của MSI trước khi mở Windows Installer. Ca làm sai nội dung sau khi tải bị từ chối.
- Quy trình Windows cài bản MSI mẫu, nâng cấp lên gói phát hành rồi gỡ bằng Windows Installer. Các bước đối chiếu phiên bản, tệp thực thi, lối mở Start Menu và tệp dữ liệu thử.

## Kết quả v0.18.41

- Linux x86_64 đã qua format, Clippy và 79 bài kiểm thử, gồm nạp cảnh sprite bằng Godot 4.7.2 headless.
- Ca cập nhật kiểm tra thứ tự phiên bản, bỏ bản thử nghiệm, chọn đúng gói Windows x64 và từ chối chuyển hướng ngoài GitHub, tải thiếu, dung lượng sai và SHA-256 sai. Ca lưu gói cũng kiểm tra tệp hiện có giữ nguyên nếu nội dung khác.
- Luồng cập nhật đã thử với GitHub thật. Bản 0.18.39 nhận được bản 0.18.40, bản 0.18.40 báo đã mới nhất và gói tải về khớp SHA-256 của phát hành.

## Kết quả v0.18.40

- Linux x86_64 đã qua format, Clippy và 76 bài kiểm thử, gồm nạp cảnh sprite bằng Godot 4.7.2 headless.
- Ca Steam kiểm tra thư viện chính, thư viện phụ, VDF kiểu cũ, tên tiếng Việt và bỏ qua game tải dở, thư mục đã dời hoặc đường dẫn lỗi. Ca Epic kiểm tra manifest JSON có BOM, bỏ bản tải dở và DLC, gộp mục trùng thư mục.
- Ca giao diện chuyển thư mục game đã chọn vào hàng đợi, chạy đúng phạm vi và lọc danh mục theo thư mục đó.

## Kết quả v0.18.39

- Linux x86_64 đã qua format, Clippy và 73 bài kiểm thử, gồm nạp cảnh sprite bằng Godot 4.7.2 headless.
- Ca khôi phục nạp lại danh mục, mục yêu thích, nhóm tài nguyên, cài đặt, cấu hình sprite và hàng đợi trong cùng cửa sổ. Đã đối chiếu byte của tệp sao lưu và dùng bản dự phòng tự tạo để quay lại thư viện trước đó.
- Ca tương thích khôi phục bản sao chỉ có danh mục và trạng thái, tạo lại bảng hàng đợi còn thiếu và từ chối SQLite hỏng, tệp của ứng dụng khác, cơ sở dữ liệu đang mở hoặc bản sao có cấu trúc không hợp lệ.

## Kết quả v0.18.38

- Linux x86_64 đã qua format, Clippy và 71 bài kiểm thử, gồm nạp cảnh sprite bằng Godot 4.7.2 headless.
- Ca hàng đợi thêm nhiều lượt xuất trong lúc một lượt đang chạy, tạm dừng, mở lại thư viện, bỏ một lượt và kiểm tra thứ tự của các tệp xuất cùng lịch sử. Ca khôi phục đọc một tác vụ dang dở theo cấu trúc SQLite của bản trước, thử chạy lại rồi bỏ tác vụ lỗi và xác nhận lượt sau vẫn chạy.
- Ca ghi đồng thời giữ giao dịch thêm vào hàng đợi chưa hoàn tất trong lúc luồng nền mở thư viện. Sau khi giao dịch hoàn tất, luồng nền tiếp tục và đọc được lượt vừa thêm.

## Kết quả v0.18.37

- Linux x86_64 đã qua kiểm tra format, Clippy và 68 bài kiểm thử, có nạp cảnh sprite trong Godot 4.7.2 headless. Ca âm thanh đối chiếu thứ tự mẫu stereo khi đổi WAV 8-bit sang 16-bit từ ZIP, giữ nguyên byte ở chế độ Nguyên bản và từ chối WAV bị cắt ngắn. Phần nghe thử dừng giải mã ở 20 giây, trong khi đường xuất đọc đủ 21 giây của mẫu.
- Kiểm tra bổ sung với tín hiệu 440 Hz tự tạo ở 44.100 Hz xác nhận đọc WAV, MP3 không ID3, FLAC và OGG Vorbis. FLAC giải mã về đúng PCM nguồn. OGG Opus báo định dạng chưa được hỗ trợ.

## Kết quả v0.18.36

- Linux x86_64 đã qua format, Clippy và 66 bài kiểm thử. Ca atlas đa giác nhập cùng bộ khung cắt viền, xoay và có alpha qua JSON Hash và Array. Kiểm tra từng pixel đầu ra, vùng ngoài đa giác và các lỗi chỉ số tam giác, tam giác suy biến, tọa độ UV ngoài ảnh.
- Các ca giao diện vẫn xuất được bộ sprite sang Godot. Godot 4.7.2 headless đã nạp cảnh xuất và kiểm tra số khung, kích thước, gốc sprite, FPS cùng chế độ lặp.

## Kết quả v0.18.35

- Linux x86_64 đã qua format, Clippy và 65 bài kiểm thử. Ca nhập atlas kiểm tra pixel RGBA của các trang, thứ tự phát ngược và qua lại, FPS, chế độ lặp, từ chối PNG sai SHA-256 và đường dẫn trang ngoài thư mục.
- Ca TexturePacker dùng hai trang JSON với liên kết vòng và khung xoay có alpha. Ca giao diện nhập lại bộ Godot ba trang và xuất lại cả tám clip. Godot 4.7.2 headless đã mở cảnh xuất lại và đối chiếu kích thước, vị trí gốc, FPS, số khung và chế độ lặp.

## Kết quả v0.18.34

- Linux x86_64 đã qua format, Clippy và 64 bài kiểm thử. Kiểm tra hai trang 512 px, màu và alpha của từng vùng, hoạt ảnh dùng khung từ nhiều trang, kết quả xuất lặp, từ chối khung quá lớn và xuất atlas một trang.
- Ca giao diện egui chọn giới hạn 512 px và xuất 36 khung 128 px thành ba trang. Godot 4.7.2 headless đã mở một cảnh và đối chiếu những khung thuộc hai trang của cùng một clip.

## Kết quả v0.18.33

- Linux x86_64 đã qua format, Clippy và 63 bài kiểm thử. Ca atlas kiểm tra xuất lặp, PNG có alpha, lưới có viền và khoảng cách, bỏ các khung ngoài đoạn, dùng chung khung và giữ thứ tự phát ngược hoặc qua lại. Tác vụ cũ tiếp tục dùng các PNG riêng.
- Ca giao diện egui bật atlas và xuất nhiều hướng từ hai clip GLB. Godot 4.7.2 headless đã mở cảnh xuất, xác nhận các clip trỏ về cùng PNG qua AtlasTexture và kiểm tra kích thước, thứ tự khung, FPS, vòng lặp cùng gốc sprite.

## Kết quả v0.18.32

- Linux x86_64 đã qua format, Clippy và 62 bài kiểm thử. Fixture di chuyển cả X, Y và Z xác nhận tâm ngang được giữ, chiều cao vẫn thay đổi và JSON giữ đúng độ dời X/Z. Kiểm tra thử cả chế độ một clip, nhiều clip và node không hợp lệ.
- Ca giao diện egui chọn node gốc, dựng sprite rồi xuất bộ Godot. Godot 4.7.2 headless đã nạp cảnh, phát đúng số khung và đối chiếu vị trí ngang của sprite ở khung đầu và cuối.

## Kết quả v0.18.31

- Linux x86_64 đã qua format, Clippy và 60 bài kiểm thử. Hai clip cùng tên được tách tên xuất, các tư thế giống nhau cho PNG giống từng pixel và danh sách lặp giữ đúng mốc cuối. Kiểm tra đọc tác vụ một clip cũ, từ chối clip trùng và giới hạn tổng số khung.
- Ca giao diện egui bật hai clip, tắt lặp riêng một clip rồi xuất cả bộ. Godot 4.7.2 headless đã đọc một cảnh có các động tác của cả hai clip, với số khung, FPS, lặp và kích thước đúng.

## Kết quả v0.18.30

- Linux x86_64 đã qua format, Clippy và 59 bài kiểm thử. Kiểm tra che khuất theo chiều sâu, nền trong suốt và màu texture của fixture. Xuất clip xương 8 hướng giữ mốc lấy mẫu, tư thế cuối và dải frame cho từng hướng.
- Ca giao diện egui bấm dựng 4 hướng, tự mở sheet và xuất cả bộ. Godot 4.7.2 headless đã mở cảnh, phát động tác, đối chiếu số khung, FPS, chế độ lặp, kích thước và gốc sprite.

## Kết quả v0.18.29

- Linux x86_64 đã qua format, Clippy và 56 bài kiểm thử. Fixture JSON Hash và Array kiểm tra hai cách lưu kích thước khung xoay, vị trí pixel sau phục hồi, alpha, thứ tự, dữ liệu lỗi, ảnh nguồn giữ nguyên và lần chạy lại giữ cấu hình đã chỉnh.
- Ca giao diện egui nhập atlas, tự mở sheet, xuất PNG và cảnh Godot. Godot 4.7.2 headless đã nạp cảnh này, phát clip và kiểm tra màu, alpha cùng gốc sprite.

## Kết quả v0.18.28

- Linux x86_64 đã qua format, Clippy và 54 bài kiểm thử. Kiểm tra nạp cấu hình cũ, thứ tự PNG khi phát ngược và các đoạn một, hai hoặc ba khung ở chế độ qua lại.
- Ca giao diện egui chọn thứ tự phát từ danh sách, lưu cấu hình, xuất bộ và mở lại thư viện. Godot 4.7.2 headless đã nạp cảnh xuất và xác nhận thứ tự phát ngược, lượt qua lại phát một lần và các vị trí dùng chung PNG.

## Kết quả v0.18.27

- Linux x86_64 đã qua format, Clippy và 53 bài kiểm thử. Ca giao diện egui mô phỏng mở và quét PNG, chỉnh tốc độ động tác, lưu cấu hình, xuất cả bộ rồi mở lại thư viện để kiểm tra cấu hình đã lưu.
- Godot 4.7.2 headless đã nạp cảnh xuất từ ca giao diện. Kiểm tra hai clip, số khung, tốc độ, chế độ lặp, texture dùng chung, gốc sprite ở giữa mép dưới và phát clip có tên tiếng Việt.
- Đã kiểm thử mở EXE Windows với ảnh mẫu bằng OpenGL phần mềm trên máy ảo và phát hành gói portable. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47392229473).

## Kết quả v0.18.26

- Windows x64 qua format, Clippy và 52 bài kiểm thử tích hợp. Ca hồi quy kiểm tra dùng lại tên hiện có, từ chối tên trùng, giữ vị trí trong bộ và khôi phục bản nháp khi hủy sửa.
- GitHub Actions Windows đã qua format, Clippy, kiểm thử, biên dịch và đóng gói. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47331405496).

## Kết quả v0.18.25

- Windows x64 đã qua format, Clippy và 51 bài kiểm thử tích hợp. Ca hồi quy quét mọi pixel trong sheet mẫu có viền bất đối xứng, khoảng đệm trên cả hai trục và mép ngoài. Có kiểm tra lưới một ô với khoảng cách lớn.
- Kiểm tra egui mô phỏng trên Windows cho thấy hai ô hợp lệ trả về đúng chỉ số, còn cú bấm vào khoảng đệm không trả về khung. Chưa thử bằng chuột trên cửa sổ ứng dụng.
- GitHub Actions Windows qua format, Clippy, 51 bài kiểm thử, biên dịch và đóng gói. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47329269641).

## Kết quả v0.18.24

- Windows x64 đã qua format, Clippy và 50 bài kiểm thử tích hợp. Kiểm tra lưu riêng cấu hình cho hai ảnh, đóng/mở lại SQLite, phát hiện kích thước nguồn thay đổi và từ chối đoạn khung lỗi mà vẫn giữ cấu hình đã lưu.
- Kiểm tra bổ sung với Studio và egui mô phỏng trên Windows. Chọn ảnh, chờ xem trước tải xong, xác nhận tự nạp lưới và danh sách động tác, thay FPS rồi nạp lại thủ công. Kiểm tra lưu thiết lập mới và đọc lại sau khi mở thư viện. Chưa thử bằng thao tác chuột trên cửa sổ ứng dụng.
- GitHub Actions Windows đã qua format, Clippy, 50 bài kiểm thử, biên dịch và đóng gói. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47327168058).

## Kết quả v0.18.23

- Windows x64 đã qua format, Clippy và 49 bài kiểm thử tích hợp. Kiểm tra viền bất đối xứng, khoảng đệm cả hai trục, kích thước sai, độ trong suốt, tọa độ nguồn và Job từ bản cũ dùng mặc định bằng 0. Cả xuất một clip và xuất bộ Godot đều bỏ đúng viền và khoảng đệm.
- Godot 4.7.2 headless trên Windows mở cảnh từ bộ cắt có viền. Hai khung trích từ hai hàng đúng kích thước 3 × 4, màu và alpha. Gốc sprite ở giữa mép dưới. Chưa thử thao tác qua giao diện Game Asset Studio.
- GitHub Actions Windows đã qua format, Clippy, 49 bài kiểm thử, biên dịch và đóng gói. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47325136609).

## Kết quả v0.18.22

- Windows x64 đã qua format, Clippy và 48 bài kiểm thử. Ca hồi quy kiểm tra hai chuyển động dùng chung khung, thứ tự khung, alpha, FPS, chế độ lặp, tên trùng và chạy lại với cùng thư mục đích. Đặt thư mục tạm của bộ kiểm thử trong workspace để môi trường cục bộ cho phép đổi tên tệp nguyên tử.
- Godot 4.7.2 headless trên Windows mở cảnh do tác vụ xuất tạo, chuyển từ idle sang attack, kiểm tra FPS, vòng lặp, gốc sprite, alpha và hai clip dùng cùng texture. Chưa kiểm tra thao tác giao diện Game Asset Studio trên Windows.
- GitHub Actions Windows đã qua format, Clippy, 48 bài kiểm thử, biên dịch và đóng gói. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47323340882).

## Kết quả v0.18.21

- Linux x86_64 đã qua format, Clippy và 47 bài kiểm thử tích hợp. Fixture tách khung 3–4 qua hai hàng, đối chiếu PNG, alpha, số thứ tự khung nguồn và thời gian. Chạy lại cùng đầu ra kiểm tra tính nhất quán. Tác vụ sprite trước phiên bản này vẫn mở được và dùng toàn bộ lưới.
- Godot 4.7.2 chạy headless đã nhập cảnh AnimatedSprite2D do tác vụ xuất sprite tạo. Kiểm tra tên tiếng Việt có dấu ngoặc kép, thứ tự và alpha hai khung, 8 FPS, chế độ phát một lần, gốc ở giữa mép dưới và gọi play().
- Đã biên dịch chéo, kiểm tra CRC và SHA-256 của gói portable Windows x64. GitHub Actions Windows đã qua format, Clippy, 47 bài kiểm thử, biên dịch và đóng gói. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47319623400).
- Chưa xác nhận thao tác giao diện trực tiếp trên Windows. Môi trường kiểm thử cục bộ chặn việc chạy lệnh smoke test.

## Kết quả v0.18.20

- Linux x86_64 đã qua format, Clippy và 46 bài kiểm thử tích hợp. Ca hồi quy kiểm tra chuyển một nhật ký quét kiểu cũ sang bản lưu riêng, giữ bản đó sau hai lần xuất, xóa tác vụ chờ khi hoàn tất, tải lại sau khi mở SQLite và thay bằng lượt quét mới.
- Trên giao diện Linux, xuất tuần tự hai bộ MPK bằng Lần quét MPK gần nhất mà không chạy lại lượt quét. Mỗi thư mục chứa đúng một GLB và hai PNG của bộ tương ứng. Sau khi mở lại ứng dụng, hai bộ và nút xuất vẫn hiện trong nhật ký đã lưu. Bộ chọn thư mục được mô phỏng.
- Kiểm tra CRC và SHA-256 của ZIP portable Windows x64 thành công. GitHub Actions Windows đã qua format, Clippy, 46 bài kiểm thử, biên dịch và đóng gói. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47306904808).
- Chưa thử giao diện trực tiếp trên Windows hoặc dùng bản cài Where Winds Meet thực tế.

## Kết quả v0.18.19

- Linux x86_64 đã qua format, Clippy và 45 bài kiểm thử tích hợp. Fixture có texture và mô hình nằm ở các phần MPK khác nhau trong cùng bộ. Xuất Tự động tạo đúng GLB và PNG, loại mục dữ liệu chưa nhận diện và mô hình của bộ MPK khác trong cùng thư mục.
- Bấm Xuất 3D và ảnh từ Nhật ký trên giao diện Linux với hai bộ MPK mẫu. Bộ chọn thư mục được mô phỏng. Thư mục xuất và manifest chứa đúng 1 GLB cùng 2 PNG của một bộ.
- Kiểm tra CRC và SHA-256 của ZIP portable Windows x64 thành công. GitHub Actions Windows đã qua format, Clippy, 45 bài kiểm thử, biên dịch và đóng gói. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47304588893).
- Chưa thử giao diện trực tiếp trên Windows hoặc dùng bản cài Where Winds Meet thực tế.

## Kết quả v0.18.18

- Linux x86_64 đã qua format, Clippy và 45 bài kiểm thử tích hợp. Fixture MPK xác nhận bộ lọc không lấy mô hình của bộ khác trong cùng thư mục và chỉ lấy đúng phần đã mở khi chọn tệp MPK lẻ. Nhật ký trước bản 0.18.18 vẫn đọc được và nhật ký mới giữ đúng dòng cùng bộ MPK sau khi lưu và đọc lại.
- Trên giao diện Linux, hai bộ MPK mẫu cùng thư mục có hai mesh. Bấm Mở mô hình 3D trong Nhật ký chỉ hiện một mesh của bộ đã chọn. Bỏ lọc gói hiện lại cả hai. Bấm Mở ảnh và texture hiện đúng hai ảnh của bộ được chọn. Mở lại ứng dụng không chạy lượt quét mới và các nút trong nhật ký đã lưu vẫn hoạt động.
- Biên dịch chéo và kiểm tra CRC, SHA-256 của gói portable Windows x64 thành công. GitHub Actions Windows đã qua format, Clippy, 45 bài kiểm thử, biên dịch và đóng gói. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47302584914).
- Chưa thử giao diện trực tiếp trên Windows hoặc dùng bản cài Where Winds Meet thực tế.

## Kết quả v0.18.17

- Linux x86_64 đã qua format, Clippy và 45 bài kiểm thử tích hợp. Các bài kiểm thử MPK xác nhận thống kê khi quét thư mục và mở trực tiếp một phần MPK, gồm mô hình, ảnh, tệp chưa nhận diện và cảnh báo gói thiếu.
- Mở giao diện Linux với thư mục mẫu, rồi mở với cả thư mục và GLB rời. Cả hai lượt dùng chế độ tự tìm, bỏ qua tệp lạ trong thư mục và ghi đúng 1 mô hình 3D, 2 ảnh hoặc texture trong bộ MPK. Chọn nguồn tự động cho trường hợp một thư mục. Kéo thả thư mục trực tiếp qua XDND trên Linux cũng tự chọn nguồn, nhận diện đúng mô hình và ảnh, bỏ qua tệp lạ.
- Biên dịch chéo và kiểm tra CRC, SHA-256 của gói portable Windows x64 thành công. GitHub Actions Windows đã qua format, Clippy, 45 bài kiểm thử, build và đóng gói. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47294601288).
- Chưa thử giao diện trực tiếp trên Windows hoặc dùng bản cài Where Winds Meet thực tế.

## Kết quả v0.18.16

- Linux x86_64 đã qua format, Clippy và 45 bài kiểm thử tích hợp.
- Quét từ thư mục cha chứa game mẫu tìm đúng hai gói MPK trong thư mục Data, gồm một tên khớp hoàn toàn và một tên khớp theo tiền tố dài nhất. Gói thiếu chỉ mục và chỉ mục tham chiếu phần không có đều có cảnh báo. Mở riêng chỉ mục và phần MPK dùng cùng cách ghép.
- Xuất GLB từ mesh MPK được tìm thấy trong lượt quét thư mục. GLB đọc lại được với hai subgrid.
- Mở ứng dụng trên Linux với một thư mục cha chứa bộ Messiah trong ZIP portable. App lập chỉ mục đúng mesh trong gói mẫu và lưu cảnh báo cho gói MPK thiếu chỉ mục.
- Đã biên dịch chéo và kiểm tra CRC, SHA-256 của gói portable Windows x64. GitHub Actions Windows đã qua format, Clippy, 45 bài kiểm thử, biên dịch và đóng gói. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47290240152).
- Chưa thử giao diện trực tiếp trên Windows hoặc với bản cài Where Winds Meet thực tế.

## Kết quả v0.18.15

- Linux x86_64 đã qua format, Clippy và 44 bài kiểm thử tích hợp, gồm toàn bộ hồi quy Unity và MPK.
- Mesh tĩnh Messiah bọc ZZZ4 trong mẫu có luồng T4H_B4H. Fixture xác nhận bộ đệm trước hoặc sau chỉ mục, vector tiếp tuyến đơn vị và vuông góc pháp tuyến, hai dấu binormal và giữ nguyên hình học khi luồng tiếp tuyến lỗi.
- Godot 4.7.2 nhập GLB xuất từ gói mẫu và đọc đúng hai dấu tiếp tuyến +1 và −1. Vector tiếp tuyến đơn vị và vuông góc với pháp tuyến.
- Biên dịch chéo và kiểm tra gói portable Windows x64 thành công. GitHub Actions Windows đã qua format, Clippy, 44 bài kiểm thử, build và đóng gói. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47282655054).
- Chưa thử giao diện trực tiếp trên Windows hoặc dùng bản cài Where Winds Meet thực tế.

## Kết quả v0.18.14

- Dựa trên bản sửa 0.18.13, commit 7a5b3b2. Linux x86_64 đã qua format, Clippy và 43 bài kiểm thử tích hợp, gồm hồi quy Unity và giải nén ZSTD của bản nền.
- Mesh tĩnh mẫu dùng bản ghi subgrid 16, 32 và 48 byte đều giữ hai subgrid, vị trí, pháp tuyến, UV và màu đỉnh khi xuất GLB. Bảng lệch căn chỉnh, bản ghi quá giới hạn và chỉ mục sai bị từ chối.
- Giao diện Linux/Xvfb hiển thị hai subgrid với màu đỉnh đúng từ gói mẫu 48 byte trong ZIP portable.
- Biên dịch chéo thành công bản Windows x64. GitHub Actions Windows đã qua format, Clippy, 43 bài kiểm thử, biên dịch và đóng gói. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47277438589).
- Chưa mở giao diện trực tiếp trên Windows hoặc thử với bản cài Where Winds Meet.

## Kết quả v0.18.13

- Linux x86_64. Format, Clippy và 43 bài kiểm thử tích hợp đã qua.
- Đưa thay đổi của PR #2 lên 0.18.12: kiểm tra lý do bỏ clip trong cảnh báo xuất của các bộ mẫu Legacy, Dense, Streamed, Euler và quaternion nén. Clip có track xương lạ giữ phần khớp, track đường dẫn rỗng bị bỏ riêng, Forearm đặt khác bind pose vẫn phát đủ ba track, Mesh dùng chung hai renderer chọn renderer đầu tiên.
- Mục MPK ZSTD 200.000 byte gồm hai khối được nhận diện, đọc lại đúng từng byte qua nhiều lượt giải nén 64 KiB. Khung bị cắt ngắn được giữ nguyên dạng .zstd.
- Chưa có kiểm thử tự động cho lỗi đọc đĩa giữa lượt quét vì khó tạo ổn định trên hệ tệp thường.
- Chưa chạy GitHub Actions Windows và giao diện trên Windows cho bản này.

## Kết quả v0.18.12

- Linux x86_64. Format, Clippy và 41 bài kiểm thử tích hợp đã qua.
- Fixture xác nhận mesh tĩnh có hai subgrid đọc được từ MPK bọc ZZZ4 và tệp rời với chỉ mục trước hoặc sau đỉnh. GLB giữ vị trí, chỉ mục, màu đỉnh, pháp tuyến và UV đã kiểm tra.
- Mesh sai chỉ mục không dựng GLB. Xuất Tự động giữ đúng byte gốc. Đối tượng xương Messiah subtype 1 không bị nhận nhầm thành mesh.
- Godot 4.7.2 mở GLB xuất từ gói MPK mẫu. Cả hai bề mặt có hình học, màu đỉnh, pháp tuyến và UV.
- Đã biên dịch chéo Windows PE32+ x64 và kiểm tra gói ZIP portable.
- Chưa chạy giao diện trực tiếp trên Windows hoặc thử với bản cài Where Winds Meet.

## Kết quả v0.18.11

- Linux x86_64. Format, Clippy và 40 bài kiểm thử tích hợp đã qua.
- Mở phần MPK trực tiếp, quét mục ZSTD và xác nhận đọc ảnh đúng RGBA cũng như xuất PNG nguyên byte. Khối sai checksum hoặc thừa byte được lưu dưới dạng .zstd. Các mục tiếp theo vẫn đọc đúng vị trí.
- Đã dùng CLI zstd để kiểm tra hai lớp nén trong texture mẫu. Giao diện Linux/Xvfb hiển thị đúng pixel đỏ và xanh sau khi mở gói mẫu đã đóng gói.
- GitHub Actions Windows x64 đã qua format, Clippy, 40 bài kiểm thử, build và đóng gói. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47235662406).
- Chưa mở giao diện trực tiếp trên Windows hoặc thử với bản cài Where Winds Meet.

## Kết quả v0.18.10

- Linux x86_64. Format, Clippy và 39 bài kiểm thử tích hợp đã qua.
- Fixture xác nhận texture Messiah bên trong mục MPK bọc ZZZ4 được nhận diện, ảnh BC1 5×3 giữ màu ở cạnh block và xuất PNG thành công.
- Fixture RGBA8 giữ alpha và dùng mipmap ZSTD lớn nhất có pixel đọc được. Cửa sổ Zstandard vượt 64 MiB bị từ chối. Texture chỉ có EZST được lưu nguyên bản khi xuất Tự động.
- Giao diện Linux/Xvfb hiển thị đúng hai màu của texture BC1 lấy từ gói mẫu trong bản phân phối. Khung nén từ CLI zstd giải được đúng từng byte và sai checksum bị từ chối.
- GitHub Actions Windows x64 đã qua format, Clippy, 39 bài kiểm thử tích hợp, build và đóng gói. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47230331836).
- Chưa chạy giao diện trực tiếp trên Windows hoặc thử với bản cài Where Winds Meet.

## Kết quả v0.18.9

- Linux x86_64. Format, Clippy và 38 bài kiểm thử tích hợp đã qua.
- Gói MPK mẫu có ảnh PNG bọc ZZZ4. Kiểm thử xác nhận xem ảnh, xuất PNG đúng byte, đọc tệp nhị phân đã giải nén và giữ nguyên khối sai hoặc vượt giới hạn.
- Quét lại nâng cấp mục ZZZ4 đã lưu từ bản cũ, giữ mục yêu thích và xóa hash của byte nén để tránh dùng sai hash.
- Giao diện Linux/Xvfb hiển thị đúng màu pixel từ ảnh ZZZ4 trong gói MPK mẫu được phân phối.
- GitHub Actions Windows x64 đã qua format, Clippy, 38 bài kiểm thử tích hợp, build và đóng gói. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47225679022).
- Chưa thử với bản cài thương mại Where Winds Meet.

## Kết quả v0.18.8

- Bộ mẫu MPK do dự án tạo bao gồm hai phần, một ảnh PNG và một mục dữ liệu nhị phân.
- Bài kiểm thử tích hợp bao phủ hai bố cục chỉ mục v3, quét thư mục, mở riêng phần MPK, đọc ảnh, xuất byte đúng phạm vi, gói thiếu và dữ liệu vượt giới hạn.
- GitHub Actions Windows x64 đã qua format, Clippy và 37 bài kiểm thử. Bản release và bộ MPK mẫu đã được đóng gói. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47223696855).
- Bản cài thương mại Where Winds Meet chưa được thử.

## Kết quả v0.18.7

- Linux x86_64. Format, Clippy và 36 bài kiểm thử tích hợp đã qua.
- Fixture xác nhận Repeat, Clamp và Mirror theo từng trục trong cả GLB và dữ liệu xem trước. MirrorOnce dùng Repeat. Hai vật liệu tham chiếu cùng Texture2D dùng chung PNG và sampler.
- UnityPy đọc được Mirror trên U và Clamp trên V trong gói mẫu. Quét thư mục game mẫu và xuất Tự động tạo PNG cùng GLB chứa đúng hai thiết lập.
- Giao diện OpenGL trên Linux/Xvfb đã được kiểm tra với hai gói mẫu giống nhau về hình học, ảnh và UV. Đổi Repeat thành Mirror trên U và Clamp trên V làm thay đổi pixel của bề mặt có ảnh.
- Biên dịch chéo Windows PE32+ x64 thành công. GitHub Actions Windows đã qua format, Clippy, 36 bài kiểm thử, build và tải lên artifact. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47216674437).
- Chưa mở GUI trực tiếp trên Windows hoặc thử với game thực tế của người dùng.

## Kết quả v0.18.6

- Linux x86_64. Format, Clippy và 36 bài kiểm thử tích hợp đã qua.
- Fixture xác nhận hai submesh giữ UV riêng và dùng chung một PNG nhúng. Tọa độ UV sau khi xem trước và đọc lại GLB khớp với giá trị kỳ vọng, gồm phép đổi chiều V từ Unity sang glTF.
- UnityPy đọc đúng tỷ lệ và độ lệch trong gói mẫu. Godot 4.7.2 mở GLB của Mesh-107, giữ UV đã biến đổi và ảnh ở bề mặt đầu, UV mặc định ở bề mặt thứ hai.
- Luồng quét thư mục game mẫu tìm được gói Unity trong StreamingAssets. Xuất Tự động tạo GLB và PNG, giữ UV đã biến đổi. Giao diện Linux/Xvfb hiển thị cả hai bề mặt của Mesh-107.
- Biên dịch chéo bản Windows PE32+ x64 thành công. GitHub Actions Windows x64 đã qua format, Clippy, 36 bài kiểm thử, build và tải lên artifact. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47198470427).
- Chưa mở GUI trực tiếp trên Windows hoặc thử với game thực tế của người dùng.

## Kết quả v0.18.5

- Linux x86_64. Format, Clippy và 36 bài kiểm thử tích hợp đã qua.
- Fixture Unity 2022.3 xác nhận hai submesh giữ đúng slot và tint, dùng chung một PNG nhúng có pixel và alpha trùng Texture2D nguồn. Renderer có slot mâu thuẫn vẫn xuất được hình học.
- UnityPy 1.25.4 đọc đúng slot Material 201 và 202 của renderer và Texture2D 206 từ gói mẫu. Godot 4.7.2 nhập GLB của Mesh-107, thấy hai bề mặt, ảnh 2×2 ở bề mặt đầu, màu tint ở bề mặt thứ hai, skin và ReachPacked.
- Giao diện Linux/Xvfb hiện màu xanh và ảnh nhiều màu trên hai bề mặt của Mesh-107 ở góc mặc định.
- GitHub Actions Windows x64 đã qua format, Clippy, 36 bài kiểm thử, build và đóng gói. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47145592596).
- Chưa chạy giao diện trực tiếp trên Windows hoặc thử với game của người dùng.

## Kết quả v0.18.4

- Linux x86_64. Format, Clippy và 35 bài kiểm thử tích hợp đã qua.
- Fixture xuất hỗn hợp xác nhận CTEX chuyển sang PNG giữ RGBA, Unity Mesh chuyển sang GLB mở được, PNG và JSON gốc giữ nguyên byte.
- CTEX lỗi giữ byte nguồn và ghi lý do trong manifest cùng nhật ký. Xuất lại cùng tác vụ thành công. Mã SHA-256 của tệp chuyển đổi không được ghi thay mã của nguồn.
- Giao diện Linux/Xvfb hiển thị và lưu lựa chọn Tự động. Luồng ghi tệp được kiểm tra bằng tác vụ xuất tích hợp.
- GitHub Actions Windows x64 đã qua format, Clippy, 35 bài kiểm thử, build và đóng gói. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47141825745).
- Chưa thử giao diện trực tiếp trên Windows hoặc với game thực tế của người dùng.

## Kết quả v0.18.3

- Linux x86_64. Format, Clippy và 34 bài kiểm thử tích hợp đã qua.
- Fixture quét chung xác nhận danh sách thư mục Unity và Godot được lưu sau khi mở lại SQLite. Bộ lọc dùng đường dẫn của gói vật lý, phân biệt hai thư mục có tên chung tiền tố và xuất đúng một ảnh PNG từ thư mục Godot.
- Giao diện Linux/Xvfb hiển thị đúng bốn mục Godot và năm mục Unity khi đổi thư mục, bỏ chọn mục của thư mục trước và lưu lựa chọn trong SQLite.
- GitHub Actions Windows x64 đã qua format, Clippy, 34 bài kiểm thử, build và đóng gói. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47139091722).
- Chưa thử giao diện trực tiếp trên Windows hoặc quét game thực tế của người dùng.

## Kết quả v0.18.2

- Linux x86_64. Format, Clippy và 34 bài kiểm thử tích hợp đã qua.
- Fixture thư mục cha chứa Unity và Godot xác nhận app tìm Unity ở sâu hơn một cấp, mở cả UnityFS đổi đuôi nằm ngoài thư mục dữ liệu và giữ PCK từ game khác trong cùng thư mục cha.
- Đã đối chiếu byte PNG của bốn tài nguyên. Chế độ tự tìm bỏ ảnh launcher, runtime và kết quả xuất cũ. Chế độ quét toàn bộ vẫn liệt kê ảnh launcher và nhật ký.
- GitHub Actions Windows x64 đã qua format, Clippy, 34 bài kiểm thử, build và đóng gói. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47133566894).
- Chưa thử với game thực tế của người dùng.

## Kết quả v0.18.1

- Windows x64. Format, Clippy và 34 bài kiểm thử tích hợp đã qua. GitHub Actions đã build và đóng gói bản portable. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47130347576).
- Fixture thư mục cài Unity xác nhận app chọn đúng thư mục dữ liệu, quét đến gói UnityFS nằm sâu trong StreamingAssets, đọc SerializedFile rời và bỏ qua tệp launcher, runtime và nhật ký.
- Fixture Godot xác nhận app đọc PCK khi không có thư mục Unity. Kiểm tra byte PNG từ cả hai loại gói và bỏ qua thư mục xuất cũ.
- Thư mục không chứa định dạng nhận diện được báo một cảnh báo kèm gợi ý quét đầy đủ. Chế độ quét đầy đủ vẫn lập chỉ mục tệp thông thường.
- Chưa thử trên dữ liệu của một game do người dùng cung cấp.

## Kết quả v0.18.0

- Linux x86_64. Format, Clippy và 33 bài kiểm thử tích hợp đã qua.
- Kiểm tra cả bốn chỉ số thành phần quaternion bỏ đi, dấu âm, mốc thời gian 6 bit bắc qua byte và đồng tồn tại đường cong vị trí CUBICSPLINE. Clip có mốc trùng hoặc dữ liệu bị cắt được bỏ qua. Xuất Nguyên bản vẫn giữ byte nguồn.
- UnityPy 1.25.4 đọc bốn khóa quaternion và 16 giá trị tiếp tuyến đóng gói. Godot 4.7.2 nhập GLB với tốc độ lấy mẫu 120 Hz, xác nhận tư thế ReachPacked tại 0, 0,25, 0,75 và 1,25 giây.
- Giao diện Linux/Xvfb phát, tạm dừng và tua ReachPacked. Hình dạng lưới đổi khi phát và trở về tư thế ban đầu ở 0 giây.
- Build chéo Windows x64 thành công. GitHub Actions trên Windows x64 đã qua format, Clippy, 33 bài kiểm thử, build và đóng gói. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47098272166).
- Chưa chạy giao diện trực tiếp trên Windows.

## Kết quả v0.17.0

- Linux x86_64. Format, Clippy và 32 bài kiểm thử tích hợp đã qua.
- Kiểm tra Euler ZXY từ StreamedClip có khóa lệch nhau giữa các trục, bước nhảy STEP, DenseClip xoay đủ 360° khi có kênh StreamedClip đứng trước và ConstantClip đứng riêng. Dữ liệu bị cắt vẫn đọc được ở chế độ Nguyên bản.
- UnityPy 1.25.4 đọc binding Euler của cả bốn clip và xác nhận số kênh từng vùng lưu. Godot 4.7.2 nhập cả tám clip từ GLB và khớp tư thế của bốn clip Euler Generic tại tám mốc thử.
- Giao diện Linux/Xvfb phát, tạm dừng và tua EulerStream. Lưới đổi tư thế khi phát và khớp ảnh ban đầu khi tua về 0 giây.
- Build chéo Windows x64 thành công. GitHub Actions trên Windows x64 đã qua format, Clippy, 32 bài kiểm thử, build và đóng gói. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47094918739).
- Chưa chạy giao diện trực tiếp trên Windows.

## Kết quả v0.16.0

- Linux x86_64. Format, Clippy và 31 bài kiểm thử tích hợp đã qua.
- Kiểm tra clip Legacy xoay đủ 360°, tiếp tuyến cubic giữa hai khóa và thứ tự trục ZXY hoặc XYZ. GLB giữ các mốc tăng dần và quaternion liên tục. App bỏ clip có thứ tự trục sai hoặc vượt giới hạn số khóa và vẫn đọc dữ liệu nguyên bản.
- UnityPy 1.25.4 đọc SpinEuler với thứ tự trục ZXY và khóa cuối 360° từ gói mẫu. Godot 4.7.2 nhập cả bốn clip và xác nhận vòng xoay SpinEuler tại 0, 0,25, 0,5, 0,75 và 1 giây.
- Giao diện Linux/Xvfb phát và tua SpinEuler. Hình dạng lưới đổi khi phát và khớp tư thế ban đầu khi tua lại 0 giây.
- Build chéo Windows x64 thành công. GitHub Actions trên Windows x64 đã qua format, Clippy, 31 bài kiểm thử, build và đóng gói. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47091971098).
- Chưa chạy giao diện trực tiếp trên Windows.

## Kết quả v0.15.0

- Linux x86_64. Format, Clippy và 30 bài kiểm thử tích hợp đã qua.
- Kiểm tra StreamedClip có mốc khác nhau giữa các thành phần, bỏ frame mốc đầu/cuối, giữ tiếp tuyến cubic và bước nhảy STEP. DenseClip dùng đúng chỉ số kênh sau StreamedClip. ConstantClip có mặt trong suốt khoảng thời gian của clip. Khi chỉ số kênh sai, app bỏ clip và vẫn đọc được byte nguồn.
- UnityPy 1.25.4 đọc ba kênh Streamed, bốn kênh Dense và ba kênh Constant từ gói mẫu. Godot 4.7.2 nhập cả ba clip trong GLB. Tại 0,5 giây, ReachStream dịch Hips đến (−0,5, 0,25, 0), xoay Forearm −45° theo Z và giữ tỷ lệ X 1,25. Tại 0,25 giây, dịch −0,15625 theo X.
- Build chéo Windows x64 thành công. GitHub Actions trên Windows x64 đã qua format, Clippy, 30 bài kiểm thử, build và đóng gói. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47087557755).
- Chưa chạy giao diện trực tiếp trên Windows.

## Kết quả v0.14.0

- Linux x86_64. Format, Clippy và 29 bài kiểm thử tích hợp đã qua.
- Kiểm tra DenseClip có mốc bắt đầu khác 0, ba frame, đổi dấu quaternion để giữ xoay liên tục, ConstantClip và ghép xương theo CRC32. Bỏ clip có StreamedClip, binding sai hoặc dữ liệu bị cắt. Xuất nguyên bản vẫn giữ dữ liệu nguồn.
- UnityPy đọc đúng số frame, số mẫu, giá trị ConstantClip và CRC32 của gói mẫu. Godot 4.7.2 mở GLB với cả Reach và ReachDense. Tại 0,5 giây, ReachDense dịch Hips −0,15 theo X, xoay Forearm −45° theo Z và giữ tỷ lệ X 1,25.
- Giao diện Linux/Xvfb phát ReachDense và đổi tư thế mesh theo thời gian.
- GitHub Actions đã build, đóng gói Windows x64 và vượt qua 29 bài kiểm thử. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47081693649).
- Chưa kiểm thử giao diện trực tiếp trên Windows.

## Kết quả v0.13.0

- Linux x86_64. Format, Clippy và 28 bài kiểm thử tích hợp đã qua.
- Bài kiểm thử Unity xác nhận clip Reach giữ đủ ba kênh cubic, đổi hệ tọa độ cho vị trí và quaternion, nội suy ở 0,25 giây và xuất GLB qua tác vụ bình thường. Bỏ clip có đích thiếu, weighted tangent hoặc hệ tọa độ khác bind pose. Vẫn xuất được skin và byte gốc.
- UnityPy 1.25.4 đọc đúng ba curve trong gói mẫu. Godot 4.7.2 mở GLB và đưa clip đến 0,5 giây. Xương Hips dịch −0,4 theo X, Forearm xoay −45° theo Z và có tỷ lệ X 1,125.
- GitHub Actions đã build, đóng gói Windows x64 và vượt qua 28 bài kiểm thử. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47075724017).
- Chưa chạy giao diện trực tiếp trên Windows.

## Kết quả v0.12.0

- Linux x86_64. Format, Clippy và 27 bài kiểm thử tích hợp đã qua.
- Kiểm tra tên xương có dấu, quan hệ qua Transform trung gian, giữ nguyên thứ tự skin và biến đổi ở bind pose. Cùng fixture chạy từ .assets rời và UnityFS.
- Tham chiếu ngoài SerializedFile, nhiều renderer có thứ tự xương khác nhau và Transform có chu trình đều dùng chế độ xuất skin từ bind pose với tên tự động.
- UnityPy 1.25.4 đọc đúng SkinnedMeshRenderer, tên và chuỗi Transform gốc của Mesh-107. Godot 4.7.2 với OpenGL xác nhận Hips là xương cha của Forearm. Khi dịch Hips, Forearm và các đỉnh có trọng số cùng di chuyển.
- GitHub Actions Windows x64 đã qua 27 bài kiểm thử, build và đóng gói. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47046710878).
- Build chéo Windows x64 tạo EXE PE32+ (GUI). Chưa chạy giao diện trực tiếp trên Windows.

## Kết quả v0.11.0

- Linux x86_64. Format, Clippy và 25 bài kiểm thử tích hợp đã qua.
- Kiểm tra bind matrix theo hàng của Unity, phản chiếu trục X, trọng số Float32 và UNorm8, gộp ảnh hưởng trùng, hai điểm xương tại bind pose và xuất GLB từ đỉnh nhúng hoặc .resS. Từ chối bind matrix suy biến và chỉ mục xương vượt phạm vi.
- UnityPy 1.25.4 đọc đúng hai bind matrix, chỉ mục và trọng số của Mesh-107. Godot 4.7.2 với OpenGL nhập hai xương. Khi dịch xương mẫu 0,6 đơn vị, đỉnh có trọng số 0,25 dịch khoảng 0,15 đơn vị và các đỉnh có trọng số toàn phần dịch 0,6 đơn vị.
- GitHub Actions Windows x64 đã qua 25 bài kiểm thử, build và đóng gói. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47044437115).
- Giao diện Linux/Xvfb hiển thị mô hình và hai điểm xương. Chưa chạy giao diện trực tiếp trên Windows.

## Kết quả v0.10.0

- Linux x86_64. Format, Clippy và 23 bài kiểm thử tích hợp đã qua.
- Đỉnh lưu trong .resS của UnityFS LZ4 và .resource cạnh .assets rời. Fixture Unity 2020.3, 2021.3 và 2022.3 kiểm tra khác biệt trường cooking, dữ liệu va chạm có đệm, offset khác 0 và gói có thư mục con. GLB trùng byte với mẫu có đỉnh nhúng.
- Kiểm tra lỗi đường dẫn vượt thư mục, tài nguyên thiếu, dải đọc sai, đỉnh bị cắt và kích thước vượt giới hạn. Xuất nguyên bản vẫn đọc được các đối tượng này.
- UnityPy 1.25.4 cho cùng vị trí, pháp tuyến, UV và chỉ mục với hai mesh mẫu. Godot 4.7.2 mở GLB của mesh lấy đỉnh từ .resS, giữ đủ hai submesh.
- GitHub Actions Windows x64 đã qua 23 bài kiểm thử, build và đóng gói. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47042095266).
- Giao diện Linux/Xvfb hiển thị mesh đọc từ .resS. Chưa chạy giao diện trực tiếp trên Windows.

## Kết quả v0.9.0

- Linux x86_64. Format, Clippy và 21 bài kiểm thử tích hợp đã qua.
- Mesh Unity trong UnityFS nén LZ4. Kiểm tra index 16/32 bit, hai submesh với baseVertex, phản chiếu trục X, đảo thứ tự đỉnh của mặt và đổi gốc UV. Kiểm tra pháp tuyến Float32, UV Float16 qua stream riêng, xem trước 3D và xuất .unityobj nguyên bản.
- Từ chối topology chưa hỗ trợ, chỉ mục vượt số đỉnh và dữ liệu bị cắt ngắn. Đọc được dữ liệu nguyên bản của các đối tượng đó.
- UnityPy 1.25.4 đọc sáu đỉnh, UV và hai submesh từ gói mẫu. Godot 4.7.2 mở được GLB xuất ra, có hai bề mặt với một tam giác ở mỗi bề mặt.
- Giao diện Linux/Xvfb hiển thị đúng hai mặt của mô hình mẫu ở chế độ khung lưới và chế độ bề mặt.
- GitHub Actions trên Windows x64 đã qua 21 bài kiểm thử, build và đóng gói. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47038486539).
- Build chéo Windows x64 tạo EXE GUI PE32+. Chưa chạy giao diện trực tiếp trên Windows.

## Kết quả v0.8.0

- Linux x86_64. Format, Clippy và 19 bài kiểm thử tích hợp đã qua.
- Texture2D RGBA32 trong tài nguyên Windows Unity 2021.3 và 2022.3. Đọc dữ liệu nhúng, dữ liệu .resS rời và dữ liệu .resS trong UnityFS LZ4. Xuất PNG giữ đúng màu, alpha và chiều ảnh. Xuất nguyên bản giữ byte của đối tượng.
- Kiểm tra DXT1, DXT5 với kích thước lẻ, chuỗi mipmap thiếu, kiểu chưa hỗ trợ, đường dẫn vượt thư mục và dữ liệu stream vượt giới hạn tệp. Các kiểm thử CTEX tiếp tục qua với bộ giải mã BC dùng chung.
- UnityPy 1.25.4 đọc gói mẫu và xuất ảnh của cả hai texture. Ảnh giải mã từ app khớp với hai ảnh tham chiếu ở từng pixel RGBA.
- GitHub Actions trên Windows x64 đã qua Format, Clippy, 19 bài kiểm thử và đóng gói bản tải. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47034866647).
- Giao diện Linux/Xvfb hiện đúng các màu tham chiếu của texture lấy từ .resS. Build chéo Windows x64 tạo EXE PE32+ (GUI). Chưa chạy giao diện trực tiếp trên Windows.

## Kết quả v0.7.0

- Linux x86_64. Format, Clippy và 17 bài kiểm thử tích hợp đã qua.
- Fixture SerializedFile format 17–22 kiểm tra big/little endian, TypeTree bật/tắt, Path ID âm và 64 bit, Class ID không quen thuộc, đối tượng rỗng và bảng MonoBehaviour. Đọc từ tệp rời và UnityFS LZ4, xuất từng đối tượng qua nhiều khối, mở lại thư viện và phát hiện nguồn đã thay đổi.
- Với Path ID trùng, chỉ mục kiểu sai hoặc offset vượt tệp, app giữ được tệp cha nguyên bản và tiếp tục quét mục hợp lệ của gói.
- UnityPy 1.25.4 đọc đúng ba loại đối tượng và Path ID từ gói mẫu. App đọc gói được UnityPy đóng gói lại bằng LZ4 và xuất cả ba đối tượng giống từng byte.
- Giao diện Linux/Xvfb hiển thị UnityFS, tệp SerializedFile và cả ba đối tượng trong danh sách.
- GitHub Actions trên Windows x64 đã qua Format, Clippy, 17 bài kiểm thử và đóng gói bản tải. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47031687471).
- Build chéo Windows x64 tạo EXE PE32+ (GUI). Chưa chạy giao diện trực tiếp trên Windows.

## Kết quả v0.6.0

- Linux x86_64. Format, Clippy và 15 bài kiểm thử tích hợp đã qua.
- Mẫu tự tạo xác minh UnityFS format 6, 7 và 8, danh mục đầu/cuối gói, căn lề, khối nén LZ4 xen khối thô, tệp bắc qua nhiều khối, tên tiếng Việt, tệp rỗng và SerializedFile nguyên bản. PNG giữ alpha. GLB có bốn clip và glTF đọc buffer cùng texture rời trong gói.
- Gói bị cắt ngắn, LZ4 lỗi, cờ chưa hỗ trợ, LZMA, đường dẫn vượt thư mục và tên trùng được báo lỗi. Xuất đối chiếu byte và phát hiện nguồn đã thay đổi.
- UnityPy 1.25.4 đọc hai tệp trong gói mẫu. App đọc lại các gói không nén và LZ4 do UnityPy đóng gói, trích hai tệp giống từng byte và xem được bốn clip của GLB.
- Giao diện Linux/Xvfb liệt kê gói và hai tệp bên trong. Khung xem PNG hiện đúng các màu tham chiếu và khung xem GLB hiện mô hình, vật liệu và danh sách clip.
- GitHub Actions trên Windows x64 đã qua Format, Clippy và 15 bài kiểm thử. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/47030155013).
- Build chéo Windows x64 tạo EXE PE32+ (GUI). Chưa chạy giao diện trực tiếp trên Windows.

## Kết quả v0.5.0

- Linux x86_64. Format, Clippy và 13 bài kiểm thử tích hợp đã qua.
- Mẫu Rust kiểm tra PNG/WebP nhúng, bảo toàn alpha khi xuất PNG, lưu nguyên CTEX, định dạng pixel thô, BC1–BC5, block mép và mipmap bị cắt ngắn.
- Tạo dự án Godot 4.7.2 với PNG tự tạo 32 × 24 có alpha. Godot import PNG, WebP có và không mất dữ liệu, RGBA8, BC3, BC7, mipmap và Basis Universal, rồi đóng gói bằng PCKPacker. App xuất PNG thành công từ 8 texture hỗ trợ. Màu và alpha khớp chính xác với mẫu lossless ở điểm so sánh, hoặc lệch tối đa 25 mức kênh với mẫu lossy/BC. App báo Basis Universal chưa hỗ trợ.
- Với tệp PCK do Godot 4.7.2 xuất qua --export-pack, app đọc các tệp CTEX trong .godot/imported và xuất PNG thành công từ 7 texture hỗ trợ.
- Bản portable build chéo Windows x64 có EXE PE32+ và SHA-256 đã được xác minh.
- GitHub Actions Windows x64 trên commit fe60bce đã qua Format, Clippy, 13 bài kiểm thử, build release và tải gói Windows. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/46996309186).
- Godot 4.7.2 mở lại CTEX 48 × 48, PNG và GLB bốn clip trong PCK mẫu tạo bằng Rust.
- Giao diện Linux/Xvfb hiện CTEX 48 × 48 và đủ bốn màu trong PCK mẫu. Chưa chạy giao diện trực tiếp trên Windows thật.

## Kết quả v0.4.0

- Linux x86_64, Rust stable. Format, Clippy và 11 bài kiểm thử tích hợp đã qua.
- Mẫu PCK format 2, 3 và 4 kiểm tra phiên bản, đường dẫn UTF-8, PNG, GLB bốn clip, mục rỗng và xuất nguyên bản. Kiểm thử glTF đọc texture và buffer rời bên trong PCK.
- Mẫu lỗi kiểm tra đường dẫn vượt thư mục, bản vá, mục trùng, mục hoặc danh mục mã hóa, gói bị cắt ngắn, MD5 sai và nguồn bị thay đổi.
- App đọc được PCK format 4 do PCKPacker của Godot 4.7.2 tạo và xuất PNG cùng GLB giống từng byte nguồn.
- Giao diện Linux/Xvfb hiển thị gói và hai mục bên trong. Khung xem mở PNG 48 × 48, GLB có texture và thông tin Godot/PCK của gói.
- Godot 4.7.2 tải được các gói fixture Rust format 2, 3 và 4. Trong từng gói, PNG đọc được và GLB có bốn clip.
- Bản portable được build chéo Windows x64. Đã kiểm tra định dạng PE32+ và SHA-256 của EXE cùng hai tệp mẫu.
- GitHub Actions trên commit b11e59c đã qua format, Clippy, 11 bài kiểm thử Windows x64, build release và đóng gói cả mẫu PCK lẫn GLB. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/46989775065).
- Giao diện chưa được chạy trực tiếp trên máy Windows thật.

## Kết quả v0.3.0

- Linux x86_64, Rust stable. Format, Clippy và 9 bài kiểm thử tích hợp đã qua.
- Mẫu tự tạo kiểm tra texture PNG nhúng trong GLB, UV, biến dạng xương và xuất nguyên GLB. glTF đọc texture từ đường dẫn tương đối có dấu cách dưới dạng mã hóa và từ thư mục con trong ZIP. Khi thiếu texture, tư thế vẫn được dựng bằng màu vật liệu và app báo đường dẫn bị thiếu.
- Giao diện Linux/Xvfb hiển thị đủ bốn màu đúng với PNG nhúng. So sánh pixel cho thấy mặt có texture chuyển động khi phát và tua, và chỉ còn cạnh khi tắt xem vật liệu.
- Một mẫu chồng ba tam giác trên OpenGL kiểm tra mặt trước che mặt sau, vùng alpha mask để lộ mặt phía sau và alpha blend hòa hai lớp. Ảnh chụp có đủ ba vùng màu dự kiến.
- Mẫu glTF dữ liệu nhúng giải mã JPEG 8 × 8 và đọc bốn clip. Build chéo Windows tạo EXE PE32+ x64 và kiểm tra SHA-256 của gói.
- Godot 4.7.2 nhập lại GLB đã xuất với texture màu gốc, skin hai xương và bốn clip.
- GitHub Actions trên commit e332baa đã qua kiểm tra định dạng, Clippy, 9 bài kiểm thử Windows x64, build release và tải artifact có GLB mẫu. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/46987527239).
- Giao diện Windows thật chưa được kiểm thử trực tiếp.

## Kết quả v0.2.0

- Linux x86_64, Rust stable 1.100.1. Format, Clippy và 7 bài kiểm thử tích hợp đã qua.
- Fixture GLB kiểm tra hai xương, pha trọng số, inverse bind matrix, nội suy LINEAR, STEP và CUBICSPLINE. Các bài thử so sánh tọa độ đỉnh và khớp tại thời điểm xác định, kiểm tra cách xử lý thời gian ngoài khoảng và nhập lại GLB đã xuất với cùng tư thế.
- X11/Xvfb. Chọn Lift, bật bộ xương, phát, tạm dừng và kéo thanh thời gian. So sánh pixel của khung xem xác nhận lưới thay đổi khi phát và khi tua, đồng thời giữ nguyên khi tạm dừng. Tắt lặp dừng ở cuối clip. Bật lặp tiếp tục phát qua điểm cuối.
- Cùng một tư thế được xác nhận với GLB tự chứa, glTF dùng buffer rời, và glTF kèm buffer đọc từ thư mục con trong ZIP.
- Godot 4.7.2 nhập lại GLB do app xuất. Kết quả có một mesh với skin, một skeleton hai xương và đủ bốn clip Lift, Turn, Stretch, Ease.
- Build chéo tạo tệp Windows GUI PE32+ x86-64. Kiểm tra SHA-256 cho EXE và GLB mẫu. Chưa kiểm thử thao tác giao diện trực tiếp trên máy Windows thật.
- GitHub Actions Windows x64 trên commit 6dedeea đã qua Format, Clippy, 7 bài kiểm thử, build bản release và tải artifact có GLB mẫu. [Xem lượt chạy](https://github.com/Zinit-mid/TruTienDemo/actions/runs/46984905234).
- Bộ kiểm thử cũ vẫn chạy cho ZIP, chuyển ảnh, sprite, catalog và chống ghi đè.

## Kết quả v0.1.0

Đã chạy cargo fmt, cargo clippy với toàn bộ cảnh báo là lỗi và cargo test --workspace --locked trên Linux x86_64, Rust stable 1.100.1. Cả 6 bài kiểm thử tích hợp đều PASS với fixture tự tạo.

| ID | Ưu tiên | Bài kiểm tra | Kết quả quan sát |
|---|---|---|---|
| T01–T04 | P0 | Quét đường dẫn tiếng Việt và gói ZIP | PASS. Nhận dạng PNG từ chữ ký. Bỏ mục ../ và gói hỏng, tiếp tục quét. Đối chiếu bytes nguồn. |
| T05 | P0 | Tách sprite PNG và chuyển WebP | PASS. Kiểm tra kích thước, màu RGBA, alpha, pivot, khung bao, thời điểm và từ chối lưới sai. |
| T06–T08 | P0 | Đọc GLB, metadata clip và xuất lại | PASS cho lưới tĩnh và giữ bytes/clip. Godot 4.7.2 nhập lại GLB do app xuất và tìm thấy một mesh cùng clip WalkFixture. Fixture này kiểm tra chuyển động vị trí, chưa kiểm tra skin và skeleton. |
| T12, T16 | P0 | Xuất tiếp khi mất nguồn và chống ghi đè | PASS. Manifest ghi lỗi từng tệp, SHA-256 và đường dẫn. Đích đã đổi được bảo toàn. Nguồn đổi nội dung nhưng giữ nguyên kích thước buộc quét lại và xóa hash đã cũ. |
| T13, T15 | P0/P1 | SQLite, khôi phục tác vụ quét và tệp trùng | PASS cho hủy hợp tác, nạp lại job sau mở DB, yêu thích, phân nhóm, hash và bản sao DB. |
| T09, T10, T11, T14, T17, T19 | P0/P1 | Render đa hướng, attachment, chuyển âm thanh, sự cố, benchmark và updater | Chưa nghiệm thu hoặc ngoài phạm vi v0.1.0. |
| T18, T20 | P0 | UI Windows và máy Windows sạch | PASS cho khởi động, nạp PNG, xem đúng màu và chọn frame lưới trong UI Linux/Xvfb. EXE build chéo Windows x64 thành công; kiểm tra PE32+ và SHA-256. Chưa kiểm thử GUI trên máy Windows thật. |

GitHub Actions Windows x64 trên commit fae4311 hoàn tất format, lint, 6 bài kiểm thử, build release và tải artifact. [Xem kết quả](https://github.com/Zinit-mid/TruTienDemo/actions/runs/46914931468).

Mã kiểm thử nằm ở tests/pipeline.rs. Một dòng có nhiều ID chỉ xác minh phần mô tả tại chính dòng đó.
