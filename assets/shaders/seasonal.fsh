#version 330 core

in vec2 v_uv;
out vec4 frag_color;

uniform vec2 u_size;
uniform float u_time;
uniform int u_season; // 1=winter, 2=spring, 3=summer, 4=autumn
uniform float u_is_light;

float hash21(vec2 p) {
    p = fract(p * vec2(123.34, 456.21));
    p += dot(p, p + 45.32);
    return fract(p.x * p.y);
}

mat2 rot2d(float a) {
    float c = cos(a), s = sin(a);
    return mat2(c, -s, s, c);
}

// 6-branch crisp snowflake SDF
float sdSnowflake(vec2 p, float r) {
    float a = atan(p.y, p.x);
    float sector = 3.14159265 / 3.0;
    float ma = mod(a + sector * 0.5, sector) - sector * 0.5;
    vec2 q = vec2(cos(ma), abs(sin(ma))) * length(p);
    // Main arm
    float d = length(vec2(max(q.x - r, 0.0), q.y)) - r * 0.09;
    // Side branch at 0.55r
    vec2 b = q - vec2(r * 0.52, 0.0);
    b = rot2d(-0.78) * b;
    float db = length(vec2(max(b.x - r * 0.34, 0.0), b.y)) - r * 0.07;
    return min(d, db);
}

// 5-petal sakura blossom SDF
float sdSakura(vec2 p, float r) {
    float a = atan(p.y, p.x);
    float l = length(p);
    float petals = r * (0.52 + 0.48 * pow(abs(cos(a * 2.5)), 0.75));
    return l - petals;
}

// Autumn leaf SDF
float sdLeaf(vec2 p, float r) {
    p.y *= 0.78;
    p.x *= 1.25 - 0.35 * clamp(p.y / max(r, 0.001), -1.0, 1.0);
    return length(p) - r * 0.72;
}

void main() {
    if (u_season <= 0) discard;

    vec2 uv = v_uv;
    float aspect = u_size.x / max(u_size.y, 1.0);
    vec3 col = vec3(0.0);
    float alpha = 0.0;

    // 2 smooth parallax GPU layers
    for (int layer = 0; layer < 2; layer++) {
        float scale = (layer == 0) ? 5.5 : 9.5;
        vec2 grid_uv = vec2(uv.x * aspect, uv.y) * scale;

        // OpenGL v_uv.y increases upward: +speed moves particles DOWNWARD, -speed moves UPWARD (summer fireflies)
        float speed = (u_season == 3) ? -0.14 : (0.16 + float(layer) * 0.08);
        grid_uv.y += u_time * speed;
        grid_uv.x += sin(u_time * 0.55 + float(layer) * 2.3 + uv.y * 3.5) * 0.28;

        vec2 id = floor(grid_uv);
        vec2 f = fract(grid_uv) - 0.5;
        float h = hash21(id + float(layer) * 31.7);
        float h2 = hash21(id * 1.37 + 19.1);
        float h3 = hash21(id * 2.13 + 7.3);

        float density = (u_season == 1) ? 0.56 : 0.66;
        if (h > density) {
            vec2 offset = vec2(
                sin(u_time * (0.75 + h2 * 0.8) + h * 12.0) * 0.20,
                (h2 - 0.5) * 0.30
            );
            vec2 pf = f - offset;
            float spin = (h3 - 0.5) * 1.8 * u_time + h * 6.283;
            pf = rot2d(spin) * pf;
            float r = mix(0.075, 0.145, fract(h * 17.3));

            if (u_season == 1) {
                // Winter: crisp 6-branch snowflake + soft glow
                float d = sdSnowflake(pf, r);
                float p = smoothstep(0.018, -0.008, d);
                float glow = exp(-length(pf) * 12.0) * 0.25;
                vec3 snow_c = mix(
                    mix(vec3(0.88, 0.95, 1.0), vec3(1.0), h2),
                    vec3(0.05, 0.58, 0.92),
                    u_is_light
                );
                float a_val = (p * 0.58 + glow) * (0.72 - float(layer) * 0.20);
                col += snow_c * a_val;
                alpha += a_val;
            } else if (u_season == 2) {
                // Spring: 5-petal sakura blossom with golden center
                float d = sdSakura(pf, r);
                float p = smoothstep(0.016, -0.008, d);
                float center = smoothstep(r * 0.26, r * 0.10, length(pf));
                vec3 petal_c = mix(
                    mix(vec3(0.98, 0.72, 0.86), vec3(0.96, 0.45, 0.71), h2),
                    vec3(0.86, 0.16, 0.48),
                    u_is_light
                );
                vec3 flower_c = mix(petal_c, vec3(0.99, 0.94, 0.54), center * 0.85);
                float a_val = p * (0.62 - float(layer) * 0.18);
                col += flower_c * a_val;
                alpha += a_val;
            } else if (u_season == 3) {
                // Summer: floating upward pulsing golden fireflies
                float d = length(pf);
                float pulse = 0.40 + 0.60 * sin(u_time * (2.0 + h2 * 1.6) + h * 20.0);
                float core = smoothstep(r * 0.35, 0.0, d);
                float halo = exp(-d * 14.0) * 0.65;
                vec3 fire_c = mix(
                    mix(vec3(0.99, 0.88, 0.28), vec3(0.99, 0.94, 0.55), h2),
                    vec3(0.85, 0.47, 0.03),
                    u_is_light
                );
                float a_val = (core + halo) * pulse * (0.52 - float(layer) * 0.14);
                col += fire_c * a_val;
                alpha += a_val;
            } else if (u_season == 4) {
                // Autumn: warm falling leaves
                float d = sdLeaf(pf, r);
                float p = smoothstep(0.016, -0.008, d);
                vec3 leaf_c = mix(
                    mix(vec3(0.98, 0.45, 0.09), vec3(0.96, 0.62, 0.04), h2),
                    vec3(0.82, 0.34, 0.05),
                    u_is_light
                );
                float a_val = p * (0.60 - float(layer) * 0.16);
                col += leaf_c * a_val;
                alpha += a_val;
            }
        }
    }

    if (alpha <= 0.002) discard;
    frag_color = vec4(col / max(alpha, 0.001), clamp(alpha, 0.0, 0.72));
}
