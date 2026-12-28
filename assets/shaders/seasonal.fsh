#version 330 core

in vec2 v_uv;
out vec4 frag_color;

uniform vec2 u_size;
uniform float u_time;
uniform int u_season; // 1=winter, 2=spring, 3=summer, 4=autumn

float hash21(vec2 p) {
    p = fract(p * vec2(123.34, 456.21));
    p += dot(p, p + 45.32);
    return fract(p.x * p.y);
}

void main() {
    if (u_season <= 0) discard;

    vec2 uv = v_uv;
    float aspect = u_size.x / max(u_size.y, 1.0);
    vec3 col = vec3(0.0);
    float alpha = 0.0;

    // 2 parallax layers rendered purely on GPU
    for (int layer = 0; layer < 2; layer++) {
        float scale = (layer == 0) ? 7.0 : 12.0;
        vec2 grid_uv = vec2(uv.x * aspect, uv.y) * scale;

        float speed = (u_season == 3) ? -0.14 : (0.18 + float(layer) * 0.09);
        grid_uv.y -= u_time * speed;
        grid_uv.x += sin(u_time * 0.4 + float(layer) * 2.1 + uv.y * 3.0) * 0.32;

        vec2 id = floor(grid_uv);
        vec2 f = fract(grid_uv) - 0.5;
        float h = hash21(id + float(layer) * 31.7);
        float h2 = hash21(id * 1.37 + 19.1);

        if (h > 0.62) {
            vec2 offset = vec2(sin(u_time * (0.8 + h2) + h * 12.0) * 0.22, (h2 - 0.5) * 0.35);
            float d = length(f - offset);
            float r = mix(0.055, 0.11, fract(h * 17.3));

            if (u_season == 1) {
                // Winter: soft bokeh snowflake
                float p = smoothstep(r, r * 0.15, d);
                col += vec3(0.88, 0.95, 1.0) * p;
                alpha += p * (0.28 - float(layer) * 0.08);
            } else if (u_season == 2) {
                // Spring: sakura petal
                vec2 pf = f - offset;
                float p = smoothstep(r * 1.1, r * 0.2, length(pf * vec2(1.4, 0.85)));
                col += vec3(0.98, 0.66, 0.83) * p;
                alpha += p * 0.26;
            } else if (u_season == 3) {
                // Summer: pulsing firefly with bloom
                float pulse = 0.45 + 0.55 * sin(u_time * 2.4 + h * 20.0);
                float p = exp(-d * 18.0) * pulse;
                col += vec3(0.99, 0.88, 0.28) * p;
                alpha += p * 0.36;
            } else if (u_season == 4) {
                // Autumn: warm falling leaf
                vec2 pf = f - offset;
                float p = smoothstep(r * 1.2, r * 0.2, length(pf * vec2(0.8, 1.4)));
                vec3 leaf_c = mix(vec3(0.98, 0.57, 0.24), vec3(0.96, 0.62, 0.04), h2);
                col += leaf_c * p;
                alpha += p * 0.28;
            }
        }
    }

    if (alpha <= 0.002) discard;
    frag_color = vec4(col, clamp(alpha, 0.0, 0.55));
}
