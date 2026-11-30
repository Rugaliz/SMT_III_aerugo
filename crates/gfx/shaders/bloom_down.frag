#version 450
#extension GL_GOOGLE_include_directive : require
#include "post.glsl"
void main() {
    o_color = down13(t0, v_uv, u.p[0].xy);
}
