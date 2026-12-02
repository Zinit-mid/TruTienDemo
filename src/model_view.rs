use eframe::{egui, egui_glow, glow};
use game_asset_studio::model::{
    AlphaMode, Appearance, MagFilter, MinFilter, Surface, SurfaceVertex, Texture, WrappingMode,
};
use glow::HasContext as _;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

static FRAME_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy)]
pub struct Camera {
    pub pitch: f32,
    pub yaw: f32,
    pub zoom: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            pitch: 0.30,
            yaw: -0.52,
            zoom: 1.0,
        }
    }
}

impl Camera {
    pub fn rotate(self) -> impl Fn([f32; 3]) -> [f32; 3] {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        move |[x, y, z]| {
            let forward = z * cy - x * sy;
            [
                x * cy + z * sy,
                y * cp - forward * sp,
                y * sp + forward * cp,
            ]
        }
    }

    pub fn scale(self, rect: egui::Rect) -> f32 {
        rect.width().min(rect.height()) * self.zoom * 0.68
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct DrawKey {
    material: Option<usize>,
    textured: bool,
    /// Đoạn thẳng của khung lưới thay vì tam giác.
    lines: bool,
}

struct Batch {
    key: DrawKey,
    start: i32,
    count: i32,
}

/// Dữ liệu đỉnh đã sẵn sàng cho GPU. Mỗi khung có `id` riêng để bộ vẽ chỉ tải lại
/// bộ đệm khi nội dung thay đổi.
pub struct Frame {
    id: u64,
    bytes: Vec<u8>,
    batches: Vec<Batch>,
    depth: f32,
}

impl Frame {
    fn empty() -> Self {
        Self {
            id: FRAME_ID.fetch_add(1, Ordering::Relaxed),
            bytes: Vec::new(),
            batches: Vec::new(),
            depth: 1.0,
        }
    }

    /// Khung lưới vẽ bằng GL_LINES, nhẹ hơn nhiều so với vẽ từng đoạn qua egui.
    pub fn wireframe(lines: &[[[f32; 3]; 2]], camera: Camera) -> Self {
        let rotate = camera.rotate();
        let mut frame = Self::empty();
        let key = DrawKey {
            material: None,
            textured: false,
            lines: true,
        };
        frame.bytes.reserve(lines.len() * 2 * 36);
        let start = 0;
        let mut count = 0;
        for &[a, b] in lines {
            let (a, b) = (rotate(a), rotate(b));
            if !a.iter().chain(&b).all(|v| v.is_finite()) {
                continue;
            }
            for point in [a, b] {
                frame.depth = frame.depth.max(point[2].abs());
                frame.bytes.extend(
                    point
                        .into_iter()
                        .chain([0.0; 2])
                        .chain([1.0; 4])
                        .flat_map(f32::to_ne_bytes),
                );
            }
            count += 2;
        }
        if count > 0 {
            frame.batches.push(Batch { key, start, count });
        }
        frame
    }

    pub fn new(surfaces: Vec<Surface>, appearance: &Appearance, camera: Camera) -> Self {
        let rotate = camera.rotate();
        let mut frame = Self::empty();
        let mut transparent = Vec::new();
        for surface in surfaces {
            let key = DrawKey {
                material: surface.material,
                textured: surface.textured,
                lines: false,
            };
            let blend = appearance.material(surface.material).alpha_mode == AlphaMode::Blend;
            for &[mut a, mut b, mut c] in surface.vertices.as_chunks::<3>().0 {
                for vertex in [&mut a, &mut b, &mut c] {
                    vertex.position = rotate(vertex.position);
                }
                if [a, b, c]
                    .iter()
                    .any(|v| v.position.iter().any(|value| !value.is_finite()))
                {
                    continue;
                }
                for v in [a, b, c] {
                    frame.depth = frame.depth.max(v.position[2].abs());
                }
                if blend {
                    let depth = a.position[2] / 3.0 + b.position[2] / 3.0 + c.position[2] / 3.0;
                    transparent.push((depth, key, [a, b, c]));
                } else {
                    frame.append(key, [a, b, c]);
                }
            }
        }
        transparent.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, key, triangle) in transparent {
            frame.append(key, triangle);
        }
        frame
    }

    fn append(&mut self, key: DrawKey, triangle: [SurfaceVertex; 3]) {
        if let Some(last) = self.batches.last_mut().filter(|batch| batch.key == key) {
            last.count += 3;
        } else {
            self.batches.push(Batch {
                key,
                start: (self.bytes.len() / 36) as i32,
                count: 3,
            });
        }
        self.bytes.extend(triangle.into_iter().flat_map(|v| {
            v.position
                .into_iter()
                .chain(v.uv)
                .chain(v.color)
                .flat_map(f32::to_ne_bytes)
        }));
    }
}

pub struct Renderer {
    program: glow::Program,
    buffer: glow::Buffer,
    array: glow::VertexArray,
    uniforms: Uniforms,
    white: glow::Texture,
    textures: HashMap<usize, glow::Texture>,
    preview_serial: Option<u64>,
    uploaded: Option<u64>,
}

struct Uniforms {
    scale: Option<glow::UniformLocation>,
    depth: Option<glow::UniformLocation>,
    image: Option<glow::UniformLocation>,
    color: Option<glow::UniformLocation>,
    emissive: Option<glow::UniformLocation>,
    mode: Option<glow::UniformLocation>,
    cutoff: Option<glow::UniformLocation>,
    unlit: Option<glow::UniformLocation>,
}

impl Renderer {
    pub fn new(gl: &glow::Context) -> Result<Self, String> {
        // Called only with the window's current context, on its UI thread.
        unsafe {
            let program = create_program(gl)?;
            let uniforms = Uniforms {
                scale: gl.get_uniform_location(program, "u_scale"),
                depth: gl.get_uniform_location(program, "u_depth"),
                image: gl.get_uniform_location(program, "u_image"),
                color: gl.get_uniform_location(program, "u_color"),
                emissive: gl.get_uniform_location(program, "u_emissive"),
                mode: gl.get_uniform_location(program, "u_mode"),
                cutoff: gl.get_uniform_location(program, "u_cutoff"),
                unlit: gl.get_uniform_location(program, "u_unlit"),
            };
            let buffer = gl
                .create_buffer()
                .inspect_err(|_| gl.delete_program(program))?;
            let array = gl.create_vertex_array().inspect_err(|_| {
                gl.delete_buffer(buffer);
                gl.delete_program(program);
            })?;
            let white = gl.create_texture().inspect_err(|_| {
                gl.delete_vertex_array(array);
                gl.delete_buffer(buffer);
                gl.delete_program(program);
            })?;
            gl.bind_vertex_array(Some(array));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(buffer));
            for (index, size, offset) in [(0, 3, 0), (1, 2, 12), (2, 4, 20)] {
                gl.enable_vertex_attrib_array(index);
                gl.vertex_attrib_pointer_f32(index, size, glow::FLOAT, false, 36, offset);
            }
            gl.bind_vertex_array(None);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
            gl.bind_texture(glow::TEXTURE_2D, Some(white));
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::SRGB8_ALPHA8 as i32,
                1,
                1,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(&[255; 4])),
            );
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_MIN_FILTER,
                glow::NEAREST as i32,
            );
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_MAG_FILTER,
                glow::NEAREST as i32,
            );
            gl.bind_texture(glow::TEXTURE_2D, None);
            Ok(Self {
                program,
                buffer,
                array,
                uniforms,
                white,
                textures: HashMap::new(),
                preview_serial: None,
                uploaded: None,
            })
        }
    }

    fn clear_textures(&mut self, gl: &glow::Context) {
        for (_, texture) in self.textures.drain() {
            unsafe { gl.delete_texture(texture) };
        }
    }

    pub fn destroy(&mut self, gl: &glow::Context) {
        self.clear_textures(gl);
        // on_exit runs once with the context current.
        unsafe {
            gl.delete_texture(self.white);
            gl.delete_vertex_array(self.array);
            gl.delete_buffer(self.buffer);
            gl.delete_program(self.program);
        }
    }

    fn draw(
        &mut self,
        gl: &glow::Context,
        mut info: egui::PaintCallbackInfo,
        serial: u64,
        appearance: &Appearance,
        frame: &Frame,
        scale: [f32; 2],
    ) {
        if frame.batches.is_empty() {
            return;
        }
        info.clip_rect = info.clip_rect.intersect(info.viewport);
        let clip = info.clip_rect_in_pixels();
        if clip.width_px <= 0 || clip.height_px <= 0 {
            return;
        }
        if self.preview_serial != Some(serial) {
            self.clear_textures(gl);
            self.preview_serial = Some(serial);
        }

        // egui restores its program, viewport, blend function, culling and depth test after the callback.
        unsafe {
            gl.scissor(
                clip.left_px,
                clip.from_bottom_px,
                clip.width_px,
                clip.height_px,
            );
            gl.depth_mask(true);
            gl.clear(glow::DEPTH_BUFFER_BIT);
            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::LEQUAL);
            gl.front_face(glow::CCW);
            gl.cull_face(glow::BACK);
            gl.active_texture(glow::TEXTURE0);
            gl.use_program(Some(self.program));
            gl.bind_vertex_array(Some(self.array));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.buffer));
            if self.uploaded != Some(frame.id) {
                gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &frame.bytes, glow::DYNAMIC_DRAW);
                self.uploaded = Some(frame.id);
            }
            let u = &self.uniforms;
            gl.uniform_2_f32(u.scale.as_ref(), scale[0], scale[1]);
            gl.uniform_1_f32(u.depth.as_ref(), frame.depth.recip() * 0.98);
            gl.uniform_1_i32(u.image.as_ref(), 0);
            for batch in &frame.batches {
                if batch.key.lines {
                    gl.bind_texture(glow::TEXTURE_2D, Some(self.white));
                    gl.disable(glow::CULL_FACE);
                    gl.disable(glow::BLEND);
                    gl.disable(glow::DEPTH_TEST);
                    gl.uniform_4_f32_slice(u.color.as_ref(), &LINE_COLOR);
                    gl.uniform_3_f32_slice(u.emissive.as_ref(), &[0.0; 3]);
                    gl.uniform_1_i32(u.mode.as_ref(), 0);
                    gl.uniform_1_i32(u.unlit.as_ref(), 1);
                    gl.draw_arrays(glow::LINES, batch.start, batch.count);
                    gl.enable(glow::DEPTH_TEST);
                    continue;
                }
                let material = appearance.material(batch.key.material);
                let texture = if batch.key.textured {
                    material.texture.and_then(|id| {
                        let pixels = appearance.textures.get(&id)?;
                        if let Some(texture) = self.textures.get(&id) {
                            return Some(*texture);
                        }
                        let texture = upload(gl, pixels)?;
                        self.textures.insert(id, texture);
                        Some(texture)
                    })
                } else {
                    None
                };
                gl.bind_texture(glow::TEXTURE_2D, Some(texture.unwrap_or(self.white)));
                if material.double_sided {
                    gl.disable(glow::CULL_FACE);
                } else {
                    gl.enable(glow::CULL_FACE);
                }
                let mode = match material.alpha_mode {
                    AlphaMode::Opaque => 0,
                    AlphaMode::Mask => 1,
                    AlphaMode::Blend => 2,
                };
                if mode == 2 {
                    gl.enable(glow::BLEND);
                    gl.blend_func_separate(
                        glow::ONE,
                        glow::ONE_MINUS_SRC_ALPHA,
                        glow::ONE,
                        glow::ONE_MINUS_SRC_ALPHA,
                    );
                    gl.depth_mask(false);
                } else {
                    gl.disable(glow::BLEND);
                    gl.depth_mask(true);
                }
                gl.uniform_4_f32_slice(u.color.as_ref(), &material.base_color);
                gl.uniform_3_f32_slice(u.emissive.as_ref(), &material.emissive);
                gl.uniform_1_i32(u.mode.as_ref(), mode);
                gl.uniform_1_f32(u.cutoff.as_ref(), material.alpha_cutoff);
                gl.uniform_1_i32(u.unlit.as_ref(), i32::from(material.unlit));
                gl.draw_arrays(glow::TRIANGLES, batch.start, batch.count);
            }
            gl.depth_mask(true);
            gl.depth_func(glow::LESS);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
        }
    }
}

/// Màu khung lưới (ACCENT của giao diện) ở không gian tuyến tính.
const LINE_COLOR: [f32; 4] = [0.105, 0.723, 0.468, 1.0];

pub fn paint(
    painter: &egui::Painter,
    rect: egui::Rect,
    renderer: Arc<Mutex<Renderer>>,
    serial: u64,
    appearance: Arc<Appearance>,
    frame: Arc<Frame>,
    camera: Camera,
) {
    let scale = camera.scale(rect) * 2.0;
    let scale = [scale / rect.width(), scale / rect.height()];
    let callback = egui_glow::CallbackFn::new(move |info, painter| {
        if let Ok(mut painter_3d) = renderer.lock() {
            painter_3d.draw(painter.gl(), info, serial, &appearance, &frame, scale);
        }
    });
    painter.add(egui::PaintCallback {
        rect,
        callback: Arc::new(callback),
    });
}

unsafe fn upload(gl: &glow::Context, texture: &Texture) -> Option<glow::Texture> {
    let (width, height) = texture.pixels.dimensions();
    let max = gl.get_parameter_i32(glow::MAX_TEXTURE_SIZE) as u32;
    if width > max || height > max {
        return None;
    }
    let id = gl.create_texture().ok()?;
    gl.bind_texture(glow::TEXTURE_2D, Some(id));
    gl.tex_image_2d(
        glow::TEXTURE_2D,
        0,
        glow::SRGB8_ALPHA8 as i32,
        width as i32,
        height as i32,
        0,
        glow::RGBA,
        glow::UNSIGNED_BYTE,
        glow::PixelUnpackData::Slice(Some(texture.pixels.as_raw())),
    );
    let wrap = |value| match value {
        WrappingMode::ClampToEdge => glow::CLAMP_TO_EDGE,
        WrappingMode::MirroredRepeat => glow::MIRRORED_REPEAT,
        WrappingMode::Repeat => glow::REPEAT,
    };
    let min = match texture.min {
        MinFilter::Nearest => glow::NEAREST,
        MinFilter::Linear => glow::LINEAR,
        MinFilter::NearestMipmapNearest => glow::NEAREST_MIPMAP_NEAREST,
        MinFilter::LinearMipmapNearest => glow::LINEAR_MIPMAP_NEAREST,
        MinFilter::NearestMipmapLinear => glow::NEAREST_MIPMAP_LINEAR,
        MinFilter::LinearMipmapLinear => glow::LINEAR_MIPMAP_LINEAR,
    };
    let mag = match texture.mag {
        MagFilter::Nearest => glow::NEAREST,
        MagFilter::Linear => glow::LINEAR,
    };
    for (name, value) in [
        (glow::TEXTURE_WRAP_S, wrap(texture.wrap_s)),
        (glow::TEXTURE_WRAP_T, wrap(texture.wrap_t)),
        (glow::TEXTURE_MIN_FILTER, min),
        (glow::TEXTURE_MAG_FILTER, mag),
    ] {
        gl.tex_parameter_i32(glow::TEXTURE_2D, name, value as i32);
    }
    if !matches!(texture.min, MinFilter::Nearest | MinFilter::Linear) {
        gl.generate_mipmap(glow::TEXTURE_2D);
    }
    Some(id)
}

unsafe fn create_program(gl: &glow::Context) -> Result<glow::Program, String> {
    let prefix = if gl.version().is_embedded {
        "#version 300 es\nprecision highp float;\n"
    } else {
        "#version 150\n"
    };
    let program = gl.create_program()?;
    for (kind, source) in [
        (glow::VERTEX_SHADER, VERTEX),
        (glow::FRAGMENT_SHADER, FRAGMENT),
    ] {
        let shader = gl
            .create_shader(kind)
            .inspect_err(|_| gl.delete_program(program))?;
        gl.shader_source(shader, &format!("{prefix}{source}"));
        gl.compile_shader(shader);
        if !gl.get_shader_compile_status(shader) {
            let error = gl.get_shader_info_log(shader);
            gl.delete_shader(shader);
            gl.delete_program(program);
            return Err(error);
        }
        gl.attach_shader(program, shader);
        gl.delete_shader(shader);
    }
    for (i, name) in ["a_position", "a_uv", "a_color"].into_iter().enumerate() {
        gl.bind_attrib_location(program, i as u32, name);
    }
    gl.link_program(program);
    if gl.get_program_link_status(program) {
        Ok(program)
    } else {
        let error = gl.get_program_info_log(program);
        gl.delete_program(program);
        Err(error)
    }
}

const VERTEX: &str = r#"
in vec3 a_position;
in vec2 a_uv;
in vec4 a_color;
uniform vec2 u_scale;
uniform float u_depth;
out vec3 v_position;
out vec2 v_uv;
out vec4 v_color;
void main() {
    v_position = a_position;
    v_uv = a_uv;
    v_color = a_color;
    gl_Position = vec4(a_position.xy * u_scale, -a_position.z * u_depth, 1.0);
}
"#;

const FRAGMENT: &str = r#"
in vec3 v_position;
in vec2 v_uv;
in vec4 v_color;
uniform sampler2D u_image;
uniform vec4 u_color;
uniform vec3 u_emissive;
uniform int u_mode;
uniform float u_cutoff;
uniform int u_unlit;
out vec4 output_color;
void main() {
    vec4 base = texture(u_image, v_uv) * u_color * v_color;
    if (u_mode == 1 && base.a < u_cutoff) discard;
    float lambert = 1.0;
    if (u_unlit == 0) {
        vec3 normal = normalize(cross(dFdx(v_position), dFdy(v_position)));
        vec3 light = normalize(vec3(-0.3, 0.65, 1.0));
        lambert = 0.44 + 0.56 * max(dot(normal, light), 0.0);
    }
    vec3 color = clamp(base.rgb * lambert + (u_unlit == 0 ? u_emissive : vec3(0.0)), 0.0, 1.0);
    vec3 srgb = mix(color * 12.92, 1.055 * pow(color, vec3(1.0 / 2.4)) - 0.055,
                    step(vec3(0.0031308), color));
    float alpha = u_mode == 2 ? base.a : 1.0;
    output_color = vec4(srgb * alpha, alpha);
}
"#;
