use serde_json::{json, Value};

#[derive(Default)]
struct Binary {
    bytes: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl Binary {
    fn accessor(&mut self, data: &[u8], component: u32, count: usize, shape: &str) -> usize {
        while !self.bytes.len().is_multiple_of(4) {
            self.bytes.push(0);
        }
        let view = self.views.len();
        self.views
            .push(json!({"buffer":0, "byteOffset":self.bytes.len(), "byteLength":data.len()}));
        self.bytes.extend_from_slice(data);
        let index = self.accessors.len();
        self.accessors.push(
            json!({"bufferView":view, "componentType": component, "count":count, "type":shape}),
        );
        index
    }

    fn floats<const N: usize>(&mut self, values: &[[f32; N]], shape: &str) -> usize {
        let bytes: Vec<_> = values
            .iter()
            .flatten()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        self.accessor(&bytes, 5126, values.len(), shape)
    }
}

pub fn glb(textured: bool) -> Vec<u8> {
    make_glb(textured, false)
}

#[allow(dead_code)] // The PCK and Unity examples use only the standard fixture.
pub fn root_motion_glb() -> Vec<u8> {
    make_glb(true, true)
}

fn make_glb(textured: bool, root_motion: bool) -> Vec<u8> {
    let mut data = Binary::default();
    let positions = data.floats(&[[0., 0., 0.], [1., 1., 0.], [2., 0., 0.]], "VEC3");
    data.accessors[positions]["min"] = json!([0., 0., 0.]);
    data.accessors[positions]["max"] = json!([2., 1., 0.]);
    let joint = data.accessor(&[0, 0, 0, 0, 0, 1, 0, 0, 1, 0, 0, 0], 5121, 3, "VEC4");
    let weights = data.floats(
        &[[1., 0., 0., 0.], [0.5, 0.5, 0., 0.], [1., 0., 0., 0.]],
        "VEC4",
    );
    let identity = [
        1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
    ];
    let mut inverse_hinge = identity;
    inverse_hinge[12] = -1.;
    let matrices = data.floats(&[identity, inverse_hinge], "MAT4");
    let times = data.floats(&[[0.], [2.]], "SCALAR");
    data.accessors[times]["min"] = json!([0.]);
    data.accessors[times]["max"] = json!([2.]);
    let translation = if root_motion {
        data.floats(&[[2., 0., 0.], [6., 2., 3.]], "VEC3")
    } else {
        data.floats(&[[1., 0., 0.], [1., 2., 0.]], "VEC3")
    };
    let half = std::f32::consts::FRAC_1_SQRT_2;
    let rotation = data.floats(&[[0., 0., 0., 1.], [0., 0., half, half]], "VEC4");
    let scale = data.floats(&[[1., 1., 1.], [2., 1., 1.]], "VEC3");
    let cubic = data.floats(
        &[
            [0., 0., 0.],
            [1., 0., 0.],
            [4., 0., 0.],
            [0., 0., 0.],
            [1., 0., 0.],
            [0., 0., 0.],
        ],
        "VEC3",
    );
    let animation = |name, node, path, output, interpolation| {
        json!({
            "name": name, "channels":[{"sampler":0,"target":{"node":node,"path":path}}],
            "samplers":[{"input":times,"output":output,"interpolation":interpolation}]
        })
    };
    let mut doc = json!({
        "asset":{"version":"2.0"}, "scene":0, "scenes":[{"nodes":[0,1]}],
        "nodes":[
            {"name":"ControlledMesh","mesh":0,"skin":0},
            {"name":"RigRoot","children":[2],"translation":[2.,0.,0.]},
            {"name":"RigHinge","translation":[1.,0.,0.]}
        ],
        "meshes":[{"primitives":[{"attributes":{"POSITION":positions,"JOINTS_0":joint,"WEIGHTS_0":weights}}]}],
        "skins":[{"name":"TestRig","inverseBindMatrices":matrices,"joints":[1,2],"skeleton":1}],
        "animations":[
            if root_motion { animation("RunRoot",1,"translation",translation,"LINEAR") }
            else { animation("Lift",2,"translation",translation,"LINEAR") },
            animation("Turn",2,"rotation",rotation,"LINEAR"),
            animation("Stretch",1,"scale",scale,"STEP"),
            animation("Ease",2,"translation",cubic,"CUBICSPLINE")
        ]
    });
    if textured {
        let uv = data.floats(&[[0.0, 0.0], [0.5, 1.0], [1.0, 0.0]], "VEC2");
        let colors = data.floats(&[[1.0, 1.0, 1.0, 1.0]; 3], "VEC4");
        let mut png = std::io::Cursor::new(Vec::new());
        let palette = [
            [241, 43, 50, 255],
            [37, 210, 86, 255],
            [36, 114, 244, 255],
            [245, 205, 37, 255],
        ];
        let pixels =
            image::RgbaImage::from_fn(2, 2, |x, y| image::Rgba(palette[(y * 2 + x) as usize]));
        pixels.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let view = data.views.len();
        data.views.push(
            json!({"buffer": 0, "byteOffset": data.bytes.len(), "byteLength": png.get_ref().len()}),
        );
        data.bytes.extend(png.into_inner());
        while !data.bytes.len().is_multiple_of(4) {
            data.bytes.push(0);
        }
        let primitive = &mut doc["meshes"][0]["primitives"][0];
        primitive["attributes"]["TEXCOORD_1"] = json!(uv);
        primitive["attributes"]["COLOR_0"] = json!(colors);
        primitive["material"] = json!(0);
        doc["materials"] = json!([{
            "name": "Four colors", "doubleSided": true, "alphaMode": "MASK", "alphaCutoff": 0.4,
            "extensions":{"KHR_materials_unlit":{}},
            "pbrMetallicRoughness":{"baseColorFactor":[1.0, 1.0, 1.0, 1.0], "baseColorTexture":{
                "index": 0, "extensions":{"KHR_texture_transform":{"texCoord": 1, "scale": [0.75,0.75], "offset": [0.125,0.125]}}
            }}
        }]);
        doc["extensionsUsed"] = json!(["KHR_materials_unlit", "KHR_texture_transform"]);
        doc["textures"] = json!([{"sampler":0,"source":0}]);
        doc["samplers"] = json!([{"magFilter":9728,"minFilter":9728,"wrapS":33071,"wrapT":33648}]);
        doc["images"] = json!([{"bufferView":view,"mimeType":"image/png"}]);
    }
    pack(doc, data)
}

fn pack(mut doc: Value, data: Binary) -> Vec<u8> {
    doc["bufferViews"] = json!(data.views);
    doc["accessors"] = json!(data.accessors);
    doc["buffers"] = json!([{"byteLength":data.bytes.len()}]);
    let mut text = serde_json::to_vec(&doc).unwrap();
    while !text.len().is_multiple_of(4) {
        text.push(b' ');
    }
    let mut result = b"glTF".to_vec();
    result.extend(2_u32.to_le_bytes());
    result.extend(((28 + text.len() + data.bytes.len()) as u32).to_le_bytes());
    result.extend((text.len() as u32).to_le_bytes());
    result.extend(b"JSON");
    result.extend(text);
    result.extend((data.bytes.len() as u32).to_le_bytes());
    result.extend(b"BIN\0");
    result.extend(data.bytes);
    result
}

#[allow(dead_code)] // The generated release samples use the regular rig.
pub fn morph_glb() -> Vec<u8> {
    let mut data = Binary::default();
    let position = data.floats(&[[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]], "VEC3");
    data.accessors[position]["min"] = json!([0., 0., 0.]);
    data.accessors[position]["max"] = json!([1., 1., 0.]);
    let raise = data.floats(&[[0., 0., 0.], [0., 0., 0.], [0., 2., 0.]], "VEC3");
    data.accessors[raise]["min"] = json!([0., 0., 0.]);
    data.accessors[raise]["max"] = json!([0., 2., 0.]);
    let sideways = data.floats(&[[0., 0., 0.], [0., 0., 0.], [1., 0., 0.]], "VEC3");
    data.accessors[sideways]["min"] = json!([0., 0., 0.]);
    data.accessors[sideways]["max"] = json!([1., 0., 0.]);
    let times = data.floats(&[[0.], [2.]], "SCALAR");
    data.accessors[times]["min"] = json!([0.]);
    data.accessors[times]["max"] = json!([2.]);
    let weights = data.floats(&[[0.], [1.], [1.], [0.]], "SCALAR");
    // Each key stores the incoming tangent, weights and outgoing tangent.
    let cubic_keys = [[0., 0.], [0., 1.], [2., 0.], [0., 0.], [1., 0.], [0., 0.]];
    let cubic_values: Vec<_> = cubic_keys
        .into_iter()
        .flatten()
        .map(|value| [value])
        .collect();
    let cubic = data.floats(&cubic_values, "SCALAR");
    let animation = |name, output, interpolation| {
        json!({
            "name":name,
            "channels":[{"sampler":0,"target":{"node":0,"path":"weights"}}],
            "samplers":[{"input":times,"output":output,"interpolation":interpolation}]
        })
    };
    pack(
        json!({
            "asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0,1]}],
            "nodes":[{"mesh":0,"weights":[0.5,0.]},{"mesh":0,"translation":[3.,0.,0.]}],
            "meshes":[{"weights":[1.,0.],"primitives":[{
                "attributes":{"POSITION":position}, "targets":[{"POSITION":raise},{"POSITION":sideways}]
            }]}],
            "animations":[animation("Linear",weights,"LINEAR"),animation("Step",weights,"STEP"),
                          animation("Cubic",cubic,"CUBICSPLINE")]
        }),
        data,
    )
}
