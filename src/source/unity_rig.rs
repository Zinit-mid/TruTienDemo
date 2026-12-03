use super::{
    serialized::{Directory, Object},
    unity_animation,
};
use anyhow::{anyhow, ensure, Context, Result};
use glam::{Mat4, Quat, Vec3};
use std::collections::{HashMap, HashSet};

mod materials;
pub(super) use materials::find as find_materials;
pub(crate) use materials::SurfaceMaterial;

const MAX_JOINTS: usize = 4096;
const MAX_DEPTH: usize = 128;
const MAX_RENDERERS: usize = 512;
const MAX_TRANSFORMS: usize = 16_384;
const MAX_RENDERER_PREFIX: u64 = 64 * 1024;
const MAX_TRANSFORM_PREFIX: u64 = 52 + 4 + MAX_JOINTS as u64 * 12 + 12;
const MAX_GAME_OBJECT_PREFIX: u64 = 16 * 1024;
const MAX_CLIPS: usize = 64;
const MAX_NOTES: usize = 32;

pub(crate) struct Joint {
    pub name: String,
    pub parent: Option<usize>,
    pub frame: Option<Mat4>,
    /// The parent joint is also the direct parent Transform, so `frame` is local to it.
    pub direct_parent: bool,
    path: Option<Vec<String>>,
}

pub(crate) struct Rig {
    pub joints: Vec<Joint>,
    pub clips: Vec<BoundClip>,
    /// Reasons for clips or tracks that were left out, shown to the user.
    pub notes: Vec<String>,
}

pub(crate) struct BoundClip {
    pub name: String,
    pub tracks: Vec<(usize, unity_animation::Track)>,
}

#[derive(Clone, Copy)]
struct Transform {
    object: Option<i64>,
    parent: Option<i64>,
    frame: Option<Mat4>,
}

pub(super) fn find(
    directory: Directory,
    mesh_path_id: i64,
    joint_count: usize,
    mut read_range: impl FnMut(u64, u64) -> Result<Vec<u8>>,
) -> Result<Option<Rig>> {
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
    let mut notes = Vec::new();
    let mut renderers = directory.objects.iter().filter(|o| o.class_id == 137);
    let mut selected: Option<Vec<i64>> = None;
    let mut other_rigs = 0;
    let mut rejected: Option<anyhow::Error> = None;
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
        let bones = match reader.bones(joint_count) {
            Ok(bones) => bones,
            Err(error) => {
                rejected.get_or_insert(error);
                continue;
            }
        };
        // Several prefab instances may share one Mesh. Their Transforms differ
        // but describe the same skeleton, so the first renderer is used.
        match &selected {
            Some(prior) if *prior != bones => other_rigs += 1,
            Some(_) => (),
            None => selected = Some(bones),
        }
    }
    let unscanned = renderers.next().is_some();
    let Some(bones) = selected else {
        if let Some(error) = rejected {
            return Err(error);
        }
        ensure!(
            !unscanned,
            "Không thấy SkinnedMeshRenderer của Mesh trong {MAX_RENDERERS} renderer đầu tiên"
        );
        return Ok(None);
    };
    if other_rigs > 0 {
        notes.push(format!(
            "Mesh được dùng ở {other_rigs} SkinnedMeshRenderer khác. Dùng cây xương của renderer đầu tiên"
        ));
    }

    let indexes: HashMap<_, _> = bones.iter().enumerate().map(|(i, &id)| (id, i)).collect();
    ensure!(
        indexes.len() == bones.len(),
        "Cây xương Unity có Transform trùng"
    );
    let clip_objects = directory
        .objects
        .iter()
        .filter(|o| o.class_id == 74)
        .collect::<Vec<_>>();
    let oversized = clip_objects
        .iter()
        .filter(|o| o.size > 4 * 1024 * 1024)
        .count();
    if oversized > 0 {
        notes.push(format!("Bỏ {oversized} AnimationClip lớn hơn 4 MiB"));
    }
    let candidates = clip_objects
        .into_iter()
        .filter(|o| o.size <= 4 * 1024 * 1024)
        .collect::<Vec<_>>();
    if candidates.len() > MAX_CLIPS {
        notes.push(format!(
            "Chỉ đọc {MAX_CLIPS} trong {} AnimationClip của tệp",
            candidates.len()
        ));
    }
    let candidates = candidates.into_iter().take(MAX_CLIPS).collect::<Vec<_>>();
    let directory: HashMap<_, _> = directory
        .objects
        .iter()
        .filter(|object| matches!(object.class_id, 1 | 4))
        .map(|object| (object.path_id, object))
        .collect();
    let mut graph = HashMap::new();
    let mut names = HashMap::new();
    let mut joints = Vec::with_capacity(bones.len());
    for &bone in &bones {
        let mut current = Some(bone);
        let mut trail = HashSet::new();
        let mut parent = None;
        let mut direct_parent = false;
        let mut name = None;
        let mut frame = None;
        let mut path = (!candidates.is_empty()).then(Vec::new);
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

            if id == bone || path.is_some() {
                let label = names.entry(id).or_insert_with(|| {
                    let object = node
                        .object
                        .and_then(|id| directory.get(&id))
                        .filter(|o| o.class_id == 1)?;
                    let data = read_prefix(&mut read, object, MAX_GAME_OBJECT_PREFIX).ok()?;
                    Reader::new(&data).game_object_name().ok()
                });
                if id == bone {
                    name = label.clone();
                    frame = node.frame;
                }
                if let Some(parts) = &mut path {
                    if let Some(label) = label.as_ref().filter(|name| !name.contains('/')) {
                        parts.push(label.clone());
                    } else {
                        path = None;
                    }
                }
            }
            if id != bone && parent.is_none() {
                parent = indexes.get(&id).copied();
                direct_parent = parent.is_some() && trail.len() == 2;
            }
            current = node.parent;
        }
        if let Some(parts) = &mut path {
            parts.reverse();
        }
        joints.push(Joint {
            name: name.context("Thiếu tên xương")?,
            parent,
            frame,
            direct_parent,
            path,
        });
    }

    let mut clips = Vec::new();
    let mut hashes = None;
    let mut keys_left: usize = 200_000;
    for object in candidates {
        let bytes = match read(object.offset, object.size) {
            Ok(bytes) => bytes,
            Err(error) => {
                note(&mut notes, format!("Clip #{}: {error:#}", object.path_id));
                continue;
            }
        };
        let label = unity_animation::name(&bytes).map_or_else(
            || format!("#{}", object.path_id),
            |name| format!("\"{name}\""),
        );
        let clip = match unity_animation::read(&bytes) {
            Ok(clip) => clip,
            Err(error) => {
                note(&mut notes, format!("Bỏ clip {label}: {error:#}"));
                continue;
            }
        };
        let clip = match bind_clip(&joints, &mut hashes, clip) {
            Ok((clip, 0)) => clip,
            Ok((clip, skipped)) => {
                note(
                    &mut notes,
                    format!(
                        "Clip {label}: bỏ {skipped}/{} track không khớp xương",
                        skipped + clip.tracks.len()
                    ),
                );
                clip
            }
            Err(reason) => {
                note(&mut notes, format!("Bỏ clip {label}: {reason}"));
                continue;
            }
        };
        let keys = clip
            .tracks
            .iter()
            .map(|(_, track)| track.times.len())
            .sum::<usize>();
        if let Some(remaining) = keys_left.checked_sub(keys) {
            keys_left = remaining;
            clips.push(clip);
        } else {
            note(
                &mut notes,
                format!("Bỏ clip {label}: vượt tổng giới hạn keyframe"),
            );
        }
    }
    Ok(Some(Rig {
        joints,
        clips,
        notes,
    }))
}

fn note(notes: &mut Vec<String>, message: String) {
    if notes.len() < MAX_NOTES {
        notes.push(message);
    } else if notes.len() == MAX_NOTES {
        notes.push("Còn thêm thông báo khác về clip".to_owned());
    }
}

type PathMatch<'a> = (usize, &'a [String]);
type PathHashes<'a> = HashMap<u32, Option<PathMatch<'a>>>;

fn hash_paths(joints: &[Joint]) -> Option<PathHashes<'_>> {
    let mut hashes = HashMap::new();
    let mut budget = 32 * 1024 * 1024usize;
    for (joint, item) in joints.iter().enumerate() {
        let Some(parts) = item.path.as_deref() else {
            continue;
        };
        let text = parts.join("/");
        for (index, start) in std::iter::once(0)
            .chain(text.match_indices('/').map(|(i, _)| i + 1))
            .enumerate()
        {
            let tail = &text.as_bytes()[start..];
            budget = budget.checked_sub(tail.len() + 1)?;
            hashes
                .entry(crc32fast::hash(tail))
                .and_modify(|found| *found = None)
                .or_insert(Some((joint, &parts[..index])));
        }
    }
    Some(hashes)
}

/// Binds each track to a joint. Tracks for other objects, such as the
/// animation root itself or props, are skipped and counted.
fn bind_clip<'a>(
    joints: &'a [Joint],
    hashes: &mut Option<Option<PathHashes<'a>>>,
    clip: unity_animation::Clip,
) -> std::result::Result<(BoundClip, usize), String> {
    use unity_animation::Target;
    let mut seen = HashSet::new();
    let mut anchor: Option<&[String]> = None;
    let mut tracks = Vec::new();
    let mut skipped = 0;
    for track in clip.tracks {
        let found = match &track.path {
            Target::Hash(hash) => {
                let index = hashes
                    .get_or_insert_with(|| hash_paths(joints))
                    .as_ref()
                    .ok_or("đường dẫn xương quá dài để ghép binding Generic")?;
                index.get(hash).copied().flatten()
            }
            Target::Path(path) => match_path(joints, path),
        };
        let Some((joint, root)) = found else {
            skipped += 1;
            continue;
        };
        // All tracks must share one animation root. The first bound track sets it.
        if anchor.is_some_and(|other| other != root) || !seen.insert((joint, track.property)) {
            skipped += 1;
            continue;
        }
        anchor = Some(root);
        tracks.push((joint, track));
    }
    if tracks.is_empty() {
        return Err("không có track nào khớp xương của Mesh".to_owned());
    }
    Ok((
        BoundClip {
            name: clip.name,
            tracks,
        },
        skipped,
    ))
}

fn match_path<'a>(joints: &'a [Joint], path: &str) -> Option<PathMatch<'a>> {
    let parts = path.split('/').collect::<Vec<_>>();
    if parts.iter().any(|part| part.is_empty()) {
        return None;
    }
    let mut matches = joints.iter().enumerate().filter_map(|(index, joint)| {
        let full = joint.path.as_deref()?;
        let start = full.len().checked_sub(parts.len())?;
        full[start..]
            .iter()
            .map(String::as_str)
            .eq(parts.iter().copied())
            .then_some((index, &full[..start]))
    });
    let found = matches.next()?;
    matches.next().is_none().then_some(found)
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

    fn renderer_material_slots(&mut self) -> Result<&'a [u8]> {
        // Windows player Renderer prefix through both lightmap offsets.
        self.take(68)?;
        let materials = self.count(MAX_JOINTS)?;
        self.take(materials * 12)
    }

    fn renderer_mesh(&mut self) -> Result<(i32, i64)> {
        self.renderer_material_slots()?;
        self.renderer_mesh_after_slots()
    }

    fn renderer_mesh_after_slots(&mut self) -> Result<(i32, i64)> {
        // Static batching, probes, sorting, skin quality and aligned flags.
        self.take(56)?;
        self.pointer()
    }

    fn bones(&mut self, joint_count: usize) -> Result<Vec<i64>> {
        let count = self.count(MAX_JOINTS)?;
        ensure!(
            count == joint_count,
            "Số xương ở SkinnedMeshRenderer không khớp skin"
        );
        (0..count)
            .map(|_| self.local_id()?.context("Thiếu Transform của xương"))
            .collect()
    }

    fn transform(&mut self) -> Result<Transform> {
        let (file, id) = self.pointer()?;
        let object = (file == 0 && id != 0).then_some(id);
        let bytes: &[u8; 40] = self.take(40)?.try_into()?;
        let mut values = [0f32; 10];
        for (value, raw) in values.iter_mut().zip(bytes.as_chunks::<4>().0) {
            *value = f32::from_le_bytes(*raw);
        }
        let [x, y, z, w, tx, ty, tz, sx, sy, sz] = values;
        let rotation = Quat::from_xyzw(x, -y, -z, w);
        let translation = Vec3::new(-tx, ty, tz);
        let scale = Vec3::new(sx, sy, sz);
        let frame = (scale.is_finite()
            && translation.is_finite()
            && (rotation.length_squared() - 1.0).abs() < 0.01)
            .then(|| {
                Mat4::from_scale_rotation_translation(scale, rotation.normalize(), translation)
            });
        let children = self.count(MAX_JOINTS)?;
        self.take(children * 12)?;
        Ok(Transform {
            object,
            parent: self.local_id()?,
            frame,
        })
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
