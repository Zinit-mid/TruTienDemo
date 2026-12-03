pub fn clip(name: &str, child: &str, weighted: bool) -> Vec<u8> {
    let mut bytes = Vec::new();
    string(&mut bytes, name);
    bytes.extend([1, 0, 1, 0]);
    word(&mut bytes, 1);
    let h = std::f32::consts::FRAC_1_SQRT_2;
    curve(
        &mut bytes,
        child,
        [[0., 0., 0., 1.], [0., 0., h, h]],
        false,
        4,
    );
    bytes.extend([0; 8]); // Compressed rotation and Euler arrays
    word(&mut bytes, 1);
    curve(
        &mut bytes,
        "Hips",
        [[0., 0., 0.], [0.8, 0., 0.]],
        weighted,
        4,
    );
    word(&mut bytes, 1);
    curve(&mut bytes, child, [[1., 1., 1.], [1.25, 1., 1.]], false, 4);
    legacy_end(&mut bytes);
    bytes
}

pub fn euler_clip(name: &str, child: &str, order: u32, end: [f32; 3]) -> Vec<u8> {
    let mut bytes = Vec::new();
    string(&mut bytes, name);
    bytes.extend([1, 0, 1, 0]);
    bytes.extend([0; 8]); // Quaternion and compressed rotation arrays
    word(&mut bytes, 1);
    curve(&mut bytes, child, [[0.; 3], end], false, order);
    bytes.extend([0; 8]); // Position and scale arrays
    legacy_end(&mut bytes);
    bytes
}

pub fn packed_clip(name: &str, child: &str, deltas: [u8; 4]) -> Vec<u8> {
    let mut bytes = Vec::new();
    string(&mut bytes, name);
    bytes.extend([1, 1, 1, 0]); // Legacy, compressed, high quality
    word(&mut bytes, 0);
    word(&mut bytes, 1);
    string(&mut bytes, child);

    word(&mut bytes, 4);
    let ticks = u32::from(deltas[0])
        | (u32::from(deltas[1]) << 6)
        | (u32::from(deltas[2]) << 12)
        | (u32::from(deltas[3]) << 18);
    word(&mut bytes, 3);
    bytes.extend(&ticks.to_le_bytes()[..3]);
    bytes.extend([0, 6, 0, 0, 0]); // Alignment and time bit width

    word(&mut bytes, 4);
    word(&mut bytes, 16);
    let h = std::f32::consts::FRAC_1_SQRT_2;
    for (flags, values) in [
        (3, [0., 0., 0., 1.]),
        (2, [0., 0., h, h]),
        (4, [-h, 0., 0., -h]),
        (1, [0., 1., 0., 0.]),
    ] {
        word(&mut bytes, pack_rotation(flags, values));
    }

    word(&mut bytes, 16); // Packed slopes with nonempty aligned data
    bytes.extend(2f32.to_le_bytes());
    bytes.extend((-1f32).to_le_bytes());
    word(&mut bytes, 4);
    bytes.extend([0x39, 0x93, 0xA5, 0x5A]);
    bytes.extend([2, 0, 0, 0]);
    word(&mut bytes, 2); // Pre-infinity
    word(&mut bytes, 2); // Post-infinity

    word(&mut bytes, 0); // No Euler curve
    word(&mut bytes, 1);
    curve(&mut bytes, "Hips", [[0.; 3], [0.8, 0., 0.]], false, 4);
    word(&mut bytes, 0); // No scale curve
    legacy_end(&mut bytes);
    bytes
}

fn pack_rotation(flags: u32, values: [f32; 4]) -> u32 {
    let mut word = flags;
    let mut offset = 3;
    let omitted = (flags & 3) as usize;
    for (index, value) in values.into_iter().enumerate() {
        if index != omitted {
            let width = if index == (omitted + 1) % 4 { 9 } else { 10 };
            let code = ((value + 1.) * (0.5 * ((1 << width) - 1) as f32)).round() as u32;
            word |= code << offset;
            offset += width;
        }
    }
    word
}

fn legacy_end(bytes: &mut Vec<u8>) {
    bytes.extend([0; 8]); // Float and PPtr curves
    bytes.extend(30.0f32.to_le_bytes());
    bytes.extend([0; 28]); // Wrap mode and bounds
    bytes.extend([0; 472]); // Empty muscle clip, bindings, flags and events (Unity 2022.3)
}

fn curve<const N: usize>(
    bytes: &mut Vec<u8>,
    path: &str,
    keys: [[f32; N]; 2],
    weighted: bool,
    order: u32,
) {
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
    for flag in [2, 2, order] {
        word(bytes, flag);
    }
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

pub fn stream_clip(name: &str, child_path: &str, step: bool) -> Vec<u8> {
    let mut stream = Vec::new();
    stream_frame(&mut stream, f32::NEG_INFINITY, &[(0, [0., 0., 0., 9.])]);
    let x = if step { [0.; 4] } else { [-2., 3., 0., 0.] };
    stream_frame(
        &mut stream,
        0.,
        &[(0, x), (1, [0., 0., 0., 0.25]), (2, [0.; 4])],
    );
    stream_frame(&mut stream, 0.5, &[(1, [0., 0., 0., 0.25])]);
    stream_frame(&mut stream, 1., &[(0, [0., 0., 0., 1.])]);
    stream_frame(&mut stream, f32::INFINITY, &[]);
    generic_clip(name, child_path, Some(&stream), 3, !step)
}

fn stream_frame(bytes: &mut Vec<u8>, time: f32, keys: &[(u32, [f32; 4])]) {
    bytes.extend(time.to_le_bytes());
    word(bytes, keys.len() as u32);
    for (index, coefficients) in keys {
        word(bytes, *index);
        for coefficient in coefficients {
            bytes.extend(coefficient.to_le_bytes());
        }
    }
}

pub fn dense_clip(name: &str, malformed_stream: bool, child_path: &str) -> Vec<u8> {
    generic_clip(name, child_path, None, u32::from(malformed_stream), true)
}

fn generic_clip(
    name: &str,
    child_path: &str,
    stream: Option<&[u8]>,
    stream_width: u32,
    dense: bool,
) -> Vec<u8> {
    let h = std::f32::consts::FRAC_1_SQRT_2;
    let frames = [
        [0., 0., 0., 0., 0., 0., 1.],
        [0.3, 0., 0., 0., 0., h, h],
        [1., 0., 0., 0., 0., -1., 0.],
    ];
    let first = if stream.is_some() { 3 } else { 0 };
    let mut bindings = vec![("Hips", 1)];
    let dense_frames = if dense {
        bindings.push((child_path, 2));
        frames
            .iter()
            .map(|frame| &frame[first..])
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    bindings.push((child_path, 3));
    pack_generic(
        name,
        (stream.unwrap_or_default(), stream_width),
        &dense_frames,
        &[1.25, 1., 1.],
        &bindings,
    )
}

#[derive(Clone, Copy)]
pub enum GenericEuler {
    Streamed,
    Step,
    Dense,
    Constant,
}

pub fn generic_euler(name: &str, child_path: &str, storage: GenericEuler) -> Vec<u8> {
    let mut stream = Vec::new();
    let mut bindings = Vec::new();
    let mut dense: Vec<&[f32]> = Vec::new();
    let mut constants = Vec::new();
    let stream_width = match storage {
        GenericEuler::Streamed => {
            stream_frame(&mut stream, f32::NEG_INFINITY, &[]);
            stream_frame(
                &mut stream,
                0.,
                &[
                    (0, [-180., 270., 0., 0.]),
                    (1, [0., 0., 60., 0.]),
                    (2, [-720., 1080., 0., 0.]),
                ],
            );
            stream_frame(&mut stream, 0.5, &[(1, [0., 0., 60., 30.])]);
            stream_frame(
                &mut stream,
                1.,
                &[
                    (0, [0., 0., 0., 90.]),
                    (1, [0., 0., 0., 60.]),
                    (2, [0., 0., 0., 360.]),
                ],
            );
            stream_frame(&mut stream, f32::INFINITY, &[]);
            3
        }
        GenericEuler::Step => {
            stream_frame(&mut stream, 0., &[(0, [0.; 4]), (1, [0.; 4]), (2, [0.; 4])]);
            stream_frame(&mut stream, 0.5, &[(2, [0., 0., 0., 180.])]);
            stream_frame(&mut stream, 1., &[(1, [0., 0., 0., 60.])]);
            3
        }
        GenericEuler::Dense => {
            stream_frame(
                &mut stream,
                0.,
                &[(0, [0., 0., 1., 0.]), (1, [0.; 4]), (2, [0.; 4])],
            );
            stream_frame(&mut stream, 1., &[(0, [0., 0., 0., 1.])]);
            bindings.push(("Hips", 1));
            dense.extend([&[0., 0., 0.][..], &[0., 0., 180.], &[0., 0., 360.]]);
            3
        }
        GenericEuler::Constant => {
            constants.extend([90., 60., 120.]);
            0
        }
    };
    bindings.extend([(child_path, 4), (child_path, 3)]);
    constants.extend([1.25, 1., 1.]);
    pack_generic(name, (&stream, stream_width), &dense, &constants, &bindings)
}

fn pack_generic(
    name: &str,
    (stream_data, stream_width): (&[u8], u32),
    dense: &[&[f32]],
    constants: &[f32],
    bindings: &[(&str, u32)],
) -> Vec<u8> {
    let mut bytes = Vec::new();
    string(&mut bytes, name);
    bytes.extend([0, 0, 1, 0]); // Generic, uncompressed, high quality
    bytes.extend([0; 28]); // Empty explicit curve arrays
    bytes.extend(2.0f32.to_le_bytes());
    bytes.extend([0; 28]); // Wrap mode and bounds
    let mut muscle = vec![0; 372]; // Empty HumanPose arrays and root motion transforms
    word(&mut muscle, (stream_data.len() / 4) as u32);
    muscle.extend(stream_data);
    word(&mut muscle, stream_width);
    if let Some(first) = dense.first() {
        word(&mut muscle, dense.len() as u32);
        word(&mut muscle, first.len() as u32);
        muscle.extend(2.0f32.to_le_bytes());
        muscle.extend(0.25f32.to_le_bytes());
        word(&mut muscle, (dense.len() * first.len()) as u32);
        for &frame in dense {
            for &sample in frame {
                muscle.extend(sample.to_le_bytes());
            }
        }
    } else {
        muscle.extend([0; 20]); // Empty DenseClip
    }
    word(&mut muscle, constants.len() as u32);
    for sample in constants {
        muscle.extend(sample.to_le_bytes());
    }
    muscle.extend(0.25f32.to_le_bytes());
    muscle.extend(1.25f32.to_le_bytes());
    muscle.extend([0; 40]); // Remaining timing, empty arrays and flags
    word(&mut bytes, muscle.len() as u32);
    bytes.extend(muscle);
    word(&mut bytes, bindings.len() as u32);
    for &(path, attribute) in bindings {
        word(&mut bytes, crc32fast::hash(path.as_bytes()));
        word(&mut bytes, attribute);
        bytes.extend([0; 12]); // Script pointer
        word(&mut bytes, 4); // Transform
        bytes.extend([0; 4]); // Generic flags
    }
    bytes.extend([0; 12]); // Object mapping, clip flags and events
    bytes
}
