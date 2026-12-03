use super::MeshGlb;
use crate::{catalog::Asset, media, source};
use serde_json::{json, Value};
use std::{collections::HashMap, io::Cursor};

#[derive(Default)]
pub(super) struct SurfaceMaterials {
    slots: Vec<Option<MaterialSlot>>,
    materials: Vec<Value>,
    textures: Vec<Value>,
    images: Vec<Value>,
    samplers: Vec<[u32; 2]>,
}

#[derive(Clone, Copy)]
pub(super) struct MaterialSlot {
    pub(super) index: usize,
    pub(super) uv: Option<[f32; 4]>,
}

impl SurfaceMaterials {
    pub(super) fn collect(asset: &Asset, count: usize, uv: bool, glb: &mut MeshGlb) -> Self {
        let mut result = Self::default();
        let Ok(slots) = source::unity_mesh_materials(asset, count) else {
            return result;
        };
        let mut cache = HashMap::new();
        let mut remaining = 24 * 1024 * 1024;
        for slot in slots {
            let material = slot.map(|surface| {
                let mut pbr = json!({
                    "baseColorFactor": surface.color,
                    "metallicFactor": 0,
                    "roughnessFactor": 1,
                });
                let uv = surface.texture.filter(|_| uv).and_then(|texture| {
                    let index = (*cache.entry(texture.asset.id.clone()).or_insert_with(|| {
                        result.embed_texture(&texture.asset, glb, &mut remaining)
                    }))?;
                    pbr["baseColorTexture"] = json!({"index": index});
                    Some(texture.uv)
                });
                let index = result.materials.len();
                result.materials.push(json!({
                    "name": surface.name,
                    "doubleSided": true,
                    "pbrMetallicRoughness": pbr,
                }));
                MaterialSlot { index, uv }
            });
            result.slots.push(material);
        }
        result
    }

    fn embed_texture(
        &mut self,
        texture: &Asset,
        glb: &mut MeshGlb,
        remaining: &mut usize,
    ) -> Option<usize> {
        if *remaining == 0 || self.images.len() >= 32 {
            return None;
        }
        let (pixels, wrap_uv) = media::decode_unity_texture(texture).ok()?;
        if pixels.width() > 4096 || pixels.height() > 4096 {
            return None;
        }
        let mut encoded = Cursor::new(Vec::new());
        media::Format::Png.encode(pixels, &mut encoded).ok()?;
        let png = encoded.into_inner();
        *remaining = remaining.checked_sub(png.len())?;
        let view = glb.views.len();
        let start = glb.bin.len().next_multiple_of(4);
        glb.bin.resize(start, 0);
        glb.bin.extend(&png);
        glb.views
            .push(json!({"buffer":0, "byteOffset":start, "byteLength":png.len()}));
        glb.bin.resize(glb.bin.len().next_multiple_of(4), 0);
        let image = self.images.len();
        self.images
            .push(json!({"name":texture.name, "bufferView":view,"mimeType":"image/png"}));
        let index = self.textures.len();
        let wrap = wrap_uv.map(|mode| match mode {
            1 => 33071, // Clamp to edge
            2 => 33648, // Mirrored repeat
            _ => 10497, // Repeat, also the fallback for unsupported wrap modes
        });
        let sampler = self
            .samplers
            .iter()
            .position(|&entry| entry == wrap)
            .unwrap_or_else(|| {
                let index = self.samplers.len();
                self.samplers.push(wrap);
                index
            });
        self.textures
            .push(json!({"source":image, "sampler":sampler}));
        Some(index)
    }

    pub(super) fn slot(&self, slot: usize) -> Option<MaterialSlot> {
        self.slots.get(slot).copied().flatten()
    }

    pub(super) fn add_to_document(self, document: &mut Value) {
        if !self.materials.is_empty() {
            document["materials"] = json!(self.materials);
        }
        if !self.textures.is_empty() {
            document["textures"] = json!(self.textures);
            document["images"] = json!(self.images);
            document["samplers"] = Value::Array(
                self.samplers
                    .into_iter()
                    .map(|[u, v]| json!({"wrapS":u,"wrapT":v}))
                    .collect(),
            );
        }
    }
}
