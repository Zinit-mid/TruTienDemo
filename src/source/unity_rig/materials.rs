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
