#version 450
layout(set = 0, binding = 0, std140) uniform Caster {
    mat4 view_proj;
    vec4 see_through;
} s;
layout(set = 1, binding = 0) uniform sampler2D t_main;
layout(location = 0) in vec2 v_uv;
layout(location = 0) out vec4 o_color;
const float SIZE = 512.0;
void main() {
    // The edge stays free: what lies outside samples it.
    vec2 at = gl_FragCoord.xy / SIZE;
    float a = all(greaterThanEqual(at, vec2(0.002))) && all(lessThanEqual(at, vec2(0.998))) ? 1.0 : 0.0;
    if (s.see_through.x != 0.0) a *= texture(t_main, v_uv).a;
    // The second light's in blue.
    o_color = s.see_through.y == 0.0 ? vec4(a, 0.0, 0.0, a) : vec4(0.0, 0.0, a, a);
}
