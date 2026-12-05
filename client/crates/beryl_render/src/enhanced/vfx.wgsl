// Dedicated Enhanced-tier procedural VFX entry points. Runs in its own pipeline so procedural
// effects never add branches or shadow/atlas texture samples to Baseline's `shader.wgsl` or
// Enhanced's lit `fs_lit`.

struct VfxUniforms {
    view_projection: mat4x4<f32>,
    // The target's size in physical pixels.
    target_size: vec2<f32>,
    // How far the picture of the table is shaken, in physical pixels, x right and y down.
    shake: vec2<f32>,
    // Unused here; kept to match bind group 0's uniform layout.
    masked: vec4<u32>,
};

override SHAKEN: bool = true;

@group(0) @binding(0) var<uniform> u: VfxUniforms;

struct VfxVertexIn {
    @location(0) position: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(4) row0: vec4<f32>,
    @location(5) row1: vec4<f32>,
    @location(6) row2: vec4<f32>,
    @location(7) rect: vec4<u32>,
    @location(8) layer_and_flags: vec2<u32>,
    @location(9) tint: vec4<f32>,
    @location(10) params: vec4<f32>,
};

struct VfxOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) mesh_uv: vec2<f32>,
    @location(1) tint: vec4<f32>,
    @location(2) @interpolate(flat) kind: u32,
    @location(3) @interpolate(flat) style: u32,
    @location(4) @interpolate(flat) params: vec4<f32>,
};

@vertex
fn vs_vfx(v: VfxVertexIn) -> VfxOut {
    let kind = v.rect.x;
    let style = v.rect.w;
    var p = v.position;
    var kept = 1.0;
    var tint = v.tint;
    if (kind == VFX_LINE_RIBBON) {
        let t_start = max(f32(v.rect.y & 255u) / 255.0, 1e-3);
        let t_end = max(f32((v.rect.y >> 8u) & 255u) / 255.0, 1e-3);
        let along = v.position.x + 0.5;
        kept = mix(t_start, t_end, along);
        p.y *= kept;

        let s_start = f32(v.rect.z & 255u) / 127.5 - 1.0;
        let s_end = f32((v.rect.z >> 8u) & 255u) / 127.5 - 1.0;
        let across = length(vec3<f32>(v.row0.y, v.row1.y, v.row2.y));
        let long = max(length(vec3<f32>(v.row0.x, v.row1.x, v.row2.x)), 1e-6);
        p.x += p.y * mix(s_start, s_end, along) * across / long;
        if ((style & LINE_DASHED) != 0u) {
            // `Draw::with_line_dashes` stores the pattern in the unused atlas layer and RGB
            // bytes. Decode it here, once per vertex, and keep the original opacity.
            let period = (v.tint.r + v.tint.g * 256.0) / 257.0;
            tint = vec4<f32>(f32(v.layer_and_flags.x) / 65535.0, period, v.tint.b, v.tint.a);
        }
    }
    let local = vec4<f32>(p, 0.0, 1.0);
    let position = vec3<f32>(dot(v.row0, local), dot(v.row1, local), dot(v.row2, local));
    var clip = u.view_projection * vec4<f32>(position, 1.0);
    if (SHAKEN) {
        clip = vec4<f32>(
            clip.xy + vec2<f32>(u.shake.x, -u.shake.y) * 2.0 / u.target_size * clip.w,
            clip.zw,
        );
    }
    var out: VfxOut;
    out.clip = clip / kept;
    out.mesh_uv = v.uv;
    out.tint = tint;
    // The dashed shape has its own fragment paths. The palette remains part of the style.
    out.kind = kind | (style & LINE_DASHED);
    out.style = style & 511u;
    out.params = v.params;
    return out;
}

fn dispatch_vfx(in: VfxOut) -> vec4<f32> {
    let uv = in.mesh_uv;
    let style = in.style;
    let params = in.params;
    let color = in.tint;
    let time_s = params.x;
    let fade = params.y * color.a;
    let seed = params.z;
    let aspect = params.w;
    let tint = vec4<f32>(color.rgb, fade);
    switch in.kind {
        case VFX_CHEVRON: {
            return shade_attacker_chevron(uv, fade, time_s, seed, aspect, false);
        }
        case VFX_CHEVRON_BLOCKED: {
            return shade_attacker_chevron(uv, fade, time_s, seed, aspect, true);
        }
        case VFX_SHIELD_DOME: {
            return shade_blocker_shield(uv, fade, time_s, seed, aspect);
        }
        case VFX_LINE_RIBBON: {
            return shade_line_ribbon(uv, color.a, style, params);
        }
        case VFX_LINE_HEAD: {
            return shade_line_head(uv, fade, style, params);
        }
        case VFX_DASHED_LINE_RIBBON: {
            return shade_dashed_line_ribbon(uv, color, style, params);
        }
        case VFX_DOUBLE_CHEVRON_HEAD: {
            return shade_double_chevron_head(uv, fade, style, params);
        }
        case VFX_PROBE: {
            return shade_probe(uv, time_s, seed, aspect, tint);
        }
        case VFX_COUNTER_ADD: {
            return shade_counter_add(uv, time_s, seed, aspect, tint);
        }
        case VFX_AMASS: {
            return shade_amass(uv, time_s, seed, aspect, tint);
        }
        case VFX_COUNTER_ADD_NEG: {
            return shade_counter_add_neg(uv, time_s, seed, aspect, tint);
        }
        case VFX_COUNTER_REMOVE: {
            return shade_counter_remove(uv, time_s, seed, aspect, tint);
        }
        case VFX_SHIELD_ADD: {
            return shade_shield_add(uv, time_s, seed, aspect, tint);
        }
        case VFX_SHIELD_REMOVE: {
            return shade_shield_remove(uv, time_s, seed, aspect, tint);
        }
        case VFX_SETTLE: {
            return shade_settle(uv, time_s, seed, aspect, tint, style);
        }
        case VFX_HIGHLIGHT_SHIMMER: {
            return shade_highlight_shimmer(uv, time_s, seed, aspect, tint, style);
        }
        case VFX_HIGHLIGHT_POP: {
            return shade_highlight_pop(uv, time_s, seed, aspect, tint, style);
        }
        case VFX_MYTHIC_ARRIVAL: {
            return shade_mythic_arrival(uv, time_s, seed, aspect, tint);
        }
        case VFX_MANA_BIRTH: {
            return shade_mana_birth(uv, time_s, seed, aspect, tint);
        }
        case VFX_MANA_HIT: {
            return shade_mana_hit(uv, time_s, seed, aspect, tint);
        }
        case VFX_STACK_ENTER: {
            return shade_stack_enter(uv, time_s, seed, aspect, tint);
        }
        case VFX_STACK_EXIT: {
            return shade_stack_exit(uv, time_s, seed, aspect, tint);
        }
        case VFX_BOLT_BIRTH: {
            return shade_bolt_birth(uv, time_s, seed, aspect, tint);
        }
        case VFX_BOLT: {
            return shade_bolt(uv, time_s, seed, aspect, tint);
        }
        case VFX_BOLT_HIT: {
            return shade_bolt_hit(uv, time_s, seed, aspect, tint);
        }
        case VFX_MYTHIC_STACK: {
            return shade_mythic_stack(uv, time_s, seed, aspect, tint);
        }
        case VFX_MYTHIC_STACK_OUTRO: {
            return shade_mythic_stack_outro(uv, time_s, seed, aspect, tint);
        }
        case VFX_CHOICE_FLASH: {
            return shade_choice_flash(uv, time_s, seed, aspect, tint);
        }
        case VFX_PT_PLUMP: {
            return shade_pt_plump(uv, time_s, seed, aspect, tint);
        }
        case VFX_TRANSFORM_FLARE: {
            return shade_transform_flare(uv, time_s, seed, aspect, tint);
        }
        case VFX_BOUNCE: {
            return shade_bounce(uv, time_s, seed, aspect, tint);
        }
        case VFX_LOYALTY_UP: {
            return shade_loyalty_up(uv, time_s, seed, aspect, tint);
        }
        case VFX_LOYALTY_DOWN: {
            return shade_loyalty_down(uv, time_s, seed, aspect, tint);
        }
        case VFX_COMBAT_HIT: {
            return shade_combat_hit(uv, time_s, seed, aspect, tint, style);
        }
        case VFX_LIFE_LOSS: {
            return shade_life_loss(uv, time_s, seed, aspect, tint);
        }
        case VFX_DEFEAT: {
            return shade_defeat(uv, time_s, seed, aspect, tint, style);
        }
        case VFX_MILL: {
            return shade_mill(uv, time_s, seed, aspect, tint);
        }
        case VFX_MILL_END: {
            return shade_mill_end(uv, time_s, seed, aspect, tint);
        }
        case VFX_CYCLE: {
            return shade_cycle(uv, time_s, seed, aspect, tint);
        }
        case VFX_ESCAPE: {
            return shade_escape(uv, time_s, seed, aspect, tint);
        }
        case VFX_SHUFFLE: {
            return shade_shuffle(uv, time_s, seed, aspect, tint);
        }
        case VFX_SCRY: {
            return shade_scry(uv, time_s, seed, aspect, tint);
        }
        case VFX_SCRY_END: {
            return shade_scry_end(uv, time_s, seed, aspect, tint);
        }
        case VFX_LIFE_UP: {
            return shade_life_up(uv, time_s, seed, aspect, tint, style);
        }
        case VFX_TURN_FRAME: {
            return shade_turn_frame(uv, time_s, seed, aspect, tint, style);
        }
        case VFX_DECISION_GLOW: {
            return shade_decision_glow(uv, time_s, seed, aspect, tint);
        }
        case VFX_COMET_ORBIT: {
            return shade_comet_orbit(uv, time_s, fade);
        }
        case VFX_EXILE: {
            return shade_exile(uv, time_s, seed, aspect, tint);
        }
        case VFX_DEATH: {
            return shade_death(uv, time_s, seed, aspect, tint);
        }
        case VFX_DEATH_EDGE: {
            return shade_death_edge(uv, time_s, seed, aspect, tint);
        }
        case VFX_SELECT_BURST: {
            return shade_select_burst(uv, time_s, seed, aspect, tint);
        }
        case VFX_RESULT_BANNER: {
            return shade_result_banner(uv, time_s, seed, aspect, tint);
        }
        case VFX_AMBIENT: {
            return shade_ambient(uv, time_s, seed, aspect, tint);
        }
        case VFX_AMBIENT_MOTE: {
            return shade_ambient_mote(uv, tint);
        }
        case VFX_SUMMONING_SICKNESS: {
            return shade_summoning_sickness(uv, time_s, seed, tint);
        }
        case VFX_STACK_COPY: {
            return shade_stack_copy(uv, time_s, seed, aspect, tint);
        }
        case VFX_GRAVEYARD_WISPS: {
            return shade_graveyard_wisps(uv, time_s, seed, aspect, tint);
        }
        case VFX_EXILE_CAST_WISPS: {
            return shade_exile_cast_wisps(uv, time_s, seed, aspect, tint);
        }
        case VFX_PLAYER_PROTECTION: {
            return shade_player_protection(uv, time_s, seed, aspect, tint);
        }
        case VFX_WARP: {
            return shade_warp(uv, time_s, seed, aspect, tint);
        }
        default: {
            return vec4<f32>(0.0);
        }
    }
}

fn vfx_bloom_gain(kind: u32, style: u32) -> f32 {
    switch kind {
        case VFX_CHEVRON: {
            return BLOOM_GAIN_UNBLOCKED;
        }
        case VFX_CHEVRON_BLOCKED, VFX_SHIELD_DOME: {
            return BLOOM_GAIN_GOLDEN;
        }
        case VFX_LINE_RIBBON, VFX_LINE_HEAD, VFX_DASHED_LINE_RIBBON, VFX_DOUBLE_CHEVRON_HEAD: {
            return line_bloom_gain(style);
        }
        case VFX_PROBE: {
            return BLOOM_GAIN_PROBE;
        }
        case VFX_COUNTER_ADD: {
            return BLOOM_GAIN_COUNTER_ADD;
        }
        case VFX_AMASS: {
            return BLOOM_GAIN_AMASS;
        }
        case VFX_COUNTER_ADD_NEG: {
            return BLOOM_GAIN_COUNTER_NEG;
        }
        case VFX_COUNTER_REMOVE: {
            return BLOOM_GAIN_COUNTER_REMOVE;
        }
        case VFX_SHIELD_ADD: {
            return BLOOM_GAIN_SHIELD_ADD;
        }
        case VFX_SHIELD_REMOVE: {
            return BLOOM_GAIN_SHIELD_REMOVE;
        }
        case VFX_SETTLE: {
            return BLOOM_GAIN_SETTLE;
        }
        case VFX_HIGHLIGHT_SHIMMER: {
            return BLOOM_GAIN_HIGHLIGHT_SHIMMER;
        }
        case VFX_HIGHLIGHT_POP: {
            return BLOOM_GAIN_HIGHLIGHT_POP;
        }
        case VFX_MYTHIC_ARRIVAL: {
            return BLOOM_GAIN_MYTHIC_ARRIVAL;
        }
        case VFX_MANA_BIRTH: {
            return BLOOM_GAIN_MANA_BIRTH;
        }
        case VFX_MANA_HIT: {
            return BLOOM_GAIN_MANA_HIT;
        }
        case VFX_STACK_ENTER: {
            return BLOOM_GAIN_STACK_ENTER;
        }
        case VFX_STACK_EXIT: {
            return BLOOM_GAIN_STACK_EXIT;
        }
        case VFX_BOLT_BIRTH: {
            return BLOOM_GAIN_BOLT_BIRTH;
        }
        case VFX_BOLT: {
            return BLOOM_GAIN_BOLT;
        }
        case VFX_BOLT_HIT: {
            return BLOOM_GAIN_BOLT_HIT;
        }
        case VFX_MYTHIC_STACK: {
            return BLOOM_GAIN_MYTHIC_STACK;
        }
        case VFX_MYTHIC_STACK_OUTRO: {
            return BLOOM_GAIN_MYTHIC_STACK_OUTRO;
        }
        case VFX_CHOICE_FLASH: {
            return BLOOM_GAIN_CHOICE_FLASH;
        }
        case VFX_PT_PLUMP: {
            return BLOOM_GAIN_PT_PLUMP;
        }
        case VFX_TRANSFORM_FLARE: {
            return BLOOM_GAIN_TRANSFORM_FLARE;
        }
        case VFX_BOUNCE: {
            return BLOOM_GAIN_BOUNCE;
        }
        case VFX_LOYALTY_UP: {
            return BLOOM_GAIN_LOYALTY_UP;
        }
        case VFX_LOYALTY_DOWN: {
            return BLOOM_GAIN_LOYALTY_DOWN;
        }
        case VFX_COMBAT_HIT: {
            return BLOOM_GAIN_COMBAT_HIT;
        }
        case VFX_LIFE_LOSS: {
            return BLOOM_GAIN_LIFE_LOSS;
        }
        case VFX_DEFEAT: {
            return BLOOM_GAIN_DEFEAT;
        }
        case VFX_PLAYER_PROTECTION: {
            return BLOOM_GAIN_PLAYER_PROTECTION;
        }
        case VFX_MILL, VFX_MILL_END: {
            return 0.35;
        }
        case VFX_CYCLE: {
            return 0.25;
        }
        case VFX_ESCAPE: {
            return 0.2;
        }
        case VFX_SHUFFLE: {
            return BLOOM_GAIN_SHUFFLE;
        }
        case VFX_SCRY: {
            return BLOOM_GAIN_SCRY;
        }
        case VFX_SCRY_END: {
            return BLOOM_GAIN_SCRY_END;
        }
        case VFX_LIFE_UP: {
            return BLOOM_GAIN_LIFE_UP;
        }
        case VFX_TURN_FRAME: {
            return BLOOM_GAIN_TURN_FRAME;
        }
        case VFX_DECISION_GLOW: {
            return BLOOM_GAIN_DECISION_GLOW;
        }
        case VFX_COMET_ORBIT: {
            return BLOOM_GAIN_COMET_ORBIT;
        }
        case VFX_EXILE: {
            return BLOOM_GAIN_EXILE;
        }
        case VFX_DEATH: {
            return BLOOM_GAIN_DEATH;
        }
        case VFX_DEATH_EDGE: {
            return BLOOM_GAIN_DEATH_EDGE;
        }
        case VFX_SELECT_BURST: {
            return BLOOM_GAIN_SELECT_BURST;
        }
        case VFX_RESULT_BANNER: {
            return BLOOM_GAIN_RESULT_BANNER;
        }
        case VFX_STACK_COPY: {
            return BLOOM_GAIN_STACK_COPY;
        }
        case VFX_GRAVEYARD_WISPS: {
            return BLOOM_GAIN_GRAVEYARD_WISPS;
        }
        case VFX_WARP: {
            return BLOOM_GAIN_WARP;
        }
        default: {
            return 0.0;
        }
    }
}

@fragment
fn fs_vfx(in: VfxOut) -> @location(0) vec4<f32> {
    return dispatch_vfx(in);
}

@fragment
fn fs_vfx_bloom(in: VfxOut) -> @location(0) vec4<f32> {
    let color = dispatch_vfx(in);
    return vec4<f32>(color.rgb * vfx_bloom_gain(in.kind, in.style), 0.0);
}
