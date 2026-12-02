use md5::{Digest, Md5};

pub fn pack(version: u32, flags: u32, entries: &[(&str, &[u8], u32)]) -> Vec<u8> {
    let mut data = Vec::new();
    let mut directory = (entries.len() as u32).to_le_bytes().to_vec();
    for (name, bytes, flags) in entries {
        let padded = name.len().next_multiple_of(4);
        directory.extend((padded as u32).to_le_bytes());
        directory.extend_from_slice(name.as_bytes());
        directory.resize(directory.len() + padded - name.len(), 0);
        directory.extend((data.len() as u64).to_le_bytes());
        directory.extend((bytes.len() as u64).to_le_bytes());
        directory.extend(Md5::digest(bytes));
        directory.extend(flags.to_le_bytes());
        data.extend_from_slice(bytes);
        data.resize(data.len().next_multiple_of(16), 0);
    }

    let mut result = b"GDPC".to_vec();
    for value in [version, 4, 7, 2, flags] {
        result.extend(value.to_le_bytes());
    }
    let file_base = if version == 2 {
        (96 + directory.len()).next_multiple_of(16)
    } else {
        112
    };
    result.extend((file_base as u64).to_le_bytes());
    if version == 2 {
        result.resize(96, 0);
        result.extend(directory);
        result.resize(file_base, 0);
        result.extend(data);
    } else {
        result.extend(((file_base + data.len()) as u64).to_le_bytes());
        result.resize(file_base, 0);
        result.extend(data);
        result.extend(directory);
    }
    result
}
