//! glTF 2.0, as text with separate files (`.gltf`) or as one binary file (`.glb`).

use std::{collections::HashMap, path::Path};

use base64::{Engine, engine::general_purpose::STANDARD};
use glam::{Mat4, Quat, Vec3, Vec4, vec2, vec3};
use gltf::{
    Document, Gltf, Node, Primitive,
    animation::{Interpolation, util::ReadOutputs},
    buffer, image,
    material::AlphaMode,
    mesh::Mode,
};

use super::{
    ModelNode, RawClip, RawImage, RawMaterial, RawModel, SAMPLE_RATE,
    build::{RawMesh, strongest_bones},
    read_file,
};
use crate::{MaterialData, Shader, SurfaceMode, animation::BoneTrack};

pub fn read(path: &Path) -> Result<RawModel, String> {
    let gltf = Gltf::from_slice(&read_file(path)?).map_err(|error| error.to_string())?;
    let folder = path.parent().unwrap_or(Path::new(""));
    let buffers = read_buffers(&gltf.document, gltf.blob, folder)?;
    let document = &gltf.document;
    let mut model = RawModel {
        images: read_images(document, &buffers)?,
        ..RawModel::default()
    };
    for (index, material) in document.materials().enumerate() {
        let name = material
            .name()
            .map_or_else(|| format!("Material {index}"), str::to_owned);
        model.materials.push((name, read_material(&material)));
    }

    let scene = document
        .default_scene()
        .or_else(|| document.scenes().next());
    let scene = scene.ok_or("the file contains no scene")?;
    let mut reader = NodeReader {
        buffers: &buffers,
        model,
        meshes: HashMap::new(),
        nodes: HashMap::new(),
        skins: Vec::new(),
    };
    for node in scene.nodes() {
        reader.add(&node, None)?;
    }
    let NodeReader {
        mut model,
        nodes,
        skins,
        ..
    } = reader;
    // The bones of a mesh can be anywhere, so they are looked up at the end.
    for (index, joints) in skins {
        for joint in joints {
            let bone = nodes.get(&joint).copied();
            let bone = bone.ok_or("a mesh uses a bone that is not in the scene")?;
            model.nodes[bone].is_bone = true;
            model.nodes[index].bones.push(bone);
        }
    }
    model.clips = read_clips(document, &buffers, &nodes);
    Ok(model)
}

struct NodeReader<'a> {
    buffers: &'a [Vec<u8>],
    model: RawModel,
    /// Meshes that were read, by their number and that of their skin.
    meshes: HashMap<(usize, Option<usize>), usize>,
    /// Positions in the model by the number in the file.
    nodes: HashMap<usize, usize>,
    /// Nodes with a skin, and its joints.
    skins: Vec<(usize, Vec<usize>)>,
}

impl NodeReader<'_> {
    fn add(&mut self, node: &Node<'_>, parent: Option<usize>) -> Result<(), String> {
        let index = self.model.nodes.len();
        if self.nodes.insert(node.index(), index).is_some() {
            return Err("an object has more than one parent".to_owned());
        }
        let (position, rotation, scale) = node.transform().decomposed();
        let [x, y, z, w] = rotation;
        let name = node
            .name()
            .or_else(|| node.mesh().and_then(|mesh| mesh.name()))
            .map_or_else(|| format!("Object {}", node.index()), str::to_owned);
        self.model.nodes.push(ModelNode {
            name,
            parent,
            position: mirrored(position),
            rotation: Quat::from_xyzw(x, -y, -z, w).normalize(),
            scale: Vec3::from(scale),
            ..ModelNode::default()
        });
        if let Some(mesh) = node.mesh() {
            let key = (mesh.index(), node.skin().map(|skin| skin.index()));
            let primitives = || mesh.primitives().filter(is_drawn);
            let mesh_index = match self.meshes.get(&key) {
                Some(index) => *index,
                None => {
                    let mut raw = RawMesh::default();
                    for primitive in primitives() {
                        read_primitive(&primitive, self.buffers, &mut raw)?;
                    }
                    if let Some(skin) = node.skin() {
                        let vertex = strongest_bones(std::iter::empty());
                        raw.skin.resize(raw.positions.len(), vertex);
                        raw.bind_poses = read_bind_poses(&skin, self.buffers);
                    }
                    let name = mesh
                        .name()
                        .map_or_else(|| format!("Mesh {}", mesh.index()), str::to_owned);
                    self.model.meshes.push((name, raw));
                    self.model.meshes.len() - 1
                }
            };
            self.meshes.insert(key, mesh_index);
            let added = &mut self.model.nodes[index];
            added.mesh = Some(mesh_index);
            added.materials = primitives().map(|p| p.material().index()).collect();
        }
        if node.mesh().is_some()
            && let Some(skin) = node.skin()
        {
            let joints = skin.joints().map(|joint| joint.index()).collect();
            self.skins.push((index, joints));
        }
        for child in node.children() {
            self.add(&child, Some(index))?;
        }
        Ok(())
    }
}

fn mirrored([x, y, z]: [f32; 3]) -> Vec3 {
    vec3(-x, y, z)
}

/// Lines and points are left out.
fn is_drawn(primitive: &Primitive<'_>) -> bool {
    matches!(
        primitive.mode(),
        Mode::Triangles | Mode::TriangleStrip | Mode::TriangleFan
    )
}

/// Adds a primitive as a part of the mesh.
fn read_primitive(
    primitive: &Primitive<'_>,
    buffers: &[Vec<u8>],
    mesh: &mut RawMesh,
) -> Result<(), String> {
    let reader = primitive.reader(|buffer| buffers.get(buffer.index()).map(|data| data.as_slice()));
    let first = mesh.positions.len();
    let positions = reader.read_positions().ok_or("a mesh has no positions")?;
    mesh.positions.extend(positions.map(mirrored));
    let count = mesh.positions.len() - first;
    if let Some(normals) = reader.read_normals() {
        // Only if all parts have some, because the lengths of the lists must be the same.
        if mesh.normals.len() == first {
            mesh.normals.extend(normals.map(mirrored));
        }
    }
    mesh.uvs.resize(first, Default::default());
    if let Some(uvs) = reader.read_tex_coords(0) {
        mesh.uvs.extend(uvs.into_f32().map(|[u, v]| vec2(u, v)));
    }
    mesh.uvs.resize(first + count, Default::default());

    let sets: Vec<_> = (0..2)
        .filter_map(|set| {
            let joints: Vec<_> = reader.read_joints(set)?.into_u16().collect();
            let weights: Vec<_> = reader.read_weights(set)?.into_f32().collect();
            Some((joints, weights))
        })
        .collect();
    if !sets.is_empty() {
        mesh.skin.resize(first, strongest_bones(std::iter::empty()));
        mesh.skin.extend((0..count).map(|vertex| {
            strongest_bones(sets.iter().flat_map(|(joints, weights)| {
                let joints = joints.get(vertex).copied().unwrap_or_default();
                let weights = weights.get(vertex).copied().unwrap_or_default();
                joints.into_iter().zip(weights)
            }))
        }));
    }

    let indices: Vec<u32> = match reader.read_indices() {
        Some(indices) => indices.into_u32().collect(),
        None => (0..count as u32).collect(),
    };
    if indices.iter().any(|index| *index as usize >= count) {
        return Err("a triangle uses a point that does not exist".to_owned());
    }
    let at = |i: usize| indices[i] + first as u32;
    // Mirroring turns triangles around, so two corners are swapped.
    let part = match primitive.mode() {
        Mode::TriangleStrip => (2..indices.len())
            .flat_map(|i| {
                let (b, c) = if i % 2 == 0 { (i, i - 1) } else { (i - 1, i) };
                [at(i - 2), at(b), at(c)]
            })
            .collect(),
        Mode::TriangleFan => (2..indices.len())
            .flat_map(|i| [at(0), at(i), at(i - 1)])
            .collect(),
        _ => (0..indices.len() / 3)
            .flat_map(|i| [at(i * 3), at(i * 3 + 2), at(i * 3 + 1)])
            .collect(),
    };
    mesh.parts.push(part);
    Ok(())
}

fn read_clips(
    document: &Document,
    buffers: &[Vec<u8>],
    nodes: &HashMap<usize, usize>,
) -> Vec<RawClip> {
    let clips = document.animations().map(|animation| {
        // Several channels move the same node.
        let mut tracks: Vec<(usize, BoneTrack)> = Vec::new();
        for channel in animation.channels() {
            let Some(node) = nodes.get(&channel.target().node().index()).copied() else {
                continue;
            };
            let reader =
                channel.reader(|buffer| buffers.get(buffer.index()).map(|data| data.as_slice()));
            let (Some(times), Some(outputs)) = (reader.read_inputs(), reader.read_outputs()) else {
                continue;
            };
            let times: Vec<f32> = times.collect();
            let interpolation = channel.sampler().interpolation();
            let index = tracks.iter().position(|(other, _)| *other == node);
            let index = index.unwrap_or_else(|| {
                tracks.push((node, BoneTrack::default()));
                tracks.len() - 1
            });
            let track = &mut tracks[index].1;
            let vector = |[x, y, z]: [f32; 3]| Vec4::new(x, y, z, 0.0);
            match outputs {
                ReadOutputs::Translations(values) => {
                    for (time, value) in read_keys(&times, values.map(vector), interpolation) {
                        track
                            .positions
                            .push(time, mirrored(value.truncate().into()));
                    }
                }
                ReadOutputs::Scales(values) => {
                    for (time, value) in read_keys(&times, values.map(vector), interpolation) {
                        track.scales.push(time, value.truncate());
                    }
                }
                ReadOutputs::Rotations(values) => {
                    let values = values.into_f32().map(Vec4::from);
                    for (time, value) in read_keys(&times, values, interpolation) {
                        let [x, y, z, w] = value.to_array();
                        let rotation = Quat::from_xyzw(x, -y, -z, w);
                        if rotation.length_squared() > 0.0 {
                            track.rotations.push(time, rotation.normalize());
                        }
                    }
                }
                ReadOutputs::MorphTargetWeights(_) => {}
            }
        }
        RawClip {
            name: animation
                .name()
                .map_or_else(|| format!("Animation {}", animation.index()), str::to_owned),
            frame_rate: SAMPLE_RATE,
            tracks,
        }
    });
    clips.collect()
}

/// Values with straight lines between them, which come close to those in the file.
fn read_keys(
    times: &[f32],
    values: impl Iterator<Item = Vec4>,
    interpolation: Interpolation,
) -> Vec<(f32, Vec4)> {
    let values: Vec<Vec4> = values.collect();
    let is_sorted = times.is_sorted_by(|a, b| a < b);
    match interpolation {
        _ if !is_sorted => Vec::new(),
        Interpolation::Linear => times.iter().copied().zip(values).collect(),
        Interpolation::Step => {
            let mut keys: Vec<(f32, Vec4)> = Vec::new();
            for (time, value) in times.iter().copied().zip(values) {
                if let Some((_, last)) = keys.last().copied() {
                    keys.push((time - (time * 1e-6).max(1e-6), last));
                }
                keys.push((time, value));
            }
            keys
        }
        // For every key the slope before, the value, and the slope after.
        Interpolation::CubicSpline => {
            let triples = values.as_chunks::<3>().0;
            let mut keys = Vec::new();
            for (index, ends) in times.windows(2).enumerate() {
                let (Some([_, a, out]), Some([into, b, _])) =
                    (triples.get(index), triples.get(index + 1))
                else {
                    break;
                };
                let length = ends[1] - ends[0];
                let count = (length * SAMPLE_RATE).ceil().clamp(1.0, 1e4);
                for step in 0..count as u32 {
                    let t = step as f32 / count;
                    let (t2, t3) = (t * t, t * t * t);
                    let value = *a * (2.0 * t3 - 3.0 * t2 + 1.0)
                        + *out * (length * (t3 - 2.0 * t2 + t))
                        + *b * (3.0 * t2 - 2.0 * t3)
                        + *into * (length * (t3 - t2));
                    keys.push((ends[0] + length * t, value));
                }
            }
            if let (Some(time), Some([_, value, _])) = (times.last(), triples.last()) {
                keys.push((*time, *value));
            }
            keys
        }
    }
}

fn read_bind_poses(skin: &gltf::Skin<'_>, buffers: &[Vec<u8>]) -> Vec<Mat4> {
    let count = skin.joints().count();
    let reader = skin.reader(|buffer| buffers.get(buffer.index()).map(|data| data.as_slice()));
    let mirror = Mat4::from_scale(vec3(-1.0, 1.0, 1.0));
    let mut poses: Vec<Mat4> = reader
        .read_inverse_bind_matrices()
        .into_iter()
        .flatten()
        .map(|matrix| mirror * Mat4::from_cols_array_2d(&matrix) * mirror)
        .collect();
    poses.resize(count, Mat4::IDENTITY);
    poses
}

fn read_material(material: &gltf::Material<'_>) -> RawMaterial {
    let pbr = material.pbr_metallic_roughness();
    let image = |texture: gltf::Texture<'_>| Some(texture.source().index());
    let color_info = pbr.base_color_texture();
    let transform = color_info
        .as_ref()
        .and_then(|info| info.texture_transform());
    let metallic_roughness = pbr
        .metallic_roughness_texture()
        .and_then(|info| image(info.texture()));
    let normal = material.normal_texture();
    let occlusion = material.occlusion_texture();
    let [r, g, b, a] = pbr.base_color_factor();
    let [r, g, b] = [r, g, b].map(to_srgb);
    let mut data = MaterialData {
        shader: if material.unlit() {
            Shader::Unlit
        } else {
            Shader::Standard
        },
        surface: match material.alpha_mode() {
            AlphaMode::Opaque => SurfaceMode::Opaque,
            AlphaMode::Mask => SurfaceMode::Cutout,
            AlphaMode::Blend => SurfaceMode::Transparent,
        },
        alpha_cutoff: material.alpha_cutoff().unwrap_or(0.5),
        double_sided: material.double_sided(),
        color: [r, g, b, a],
        metallic: pbr.metallic_factor(),
        smoothness: 1.0 - pbr.roughness_factor(),
        normal_strength: normal.as_ref().map_or(1.0, |normal| normal.scale()),
        occlusion_strength: occlusion.as_ref().map_or(1.0, |o| o.strength()),
        emission: material.emissive_factor().map(to_srgb),
        emission_intensity: material.emissive_strength().unwrap_or(1.0),
        tiling: transform.as_ref().map_or([1.0; 2], |t| t.scale()),
        offset: transform.as_ref().map_or([0.0; 2], |t| t.offset()),
        ..MaterialData::default()
    };
    let mut color_map = color_info.and_then(|info| image(info.texture()));
    // The older model for materials. Metals cannot be told apart in it.
    if let Some(old) = material.pbr_specular_glossiness() {
        let [r, g, b, a] = old.diffuse_factor();
        let [r, g, b] = [r, g, b].map(to_srgb);
        data.color = [r, g, b, a];
        data.metallic = 0.0;
        data.smoothness = old.glossiness_factor();
        color_map = old.diffuse_texture().and_then(|info| image(info.texture()));
    }
    RawMaterial {
        data,
        maps: [
            color_map,
            metallic_roughness,
            metallic_roughness,
            normal.and_then(|normal| image(normal.texture())),
            occlusion.and_then(|occlusion| image(occlusion.texture())),
            material
                .emissive_texture()
                .and_then(|info| image(info.texture())),
        ],
    }
}

/// Colors in the file are linear.
pub fn to_srgb(linear: f32) -> f32 {
    let linear = linear.clamp(0.0, 1.0);
    let value = if linear <= 0.003_130_8 {
        linear * 12.92
    } else {
        1.055 * linear.powf(1.0 / 2.4) - 0.055
    };
    // Four digits are more than a color on a screen has.
    (value * 1e4).round() / 1e4
}

fn read_buffers(
    document: &Document,
    mut blob: Option<Vec<u8>>,
    folder: &Path,
) -> Result<Vec<Vec<u8>>, String> {
    let buffers = document.buffers().map(|buffer| {
        let mut data = match buffer.source() {
            buffer::Source::Bin => blob.take().ok_or("the file contains no data")?,
            buffer::Source::Uri(uri) => match read_data_uri(uri)? {
                Some(data) => data,
                None => read_file(&folder.join(decode_percent(uri)))?,
            },
        };
        if data.len() < buffer.length() {
            return Err("the data of the model is incomplete".to_owned());
        }
        // The reader expects a multiple of four.
        data.resize(data.len().next_multiple_of(4), 0);
        Ok(data)
    });
    buffers.collect()
}

fn read_images(document: &Document, buffers: &[Vec<u8>]) -> Result<Vec<RawImage>, String> {
    let images = document.images().map(|image| {
        let name = image
            .name()
            .map_or_else(|| format!("Image {}", image.index()), str::to_owned);
        Ok(match image.source() {
            image::Source::View { view, .. } => {
                let data = buffers.get(view.buffer().index());
                let bytes = data.and_then(|data| data.get(view.offset()..)?.get(..view.length()));
                RawImage::Embedded {
                    name,
                    bytes: bytes.ok_or("an image is incomplete")?.to_vec(),
                }
            }
            image::Source::Uri { uri, .. } => match read_data_uri(uri)? {
                Some(bytes) => RawImage::Embedded { name, bytes },
                None => RawImage::File(vec![decode_percent(uri)]),
            },
        })
    });
    images.collect()
}

/// The bytes in an address that starts with `data:`, or `None` for other addresses.
fn read_data_uri(uri: &str) -> Result<Option<Vec<u8>>, String> {
    let Some(data) = uri.strip_prefix("data:") else {
        return Ok(None);
    };
    let (_, data) = data.split_once(";base64,").ok_or("unknown kind of data")?;
    let bytes = STANDARD.decode(data).map_err(|error| error.to_string())?;
    Ok(Some(bytes))
}

/// `%20` stands for a space.
fn decode_percent(uri: &str) -> String {
    let mut bytes = Vec::with_capacity(uri.len());
    let mut rest = uri.as_bytes();
    while let Some((first, tail)) = rest.split_first() {
        let code = (*first == b'%')
            .then(|| std::str::from_utf8(tail.get(..2)?).ok())
            .flatten()
            .and_then(|digits| u8::from_str_radix(digits, 16).ok());
        bytes.push(code.unwrap_or(*first));
        rest = if code.is_some() { &tail[2..] } else { tail };
    }
    String::from_utf8_lossy(&bytes).into_owned()
}
