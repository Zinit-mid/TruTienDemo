# Bản đồ repo

| Vị trí | Dấu mốc |
|---|---|
| src/main.rs | Điểm khởi động eframe, biểu tượng và vị trí dữ liệu |
| src/studio.rs | Studio, View, Preview, Worker, bộ lọc, timeline và chủ đề |
| src/source.rs | detect, scan, read, bytes, copy_and_hash |
| src/catalog.rs | Asset, Group, Origin, database, preferences, backup |
| src/jobs.rs | Job, Control, execute, export, sprites |
| src/media.rs | decode, Format, Grid, Frame |
| src/media/unity_texture.rs | Giải mã ảnh Texture2D nhúng hoặc lưu ở tệp dữ liệu đi kèm |
| src/media/bc.rs | Giải mã BC dùng chung cho CTEX và Texture2D |
| examples/unity_texture_sample.rs | Gói mẫu Texture2D nhúng và .resS |
| src/media/ctex.rs | Header GST2, mipmap và giải mã texture Godot CTEX |
| src/model/unity_mesh/skin.rs | Bind pose, trọng số và chỉ mục xương Unity khi xuất GLB |
| src/model/unity_mesh.rs | Đọc mesh Unity tĩnh với đỉnh nhúng hoặc lưu ngoài và tạo GLB |
| examples/unity_mesh_sample.rs | Gói UnityFS mẫu chứa mesh có đỉnh nhúng và lưu ngoài |
| src/model.rs | preview, inspect, read_buffers và metadata |
| src/source/stored_archive.rs | Quake PAK, Valve VPK, tệp đi kèm và CRC-32 |
| src/media/vtf.rs | Đọc texture 2D Valve VTF |
| src/source/pck.rs | Danh mục Godot PCK và kiểm tra dữ liệu entry |
| src/source/unity_rig/materials.rs | Tìm slot Material và Texture2D của SkinnedMeshRenderer Unity 2022.3 |
| src/model/unity_mesh/materials.rs | Nhúng vật liệu màu cơ bản và PNG vào GLB |
| src/source/unity_animation.rs | Curve Legacy, binding Generic, DenseClip và ConstantClip của AnimationClip Unity |
| src/source/unity_animation/euler.rs | Đọc Euler Legacy và chuyển Euler Legacy/Generic thành khóa quaternion |
| src/source/unity_animation/packed_rotation.rs | Giải mã mốc thời gian và khóa quaternion nén trong clip Unity Legacy |
| src/source/unity_animation/streamed.rs | Đọc khóa thưa và dựng nội suy cubic hoặc step cho StreamedClip |
| src/source/unity_rig.rs | Tìm renderer của Mesh và khôi phục tên, quan hệ xương |
| src/source/serialized.rs | Danh mục đối tượng Unity SerializedFile |
| examples/serialized_sample.rs | Gói UnityFS mẫu với danh mục Mesh, Texture2D và AnimationClip |
| src/source/unity.rs | Danh mục UnityFS và đọc tệp qua các khối dữ liệu |
| examples/unity_sample.rs | Tạo gói UnityFS mẫu chứa PNG và GLB |
| examples/pck_sample.rs | Tạo gói PCK mẫu chứa CTEX, ảnh và GLB |
| src/model/appearance.rs | Vật liệu, sampler và giải mã texture màu gốc |
| src/model_view.rs | Vẽ bề mặt và alpha trong khung xem OpenGL |
| src/model/motion.rs | Scene, Clip, Track, lấy mẫu tư thế và skinning |
| tests/fixture/rig.rs | Tạo GLB mẫu có bốn clip |
| tests/pipeline.rs | ZIP, RGBA, hồ sơ xuất, DB, khôi phục tác vụ và GLB |
| .github/workflows/windows.yml | Kiểm tra và build Windows x64 |

| src/studio/release_manager.rs | Dọn Release GitHub theo số bản giữ lại, xác nhận thủ công |
