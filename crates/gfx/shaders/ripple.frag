#version 450
#extension GL_GOOGLE_include_directive : require
#include "post.glsl"
// Ripples bending the image: t0 the image, t1 the wave (one row).
// p[0] = (aspect, 1, 1 / wave speed, 0), p[1] = (1, 1 / aspect, strength, 0), p[2..6] = drops (centre, area, time),
// p[7] = reflection colour.
float wave(float phase, float r) {
    return (textureLod(t1, vec2(phase - r * u.p[0].z, 0.0), 0.0).a - 0.5) * 2.0;
}
void main() {
    vec4 c = img(t0, v_uv);
    for (int i = 0; i < 5; i++) {
        vec4 d = u.p[2 + i];
        if (!(0.01 < d.w)) continue;
        vec2 v = v_uv * u.p[0].xy - d.xy * u.p[0].xy;
        float phase = d.w * d.z * 0.5;
        float w0 = wave(phase, length(v));
        vec2 dd = vec2(wave(phase, length(v + vec2(0.01, 0.0))) - w0, wave(phase, length(v + vec2(0.0, 0.01))) - w0);
        dd = dd * u.p[1].xy * u.p[1].z;
        vec3 r = img(t0, v_uv + dd * 0.2).rgb + u.p[7].rgb;
        float s = clamp(w0, 0.0, 1.0) * (1.0 - d.w);
        c.rgb = c.rgb * (1.0 - s) + r * s;
    }
    o_color = c;
}
