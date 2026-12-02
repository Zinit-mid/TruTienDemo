#[path = "../tests/fixture/rig.rs"]
mod fixture;

fn main() -> std::io::Result<()> {
    let target = std::env::args_os()
        .nth(1)
        .unwrap_or_else(|| "Mau-Chuyen-Dong.glb".into());
    std::fs::write(target, fixture::glb(true))
}
