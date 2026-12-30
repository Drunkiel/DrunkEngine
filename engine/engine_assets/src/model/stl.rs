//! STL files: triangles without materials or objects, as used for 3D printing.

use std::path::Path;

use glam::{Quat, Vec3, vec3};

use super::{ModelNode, RawModel, build::RawMesh, read_file};

pub fn read(path: &Path) -> Result<RawModel, String> {
    let bytes = read_file(path)?;
    let corners = read_binary(&bytes)
        .or_else(|| read_text(&bytes))
        .ok_or("this is not an STL file")?;
    let mut mesh = RawMesh::default();
    // Mirrored, so the order of the corners turns around.
    for [a, b, c] in corners.as_chunks::<3>().0 {
        mesh.positions.extend([a, c, b].map(|p| converted(*p)));
    }
    mesh.parts = vec![(0..mesh.positions.len() as u32).collect()];
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    Ok(RawModel {
        nodes: vec![ModelNode {
            name: name.clone().into_owned(),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
            mesh: Some(0),
            materials: vec![None],
            ..ModelNode::default()
        }],
        meshes: vec![(name.into_owned(), mesh)],
        ..RawModel::default()
    })
}

/// The format does not define axes, but Z up is usual. Its front, -Y, becomes Z.
fn converted(point: Vec3) -> Vec3 {
    vec3(-point.x, point.z, -point.y)
}

fn read_binary(bytes: &[u8]) -> Option<Vec<Vec3>> {
    let (count, triangles) = bytes.get(80..)?.split_first_chunk()?;
    let count = u32::from_le_bytes(*count) as usize;
    // Files with text can start in the same way, but not with a fitting length.
    if triangles.len() < count.checked_mul(50)? {
        return None;
    }
    let number = |bytes: &[u8; 4]| f32::from_le_bytes(*bytes);
    let mut corners = Vec::with_capacity(count * 3);
    for triangle in triangles.as_chunks::<50>().0.iter().take(count) {
        // Three numbers for the normal are followed by nine for the corners.
        let numbers: [f32; 12] =
            std::array::from_fn(|i| number(triangle[i * 4..].first_chunk().unwrap_or(&[0; 4])));
        corners.extend(
            numbers[3..]
                .as_chunks::<3>()
                .0
                .iter()
                .map(|p| Vec3::from(*p)),
        );
    }
    Some(corners)
}

fn read_text(bytes: &[u8]) -> Option<Vec<Vec3>> {
    let text = std::str::from_utf8(bytes).ok()?;
    let mut words = text.split_ascii_whitespace();
    if words.next()? != "solid" {
        return None;
    }
    let mut corners = Vec::new();
    while let Some(word) = words.next() {
        if word == "vertex" {
            let mut number = || words.next()?.parse().ok();
            corners.push(vec3(number()?, number()?, number()?));
        }
    }
    Some(corners)
}
