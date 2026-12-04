#[path = "../tests/fixture/rig.rs"]
mod fixture;

fn main() -> std::io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let target = args.next().unwrap_or_else(|| "Mau-Chuyen-Dong.glb".into());
    let sample = if args.next().is_some_and(|arg| arg == "--root-motion") {
        fixture::root_motion_glb()
    } else {
        fixture::glb(true)
    };
    std::fs::write(target, sample)
}
