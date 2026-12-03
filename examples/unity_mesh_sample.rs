#[path = "../tests/fixture/serialized.rs"]
mod serialized;
#[path = "../tests/fixture/unity.rs"]
mod unity;
#[path = "../tests/fixture/unity_mesh.rs"]
mod unity_mesh;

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
    let cab = serialized::pack(22, false, false, &[(43, 105, &mesh), (43, 106, &streamed)]);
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
