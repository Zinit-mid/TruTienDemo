pub fn clip(name: &str, child: &str, weighted: bool) -> Vec<u8> {
    let mut bytes = Vec::new();
    string(&mut bytes, name);
    bytes.extend([1, 0, 1, 0]);
    word(&mut bytes, 1);
    let h = std::f32::consts::FRAC_1_SQRT_2;
    curve(&mut bytes, child, [[0., 0., 0., 1.], [0., 0., h, h]], false);
    bytes.extend([0; 8]); // Compressed rotation and Euler arrays
    word(&mut bytes, 1);
    curve(&mut bytes, "Hips", [[0., 0., 0.], [0.8, 0., 0.]], weighted);
    word(&mut bytes, 1);
    curve(&mut bytes, child, [[1., 1., 1.], [1.25, 1., 1.]], false);
    bytes.extend([0; 8]); // Float and PPtr curves
    bytes.extend(30.0f32.to_le_bytes());
    bytes.extend([0; 28]); // Wrap mode and bounds
    bytes.extend([0; 472]); // Empty muscle clip, bindings, flags and events (Unity 2022.3)
    bytes
}

fn curve<const N: usize>(bytes: &mut Vec<u8>, path: &str, keys: [[f32; N]; 2], weighted: bool) {
    word(bytes, 2);
    for (i, key) in keys.into_iter().enumerate() {
        bytes.extend((i as f32).to_le_bytes());
        for value in key {
            bytes.extend(value.to_le_bytes());
        }
        bytes.resize(bytes.len() + N * 8, 0); // In/out tangents
        word(bytes, u32::from(weighted));
        bytes.resize(bytes.len() + N * 8, 0); // In/out weights
    }
    bytes.extend([0; 12]);
    string(bytes, path);
}

fn string(bytes: &mut Vec<u8>, value: &str) {
    word(bytes, value.len() as u32);
    bytes.extend(value.as_bytes());
    bytes.resize(bytes.len().next_multiple_of(4), 0);
}

fn word(bytes: &mut Vec<u8>, value: u32) {
    bytes.extend(value.to_le_bytes());
}
