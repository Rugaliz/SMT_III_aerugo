#version 450
#extension GL_GOOGLE_include_directive : require
#include "post.glsl"
// p0: source texel size, largest circle
void main() {
    vec4 c = img(t0, v_uv);
    c.rgb = to_linear(c.rgb);
    float coc = (img(t1, v_uv).r - 0.5) * 2.0 * u.p[0].z;
    vec4 dof = img(t2, v_uv);
    float ffa = smoothstep(u.p[0].y * 2.0, u.p[0].y * 4.0, coc);
    float k = ffa + dof.a - ffa * dof.a;
    c = mix(c, vec4(dof.rgb, max(max(dof.r, dof.g), dof.b)), k);
    o_color = vec4(to_gamma(c.rgb), c.a);
}
