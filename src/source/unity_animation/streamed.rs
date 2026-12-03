use anyhow::{ensure, Context, Result};
use glam::Quat;

use super::{Binding, Property, Reader, Samples};

pub(super) struct Curves {
    channels: Vec<Vec<Key>>,
    span: Option<[f32; 2]>,
}

struct Key {
    time: f32,
    coefficients: [f32; 4],
}

impl Key {
    fn value(&self) -> f32 {
        self.coefficients[3]
    }

    fn flat(&self) -> bool {
        self.coefficients[..3] == [0.; 3]
    }

    fn evaluate(&self, time: f32) -> (f32, f32) {
        let [a, b, c, d] = self.coefficients.map(f64::from);
        let t = f64::from(time) - f64::from(self.time);
        (
            (((a * t + b) * t + c) * t + d) as f32,
            ((3. * a * t + 2. * b) * t + c) as f32,
        )
    }
}

impl Curves {
    pub(super) fn read(bytes: &[u8], width: usize) -> Result<Self> {
        ensure!(
            bytes.is_empty() == (width == 0),
            "StreamedClip thiếu dữ liệu kênh"
        );
        let mut channels = (0..width).map(|_| Vec::new()).collect::<Vec<_>>();
        let mut reader = Reader { bytes, offset: 0 };
        let mut span: Option<[f32; 2]> = None;
        let mut last_frame = None;
        let mut seen = vec![0; width];
        while reader.offset < bytes.len() {
            let first = reader.offset == 0;
            let time = f32::from_bits(reader.u32()?) + 0.0;
            let count = reader.count(width)?;
            let leading = first && matches!(time, f32::NEG_INFINITY | f32::MIN);
            let trailing = matches!(time, f32::INFINITY | f32::MAX);
            ensure!(
                (trailing && bytes.len() - reader.offset == count * 20)
                    || leading
                    || (time.is_finite()
                        && time >= 0.
                        && !trailing
                        && last_frame.is_none_or(|last| time > last)),
                "Mốc thời gian StreamedClip không hợp lệ"
            );
            let frame_offset = reader.offset;
            for _ in 0..count {
                let index = reader.u32()? as usize;
                let channel = channels
                    .get_mut(index)
                    .context("Chỉ số kênh StreamedClip không hợp lệ")?;
                ensure!(
                    seen[index] != frame_offset,
                    "Trùng kênh trong khung StreamedClip"
                );
                seen[index] = frame_offset;
                let mut coefficients = [0.; 4];
                for coefficient in &mut coefficients {
                    *coefficient = reader.float()?;
                }
                if !leading && !trailing {
                    channel.push(Key { time, coefficients });
                }
            }
            if !leading && !trailing {
                last_frame = Some(time);
                if count != 0 {
                    span = Some([span.map_or(time, |[first, _]| first), time]);
                }
            }
        }
        ensure!(
            channels.iter().all(|channel| !channel.is_empty()),
            "StreamedClip thiếu khóa kênh"
        );
        Ok(Self { channels, span })
    }

    pub(super) fn span(&self) -> Option<[f32; 2]> {
        self.span
    }

    pub(super) fn track(
        &self,
        start: usize,
        end: usize,
        binding: Binding,
        budget: usize,
    ) -> Result<(Vec<f32>, Samples)> {
        let channels = &self.channels[start..end];
        let mut step = false;
        let mut cubic = false;
        for channel in channels {
            for pair in channel.windows(2) {
                let (before, after) = (&pair[0], &pair[1]);
                if before.flat() {
                    step |= before.value() != after.value();
                } else {
                    cubic = true;
                    let (value, slope) = before.evaluate(after.time);
                    let tolerance = 0.0001 * after.value().abs().max(1.);
                    ensure!(
                        value.is_finite()
                            && slope.is_finite()
                            && (value - after.value()).abs() <= tolerance,
                        "Đoạn cubic StreamedClip không khớp khóa kế tiếp"
                    );
                }
            }
        }
        ensure!(
            !(step && cubic),
            "Một Transform StreamedClip trộn nội suy step và cubic"
        );
        let quaternion_binding = binding == Binding::Transform(Property::Rotation);
        if quaternion_binding && cubic {
            ensure!(
                channels[1..].iter().all(|channel| channel
                    .iter()
                    .map(|key| key.time)
                    .eq(channels[0].iter().map(|key| key.time))),
                "Khóa quaternion StreamedClip không cùng mốc thời gian"
            );
        }

        let mut times = channels
            .iter()
            .flatten()
            .map(|key| key.time)
            .collect::<Vec<_>>();
        times.sort_unstable_by(f32::total_cmp);
        times.dedup();
        ensure!(times.len() <= budget, "StreamedClip vượt giới hạn keyframe");
        let mut previous: Option<Quat> = None;
        let mut samples = Vec::with_capacity(times.len());
        for &time in &times {
            let mut sample = [[0.; 4]; 3];
            for (index, channel) in channels.iter().enumerate() {
                let [incoming, value, outgoing] = sample_channel(channel, time);
                ensure!(
                    incoming.is_finite() && value.is_finite() && outgoing.is_finite(),
                    "Nội suy StreamedClip không hữu hạn"
                );
                sample[0][index] = incoming;
                sample[1][index] = value;
                sample[2][index] = outgoing;
            }
            if let Binding::Transform(property) = binding {
                sample = sample.map(|value| property.reflect(value));
            }
            if quaternion_binding {
                let quaternion = Quat::from_array(sample[1]);
                ensure!(
                    (quaternion.length_squared() - 1.).abs() < 0.001,
                    "Quaternion StreamedClip không chuẩn hóa"
                );
                ensure!(
                    !cubic || previous.is_none_or(|previous| quaternion.dot(previous) >= 0.),
                    "Quaternion StreamedClip đổi dấu"
                );
                previous = Some(quaternion);
                sample[1] = quaternion.normalize().to_array();
            }
            samples.push(sample);
        }
        let samples = if cubic {
            Samples::Cubic(samples)
        } else {
            Samples::Step(samples.into_iter().map(|[_, value, _]| value).collect())
        };
        Ok((times, samples))
    }
}

fn sample_channel(channel: &[Key], time: f32) -> [f32; 3] {
    match channel.binary_search_by(|key| key.time.total_cmp(&time)) {
        Ok(index) => {
            let key = &channel[index];
            let incoming = if index == 0 {
                0.
            } else {
                channel[index - 1].evaluate(time).1
            };
            let outgoing = if index + 1 == channel.len() {
                0.
            } else {
                key.coefficients[2]
            };
            [incoming, key.value(), outgoing]
        }
        Err(0) => [0., channel[0].value(), 0.],
        Err(index) if index == channel.len() => [0., channel[index - 1].value(), 0.],
        Err(index) => {
            let (value, slope) = channel[index - 1].evaluate(time);
            [slope, value, slope]
        }
    }
}
