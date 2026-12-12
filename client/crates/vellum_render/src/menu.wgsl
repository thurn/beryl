// Amethyst surfaces are front-facing. All distances, including the light and
// shadow reach, are in logical points until the final projection.
struct Face {
    @location(0) bounds: vec4<f32>,
    @location(1) rect: vec4<f32>,
    @location(2) shape: vec4<f32>,
    @location(3) state: vec4<f32>,
    @location(4) base: vec4<f32>,
    @location(5) projection: vec4<f32>,
}

struct Surface {
    @builtin(position) position: vec4<f32>,
    @location(0) point: vec2<f32>,
    @location(1) @interpolate(flat) extent: vec2<f32>,
    @location(2) @interpolate(flat) shape: vec4<f32>,
    @location(3) @interpolate(flat) state: vec4<f32>,
    @location(4) @interpolate(flat) base: vec3<f32>,
}

@vertex
fn vs(face: Face, @builtin(vertex_index) i: u32) -> Surface {
    let corner = array<vec2<f32>, 6>(
        vec2<f32>(0, 0), vec2<f32>(1, 0), vec2<f32>(0, 1),
        vec2<f32>(0, 1), vec2<f32>(1, 0), vec2<f32>(1, 1));
    let reach = select(20.0, 45.0, face.shape.z == 0.0);
    let low = max(face.rect.xy - reach, face.bounds.xy);
    let high = min(face.rect.xy + face.rect.zw + reach, face.bounds.zw);
    let point = mix(low, max(low, high), corner[i]);
    let clip = point * face.projection.xy + face.projection.zw;
    let half_size = face.rect.zw * 0.5;
    return Surface(vec4<f32>(clip, 0.0, 1.0), point - face.rect.xy - half_size,
        half_size, face.shape, face.state, face.base.rgb);
}

fn distance_to_edge(p: vec2<f32>, extent: vec2<f32>, radius: f32) -> f32 {
    let q = abs(p) - extent + radius;
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - radius;
}

fn spot(delta: vec2<f32>, size: vec2<f32>) -> f32 {
    let offset = delta / size;
    return exp2(-dot(offset, offset));
}

@fragment
fn fs(surface: Surface) -> @location(0) vec4<f32> {
    let p = surface.point;
    let h = surface.extent;
    let uv = 0.5 * (p / h + 1.0);
    let radius = min(surface.shape.x, min(h.x, h.y));
    let elevation = surface.shape.y;
    let panel = surface.shape.z == 0.0;
    let field = surface.shape.z == 2.0;
    let popup = surface.shape.z == 3.0;
    let emphasis = surface.state.x;
    let focus = surface.state.y;
    let disabled = surface.state.z;
    let d = distance_to_edge(p, h, radius);
    let pixel = max(fwidth(p.x), 0.001);
    let inside = clamp(0.5 - d / pixel, 0.0, 1.0);
    let rim_width = select(1.5, 2.5, panel) + 0.55 * focus;
    let rim = clamp(0.5 + (d + rim_width) / pixel, 0.0, 1.0);
    let inset = select(0.0, 1.0 - smoothstep(0.2, 0.95, abs(d + 7.0)), panel);

    // A broad cool reflection crosses the sheet diagonally. The two soft
    // highlights break up the straight edge without changing the letterforms.
    let band = uv.x + 0.62 * uv.y;
    let key = spot(vec2<f32>(band - 0.23, uv.y), vec2<f32>(0.12, 0.41));
    let bounce = spot(vec2<f32>(band - 1.42, 1.0 - uv.y), vec2<f32>(0.15, 0.36));
    let reflection = key + 0.65 * bounce;
    let grain = fract(52.982 * fract(dot(surface.position.xy, vec2<f32>(0.06711, 0.00584))));
    let grain_gain = 0.012 * (grain - 0.5);
    let shade = select(1.03 - 0.40 * uv.y, 1.05 - 0.16 * uv.y, panel || popup);
    var ink = surface.base * (shade - select(0.0, 0.12, field));
    ink += vec3<f32>(0.055, 0.072, 0.104) * reflection + grain_gain;
    ink += vec3<f32>(0.05, 0.04, 0.08) * exp2(-abs(d + 2.0) / 4.0);
    ink *= 1.0 - 0.34 * disabled;
    let silver = vec3<f32>(0.73, 0.76, 0.84);
    let violet = vec3<f32>(0.59, 0.46, 1.0);
    let upper = 1.0 - smoothstep(0.0, 0.08, uv.y);
    let specular = 0.62 + 0.28 * upper + 0.34 * reflection + 0.15 * uv.y;
    let edge = mix(silver * specular, vec3<f32>(0.81, 0.73, 1.0), emphasis);
    ink = mix(ink, silver, inset * 0.32);
    ink = mix(ink, edge, rim * (1.0 - 0.45 * disabled));

    // The penumbra grows as a face rises. Only a small strip outside the
    // rounded edge receives violet spill. The inner half falls off faster.
    let lift = select(elevation, 8.0, panel);
    let shifted = p - vec2<f32>(0.34, 1.08) * lift;
    let distance = max(0.0, distance_to_edge(shifted, h, radius));
    let contact = 0.32 * exp2(-max(d, 0.0) / 2.0);
    let shadow = min(0.73, contact + 0.46 * exp2(-distance / (1.2 + lift)));
    let glow = emphasis * (0.48 * exp2(-abs(d) / 4.8) + 0.24 * exp2(-abs(d) / 1.8));
    let spark = spot(p - vec2<f32>(h.x * 0.62, -h.y), vec2<f32>(17.0, 3.5))
        + spot(p - vec2<f32>(-h.x * 0.67, h.y), vec2<f32>(15.0, 3.0));
    let shine = (0.58 * emphasis + 0.06) * spark;
    let emission = violet * (glow + shine) + vec3<f32>(shine * 0.45);
    let opacity = inside + (1.0 - inside) * shadow;
    return vec4<f32>(ink * inside + emission, opacity) * surface.shape.w;
}
