#version 330 core

in vec2 v_uv;
out vec4 frag_color;

uniform vec2 u_size;
uniform float u_time;
uniform float u_radius;
uniform vec4 u_bg_color;
uniform vec4 u_accent1;
uniform vec4 u_accent2;
uniform vec4 u_border_color;
uniform float u_intensity;

float sd_rounded_box(vec2 p, vec2 b, float r) {
    vec2 q = abs(p) - b + vec2(r);
    return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - r;
}

void main() {
    vec2 px = v_uv * u_size;
    vec2 half_size = u_size * 0.5;
    vec2 p = px - half_size;
    float r = min(u_radius, min(half_size.x, half_size.y));

    float mask = 1.0;
    float dist = -10.0;
    if (u_radius > 0.5) {
        dist = sd_rounded_box(p, half_size - vec2(1.0), r);
        mask = 1.0 - smoothstep(-1.0, 1.0, dist);
        if (mask <= 0.001) discard;
    }

    vec2 c1 = vec2(0.22 + sin(u_time * 0.25) * 0.07, 0.25 + cos(u_time * 0.2) * 0.08);
    vec2 c2 = vec2(0.82 + cos(u_time * 0.22) * 0.07, 0.72 + sin(u_time * 0.28) * 0.08);
    float g1 = exp(-dot(v_uv - c1, v_uv - c1) * 2.6);
    float g2 = exp(-dot(v_uv - c2, v_uv - c2) * 2.8);

    vec3 col = u_bg_color.rgb;
    col = mix(col, u_accent1.rgb, clamp(g1 * u_intensity, 0.0, 0.65));
    col = mix(col, u_accent2.rgb, clamp(g2 * u_intensity * 0.75, 0.0, 0.55));

    if (u_radius > 0.5) {
        float edge = smoothstep(-1.4, -0.3, dist) * mask;
        col = mix(col, u_border_color.rgb, edge * u_border_color.a);
    }

    frag_color = vec4(col, u_bg_color.a * mask);
}
