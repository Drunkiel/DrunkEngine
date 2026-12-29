struct View {
    view_projection: mat4x4f,
    camera_position: vec4f,
    // Direction the light travels in.
    light_direction: vec4f,
    // Colors are linear.
    light_color: vec4f,
    ambient: vec4f,
}

@group(0) @binding(0) var<uniform> view: View;

struct MeshVertex {
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
}

struct MeshInstance {
    @location(2) transform_x: vec4f,
    @location(3) transform_y: vec4f,
    @location(4) transform_z: vec4f,
    @location(5) transform_w: vec4f,
    @location(6) color: vec4f,
}

struct MeshFragment {
    @builtin(position) clip_position: vec4f,
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) @interpolate(flat) color: vec3f,
}

@vertex
fn mesh_vertex(vertex: MeshVertex, instance: MeshInstance) -> MeshFragment {
    let transform = mat4x4f(
        instance.transform_x,
        instance.transform_y,
        instance.transform_z,
        instance.transform_w,
    );
    let position = transform * vec4f(vertex.position, 1.0);

    // Normals need the inverse transposed matrix, which up to its length is this.
    let x = transform[0].xyz;
    let y = transform[1].xyz;
    let z = transform[2].xyz;
    let normal = mat3x3f(cross(y, z), cross(z, x), cross(x, y)) * vertex.normal;

    var out: MeshFragment;
    out.clip_position = view.view_projection * position;
    out.position = position.xyz;
    out.normal = normal;
    out.color = instance.color.rgb;
    return out;
}

@fragment
fn mesh_fragment(in: MeshFragment) -> @location(0) vec4f {
    // Both sides of a surface are drawn; light the one that is seen. This also
    // corrects the normals of mirrored objects.
    var normal = normalize(in.normal);
    if dot(normal, view.camera_position.xyz - in.position) < 0.0 {
        normal = -normal;
    }
    let direct = max(dot(normal, -view.light_direction.xyz), 0.0);
    // Slightly brighter from above, so that shapes stay readable in the shade.
    let ambient = view.ambient.rgb * (0.8 + 0.4 * normal.y);
    let color = in.color * (view.light_color.rgb * direct + ambient);
    return vec4f(to_srgb(color), 1.0);
}

struct LineFragment {
    @builtin(position) clip_position: vec4f,
    @location(0) color: vec4f,
}

@vertex
fn line_vertex(@location(0) position: vec3f, @location(1) color: vec4f) -> LineFragment {
    var out: LineFragment;
    out.clip_position = view.view_projection * vec4f(position, 1.0);
    out.color = color;
    return out;
}

@fragment
fn line_fragment(in: LineFragment) -> @location(0) vec4f {
    return in.color;
}

@group(1) @binding(0) var sprite_texture: texture_2d<f32>;
@group(1) @binding(1) var sprite_sampler: sampler;

struct SpriteVertex {
    @location(0) position: vec3f,
    @location(1) uv: vec2f,
    @location(2) color: vec4f,
}

struct SpriteFragment {
    @builtin(position) clip_position: vec4f,
    @location(0) uv: vec2f,
    @location(1) color: vec4f,
}

@vertex
fn sprite_vertex(vertex: SpriteVertex) -> SpriteFragment {
    return sprite(vertex, view.view_projection * vec4f(vertex.position, 1.0));
}

// Overlays are in clip space already.
@vertex
fn overlay_vertex(vertex: SpriteVertex) -> SpriteFragment {
    return sprite(vertex, vec4f(vertex.position, 1.0));
}

fn sprite(vertex: SpriteVertex, position: vec4f) -> SpriteFragment {
    var out: SpriteFragment;
    out.clip_position = position;
    out.uv = vertex.uv;
    // Colors are multiplied by their alpha, like those of the textures. Otherwise the
    // colors of invisible pixels would show at the edges of sprites.
    out.color = vec4f(vertex.color.rgb * vertex.color.a, vertex.color.a);
    return out;
}

@fragment
fn sprite_fragment(in: SpriteFragment) -> @location(0) vec4f {
    return textureSample(sprite_texture, sprite_sampler, in.uv) * in.color;
}

// The picture is stored as sRGB, so that eight bits are enough for dark colors.
fn to_srgb(linear: vec3f) -> vec3f {
    let color = clamp(linear, vec3f(0.0), vec3f(1.0));
    return select(
        1.055 * pow(color, vec3f(1.0 / 2.4)) - 0.055,
        12.92 * color,
        color <= vec3f(0.0031308),
    );
}
