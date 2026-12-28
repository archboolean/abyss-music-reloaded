#version 330 core

in vec2 v_uv;
out vec4 frag_color;

uniform vec2 u_size;
uniform float u_time;
uniform float u_radius;
uniform vec4 u_base_color;
uniform vec4 u_highlight_color;

float sd_rounded_box(vec2 p, vec2 b, float r) {
    vec2 q = abs(p) - b + vec2(r);
    return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - r;
}

void main() {
    vec2 px = v_uv * u_size;
    vec2 half_size = u_size * 0.5;
    float r = min(u_radius, min(half_size.x, half_size.y));
    float dist = sd_rounded_box(px - half_size, half_size, r);
    float mask = 1.0 - smoothstep(-1.0, 1.0, dist);
    if (mask <= 0.001) discard;

    float sweep = fract(u_time * 0.65) * 2.2 - 0.6;
    float diag = v_uv.x + v_uv.y * 0.22;
    float band = exp(-pow((diag - sweep) * 4.5, 2.0));
    vec3 col = mix(u_base_color.rgb, u_highlight_color.rgb, band * 0.45);

    frag_color = vec4(col, mask);
}
