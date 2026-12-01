#version 450
layout(set = 0, binding = 0, std140) uniform Caster {
    mat4 view_proj;
    vec4 see_through; // x: by the image's alpha
} s;
layout(location = 0) in vec3 a_pos;
layout(location = 2) in vec2 a_uv0;
layout(location = 0) out vec2 v_uv;
void main() {
    gl_Position = s.view_proj * vec4(a_pos, 1.0);
    v_uv = a_uv0;
}
