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
layout(location = 5) out vec2 v_ramp_uv;
layout(location = 6) out vec4 v_shadow;
layout(location = 8) out vec4 v_second;
layout(location = 9) out float v_second_shade;
layout(location = 7) out float v_shade;
void main() {
    vec4 p = vec4(a_pos, 1.0);
    gl_Position = s.view_proj * p;
    // (The wave runs down the picture.)
    if (s.ripple.x != 0.0) {
        gl_Position.x += sin((-gl_Position.y - s.ripple.y) * 6.283185482) * s.ripple.x;
    }
    v_pos = a_pos;
    v_normal = normalize(a_normal);
    v_color = a_color;
    vec2 uv = (s.uv.y != 0.0 ? a_uv1 : a_uv0) * s.main_st.xy + s.main_st.zw - 0.5;
    float a = radians(s.uv.x);
    v_uv = vec2(uv.x * cos(a) + uv.y * sin(a), uv.y * cos(a) - uv.x * sin(a)) + 0.5;
    vec2 ruv = (s.ramp.y != 0.0 ? a_uv1 : a_uv0) - 0.5;
    float r = radians(s.ramp.x);
    v_ramp_uv = vec2(ruv.x * cos(r) + ruv.y * sin(r), ruv.y * cos(r) - ruv.x * sin(r)) + 0.5
        + (1.0 - s.ramp_st.xy) + s.ramp_st.zw;
    v_shadow = vec4(0.0);
    v_shade = 0.0;
    v_second = vec4(0.0);
    v_second_shade = 0.0;
    // Fog by view depth, per vertex.
    float z = dot(s.view_z, p);
    v_fog = clamp(clamp((z + s.fog.x) / (s.fog.x - s.fog.y), 0.0, 1.0) * s.fog.z, 0.0, 1.0);
}
