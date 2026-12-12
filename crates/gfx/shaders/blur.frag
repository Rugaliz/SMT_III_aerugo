#version 450
#extension GL_GOOGLE_include_directive : require
#include "post.glsl"
// t0: the screen; t1: the previous frames, at half size; t2: the distortion texture.
// p0: blur blend, rotation, scale
// p1: blur color; p2: blur centre
// p3: multi blur blend, rotation, scale, area; p4: color; p5: centre
// p6: distortion blend, time, distortion 1, distortion 2; p7: color; p8: area x, y, centre x, y
// p9: haze rotation, alpha; p10: haze color, size
// p11: filter blend; p12: filter color
// p13: multi filter blend, area; p14: color; p15: centre
// p16: screen color
// p17: 1 when the image is held (the blur shows the previous frames instead of the screen)
const float PI_ISH = 3.14;
const float HALF_PI_ISH = 1.57;
const float ASPECT = 1.7;

vec2 turn(vec2 d, float angle) {
    vec2 r = vec2(cos(angle), sin(angle));
    return vec2(dot(d, r), dot(d, vec2(-r.y, r.x)));
}

void main() {
    vec3 c = img(t0, v_uv).rgb;
    // The turned and scaled previous frames.
    vec4 blur = vec4(0.0);
    if (u.p[1].a > 0.0) {
        vec2 at = turn(v_uv - u.p[2].xy, u.p[0].y * PI_ISH) * u.p[0].z + u.p[2].xy;
        blur = vec4(img(t1, at).rgb, 1.0) * u.p[1];
        if (u.p[17].x != 0.0) c = img(t1, v_uv).rgb;
    }
    // The same in a disc.
    vec4 multi = vec4(0.0);
    if (u.p[4].a > 0.0) {
        vec2 d = v_uv - u.p[5].xy;
        vec2 at = turn(d, u.p[3].y * PI_ISH) * u.p[3].z + u.p[5].xy;
        multi = vec4(img(t1, at).rgb, 0.0);
        float dist = length(vec2(d.x * ASPECT, d.y));
        float r = u.p[3].w * 0.5;
        if (dist < r) multi = vec4(multi.rgb * u.p[4].rgb, cos(dist / r * HALF_PI_ISH) * u.p[4].a);
    }
    // A color disc.
    vec4 mf = vec4(0.0);
    int mf_blend = int(u.p[13].x);
    if (mf_blend != 0 && u.p[14].a > 0.0) {
        vec2 d = vec2((v_uv.x - u.p[15].x) * ASPECT, v_uv.y - u.p[15].y);
        float dist = length(d), r = u.p[13].y * 0.5;
        mf = vec4(u.p[14].rgb, dist < r ? cos(dist / r * HALF_PI_ISH) * u.p[14].a : 0.0);
    }
    // Heat haze in a soft rectangle.
    int dist_blend = int(u.p[6].x);
    vec3 over = vec3(0.0), base = vec3(0.0);
    float k = 0.0;
    if (dist_blend != 0) {
        vec2 d = v_uv - u.p[8].zw;
        vec2 area = u.p[8].xy;
        vec2 fade_lo = max(1.0 - abs(d + area * 0.5) * 4.0, 0.0);
        vec2 fade_hi = max(1.0 - abs(d - area * 0.5) * 4.0, 0.0);
        float edge = 1.0;
        for (int i = 0; i < 2; i++) {
            if (d[i] < -area[i] * 0.5) edge *= fade_lo[i];
            if (area[i] * 0.5 < d[i]) edge *= fade_hi[i];
        }
        float a = edge * u.p[7].a;
        if (a > 0.0) {
            vec2 o = (textureLod(t2, vec2(v_uv.x, v_uv.y - u.p[6].y), 0.0).xy * 2.0 - 1.0) * 0.03;
            base = img(t0, v_uv + o * edge * u.p[6].z).rgb;
            vec3 prev = img(t1, v_uv + o * u.p[6].w).rgb;
            over = prev * u.p[7].rgb;
            vec2 h = vec2(v_uv.x * ASPECT - 0.8, v_uv.y - 0.5);
            float angle = u.p[9].x * PI_ISH;
            float size = dist_blend != 6 ? u.p[10].w : 0.3;
            float haze = textureLod(t2, turn(h, angle) * size + 0.5, 0.0).a
                       * textureLod(t2, turn(h, -angle) * size + 0.5, 0.0).b * u.p[9].y;
            if (dist_blend != 6) {
                base += u.p[10].rgb * haze * edge;
                over += u.p[10].rgb * haze;
                k = (1.0 - abs(haze)) * a;
            } else {
                haze = clamp(haze * 1.3 - 0.3, 0.0, 1.0);
                vec2 m = haze * vec2(1.5, 0.8);
                over.xz = prev.xz * u.p[7].xz + (m * base.xz + m);
                over.y = base.y;
                k = (1.0 - haze) * a;
            }
        }
    }
    c *= u.p[16].rgb;
    if (k > 0.0) {
        vec3 w = over * k;
        vec3 r = dist_blend == 1 ? base * (1.0 - k) + w : base;
        if (dist_blend == 2) r += w;
        if (dist_blend == 3) r -= w;
        if (dist_blend == 6) r = r * (1.0 - k) + w;
        c = r;
    }
    if (mf_blend != 0) {
        vec3 w = mf.rgb * mf.a;
        vec3 r = mf_blend == 1 ? c * (1.0 - mf.a) + w : c;
        if (mf_blend == 2) r += w;
        if (mf_blend == 3) r -= w;
        r = clamp(r, 0.0, 1.0);
        if (mf_blend == 4) r = (1.0 - r) * mf.a + 2.0 * (mf.rgb * (1.0 - mf.a));
        if (mf_blend == 5) r = r * mf.a + mf.rgb * (1.0 - mf.a);
        c = r;
    }
    int f_blend = int(u.p[11].x);
    vec4 f = u.p[12];
    if (f_blend != 0) {
        vec3 r = clamp(c, 0.0, 1.0);
        vec3 w = f.rgb * f.a;
        if (f_blend == 1) r = r * (1.0 - f.a) + w;
        if (f_blend == 2) r += w;
        if (f_blend == 3) r -= w;
        c = r;
    }
    int m_blend = int(u.p[3].x);
    if (m_blend != 0) {
        vec3 w = multi.rgb * multi.a;
        vec3 r = m_blend == 1 ? c * (1.0 - multi.a) + w : c;
        if (m_blend == 2) r += w;
        r = clamp(r, 0.0, 1.0);
        if (m_blend == 3) r -= w;
        c = r;
    }
    int b_blend = int(u.p[0].x);
    if (b_blend != 0) {
        vec3 w = blur.rgb * blur.a;
        vec3 r = b_blend == 1 ? c * (1.0 - blur.a) + w : c;
        if (b_blend == 2) r += w;
        r = clamp(r, 0.0, 1.0);
        if (b_blend == 3) r -= w;
        c = r;
    }
    if (f_blend == 4) c = (1.0 - c) * f.a * f.rgb + (1.0 - f.a) * f.rgb;
    o_color = vec4(c, 1.0);
}
