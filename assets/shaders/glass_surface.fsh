#version 330 core

in vec2 v_uv;
out vec4 frag_color;

uniform vec2 u_size;
uniform float u_radius;
uniform vec4 u_bg_color;
uniform vec4 u_border_color;
uniform vec4 u_specular_color;
uniform vec4 u_accent_color;
uniform float u_hover;

float sd_rounded_box(vec2 p, vec2 b, float r) {
    vec2 q = abs(p) - b + vec2(r);
    return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - r;
}

void main() {
    vec2 px = v_uv * u_size;
    vec2 half_size = u_size * 0.5;
    vec2 p = px - half_size;
    float r = min(u_radius, min(half_size.x, half_size.y));

    float dist = sd_rounded_box(p, half_size - vec2(0.5), r);
    float aa = max(fwidth(dist), 0.5);

    float fill_mask = 1.0 - smoothstep(-aa, aa, dist);
    if (fill_mask <= 0.001) {
        discard;
    }

    // Exact clean graphite/light surface (no unrequested purple tint!)
    vec3 col = u_bg_color.rgb;

    // Exact --ds-inner-specular: inset 0 1px 0 rgba(255, 255, 255, 0.06)
    float inner_top = smoothstep(1.6, 0.3, px.y) * smoothstep(-1.5, -0.5, dist);
    col = mix(col, u_specular_color.rgb, inner_top * u_specular_color.a);

    // Crisp 1px SDF hairline border
    float border_mask = (1.0 - smoothstep(-aa, aa, abs(dist + 0.5) - 0.5)) * fill_mask;
    col = mix(col, u_border_color.rgb, border_mask * u_border_color.a);

    frag_color = vec4(col, u_bg_color.a * fill_mask);
}
