#version 450
#extension GL_GOOGLE_include_directive : require
#include "post.glsl"
// The finished scene on the screen. t0: the scene.
// p0: screen color, brightness; p1: contrast, sky filter strength, rows on the screen, color scale
// p2..p19: the sky filter's colors, 9 to a row, rows top to bottom; four to a vector, each packed into a number
// p20: what brightens them.
vec3 sky(int row, int column) {
    int i = row * 9 + column;
    float v = u.p[2 + i / 4][i % 4];
    vec3 c = vec3(floor(v / 65536.0), floor(mod(v, 65536.0) / 256.0), mod(v, 256.0)) / 255.0;
    return min(c * u.p[20].x, 1.0);
}
void main() {
    vec3 c = clamp(img(t0, v_uv).rgb * u.p[0].rgb * u.p[0].w, 0.0, 1.0);
    if (u.p[1].x != 0.0) c = 1.0 / (1.0 + exp2((c - 0.5) * -u.p[1].x * 1.442695022));
    if (u.p[1].y > 0.0) {
        float row = clamp((1.0 - v_uv.y) * u.p[1].z, 0.0, 7.0);
        float column = clamp(v_uv.x * 8.0, 0.0, 8.0);
        int i = int(min(row, 6.0)), k = int(min(column, 7.0));
        float x = column - float(k);
        vec3 f = mix(mix(sky(i, k), sky(i, k + 1), x), mix(sky(i + 1, k), sky(i + 1, k + 1), x), row - float(i))
            * u.p[1].w;
        c += clamp(f * f, 0.0, 1.0) * u.p[0].w * u.p[1].y;
    }
    o_color = vec4(clamp(c, 0.0, 1.0), 1.0);
}
