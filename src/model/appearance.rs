use super::read_dependency;
use crate::catalog::Asset;
use anyhow::{anyhow, ensure, Context, Result};
use gltf::image::Source;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, RgbaImage};
use std::collections::{HashMap, HashSet};
use std::io::Cursor;

pub use gltf::material::AlphaMode;
pub use gltf::texture::{MagFilter, MinFilter, WrappingMode};

const IMAGE_LIMIT: u64 = 24 * 1024 * 1024;
const PIXEL_BUDGET: u64 = 16 * 1024 * 1024;
const TEXTURE_LIMIT: usize = 64;

pub struct Texture {
    pub pixels: RgbaImage,
    pub wrap_s: WrappingMode,
    pub wrap_t: WrappingMode,
    pub mag: MagFilter,
    pub min: MinFilter,
}

pub struct Material {
    pub base_color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    pub normal_scale: f32,
    pub emissive: [f32; 3],
    pub texture: Option<usize>,
    pub metallic_roughness_texture: Option<usize>,
    pub normal_texture: Option<usize>,
    pub emissive_texture: Option<usize>,
    pub alpha_mode: AlphaMode,
    pub alpha_cutoff: f32,
    pub double_sided: bool,
    pub unlit: bool,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            base_color: [1.0; 4],
            metallic: 0.0,
            roughness: 0.85,
            normal_scale: 1.0,
            emissive: [0.0; 3],
            texture: None,
            metallic_roughness_texture: None,
            normal_texture: None,
            emissive_texture: None,
            alpha_mode: AlphaMode::Opaque,
            alpha_cutoff: 0.5,
            double_sided: false,
            unlit: false,
        }
    }
}

#[derive(Default)]
pub struct Appearance {
    materials: HashMap<usize, Material>,
    default: Material,
    pub textures: HashMap<usize, Texture>,
}

impl Appearance {
    pub fn material(&self, index: Option<usize>) -> &Material {
        index
            .and_then(|id| self.materials.get(&id))
            .unwrap_or(&self.default)
    }

    pub(super) fn read(
        asset: &Asset,
        doc: &gltf::Document,
        buffers: &[Vec<u8>],
        used: &HashSet<usize>,
    ) -> (Self, Vec<String>) {
        let mut result = Self::default();
        // Unity Mesh objects do not carry the renderer's material.
        result.default.double_sided = super::is_unity_mesh(asset);
        let mut warnings = Vec::new();
        let mut attempted = HashSet::new();
        let mut budget = PIXEL_BUDGET;
        let mut load_texture = |texture: Option<gltf::Texture<'_>>| -> Option<usize> {
            let texture = texture?;
            let index = texture.index();
            if attempted.insert(index) {
                if attempted.len() <= TEXTURE_LIMIT {
                    match read_texture(asset, &texture, buffers, budget) {
                        Ok(value) => {
                            budget -=
                                u64::from(value.pixels.width()) * u64::from(value.pixels.height());
                            result.textures.insert(index, value);
                        }
                        Err(error) => warnings.push(format!("Texture #{}: {error:#}", index + 1)),
                    }
                } else if attempted.len() == TEXTURE_LIMIT + 1 {
                    warnings.push(format!(
                        "Chỉ đọc tối đa {TEXTURE_LIMIT} texture cho khung xem"
                    ));
                }
            }
            result.textures.contains_key(&index).then_some(index)
        };
        for material in doc
            .materials()
            .filter(|item| item.index().is_some_and(|id| used.contains(&id)))
        {
            let pbr = material.pbr_metallic_roughness();
            let texture = load_texture(pbr.base_color_texture().map(|info| info.texture()));
            let metallic_roughness_texture =
                load_texture(pbr.metallic_roughness_texture().map(|info| info.texture()));
            let normal = material.normal_texture();
            let normal_scale = normal
                .as_ref()
                .map_or(1.0, gltf::material::NormalTexture::scale);
            let normal_texture = load_texture(normal.map(|info| info.texture()));
            let emissive_texture =
                load_texture(material.emissive_texture().map(|info| info.texture()));
            result.materials.insert(
                material.index().unwrap(),
                Material {
                    base_color: pbr.base_color_factor(),
                    metallic: pbr.metallic_factor().clamp(0.0, 1.0),
                    roughness: pbr.roughness_factor().clamp(0.0, 1.0),
                    normal_scale: if normal_scale.is_finite() {
                        normal_scale
                    } else {
                        1.0
                    },
                    emissive: material.emissive_factor(),
                    texture,
                    metallic_roughness_texture,
                    normal_texture,
                    emissive_texture,
                    alpha_mode: material.alpha_mode(),
                    alpha_cutoff: material.alpha_cutoff().unwrap_or(0.5),
                    double_sided: material.double_sided(),
                    unlit: material.unlit(),
                },
            );
        }
        (result, warnings)
    }
}

fn read_texture(
    asset: &Asset,
    texture: &gltf::Texture<'_>,
    buffers: &[Vec<u8>],
    budget: u64,
) -> Result<Texture> {
    let owned;
    let bytes = match texture.source().source() {
        Source::View { view, .. } => {
            let end = view
                .offset()
                .checked_add(view.length())
                .ok_or_else(|| anyhow!("Vùng ảnh không hợp lệ"))?;
            buffers
                .get(view.buffer().index())
                .and_then(|buffer| buffer.get(view.offset()..end))
                .ok_or_else(|| anyhow!("Vùng ảnh nằm ngoài bộ đệm"))?
        }
        Source::Uri { uri, .. } => {
            owned = read_dependency(asset, uri, IMAGE_LIMIT)?;
            owned.as_slice()
        }
    };
    ensure!(bytes.len() as u64 <= IMAGE_LIMIT, "Ảnh nén vượt 24 MiB");
    let format = image::guess_format(bytes).context("Không nhận diện được ảnh")?;
    ensure!(
        matches!(format, ImageFormat::Jpeg | ImageFormat::Png),
        "Khung xem hỗ trợ texture PNG hoặc JPEG"
    );
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let decoder = reader.into_decoder()?;
    let (width, height) = decoder.dimensions();
    ensure!(
        width <= 4096 && height <= 4096 && u64::from(width) * u64::from(height) <= budget,
        "Ảnh vượt giới hạn kích thước hoặc ngân sách texture"
    );
    let pixels = DynamicImage::from_decoder(decoder)
        .context("Không đọc được ảnh texture")?
        .into_rgba8();
    let sampler = texture.sampler();
    Ok(Texture {
        pixels,
        wrap_s: sampler.wrap_s(),
        wrap_t: sampler.wrap_t(),
        mag: sampler.mag_filter().unwrap_or(MagFilter::Linear),
        min: sampler
            .min_filter()
            .unwrap_or(MinFilter::LinearMipmapLinear),
    })
}
