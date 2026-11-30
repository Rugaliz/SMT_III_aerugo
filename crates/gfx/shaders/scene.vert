#version 450
#extension GL_GOOGLE_include_directive : require
#include "scene.glsl"
layout(location = 0) in vec3 a_pos; // world space
layout(location = 1) in vec3 a_normal;
layout(location = 2) in vec2 a_uv0;
layout(location = 3) in vec2 a_uv1;
layout(location = 4) in vec4 a_color;
layout(location = 0) out vec3 v_pos;
layout(location = 1) out vec3 v_normal;
layout(location = 2) out vec2 v_uv;
layout(location = 3) out vec4 v_color;
layout(location = 4) out float v_fog;
void main() {
    vec4 p = vec4(a_pos, 1.0);
    gl_Position = s.view_proj * p;
    v_pos = a_pos;
    v_normal = normalize(a_normal);
    v_color = a_color;
    vec2 uv = (s.uv.y != 0.0 ? a_uv1 : a_uv0) * s.main_st.xy + s.main_st.zw - 0.5;
    float a = radians(s.uv.x);
    v_uv = vec2(uv.x * cos(a) + uv.y * sin(a), uv.y * cos(a) - uv.x * sin(a)) + 0.5;
    // Fog by view depth, per vertex.
    float z = dot(s.view_z, p);
    v_fog = clamp(clamp((z + s.fog.x) / (s.fog.x - s.fog.y), 0.0, 1.0) * s.fog.z, 0.0, 1.0);
}
