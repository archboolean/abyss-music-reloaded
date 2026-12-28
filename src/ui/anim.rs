use egui::{Color32, CornerRadius, Mesh, Painter, Pos2, Rect, Shape, epaint::Vertex};

/// Smooth ease-out curve (matches CSS cubic-bezier(0.22, 1, 0.36, 1))
pub fn ease_out_expo(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t >= 1.0 {
        1.0
    } else {
        1.0 - 2.0_f32.powf(-10.0 * t)
    }
}

/// GPU-accelerated vertical gradient rectangle via vertex-colored mesh
pub fn paint_vertical_gradient(painter: &Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = Mesh::default();
    let uv = Pos2::ZERO;
    mesh.vertices.push(Vertex { pos: rect.left_top(), uv, color: top });
    mesh.vertices.push(Vertex { pos: rect.right_top(), uv, color: top });
    mesh.vertices.push(Vertex { pos: rect.right_bottom(), uv, color: bottom });
    mesh.vertices.push(Vertex { pos: rect.left_bottom(), uv, color: bottom });
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    painter.add(Shape::mesh(mesh));
}

/// GPU-accelerated diagonal gradient rectangle
pub fn paint_diagonal_gradient(painter: &Painter, rect: Rect, tl: Color32, br: Color32) {
    let mid = crate::ui::theme::blend(tl, br, 0.5);
    let mut mesh = Mesh::default();
    let uv = Pos2::ZERO;
    mesh.vertices.push(Vertex { pos: rect.left_top(), uv, color: tl });
    mesh.vertices.push(Vertex { pos: rect.right_top(), uv, color: mid });
    mesh.vertices.push(Vertex { pos: rect.right_bottom(), uv, color: br });
    mesh.vertices.push(Vertex { pos: rect.left_bottom(), uv, color: mid });
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    painter.add(Shape::mesh(mesh));
}

/// Live animated 3-bar equalizer indicator on playing track cover
pub fn paint_eq_bars(
    painter: &Painter,
    rect: Rect,
    color: Color32,
    time: f64,
    audio_level: f32,
    is_playing: bool,
) {
    let bar_w = (rect.width() * 0.22).max(2.5);
    let gap = (rect.width() - bar_w * 3.0) * 0.5;
    let boost = 0.45 + audio_level.clamp(0.0, 1.0) * 0.55;
    let phases = [0.0_f64, 1.9, 3.6];
    let speeds = [6.2_f64, 7.8, 5.4];

    for i in 0..3 {
        let h_frac = if is_playing {
            let s = ((time * speeds[i] + phases[i]).sin() * 0.5 + 0.5) as f32;
            (0.22 + s * 0.78 * boost).clamp(0.18, 1.0)
        } else {
            0.22
        };
        let x = rect.left() + i as f32 * (bar_w + gap);
        let h = rect.height() * h_frac;
        let bar_rect = Rect::from_min_max(
            Pos2::new(x, rect.bottom() - h),
            Pos2::new(x + bar_w, rect.bottom()),
        );
        painter.rect_filled(bar_rect, CornerRadius::same(2), color);
    }
}

/// Shimmer loading skeleton bar
pub fn paint_shimmer(painter: &Painter, rect: Rect, base: Color32, time: f64) {
    let pulse = ((time * 2.6).sin() * 0.5 + 0.5) as f32;
    let col = crate::ui::theme::blend(
        base,
        Color32::from_rgba_unmultiplied(255, 255, 255, 36),
        pulse * 0.35,
    );
    painter.rect_filled(rect, CornerRadius::same(8), col);
}
