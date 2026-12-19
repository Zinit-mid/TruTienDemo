use eframe::{egui, egui_glow, glow};
use game_asset_studio::model::{
    AlphaMode, Appearance, MagFilter, MinFilter, Surface, SurfaceVertex, Texture, WrappingMode,
};
use glow::HasContext as _;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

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
}

struct Batch {
    key: DrawKey,
    start: i32,
    count: i32,
}

pub struct Frame {
    bytes: Vec<u8>,
    batches: Vec<Batch>,
    depth: f32,
}

impl Frame {
    pub fn new(surfaces: Vec<Surface>, appearance: &Appearance, camera: Camera) -> Self {
        let rotate = camera.rotate();
        let mut frame = Self {
            bytes: Vec::new(),
            batches: Vec::new(),
            depth: 1.0,
        };
        let mut transparent = Vec::new();
        for surface in surfaces {
            let key = DrawKey {
                material: surface.material,
                textured: surface.textured,
            };
            let blend = appearance.material(surface.material).alpha_mode == AlphaMode::Blend;
            for &[mut a, mut b, mut c] in surface.vertices.as_chunks::<3>().0 {
                for vertex in [&mut a, &mut b, &mut c] {
                    vertex.position = rotate(vertex.position);
                    if vertex.normal != [0.0; 3] {
                        vertex.normal = rotate(vertex.normal);
                    }
                    if vertex.tangent[0] != 0.0
                        || vertex.tangent[1] != 0.0
                        || vertex.tangent[2] != 0.0
                    {
                        let t = rotate([vertex.tangent[0], vertex.tangent[1], vertex.tangent[2]]);
                        vertex.tangent = [t[0], t[1], t[2], vertex.tangent[3]];
                    }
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
                start: (self.bytes.len() / 64) as i32,
                count: 3,
            });
        }
        self.bytes.extend(triangle.into_iter().flat_map(|v| {
            v.position
                .into_iter()
                .chain(v.normal)
                .chain(v.tangent)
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
    white_linear: glow::Texture,
    flat_normal: glow::Texture,
    textures: HashMap<(usize, bool), glow::Texture>,
    preview_serial: Option<u64>,
}

struct Uniforms {
    scale: Option<glow::UniformLocation>,
    depth: Option<glow::UniformLocation>,
    image: Option<glow::UniformLocation>,
    mr_image: Option<glow::UniformLocation>,
    normal_image: Option<glow::UniformLocation>,
    emissive_image: Option<glow::UniformLocation>,
    color: Option<glow::UniformLocation>,
    emissive: Option<glow::UniformLocation>,
    metallic: Option<glow::UniformLocation>,
    roughness: Option<glow::UniformLocation>,
    normal_scale: Option<glow::UniformLocation>,
    has_normal: Option<glow::UniformLocation>,
    mode: Option<glow::UniformLocation>,
    cutoff: Option<glow::UniformLocation>,
    unlit: Option<glow::UniformLocation>,
}

unsafe fn create_pixel_texture(
    gl: &glow::Context,
    internal: u32,
    rgba: [u8; 4],
) -> Result<glow::Texture, String> {
    let tex = gl.create_texture()?;
    gl.bind_texture(glow::TEXTURE_2D, Some(tex));
    gl.tex_image_2d(
        glow::TEXTURE_2D,
        0,
        internal as i32,
        1,
        1,
        0,
        glow::RGBA,
        glow::UNSIGNED_BYTE,
        glow::PixelUnpackData::Slice(Some(&rgba)),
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
    Ok(tex)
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
                mr_image: gl.get_uniform_location(program, "u_mr_image"),
                normal_image: gl.get_uniform_location(program, "u_normal_image"),
                emissive_image: gl.get_uniform_location(program, "u_emissive_image"),
                color: gl.get_uniform_location(program, "u_color"),
                emissive: gl.get_uniform_location(program, "u_emissive"),
                metallic: gl.get_uniform_location(program, "u_metallic"),
                roughness: gl.get_uniform_location(program, "u_roughness"),
                normal_scale: gl.get_uniform_location(program, "u_normal_scale"),
                has_normal: gl.get_uniform_location(program, "u_has_normal"),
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
            let white =
                create_pixel_texture(gl, glow::SRGB8_ALPHA8, [255; 4]).inspect_err(|_| {
                    gl.delete_vertex_array(array);
                    gl.delete_buffer(buffer);
                    gl.delete_program(program);
                })?;
            let white_linear =
                create_pixel_texture(gl, glow::RGBA8, [255; 4]).inspect_err(|_| {
                    gl.delete_texture(white);
                    gl.delete_vertex_array(array);
                    gl.delete_buffer(buffer);
                    gl.delete_program(program);
                })?;
            let flat_normal = create_pixel_texture(gl, glow::RGBA8, [128, 128, 255, 255])
                .inspect_err(|_| {
                    gl.delete_texture(white_linear);
                    gl.delete_texture(white);
                    gl.delete_vertex_array(array);
                    gl.delete_buffer(buffer);
                    gl.delete_program(program);
                })?;
            gl.bind_vertex_array(Some(array));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(buffer));
            for (index, size, offset) in [(0, 3, 0), (1, 3, 12), (2, 4, 24), (3, 2, 40), (4, 4, 48)]
            {
                gl.enable_vertex_attrib_array(index);
                gl.vertex_attrib_pointer_f32(index, size, glow::FLOAT, false, 64, offset);
            }
            gl.bind_vertex_array(None);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
            Ok(Self {
                program,
                buffer,
                array,
                uniforms,
                white,
                white_linear,
                flat_normal,
                textures: HashMap::new(),
                preview_serial: None,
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
            gl.delete_texture(self.flat_normal);
            gl.delete_texture(self.white_linear);
            gl.delete_texture(self.white);
            gl.delete_vertex_array(self.array);
            gl.delete_buffer(self.buffer);
            gl.delete_program(self.program);
        }
    }

    fn resolve_texture(
        &mut self,
        gl: &glow::Context,
        appearance: &Appearance,
        id: Option<usize>,
        srgb: bool,
    ) -> Option<glow::Texture> {
        let id = id?;
        if let Some(texture) = self.textures.get(&(id, srgb)) {
            return Some(*texture);
        }
        let pixels = appearance.textures.get(&id)?;
        let texture = unsafe { upload(gl, pixels, srgb) }?;
        self.textures.insert((id, srgb), texture);
        Some(texture)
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
            gl.use_program(Some(self.program));
            gl.bind_vertex_array(Some(self.array));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.buffer));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &frame.bytes, glow::STREAM_DRAW);
            gl.uniform_2_f32(self.uniforms.scale.as_ref(), scale[0], scale[1]);
            gl.uniform_1_f32(self.uniforms.depth.as_ref(), frame.depth.recip() * 0.98);
            gl.uniform_1_i32(self.uniforms.image.as_ref(), 0);
            gl.uniform_1_i32(self.uniforms.mr_image.as_ref(), 1);
            gl.uniform_1_i32(self.uniforms.normal_image.as_ref(), 2);
            gl.uniform_1_i32(self.uniforms.emissive_image.as_ref(), 3);
            for batch in &frame.batches {
                let material = appearance.material(batch.key.material);
                let base_tex = if batch.key.textured {
                    self.resolve_texture(gl, appearance, material.texture, true)
                } else {
                    None
                };
                let mr_tex = if batch.key.textured {
                    self.resolve_texture(gl, appearance, material.metallic_roughness_texture, false)
                } else {
                    None
                };
                let normal_tex = if batch.key.textured {
                    self.resolve_texture(gl, appearance, material.normal_texture, false)
                } else {
                    None
                };
                let emissive_tex = if batch.key.textured {
                    self.resolve_texture(gl, appearance, material.emissive_texture, true)
                } else {
                    None
                };
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, Some(base_tex.unwrap_or(self.white)));
                gl.active_texture(glow::TEXTURE1);
                gl.bind_texture(glow::TEXTURE_2D, Some(mr_tex.unwrap_or(self.white_linear)));
                gl.active_texture(glow::TEXTURE2);
                gl.bind_texture(
                    glow::TEXTURE_2D,
                    Some(normal_tex.unwrap_or(self.flat_normal)),
                );
                gl.active_texture(glow::TEXTURE3);
                gl.bind_texture(glow::TEXTURE_2D, Some(emissive_tex.unwrap_or(self.white)));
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
                let u = &self.uniforms;
                gl.uniform_4_f32_slice(u.color.as_ref(), &material.base_color);
                gl.uniform_3_f32_slice(u.emissive.as_ref(), &material.emissive);
                gl.uniform_1_f32(u.metallic.as_ref(), material.metallic);
                gl.uniform_1_f32(u.roughness.as_ref(), material.roughness);
                gl.uniform_1_f32(u.normal_scale.as_ref(), material.normal_scale);
                gl.uniform_1_i32(u.has_normal.as_ref(), i32::from(normal_tex.is_some()));
                gl.uniform_1_i32(u.mode.as_ref(), mode);
                gl.uniform_1_f32(u.cutoff.as_ref(), material.alpha_cutoff);
                gl.uniform_1_i32(u.unlit.as_ref(), i32::from(material.unlit));
                gl.draw_arrays(glow::TRIANGLES, batch.start, batch.count);
            }
            gl.active_texture(glow::TEXTURE0);
            gl.depth_mask(true);
            gl.depth_func(glow::LESS);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
        }
    }
}

pub fn paint(
    painter: &egui::Painter,
    rect: egui::Rect,
    renderer: Arc<Mutex<Renderer>>,
    serial: u64,
    appearance: Arc<Appearance>,
    frame: Frame,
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

unsafe fn upload(gl: &glow::Context, texture: &Texture, srgb: bool) -> Option<glow::Texture> {
    let (width, height) = texture.pixels.dimensions();
    let max = gl.get_parameter_i32(glow::MAX_TEXTURE_SIZE) as u32;
    if width > max || height > max {
        return None;
    }
    let id = gl.create_texture().ok()?;
    gl.bind_texture(glow::TEXTURE_2D, Some(id));
    let internal = if srgb {
        glow::SRGB8_ALPHA8
    } else {
        glow::RGBA8
    };
    gl.tex_image_2d(
        glow::TEXTURE_2D,
        0,
        internal as i32,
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
    for (i, name) in ["a_position", "a_normal", "a_tangent", "a_uv", "a_color"]
        .into_iter()
        .enumerate()
    {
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
in vec3 a_normal;
in vec4 a_tangent;
in vec2 a_uv;
in vec4 a_color;
uniform vec2 u_scale;
uniform float u_depth;
out vec3 v_position;
out vec3 v_normal;
out vec4 v_tangent;
out vec2 v_uv;
out vec4 v_color;
void main() {
    v_position = a_position;
    v_normal = a_normal;
    v_tangent = a_tangent;
    v_uv = a_uv;
    v_color = a_color;
    gl_Position = vec4(a_position.xy * u_scale, -a_position.z * u_depth, 1.0);
}
"#;

const FRAGMENT: &str = r#"
in vec3 v_position;
in vec3 v_normal;
in vec4 v_tangent;
in vec2 v_uv;
in vec4 v_color;
uniform sampler2D u_image;
uniform sampler2D u_mr_image;
uniform sampler2D u_normal_image;
uniform sampler2D u_emissive_image;
uniform vec4 u_color;
uniform vec3 u_emissive;
uniform float u_metallic;
uniform float u_roughness;
uniform float u_normal_scale;
uniform int u_has_normal;
uniform int u_mode;
uniform float u_cutoff;
uniform int u_unlit;
out vec4 output_color;

const float PI = 3.14159265359;

vec3 perturb_normal(vec3 n, vec3 pos, vec2 uv) {
    vec3 map_n = texture(u_normal_image, uv).xyz * 2.0 - 1.0;
    map_n.xy *= u_normal_scale;
    if (dot(v_tangent.xyz, v_tangent.xyz) > 1e-6) {
        vec3 t = normalize(v_tangent.xyz - n * dot(n, v_tangent.xyz));
        vec3 b = cross(n, t) * (v_tangent.w < 0.0 ? -1.0 : 1.0);
        return normalize(t * map_n.x + b * map_n.y + n * map_n.z);
    }
    vec3 dp1 = dFdx(pos);
    vec3 dp2 = dFdy(pos);
    vec2 duv1 = dFdx(uv);
    vec2 duv2 = dFdy(uv);
    vec3 dp2perp = cross(dp2, n);
    vec3 dp1perp = cross(n, dp1);
    vec3 t = dp2perp * duv1.x + dp1perp * duv2.x;
    vec3 b = dp2perp * duv1.y + dp1perp * duv2.y;
    float invmax = inversesqrt(max(dot(t, t), dot(b, b)) + 1e-8);
    return normalize(t * (invmax * map_n.x) + b * (invmax * map_n.y) + n * map_n.z);
}

vec3 pbr_light(vec3 n, vec3 v, vec3 l, vec3 radiance, vec3 albedo, float metallic, float roughness) {
    vec3 h = normalize(v + l);
    float n_dot_l = max(dot(n, l), 0.0);
    float n_dot_v = max(dot(n, v), 1e-4);
    float n_dot_h = max(dot(n, h), 0.0);
    float v_dot_h = max(dot(v, h), 0.0);
    float a = roughness * roughness;
    float a2 = a * a;
    float denom = n_dot_h * n_dot_h * (a2 - 1.0) + 1.0;
    float d = a2 / (PI * denom * denom + 1e-6);
    float k = ((roughness + 1.0) * (roughness + 1.0)) * 0.125;
    float gv = n_dot_v / (n_dot_v * (1.0 - k) + k);
    float gl_v = n_dot_l / (n_dot_l * (1.0 - k) + k);
    vec3 f0 = mix(vec3(0.04), albedo, metallic);
    vec3 f = f0 + (1.0 - f0) * pow(1.0 - v_dot_h, 5.0);
    vec3 spec = (d * gv * gl_v * f) / (4.0 * n_dot_v * n_dot_l + 1e-4);
    vec3 kd = (1.0 - f) * (1.0 - metallic);
    return (kd * albedo / PI + spec) * radiance * n_dot_l;
}

void main() {
    vec4 base = texture(u_image, v_uv) * u_color * v_color;
    if (u_mode == 1 && base.a < u_cutoff) discard;
    vec3 color = base.rgb;
    if (u_unlit == 0) {
        vec3 n = dot(v_normal, v_normal) > 1e-6
            ? normalize(v_normal)
            : normalize(cross(dFdx(v_position), dFdy(v_position)));
        if (!gl_FrontFacing) n = -n;
        if (u_has_normal != 0) {
            n = perturb_normal(n, v_position, v_uv);
        }
        vec4 mr = texture(u_mr_image, v_uv);
        float roughness = clamp(mr.g * u_roughness, 0.04, 1.0);
        float metallic = clamp(mr.b * u_metallic, 0.0, 1.0);
        vec3 v = vec3(0.0, 0.0, 1.0);
        vec3 key_l = normalize(vec3(-0.3, 0.65, 1.0));
        vec3 fill_l = normalize(vec3(0.55, -0.25, 0.7));
        vec3 direct = pbr_light(n, v, key_l, vec3(2.2), base.rgb, metallic, roughness)
                    + pbr_light(n, v, fill_l, vec3(0.7), base.rgb, metallic, roughness);
        vec3 f0 = mix(vec3(0.04), base.rgb, metallic);
        vec3 ambient = base.rgb * (1.0 - metallic) * 0.34 + f0 * (0.22 * (1.0 - roughness * 0.5));
        vec3 emissive = texture(u_emissive_image, v_uv).rgb * u_emissive;
        color = clamp(ambient + direct + emissive, 0.0, 1.0);
    }
    vec3 srgb = mix(color * 12.92, 1.055 * pow(color, vec3(1.0 / 2.4)) - 0.055,
                    step(vec3(0.0031308), color));
    float alpha = u_mode == 2 ? base.a : 1.0;
    output_color = vec4(srgb * alpha, alpha);
}
"#;
