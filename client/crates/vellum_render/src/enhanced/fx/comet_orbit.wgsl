// The AI's thinking indicator sits beneath the opponent's life orb. The two
// heads follow the same tilted ellipse, leaving a short wake and loose sparks.
const VFX_COMET_ORBIT: u32 = 44u;
const BLOOM_GAIN_COMET_ORBIT: f32 = 0.20;

const ORBIT_TAU: f32 = 6.2831853;

fn orbit_point(angle: f32) -> vec2<f32> {
    let x = cos(angle) * 31.0;
    return vec2<f32>(x, sin(angle) * 12.9 - x * 0.10);
}

fn orbit_glow(p: vec2<f32>, radius: f32) -> f32 {
    return exp(-dot(p, p) / (radius * radius));
}

fn orbit_head(p: vec2<f32>, radius: f32, hot: vec3<f32>, glow: vec3<f32>) -> vec3<f32> {
    let q = abs(p) / radius;
    let spokes = exp(-q.x * 0.75 - q.y * 4.5) + exp(-q.x * 4.5 - q.y * 0.65);
    let diamond = 1.0 - smoothstep(0.55, 1.1, q.x + q.y);
    return hot * (diamond * 0.95 + spokes * 0.30) + glow * orbit_glow(q, 2.1) * 0.28;
}

fn shade_comet_orbit(uv: vec2<f32>, time: f32, fade: f32) -> vec4<f32> {
    let p = (uv - vec2<f32>(0.5)) * vec2<f32>(116.0, 67.0);
    var light = vec3<f32>(0.0);
    for (var i = 0u; i < 2u; i++) {
        let second = i == 1u;
        let angle = ORBIT_TAU * (time / 1.57 + select(0.0, 0.49, second)) + 0.25;
        let head = orbit_point(angle);
        let depth = 0.80 + 0.20 * sin(angle);
        let hot = select(vec3<f32>(1.0, 0.88, 0.60), vec3<f32>(0.61, 0.88, 1.0), second);
        let glow = select(vec3<f32>(1.0, 0.47, 0.10), vec3<f32>(0.16, 0.52, 1.0), second);
        let radius = select(2.23, 1.82, second);
        light += orbit_head(p - head, radius, hot, glow) * depth * 1.25;
        light += glow * orbit_glow(p - head, 5.0) * 0.20;

        // Overlapping segments describe the curve, and taking their maximum keeps
        // the trail even where segments meet.
        var wake = vec3<f32>(0.0);
        var previous = head;
        for (var j = 1u; j <= 10u; j++) {
            let age = f32(j) / 10.0;
            let at = orbit_point(angle - age * 1.88);
            let strength = (1.0 - age) * (1.0 - age) * depth;
            let distance = vfx_segment(p, previous, at);
            let width = mix(1.4, 0.55, age);
            let filament = exp(-pow(distance / width, 2.0));
            let haze = exp(-pow(distance / (width + 2.1), 2.0));
            wake = max(wake, (hot * filament * 0.44 + glow * haze * 0.37) * strength);
            previous = at;
        }
        light += wake;

        // Sparks drift away from the wake and fade before starting again.
        for (var j = 0u; j < 5u; j++) {
            let seed = f32(j) + 0.5 * f32(i);
            let age = fract(time * 1.38 + f32(j) / 5.0 + 0.42 * f32(i));
            let spread = 0.10 + 0.30 * abs(sin(seed * 8.31));
            let at = orbit_point(angle - 0.34 - age * 1.95) * (1.0 + spread * age);
            let life = smoothstep(0.0, 0.16, age) * (1.0 - smoothstep(0.40, 1.0, age));
            let size = mix(0.70, 1.35, abs(sin(seed * 5.2)));
            let q = p - at;
            light += (hot * orbit_glow(q, size) * 0.73
                + glow * orbit_glow(q, 2.3) * 0.35) * life;
        }
    }
    return vec4<f32>(light * fade * vfx_quad_edge(uv, 0.72), 0.0);
}
