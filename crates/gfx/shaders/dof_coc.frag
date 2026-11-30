#version 450
#extension GL_GOOGLE_include_directive : require
#include "post.glsl"
// p0: focus distance, lens coefficient, 1 / largest circle; p1: near, far
void main() {
    float d = img(t0, v_uv).r;
    float depth = u.p[1].x * u.p[1].y / (u.p[1].y - d * (u.p[1].y - u.p[1].x));
    float coc = (depth - u.p[0].x) * u.p[0].y / max(depth, 0.0001);
    o_color = vec4(clamp(coc * 0.5 * u.p[0].z + 0.5, 0.0, 1.0));
}
