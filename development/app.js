import * as T from "three";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import { GLTFExporter } from "three/addons/exporters/GLTFExporter.js";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import { mergeVertices } from "three/addons/utils/BufferGeometryUtils.js";
import { zipSync, strToU8 } from "fflate";
import { canonical, retarget, blend, key } from "./motion.js";
const $ = (s) => document.querySelector(s),
  panel = $("section"),
  stage = $("#stage");
function info(text, error = false) {
  $("#status").textContent = text;
  $("#status").style.color = error ? "#ffae93" : "#98e6ce";
}
function guard(fn) {
  return async (...args) => {
    try {
      await fn(...args);
    } catch (e) {
      console.error(e);
      info(e.message || String(e), true);
    }
  };
}
function tag(kind, text = "", parent = panel) {
  const el = document.createElement(kind);
  el.textContent = text;
  parent.append(el);
  return el;
}
function btn(text, fn) {
  let e = tag("button", text);
  e.onclick = guard(fn);
  return e;
}
function range(text, min, max, step, val, fn) {
  const label = tag("label", text),
    v = tag("output", "", label),
    r = tag("input", "", label);
  Object.assign(r, { type: "range", min, max, step, value: val });
  v.value = r.value;
  r.oninput = guard(() => {
    v.value = r.value;
    fn(+r.value);
  });
  return r;
}
function select(title, items, idx = 0, change = () => {}) {
  const el = tag("select", "", tag("label", title));
  items.forEach((v, i) => el.add(new Option(v || "Mục " + (i + 1), i)));
  el.selectedIndex = idx;
  el.onchange = guard(() => change(el.selectedIndex));
  return el;
}
function pick(fn) {
  let el = document.createElement("input");
  el.type = "file";
  el.accept = ".glb";
  el.onchange = guard(() => el.files[0] && fn(el.files[0]));
  el.click();
}
function download(name, content) {
  const a = document.createElement("a");
  a.href = URL.createObjectURL(
    new Blob([content], { type: "application/octet-stream" }),
  );
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 30000);
}
let root,
  mixer,
  clips = [],
  bones = [],
  meshes = [],
  materials = [],
  items = [],
  index = 0,
  active = -1,
  paused = false,
  speed = 1,
  helper,
  cloth,
  srcFile,
  srcClip = 0,
  extras = [],
  selection = 0,
  matIdx = 0,
  nodeIdx = 0,
  limit = 2048,
  baseSize = 0,
  dirty = false,
  saving = false;
const renderer = new T.WebGLRenderer({
  canvas: $("canvas"),
  alpha: true,
  antialias: true,
});
renderer.setPixelRatio(Math.min(devicePixelRatio, 1.5));
const scene = new T.Scene(),
  camera = new T.PerspectiveCamera(38, 1, 0.001, 5000),
  orbit = new OrbitControls(camera, renderer.domElement);
const grid = new T.GridHelper(40, 40, 0x5da89a, 0x364857);
scene.add(grid, new T.HemisphereLight(0xfff7ee, 0x93abc8, 1.8));
for (const x of [-1, 1]) {
  const sun = new T.DirectionalLight(x === 1 ? 0xffead3 : 0xb3defc, 2);
  sun.position.set(x * 3, 5, x * 5);
  scene.add(sun);
}
new ResizeObserver(() => {
  const w = stage.clientWidth,
    h = stage.clientHeight;
  if (!w || !h) return;
  renderer.setSize(w, h, false);
  camera.aspect = w / h;
  camera.updateProjectionMatrix();
}).observe(stage);
function fit() {
  if (!root) return;
  const box = new T.Box3().setFromObject(root, true);
  if (box.isEmpty()) return;
  const d = Math.max(0.1, box.getSize(new T.Vector3()).length()),
    c = box.getCenter(new T.Vector3());
  camera.near = d / 1000;
  camera.far = d * 500;
  camera.updateProjectionMatrix();
  camera.position
    .copy(c)
    .add(
      new T.Vector3(0.25, 0.08, 1).multiplyScalar(
        (d * 1.65) / Math.min(1, camera.aspect),
      ),
    );
  orbit.target.copy(c);
  orbit.update();
}
function clean(obj) {
  if (!obj) return;
  obj.traverse((n) => {
    n.geometry?.dispose();
    for (const m of [n.material].flat().filter(Boolean)) {
      for (let v of Object.values(m)) if (v?.isTexture) v.dispose();
      m.dispose();
    }
  });
  obj.removeFromParent();
}
async function read(file) {
  if (file.size > 128 * 1024 * 1024) throw Error("Tệp quá 128 MB.");
  const buf = await file.arrayBuffer(),
    v = new DataView(buf);
  if (
    buf.byteLength < 20 ||
    v.getUint32(0, true) !== 0x46546c67 ||
    v.getUint32(4, true) !== 2 ||
    v.getUint32(8, true) !== buf.byteLength
  )
    throw Error("Cần GLB 2.0 nguyên vẹn.");
  const j = JSON.parse(
    new TextDecoder().decode(new Uint8Array(buf, 20, v.getUint32(12, true))),
  );
  if (
    [...(j.images || []), ...(j.buffers || [])].some(
      (o) => o.uri && !o.uri.startsWith("data:"),
    )
  )
    throw Error("Hãy nhúng ảnh và bộ đệm vào GLB trước.");
  const manager = new T.LoadingManager();
  manager.setURLModifier((url) => {
    if (!/^(blob:|data:)/.test(url)) throw Error("Đã chặn tài nguyên ngoài.");
    return url;
  });
  const g = await new GLTFLoader(manager).parseAsync(buf, "");
  canonical(g.scene, g.animations);
  if (!g.scene.getObjectByProperty("isMesh", true) && !g.animations.length)
    throw Error("Tệp không có lưới hoặc clip.");
  return g;
}
function stats() {
  let tris = 0;
  root.traverse((n) => {
    if (n.isMesh)
      tris += (n.geometry.index || n.geometry.attributes.position).count / 3;
  });
  $("#stats").textContent =
    Math.floor(tris).toLocaleString("vi") +
    " tam giác · " +
    bones.length +
    " xương · " +
    clips.length +
    " clip";
}
function reset() {
  mixer?.stopAllAction();
  active = -1;
  paused = false;
  root?.updateMatrixWorld(true);
}
function play(i) {
  reset();
  if (!clips[i]) return;
  active = i;
  mixer.clipAction(clips[i]).reset().play();
}
async function open(file) {
  if (
    saving ||
    (dirty &&
      !confirm("Thay phiên đang sửa? Hãy xuất trước nếu muốn giữ thay đổi."))
  )
    return;
  info("Đang đọc " + file.name);
  const g = await read(file);
  if (!g.scene.getObjectByProperty("isMesh", true))
    throw Error("Mô hình chính cần có lưới.");
  reset();
  clean(root);
  clean(helper);
  helper = null;
  clean(srcFile?.scene);
  srcFile = null;
  cloth = null;
  root = g.scene;
  clips = g.animations;
  items = [];
  bones = [];
  meshes = [];
  extras = [];
  selection = matIdx = nodeIdx = 0;
  speed = 1;
  dirty = false;
  baseSize = file.size;
  scene.add(root);
  root.traverse((n) => {
    if (n.isBone) bones.push(n);
    if (n.isMesh) meshes.push(n);
    if (n.isMesh || n.isBone) items.push(n);
  });
  materials = [...new Set(meshes.flatMap((n) => n.material))];
  mixer = new T.AnimationMixer(root);
  fit();
  play(0);
  stats();
  $("#name").textContent = file.name;
  $("#empty").hidden = true;
  $("#save").disabled = $("#pack").disabled = false;
  info("Kéo để xoay · Cuộn để thu phóng · Chuột phải để dịch chuyển");
  show(0);
}
function show(i = index) {
  index = i;
  panel.replaceChildren();
  document
    .querySelectorAll("nav button")
    .forEach((b, k) => b.classList.toggle("active", k === i));
  tag("h2", pages[i][0]);
  if (!root) {
    tag("p", pages[i][2]);
    return;
  }
  pages[i][1]();
}
const name = (n) => n.name || n.type;
function transform(obj, all = true) {
  if (obj.isBone) {
    btn("Đưa tỷ lệ về 1", () => {
      for (const el of panel.querySelectorAll("input[type=range]"))
        if (el.dataset.scale) {
          el.value = 1;
          el.oninput();
        }
      show();
    });
  }

  for (const [attr, caption, min, max, step] of [
    ["position", "Vị trí", -10, 10, 0.01],
    ["rotation", "Xoay", -3.15, 3.15, 0.01],
    ["scale", "Tỷ lệ", 0.01, 4, 0.01],
  ]) {
    if (!all && attr !== "scale") continue;
    tag("h3", caption);
    for (let k of ["x", "y", "z"]) {
      const slider = range(
        k.toUpperCase(),
        Math.min(obj[attr][k], min),
        Math.max(obj[attr][k], max),
        step,
        obj[attr][k],
        (v) => {
          if (
            attr === "scale" &&
            obj.isBone &&
            Math.abs(obj.scale[k]) > 0.000001
          ) {
            const factor = v / obj.scale[k];
            for (const clip of clips)
              for (const track of clip.tracks)
                if (track.name === obj.uuid + ".scale") {
                  for (
                    let j = "xyz".indexOf(k);
                    j < track.values.length;
                    j += 3
                  )
                    track.values[j] *= factor;
                }
          }
          obj[attr][k] = v;
          dirty = true;
        },
      );
      if (attr === "scale") slider.dataset.scale = "1";
    }
  }
}
function character() {
  btn(helper ? "Ẩn bộ xương" : "Hiện bộ xương", () => {
    if (helper) {
      clean(helper);
      helper = null;
    } else {
      helper = new T.SkeletonHelper(root);
      scene.add(helper);
    }
    show();
  });
  select("Xương hoặc lưới", items.map(name), nodeIdx, (i) => {
    nodeIdx = i;
    reset();
    show();
  });
  const n = items[nodeIdx];
  if (!n) return;
  if (n.morphTargetDictionary)
    for (const [k, i] of Object.entries(n.morphTargetDictionary))
      range(k, 0, 1, 0.01, n.morphTargetInfluences[i], (v) => {
        reset();
        n.morphTargetInfluences[i] = v;
        dirty = true;
      });
  tag(
    "p",
    "Dừng clip trước khi sửa. Chọn xương đầu hoặc tay để chỉnh tỷ lệ trên các clip.",
  );
  btn("Dừng và chỉnh", () => {
    reset();
    show();
  });
  if (active < 0) transform(n, false);
}
function animation() {
  if (!clips.length) {
    tag("p", "Chưa có clip. Dùng Chuyển xương để thêm.");
    return;
  }
  select("Động tác", clips.map(name), Math.max(0, active), (i) => {
    play(i);
    show();
  });
  btn(active < 0 ? "Phát" : paused ? "Tiếp tục" : "Tạm dừng", () => {
    if (active < 0) play(0);
    else paused = !paused;
    show();
  });
  btn("Tư thế gốc", () => {
    reset();
    show();
  });
  range("Tốc độ", 0.1, 2.5, 0.05, speed, (v) => (speed = v));
  if (active >= 0) {
    const act = mixer.clipAction(clips[active]);
    range(
      "Thời điểm (giây)",
      0,
      clips[active].duration,
      0.01,
      act.time,
      (v) => {
        paused = true;
        act.time = v;
        mixer.update(0);
        panel.querySelector("button").textContent = "Tiếp tục";
      },
    );
  }
}
function transfer() {
  btn("Chọn GLB chứa động tác", async () =>
    pick(async (f) => {
      const src = await read(f);
      if (!src.animations.length) throw Error("Không có clip trong tệp nguồn.");
      clean(srcFile?.scene);
      srcFile = src;
      srcClip = 0;
      show();
    }),
  );
  tag(
    "p",
    "Ghép kênh xoay theo tên xương duy nhất, bù tư thế gốc. Không sao chép tịnh tiến hoặc tỷ lệ.",
  );
  if (!srcFile) return;
  select(
    "Clip nguồn",
    srcFile.animations.map(name),
    srcClip,
    (i) => (srcClip = i),
  );
  btn("Chuyển và phát thử", () => {
    reset();
    const c = retarget(srcFile.scene, root, srcFile.animations[srcClip]);
    addClip(c);
    info(
      "Đã chuyển " +
        c.tracks.length +
        " kênh xoay. Kiểm tra vai, gối và bàn chân.",
    );
  });
}
function addClip(c) {
  let id = 1,
    base = c.name;
  while (clips.some((a) => a.name === c.name)) c.name = base + " " + id++;
  clips.push(c);
  dirty = true;
  stats();
  play(clips.length - 1);
  show(1);
}
function mixing() {
  if (clips.length < 2) {
    tag("p", "Cần ít nhất hai clip.");
    return;
  }
  const a = select("Động tác A", clips.map(name)),
    b = select("Động tác B", clips.map(name), 1),
    w = range("Tỷ trọng B", 0, 1, 0.01, 0.5, () => {});
  btn("Tạo clip phối và xem", () =>
    addClip(blend(clips[a.selectedIndex], clips[b.selectedIndex], +w.value)),
  );
  tag(
    "p",
    "Đồng bộ theo tỷ lệ thời gian. Clip mới được lấy mẫu ở 30 Hz và giữ lại khi xuất.",
  );
}
function surface() {
  select("Vật liệu", materials.map(name), matIdx, (i) => {
    matIdx = i;
    show();
  });
  const m = materials[matIdx];
  if (!m) return;
  const el = tag("input", "", tag("label", "Màu nền "));
  el.type = "color";
  el.value = "#" + m.color.getHexString();
  el.oninput = () => {
    m.color.set(el.value);
    dirty = true;
  };
  for (let [k, t] of [
    ["roughness", "Độ nhám"],
    ["metalness", "Ánh kim"],
  ])
    if (k in m)
      range(t, 0, 1, 0.01, m[k], (v) => {
        m[k] = v;
        dirty = true;
      });
  tag(
    "p",
    "Màu nhân với họa tiết gốc. Mọi lưới dùng chung vật liệu đều đổi theo.",
  );
}
function attachment(map) {
  const slots = map ? [root] : bones;
  if (!slots.length) {
    tag("p", "Cần mô hình có bộ xương.");
    return;
  }
  const hand = Math.max(
    0,
    slots.findIndex((b) => key(b.name) === "righthand"),
  );
  const slot = select(
    map ? "Không gian" : "Gắn vào xương",
    map ? ["Gốc cảnh"] : slots.map(name),
    hand,
  );
  btn(map ? "Thêm công trình GLB" : "Gắn trang bị GLB", () =>
    pick(async (file) => {
      const base = root,
        obj = await read(file);
      if (base !== root) return;
      if (
        obj.animations.length ||
        obj.scene.getObjectByProperty("isSkinnedMesh", true) ||
        !obj.scene.getObjectByProperty("isMesh", true)
      ) {
        clean(obj.scene);
        throw Error("Chọn GLB lưới tĩnh, không có xương hay clip.");
      }
      obj.scene.name = file.name;
      slots[slot.selectedIndex].add(obj.scene);
      extras.push({ map, obj: obj.scene });
      selection = extras.length - 1;
      dirty = true;
      stats();
      show();
    }),
  );
  tag(
    "p",
    map
      ? "Bố trí GLB tĩnh theo tọa độ XYZ. Xem toàn cảnh sau khi di chuyển."
      : "Chỉnh vị trí, góc và kích thước theo xương. Chỉ nhận phụ kiện tĩnh.",
  );
  const list = extras.filter((a) => a.map === map);
  if (!list.length) return;
  const ix = Math.max(0, list.indexOf(extras[selection])),
    entry = list[ix],
    obj = entry.obj;
  select(
    "Vật thể",
    list.map((e) => name(e.obj)),
    ix,
    (i) => {
      selection = extras.indexOf(list[i]);
      show();
    },
  );
  btn("Xóa khỏi cảnh", () => {
    clean(obj);
    extras.splice(extras.indexOf(entry), 1);
    dirty = true;
    stats();
    show();
  });
  transform(obj);
}
function stopCloth() {
  if (!cloth) return;
  const { obj, source } = cloth;
  obj.geometry.dispose();
  obj.geometry = source;
  cloth = null;
}
function clothPanel() {
  const sel = select(
    "Lưới cần thử",
    meshes.map(
      (m, i) => i + 1 + " · " + name(m) + " / " + name([m.material].flat()[0]),
    ),
    cloth ? meshes.indexOf(cloth.obj) : 0,
    () => stopCloth(),
  );
  const wind = range("Lực gió", 0, 0.5, 0.01, cloth?.wind ?? 0.12, (v) => {
    if (cloth) cloth.wind = v;
  });
  const stiff = range("Độ cứng", 2, 40, 1, cloth?.k ?? 14, (v) => {
    if (cloth) cloth.k = v;
  });
  btn("Bật mô phỏng", () => {
    stopCloth();
    const obj = meshes[sel.selectedIndex],
      source = obj.geometry;
    if (
      !source.attributes.position ||
      source.attributes.position.count > 200000
    )
      throw Error("Hãy chọn lưới dưới 200.000 đỉnh.");
    source.computeBoundingBox();
    const box = source.boundingBox;
    obj.geometry = source.clone();
    cloth = {
      obj,
      source,
      wind: +wind.value,
      k: +stiff.value,
      top: box.max.y,
      height: Math.max(0.001, box.max.y - box.min.y),
      v: 0,
      x: 0,
      t: 0,
    };
    info("Đã ghim mép trên theo trục Y và bật gió.");
  });
  btn("Dừng và khôi phục", stopCloth);
  btn("Tạo clip gió 4 giây", () => {
    if (!cloth) throw Error("Bật mô phỏng trước khi tạo clip.");
    const { obj, source, wind, k, height, top } = cloth;
    if (Object.keys(source.morphAttributes).length)
      throw Error("Lưới đã có morph. Hãy chọn lưới chưa có morph.");
    if (!wind) throw Error("Hãy tăng lực gió.");
    reset();
    stopCloth();
    const geo = source.clone(),
      pos = geo.attributes.position,
      delta = new Float32Array(pos.count * 3);
    for (let i = 0; i < pos.count; i++)
      delta[3 * i + 2] = wind * height * ((top - pos.getY(i)) / height) ** 2;
    const target = new T.BufferAttribute(delta, 3);
    target.name = "Gio";
    geo.morphTargetsRelative = true;
    geo.morphAttributes.position = [target];
    obj.geometry = geo;
    obj.updateMorphTargets();
    const times = [],
      values = [];
    let x = 0,
      v = 0;
    for (let i = 0; i <= 120; i++) {
      const t = i / 30;
      v += (k * (0.5 + 0.45 * Math.sin(t * 3.14) - x) - 3 * v) / 30;
      x += v / 30;
      times.push(t);
      values.push(
        Math.max(0, Math.min(1, x)) * Math.min(1, t * 3, (4 - t) * 3),
      );
    }
    addClip(
      new T.AnimationClip("Gió", 4, [
        new T.NumberKeyframeTrack(
          obj.uuid + ".morphTargetInfluences",
          times,
          values,
        ),
      ]),
    );
  });
  tag(
    "p",
    "Thử độ rủ bằng lò xo theo chiều cao cục bộ. Chọn lưới tóc hoặc vạt áo riêng. Chưa có va chạm cơ thể. Tạo clip để ghi gió vào GLB dưới dạng morph. Chế độ thử riêng chỉ lưu thông số trong ZIP.",
  );
}
function updateCloth(dt) {
  const c = cloth;
  if (!c) return;
  c.t += dt;
  c.v +=
    dt *
    (c.wind * c.k * (Math.sin(c.t * 2.8) + 0.3 * Math.sin(c.t * 5.7)) -
      c.k * c.x -
      2.3 * c.v);
  c.x += dt * c.v;
  const p = c.obj.geometry.attributes.position,
    q = c.source.attributes.position;
  for (let i = 0; i < p.count; i++) {
    const w = (c.top - q.getY(i)) / c.height;
    p.setZ(i, q.getZ(i) + w * w * c.x * c.height);
  }
  p.needsUpdate = true;
}
function optimizer() {
  tag(
    "p",
    "Nguồn " +
      (baseSize / 1048576).toFixed(2) +
      " MB. Giới hạn cạnh ảnh khi xuất. Chọn giữ nguyên nếu cần độ nét cao.",
  );
  const sizes = [512, 1024, 2048, 4096, Infinity];
  select(
    "Cạnh ảnh tối đa",
    sizes.map((v) => (isFinite(v) ? v + " px" : "Giữ nguyên")),
    sizes.indexOf(limit),
    (i) => {
      limit = sizes[i];
      dirty = true;
    },
  );
  btn("Gộp đỉnh trùng", () => {
    stopCloth();
    let before = 0,
      after = 0;
    for (const m of meshes) {
      const old = m.geometry;
      if (
        Object.keys(old.morphAttributes).length ||
        old.attributes.position.count > 200000
      )
        continue;
      before += old.attributes.position.count;
      const g = mergeVertices(old, 1e-6);
      m.geometry = g;
      after += g.attributes.position.count;
    }
    dirty = true;
    info("Số đỉnh đã xử lý " + before + " → " + after);
  });
  tag(
    "p",
    "Giữ khác biệt UV, pháp tuyến và trọng số. Bỏ qua lưới có morph hoặc trên 200.000 đỉnh.",
  );
}
const required = [
  "LeftHand",
  "RightHand",
  "LeftArm",
  "RightArm",
  "LeftForeArm",
  "RightForeArm",
  "Hips",
];
function missing() {
  return [
    ...required.filter((k) => !bones.some((b) => b.name === "mixamorig:" + k)),
    ...["Idle", "Walk"].filter((n) => !clips.some((c) => c.name.includes(n))),
  ];
}
function exportPanel() {
  tag(
    "p",
    "GLB xuất gồm nhân vật, clip, vật liệu và các vật thể đã gắn. Tệp nguồn không đổi.",
  );
  const absent = missing();
  tag(
    "p",
    absent.length
      ? "Thiếu tên cho nhân vật Game-Demo • " + absent.join(", ")
      : "Đã có các tên xương và clip chính. Vẫn cần kiểm tra bằng game.",
  );
  btn("Xuất GLB", () => save(false));
  btn("Tạo gói ZIP", () => save(true));
  tag(
    "p",
    "Gói không tương thích tên sẽ dùng scene.glb. Bản đồ và vật thể tĩnh cần mã nạp riêng trong game.",
  );
}
const pages = [
  ["Nhân vật", character, "Chỉnh tỷ lệ xương, lưới và morph có sẵn."],
  ["Chuyển động", animation, "Xem động tác, tua và đổi tốc độ."],
  ["Chuyển xương", transfer, "Chuyển clip từ GLB khác."],
  ["Phối động tác", mixing, "Tạo clip kết hợp hai động tác."],
  ["Tóc và vải", clothPanel, "Thử độ cứng và gió trên lưới."],
  ["Trang bị", () => attachment(false), "Gắn GLB vào tay hoặc xương khác."],
  ["Vật liệu", surface, "Tùy chỉnh màu và phản chiếu."],
  ["Bản đồ", () => attachment(true), "Đặt công trình và đạo cụ tĩnh."],
  ["Tối ưu", optimizer, "Giới hạn ảnh và gộp các đỉnh trùng."],
  ["Xuất Game-Demo", exportPanel, "Xuất GLB và thông tin tích hợp."],
];
async function save(pack) {
  if (saving || !root) return;
  const params = cloth
    ? { mesh: meshes.indexOf(cloth.obj), wind: cloth.wind, stiffness: cloth.k }
    : null;
  const was = active;
  saving = true;
  const main = $("main");
  main.inert = true;
  try {
    reset();
    stopCloth();
    info("Đang dựng và kiểm tra lại GLB…");
    const data = await new GLTFExporter().parseAsync(root, {
      binary: true,
      animations: clips,
      maxTextureSize: limit,
      onlyVisible: false,
      trs: true,
    });
    const check = await read(new File([data], "check.glb"));
    try {
      if (
        check.animations.length !== clips.length ||
        check.animations.some(
          (c, i) => c.tracks.length !== clips[i].tracks.length,
        )
      )
        throw Error(
          "Clip thay đổi số kênh khi xuất. Hãy kiểm tra tệp đầu vào.",
        );
    } finally {
      clean(check.scene);
    }
    const absent = missing(),
      file =
        absent.length || extras.some((e) => e.map) ? "scene.glb" : "hero.glb";
    if (!pack) download(file, data);
    else {
      const meta = {
        version: 1,
        file,
        missing: absent,
        animations: clips.map((c) => ({ name: c.name, duration: c.duration })),
        bones: bones.map(name),
        clothPreview: params,
        objects: extras.map(({ map, obj }) => ({
          kind: map ? "map" : "equipment",
          name: obj.name,
          parent: obj.parent.name,
          position: obj.position.toArray(),
          quaternion: obj.quaternion.toArray(),
          scale: obj.scale.toArray(),
        })),
      };
      download(
        "Game-Demo.zip",
        zipSync(
          {
            [file]: new Uint8Array(data),
            "manifest.json": strToU8(JSON.stringify(meta, null, 2)),
            "README.txt": strToU8(
              file === "hero.glb"
                ? "Thử trong bản sao Game-Demo. Sao lưu hero.glb, thay mô hình rồi chạy npm run build. Kiểm tra tay, đèn và clip. Tránh gắn trùng kiếm hoặc đèn."
                : "Tài nguyên cảnh. Không thay trực tiếp hero.glb. Kiểm tra manifest.json và viết mã nạp riêng trong game.",
            ),
          },
          { level: 1 },
        ),
      );
    }
    info(
      "Đã tạo " +
        file +
        " · " +
        (data.byteLength / 1048576).toFixed(2) +
        " MB" +
        (params ? " · Đã dừng mô phỏng." : ""),
    );
  } finally {
    saving = false;
    main.inert = false;
    play(was);
  }
}
pages.forEach(
  ([label], i) =>
    (tag("button", label, $("nav")).onclick = guard(() => show(i))),
);
show(0);
$("#open").onclick = $("#start").onclick = () => pick(open);
$("#save").onclick = guard(() => save(false));
$("#pack").onclick = guard(() => save(true));
$("#fit").onclick = fit;
$("#turn").onclick = (e) => {
  orbit.autoRotate = !orbit.autoRotate;
  e.target.classList.toggle("active", orbit.autoRotate);
};
$("#grid").onclick = () => (grid.visible = !grid.visible);
window.ondragover = (e) => e.preventDefault();
window.ondrop = guard((e) => {
  e.preventDefault();
  if (e.dataTransfer.files.length) return open(e.dataTransfer.files[0]);
});
window.onbeforeunload = (e) => {
  if (dirty) {
    e.preventDefault();
    e.returnValue = true;
  }
};
const clock = new T.Clock();
renderer.setAnimationLoop(() => {
  let dt = Math.min(0.05, clock.getDelta());
  if (saving || document.hidden) return;
  if (!paused) mixer?.update(dt * speed);
  updateCloth(dt);
  orbit.update(dt);
  renderer.render(scene, camera);
});
