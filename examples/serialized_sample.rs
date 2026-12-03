#[path = "../tests/fixture/serialized.rs"]
mod serialized;
#[path = "../tests/fixture/unity.rs"]
mod unity;

fn main() -> anyhow::Result<()> {
    let output = std::env::args_os()
        .nth(1)
        .unwrap_or_else(|| "Mau-Unity-Doi-Tuong.bundle".into());
    let file = serialized::pack(
        22,
        false,
        false,
        &[
            (43, 105, b"Mesh object payload for directory testing"),
            (28, 206, b"Texture2D object payload for directory testing"),
            (
                74,
                307,
                b"AnimationClip object payload for directory testing",
            ),
        ],
    );
    std::fs::write(
        output,
        unity::pack(7, "2022.3.20f1", 0x203, &[("CAB-Mau", &file, 4)]),
    )?;
    Ok(())
}
