import { test } from "node:test";
import assert from "node:assert/strict";
import * as T from "three";
import { canonical, blend, retarget } from "./motion.js";
function rig(prefix, angle = 0) {
  const root = new T.Group(),
    b = new T.Bone();
  b.name = prefix + "Arm";
  root.add(b);
  b.rotation.y = angle;
  const clip = new T.AnimationClip("Tour", 1, [
    new T.QuaternionKeyframeTrack(
      b.name + ".quaternion",
      [0, 1],
      [0, 0, 0, 1, 0, 1, 0, 0],
    ),
  ]);
  canonical(root, [clip]);
  return { root, b, clip };
}
test("Chuyển xoay có bù tư thế gốc và đổi tiền tố", () => {
  const a = rig("mixamorig"),
    b = rig("", 0.55);
  const clip = retarget(a.root, b.root, a.clip);
  assert.equal(clip.tracks[0].name, b.b.uuid + ".quaternion");
  assert.ok(Math.abs(clip.tracks[0].values[1] - Math.sin(0.55 / 2)) < 1e-6);
});
test("Không gán nhầm hai xương trùng tên", () => {
  const a = rig(""),
    b = rig("");
  b.root.add(b.b.clone());
  assert.throws(() => retarget(a.root, b.root, a.clip), /Không có/);
});
test("Phối 50% giữa đứng và xoay 180 độ", () => {
  const { clip } = rig("");
  const idle = clip.clone();
  idle.tracks[0].values.set([0, 0, 0, 1], 4);
  let v = blend(clip, idle, 0.5).tracks[0].values;
  assert.ok(Math.abs(v.at(-1) - Math.SQRT1_2) < 1e-6);
  assert.throws(() => blend(clip, clip, 0.5));
});
