#version 450
#extension GL_GOOGLE_include_directive : require
#include "post.glsl"
// p0: source texel size, largest circle, height / width
// Two rings of seven and fourteen samples around the centre.
const vec2 KERNEL[22] = vec2[](
    vec2(0.0, 0.0), vec2(0.533333361, 0.0), vec2(0.332527906, 0.41697681),
    vec2(-0.118677847, 0.519961596), vec2(-0.480516732, 0.231404707), vec2(-0.480516732, -0.231404677),
    vec2(-0.118677631, -0.519961655), vec2(0.332527846, -0.416976899), vec2(1.0, 0.0),
    vec2(0.90096885, 0.433883756), vec2(0.623489797, 0.781831503), vec2(0.222520977, 0.974927902),
    vec2(-0.222520947, 0.974927902), vec2(-0.623489976, 0.781831384), vec2(-0.90096885, 0.433883816),
    vec2(-1.0, 0.0), vec2(-0.90096885, -0.433883756), vec2(-0.623489618, -0.781831622),
    vec2(-0.222520545, -0.974928021), vec2(0.222521499, -0.974927783), vec2(0.623489678, -0.781831622),
    vec2(0.90096885, -0.433883756)
);
void main() {
    vec4 centre = img(t0, v_uv);
    vec4 bg = vec4(0.0), fg = vec4(0.0);
    float margin = u.p[0].y * 2.0;
    for (int i = 0; i < 22; i++) {
        vec2 d = KERNEL[i] * u.p[0].z;
        float dist = length(d);
        vec4 c = img(t0, clamp(v_uv + vec2(d.x * u.p[0].w, d.y), 0.0, 1.0));
        float bg_coc = max(min(centre.a, c.a), 0.0);
        float bw = clamp((bg_coc - dist + margin) / margin, 0.0, 1.0);
        float fw = clamp((-c.a - dist + margin) / margin, 0.0, 1.0);
        fw *= -c.a >= u.p[0].y ? 1.0 : 0.0;
        bg += vec4(c.rgb, 1.0) * bw;
        fg += vec4(c.rgb, 1.0) * fw;
    }
    bg.rgb /= bg.a + (bg.a == 0.0 ? 1.0 : 0.0);
    fg.rgb /= fg.a + (fg.a == 0.0 ? 1.0 : 0.0);
    float a = min(fg.a * 0.142799661, 1.0);
    o_color = vec4(mix(bg.rgb, fg.rgb, a), a);
}
