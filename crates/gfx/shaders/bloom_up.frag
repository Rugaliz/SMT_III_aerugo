#version 450
#extension GL_GOOGLE_include_directive : require
#include "post.glsl"
// p0: source texel size, sample scale
void main() {
    o_color = tent(t0, v_uv, u.p[0].xy * u.p[0].z) + img(t1, v_uv);
}
