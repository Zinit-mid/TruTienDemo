use anyhow::{bail, ensure, Context, Result};
use glam::Quat;

mod euler;
mod packed_rotation;
mod streamed;

pub(crate) struct Clip {
    pub name: String,
    pub tracks: Vec<Track>,
}

pub(crate) struct Track {
    pub path: Target,
    pub property: Property,
    pub times: Vec<f32>,
    pub samples: Samples,
}

pub(crate) enum Target {
    Path(String),
    Hash(u32),
}

pub(crate) enum Samples {
    Cubic(Vec<[[f32; 4]; 3]>),
    Linear(Vec<[f32; 4]>),
    Step(Vec<[f32; 4]>),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Property {
    Rotation,
    Translation,
    Scale,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Binding {
    Transform(Property),
    Euler,
}

impl Binding {
    fn dimensions(self) -> usize {
        match self {
            Self::Transform(property) => property.dimensions(),
            Self::Euler => 3,
        }
    }
}

impl Property {
    pub fn path(self) -> &'static str {
        match self {
            Self::Rotation => "rotation",
            Self::Translation => "translation",
            Self::Scale => "scale",
        }
    }

    fn reflect(self, mut value: [f32; 4]) -> [f32; 4] {
        match self {
            Self::Translation => value[0] = -value[0],
            Self::Rotation => {
                value[1] = -value[1];
                value[2] = -value[2];
            }
            Self::Scale => (),
        }
        value
    }

    pub fn dimensions(self) -> usize {
        if self == Self::Rotation {
            4
        } else {
            3
        }
    }
}

/// Reads only the clip name, so a clip that cannot be decoded can still be named.
pub(super) fn name(bytes: &[u8]) -> Option<String> {
    Reader { bytes, offset: 0 }
        .string()
        .ok()
        .filter(|name| !name.is_empty())
}

pub(super) fn read(bytes: &[u8]) -> Result<Clip> {
    let mut r = Reader { bytes, offset: 0 };
    let name = r.string()?;
    ensure!(!name.is_empty(), "AnimationClip thiếu tên");
    let flags = r.take(4)?;
    ensure!(
        flags[0] <= 1 && flags[1] <= 1 && (flags[0] == 1 || flags[1] == 0),
        "AnimationClip có cờ không hỗ trợ"
    );
    if flags[0] == 0 {
        return Ok(Clip {
            name,
            tracks: r.generic()?,
        });
    }
    let mut tracks = Vec::new();
    let mut budget = 65_536;
    r.curves(Property::Rotation, &mut tracks, &mut budget)?;
    packed_rotation::read(&mut r, &mut tracks, &mut budget, flags[1] == 1)?;
    euler::read(&mut r, &mut tracks, &mut budget)?;
    r.curves(Property::Translation, &mut tracks, &mut budget)?;
    r.curves(Property::Scale, &mut tracks, &mut budget)?;
    ensure!(
        r.u32()? == 0 && r.u32()? == 0,
        "Curve thuộc tính hoặc tham chiếu đối tượng"
    );
    r.take(32)?; // Sample rate, wrap mode, bounds
    ensure!(r.u32()? == 0, "AnimationClip chứa dữ liệu muscle");
    ensure!(!tracks.is_empty(), "AnimationClip thiếu curve biến đổi");
    Ok(Clip { name, tracks })
}

struct Reader<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Reader<'a> {
    fn generic(&mut self) -> Result<Vec<Track>> {
        // The seven explicit curve arrays must be empty in this sampled layout.
        for _ in 0..7 {
            ensure!(
                self.u32()? == 0,
                "AnimationClip có curve kết hợp chưa hỗ trợ"
            );
        }
        self.take(32)?;
        ensure!(self.u32()? > 0, "AnimationClip thiếu ClipMuscleConstant");

        // HumanPose prefix, then its variable arrays, hand poses and root transforms.
        self.take(68)?;
        self.skip_array(64)?;
        for _ in 0..2 {
            self.take(40)?;
            self.skip_array(4)?;
            self.take(16)?;
        }
        self.skip_array(4)?;
        self.skip_array(12)?;
        self.take(172)?;
        let words = self.count(self.bytes.len() / 4)?;
        let stream_bytes = self.take(words * 4)?;
        // Unity 2022 stores the continuous and discrete counts as adjacent u16.
        let stream_width = self
            .count(4096)
            .context("Số kênh StreamedClip không hợp lệ hoặc có kênh discrete")?;
        let stream = streamed::Curves::read(stream_bytes, stream_width)?;

        let frames = self.count(65_536)?;
        let stride = self.count(4096)?;
        let rate = self.float()?;
        let begin = self.float()?;
        ensure!(
            stride == 0 || (frames >= 2 && rate > 0.0 && begin >= 0.0),
            "Thông số DenseClip không hợp lệ"
        );
        let elements = self.count(262_144)?;
        ensure!(elements == frames * stride, "Số mẫu DenseClip không khớp");
        let dense = self.take(elements * 4)?;
        let constant_size = self.count(4096)?;
        let constants = self.take(constant_size * 4)?;

        let clip_start = self.take(4)?;
        let clip_stop = self.take(4)?;
        self.take(16)?; // Remaining timing and root offsets in ClipMuscleConstant
        self.skip_array(4)?;
        self.skip_array(8)?;
        self.skip_array(4)?;
        let flags = self.take(12)?;
        ensure!(flags[0] == 0, "AnimationClip có mirror chưa hỗ trợ");
        let mut tracks = Vec::new();
        let bindings = self.count(1024)?;
        let times = (0..if stride == 0 { 0 } else { frames })
            .map(|i| begin + i as f32 / rate)
            .collect::<Vec<_>>();
        ensure!(
            times.last().is_none_or(|v| v.is_finite()) && times.windows(2).all(|t| t[0] < t[1]),
            "Mốc thời gian DenseClip không hợp lệ"
        );
        let mut span = stream.span();
        if let (Some(&first), Some(&last)) = (times.first(), times.last()) {
            span = Some(span.map_or([first, last], |[a, b]| [a.min(first), b.max(last)]));
        }
        if span.is_none() && constant_size != 0 {
            let first = f32::from_le_bytes(clip_start.try_into()?);
            let last = f32::from_le_bytes(clip_stop.try_into()?);
            ensure!(
                first.is_finite() && last.is_finite() && first >= 0. && first <= last,
                "Mốc thời gian ConstantClip không hợp lệ"
            );
            span = Some([first, last]);
        }
        let [first, last] = span.context("AnimationClip Generic thiếu mốc thời gian")?;
        let dense_end = stream_width + stride;
        let mut channel = 0;
        let mut key_budget: usize = 65_536;
        for _ in 0..bindings {
            let hash = self.u32()?;
            let binding = match self.u32()? {
                1 => Binding::Transform(Property::Translation),
                2 => Binding::Transform(Property::Rotation),
                3 => Binding::Transform(Property::Scale),
                4 => Binding::Euler,
                _ => bail!("AnimationClip Generic có binding ngoài vị trí, xoay, tỷ lệ"),
            };
            let script = self.take(12)?;
            let class = self.u32()?;
            let flags = self.take(4)?;
            ensure!(
                hash != 0 && class == 4 && script == [0; 12] && flags[..2] == [0; 2],
                "AnimationClip Generic có binding ngoài Transform"
            );
            let width = binding.dimensions();
            let end = channel + width;
            let (timestamps, samples) = if end <= stream_width {
                stream.track(channel, end, binding, key_budget)?
            } else if channel >= stream_width && end <= dense_end {
                ensure!(frames <= key_budget, "DenseClip vượt giới hạn keyframe");
                let mut previous: Option<Quat> = None;
                let values = (0..frames)
                    .map(|frame| {
                        let start = (frame * stride + channel - stream_width) * 4;
                        dense_value(binding, &dense[start..start + width * 4], &mut previous)
                    })
                    .collect::<Result<Vec<_>>>()?;
                (times.clone(), Samples::Linear(values))
            } else {
                ensure!(
                    channel >= dense_end && end <= dense_end + constant_size,
                    "Ranh giới StreamedClip, DenseClip và ConstantClip không hợp lệ"
                );
                let start = (channel - dense_end) * 4;
                let value = dense_value(binding, &constants[start..start + width * 4], &mut None)?;
                if first == last {
                    (vec![first], Samples::Linear(vec![value]))
                } else {
                    (vec![first, last], Samples::Linear(vec![value; 2]))
                }
            };
            let (property, timestamps, samples) = match binding {
                Binding::Transform(property) => (property, timestamps, samples),
                Binding::Euler => {
                    let (times, samples) = euler::sample_generic(timestamps, samples, key_budget)?;
                    (Property::Rotation, times, samples)
                }
            };
            key_budget = key_budget
                .checked_sub(timestamps.len())
                .context("AnimationClip Generic vượt giới hạn keyframe")?;
            tracks.push(Track {
                path: Target::Hash(hash),
                property,
                times: timestamps,
                samples,
            });
            channel = end;
        }
        ensure!(
            channel == dense_end + constant_size && self.u32()? == 0,
            "Số binding Generic không khớp hoặc có tham chiếu đối tượng"
        );
        let flags = self.take(4)?;
        ensure!(
            flags[..2] == [0; 2],
            "AnimationClip Generic có root motion riêng hoặc curve thuộc tính"
        );
        Ok(tracks)
    }

    fn skip_array(&mut self, width: usize) -> Result<()> {
        let count = self.count(self.bytes.len() / width)?;
        self.take(count * width)?;
        Ok(())
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let value = self.bytes[self.offset..]
            .get(..count)
            .context("AnimationClip bị cắt ngắn")?;
        self.offset += count;
        Ok(value)
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }

    fn float(&mut self) -> Result<f32> {
        let value = f32::from_bits(self.u32()?);
        ensure!(
            value.is_finite(),
            "AnimationClip chứa giá trị không hữu hạn"
        );
        Ok(value)
    }

    fn count(&mut self, limit: usize) -> Result<usize> {
        let count = self.u32()? as usize;
        ensure!(count <= limit, "AnimationClip vượt giới hạn đọc");
        Ok(count)
    }

    fn string(&mut self) -> Result<String> {
        let length = self.count(4096)?;
        let value = std::str::from_utf8(self.take(length)?)?;
        self.take((4 - self.offset % 4) % 4)?;
        ensure!(
            !value.chars().any(char::is_control),
            "Chuỗi AnimationClip không hợp lệ"
        );
        Ok(value.to_owned())
    }

    fn vector(&mut self, property: Property) -> Result<[f32; 4]> {
        let mut value = [0.; 4];
        for component in &mut value[..property.dimensions()] {
            *component = self.float()?;
        }
        Ok(property.reflect(value))
    }

    fn curves(
        &mut self,
        property: Property,
        tracks: &mut Vec<Track>,
        budget: &mut usize,
    ) -> Result<()> {
        for _ in 0..self.count(1024)? {
            let size = self.count(*budget)?;
            let dimensions = property.dimensions();
            ensure!(
                size >= 2 && size <= (self.bytes.len() - self.offset) / (8 + 20 * dimensions),
                "Số keyframe AnimationClip không hợp lệ"
            );
            *budget -= size;
            let mut times = Vec::with_capacity(size);
            let mut samples = Vec::with_capacity(size);
            let mut previous: Option<Quat> = None;
            for _ in 0..size {
                let time = self.float()?;
                ensure!(
                    time >= 0.0 && times.last().is_none_or(|&last| last < time),
                    "Các mốc thời gian AnimationClip không tăng"
                );
                let mut value = self.vector(property)?;
                let incoming = self.vector(property)?;
                let outgoing = self.vector(property)?;
                ensure!(self.u32()? == 0, "Weighted tangent Unity chưa hỗ trợ");
                self.take(dimensions * 8)?;
                if property == Property::Rotation {
                    let rotation = Quat::from_array(value);
                    ensure!(
                        (rotation.length_squared() - 1.0).abs() < 0.01,
                        "Quaternion Unity không chuẩn hóa"
                    );
                    let rotation = rotation.normalize();
                    ensure!(
                        previous.is_none_or(|previous| previous.dot(rotation) >= 0.0),
                        "Quaternion Unity đổi dấu"
                    );
                    value = rotation.to_array();
                    previous = Some(rotation);
                }
                times.push(time);
                samples.push([incoming, value, outgoing]);
            }
            self.take(12)?; // Infinity modes and rotation order
            tracks.push(Track {
                path: Target::Path(self.string()?),
                property,
                times,
                samples: Samples::Cubic(samples),
            });
        }
        Ok(())
    }
}

fn dense_value(binding: Binding, bytes: &[u8], previous: &mut Option<Quat>) -> Result<[f32; 4]> {
    let mut value = [0.; 4];
    for (out, raw) in value.iter_mut().zip(bytes.as_chunks::<4>().0) {
        *out = f32::from_le_bytes(*raw);
        ensure!(out.is_finite(), "DenseClip chứa giá trị không hữu hạn");
    }
    let Binding::Transform(property) = binding else {
        return Ok(value);
    };
    let mut value = property.reflect(value);
    if property == Property::Rotation {
        let rotation = Quat::from_array(value);
        ensure!(
            (rotation.length_squared() - 1.0).abs() < 0.01,
            "Quaternion DenseClip không chuẩn hóa"
        );
        let mut rotation = rotation.normalize();
        if previous.is_some_and(|before| before.dot(rotation) < 0.0) {
            rotation = -rotation;
        }
        *previous = Some(rotation);
        value = rotation.to_array();
    }
    Ok(value)
}
