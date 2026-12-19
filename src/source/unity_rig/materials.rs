// Unity 2022.3 player Material property sheet (class ID 21).
use super::{read_prefix, Directory, Reader, MAX_RENDERERS, MAX_RENDERER_PREFIX};
use crate::catalog::{Asset, Group, Origin, UnityObjectOrigin};
use anyhow::{ensure, Result};
use std::collections::HashMap;

pub(crate) struct SurfaceMaterial {
    pub name: String,
    pub color: [f32; 4],
    pub texture: Option<SurfaceTexture>,
}

pub(crate) struct SurfaceTexture {
    pub asset: Asset,
    pub uv: [f32; 4],
}

struct TextureSlot {
    id: i64,
    uv: [f32; 4],
}

pub(in crate::source) fn find(
    directory: Directory,
    mesh_id: i64,
    count: usize,
    mesh: &UnityObjectOrigin,
    modified_ns: Option<u64>,
    mut read: impl FnMut(u64, u64) -> Result<Vec<u8>>,
) -> Result<Vec<Option<SurfaceMaterial>>> {
    if count > 128 {
        return Ok(Vec::new());
    }
    let mut renderers = directory
        .objects
        .iter()
        .filter(|object| object.class_id == 137);
    let mut selected: Option<Vec<(i32, i64)>> = None;
    for object in renderers.by_ref().take(MAX_RENDERERS) {
        let bytes = read_prefix(&mut read, object, MAX_RENDERER_PREFIX)?;
        let mut reader = Reader::new(&bytes);
        let Ok(slots) = reader.renderer_material_slots() else {
            continue;
        };
        if reader.renderer_mesh_after_slots().ok() != Some((0, mesh_id)) {
            continue;
        }
        if slots.len() != count * 12 {
            return Ok(Vec::new());
        }
        let mut reader = Reader::new(slots);
        let pointers = (0..count)
            .map(|_| reader.pointer())
            .collect::<Result<Vec<_>>>()?;
        if selected.as_ref().is_some_and(|prior| prior != &pointers) {
            return Ok(Vec::new());
        }
        selected = Some(pointers);
    }
    if renderers.next().is_some() {
        return Ok(Vec::new());
    }
    if selected.is_none() {
        let mut filters = directory
            .objects
            .iter()
            .filter(|object| object.class_id == 33);
        let mut owners = std::collections::HashSet::new();
        for object in filters.by_ref().take(MAX_RENDERERS) {
            let bytes = read_prefix(&mut read, object, 24)?;
            let mut reader = Reader::new(&bytes);
            let Ok((go_file, go_id)) = reader.pointer() else {
                continue;
            };
            if go_file == 0 && go_id != 0 && reader.pointer().ok() == Some((0, mesh_id)) {
                owners.insert(go_id);
            }
        }
        if filters.next().is_none() && !owners.is_empty() {
            let mut mesh_renderers = directory
                .objects
                .iter()
                .filter(|object| object.class_id == 23);
            for object in mesh_renderers.by_ref().take(MAX_RENDERERS) {
                let bytes = read_prefix(&mut read, object, MAX_RENDERER_PREFIX)?;
                let mut head = Reader::new(&bytes);
                let Ok((go_file, go_id)) = head.pointer() else {
                    continue;
                };
                if go_file != 0 || !owners.contains(&go_id) {
                    continue;
                }
                let mut reader = Reader::new(&bytes);
                let Ok(slots) = reader.renderer_material_slots() else {
                    continue;
                };
                if slots.len() != count * 12 {
                    return Ok(Vec::new());
                }
                let mut reader = Reader::new(slots);
                let pointers = (0..count)
                    .map(|_| reader.pointer())
                    .collect::<Result<Vec<_>>>()?;
                if selected.as_ref().is_some_and(|prior| prior != &pointers) {
                    return Ok(Vec::new());
                }
                selected = Some(pointers);
            }
            if mesh_renderers.next().is_some() {
                return Ok(Vec::new());
            }
        }
    }
    let Some(selected) = selected else {
        return Ok(Vec::new());
    };
    let objects: HashMap<_, _> = directory
        .objects
        .iter()
        .filter(|o| matches!(o.class_id, 21 | 28))
        .map(|o| (o.path_id, o))
        .collect();
    let mut materials = Vec::with_capacity(count);
    for (file, id) in selected {
        let material = (|| {
            let object = objects
                .get(&id)
                .filter(|object| file == 0 && object.class_id == 21 && object.size <= 256 * 1024)?;
            let bytes = read(object.offset, object.size).ok()?;
            let (name, color, texture) = properties(&bytes).ok()?;
            let texture = texture.and_then(|slot| {
                let object = objects
                    .get(&slot.id)
                    .filter(|object| object.class_id == 28 && object.size <= 32 * 1024 * 1024)?;
                let asset = Asset {
                    id: format!("unity-material-texture-{}", object.path_id),
                    name: format!("Texture2D-{}", object.path_id),
                    group: Group::Image,
                    format: "UNITY TEXTURE2D".to_owned(),
                    origin: Origin::UnityObject(Box::new(UnityObjectOrigin {
                        source: mesh.source.clone(),
                        path_id: object.path_id,
                        class_id: object.class_id,
                        offset: object.offset,
                    })),
                    size: object.size,
                    modified_ns,
                    detail: None,
                    favorite: false,
                    custom_group: None,
                    sha256: None,
                };
                Some(SurfaceTexture { asset, uv: slot.uv })
            });
            Some(SurfaceMaterial {
                name,
                color,
                texture,
            })
        })();
        materials.push(material);
    }
    Ok(materials)
}

fn string<'a>(reader: &mut Reader<'a>) -> Result<&'a str> {
    let length = reader.count(4096)?;
    let value = std::str::from_utf8(reader.take(length)?)?;
    reader.take((4 - length % 4) % 4)?;
    Ok(value)
}

fn strings(reader: &mut Reader<'_>, width: usize) -> Result<()> {
    for _ in 0..reader.count(4096)? {
        for _ in 0..width {
            string(reader)?;
        }
    }
    Ok(())
}

fn properties(bytes: &[u8]) -> Result<(String, [f32; 4], Option<TextureSlot>)> {
    let mut reader = Reader::new(bytes);
    let name = string(&mut reader)?.to_owned();
    reader.take(12)?; // Shader pointer
    strings(&mut reader, 1)?; // Valid keywords
    strings(&mut reader, 1)?; // Invalid keywords
    reader.take(12)?; // Lightmap flags, instancing, double-sided GI, render queue
    strings(&mut reader, 2)?; // String tags
    strings(&mut reader, 1)?; // Disabled passes

    let mut base_map = None;
    let mut main_tex = None;
    for _ in 0..reader.count(4096)? {
        let key = string(&mut reader)?;
        let (file, id) = reader.pointer()?;
        let uv: [f32; 4] = vector(&mut reader)?;
        if file == 0 && id != 0 {
            match key {
                "_BaseMap" => base_map = Some(TextureSlot { id, uv }),
                "_MainTex" => main_tex = Some(TextureSlot { id, uv }),
                _ => {}
            }
        }
    }
    for _ in 0..2 {
        // Integer and float maps
        for _ in 0..reader.count(4096)? {
            string(&mut reader)?;
            reader.take(4)?;
        }
    }
    let mut base_color = None;
    let mut color = None;
    for _ in 0..reader.count(4096)? {
        let key = string(&mut reader)?;
        let rgba = vector(&mut reader)?.map(|v| v.clamp(0., 1.));
        match key {
            "_BaseColor" => base_color = Some(rgba),
            "_Color" => color = Some(rgba),
            _ => {}
        }
    }
    Ok((
        name,
        base_color.or(color).unwrap_or([1.; 4]),
        base_map.or(main_tex),
    ))
}

fn vector(reader: &mut Reader<'_>) -> Result<[f32; 4]> {
    let mut values = [0.; 4];
    for value in &mut values {
        *value = f32::from_le_bytes(reader.take(4)?.try_into()?);
        ensure!(value.is_finite(), "Material Unity có giá trị không hữu hạn");
    }
    Ok(values)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::SerializedSource;
    use crate::source::serialized::Object;
    use std::path::PathBuf;

    fn write_string(out: &mut Vec<u8>, value: &str) {
        out.extend_from_slice(&(value.len() as u32).to_le_bytes());
        out.extend_from_slice(value.as_bytes());
        while !out.len().is_multiple_of(4) {
            out.push(0);
        }
    }

    fn write_ptr(out: &mut Vec<u8>, file: i32, id: i64) {
        out.extend_from_slice(&file.to_le_bytes());
        out.extend_from_slice(&id.to_le_bytes());
    }

    #[test]
    fn finds_static_mesh_renderer_material_and_texture() -> Result<()> {
        let mut blob = Vec::new();
        let mut push = |class_id: i32, path_id: i64, data: &[u8]| -> Object {
            let offset = blob.len() as u64;
            blob.extend_from_slice(data);
            Object {
                path_id,
                offset,
                size: data.len() as u64,
                class_id,
            }
        };

        let mut filter = Vec::new();
        write_ptr(&mut filter, 0, 10); // GameObject 10
        write_ptr(&mut filter, 0, 100); // Mesh 100

        let mut renderer = Vec::new();
        write_ptr(&mut renderer, 0, 10); // GameObject 10
        renderer.resize(68, 0); // Renderer prefix
        renderer.extend_from_slice(&1_u32.to_le_bytes()); // 1 material slot
        write_ptr(&mut renderer, 0, 200); // Material 200

        let mut mat = Vec::new();
        write_string(&mut mat, "StaticMat");
        write_ptr(&mut mat, 0, 0); // Shader
        mat.extend_from_slice(&0_u32.to_le_bytes()); // Valid keywords
        mat.extend_from_slice(&0_u32.to_le_bytes()); // Invalid keywords
        mat.extend_from_slice(&[0; 12]); // Lightmap/instancing/queue
        mat.extend_from_slice(&0_u32.to_le_bytes()); // String tags
        mat.extend_from_slice(&0_u32.to_le_bytes()); // Disabled passes
        mat.extend_from_slice(&1_u32.to_le_bytes()); // 1 texture property
        write_string(&mut mat, "_BaseMap");
        write_ptr(&mut mat, 0, 300); // Texture2D 300
        for v in [1.0_f32, 1.0, 0.0, 0.0] {
            mat.extend_from_slice(&v.to_le_bytes());
        }
        mat.extend_from_slice(&0_u32.to_le_bytes()); // Ints
        mat.extend_from_slice(&0_u32.to_le_bytes()); // Floats
        mat.extend_from_slice(&1_u32.to_le_bytes()); // 1 color
        write_string(&mut mat, "_BaseColor");
        for v in [0.25_f32, 0.5, 0.75, 1.0] {
            mat.extend_from_slice(&v.to_le_bytes());
        }

        let directory = Directory {
            version: 22,
            engine: "2022.3.1f1".to_owned(),
            platform: 19,
            objects: vec![
                push(33, 50, &filter),
                push(23, 51, &renderer),
                push(21, 200, &mat),
                push(28, 300, &[0; 16]),
            ],
        };
        let mesh = UnityObjectOrigin {
            source: SerializedSource::File {
                path: PathBuf::from("test.assets"),
                size: blob.len() as u64,
            },
            path_id: 100,
            class_id: 43,
            offset: 0,
        };
        let found = find(directory, 100, 1, &mesh, None, |offset, size| {
            Ok(blob[offset as usize..(offset + size) as usize].to_vec())
        })?;
        assert_eq!(found.len(), 1);
        let surface = found[0].as_ref().expect("static material");
        assert_eq!(surface.name, "StaticMat");
        assert_eq!(surface.color, [0.25, 0.5, 0.75, 1.0]);
        let tex = surface.texture.as_ref().expect("base texture");
        assert_eq!(tex.asset.name, "Texture2D-300");
        Ok(())
    }
}
