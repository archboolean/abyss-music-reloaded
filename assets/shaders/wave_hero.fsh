#version 330 core

in vec2 v_uv;
out vec4 frag_color;

uniform vec2 u_size;
uniform float u_time;
uniform float u_radius;
uniform float u_audio_level;
uniform vec4 u_bg_color;
uniform vec4 u_accent1;
uniform vec4 u_accent2;
uniform vec4 u_border_color;
uniform float u_is_light;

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
    float mask = 1.0 - smoothstep(-aa, aa, dist);
    if (mask <= 0.001) {
        discard;
    }

    // Exact match to global.css `.wave-hero` (`.wave-hero-bg-lines { display: none; }`):
    // Clean, calm flat `var(--bg-surface)` + `var(--specular-top)` + `1px solid var(--border-subtle)`!
    vec3 col = u_bg_color.rgb;

    float top_spec = smoothstep(1.6, 0.3, px.y) * smoothstep(-1.5, -0.5, dist);
    col = mix(col, vec3(1.0), top_spec * mix(0.06, 0.65, u_is_light));

    float border_mask = (1.0 - smoothstep(-aa, aa, abs(dist + 0.5) - 0.5)) * mask;
    col = mix(col, u_border_color.rgb, border_mask * u_border_color.a);

    frag_color = vec4(col, mask);
}
