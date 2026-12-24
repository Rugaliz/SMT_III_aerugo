#version 450
#extension GL_GOOGLE_include_directive : require
#include "post.glsl"
#include "sky_grid.glsl"
// The finished scene on the screen. t0: the scene.
// p0: screen color, brightness; p1: contrast, sky filter strength, rows on the screen, color scale
// p2..p31: the sky filter's grid (sky_grid.glsl).
void main() {
    vec4 t = img(t0, v_uv);
    vec3 c = clamp(t.rgb * u.p[0].rgb * u.p[0].w, 0.0, 1.0);
    if (u.p[1].x != 0.0) c = 1.0 / (1.0 + exp2((c - 0.5) * -u.p[1].x * 1.442695022));
    if (u.p[1].y > 0.0) {
        vec3 f = grid(v_uv) * u.p[1].w;
        c += clamp(f * f, 0.0, 1.0) * u.p[0].w * u.p[1].y;
    }
    // (Its alpha counts only where it is laid over something.)
    o_color = vec4(clamp(c, 0.0, 1.0), t.a);
}
