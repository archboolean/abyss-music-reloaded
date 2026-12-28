use egui::{Color32, Painter, Pos2, Rect};

/// GPU-rendered seasonal particles for Winter, Spring, Summer, Autumn themes
pub fn paint_seasonal_effects(painter: &Painter, rect: Rect, theme_id: &str, time: f64) {
    let count = match theme_id {
        "winter" | "spring" | "summer" | "autumn" => 36,
        _ => return,
    };

    let w = rect.width().max(1.0);
    let h = rect.height().max(1.0);

    for i in 0..count {
        let seed = (i as f64) * 12.9898 + 4.1414;
        let hash1 = (seed.sin() * 43758.5453).fract().abs();
        let hash2 = ((seed * 1.7).sin() * 29341.123).fract().abs();
        let hash3 = ((seed * 2.3).sin() * 17521.771).fract().abs();

        match theme_id {
            "winter" => {
                // Gently drifting snowflakes
                let speed = 18.0 + hash1 * 28.0;
                let y = ((hash2 * h as f64 + time * speed) % h as f64) as f32;
                let sway = ((time * (0.7 + hash3) + seed).sin() * 18.0) as f32;
                let x = ((hash1 * w as f64) as f32 + sway).rem_euclid(w);
                let r = 1.4 + (hash3 as f32) * 2.2;
                let alpha = (35.0 + hash2 * 65.0) as u8;
                painter.circle_filled(
                    Pos2::new(rect.left() + x, rect.top() + y),
                    r,
                    Color32::from_rgba_unmultiplied(224, 242, 254, alpha),
                );
            }
            "spring" => {
                // Falling sakura petals
                let speed = 22.0 + hash1 * 24.0;
                let y = ((hash2 * h as f64 + time * speed) % h as f64) as f32;
                let drift = ((time * (1.1 + hash3) + seed).sin() * 28.0) as f32;
                let x = ((hash1 * w as f64 + time * 12.0) as f32 + drift).rem_euclid(w);
                let r = 2.0 + (hash3 as f32) * 2.2;
                let alpha = (40.0 + hash2 * 60.0) as u8;
                painter.circle_filled(
                    Pos2::new(rect.left() + x, rect.top() + y),
                    r,
                    Color32::from_rgba_unmultiplied(249, 168, 212, alpha),
                );
            }
            "summer" => {
                // Glowing fireflies floating upward
                let speed = 10.0 + hash1 * 16.0;
                let y = h - ((hash2 * h as f64 + time * speed) % h as f64) as f32;
                let sway = ((time * 0.9 + seed).cos() * 22.0) as f32;
                let x = ((hash1 * w as f64) as f32 + sway).rem_euclid(w);
                let glow = ((time * 2.2 + seed).sin() * 0.5 + 0.5) as f32;
                let alpha = (25.0 + glow * 85.0) as u8;
                painter.circle_filled(
                    Pos2::new(rect.left() + x, rect.top() + y),
                    2.2 + glow * 2.0,
                    Color32::from_rgba_unmultiplied(253, 224, 71, alpha),
                );
            }
            "autumn" => {
                // Warm amber/crimson falling leaves
                let speed = 24.0 + hash1 * 26.0;
                let y = ((hash2 * h as f64 + time * speed) % h as f64) as f32;
                let sway = ((time * (1.2 + hash3) + seed).sin() * 34.0) as f32;
                let x = ((hash1 * w as f64 + time * 15.0) as f32 + sway).rem_euclid(w);
                let col = if i % 2 == 0 {
                    Color32::from_rgba_unmultiplied(251, 146, 60, 72)
                } else {
                    Color32::from_rgba_unmultiplied(245, 158, 11, 68)
                };
                painter.circle_filled(Pos2::new(rect.left() + x, rect.top() + y), 2.6, col);
            }
            _ => {}
        }
    }
}
