#version 450
#extension GL_GOOGLE_include_directive : require
#include "post.glsl"
// The finished scene on the screen. t0: the scene.
// p0: screen color, brightness; p1: contrast, sky filter strength, rows on the screen, color scale
// p2..p19: the sky filter grid's node colors, 9 to a row, rows top to bottom; four to a vector, each packed into
// a number. p20: what brightens them, 1 when the grid is blended over by its alpha.
// p21..p26: the nodes' alphas, three bytes to a number; p27..p31: the alphas of the quads' lower left corners
// (8 to a row, rows from the second).
float packed_byte(int base, int n) {
    int j = n / 3;
    float v = u.p[base + j / 4][j % 4];
    return mod(floor(v / exp2(float(8 * (n % 3)))), 256.0);
}
vec4 node(int row, int column) {
    int i = row * 9 + column;
    float v = u.p[2 + i / 4][i % 4];
    vec3 c = vec3(floor(v / 65536.0), floor(mod(v, 65536.0) / 256.0), mod(v, 256.0));
    return vec4(c, packed_byte(21, i)) / 255.0;
}
// The grid where the screen shows it, as the filter's target holds it.
vec3 grid(vec2 uv) {
    float y = clamp((1.0 - uv.y) * u.p[1].z, 0.0, 7.0);
    float x = clamp(uv.x * 8.0, 0.0, 8.0);
    int i = int(min(y, 6.0)), k = int(min(x, 7.0));
    float s = x - float(k), t = y - float(i);
    vec4 lu = node(i, k), ru = node(i, k + 1), rd = node(i + 1, k + 1), ld = node(i + 1, k);
    ld.a = packed_byte(27, i * 8 + k) / 255.0;
    // Two triangles: lower left, upper left, upper right; and upper right, lower right, lower left.
    vec4 c = s + t <= 1.0 ? lu + s * (ru - lu) + t * (ld - lu) : rd + (1.0 - s) * (ld - rd) + (1.0 - t) * (ru - rd);
    vec3 rgb = clamp(c.rgb * u.p[20].x, 0.0, 1.0);
    if (u.p[20].y != 0.0) rgb *= clamp(c.a * 1.25, 0.0, 1.0);
    return floor(rgb * 255.0 + 0.5) / 255.0;
}
void main() {
    vec3 c = clamp(img(t0, v_uv).rgb * u.p[0].rgb * u.p[0].w, 0.0, 1.0);
    if (u.p[1].x != 0.0) c = 1.0 / (1.0 + exp2((c - 0.5) * -u.p[1].x * 1.442695022));
    if (u.p[1].y > 0.0) {
        vec3 f = grid(v_uv) * u.p[1].w;
        c += clamp(f * f, 0.0, 1.0) * u.p[0].w * u.p[1].y;
    }
    o_color = vec4(clamp(c, 0.0, 1.0), 1.0);
}
