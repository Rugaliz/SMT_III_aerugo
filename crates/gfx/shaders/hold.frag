#version 450
#extension GL_GOOGLE_include_directive : require
#include "post.glsl"
#include "sky_grid.glsl"
// The image an encounter holds, taking in the field's filter and the fade. t0: the previous frames.
// p1..p31: the sky filter's grid (sky_grid.glsl); p32: fade color and alpha; p33: filter strength (0: none).
void main() {
    vec3 c = img(t0, v_uv).rgb;
    if (u.p[33].x > 0.0) c += grid(v_uv) * u.p[33].x;
    o_color = vec4(c * (1.0 - u.p[32].a) + u.p[32].rgb * u.p[32].a, 1.0);
}
