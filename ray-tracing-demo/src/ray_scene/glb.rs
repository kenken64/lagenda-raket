use super::{court, motion, player, racket, shuttle, Mesh, Pose, RacketPose};
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs, io, path::Path};

const MATERIALS: [(&str, [f32; 3], f32, f32); 12] = [
    ("Timber", [0.40, 0.215, 0.094], 0.32, 0.0),
    ("Green sports mat", [0.020, 0.146, 0.081], 0.76, 0.0),
    ("Court paint", [0.82, 0.85, 0.81], 0.67, 0.0),
    ("Net cord", [0.021, 0.028, 0.027], 0.90, 0.0),
    ("Ivory", [0.82, 0.85, 0.81], 0.72, 0.0),
    ("White composite", [0.88, 0.91, 0.90], 0.29, 0.0),
    ("Brushed alloy", [0.18, 0.23, 0.26], 0.34, 0.60),
    ("String", [0.82, 0.85, 0.81], 0.62, 0.0),
    ("Sublimated badminton knit", [1.0, 1.0, 1.0], 0.84, 0.0),
    ("Navy", [0.021, 0.039, 0.075], 0.80, 0.0),
    ("Skin", [0.50, 0.235, 0.125], 0.66, 0.0),
    ("Charcoal", [0.025, 0.018, 0.015], 0.82, 0.0),
];

#[derive(Default)]
struct Buffer {
    bytes: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl Buffer {
    fn accessor(&mut self, bytes: &[u8], mut description: Value, target: Option<u32>) -> usize {
        while self.bytes.len() % 4 != 0 {
            self.bytes.push(0);
        }
        let mut view = json!({"buffer":0, "byteOffset":self.bytes.len(), "byteLength":bytes.len()});
        if let Some(target) = target {
            view["target"] = json!(target);
        }
        description["bufferView"] = json!(self.views.len());
        self.views.push(view);
        self.bytes.extend_from_slice(bytes);
        self.accessors.push(description);
        self.accessors.len() - 1
    }

    fn positions(&mut self, values: &[[f32; 3]]) -> usize {
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for p in values {
            for i in 0..3 {
                min[i] = min[i].min(p[i]);
                max[i] = max[i].max(p[i]);
            }
        }
        self.accessor(
            bytemuck::cast_slice(values),
            json!({"componentType":5126,"count":values.len(),
            "type":"VEC3","min":min,"max":max}),
            Some(34962),
        )
    }
}

fn write_model(path: &Path, name: &str, mesh: Mesh, poses: &[(f32, Mesh)]) -> io::Result<()> {
    let mut buffer = Buffer::default();
    let positions: Vec<[f32; 3]> = mesh.vertices.iter().map(|p| [p[0], p[1], p[2]]).collect();
    let position = buffer.positions(&positions);
    let mut targets = Vec::new();
    for (_, pose) in poses {
        assert_eq!(mesh.vertices.len(), pose.vertices.len());
        let deltas: Vec<[f32; 3]> = pose
            .vertices
            .iter()
            .zip(&positions)
            .map(|(p, base)| std::array::from_fn(|i| p[i] - base[i]))
            .collect();
        targets.push(json!({"POSITION":buffer.positions(&deltas)}));
    }
    let mut groups = BTreeMap::<u32, Vec<u32>>::new();
    for (face, &material) in mesh.indices.chunks_exact(3).zip(&mesh.materials) {
        let [a, b, c] = [
            positions[face[0] as usize],
            positions[face[1] as usize],
            positions[face[2] as usize],
        ];
        let normal = super::cross(super::sub(b, a), super::sub(c, a));
        if normal.iter().any(|v| v.abs() > 1e-10) {
            groups.entry(material).or_default().extend_from_slice(face);
        }
    }
    let mut materials = Vec::new();
    let mut primitives = Vec::new();
    for (id, indices) in groups {
        let (label, color, roughness, metallic) = match id {
            16 => ("Gum rubber", [0.47, 0.255, 0.11], 0.83, 0.0),
            20 => ("Teal sleeve and heel", [0.008, 0.282, 0.268], 0.82, 0.0),
            21 => ("Mint binding", [0.135, 0.69, 0.52], 0.76, 0.0),
            _ => MATERIALS[id as usize],
        };
        let accessor = buffer.accessor(
            bytemuck::cast_slice(&indices),
            json!({"componentType":5125,
            "count":indices.len(),"type":"SCALAR"}),
            Some(34963),
        );
        let mut prim = json!({"attributes":{"POSITION":position},"indices":accessor,"material":materials.len()});
        if id == 8 {
            let uv: Vec<[f32; 2]> = mesh
                .vertices
                .iter()
                .map(|p| {
                    let v = p[3] as u32;
                    [(v >> 12) as f32 / 4095.0, (v & 4095) as f32 / 4095.0]
                })
                .collect();
            prim["attributes"]["TEXCOORD_0"] = json!(buffer.accessor(
                bytemuck::cast_slice(&uv),
                json!({"componentType":5126,"count":uv.len(),"type":"VEC2"}),
                Some(34962)
            ));
        }
        if !targets.is_empty() {
            prim["targets"] = json!(targets);
        }
        primitives.push(prim);
        materials.push(json!({"name":label,"doubleSided":true,"pbrMetallicRoughness":{
            "baseColorFactor":[color[0],color[1],color[2],1],"roughnessFactor":roughness,"metallicFactor":metallic}}));
        if id == 8 {
            materials.last_mut().unwrap()["pbrMetallicRoughness"]["baseColorTexture"] =
                json!({"index":0});
        }
    }
    let mut doc = json!({"asset":{"version":"2.0","generator":"Lagenda Raket"},
        "scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"name":name,"mesh":0}],
        "meshes":[{"name":name,"primitives":primitives}],"materials":materials});
    if mesh.materials.contains(&8) {
        while buffer.bytes.len() % 4 != 0 {
            buffer.bytes.push(0);
        }
        let view = buffer.views.len();
        buffer.views.push(
            json!({"buffer":0,"byteOffset":buffer.bytes.len(),"byteLength":super::SHIRT_PNG.len()}),
        );
        buffer.bytes.extend_from_slice(super::SHIRT_PNG);
        doc["images"] =
            json!([{"name":"Badminton shirt","bufferView":view,"mimeType":"image/png"}]);
        doc["textures"] = json!([{"source":0}]);
    }
    if !poses.is_empty() {
        let steps = poses.len() + 1;
        let times: Vec<f32> = std::iter::once(0.0)
            .chain(poses.iter().map(|(frame, _)| frame * 0.020))
            .chain(std::iter::once(motion::SECONDS))
            .collect();
        let weights: Vec<f32> = (0..=steps)
            .flat_map(|frame| {
                (0..poses.len()).map(move |pose| if frame == pose + 1 { 1.0 } else { 0.0 })
            })
            .collect();
        let input = buffer.accessor(
            bytemuck::cast_slice(&times),
            json!({"type":"SCALAR","componentType":5126,
            "count":times.len(),"min":[0.0],"max":[times.last()]}),
            None,
        );
        let output = buffer.accessor(
            bytemuck::cast_slice(&weights),
            json!({"type":"SCALAR","componentType":5126,
            "count":weights.len()}),
            None,
        );
        doc["meshes"][0]["weights"] = json!(vec![0.0; poses.len()]);
        doc["animations"] = json!([{"name":"Smash footwork","channels":[{"sampler":0,"target":{"node":0,"path":"weights"}}],
            "samplers":[{"input":input,"output":output,"interpolation":"LINEAR"}]}]);
    }
    doc["accessors"] = json!(buffer.accessors);
    doc["bufferViews"] = json!(buffer.views);
    doc["buffers"] = json!([{"byteLength":buffer.bytes.len()}]);
    let mut header = serde_json::to_vec(&doc)?;
    while header.len() % 4 != 0 {
        header.push(b' ');
    }
    while buffer.bytes.len() % 4 != 0 {
        buffer.bytes.push(0);
    }
    let length = 28 + header.len() + buffer.bytes.len();
    let mut glb = Vec::with_capacity(length);
    glb.extend(b"glTF");
    glb.extend(2u32.to_le_bytes());
    glb.extend((length as u32).to_le_bytes());
    for (tag, bytes) in [(b"JSON", header), (b"BIN\0", buffer.bytes)] {
        glb.extend((bytes.len() as u32).to_le_bytes());
        glb.extend(tag);
        glb.extend(bytes);
    }
    fs::write(path, glb)
}

pub fn export_models() -> io::Result<()> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("dist/models");
    fs::create_dir_all(&dir)?;
    let mut floor = court();
    // Outside the renderer the net needs physical threads. Match the shader's
    // 19 mm grid and 8.5% thread width with double-sided ribbons.
    let height = |x: f32| 1.524 + 0.026 * (x / 3.05).powi(2);
    for i in -160..=160 {
        let x = i as f32 * 0.019;
        let top = height(x);
        floor.quad(
            [x, top - 0.76, 0.0],
            [x + 0.0016, top - 0.76, 0.0],
            [x + 0.0016, top - 0.038, 0.0],
            [x, top - 0.038, 0.0],
            3,
        );
    }
    for row in 2..40 {
        for i in 0..24 {
            let x = -3.05 + 6.1 * i as f32 / 24.0;
            let next = x + 6.1 / 24.0;
            let y = height(x) - row as f32 * 0.019;
            let end = height(next) - row as f32 * 0.019;
            floor.quad(
                [x, y, 0.0002],
                [next, end, 0.0002],
                [next, end + 0.0016, 0.0002],
                [x, y + 0.0016, 0.0002],
                3,
            );
        }
    }
    write_model(&dir.join("court.glb"), "Court and net", floor, &[])?;
    let mut frame = Mesh::new();
    racket(
        &mut frame,
        RacketPose {
            hand: [0.0; 3],
            angle: 0.0,
            roll: 0.0,
            yaw: 0.0,
        },
    );
    write_model(
        &dir.join("racket.glb"),
        "White badminton racket",
        frame,
        &[],
    )?;
    let mut feathers = Mesh::new();
    shuttle(&mut feathers, [0.0; 3]);
    write_model(
        &dir.join("shuttle.glb"),
        "Feather shuttlecock",
        feathers,
        &[],
    )?;
    // Dense sampling around the three-frame acceleration into impact keeps
    // the portable morph clip in time with the procedural desktop animation.
    let pose = |frame: f32| {
        let mut model = Mesh::new();
        let athlete = Pose::at(frame);
        player(&mut model, &athlete);
        racket(&mut model, athlete.racket());
        for vertex in &mut model.vertices {
            vertex[0] += 0.35;
            vertex[2] -= motion::START_Z;
        }
        model
    };
    let frames = [
        2, 6, 10, 12, 16, 18, 22, 24, 28, 30, 35, 38, 42, 47, 50, 52, 54, 56, 59, 62, 65, 66, 67,
        68, 69, 70, 71, 72, 73, 74, 76, 80, 84, 87, 89, 93, 99, 105, 110, 116, 122, 126,
    ];
    let poses: Vec<_> = frames
        .into_iter()
        .map(|f| (f as f32, pose(f as f32)))
        .collect();
    write_model(
        &dir.join("player.glb"),
        "High jump smash",
        pose(0.0),
        &poses,
    )
}
