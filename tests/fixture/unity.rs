pub fn pack(version: u32, revision: &str, flags: u32, files: &[(&str, &[u8], u32)]) -> Vec<u8> {
    let mut payload = Vec::new();
    let mut nodes = Vec::new();
    nodes.extend((files.len() as u32).to_be_bytes());
    for &(name, contents, node_flags) in files {
        nodes.extend((payload.len() as u64).to_be_bytes());
        nodes.extend((contents.len() as u64).to_be_bytes());
        nodes.extend(node_flags.to_be_bytes());
        nodes.extend(name.as_bytes());
        nodes.push(0);
        payload.extend(contents);
    }
    let chunks = payload.chunks(128);
    let mut directory = vec![0; 16];
    directory.extend((chunks.len() as u32).to_be_bytes());
    let mut data = Vec::new();
    for (index, bytes) in chunks.enumerate() {
        let mode = if flags & 0x3f != 0 && index % 2 == 0 {
            2u16
        } else {
            0
        };
        let stored = if mode == 2 {
            lz4_flex::block::compress(bytes)
        } else {
            bytes.to_vec()
        };
        directory.extend((bytes.len() as u32).to_be_bytes());
        directory.extend((stored.len() as u32).to_be_bytes());
        directory.extend(mode.to_be_bytes());
        data.extend(stored);
    }
    directory.extend(nodes);
    let stored = if flags & 0x3f == 0 {
        directory.clone()
    } else {
        lz4_flex::block::compress(&directory)
    };

    let mut output = b"UnityFS\0".to_vec();
    output.extend(version.to_be_bytes());
    output.extend(b"5.x.x\0");
    output.extend(revision.as_bytes());
    output.push(0);
    let size_at = output.len();
    output.extend([0; 8]);
    output.extend((stored.len() as u32).to_be_bytes());
    output.extend((directory.len() as u32).to_be_bytes());
    output.extend((0x40 | flags).to_be_bytes());
    if version >= 7 || revision == "2019.4.15f1" {
        output.resize(output.len().next_multiple_of(16), 0);
    }
    if flags & 0x80 == 0 {
        output.extend(&stored);
    }
    if flags & 0x200 != 0 {
        output.resize(output.len().next_multiple_of(16), 0);
    }
    output.extend(data);
    if flags & 0x80 != 0 {
        output.extend(stored);
    }
    let size = output.len() as u64;
    output[size_at..size_at + 8].copy_from_slice(&size.to_be_bytes());
    output
}
