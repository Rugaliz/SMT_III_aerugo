// Parameters of one surface.
layout(set = 0, binding = 0, std140) uniform Surface {
    mat4 view_proj;
    vec4 view_z;        // the view matrix's third row
    vec4 camera_pos;
    vec4 light_vector;
    vec4 light_color;
    vec4 ambient;       // scene ambient
    vec4 ambient_light; // material ambient
    vec4 ex_light;
    vec4 main_color;    // w: used as it is (1) or plus 0.5 (0); 2 also counts as colored for characters
    vec4 fog_color;
    vec4 fog;           // start, end, strength; w: off
    vec4 main_st;
    vec4 uv;            // rotation in degrees, uv set, textured, vertex colors
    vec4 mode;          // character, lights off, image alpha, blend mode
    vec4 adjust;        // brightness, red, green, blue
    vec4 alpha;         // blend power, alpha, alpha's rgb, image alpha threshold
    vec4 emission;      // power, back brightness, uses plain vertex colors, contrast
    vec4 toon;          // ramp, start, division, rim ramp
    vec4 all;           // final rgb
    vec4 ramp_color;    // w: layer on
    vec4 ramp_st;
    vec4 ramp;          // rotation in degrees, uv set, blend mode, power
    mat4 shadow_view_proj;
    vec4 shadow;        // strength, fading with height, only in front, ground height
    vec4 shadow_clip;   // where the caster stands (x, z), the way the shadow falls (x, z)
    vec4 ripple;        // how far it ripples sideways, and where the wave is
    mat4 second_view_proj;
    vec4 second;        // the second shadow's strength
    vec4 clear;         // where fog clears around, and its radius (0: nowhere)
} s;
