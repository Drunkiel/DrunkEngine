// The structures have the same layout as those in `uniforms.rs`.

struct View {
    view_projection: mat4x4f,
    // From clip space to the world.
    inverse: mat4x4f,
    // The position with w = 1, or the direction to it with w = 0 without perspective.
    camera: vec4f,
    // Multiplied with a position, this is the distance along the view.
    depth: vec4f,
    // Light from the sky as spherical harmonics.
    irradiance: array<vec4f, 9>,
    // Of the sky above, at the horizon and below. Colors are linear.
    sky_colors: array<vec4f, 3>,
    // The rotation, the brightness, and the strength of its light and in reflections.
    sky: vec4f,
    // From the world to the shadow maps.
    cascades: array<mat4x4f, 4>,
    // Where each of them ends.
    cascade_ends: vec4f,
    // The size of their pixels in the world.
    cascade_pixels: vec4f,
    // The strength of shadows.
    shadow_strength: f32,
    light_count: u32,
    has_panorama: u32,
    // 1 if the first light is a sun that can be seen in the sky.
    has_sun: u32,
}

struct Material {
    // Linear, with alpha.
    color: vec4f,
    emission: vec3f,
    alpha_cutoff: f32,
    tiling: vec2f,
    offset: vec2f,
    metallic: f32,
    roughness: f32,
    normal_strength: f32,
    occlusion_strength: f32,
    is_unlit: u32,
    has_normal_map: u32,
    padding: vec2u,
}

struct Light {
    position: vec3f,
    // 0 for light that comes from a direction.
    range: f32,
    direction: vec3f,
    // Cosine of the angle where a spot light ends, or -2 for point lights.
    outer: f32,
    color: vec3f,
    inner: f32,
}

@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var<storage, read> materials: array<Material>;
@group(0) @binding(2) var<storage, read> lights: array<Light>;
@group(0) @binding(3) var<storage, read> bones: array<mat4x4f>;
@group(0) @binding(4) var shadow_maps: texture_depth_2d_array;
@group(0) @binding(5) var shadow_sampler: sampler_comparison;
// What surfaces reflect. Rough ones use the smaller pictures.
@group(0) @binding(6) var reflections: texture_2d<f32>;
@group(0) @binding(7) var panorama: texture_2d<f32>;
@group(0) @binding(8) var sky_sampler: sampler;

@group(1) @binding(0) var color_map: texture_2d<f32>;
@group(1) @binding(1) var metallic_map: texture_2d<f32>;
@group(1) @binding(2) var roughness_map: texture_2d<f32>;
@group(1) @binding(3) var normal_map: texture_2d<f32>;
@group(1) @binding(4) var occlusion_map: texture_2d<f32>;
@group(1) @binding(5) var emission_map: texture_2d<f32>;
@group(1) @binding(6) var material_sampler: sampler;

const PI = 3.14159265;

struct MeshVertex {
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
}

struct MeshInstance {
    @location(3) transform_x: vec4f,
    @location(4) transform_y: vec4f,
    @location(5) transform_z: vec4f,
    @location(6) transform_w: vec4f,
    @location(7) color: vec4f,
    // The material, the first bone, whether it receives shadows, and the shadow map that is
    // drawn at the moment.
    @location(8) numbers: vec4u,
}

struct SkinVertex {
    @location(9) bones: vec4u,
    @location(10) weights: vec4f,
}

struct MeshFragment {
    @builtin(position) clip_position: vec4f,
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) @interpolate(flat) color: vec4f,
    @location(4) @interpolate(flat) numbers: vec4u,
}

fn instance_matrix(instance: MeshInstance) -> mat4x4f {
    return mat4x4f(
        instance.transform_x,
        instance.transform_y,
        instance.transform_z,
        instance.transform_w,
    );
}

fn skin_matrix(instance: MeshInstance, skin: SkinVertex) -> mat4x4f {
    let first = instance.numbers.y;
    return bones[first + skin.bones.x] * skin.weights.x
        + bones[first + skin.bones.y] * skin.weights.y
        + bones[first + skin.bones.z] * skin.weights.z
        + bones[first + skin.bones.w] * skin.weights.w;
}

fn place(vertex: MeshVertex, instance: MeshInstance, transform: mat4x4f) -> MeshFragment {
    let position = transform * vec4f(vertex.position, 1.0);

    // Normals need the inverse transposed matrix, which up to its length is this.
    let x = transform[0].xyz;
    let y = transform[1].xyz;
    let z = transform[2].xyz;
    let cofactors = mat3x3f(cross(y, z), cross(z, x), cross(x, y));
    // Mirrored objects would be lit from the wrong side otherwise.
    let side = select(1.0, -1.0, dot(cross(x, y), z) < 0.0);

    let material = materials[instance.numbers.x];
    var out: MeshFragment;
    out.clip_position = view.view_projection * position;
    out.position = position.xyz;
    out.normal = cofactors * vertex.normal * side;
    out.uv = vertex.uv * material.tiling + material.offset;
    out.color = instance.color * material.color;
    out.numbers = instance.numbers;
    return out;
}

@vertex
fn mesh_vertex(vertex: MeshVertex, instance: MeshInstance) -> MeshFragment {
    return place(vertex, instance, instance_matrix(instance));
}

@vertex
fn skinned_vertex(
    vertex: MeshVertex,
    instance: MeshInstance,
    skin: SkinVertex,
) -> MeshFragment {
    return place(vertex, instance, skin_matrix(instance, skin));
}

fn in_shadow_map(fragment: MeshFragment) -> MeshFragment {
    var out = fragment;
    out.clip_position = view.cascades[fragment.numbers.w] * vec4f(fragment.position, 1.0);
    return out;
}

@vertex
fn shadow_vertex(vertex: MeshVertex, instance: MeshInstance) -> MeshFragment {
    return in_shadow_map(place(vertex, instance, instance_matrix(instance)));
}

@vertex
fn skinned_shadow_vertex(
    vertex: MeshVertex,
    instance: MeshInstance,
    skin: SkinVertex,
) -> MeshFragment {
    return in_shadow_map(place(vertex, instance, skin_matrix(instance, skin)));
}

@fragment
fn shadow_fragment(in: MeshFragment) {
    let alpha = in.color.a * textureSample(color_map, material_sampler, in.uv).a;
    if alpha < materials[in.numbers.x].alpha_cutoff {
        discard;
    }
}

@fragment
fn opaque_fragment(in: MeshFragment, @builtin(front_facing) is_front: bool) -> @location(0) vec4f {
    return vec4f(surface(in, is_front).rgb, 1.0);
}

@fragment
fn cutout_fragment(in: MeshFragment, @builtin(front_facing) is_front: bool) -> @location(0) vec4f {
    let color = surface(in, is_front);
    if color.a < materials[in.numbers.x].alpha_cutoff {
        discard;
    }
    return vec4f(color.rgb, 1.0);
}

@fragment
fn transparent_fragment(
    in: MeshFragment,
    @builtin(front_facing) is_front: bool,
) -> @location(0) vec4f {
    return surface(in, is_front);
}

// The normal with the details of the normal map. The directions of the map in the world
// follow from how its coordinates change between pixels, so meshes need no tangents.
fn detailed_normal(in: MeshFragment, normal: vec3f, strength: f32) -> vec3f {
    let texel = textureSample(normal_map, material_sampler, in.uv).xyz;
    let position_x = dpdx(in.position);
    let position_y = dpdy(in.position);
    let uv_x = dpdx(in.uv);
    let uv_y = dpdy(in.uv);
    let across_x = cross(normal, position_x);
    let across_y = cross(position_y, normal);
    let tangent = across_y * uv_x.x + across_x * uv_y.x;
    let bitangent = across_y * uv_x.y + across_x * uv_y.y;
    let longest = max(dot(tangent, tangent), dot(bitangent, bitangent));
    if longest <= 0.0 {
        return normal;
    }
    let scale = inverseSqrt(longest);
    let detail = (texel * 2.0 - 1.0) * vec3f(strength, strength, 1.0);
    // Rows of images go down, but Y in normal maps points up.
    return normalize(
        tangent * scale * detail.x - bitangent * scale * detail.y + normal * detail.z
    );
}

// The color of a point of a mesh in sRGB, and its alpha.
fn surface(in: MeshFragment, is_front: bool) -> vec4f {
    let material = materials[in.numbers.x];
    // All maps are read before anything depends on them, as derivatives need it.
    let color = in.color * textureSample(color_map, material_sampler, in.uv);
    let metallic_texel = textureSample(metallic_map, material_sampler, in.uv).b;
    let roughness_texel = textureSample(roughness_map, material_sampler, in.uv).g;
    let occlusion_texel = textureSample(occlusion_map, material_sampler, in.uv).r;
    let emission_texel = textureSample(emission_map, material_sampler, in.uv).rgb;
    let to_camera = normalize(view.camera.xyz - in.position * view.camera.w);
    let smooth_normal = normalize(in.normal) * select(-1.0, 1.0, is_front);
    let map_normal = detailed_normal(in, smooth_normal, material.normal_strength);
    let normal = select(smooth_normal, map_normal, material.has_normal_map == 1u);

    let emission = material.emission * emission_texel;
    if material.is_unlit == 1u {
        return vec4f(to_srgb(color.rgb + emission), color.a);
    }
    let metallic = material.metallic * metallic_texel;
    let roughness = clamp(material.roughness * roughness_texel, 0.045, 1.0);
    let occlusion = mix(1.0, occlusion_texel, material.occlusion_strength);

    // Metals have a colored reflection and nothing else.
    let diffuse = color.rgb * (1.0 - metallic);
    let reflectance = mix(vec3f(0.04), color.rgb, metallic);
    let facing = max(dot(normal, to_camera), 1e-4);

    var light = vec3f(0.0);
    for (var i = 0u; i < view.light_count; i++) {
        let source = lights[i];
        var strength = received(source, in.position);
        if strength <= 0.0 {
            continue;
        }
        var to_light = -source.direction;
        if source.range > 0.0 {
            to_light = normalize(source.position - in.position);
        }
        let angle = dot(normal, to_light);
        if angle <= 0.0 {
            continue;
        }
        if i == 0u && view.shadow_strength > 0.0 && in.numbers.z == 1u {
            strength *= sun_visibility(in.position, smooth_normal);
        }
        let highlight = specular(normal, to_camera, to_light, facing, angle, roughness, reflectance);
        light += (diffuse + highlight) * source.color * (strength * angle);
    }

    let ambient = max(sky_light(normal), vec3f(0.0)) * view.sky.z;
    light += diffuse * ambient * occlusion;
    let mirrored = reflected(reflect(-to_camera, normal), roughness) * view.sky.w;
    light += mirrored * visible_reflection(reflectance, roughness, facing) * occlusion;
    return vec4f(to_srgb(light + emission), color.a);
}

// How much of the light of a source arrives at a point, without shadows.
fn received(light: Light, position: vec3f) -> f32 {
    if light.range <= 0.0 {
        return 1.0;
    }
    let path = position - light.position;
    let distance = length(path);
    let part = distance / light.range;
    let window = clamp(1.0 - part * part * part * part, 0.0, 1.0);
    let strength = window * window / (1.0 + 25.0 * part * part);
    if light.outer < -1.0 {
        return strength;
    }
    let angle = dot(path / max(distance, 1e-4), light.direction);
    return strength * smoothstep(light.outer, max(light.inner, light.outer + 1e-4), angle);
}

// Light that a slightly rough surface reflects towards the camera (GGX). White light of
// strength 1 makes a white surface white, so there is no division by pi.
fn specular(
    normal: vec3f,
    to_camera: vec3f,
    to_light: vec3f,
    facing: f32,
    angle: f32,
    roughness: f32,
    reflectance: vec3f,
) -> vec3f {
    let half_way = normalize(to_camera + to_light);
    let alpha = roughness * roughness;
    let alpha_squared = alpha * alpha;
    let cosine = max(dot(normal, half_way), 0.0);
    let base = cosine * cosine * (alpha_squared - 1.0) + 1.0;
    let distribution = alpha_squared / max(base * base, 1e-7);
    let blocked = angle * sqrt(facing * facing * (1.0 - alpha_squared) + alpha_squared)
        + facing * sqrt(angle * angle * (1.0 - alpha_squared) + alpha_squared);
    let edge = pow(1.0 - max(dot(to_light, half_way), 0.0), 5.0);
    let fresnel = reflectance + (1.0 - reflectance) * edge;
    return fresnel * (distribution * 0.5 / max(blocked, 1e-5));
}

// The part of the surroundings that a surface reflects (approximation by Karis).
fn visible_reflection(reflectance: vec3f, roughness: f32, facing: f32) -> vec3f {
    let r = roughness * vec4f(-1.0, -0.0275, -0.572, 0.022) + vec4f(1.0, 0.0425, 1.04, -0.04);
    let a = min(r.x * r.x, exp2(-9.28 * facing)) * r.x + r.y;
    return reflectance * (-1.04 * a + r.z) + 1.04 * a + r.w;
}

fn sky_light(normal: vec3f) -> vec3f {
    let d = turned(normal);
    let c = &view.irradiance;
    let light = (*c)[0].rgb * 0.282095
        + ((*c)[1].rgb * d.y + (*c)[2].rgb * d.z + (*c)[3].rgb * d.x) * 0.488603
        + ((*c)[4].rgb * d.x * d.y + (*c)[5].rgb * d.y * d.z + (*c)[7].rgb * d.x * d.z) * 1.092548
        + (*c)[6].rgb * 0.315392 * (3.0 * d.z * d.z - 1.0)
        + (*c)[8].rgb * 0.546274 * (d.x * d.x - d.y * d.y);
    return light * view.sky.y;
}

// A direction in the panorama.
fn turned(direction: vec3f) -> vec3f {
    let s = sin(view.sky.x);
    let c = cos(view.sky.x);
    return vec3f(c * direction.x - s * direction.z, direction.y, s * direction.x + c * direction.z);
}

fn panorama_uv(direction: vec3f) -> vec2f {
    let d = turned(direction);
    return vec2f(atan2(d.x, d.z) / (2.0 * PI) + 0.5, acos(clamp(d.y, -1.0, 1.0)) / PI);
}

fn reflected(direction: vec3f, roughness: f32) -> vec3f {
    let uv = panorama_uv(direction);
    let level = roughness * f32(textureNumLevels(reflections) - 1u);
    var color = textureSampleLevel(reflections, sky_sampler, uv, level).rgb;
    // The pictures are small, so mirrors use the original.
    if view.has_panorama == 1u && roughness < 0.2 {
        let sharp = textureSampleLevel(panorama, sky_sampler, uv, 0.0).rgb;
        color = mix(sharp, color, roughness / 0.2);
    }
    return color * view.sky.y;
}

// How much of the light of the sun arrives, from 0 to 1.
fn sun_visibility(position: vec3f, normal: vec3f) -> f32 {
    let depth = dot(view.depth, vec4f(position, 1.0));
    if depth >= view.cascade_ends.w {
        return 1.0;
    }
    var index = 0;
    while index < 3 && depth >= view.cascade_ends[index] {
        index += 1;
    }
    // Away from the surface, so that it does not throw a shadow on itself.
    let to_light = -lights[0].direction;
    let slope = 1.0 - clamp(dot(normal, to_light), 0.0, 1.0);
    let moved = position + normal * view.cascade_pixels[index] * (0.6 + 1.8 * slope);
    let place = view.cascades[index] * vec4f(moved, 1.0);
    let uv = vec2f(place.x * 0.5 + 0.5, 0.5 - place.y * 0.5);
    let pixel = 1.0 / f32(textureDimensions(shadow_maps).x);
    var sum = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let point = uv + vec2f(f32(x), f32(y)) * pixel;
            sum += textureSampleCompareLevel(shadow_maps, shadow_sampler, point, index, place.z);
        }
    }
    let end = view.cascade_ends.w;
    let fade = smoothstep(end * 0.9, end, depth);
    return mix(1.0, sum / 9.0, view.shadow_strength * (1.0 - fade));
}

struct SkyFragment {
    @builtin(position) clip_position: vec4f,
    @location(0) place: vec2f,
}

// One triangle that covers the picture, behind everything.
@vertex
fn sky_vertex(@builtin(vertex_index) index: u32) -> SkyFragment {
    let corner = vec2f(f32(index & 1u), f32(index >> 1u)) * 4.0 - 1.0;
    var out: SkyFragment;
    out.clip_position = vec4f(corner, 1.0, 1.0);
    out.place = corner;
    return out;
}

@fragment
fn sky_fragment(in: SkyFragment) -> @location(0) vec4f {
    let near = view.inverse * vec4f(in.place, 0.0, 1.0);
    let far = view.inverse * vec4f(in.place, 1.0, 1.0);
    let direction = normalize(far.xyz / far.w - near.xyz / near.w);
    var color: vec3f;
    if view.has_panorama == 1u {
        color = textureSampleLevel(panorama, sky_sampler, panorama_uv(direction), 0.0).rgb;
    } else {
        // The same as `SkyView::gradient`.
        if direction.y >= 0.0 {
            color = mix(view.sky_colors[1].rgb, view.sky_colors[0].rgb, sqrt(direction.y));
        } else {
            let part = sqrt(min(-direction.y * 6.0, 1.0));
            color = mix(view.sky_colors[1].rgb, view.sky_colors[2].rgb, part);
        }
        if view.has_sun == 1u {
            let angle = dot(direction, -lights[0].direction);
            let sun = smoothstep(0.99985, 0.99992, angle) * 4.0
                + pow(max(angle, 0.0), 800.0) * 0.4;
            color += lights[0].color * sun;
        }
    }
    return vec4f(to_srgb(color * view.sky.y), 1.0);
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
// The image of a mask, or the same image again.
@group(2) @binding(0) var mask_texture: texture_2d<f32>;
@group(2) @binding(1) var mask_sampler: sampler;

struct SpriteVertex {
    @location(0) position: vec3f,
    @location(1) uv: vec2f,
    @location(2) color: vec4f,
    // Negative without a mask.
    @location(3) mask_uv: vec2f,
}

struct SpriteFragment {
    @builtin(position) clip_position: vec4f,
    @location(0) uv: vec2f,
    @location(1) color: vec4f,
    @location(2) mask_uv: vec2f,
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
    out.mask_uv = vertex.mask_uv;
    // Colors are multiplied by their alpha, like those of the textures. Otherwise the
    // colors of invisible pixels would show at the edges of sprites.
    out.color = vec4f(vertex.color.rgb * vertex.color.a, vertex.color.a);
    return out;
}

@fragment
fn sprite_fragment(in: SpriteFragment) -> @location(0) vec4f {
    let color = textureSample(sprite_texture, sprite_sampler, in.uv) * in.color;
    let mask = textureSample(mask_texture, mask_sampler, in.mask_uv).a;
    return color * select(mask, 1.0, in.mask_uv.x < -0.5);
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
