use anyhow::{ensure, Context, Result};
use glam::{DVec3, Quat};

use super::{Property, Reader, Samples, Target, Track};

const UNITY_EULER_AXES: [usize; 3] = [2, 0, 1];

struct Key {
    time: f32,
    value: DVec3,
    incoming: DVec3,
    outgoing: DVec3,
}

pub(super) fn read(
    reader: &mut Reader<'_>,
    tracks: &mut Vec<Track>,
    budget: &mut usize,
) -> Result<()> {
    for _ in 0..reader.count(1024)? {
        let count = reader.count(*budget)?;
        ensure!(
            count >= 2 && count <= (reader.bytes.len() - reader.offset) / 68,
            "Số khóa Euler không hợp lệ"
        );
        let mut keys = Vec::<Key>::with_capacity(count);
        for _ in 0..count {
            let time = reader.float()?;
            ensure!(
                time >= 0. && keys.last().is_none_or(|last| last.time < time),
                "Các mốc thời gian Euler không tăng"
            );
            keys.push(Key {
                time,
                value: read_vector(reader)?,
                incoming: read_vector(reader)?,
                outgoing: read_vector(reader)?,
            });
            ensure!(reader.u32()? == 0, "Weighted tangent Unity chưa hỗ trợ");
            reader.take(24)?; // Weights have no effect in unweighted mode.
        }
        ensure!(
            reader.u32()? == 2 && reader.u32()? == 2,
            "Chế độ ngoại suy Euler chưa hỗ trợ"
        );
        // Unity's serialized RotationOrder lists extrinsic axes in application order.
        let axes = match reader.u32()? {
            0 => [0, 1, 2], // XYZ
            1 => [0, 2, 1], // XZY
            2 => [1, 2, 0], // YZX
            3 => [1, 0, 2], // YXZ
            4 => UNITY_EULER_AXES,
            5 => [2, 1, 0], // ZYX
            _ => anyhow::bail!("Thứ tự xoay Euler không hợp lệ"),
        };
        let path = Target::Path(reader.string()?);
        let (times, samples) = bake(&keys, axes, *budget)?;
        *budget -= times.len();
        tracks.push(Track {
            path,
            property: Property::Rotation,
            times,
            samples: Samples::Linear(samples),
        });
    }
    Ok(())
}

pub(super) fn sample_generic(
    times: Vec<f32>,
    samples: Samples,
    budget: usize,
) -> Result<(Vec<f32>, Samples)> {
    ensure!(times.len() <= budget, "Euler vượt giới hạn keyframe");
    let vector = |[x, y, z, _]: [f32; 4]| DVec3::new(f64::from(x), f64::from(y), f64::from(z));
    let keys = match samples {
        Samples::Cubic(values) => times
            .into_iter()
            .zip(values)
            .map(|(time, [incoming, value, outgoing])| Key {
                time,
                value: vector(value),
                incoming: vector(incoming),
                outgoing: vector(outgoing),
            })
            .collect::<Vec<_>>(),
        Samples::Linear(values) => {
            let mut keys = times
                .into_iter()
                .zip(values)
                .map(|(time, value)| Key {
                    time,
                    value: vector(value),
                    incoming: DVec3::ZERO,
                    outgoing: DVec3::ZERO,
                })
                .collect::<Vec<_>>();
            for index in 1..keys.len() {
                let previous = &keys[index - 1];
                let next = &keys[index];
                let slope = (next.value - previous.value)
                    / (f64::from(next.time) - f64::from(previous.time));
                keys[index - 1].outgoing = slope;
                keys[index].incoming = slope;
            }
            keys
        }
        Samples::Step(values) => {
            let rotations = values
                .into_iter()
                .map(|value| rotation(vector(value), UNITY_EULER_AXES).to_array())
                .collect();
            return Ok((times, Samples::Step(rotations)));
        }
    };
    let (times, rotations) = bake(&keys, UNITY_EULER_AXES, budget)?;
    Ok((times, Samples::Linear(rotations)))
}

fn read_vector(reader: &mut Reader<'_>) -> Result<DVec3> {
    Ok(DVec3::new(
        f64::from(reader.float()?),
        f64::from(reader.float()?),
        f64::from(reader.float()?),
    ))
}

fn rotation(value: DVec3, [first, second, third]: [usize; 3]) -> Quat {
    let angle = value
        .to_array()
        .map(|degrees| (degrees % 360.).to_radians() as f32);
    let rotations = [
        Quat::from_rotation_x(angle[0]),
        Quat::from_rotation_y(angle[1]),
        Quat::from_rotation_z(angle[2]),
    ];
    let value = (rotations[third] * rotations[second] * rotations[first]).normalize();
    Quat::from_array(Property::Rotation.reflect(value.to_array()))
}

fn bake(keys: &[Key], axes: [usize; 3], budget: usize) -> Result<(Vec<f32>, Vec<[f32; 4]>)> {
    let mut times = vec![keys[0].time];
    let mut previous = rotation(keys[0].value, axes);
    let mut samples = vec![previous.to_array()];
    for pair in keys.windows(2) {
        let (start, end) = (&pair[0], &pair[1]);
        let duration = f64::from(end.time) - f64::from(start.time);
        // Hermite to Bézier. The control edges bound angular speed and the two
        // second differences bound deviation from linear angles between samples.
        let p0 = start.value;
        let p1 = p0 + start.outgoing * (duration / 3.);
        let p3 = end.value;
        let p2 = p3 - end.incoming * (duration / 3.);
        let edge0 = p1 - p0;
        let edge1 = p2 - p1;
        let edge2 = p3 - p2;
        let distance = |angle: DVec3| angle.abs().element_sum();
        let speed = 3. * distance(edge0).max(distance(edge1)).max(distance(edge2));
        let acceleration = 6. * distance(edge1 - edge0).max(distance(edge2 - edge1));
        let steps = (speed / 5.)
            .max((acceleration / (8. * 0.1)).sqrt())
            .ceil()
            .max(1.);
        let remaining = budget
            .checked_sub(times.len())
            .context("Euler vượt giới hạn keyframe")?;
        ensure!(steps <= remaining as f64, "Euler vượt giới hạn keyframe");
        let steps = steps as usize;
        for index in 1..=steps {
            let fraction = index as f64 / steps as f64;
            let time = if index == steps {
                end.time
            } else {
                (f64::from(start.time) + fraction * duration) as f32
            };
            ensure!(
                time > times[times.len() - 1],
                "Độ chính xác thời gian Euler không đủ"
            );
            // Evaluate at the timestamp actually stored in the GLB.
            let u = (f64::from(time) - f64::from(start.time)) / duration;
            let a = p0.lerp(p1, u);
            let b = p1.lerp(p2, u);
            let c = p2.lerp(p3, u);
            let value = a.lerp(b, u).lerp(b.lerp(c, u), u);
            let mut quaternion = rotation(value, axes);
            if quaternion.dot(previous) < 0. {
                quaternion = -quaternion;
            }
            times.push(time);
            samples.push(quaternion.to_array());
            previous = quaternion;
        }
    }
    Ok((times, samples))
}
