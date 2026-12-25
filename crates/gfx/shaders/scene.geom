#version 450
#extension GL_GOOGLE_include_directive : require
#include "scene.glsl"
// Where a surface lies in the characters' shadow, and how dark that is; by whole triangles.
layout(triangles) in;
layout(triangle_strip, max_vertices = 3) out;
layout(location = 0) in vec3 a_pos[];
layout(location = 1) in vec3 a_normal[];
layout(location = 2) in vec2 a_uv[];
layout(location = 3) in vec4 a_color[];
layout(location = 4) in float a_fog[];
layout(location = 5) in vec2 a_ramp_uv[];
layout(location = 0) out vec3 v_pos;
layout(location = 1) out vec3 v_normal;
layout(location = 2) out vec2 v_uv;
layout(location = 3) out vec4 v_color;
layout(location = 4) out float v_fog;
layout(location = 5) out vec2 v_ramp_uv;
layout(location = 6) out vec4 v_shadow;
layout(location = 7) out float v_shade;
layout(location = 8) out vec4 v_second;
layout(location = 9) out float v_second_shade;

// Brighter above the ground and below it.
float above_ground(float y) {
    return clamp((y - s.shadow.w - 0.3) * -0.2, -10.0, 0.0);
}

float height(float y) {
    float above = above_ground(y);
    float below = clamp((y - s.shadow.w + 1.0) * 0.4, -10.0, 0.0);
    return above + below;
}

void main() {
    vec2 way = s.shadow_clip.zw;
    int down = 0, along = 0, behind = 0;
    for (int i = 0; i < 3; i++) {
        vec3 n = a_normal[i];
        down += int(n.y < 0.0);
        along += int(dot(way, n.xz) >= 0.0);
        behind += int(dot(way, normalize(a_pos[i].xz - s.shadow_clip.xy)) < 0.0);
    }
    bool lit = s.mode.w == 4.0 || s.mode.w == 5.0;
    bool second = s.second.x > 0.0 && !lit;
    if (s.shadow.z != 0.0) lit = lit || behind == 3 || down * along != 0;
    for (int i = 0; i < 3; i++) {
        gl_Position = gl_in[i].gl_Position;
        v_pos = a_pos[i];
        v_normal = a_normal[i];
        v_uv = a_uv[i];
        v_color = a_color[i];
        v_fog = a_fog[i];
        v_ramp_uv = a_ramp_uv[i];
        v_shadow = s.shadow_view_proj * vec4(a_pos[i], 1.0);
        v_shade = lit ? 0.0 : s.shadow.x + height(a_pos[i].y) * s.shadow.y;
        v_second = s.second_view_proj * vec4(a_pos[i], 1.0);
        v_second_shade = second ? s.second.x + above_ground(a_pos[i].y) : 0.0;
        EmitVertex();
    }
    EndPrimitive();
}
