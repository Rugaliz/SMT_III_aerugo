// A full-screen pass: uv runs left to right and bottom to top; rendered images are stored top row first.
layout(set = 0, binding = 0, std140) uniform Params {
    vec4 p[48];
} u;
layout(set = 1, binding = 0) uniform sampler2D t0;
layout(set = 1, binding = 1) uniform sampler2D t1;
layout(set = 1, binding = 2) uniform sampler2D t2;
layout(location = 0) in vec2 v_uv;
layout(location = 0) out vec4 o_color;
// Sample a rendered image.
vec4 img(sampler2D t, vec2 uv) {
    return textureLod(t, vec2(uv.x, 1.0 - uv.y), 0.0);
}
vec3 to_linear(vec3 c) {
    return mix(pow(max(abs((c + 0.055) * 0.947867334), 1.19e-07), vec3(2.4)), c * 0.077399381,
               lessThanEqual(c, vec3(0.04045)));
}
vec3 to_gamma(vec3 c) {
    return mix(pow(max(abs(c), 1.19e-07), vec3(0.416666657)) * 1.055 - 0.055, c * 12.92,
               lessThanEqual(c, vec3(0.0031308)));
}
// Tent filter of nine samples, `d` apart.
vec4 tent(sampler2D t, vec2 uv, vec2 d) {
    vec4 c = img(t, clamp(uv - d, 0.0, 1.0)) + img(t, clamp(uv + d, 0.0, 1.0));
    c += img(t, clamp(uv + vec2(d.x, -d.y), 0.0, 1.0)) + img(t, clamp(uv + vec2(-d.x, d.y), 0.0, 1.0));
    c += 2.0 * (img(t, clamp(uv + vec2(d.x, 0.0), 0.0, 1.0)) + img(t, clamp(uv - vec2(d.x, 0.0), 0.0, 1.0)));
    c += 2.0 * (img(t, clamp(uv + vec2(0.0, d.y), 0.0, 1.0)) + img(t, clamp(uv - vec2(0.0, d.y), 0.0, 1.0)));
    return (c + 4.0 * img(t, clamp(uv, 0.0, 1.0))) * 0.0625;
}
// Downsampling filter of thirteen samples; `d` is a texel.
vec4 down13(sampler2D t, vec2 uv, vec2 d) {
#define S(x, y) img(t, clamp(uv + d * vec2(x, y), 0.0, 1.0))
    vec4 inner = S(-0.5, -0.5) + S(0.5, -0.5) + S(-0.5, 0.5) + S(0.5, 0.5);
    vec4 a = S(-1.0, -1.0), b = S(0.0, -1.0), c = S(1.0, -1.0);
    vec4 e = S(-1.0, 0.0), f = S(0.0, 0.0), g = S(1.0, 0.0);
    vec4 h = S(-1.0, 1.0), i = S(0.0, 1.0), j = S(1.0, 1.0);
    vec4 corners = (a + b + e + f) + (b + c + f + g) + (e + f + h + i) + (f + g + i + j);
    return inner * 0.125 + corners * 0.03125;
}
