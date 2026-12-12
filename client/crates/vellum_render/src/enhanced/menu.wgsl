// Distances are logical points in an orthographic space with +z toward the
// viewer. The same oblique projection places casters and tests receivers.
const fall = vec2<f32>(0.38, 0.92);
const violet = vec3<f32>(0.32, 0.15, 1.0);
const silver = vec3<f32>(0.50, 0.55, 0.72);

struct Bloom {
    direction: vec2<f32>,
    radius: u32,
    strength: f32,
}
@group(0) @binding(0) var<uniform> bloom: Bloom;
@group(0) @binding(1) var blurred: texture_2d<f32>;
@group(0) @binding(2) var linear_sampler: sampler;
@group(1) @binding(1) var depth_map: texture_depth_2d;
@group(1) @binding(2) var key_sampler: sampler_comparison;

fn depth(z: f32) -> f32 {
    return (32.0 - z) / 48.0;
}

@vertex
fn project(face: Face, @builtin(vertex_index) i: u32) -> Surface {
    let z = face.shape.y + face.light.w;
    var s = quad(face, i, fall * z);
    s.position.z = depth(z);
    return s;
}

fn edge(s: Surface) -> f32 {
    return distance_to_edge(s.point, s.extent, min(s.shape.x, min(s.extent.x, s.extent.y)));
}

@fragment
fn cast_shadow(s: Surface) {
    if edge(s) > 0.0 || s.shape.w < 0.5 {
        discard;
    }
}

// Compare with the blocker in front of this receiver. The separation of
// their planes sets the penumbra of the area key. A small depth bias keeps
// a flat surface from darkening itself.
fn visibility(s: Surface, z: f32, grain: f32) -> f32 {
    let uv = s.uv + fall * z * s.texel;
    let size = vec2<i32>(textureDimensions(depth_map));
    let pixel = clamp(vec2<i32>(uv * vec2<f32>(size)), vec2<i32>(0), size - 1);
    // Include the upstream blocker when estimating the radius so the
    // penumbra does not stop abruptly at the middle of the shadow.
    let upstream = clamp(pixel - vec2<i32>(fall * s.texel * vec2<f32>(size) * 4.0),
        vec2<i32>(0), size - 1);
    let nearest = min(textureLoad(depth_map, pixel, 0), textureLoad(depth_map, upstream, 0));
    let separation = (depth(z) - nearest) * 48.0;
    if separation <= 0.1 {
        return 1.0;
    }
    let step = s.texel * clamp(0.74 * separation, 1.0, 5.0);
    let angle = grain * 6.283185;
    var tap = vec2<f32>(cos(angle), sin(angle));
    var light = 0.0;
    for (var i = 0; i < 12; i++) {
        light += textureSampleCompareLevel(depth_map, key_sampler,
            uv + step * tap * sqrt((f32(i) + 0.5) / 12.0), depth(z + 0.12));
        tap = mat2x2<f32>(-0.73737, 0.67549, -0.67549, -0.73737) * tap;
    }
    return light / 12.0;
}

fn light_vector(s: Surface) -> vec3<f32> {
    return vec3<f32>(s.light.xy - s.point, 35.0 - s.shape.y - s.light.w);
}

fn contact(s: Surface) -> f32 {
    let v = light_vector(s);
    return (1.0 - s.state.z) * s.light.z * 1400.0 / (600.0 + dot(v, v));
}

// A reflection anchors the active edge to the local light. A pair of
// weaker catches follows the diagonal of the broad key.
fn catches(s: Surface, d: f32) -> f32 {
    let p = s.point;
    let h = s.extent;
    let local = spot(p - s.light.xy, vec2<f32>(21.0)) * s.light.z;
    let opposite = spot(p - vec2<f32>(h.x * 0.64, -h.y), vec2<f32>(20.0, 3.7))
        + spot(p - vec2<f32>(-h.x * 0.66, h.y), vec2<f32>(17.0, 3.1));
    let edge_mask = 1.0 - smoothstep(1.0, 6.0, d);
    return (glint(s) + opposite * (0.03 + 0.60 * s.state.x)) * edge_mask
        + local * exp2(-abs(d) / 2.7);
}

// Emit only the bright line in linear light. Opaque interiors erase any
// covered emission, even when the popup has no light of its own.
@fragment
fn emit(s: Surface) -> @location(0) vec4<f32> {
    let d = edge(s);
    let pixel = max(fwidth(s.point.x), 0.001);
    let cover = clamp(0.5 - d / pixel, 0.0, 1.0);
    let rim = clamp(0.5 + (d + 2.4 - 0.9 * s.state.w) / pixel, 0.0, 1.0);
    let power = s.state.x * (0.82 - 0.54 * s.state.w) + contact(s) * 0.36;
    let light = violet * (power * rim) + vec3<f32>(0.82, 0.80, 1.0) * catches(s, d);
    return vec4<f32>(light, 1.0) * cover * s.shape.w;
}

// The signed distance gradient turns the normal continuously around corners.
fn normal(s: Surface, d: f32) -> vec3<f32> {
    let q = abs(s.point) - s.extent + min(s.shape.x, min(s.extent.x, s.extent.y));
    let outward = max(q, vec2<f32>(0.0));
    let axis = select(vec2<f32>(0, 1), vec2<f32>(1, 0), q.x > q.y);
    let direction = select(axis, outward / max(length(outward), 0.001), max(q.x, q.y) > 0.0);
    let slope = smoothstep(-3.2, 0.0, d) * 0.9;
    return normalize(vec3<f32>(sign(s.point) * direction * slope, 1.0));
}

fn reflectance(n: vec3<f32>, light: vec3<f32>, power: f32) -> f32 {
    let half_vector = normalize(light + vec3<f32>(0, 0, 1));
    return pow(max(0.0, dot(n, half_vector)), power);
}

fn srgb(linear: vec3<f32>) -> vec3<f32> {
    let c = max(linear, vec3<f32>(0));
    return select(1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055, 12.92 * c, c < vec3<f32>(0.0031308));
}

@fragment
fn shade(s: Surface) -> @location(0) vec4<f32> {
    let d = edge(s);
    let pixel = max(fwidth(s.point.x), 0.001);
    let inside = clamp(0.5 - d / pixel, 0.0, 1.0);
    let panel = s.shape.z == 0.0;
    let field = s.shape.z == 2.0;
    let rim_width = select(1.45, 2.35, panel) + 0.55 * s.state.y - 0.50 * s.state.w;
    let rim = clamp(0.5 + (d + rim_width) / pixel, 0.0, 1.0);
    let n = normal(s, d);
    let key = normalize(vec3<f32>(-fall, 1));
    let z = s.shape.y + s.light.w;
    let grain = fract(52.982 * fract(dot(s.position.xy, vec2<f32>(0.06711, 0.00584))));
    // The bevel and the floor share one shadow lookup. Outside the
    // panel only the floor receives the shadow.
    let floor = panel && inside < 0.5;
    let light = visibility(s, select(z, -8.0, floor), grain);
    let local = contact(s);
    let uv = 0.5 * (s.point / s.extent + 1.0);
    let diagonal = uv.x + 0.68 * uv.y;
    let streak = spot(vec2<f32>(diagonal - 0.21, uv.y), vec2<f32>(0.14, 0.45))
        + 0.62 * spot(vec2<f32>(diagonal - 1.46, 1.0 - uv.y), vec2<f32>(0.15, 0.33));
    let diffuse = max(0.0, dot(n, key));
    let spec = reflectance(n, key, 22.0);
    let local_spec = reflectance(n, normalize(light_vector(s)), 35.0);
    let base = pow((s.base.rgb + 0.055) / 1.055, vec3<f32>(2.4));
    let shade = select(0.90 - 0.48 * uv.y, 1.0 - 0.16 * uv.y, panel);
    var ink = base * (1.0 - 0.26 * s.state.x) * (shade - select(0.0, 0.21, field)) * (0.48 + 0.77 * diffuse);
    ink += silver * (streak * 0.038 + 0.024 * exp2(-abs(d + 2.0) / 3.4));
    ink += violet * local * (0.039 + 0.032 * local_spec);
    // As the face sinks below its resting height it loses the broad key.
    // Leave the bevel and the reflection at the contact point legible.
    ink *= 1.0 - 0.64 * s.state.w;
    let bevel = silver * (0.34 + 0.36 * diffuse + spec * 0.54 + 0.63 * streak + 0.20 * uv.y);
    let highlight = vec3<f32>(0.84, 0.81, 1.0) * local * (0.21 + 1.6 * local_spec);
    ink = mix(ink, mix(bevel, vec3<f32>(0.62, 0.49, 1.0), s.state.x) + highlight, rim);
    let inset = select(0.0, 1.0 - smoothstep(0.15, 1.05, abs(d + 7.0)), panel);
    ink = mix(ink, silver, inset * 0.10);
    ink *= (0.26 + 0.74 * light) * (1.0 - 0.61 * s.state.z);

    // Filtered light stays with its emitter so a covered row cannot shine
    // through an opaque popup. The tight part survives a zero bloom strength.
    let spread = textureSampleLevel(blurred, linear_sampler, s.uv, 0.0).rgb * bloom.strength;
    let reach = clamp(2.0 + 0.55 * s.shape.y - 1.3 * s.state.w, 1.6, 5.8);
    let spark = catches(s, d);
    let glow = violet * (0.20 * s.state.x + 0.04 * local) * exp2(-abs(d) / reach)
        + spread * min(1.0, s.state.x + local + spark) + vec3<f32>(spark * 0.64);
    let color = srgb(ink + glow) + 0.011 * (grain - 0.5);
    let floor_shadow = select(0.0, 0.30 * (1.0 - light), floor);
    let contact_shadow = 0.32 * exp2(-max(0.0, d) / select(2.2, 14.0, panel));
    let shadow = min(0.74, floor_shadow + contact_shadow);
    let fade = 1.0 - smoothstep(10.0, select(20.0, 45.0, panel), d);
    let spill = srgb(glow) * 0.57;
    return mix(vec4<f32>(spill, shadow), vec4<f32>(color, 1.0), inside) * s.shape.w * fade;
}
