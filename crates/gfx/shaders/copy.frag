#version 450
#extension GL_GOOGLE_include_directive : require
#include "post.glsl"
void main() {
    o_color = img(t0, v_uv);
}
