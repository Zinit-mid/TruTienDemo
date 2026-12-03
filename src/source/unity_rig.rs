use super::serialized::{Directory, Object};
use anyhow::{anyhow, ensure, Context, Result};
use std::collections::{HashMap, HashSet};

const MAX_JOINTS: usize = 4096;
const MAX_DEPTH: usize = 128;
const MAX_RENDERERS: usize = 512;
const MAX_TRANSFORMS: usize = 16_384;
const MAX_RENDERER_PREFIX: u64 = 64 * 1024;
const MAX_TRANSFORM_PREFIX: u64 = 52 + 4 + MAX_JOINTS as u64 * 12 + 12;
const MAX_GAME_OBJECT_PREFIX: u64 = 16 * 1024;

pub(crate) struct Joint {
    pub name: String,
    pub parent: Option<usize>,
}

pub(super) fn find(
    directory: Directory,
    mesh_path_id: i64,
    joint_count: usize,
    mut read_range: impl FnMut(u64, u64) -> Result<Vec<u8>>,
) -> Result<Option<Vec<Joint>>> {
    let mut remaining = 64 * 1024 * 1024u64;
    let mut read = |offset, size| {
        remaining = remaining
            .checked_sub(size)
            .context("Dữ liệu cây xương Unity vượt giới hạn đọc")?;
        read_range(offset, size)
    };
    ensure!(
        (1..=MAX_JOINTS).contains(&joint_count),
        "Số xương Unity ngoài giới hạn"
    );
    let mut renderers = directory.objects.iter().filter(|o| o.class_id == 137);
    let mut selected: Option<Vec<i64>> = None;
    for object in renderers.by_ref().take(MAX_RENDERERS) {
        let prefix = read_prefix(&mut read, object, MAX_RENDERER_PREFIX)?;
        let mut reader = Reader::new(&prefix);
        let mesh = match reader.renderer_mesh() {
            Ok(mesh) => mesh,
            Err(_) => continue,
        };
        if mesh != (0, mesh_path_id) {
            continue;
        }
        let count = reader.count(MAX_JOINTS)?;
        ensure!(
            count == joint_count,
            "Số xương ở SkinnedMeshRenderer không khớp skin"
        );
        let mut bones = Vec::with_capacity(count);
        for _ in 0..count {
            bones.push(reader.local_id()?.context("Thiếu Transform của xương")?);
        }
        if let Some(prior) = &selected {
            ensure!(*prior == bones, "Mesh Unity được dùng với nhiều cây xương");
        } else {
            selected = Some(bones);
        }
    }
    ensure!(renderers.next().is_none(), "Quá nhiều SkinnedMeshRenderer");
    let Some(bones) = selected else {
        return Ok(None);
    };

    let indexes: HashMap<_, _> = bones.iter().enumerate().map(|(i, &id)| (id, i)).collect();
    ensure!(
        indexes.len() == bones.len(),
        "Cây xương Unity có Transform trùng"
    );
    let directory: HashMap<_, _> = directory
        .objects
        .iter()
        .filter(|object| matches!(object.class_id, 1 | 4))
        .map(|object| (object.path_id, object))
        .collect();
    let mut graph = HashMap::new();
    let mut joints = Vec::with_capacity(bones.len());
    for &bone in &bones {
        let mut current = Some(bone);
        let mut trail = HashSet::new();
        let mut parent = None;
        let mut name = None;
        while let Some(id) = current {
            ensure!(
                trail.len() < MAX_DEPTH && trail.insert(id),
                "Cây Transform Unity có vòng lặp hoặc quá sâu"
            );
            let node = if let Some(node) = graph.get(&id) {
                *node
            } else {
                ensure!(graph.len() < MAX_TRANSFORMS, "Quá nhiều Transform Unity");
                let object = directory
                    .get(&id)
                    .filter(|o| o.class_id == 4)
                    .context("Không tìm thấy Transform Unity")?;
                let data = read_prefix(&mut read, object, MAX_TRANSFORM_PREFIX)?;
                let node = Reader::new(&data).transform()?;
                graph.insert(id, node);
                node
            };

            if id == bone {
                let game_object = node
                    .0
                    .and_then(|id| directory.get(&id))
                    .filter(|o| o.class_id == 1)
                    .context("Không tìm thấy GameObject của xương")?;
                let data = read_prefix(&mut read, game_object, MAX_GAME_OBJECT_PREFIX)?;
                name = Some(Reader::new(&data).game_object_name()?);
            } else if parent.is_none() {
                parent = indexes.get(&id).copied();
            }
            current = node.1;
        }
        joints.push(Joint {
            name: name.context("Thiếu tên xương")?,
            parent,
        });
    }
    Ok(Some(joints))
}

fn read_prefix(
    read: &mut impl FnMut(u64, u64) -> Result<Vec<u8>>,
    object: &Object,
    limit: u64,
) -> Result<Vec<u8>> {
    read(object.offset, object.size.min(limit))
}

struct Reader<'a> {
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    fn new(rest: &'a [u8]) -> Self {
        Self { rest }
    }

    fn take(&mut self, size: usize) -> Result<&'a [u8]> {
        let (value, rest) = self
            .rest
            .split_at_checked(size)
            .ok_or_else(|| anyhow!("Dữ liệu cảnh Unity bị cắt ngắn"))?;
        self.rest = rest;
        Ok(value)
    }

    fn count(&mut self, limit: usize) -> Result<usize> {
        let n = u32::from_le_bytes(self.take(4)?.try_into()?) as usize;
        ensure!(n <= limit, "Dữ liệu cảnh Unity vượt giới hạn");
        Ok(n)
    }

    fn pointer(&mut self) -> Result<(i32, i64)> {
        let file = i32::from_le_bytes(self.take(4)?.try_into()?);
        let id = i64::from_le_bytes(self.take(8)?.try_into()?);
        Ok((file, id))
    }

    fn local_id(&mut self) -> Result<Option<i64>> {
        let (file, id) = self.pointer()?;
        ensure!(file == 0, "Tham chiếu xương Unity nằm ngoài SerializedFile");
        Ok((id != 0).then_some(id))
    }

    fn renderer_mesh(&mut self) -> Result<(i32, i64)> {
        // Windows player Renderer prefix through both lightmap offsets.
        self.take(68)?;
        let materials = self.count(MAX_JOINTS)?;
        self.take(materials * 12)?;
        // Static batching, probes, sorting, skin quality and aligned flags.
        self.take(56)?;
        self.pointer()
    }

    fn transform(&mut self) -> Result<(Option<i64>, Option<i64>)> {
        let object = self.pointer()?;
        // Ancestors without skin weights need only their parent references.
        let object = (object.0 == 0 && object.1 != 0).then_some(object.1);
        self.take(40)?; // Rotation, position and scale
        let children = self.count(MAX_JOINTS)?;
        self.take(children * 12)?;
        Ok((object, self.local_id()?))
    }

    fn game_object_name(&mut self) -> Result<String> {
        let components = self.count(1024)?;
        self.take(components * 12 + 4)?; // Component references and layer
        let size = self.count(1024)?;
        let name = std::str::from_utf8(self.take(size)?)?;
        ensure!(
            !name.is_empty() && !name.chars().any(char::is_control),
            "Tên xương Unity không hợp lệ"
        );
        Ok(name.to_owned())
    }
}
