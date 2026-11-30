#version 450
#extension GL_GOOGLE_include_directive : require
#include "post.glsl"
// p0: source texel size, largest circle
void main() {
    vec3 sum = vec3(0.0);
    float weight = 0.0, lo = 1e9, hi = -1e9;
    for (int i = 0; i < 4; i++) {
        vec2 o = vec2((i & 1) == 0 ? -0.5 : 0.5, i < 2 ? -0.5 : 0.5) * u.p[0].xy;
        vec2 uv = clamp(v_uv + o, 0.0, 1.0);
        vec3 c = img(t0, uv).rgb;
        float coc = img(t1, uv).r * 2.0 - 1.0;
        float w = abs(coc) / (max(max(c.r, c.g), c.b) + 1.0);
        sum += c * w;
        weight += w;
        lo = min(lo, coc);
        hi = max(hi, coc);
    }
    vec3 c = sum / max(weight, 0.0001);
    float coc = (-lo > hi ? lo : hi) * u.p[0].z;
    c *= smoothstep(0.0, u.p[0].y * 2.0, abs(coc));
    o_color = vec4(to_linear(c), coc);
}
