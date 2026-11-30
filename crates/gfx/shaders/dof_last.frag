#version 450
#extension GL_GOOGLE_include_directive : require
#include "post.glsl"
void main() {
    vec2 d = u.p[0].xy * 0.5;
    vec4 c = img(t0, clamp(v_uv - d, 0.0, 1.0)) + img(t0, clamp(v_uv + d, 0.0, 1.0));
    c += img(t0, clamp(v_uv + vec2(d.x, -d.y), 0.0, 1.0)) + img(t0, clamp(v_uv + vec2(-d.x, d.y), 0.0, 1.0));
    o_color = c * 0.25;
}
