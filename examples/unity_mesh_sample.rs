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
    let cab = serialized::pack(22, false, false, &[(43, 105, &mesh)]);
    std::fs::write(
        output,
        unity::pack(7, "2022.3.20f1", 0x203, &[("CAB-Mesh", &cab, 4)]),
    )?;
    Ok(())
}
