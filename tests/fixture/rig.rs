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

pub fn glb() -> Vec<u8> {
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
    let translation = data.floats(&[[1., 0., 0.], [1., 2., 0.]], "VEC3");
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
    let mut text = serde_json::to_vec(&json!({
        "asset":{"version":"2.0"}, "scene":0, "scenes":[{"nodes":[0,1]}],
        "nodes":[
            {"name":"ControlledMesh","mesh":0,"skin":0},
            {"name":"RigRoot","children":[2],"translation":[2.,0.,0.]},
            {"name":"RigHinge","translation":[1.,0.,0.]}
        ],
        "meshes":[{"primitives":[{"attributes":{"POSITION":positions,"JOINTS_0":joint,"WEIGHTS_0":weights}}]}],
        "skins":[{"name":"TestRig","inverseBindMatrices":matrices,"joints":[1,2],"skeleton":1}],
        "animations":[
            animation("Lift",2,"translation",translation,"LINEAR"),
            animation("Turn",2,"rotation",rotation,"LINEAR"),
            animation("Stretch",1,"scale",scale,"STEP"),
            animation("Ease",2,"translation",cubic,"CUBICSPLINE")
        ],
        "bufferViews":data.views,"accessors":data.accessors,"buffers":[{"byteLength":data.bytes.len()}]
    })).unwrap();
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
