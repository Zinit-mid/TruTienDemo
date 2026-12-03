use anyhow::{ensure, Context, Result};
use glam::Quat;

use super::{Property, Reader, Samples, Target, Track};

pub(super) fn read(
    reader: &mut Reader<'_>,
    tracks: &mut Vec<Track>,
    budget: &mut usize,
    compressed: bool,
) -> Result<()> {
    let curves = reader.count(1024)?;
    ensure!(
        !compressed || curves != 0,
        "AnimationClip thiếu đường cong xoay nén"
    );
    for _ in 0..curves {
        let path = Target::Path(reader.string()?);
        let count = reader.count(*budget)?;
        ensure!(count != 0, "Đường cong xoay nén thiếu khóa");
        let time_data = packed_bytes(reader)?;
        let time_bits = bit_width(reader)?;
        ensure!(
            time_data.len() >= (count * time_bits).div_ceil(8),
            "Mốc thời gian nén bị cắt"
        );
        ensure!(
            reader.count(*budget)? == count,
            "Số quaternion nén không khớp mốc thời gian"
        );
        let rotations = packed_bytes(reader)?;
        ensure!(
            rotations.len() == count * 4,
            "Kích thước quaternion nén không hợp lệ"
        );
        read_slope_layout(reader, count)?;
        ensure!(
            reader.u32()? == 2 && reader.u32()? == 2,
            "Chế độ ngoại suy xoay nén chưa hỗ trợ"
        );

        let mut times = Vec::with_capacity(count);
        let mut values = Vec::with_capacity(count);
        let mut ticks = 0u32;
        let mut previous: Option<Quat> = None;
        for (index, &word) in rotations.as_chunks::<4>().0.iter().enumerate() {
            ticks = ticks
                .checked_add(read_bits(time_data, index * time_bits, time_bits))
                .context("Mốc thời gian nén vượt giới hạn")?;
            let time = (f64::from(ticks) / 100.) as f32;
            ensure!(
                times.last().is_none_or(|&last| time > last),
                "Các mốc thời gian xoay nén không tăng"
            );
            let mut quaternion = unpack_quaternion(u32::from_le_bytes(word))?;
            if previous.is_some_and(|previous| previous.dot(quaternion) < 0.) {
                quaternion = -quaternion;
            }
            times.push(time);
            values.push(quaternion.to_array());
            previous = Some(quaternion);
        }
        *budget -= count;
        tracks.push(Track {
            path,
            property: Property::Rotation,
            times,
            samples: Samples::Linear(values),
        });
    }
    Ok(())
}

fn unpack_quaternion(mut packed: u32) -> Result<Quat> {
    let omitted = (packed & 3) as usize;
    let negative = packed & 4 != 0;
    packed >>= 3;
    let mut values = [0.; 4];
    for (index, component) in values.iter_mut().enumerate() {
        if index != omitted {
            let width = if index == (omitted + 1) % 4 { 9 } else { 10 };
            let mask = (1 << width) - 1;
            *component = 2. * (packed & mask) as f32 / mask as f32 - 1.;
            packed >>= width;
        }
    }
    let remainder = 1. - values.iter().map(|value| value * value).sum::<f32>();
    ensure!(remainder >= 0., "Quaternion nén không hợp lệ");
    values[omitted] = if negative {
        -remainder.sqrt()
    } else {
        remainder.sqrt()
    };
    Ok(Quat::from_array(Property::Rotation.reflect(values)).normalize())
}

fn read_slope_layout(reader: &mut Reader<'_>, keys: usize) -> Result<()> {
    // The export keeps the decoded rotations and uses glTF's quaternion LINEAR interpolation.
    let count = reader.count(8 * keys)?;
    let range = reader.float()?;
    reader.float()?; // Start of quantization range
    let data = packed_bytes(reader)?;
    let width = bit_width(reader)?;
    ensure!(
        range >= 0. && data.len() >= (count * width).div_ceil(8),
        "Dữ liệu tiếp tuyến nén không hợp lệ"
    );
    Ok(())
}

fn packed_bytes<'a>(reader: &mut Reader<'a>) -> Result<&'a [u8]> {
    let length = reader.count(reader.bytes.len())?;
    let data = reader.take(length)?;
    reader.take((4 - length % 4) % 4)?;
    Ok(data)
}

fn bit_width(reader: &mut Reader<'_>) -> Result<usize> {
    let width = usize::from(reader.take(4)?[0]);
    ensure!(width <= 32, "Số bit của khóa nén không hợp lệ");
    Ok(width)
}

fn read_bits(data: &[u8], offset: usize, width: usize) -> u32 {
    if width == 0 {
        return 0;
    }
    let start = offset / 8;
    let skip = offset % 8;
    let length = (skip + width).div_ceil(8);
    let mut window = [0; 8];
    window[..length].copy_from_slice(&data[start..start + length]);
    let mask = (1u64 << width) - 1;
    ((u64::from_le_bytes(window) >> skip) & mask) as u32
}
