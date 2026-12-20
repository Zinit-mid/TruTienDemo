import * as T from "three";
export const key = (name) =>
  name
    .toLowerCase()
    .replace(/^.*mixamorig/, "")
    .replace(/[^a-z0-9]/g, "");
export function indexed(root) {
  const map = new Map();
  root.traverse((n) => {
    let k = key(n.name);
    if (k) map.set(k, map.has(k) ? null : n);
  });
  return map;
}
export function canonical(root, clips) {
  for (const clip of clips)
    for (const t of clip.tracks) {
      const { nodeName, propertyName } = T.PropertyBinding.parseTrackName(
        t.name,
      );
      const n = T.PropertyBinding.findNode(root, nodeName);
      if (!n) throw Error("Không tìm được xương " + nodeName);
      t.name = n.uuid + "." + propertyName;
    }
  root.traverse((n) => {
    if (n.userData.name) n.name = n.userData.name;
  });
}
const Q = () => new T.Quaternion();
function parentQ(n) {
  return n.parent ? n.parent.getWorldQuaternion(Q()) : Q();
}
export function retarget(src, dst, clip) {
  const lookup = indexed(dst),
    tracks = [];
  for (const track of clip.tracks) {
    const [uuid, prop] = track.name.split(".");
    const a = src.getObjectByProperty("uuid", uuid);
    if (!a || prop !== "quaternion") continue;
    const b = lookup.get(key(a.name));
    if (!b || !b.isBone) continue;
    // Convert the rotation relative to bind pose between the two parent spaces.
    const left = parentQ(b).invert().multiply(parentQ(a));
    const right = a.quaternion
      .clone()
      .invert()
      .multiply(left.clone().invert())
      .multiply(b.quaternion);
    const sample = track.createInterpolant(),
      values = [],
      times = [];
    const steps = Math.max(1, Math.ceil(clip.duration * 30));
    if (steps > 18000 || (tracks.length + 1) * steps > 1500000)
      throw Error("Clip quá lớn để chuyển an toàn.");
    for (let i = 0; i <= steps; i++) {
      const t = (i * clip.duration) / steps;
      const q = Q()
        .fromArray(sample.evaluate(t))
        .premultiply(left)
        .multiply(right)
        .normalize();
      values.push(...q.toArray());
      times.push(t);
    }
    tracks.push(
      new T.QuaternionKeyframeTrack(b.uuid + ".quaternion", times, values),
    );
  }
  if (!tracks.length)
    throw Error("Không có kênh xoay khớp tên xương. Hãy kiểm tra bộ xương.");
  return new T.AnimationClip(clip.name + " · chuyển", clip.duration, tracks);
}
export function blend(a, b, weight) {
  if (a === b) throw Error("Chọn hai động tác khác nhau.");
  const duration = Math.max(a.duration, b.duration),
    steps = Math.ceil(duration * 30);
  const channels = new Map();
  for (const [i, clip] of [a, b].entries())
    for (const t of clip.tracks) {
      if (!/\.(position|quaternion|scale)$/.test(t.name)) continue;
      if (!channels.has(t.name)) channels.set(t.name, []);
      channels.get(t.name)[i] = t.createInterpolant();
    }
  if (!steps || channels.size * steps > 1500000)
    throw Error("Không thể trộn thời lượng này.");
  const tracks = [];
  for (let [name, [u, v]] of channels) {
    const times = [],
      values = [],
      rot = name.endsWith("quaternion");
    for (let i = 0; i <= steps; i++) {
      const f = i / steps,
        x = u?.evaluate(f * a.duration),
        y = v?.evaluate(f * b.duration);
      times.push(f * duration);
      const value = rot
        ? Q()
            .fromArray(x || y)
            .slerp(Q().fromArray(y || x), weight)
        : new T.Vector3()
            .fromArray(x || y)
            .lerp(new T.Vector3().fromArray(y || x), weight);
      values.push(...value.toArray());
    }
    tracks.push(
      new (rot ? T.QuaternionKeyframeTrack : T.VectorKeyframeTrack)(
        name,
        times,
        values,
      ),
    );
  }
  if (!tracks.length) throw Error("Không có kênh chuyển động phù hợp.");
  return new T.AnimationClip(
    "Phối " + a.name + " + " + b.name,
    duration,
    tracks,
  );
}
