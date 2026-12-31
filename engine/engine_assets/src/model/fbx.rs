//! FBX, and OBJ with its MTL files.

use std::{
    collections::{HashMap, hash_map::Entry},
    path::Path,
};

use engine_project::storage;
use glam::{Mat4, Quat, Vec3, Vec4, vec2, vec3};
use ufbx::{
    BakeOpts, BlobOpt, CoordinateAxes, CoordinateAxis, GeometryTransformHandling,
    InheritModeHandling, LoadOpts, MaterialMap, Matrix, MirrorAxis, SpaceConversion, StringOpt,
};

use super::{
    ModelNode, RawClip, RawImage, RawMaterial, RawModel, SAMPLE_RATE,
    build::{RawMesh, strongest_bones},
    gltf::to_srgb,
    read_file,
};
use crate::{MaterialData, Shader, SurfaceMode, animation::BoneTrack, mesh::SkinVertex};

/// The MTL file that an OBJ file names, or the one with the same name.
fn packed_materials(path: &Path, bytes: &[u8]) -> Option<Vec<u8>> {
    if !path.extension()?.eq_ignore_ascii_case("obj") {
        return None;
    }
    let text = String::from_utf8_lossy(bytes);
    let named = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("mtllib "));
    let named = named.map(|name| path.with_file_name(name.trim()));
    let mut candidates = named.into_iter().chain([path.with_extension("mtl")]);
    candidates.find_map(|path| storage::read(&path).ok())
}

pub fn read(path: &Path) -> Result<RawModel, String> {
    let bytes = read_file(path)?;
    let name = path.to_string_lossy();
    // The library can only find it in a folder.
    let materials = storage::is_packed(path).then(|| packed_materials(path, &bytes));
    let options = LoadOpts {
        obj_mtl_data: materials.flatten().map_or(BlobOpt::Unset, BlobOpt::Owned),
        // For the MTL files of an OBJ file.
        filename: StringOpt::Ref(&name),
        load_external_files: true,
        ignore_missing_external_files: true,
        obj_search_mtl_by_filename: true,
        // Unlike in FBX files, these are not known.
        obj_axes: CoordinateAxes::right_handed_y_up(),
        obj_unit_meters: 1.0,
        // X is mirrored, so that the front of a model stays its front.
        target_axes: CoordinateAxes {
            right: CoordinateAxis::NegativeX,
            up: CoordinateAxis::PositiveY,
            front: CoordinateAxis::PositiveZ,
        },
        target_unit_meters: 1.0,
        handedness_conversion_axis: MirrorAxis::X,
        // Objects then have the scale that they have in the program they come from.
        space_conversion: SpaceConversion::ModifyGeometry,
        geometry_transform_handling: GeometryTransformHandling::ModifyGeometry,
        inherit_mode_handling: InheritModeHandling::Compensate,
        clean_skin_weights: true,
        ..LoadOpts::default()
    };
    let scene = ufbx::load_memory(&bytes, options).map_err(|error| {
        let info = error.info();
        let details = if info.is_empty() { "" } else { ": " };
        format!("{}{details}{info}", error.description)
    })?;

    let mut model = RawModel::default();
    let mut images = Images::default();
    for (index, material) in scene.materials.iter().enumerate() {
        let name = named(&material.element.name, "Material", index);
        let material = read_material(material, &mut images);
        model.materials.push((name, material));
    }
    model.images = images.list;

    // Nodes are sorted by their depth. The root only holds the others.
    let mut positions = HashMap::new();
    for node in &scene.nodes {
        if node.is_root {
            continue;
        }
        let index = model.nodes.len();
        positions.insert(node.element.typed_id, index);
        let parent = node.parent.as_ref();
        let transform = &node.local_transform;
        let rotation = transform.rotation;
        model.nodes.push(ModelNode {
            name: named(&node.element.name, "Object", index),
            parent: parent.and_then(|p| positions.get(&p.element.typed_id).copied()),
            position: vector(transform.translation),
            rotation: quaternion(rotation),
            scale: vector(transform.scale),
            is_bone: node.bone.is_some(),
            ..ModelNode::default()
        });
    }
    let mut meshes: HashMap<u32, (usize, Vec<usize>)> = HashMap::new();
    for node in &scene.nodes {
        let Some(mesh) = &node.mesh else {
            continue;
        };
        let Some(index) = positions.get(&node.element.typed_id).copied() else {
            continue;
        };
        let id = mesh.element.typed_id;
        if let Entry::Vacant(entry) = meshes.entry(id) {
            let (raw, parts) = read_mesh(mesh)?;
            if raw.positions.is_empty() {
                continue;
            }
            let name = if mesh.element.name.is_empty() {
                model.nodes[index].name.clone()
            } else {
                mesh.element.name.to_string()
            };
            model.meshes.push((name, raw));
            entry.insert((model.meshes.len() - 1, parts));
        }
        let (mesh_index, parts) = &meshes[&id];
        // Copies of an object can have materials of their own.
        let materials = parts.iter().map(|part| {
            let material = node
                .materials
                .get(*part)
                .or_else(|| mesh.materials.get(*part))?;
            Some(material.element.typed_id as usize)
        });
        let materials = materials.collect();
        let mut bones = Vec::new();
        if let Some(skin) = mesh.skin_deformers.first() {
            for cluster in &skin.clusters {
                let bone = cluster.bone_node.as_ref();
                let bone = bone.and_then(|bone| positions.get(&bone.element.typed_id).copied());
                bones.push(bone.ok_or("a mesh uses a bone that does not exist")?);
            }
        }
        for bone in &bones {
            model.nodes[*bone].is_bone = true;
        }
        let node = &mut model.nodes[index];
        node.mesh = Some(*mesh_index);
        node.materials = materials;
        node.bones = bones;
    }
    model.clips = read_clips(&scene, &positions);
    Ok(model)
}

fn read_clips(scene: &ufbx::Scene, nodes: &HashMap<u32, usize>) -> Vec<RawClip> {
    let mut clips = Vec::new();
    for (index, stack) in scene.anim_stacks.iter().enumerate() {
        let options = BakeOpts {
            trim_start_time: true,
            resample_rate: f64::from(SAMPLE_RATE),
            key_reduction_enabled: true,
            ..BakeOpts::default()
        };
        let name = named(&stack.element.name, "Animation", index);
        let baked = match ufbx::bake_anim(scene, &stack.anim, options) {
            Ok(baked) => baked,
            Err(error) => {
                log::warn!("could not read the animation {name}: {}", error.description);
                continue;
            }
        };
        let mut tracks = Vec::new();
        for node in &baked.nodes {
            let Some(index) = nodes.get(&node.typed_id).copied() else {
                continue;
            };
            let mut track = BoneTrack::default();
            let count = |is_constant, count| if is_constant { 1 } else { count };
            let keys = node.translation_keys.iter();
            for key in keys.take(count(node.constant_translation, usize::MAX)) {
                track.positions.push(key.time as f32, vector(key.value));
            }
            let keys = node.rotation_keys.iter();
            for key in keys.take(count(node.constant_rotation, usize::MAX)) {
                track.rotations.push(key.time as f32, quaternion(key.value));
            }
            let keys = node.scale_keys.iter();
            for key in keys.take(count(node.constant_scale, usize::MAX)) {
                track.scales.push(key.time as f32, vector(key.value));
            }
            tracks.push((index, track));
        }
        if tracks.iter().any(|(_, track)| track.is_moving()) {
            // Programs put the name of the object in front of that of the animation.
            let name = name.rsplit('|').next().unwrap_or(&name).to_owned();
            clips.push(RawClip {
                name,
                frame_rate: SAMPLE_RATE,
                tracks,
            });
        }
    }
    clips
}

fn quaternion(q: ufbx::Quat) -> Quat {
    Quat::from_xyzw(q.x as f32, q.y as f32, q.z as f32, q.w as f32).normalize()
}

fn named(name: &str, kind: &str, index: usize) -> String {
    if name.is_empty() {
        format!("{kind} {index}")
    } else {
        name.to_owned()
    }
}

/// The mesh, and for each of its parts the number of its material.
fn read_mesh(mesh: &ufbx::Mesh) -> Result<(RawMesh, Vec<usize>), String> {
    let mut raw = RawMesh::default();
    let mut parts = Vec::new();
    let skin = mesh.skin_deformers.first();
    if let Some(skin) = skin {
        if skin.clusters.len() > usize::from(u16::MAX) {
            return Err("a mesh has too many bones".to_owned());
        }
        raw.bind_poses = skin
            .clusters
            .iter()
            .map(|c| matrix(&c.geometry_to_bone))
            .collect();
    }
    let has_normals = mesh.vertex_normal.exists;
    let mut triangles = Vec::new();
    for part in &mesh.material_parts {
        if part.num_triangles == 0 {
            continue;
        }
        let mut indices = Vec::with_capacity(part.num_triangles * 3);
        for face in &part.face_indices {
            let face = mesh.faces[*face as usize];
            if face.num_indices < 3 {
                continue;
            }
            triangles.clear();
            ufbx::triangulate_face_vec(&mut triangles, mesh, face);
            for corner in &triangles {
                let corner = *corner as usize;
                indices.push(raw.positions.len() as u32);
                raw.positions.push(vector(mesh.vertex_position[corner]));
                if has_normals {
                    raw.normals.push(vector(mesh.vertex_normal[corner]));
                }
                if mesh.vertex_uv.exists {
                    let uv = mesh.vertex_uv[corner];
                    // The first row of an image is at the top.
                    raw.uvs.push(vec2(uv.x as f32, 1.0 - uv.y as f32));
                }
                if let Some(skin) = skin {
                    let vertex = mesh.vertex_indices[corner] as usize;
                    raw.skin.push(read_skin_vertex(skin, vertex));
                }
            }
        }
        raw.parts.push(indices);
        parts.push(part.index as usize);
    }
    Ok((raw, parts))
}

fn read_skin_vertex(skin: &ufbx::SkinDeformer, vertex: usize) -> SkinVertex {
    let Some(vertex) = skin.vertices.get(vertex) else {
        return strongest_bones(std::iter::empty());
    };
    let weights = (0..vertex.num_weights).filter_map(|i| {
        let weight = skin.weights.get((vertex.weight_begin + i) as usize)?;
        Some((weight.cluster_index as u16, weight.weight as f32))
    });
    strongest_bones(weights)
}

fn vector(v: ufbx::Vec3) -> Vec3 {
    vec3(v.x as f32, v.y as f32, v.z as f32)
}

fn matrix(m: &Matrix) -> Mat4 {
    let column = |x: f64, y: f64, z: f64, w: f32| Vec4::new(x as f32, y as f32, z as f32, w);
    Mat4::from_cols(
        column(m.m00, m.m10, m.m20, 0.0),
        column(m.m01, m.m11, m.m21, 0.0),
        column(m.m02, m.m12, m.m22, 0.0),
        column(m.m03, m.m13, m.m23, 1.0),
    )
}

/// The images that materials use, each once.
#[derive(Default)]
struct Images {
    list: Vec<RawImage>,
    known: HashMap<u32, usize>,
}

impl Images {
    fn add(&mut self, map: &MaterialMap) -> Option<usize> {
        let texture = map.texture.as_ref().filter(|_| map.texture_enabled)?;
        // Layers and nodes of other programs refer to files in the end.
        let texture = if texture.has_file {
            texture
        } else {
            texture.file_textures.first()?
        };
        let id = texture.element.typed_id;
        if let Some(index) = self.known.get(&id) {
            return Some(*index);
        }
        let paths: Vec<String> = [
            &texture.relative_filename,
            &texture.filename,
            &texture.absolute_filename,
        ]
        .into_iter()
        .filter(|path| !path.is_empty())
        .map(|path| path.to_string())
        .collect();
        self.list.push(if texture.content.is_empty() {
            RawImage::File(paths)
        } else {
            let path = paths.first().map_or("Image", String::as_str);
            RawImage::Embedded {
                name: super::file_name(path).to_owned(),
                bytes: texture.content.to_vec(),
            }
        });
        self.known.insert(id, self.list.len() - 1);
        Some(self.list.len() - 1)
    }
}

fn read_material(material: &ufbx::Material, images: &mut Images) -> RawMaterial {
    let pbr = &material.pbr;
    let number = |map: &MaterialMap, default: f32| {
        if map.has_value {
            map.value_vec4.x as f32
        } else {
            default
        }
    };
    let color = |map: &MaterialMap| {
        let value = map.value_vec4;
        [value.x, value.y, value.z].map(|channel| channel as f32)
    };
    let maps = [
        images.add(&pbr.base_color),
        images.add(&pbr.metalness),
        images.add(&pbr.roughness),
        images.add(&pbr.normal_map),
        images.add(&pbr.ambient_occlusion),
        images.add(&pbr.emission_color),
    ];
    let base = if pbr.base_color.has_value {
        let factor = number(&pbr.base_factor, 1.0);
        color(&pbr.base_color).map(|channel| to_srgb(channel * factor))
    } else {
        [1.0; 3]
    };
    // Programs often store a color that is not visible below an image.
    let base = if maps[0].is_some() && base == [0.0; 3] {
        [1.0; 3]
    } else {
        base
    };
    let opacity = number(&pbr.opacity, 1.0).clamp(0.0, 1.0);
    let opacity_image = images.add(&pbr.opacity);
    let surface = if opacity < 0.999 {
        SurfaceMode::Transparent
    } else if opacity_image.is_some() && opacity_image == maps[0] {
        SurfaceMode::Cutout
    } else {
        SurfaceMode::Opaque
    };
    let roughness = number(&pbr.roughness, 0.5).clamp(0.0, 1.0);
    // Values of maps in these formats take the place of the number.
    let factor = |map: Option<usize>, value: f32| if map.is_some() { 1.0 } else { value };
    RawMaterial {
        data: MaterialData {
            shader: if material.features.unlit.enabled {
                Shader::Unlit
            } else {
                Shader::Standard
            },
            surface,
            double_sided: material.features.double_sided.enabled,
            color: [base[0], base[1], base[2], opacity],
            metallic: factor(maps[1], number(&pbr.metalness, 0.0).clamp(0.0, 1.0)),
            smoothness: 1.0 - factor(maps[2], roughness),
            emission: if maps[5].is_some() {
                [1.0; 3]
            } else {
                color(&pbr.emission_color).map(to_srgb)
            },
            emission_intensity: number(&pbr.emission_factor, 1.0).max(0.0),
            ..MaterialData::default()
        },
        maps,
    }
}
