#[path = "../tests/fixture/serialized.rs"]
mod serialized;
#[path = "../tests/fixture/unity.rs"]
mod unity;
#[path = "../tests/fixture/unity_animation.rs"]
mod unity_animation;
#[path = "../tests/fixture/unity_mesh.rs"]
mod unity_mesh;
#[path = "../tests/fixture/unity_rig.rs"]
mod unity_rig;
#[path = "../tests/fixture/unity_texture.rs"]
mod unity_texture;

fn main() -> anyhow::Result<()> {
    let output = std::env::args_os()
        .nth(1)
        .unwrap_or_else(|| "Mau-Unity-Mesh.bundle".into());
    let mesh = unity_mesh::pack(false, 0, 3);
    let vertices = unity_mesh::vertex_data();
    let mut resource = b"mesh-res".to_vec();
    let streamed = unity_mesh::pack_stream(
        2022,
        "archive:/CAB-Mesh/CAB-Mesh.resS",
        resource.len() as u64,
        vertices.len() as u32,
    );
    resource.extend(vertices);
    let skin = unity_mesh::pack_skin(
        unity_mesh::SkinFixture {
            quantized: false,
            joint: 1,
            singular: false,
        },
        None,
    );
    let other_renderer = unity_rig::renderer(105, &[]);
    let renderer =
        unity_rig::renderer_with_materials(107, &[(0, 601), (0, 603)], &[(0, 201), (0, 202)]);
    let primary = unity_rig::material(
        "Hoa tiet",
        "_BaseMap",
        (0, 206),
        [1., 1., 1., 1.],
        [2., 1.25, 0.125, 0.25],
    );
    let secondary = unity_rig::material(
        "Mau xanh",
        "_MainTex",
        (0, 0),
        [0.2, 0.6, 1., 1.],
        [1., 1., 0., 0.],
    );
    let albedo = unity_texture::pack(
        true,
        unity_texture::Texture {
            width: 2,
            height: 2,
            format: 4,
            mips: 1,
            wrap_uv: [2, 1],
            stream: None,
            pixels: &[
                255, 65, 90, 255, 36, 178, 240, 255, 255, 187, 75, 255, 55, 209, 114, 255,
            ],
        },
    );
    let root = unity_rig::transform(501, 0, &[602]);
    let intermediate = unity_rig::transform(502, 601, &[603]);
    let child = unity_rig::positioned(503, 602, &[], [1.0, 1.5, 0.0]);
    let clip = unity_animation::clip("Reach", "Hips/Helper/Forearm", false);
    let root_name = unity_rig::game_object("Hips", 601);
    let intermediate_name = unity_rig::game_object("Helper", 602);
    let child_name = unity_rig::game_object("Forearm", 603);
    let dense = unity_animation::dense_clip("ReachDense", false, "Hips/Helper/Forearm");
    let stream = unity_animation::stream_clip("ReachStream", "Hips/Helper/Forearm", false);
    let euler = unity_animation::euler_clip("SpinEuler", "Hips/Helper/Forearm", 4, [0., 0., 360.]);
    use unity_animation::{generic_euler, GenericEuler};
    let forearm = "Hips/Helper/Forearm";
    let euler_stream = generic_euler("EulerStream", forearm, GenericEuler::Streamed);
    let euler_step = generic_euler("EulerStep", forearm, GenericEuler::Step);
    let euler_dense = generic_euler("EulerDense", forearm, GenericEuler::Dense);
    let euler_constant = generic_euler("EulerConstant", forearm, GenericEuler::Constant);
    let packed = unity_animation::packed_clip("ReachPacked", forearm, [12, 25, 38, 50]);
    let owner = unity_rig::game_object("Renderer", 604);
    let owner_transform = unity_rig::transform(500, 0, &[]);
    let cab = serialized::pack(
        22,
        false,
        false,
        &[
            (43, 105, &mesh),
            (43, 106, &streamed),
            (43, 107, &skin),
            (137, 701, &renderer),
            (137, 702, &other_renderer),
            (21, 201, &primary),
            (21, 202, &secondary),
            (28, 206, &albedo),
            (74, 801, &clip),
            (74, 802, &dense),
            (74, 803, &stream),
            (74, 804, &euler),
            (74, 805, &euler_stream),
            (74, 806, &euler_step),
            (74, 807, &euler_dense),
            (74, 808, &euler_constant),
            (74, 809, &packed),
            (4, 601, &root),
            (4, 602, &intermediate),
            (4, 603, &child),
            (4, 604, &owner_transform),
            (1, 500, &owner),
            (1, 501, &root_name),
            (1, 502, &intermediate_name),
            (1, 503, &child_name),
        ],
    );
    std::fs::write(
        output,
        unity::pack(
            7,
            "2022.3.20f1",
            0x203,
            &[("CAB-Mesh", &cab, 4), ("CAB-Mesh.resS", &resource, 0)],
        ),
    )?;
    Ok(())
}
