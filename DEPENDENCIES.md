# Phụ thuộc

Studio 3D ngoại tuyến dùng three 0.180.0 và fflate 0.8.2 (MIT, nhúng thông báo bản quyền trong studio.html). esbuild 0.25.12 chỉ dùng lúc dựng. Khóa phụ thuộc tại development/package-lock.json.


| Thành phần | Dùng cho | Giấy phép package |
|---|---|---|
| eframe/egui 0.31 | UI native, OpenGL | MIT hoặc Apache-2.0 |
| image 0.25 | Giải mã và chuyển ảnh | MIT hoặc Apache-2.0 |
| pcx 0.2.5 | Đọc từng dòng ảnh PCX và bảng màu | MIT |
| bcdec_rs 0.2.1 | Giải mã block BC1–BC5/BC7 của texture CTEX | MIT |
| lz4_flex 0.13.2 | Giải nén danh mục và khối dữ liệu UnityFS | MIT |
| crc32fast 1.5 | Ghép binding DenseClip theo CRC32 của đường dẫn xương | MIT hoặc Apache-2.0 |
| zip 4.6 | Đọc ZIP Deflate/Stored | MIT |
| rar-rs 0.19.1 | Giải nén RAR và kiểm tra dữ liệu từng mục | BSD-2-Clause và Apache-2.0 cho các phần được ghi nguồn |
| glam 0.30 | Ma trận, quaternion và nội suy mô hình | MIT hoặc Apache-2.0 |
| gltf 1.4 | Đọc glTF 2.0 | MIT hoặc Apache-2.0 |
| rusqlite 0.32 | Thư viện SQLite | MIT, SQLite thuộc phạm vi công cộng |
| rfd 0.15 | Hộp chọn tệp của hệ điều hành | MIT |
| Symphonia 0.5.5 | Giải mã WAV, OGG Vorbis, FLAC và MP3 | MPL-2.0 |
| ogg 0.9, opus-decoder 0.1 | Đọc khung Ogg và giải mã Opus | BSD-3-Clause, MIT hoặc Apache-2.0 |
| steamlocate 2.1, keyvalues-parser 0.2 | Tìm Steam và đọc manifest thư mục cài game | MIT, MIT hoặc Apache-2.0 |
| ureq 3.5 | Truy vấn bản phát hành và tải gói cập nhật bằng HTTPS | MIT hoặc Apache-2.0 |
| Các crate khác | Hash, JSON, I/O, build resource | Xác định từ Cargo.lock và metadata package |

Ứng dụng dùng phông hệ điều hành khi khả dụng. Biểu tượng được tạo cho dự án. Bản đầu chưa kèm Blender, FFmpeg, AssetRipper, FModel, CUE4Parse hoặc công cụ ngoài. Lựa chọn adapter sau khi có bundle hợp lệ và kiểm tra CLI, giấy phép và dữ liệu cần trao đổi.

## Tài liệu tham khảo MPK và tài nguyên Messiah

- [Quy ước tiếp tuyến glTF 2.0](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html#meshes).
- [Ghi chú cấu trúc mesh Messiah của Zhincore](https://github.com/Zhincore/wwm-messiah-tools/blob/main/docs/messiah-mesh.md).

- [Bố cục texture và mã kiểu pixel của Zhincore](https://github.com/Zhincore/wwm-messiah-tools/tree/main/texture/src).
- [ruzstd 0.8.2](https://crates.io/crates/ruzstd) (MIT) giải nén khung Zstandard và dùng twox-hash 2.1.5 (MIT) để đối chiếu checksum.
- [Cấu trúc khối ZSTD không mã hóa của Messiah](https://github.com/Zhincore/wwm-messiah-tools/blob/main/texture/src/ezst.rs).
- [RFC 8878](https://www.rfc-editor.org/rfc/rfc8878.html) mô tả đầu khung Zstandard và kích thước cửa sổ.

- [Cấu trúc khối ZZZ4 trong tài liệu rustydemon-mpk](https://docs.rs/rustydemon-mpk/latest/rustydemon_mpk/).

- [Mô tả trường và bộ đọc MPKINFO v3 của Zhincore](https://github.com/Zhincore/wwm-messiah-tools/blob/main/mpk/src/v3_parser.rs).
- [Mô tả bố cục MPKINFO v3 của wwm-mesh-tools](https://github.com/claytoncasey01/wwm-mesh-tools#appendix-resourcesmpkinfo-format).
