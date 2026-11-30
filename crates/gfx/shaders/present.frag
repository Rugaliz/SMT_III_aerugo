#version 450
#extension GL_GOOGLE_include_directive : require
#include "post.glsl"
// The finished scene on the screen. t0: the scene.
// p0: screen color, brightness; p1: contrast, sky filter strength, rows on the screen, color scale
// p2..p9: the sky filter's rows, top to bottom (a vertical gradient).
void main() {
    vec3 c = clamp(img(t0, v_uv).rgb * u.p[0].rgb * u.p[0].w, 0.0, 1.0);
    if (u.p[1].x != 0.0) c = 1.0 / (1.0 + exp2((c - 0.5) * -u.p[1].x * 1.442695022));
    if (u.p[1].y > 0.0) {
        float row = clamp((1.0 - v_uv.y) * u.p[1].z, 0.0, 7.0);
        int i = int(min(row, 6.0));
        vec3 f = mix(u.p[2 + i].rgb, u.p[3 + i].rgb, row - float(i)) * u.p[1].w;
        c += clamp(f * f, 0.0, 1.0) * u.p[0].w * u.p[1].y;
    }
    o_color = vec4(clamp(c, 0.0, 1.0), 1.0);
}
