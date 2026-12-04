use anyhow::Result;
use serde_json::{json, Value};
use std::borrow::Cow;

#[derive(Default)]
pub(super) struct MeshGlb {
    pub(super) bin: Vec<u8>,
    pub(super) views: Vec<Value>,
    accessors: Vec<Value>,
}

impl MeshGlb {
    pub(super) fn accessor(
        &mut self,
        start: usize,
        target: Option<u32>,
        mut value: Value,
    ) -> usize {
        value["bufferView"] = json!(self.views.len());
        let mut view = json!({"buffer":0,"byteOffset":start,"byteLength":self.bin.len()-start});
        if let Some(target) = target {
            view["target"] = json!(target);
        }
        self.views.push(view);
        let index = self.accessors.len();
        self.accessors.push(value);
        index
    }

    pub(super) fn document(name: &str, primitives: Vec<Value>) -> Value {
        json!({
            "asset":{"version":"2.0","generator":"Game Asset Studio"},
            "meshes":[{"name":name,"primitives":primitives}],
            "nodes":[{"name":name,"mesh":0}],"scenes":[{"nodes":[0]}],"scene":0
        })
    }

    pub(super) fn finish(self, mut data: Value) -> Result<Vec<u8>> {
        data["buffers"] = json!([{"byteLength":self.bin.len()}]);
        data["bufferViews"] = json!(self.views);
        data["accessors"] = json!(self.accessors);
        let glb = gltf::binary::Glb {
            header: gltf::binary::Header {
                magic: *b"glTF",
                version: 2,
                length: 0,
            },
            json: Cow::Owned(serde_json::to_vec(&data)?),
            bin: Some(Cow::Owned(self.bin)),
        };
        let mut bytes = Vec::new();
        glb.to_writer(&mut bytes)?;
        Ok(bytes)
    }
}
