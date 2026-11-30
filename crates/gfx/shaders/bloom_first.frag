#version 450
#extension GL_GOOGLE_include_directive : require
#include "post.glsl"
// p0: source texel size; p1: threshold, threshold - knee, 2 knee, 0.25 / knee; p2: clamp
void main() {
    vec4 c = min(min(down13(t0, v_uv, u.p[0].xy), vec4(65504.0)), vec4(u.p[2].x));
    float br = max(max(c.r, c.g), c.b);
    float rq = clamp(br - u.p[1].y, 0.0, u.p[1].z);
    rq = u.p[1].w * rq * rq;
    o_color = c * max(rq, br - u.p[1].x) / max(br, 0.0001);
}
