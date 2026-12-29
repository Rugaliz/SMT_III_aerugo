#version 450
#extension GL_GOOGLE_include_directive : require
#include "scene.glsl"
layout(set = 1, binding = 0) uniform sampler2D t_main;
layout(set = 1, binding = 1) uniform sampler2D t_toon;
layout(set = 1, binding = 2) uniform sampler2D t_ramp;
layout(set = 1, binding = 3) uniform sampler2D t_shadow;
layout(set = 1, binding = 4) uniform samplerCube t_around;
layout(location = 0) in vec3 v_pos;
layout(location = 1) in vec3 v_normal;
layout(location = 2) in vec2 v_uv;
layout(location = 3) in vec4 v_color;
layout(location = 4) in float v_fog;
layout(location = 5) in vec2 v_ramp_uv;
layout(location = 6) in vec4 v_shadow;
layout(location = 8) in vec4 v_second;
layout(location = 9) in float v_second_shade;
layout(location = 7) in float v_shade;
layout(location = 0) out vec4 o_color;
// The output's alpha is the part of the pixel the surface covers.
layout(constant_id = 0) const uint COVERAGE = 0;

// The part of the pixel on the visible side (v >= 0) of a cut-out's edge.
float covered(float v) {
    return clamp(v / max(fwidth(v), 1e-5) + 0.5, 0.0, 1.0);
}

vec3 contrast(vec3 c, float k) {
    return k != 0.0 ? 1.0 / (1.0 + exp2((c - 0.5) * -k * 1.442695022)) : c;
}

// Fog: towards the fog color, or towards the color itself for a black one; the product of both in mode 4.
vec3 fogged(vec3 c) {
    vec3 target = s.fog_color.r + s.fog_color.g + s.fog_color.b == 0.0 ? c : s.fog_color.rgb;
    float away = distance(s.clear.xyz, v_pos);
    float fog = s.clear.w != 0.0 && away <= s.clear.w ? v_fog * away / s.clear.w : v_fog;
    vec3 f = mix(c, target, fog);
    if (s.mode.w == 4.0) f = clamp(f * c, 0.0, 1.0);
    return s.fog.w == 0.0 ? f : c;
}

// A model of an effect: the scene's light and ambient added, less the more it glows of its own; shiny ones only by how
// they face the light.
const float EFFECT_MODEL = 6.0;
vec3 effect_light() {
    float glow = s.emission.x * 0.01;
    if (s.mode.y == 0.0 && s.all.w != 0.0) {
        float facing = max(dot(normalize(v_normal), normalize(s.light_vector.xyz)), 0.0) * s.all.w * 0.01;
        return ((s.all.rgb + 1.0) * facing + s.light_color.rgb) * (1.0 + s.toon.x * 0.01);
    }
    return (s.light_color.rgb + s.ambient.rgb) * (1.0 - glow) + glow;
}

vec4 field() {
    vec4 c = s.uv.z != 0.0 ? texture(t_main, v_uv) : vec4(1.0);
    c.rgb *= s.main_color.w == 0.0 ? s.main_color.rgb + 0.5 : s.main_color.rgb;
    c.rgb *= s.adjust.yzw;
    c.rgb *= s.adjust.x;
    if (s.ramp_color.w != 0.0) {
        // A second texture, blended over the first: 1 brightens, 2 adds, 3 subtracts its inverse.
        vec4 l = texture(t_ramp, v_ramp_uv);
        if (all(notEqual(s.ramp_color.rgb, vec3(0.5)))) l.rgb *= s.ramp_color.rgb;
        l.rgb *= s.adjust.yzw * s.adjust.x;
        float k = s.ramp.w * 0.01;
        if (s.ramp.z == 1.0) c.rgb *= 1.0 + l.rgb * k;
        else if (s.ramp.z == 2.0) c.rgb += l.rgb * l.a * k;
        else if (s.ramp.z == 3.0) c.rgb -= 1.0 - l.rgb * l.a * k;
    }
    bool effect = s.mode.x == EFFECT_MODEL;
    if (effect) {
        if (s.uv.w != 0.0) c *= v_color;
    } else if (s.uv.w != 0.0) {
        if (s.mode.y != 0.0) {
            // Lights off: the scene light still tints the baked colors.
            vec3 lit = (s.ambient.rgb + 1.0) * s.light_color.rgb * v_color.rgb;
            c *= s.emission.z != 0.0 ? v_color : vec4(lit, v_color.a);
        } else {
            c *= s.emission.z != 0.0 ? v_color : v_color * 1.5;
            c.rgb *= s.ex_light.rgb;
        }
    } else {
        c.rgb *= s.ex_light.rgb;
    }
    // The shadow of the characters.
    if (v_shade > 0.0) {
        vec2 at = v_shadow.xy / v_shadow.w;
        c.rgb *= 1.0 - texture(t_shadow, vec2(0.5 + 0.5 * at.x, 0.5 - 0.5 * at.y)).r * min(v_shade, 1.0);
    }
    if (v_second_shade > 0.0) {
        vec2 at = v_second.xy / v_second.w;
        c.rgb *= 1.0 - texture(t_shadow, vec2(0.5 + 0.5 * at.x, 0.5 - 0.5 * at.y)).b * min(v_second_shade, 1.0);
    }
    if (effect) c.rgb *= effect_light();
    vec3 rgb = c.rgb * (s.ambient_light.rgb + 0.5);
    float a = c.a * s.alpha.x * 0.01;
    vec3 f = fogged(rgb);
    if (s.mode.z == 0.0) return vec4(f, COVERAGE != 0 ? 1.0 : clamp(a * s.alpha.y, 0.0, 1.0));
    // Transparent by the image's alpha.
    bool blended = s.mode.w == 3.0;
    float at = a * s.alpha.y;
    float edge = blended ? at + s.alpha.w : at - 0.5 - s.alpha.w;
    if (COVERAGE != 0) {
        float cover = covered(edge);
        if (cover <= 0.0) discard;
        return vec4(f * (blended ? at : 1.0), cover);
    }
    if (edge < 0.0) discard;
    float w = blended ? at : 1.0;
    return vec4(f * w, w);
}

vec4 character() {
    vec4 tex = texture(t_main, v_uv);
    vec3 c = tex.rgb * (s.main_color.w == 0.0 ? s.main_color.rgb + 0.5 : s.main_color.rgb);
    c *= s.adjust.yzw * s.adjust.x;
    vec3 n = normalize(v_normal);
    vec3 l = normalize(s.light_vector.xyz);
    if (!gl_FrontFacing) c *= (1.0 - dot(-n, l) * 0.5) * s.emission.y;
    float div = s.toon.z * 0.2;
    c *= max(dot(n, -l), 0.0) * div - div + 1.0;
    float ta = tex.a;
    if (s.uv.w != 0.0) {
        c *= v_color.rgb;
        ta *= v_color.a;
    }
    // The ramp across the light.
    float x = clamp(clamp(dot(n, l) + 0.5, 0.0, 1.0) + s.toon.y, 0.0, 1.0);
    vec3 t = texture(t_toon, vec2(x, s.toon.x * 0.03125)).rgb;
    c *= s.light_color.rgb * t * 1.2 + (1.0 - t * 1.2) * s.ambient.rgb;
    // Rim light on the lit side, rim shade on the other.
    vec3 v = normalize(v_pos - s.camera_pos.xyz);
    float edge = clamp(dot(n, -v), 0.0, 1.0);
    float lit = trunc(t.r + 0.5) * texture(t_toon, vec2(edge, s.toon.w * 0.03125)).r;
    c = (c + 0.01) * 1.4 * lit + c * (1.0 - lit);
    float shade = trunc(1.5 - t.r) * texture(t_toon, vec2(edge, s.toon.w * 0.03125 - 0.03125)).r;
    c = c * 0.5 * shade + c * (1.0 - shade);
    c = c * (s.ambient_light.rgb + 0.5) + tex.rgb * s.emission.x * 0.01;
    float a = ta * s.alpha.x * 0.01;
    if (s.alpha.y != 1.0) {
        if (s.alpha.z != 0.0) c = vec3(s.alpha.z);
        a *= s.alpha.y;
    }
    c = fogged(c);
    float cover = 1.0;
    if (s.mode.z != 0.0) {
        if (COVERAGE != 0) {
            cover = covered(a + s.alpha.w);
            if (cover <= 0.0) discard;
        } else if (a + s.alpha.w < 0.0) {
            discard;
        }
        c *= s.mode.w == 0.0 ? 1.0 : a;
    }
    c = s.main_color.w == 0.0 || s.main_color.w == 2.0 ? c * s.all.rgb : vec3(dot(c, vec3(0.3, 0.6, 0.1)));
    return vec4(clamp(contrast(c, s.emission.w), 0.0, 1.0), COVERAGE != 0 ? cover : clamp(a, 0.0, 1.0));
}

// A shiny surface under one light, the light all round (nine terms, where the shadow's settings are) and what surrounds
// it. adjust: how metallic and how smooth it is, and whether its picture's alpha has a share in that.
float fifth(float v) { return v * v * v * v * v; }
vec4 shiny() {
    vec4 tex = texture(t_main, v_uv);
    vec3 own = tex.rgb * s.main_color.rgb;
    vec3 spec = mix(vec3(0.220916301), own, s.adjust.x);
    float matte = 0.779083729 * (1.0 - s.adjust.x);
    float smoothness = s.adjust.y * (s.adjust.z != 0.0 ? tex.a : 1.0);
    float rough = 1.0 - smoothness;
    vec3 n = normalize(v_normal);
    vec3 e = normalize(v_pos - s.camera_pos.xyz);
    vec3 l = s.light_vector.xyz;
    vec3 h = normalize(l - e);
    float nv = abs(dot(n, -e)), nl = clamp(dot(n, l), 0.0, 1.0);
    float nh = clamp(dot(n, h), 0.0, 1.0), lh = clamp(dot(l, h), 0.0, 1.0);
    mat4 first = s.shadow_view_proj;
    vec4 second = n.yzzx * n.xyzz;
    vec3 all_round = vec3(dot(first[0], vec4(n, 1.0)), dot(first[1], vec4(n, 1.0)), dot(first[2], vec4(n, 1.0)))
        + vec3(dot(first[3], second), dot(s.shadow, second), dot(s.shadow_clip, second))
        + s.ramp.xyz * (n.x * n.x - n.y * n.y);
    all_round = max(1.055 * pow(max(all_round, vec3(0.0)), vec3(0.416666657)) - 0.055, vec3(0.0));
    vec3 around = textureLod(t_around, reflect(e, n), 6.0 * rough * (1.7 - 0.7 * rough)).rgb;
    float bend = 2.0 * lh * lh * rough - 0.5;
    float diffuse = (1.0 + bend * fifth(1.0 - nl)) * (1.0 + bend * fifth(1.0 - nv)) * nl;
    float r = max(rough * rough, 0.002);
    float seen = 0.5 / (nl * (nv * (1.0 - r) + r) + nv * (nl * (1.0 - r) + r) + 1e-5);
    float d = (nh * r * r - nh) * nh + 1.0;
    float gleam = sqrt(max(0.0001, seen * (r * r / (d * d + 1e-7)))) * nl;
    float edge = clamp(smoothness + 1.0 - matte, 0.0, 1.0);
    vec3 c = own * matte * (all_round + s.light_color.rgb * diffuse)
        + gleam * s.light_color.rgb * mix(spec, vec3(1.0), fifth(1.0 - lh))
        + (1.0 - 0.28 * r * rough) * around * mix(spec, vec3(edge), fifth(1.0 - nv));
    return clamp(vec4(c, s.main_color.a * s.alpha.x * 0.01), 0.0, 1.0);
}

void main() {
    if (s.mode.x == 7.0) {
        o_color = shiny();
        return;
    }
    if (s.mode.x == 4.0) {
        // Added particles: twice their colour times the tint and the picture.
        vec4 c = 2.0 * v_color * s.main_color * texture(t_main, v_uv);
        o_color = vec4(clamp(c.rgb, 0.0, 1.0), clamp(c.a, 0.0, 1.0));
        return;
    }
    if (s.mode.x == 5.0) {
        // Multiplied particles: grey where clear, the doubled product where solid.
        vec4 c = texture(t_main, v_uv) * v_color;
        o_color = clamp(c.a * (c * vec4(2.0, 2.0, 2.0, 1.0) - 0.5) + 0.5, 0.0, 1.0);
        return;
    }
    if (s.mode.x == 3.0) {
        // Effect sprites: their picture times their colours.
        o_color = clamp(texture(t_main, v_uv) * v_color, 0.0, 1.0);
        return;
    }
    if (s.mode.x == 2.0) {
        // Effect meshes: their vertex colours.
        o_color = clamp(v_color, 0.0, 1.0);
        return;
    }
    o_color = s.mode.x == 1.0 ? character() : clamp(field(), 0.0, 1.0);
}
