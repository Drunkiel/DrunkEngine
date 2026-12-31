use std::fs;
use std::sync::atomic::AtomicU32;

use glam::{vec2, vec3};

use super::*;
use crate::{AssetLibrary, MaterialData, Shader, SurfaceMode, is_material, is_model};

struct TestFolder(PathBuf);

impl TestFolder {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("engine_models_{}_{number}", std::process::id());
        let path = std::env::temp_dir().join(name);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn write(&self, name: &str, contents: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, contents).unwrap();
        path
    }

    fn read(&self, name: &str, contents: impl AsRef<[u8]>) -> ModelData {
        let path = self.write(name, contents);
        ModelData::read(&path, 70_000, &ModelSettings::default()).unwrap()
    }
}

impl Drop for TestFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A corner of a box: three triangles and one that closes it. The point furthest from
/// the origin along each axis tells whether the axes are right.
const POINTS: [[f32; 3]; 4] = [
    [0.0, 0.0, 0.0],
    [1.0, 0.0, 0.0],
    [0.0, 2.0, 0.0],
    [0.0, 0.0, 3.0],
];
/// Counterclockwise from the outside, in right-handed coordinates.
const FACES: [[u32; 3]; 4] = [[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]];

fn assert_is_corner(mesh: &MeshData) {
    let (min, max) = mesh.bounds();
    assert!(min.abs_diff_eq(vec3(-1.0, 0.0, 0.0), 1e-4), "{min}");
    assert!(max.abs_diff_eq(vec3(0.0, 2.0, 3.0), 1e-4), "{max}");
    assert_eq!(mesh.indices.len(), 12);
    let center = vec3(-0.25, 0.5, 0.75);
    for triangle in mesh.triangle_indices() {
        let [a, b, c] = triangle.map(|i| mesh.vertices[i as usize]);
        let normal = (b.position - a.position).cross(c.position - a.position);
        assert!(normal.dot(a.position - center) > 0.0, "faces inwards");
        assert!(normal.dot(a.normal) > 0.0, "wrong normal {}", a.normal);
    }
}

#[test]
fn obj_with_materials() {
    let folder = TestFolder::new();
    folder.write(
        "corner.mtl",
        "newmtl Red\nKd 1 0 0\nd 0.5\nnewmtl Blue\nKd 0 0 1\nmap_Kd paint.png\n",
    );
    let mut text = "mtllib corner.mtl\no Corner\n".to_owned();
    for [x, y, z] in POINTS {
        text += &format!("v {x} {y} {z}\nvt {x} {z}\n");
    }
    for (index, [a, b, c]) in FACES.map(|face| face.map(|i| i + 1)).iter().enumerate() {
        text += match index {
            0 => "usemtl Red\n",
            3 => "usemtl Blue\n",
            _ => "",
        };
        text += &format!("f {a}/{a} {b}/{b} {c}/{c}\n");
    }
    let model = folder.read("corner.obj", text);
    let node = &model.nodes[0];
    let mesh = &model.meshes[node.mesh.unwrap()].asset.data;
    assert_eq!(node.name, "Corner");
    assert_is_corner(mesh);
    assert_eq!(mesh.sub_meshes, [0..9, 9..12]);
    // The first row of images is at the top.
    let vertex = mesh.vertices.iter().find(|v| v.position.x < -0.5).unwrap();
    assert_eq!(vertex.uv, vec2(1.0, 1.0));

    let [red, blue] = [0, 1].map(|part| {
        let material = &model.materials[node.materials[part].unwrap()];
        &material.asset
    });
    assert_eq!((red.name.as_str(), blue.name.as_str()), ("Red", "Blue"));
    assert_eq!(red.data.color, [1.0, 0.0, 0.0, 0.5]);
    assert_eq!(red.data.surface, SurfaceMode::Transparent);
    assert_eq!(blue.data.color_map.image, model.images[0].id);
    assert!(matches!(&model.images[0].source, ImageSource::Missing(path) if path == "paint.png"));
}

#[test]
fn stl_as_text_and_binary() {
    let folder = TestFolder::new();
    // Z points up in these files, and -Y to the front.
    let turned = POINTS.map(|[x, y, z]| [x, -z, y]);
    let mut text = "solid corner\n".to_owned();
    let mut bytes = vec![0; 80];
    bytes.extend(4_u32.to_le_bytes());
    for face in FACES {
        text += "facet normal 0 0 0\nouter loop\n";
        bytes.extend([0; 12]);
        for [x, y, z] in face.map(|i| turned[i as usize]) {
            text += &format!("vertex {x} {y} {z}\n");
            bytes.extend([x, y, z].iter().flat_map(|v| v.to_le_bytes()));
        }
        text += "endloop\nendfacet\n";
        bytes.extend([0; 2]);
    }
    for model in [
        folder.read("text.stl", text),
        folder.read("binary.STL", bytes),
    ] {
        assert_is_corner(&model.meshes[0].asset.data);
    }
    let error = ModelData::read(&folder.write("no.stl", "x"), 1, &ModelSettings::default());
    assert!(error.is_err());
}

/// Two bones, one on top of the other, and a triangle that both move.
fn skinned_gltf(uri_of_image: &str) -> String {
    let mut data: Vec<u8> = Vec::new();
    let mut views = Vec::new();
    let mut add = |bytes: Vec<u8>| {
        views.push(format!(
            r#"{{"buffer":0,"byteOffset":{},"byteLength":{}}}"#,
            data.len(),
            bytes.len()
        ));
        data.extend(bytes);
        data.resize(data.len().next_multiple_of(4), 0);
    };
    let floats = |values: &[f32]| values.iter().flat_map(|v| v.to_le_bytes()).collect();
    add(floats(&[1.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 3.0]));
    add(vec![0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0]);
    add(floats(&[
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.25, 0.75, 0.0, 0.0,
    ]));
    let mut poses = Mat4::from_translation(vec3(-5.0, 0.0, 0.0))
        .to_cols_array()
        .to_vec();
    poses.extend(Mat4::from_translation(vec3(-5.0, -1.0, 0.0)).to_cols_array());
    add(floats(&poses));
    // Two seconds: the hip goes to the side, and the head turns around Y.
    add(floats(&[0.0, 2.0]));
    add(floats(&[5.0, 0.0, 0.0, 9.0, 0.0, 0.0]));
    let half = std::f32::consts::FRAC_1_SQRT_2;
    add(floats(&[0.0, 0.0, 0.0, 1.0, 0.0, half, 0.0, half]));
    // A smooth way with horizontal ends.
    add(floats(&[
        1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 2.0, 2.0, 2.0, 0.0, 0.0, 0.0,
    ]));
    let text = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &data);
    format!(
        r#"{{
        "asset": {{"version": "2.0"}},
        "scenes": [{{"nodes": [0, 1]}}],
        "nodes": [
            {{"name": "Body", "mesh": 0, "skin": 0, "translation": [9, 9, 9]}},
            {{"name": "Hip", "children": [2], "translation": [5, 0, 0]}},
            {{"name": "Head", "translation": [0, 1, 0]}}
        ],
        "skins": [{{"joints": [1, 2], "inverseBindMatrices": 3}}],
        "meshes": [{{"name": "Body", "primitives": [
            {{"attributes": {{"POSITION": 0, "JOINTS_0": 1, "WEIGHTS_0": 2}}, "material": 0}}
        ]}}],
        "materials": [{{"name": "Skin", "alphaMode": "MASK", "alphaCutoff": 0.25,
            "doubleSided": true, "emissiveFactor": [1, 0, 0],
            "pbrMetallicRoughness": {{"baseColorFactor": [0.21404, 1, 0, 1],
                "metallicFactor": 0.75, "roughnessFactor": 0.25,
                "baseColorTexture": {{"index": 0}}}}}}],
        "textures": [{{"source": 0}}],
        "images": [{{"uri": "{uri_of_image}"}}],
        "accessors": [
            {{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3",
                "min": [0, 0, 0], "max": [1, 2, 3]}},
            {{"bufferView": 1, "componentType": 5121, "count": 3, "type": "VEC4"}},
            {{"bufferView": 2, "componentType": 5126, "count": 3, "type": "VEC4"}},
            {{"bufferView": 3, "componentType": 5126, "count": 2, "type": "MAT4"}},
            {{"bufferView": 4, "componentType": 5126, "count": 2, "type": "SCALAR",
                "min": [0], "max": [2]}},
            {{"bufferView": 5, "componentType": 5126, "count": 2, "type": "VEC3"}},
            {{"bufferView": 6, "componentType": 5126, "count": 2, "type": "VEC4"}},
            {{"bufferView": 7, "componentType": 5126, "count": 6, "type": "VEC3"}}
        ],
        "animations": [{{"name": "Lean",
            "samplers": [
                {{"input": 4, "output": 5}},
                {{"input": 4, "output": 6, "interpolation": "STEP"}},
                {{"input": 4, "output": 7, "interpolation": "CUBICSPLINE"}}
            ],
            "channels": [
                {{"sampler": 0, "target": {{"node": 1, "path": "translation"}}}},
                {{"sampler": 1, "target": {{"node": 2, "path": "rotation"}}}},
                {{"sampler": 2, "target": {{"node": 2, "path": "scale"}}}}
            ]}}],
        "bufferViews": [{}],
        "buffers": [{{"byteLength": {}, "uri": "data:application/octet-stream;base64,{text}"}}]
        }}"#,
        views.join(","),
        data.len(),
    )
}

#[test]
fn gltf_with_bones() {
    let folder = TestFolder::new();
    folder.write("my paint.png", png());
    let model = folder.read("body.gltf", skinned_gltf("my%20paint.png"));
    let names: Vec<_> = model.nodes.iter().map(|node| node.name.as_str()).collect();
    assert_eq!(names, ["Body", "Hip", "Head"]);
    assert_eq!(model.nodes[2].parent, Some(1));
    let body = &model.nodes[0];
    assert_eq!(body.bones, [1, 2]);
    assert!(model.nodes[1].is_bone && model.nodes[2].is_bone && !body.is_bone);

    let mesh = &model.meshes[0].asset.data;
    let skin = mesh.skin.as_ref().unwrap();
    // Without movements, the bones leave every point where it is.
    for (index, bone) in body.bones.iter().enumerate() {
        let matrix = model.node_matrix(*bone) * skin.bind_poses[index];
        assert!(matrix.abs_diff_eq(Mat4::IDENTITY, 1e-5), "{matrix}");
    }
    let at = mesh
        .vertices
        .iter()
        .position(|v| v.position.z > 2.0)
        .unwrap();
    let vertex = skin.vertices[at];
    assert_eq!((vertex.bones[0], vertex.weights[0]), (1, 0.75));
    let sphere = model.sphere();
    for vertex in &mesh.vertices {
        assert!(vertex.position.distance(sphere.center) <= sphere.radius + 1e-4);
    }

    let material = &model.materials[0].asset.data;
    assert_eq!(material.color, [0.5, 1.0, 0.0, 1.0]);
    assert_eq!((material.metallic, material.smoothness), (0.75, 0.75));
    assert_eq!(material.surface, SurfaceMode::Cutout);
    assert_eq!(material.shader, Shader::Standard);
    assert!(material.double_sided);
    assert!(matches!(&model.images[0].source, ImageSource::File(path) if path.is_file()));
}

#[test]
fn clips_of_gltf_files() {
    let folder = TestFolder::new();
    let path = folder.write("body.gltf", skinned_gltf("paint.png"));
    let settings = ModelSettings {
        scale: 2.0,
        looped_clips: ["Lean".to_owned()].into(),
        ..Default::default()
    };
    let model = ModelData::read(&path, 1, &settings).unwrap();
    let asset = &model.clips[0].asset;
    assert_eq!((asset.name.as_str(), asset.length), ("Lean", 2.0));
    assert!(asset.clip.loop_time);
    let [hip, head] = asset.clip.bones.as_slice() else {
        panic!("wrong tracks");
    };
    assert_eq!((hip.path.as_str(), head.path.as_str()), ("Hip", "Hip/Head"));
    // Mirrored and scaled as the bone itself is.
    assert_eq!(hip.positions.at(0.0).unwrap(), model.nodes[1].position);
    assert_eq!(hip.positions.at(1.0).unwrap(), vec3(-14.0, 0.0, 0.0));
    assert_eq!(head.rotations.at(1.9).unwrap(), Quat::IDENTITY);
    let turned = Quat::from_rotation_y(-90_f32.to_radians());
    assert!(head.rotations.at(2.0).unwrap().abs_diff_eq(turned, 1e-5));
    assert_eq!(head.scales.at(0.0).unwrap(), Vec3::ONE);
    assert_eq!(head.scales.at(2.0).unwrap(), Vec3::splat(2.0));
    assert!(
        head.scales
            .at(1.0)
            .unwrap()
            .abs_diff_eq(Vec3::splat(1.5), 1e-3)
    );
    assert!(head.scales.at(0.4).unwrap().x < 1.2);
}

fn png() -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255]))
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    bytes.into_inner()
}

/// An FBX file as text with a mesh in centimeters that hangs on two bones.
fn fbx() -> String {
    let points: Vec<String> = POINTS
        .iter()
        .flatten()
        .map(|value| (value * 100.0).to_string())
        .collect();
    // The last corner of a face is stored as `-1 - index`.
    let faces: Vec<String> = FACES
        .iter()
        .flat_map(|[a, b, c]| [*a as i32, *b as i32, -1 - *c as i32])
        .map(|index| index.to_string())
        .collect();
    let identity = |y: f32| format!("1,0,0,0,0,1,0,0,0,0,1,0,0,{y},0,1");
    let property = |name: &str, y: f32| format!(r#"P: "{name}", "{name}", "", "A",0,{y},0"#);
    format!(
        r#"; FBX 7.4.0 project file
FBXHeaderExtension:  {{
    FBXHeaderVersion: 1003
    FBXVersion: 7400
}}
GlobalSettings:  {{
    Version: 1000
    Properties70:  {{
        P: "UpAxis", "int", "Integer", "",1
        P: "UpAxisSign", "int", "Integer", "",1
        P: "FrontAxis", "int", "Integer", "",2
        P: "FrontAxisSign", "int", "Integer", "",1
        P: "CoordAxis", "int", "Integer", "",0
        P: "CoordAxisSign", "int", "Integer", "",1
        P: "UnitScaleFactor", "double", "Number", "",1
    }}
}}
Objects:  {{
    Geometry: 10, "Geometry::Corner", "Mesh" {{
        Vertices: *12 {{
            a: {points}
        }}
        PolygonVertexIndex: *12 {{
            a: {faces}
        }}
        GeometryVersion: 124
    }}
    Model: 20, "Model::Corner", "Mesh" {{
        Version: 232
    }}
    Model: 30, "Model::Lower", "LimbNode" {{
        Version: 232
    }}
    Model: 31, "Model::Upper", "LimbNode" {{
        Version: 232
        Properties70:  {{
            {upper}
        }}
    }}
    Deformer: 40, "Deformer::Skin", "Skin" {{
        Version: 101
    }}
    Deformer: 41, "SubDeformer::Lower", "Cluster" {{
        Version: 100
        Indexes: *3 {{
            a: 0,1,3
        }}
        Weights: *3 {{
            a: 1,1,1
        }}
        Transform: *16 {{
            a: {origin}
        }}
        TransformLink: *16 {{
            a: {origin}
        }}
    }}
    Deformer: 42, "SubDeformer::Upper", "Cluster" {{
        Version: 100
        Indexes: *1 {{
            a: 2
        }}
        Weights: *1 {{
            a: 1
        }}
        Transform: *16 {{
            a: {below}
        }}
        TransformLink: *16 {{
            a: {above}
        }}
    }}
    Material: 50, "Material::Paint", "" {{
        Version: 102
        ShadingModel: "phong"
        Properties70:  {{
            P: "DiffuseColor", "Color", "", "A",1,0,0
            P: "ShininessExponent", "Number", "", "A",20
        }}
    }}
    AnimationStack: 60, "AnimStack::Armature|Stretch", "" {{
        Properties70:  {{
            P: "LocalStart", "KTime", "Time", "",0
            P: "LocalStop", "KTime", "Time", "",46186158000
        }}
    }}
    AnimationLayer: 61, "AnimLayer::Base", "" {{
    }}
    AnimationCurveNode: 62, "AnimCurveNode::T", "" {{
        Properties70:  {{
            P: "d|X", "Number", "", "A",0
            P: "d|Y", "Number", "", "A",100
            P: "d|Z", "Number", "", "A",0
        }}
    }}
    AnimationCurve: 63, "AnimCurve::", "" {{
        Default: 100
        KeyVer: 4009
        KeyTime: *2 {{
            a: 0,46186158000
        }}
        KeyValueFloat: *2 {{
            a: 100,300
        }}
        KeyAttrFlags: *1 {{
            a: 4
        }}
        KeyAttrDataFloat: *4 {{
            a: 0,0,0,0
        }}
        KeyAttrRefCount: *1 {{
            a: 2
        }}
    }}
}}
Connections:  {{
    C: "OO",20,0
    C: "OO",30,0
    C: "OO",31,30
    C: "OO",10,20
    C: "OO",50,20
    C: "OO",40,10
    C: "OO",41,40
    C: "OO",42,40
    C: "OO",30,41
    C: "OO",31,42
    C: "OO",61,60
    C: "OO",62,61
    C: "OP",62,31, "Lcl Translation"
    C: "OP",63,62, "d|Y"
}}
"#,
        points = points.join(","),
        faces = faces.join(","),
        upper = property("Lcl Translation", 100.0),
        origin = identity(0.0),
        above = identity(100.0),
        below = identity(-100.0),
    )
}

#[test]
fn fbx_with_bones() {
    let folder = TestFolder::new();
    let model = folder.read("corner.fbx", fbx());
    let corner = model
        .nodes
        .iter()
        .find(|node| node.name == "Corner")
        .unwrap();
    let mesh = &model.meshes[corner.mesh.unwrap()].asset.data;
    assert_is_corner(mesh);
    let bones: Vec<_> = corner
        .bones
        .iter()
        .map(|bone| &model.nodes[*bone])
        .collect();
    assert_eq!(bones[1].name, "Upper");
    assert!(bones[1].is_bone);
    assert!(
        bones[1].position.abs_diff_eq(Vec3::Y, 1e-5),
        "{}",
        bones[1].position
    );
    assert_eq!(bones[1].scale, Vec3::ONE);
    let skin = mesh.skin.as_ref().unwrap();
    for (index, bone) in corner.bones.iter().enumerate() {
        let matrix = model.node_matrix(*bone) * skin.bind_poses[index];
        assert!(matrix.abs_diff_eq(Mat4::IDENTITY, 1e-4), "{matrix}");
    }
    let top = mesh
        .vertices
        .iter()
        .position(|v| v.position.y > 1.0)
        .unwrap();
    assert_eq!(skin.vertices[top].bones[0], 1);
    let material = &model.materials[corner.materials[0].unwrap()].asset;
    assert_eq!(material.name, "Paint");
    assert_eq!(material.data.color, [1.0, 0.0, 0.0, 1.0]);

    // From one meter to three in a second.
    let clip = &model.clips[0].asset;
    assert_eq!((clip.name.as_str(), clip.length), ("Stretch", 1.0));
    let track = clip.clip.bones.iter().find(|t| t.path == "Lower/Upper");
    let positions = &track.unwrap().positions;
    let middle = positions.at(0.5).unwrap();
    assert!(middle.abs_diff_eq(vec3(0.0, 2.0, 0.0), 1e-3), "{middle}");
}

#[test]
fn normals_are_sharp_at_large_angles() {
    let folder = TestFolder::new();
    // Two sides of a roof with a right angle between them.
    let text = "v 0 0 0\nv 0 0 1\nv 1 1 0\nv 1 1 1\nv 2 0 0\nv 2 0 1\n\
                f 1 2 4 3\nf 3 4 6 5\n";
    let path = folder.write("roof.obj", text);
    let normals = |angle| {
        let settings = ModelSettings {
            smoothing_angle: angle,
            scale: 2.0,
            ..ModelSettings::default()
        };
        let model = ModelData::read(&path, 1, &settings).unwrap();
        let mesh = &model.meshes[0].asset.data;
        assert_eq!(mesh.bounds().1.y, 2.0);
        let top = mesh.vertices.iter().filter(|v| v.position.y > 1.0);
        top.map(|v| v.normal).collect::<Vec<_>>()
    };
    let sharp = normals(60.0);
    assert_eq!(sharp.len(), 4);
    assert!(sharp.iter().all(|normal| normal.x.abs() > 0.7));
    let smooth = normals(120.0);
    assert_eq!(smooth.len(), 2);
    assert!(smooth.iter().all(|n| n.abs_diff_eq(Vec3::Y, 1e-5)));
}

#[test]
fn materials_and_images_in_a_project() {
    let folder = TestFolder::new();
    let path = folder.write("body.gltf", skinned_gltf("paint.png"));
    let mut library = AssetLibrary::open(folder.0.clone());
    let model = library.model_at(&path).unwrap().clone();
    let skin = &model.data().unwrap().materials[0];
    let own = library.material(model.id, skin.id).unwrap().clone();
    assert_eq!(own.name, "Skin");
    assert!(library.material_texture(own.data.color_map).is_none());
    assert!(
        library
            .mesh(model.id, model.data().unwrap().meshes[0].id)
            .is_some()
    );

    // The missing image appears.
    folder.write("paint.png", png());
    let changes = library.check().unwrap();
    library.apply(changes);
    let own = library.material(model.id, skin.id).unwrap().clone();
    let texture = library.material_texture(own.data.color_map).unwrap();
    assert_eq!(texture.name, "paint");

    // Another material takes the place of the one in the file.
    let blue = MaterialData {
        color: [0.0, 0.0, 1.0, 1.0],
        color_map: own.data.color_map,
        ..MaterialData::default()
    };
    let blue_path = folder.0.join("Blue.mat");
    let blue_id = library.create_material(&blue_path, blue.clone()).unwrap();
    let mut settings = ModelSettings::default();
    settings.materials.insert("Skin".to_owned(), blue_id);
    library.set_model_settings(&path, settings).unwrap();
    assert!(library.check().is_none());

    let library = AssetLibrary::open(folder.0.clone());
    assert_eq!(library.material(model.id, skin.id).unwrap().data, blue);
    assert_eq!(library.materials().len(), 1);
    assert_eq!(library.find("Blue", is_material), Some(blue_id));
    assert_eq!(library.find("body", is_model), Some(model.id));
}

#[test]
fn damaged_files_are_reported() {
    let folder = TestFolder::new();
    let gltf = skinned_gltf("paint.png");
    for (name, contents) in [
        ("empty.glb", ""),
        ("cut.gltf", &gltf[..gltf.len() / 2]),
        ("bones.gltf", &gltf.replace("[0, 1]}", "[0]}")),
        (
            "short.gltf",
            &gltf.replace(r#""count": 3"#, r#""count": 3000"#),
        ),
        ("text.fbx", "hello"),
    ] {
        let path = folder.write(name, contents);
        let result = ModelData::read(&path, 1, &ModelSettings::default());
        assert!(result.is_err(), "{name}");
    }
}
