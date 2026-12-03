use anyhow::{ensure, Context, Result};
use glam::Quat;

pub(crate) struct Clip {
    pub name: String,
    pub tracks: Vec<Track>,
}

pub(crate) struct Track {
    pub path: String,
    pub property: Property,
    pub times: Vec<f32>,
    pub samples: Vec<[[f32; 4]; 3]>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Property {
    Rotation,
    Translation,
    Scale,
}

impl Property {
    pub fn path(self) -> &'static str {
        match self {
            Self::Rotation => "rotation",
            Self::Translation => "translation",
            Self::Scale => "scale",
        }
    }

    pub fn dimensions(self) -> usize {
        if self == Self::Rotation {
            4
        } else {
            3
        }
    }
}

pub(super) fn read(bytes: &[u8]) -> Result<Clip> {
    let mut r = Reader { bytes, offset: 0 };
    let name = r.string()?;
    ensure!(!name.is_empty(), "AnimationClip thiếu tên");
    let flags = r.take(4)?;
    ensure!(
        flags[0] == 1 && flags[1] == 0,
        "Chỉ hỗ trợ AnimationClip Legacy không nén"
    );
    let mut tracks = Vec::new();
    let mut budget = 65_536;
    r.curves(Property::Rotation, &mut tracks, &mut budget)?;
    ensure!(
        r.u32()? == 0 && r.u32()? == 0,
        "Curve Euler hoặc rotation nén"
    );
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
        match property {
            Property::Translation => value[0] = -value[0],
            Property::Rotation => {
                value[1] = -value[1];
                value[2] = -value[2];
            }
            Property::Scale => (),
        }
        Ok(value)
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
                path: self.string()?,
                property,
                times,
                samples,
            });
        }
        Ok(())
    }
}
