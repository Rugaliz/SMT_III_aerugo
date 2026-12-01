#version 450
layout(set = 0, binding = 0) uniform sampler2D tex;
layout(location = 0) in vec2 v_uv;
layout(location = 1) in vec4 v_color;
layout(location = 2) flat in vec2 v_levels;
layout(location = 0) out vec4 o_color;
void main() {
    vec4 c = texture(tex, v_uv) * v_color;
    // Brightness and contrast.
    if (v_levels.x != 1.0) c.rgb = clamp(c.rgb * v_levels.x, 0.0, 1.0);
    if (v_levels.y != 0.0) c.rgb = 1.0 / (1.0 + exp2((clamp(c.rgb, 0.0, 1.0) - 0.5) * -v_levels.y * 1.442695022));
    o_color = c;
}
