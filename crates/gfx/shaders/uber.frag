#version 450
#extension GL_GOOGLE_include_directive : require
#include "post.glsl"
// p0: bloom texel size, sample scale, intensity
void main() {
    vec4 c = img(t0, v_uv);
    c.rgb = to_linear(c.rgb);
    c += tent(t1, v_uv, u.p[0].xy * u.p[0].z) * u.p[0].w;
    o_color = vec4(to_gamma(c.rgb), c.a);
}
