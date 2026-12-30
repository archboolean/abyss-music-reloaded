use std::sync::{Arc, Mutex};

use eframe::egui_glow;
use eframe::glow::{self, HasContext};
use egui::{Color32, PaintCallback, Painter, Pos2, Rect, Shape, Stroke};

const QUAD_VSH: &str = include_str!("../../assets/shaders/quad.vsh");
const AMBIENT_GLOW_FSH: &str = include_str!("../../assets/shaders/ambient_glow.fsh");
const SEASONAL_FSH: &str = include_str!("../../assets/shaders/seasonal.fsh");

struct AmbientProg {
    prog: glow::Program,
    u_size: Option<glow::UniformLocation>,
    u_time: Option<glow::UniformLocation>,
    u_radius: Option<glow::UniformLocation>,
    u_bg_color: Option<glow::UniformLocation>,
    u_accent1: Option<glow::UniformLocation>,
    u_accent2: Option<glow::UniformLocation>,
    u_border_color: Option<glow::UniformLocation>,
    u_intensity: Option<glow::UniformLocation>,
}

struct SeasonalProg {
    prog: glow::Program,
    u_size: Option<glow::UniformLocation>,
    u_time: Option<glow::UniformLocation>,
    u_season: Option<glow::UniformLocation>,
    u_is_light: Option<glow::UniformLocation>,
}

pub struct ShaderPipeline {
    vao: Option<glow::VertexArray>,
    ambient: Option<AmbientProg>,
    seasonal: Option<SeasonalProg>,
}

unsafe impl Send for ShaderPipeline {}
unsafe impl Sync for ShaderPipeline {}

pub type SharedShaders = Arc<Mutex<ShaderPipeline>>;

fn color_to_vec4(c: Color32) -> [f32; 4] {
    [
        c.r() as f32 / 255.0,
        c.g() as f32 / 255.0,
        c.b() as f32 / 255.0,
        c.a() as f32 / 255.0,
    ]
}

unsafe fn compile_program(
    gl: &glow::Context,
    vsh_src: &str,
    fsh_src: &str,
    label: &str,
) -> Option<glow::Program> {
    let program = gl.create_program().ok()?;
    let vs = gl.create_shader(glow::VERTEX_SHADER).ok()?;
    gl.shader_source(vs, vsh_src);
    gl.compile_shader(vs);
    if !gl.get_shader_compile_status(vs) {
        eprintln!("Shader VS error ({}): {}", label, gl.get_shader_info_log(vs));
        gl.delete_shader(vs);
        gl.delete_program(program);
        return None;
    }

    let fs = gl.create_shader(glow::FRAGMENT_SHADER).ok()?;
    gl.shader_source(fs, fsh_src);
    gl.compile_shader(fs);
    if !gl.get_shader_compile_status(fs) {
        eprintln!("Shader FS error ({}): {}", label, gl.get_shader_info_log(fs));
        gl.delete_shader(vs);
        gl.delete_shader(fs);
        gl.delete_program(program);
        return None;
    }

    gl.attach_shader(program, vs);
    gl.attach_shader(program, fs);
    gl.link_program(program);
    gl.detach_shader(program, vs);
    gl.detach_shader(program, fs);
    gl.delete_shader(vs);
    gl.delete_shader(fs);

    if !gl.get_program_link_status(program) {
        eprintln!(
            "Shader link error ({}): {}",
            label,
            gl.get_program_info_log(program)
        );
        gl.delete_program(program);
        return None;
    }
    Some(program)
}

impl ShaderPipeline {
    pub fn new(gl: &glow::Context) -> SharedShaders {
        let pipeline = unsafe {
            let vao = gl.create_vertex_array().ok();
            let ambient =
                compile_program(gl, QUAD_VSH, AMBIENT_GLOW_FSH, "ambient_glow").map(|p| {
                    AmbientProg {
                        u_size: gl.get_uniform_location(p, "u_size"),
                        u_time: gl.get_uniform_location(p, "u_time"),
                        u_radius: gl.get_uniform_location(p, "u_radius"),
                        u_bg_color: gl.get_uniform_location(p, "u_bg_color"),
                        u_accent1: gl.get_uniform_location(p, "u_accent1"),
                        u_accent2: gl.get_uniform_location(p, "u_accent2"),
                        u_border_color: gl.get_uniform_location(p, "u_border_color"),
                        u_intensity: gl.get_uniform_location(p, "u_intensity"),
                        prog: p,
                    }
                });
            let seasonal =
                compile_program(gl, QUAD_VSH, SEASONAL_FSH, "seasonal").map(|p| SeasonalProg {
                    u_size: gl.get_uniform_location(p, "u_size"),
                    u_time: gl.get_uniform_location(p, "u_time"),
                    u_season: gl.get_uniform_location(p, "u_season"),
                    u_is_light: gl.get_uniform_location(p, "u_is_light"),
                    prog: p,
                });
            Self {
                vao,
                ambient,
                seasonal,
            }
        };
        Arc::new(Mutex::new(pipeline))
    }

    pub fn empty() -> SharedShaders {
        Arc::new(Mutex::new(Self {
            vao: None,
            ambient: None,
            seasonal: None,
        }))
    }

    pub fn destroy(&self, gl: &glow::Context) {
        unsafe {
            if let Some(ref a) = self.ambient {
                gl.delete_program(a.prog);
            }
            if let Some(ref s) = self.seasonal {
                gl.delete_program(s.prog);
            }
            if let Some(v) = self.vao {
                gl.delete_vertex_array(v);
            }
        }
    }

    unsafe fn draw_fullscreen_tri(gl: &glow::Context, vao: Option<glow::VertexArray>) {
        if let Some(v) = vao {
            gl.bind_vertex_array(Some(v));
            gl.enable(glow::BLEND);
            gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_vertex_array(None);
            // Restore egui's premultiplied-alpha blend state so subsequent batched UI draws cleanly
            gl.blend_func_separate(
                glow::ONE,
                glow::ONE_MINUS_SRC_ALPHA,
                glow::ONE_MINUS_DST_ALPHA,
                glow::ONE,
            );
        }
    }
}

pub fn destroy_shaders(shaders: &SharedShaders, gl: &glow::Context) {
    let guard = shaders.lock().unwrap_or_else(|e| e.into_inner());
    guard.destroy(gl);
}

pub fn paint_glass_surface(
    painter: &Painter,
    rect: Rect,
    shaders: &SharedShaders,
    radius: f32,
    bg: Color32,
    border: Color32,
    specular: Color32,
    accent: Color32,
    hover: f32,
) {
    let _ = shaders;
    if rect.width() < 2.0 || rect.height() < 2.0 {
        return;
    }
    // Native batched egui Painter glass surface: avoids per-widget GL PaintCallback flushes
    // that break egui batching and cause frame-pacing micro-stutter on 75Hz/144Hz/240Hz monitors.
    let h = hover.clamp(0.0, 1.0);
    let cr = egui::CornerRadius::same(radius.round().clamp(0.0, 255.0) as u8);
    let fill = if h > 0.005 {
        crate::ui::theme::blend(bg, accent, h * 0.09)
    } else {
        bg
    };
    let bd = if h > 0.005 {
        crate::ui::theme::blend(border, accent, h * 0.36)
    } else {
        border
    };

    painter.rect_filled(rect, cr, fill);

    if specular.a() > 2 {
        let inset = radius.min(rect.width() * 0.32).max(4.0);
        if rect.width() > inset * 2.0 + 4.0 {
            let spec_a = ((specular.a() as f32) * (0.45 + h * 0.25)).round().clamp(0.0, 255.0) as u8;
            let spec_col = crate::ui::theme::with_alpha(specular, spec_a);
            painter.line_segment(
                [
                    egui::Pos2::new(rect.left() + inset, rect.top() + 0.75),
                    egui::Pos2::new(rect.right() - inset, rect.top() + 0.75),
                ],
                egui::Stroke::new(1.0_f32, spec_col),
            );
        }
    }

    if bd.a() > 0 {
        painter.rect_stroke(
            rect,
            cr,
            egui::Stroke::new(1.0_f32, bd),
            egui::StrokeKind::Inside,
        );
    }
}

pub fn paint_wave_hero_shader(
    painter: &Painter,
    rect: Rect,
    shaders: &SharedShaders,
    time: f32,
    radius: f32,
    audio_level: f32,
    bg: Color32,
    accent1: Color32,
    accent2: Color32,
    border: Color32,
    is_light: bool,
) {
    let _ = (time, audio_level, accent2);
    let specular = if is_light {
        Color32::from_rgba_unmultiplied(255, 255, 255, 220)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 34)
    };
    paint_glass_surface(
        painter,
        rect,
        shaders,
        radius,
        bg,
        border,
        specular,
        accent1,
        0.0,
    );
}

pub fn paint_ambient_glow_shader(
    painter: &Painter,
    rect: Rect,
    shaders: &SharedShaders,
    time: f32,
    radius: f32,
    bg: Color32,
    accent1: Color32,
    accent2: Color32,
    border: Color32,
    intensity: f32,
) {
    if rect.width() < 2.0 || rect.height() < 2.0 {
        return;
    }
    let sh = Arc::clone(shaders);
    let size = [rect.width(), rect.height()];
    let bg4 = color_to_vec4(bg);
    let a1 = color_to_vec4(accent1);
    let a2 = color_to_vec4(accent2);
    let bd4 = color_to_vec4(border);

    let cb = egui_glow::CallbackFn::new(move |_info, painter_gl| {
        let gl = painter_gl.gl();
        let guard = sh.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ref a) = guard.ambient {
            unsafe {
                gl.use_program(Some(a.prog));
                gl.uniform_2_f32(a.u_size.as_ref(), size[0], size[1]);
                gl.uniform_1_f32(a.u_time.as_ref(), time);
                gl.uniform_1_f32(a.u_radius.as_ref(), radius);
                gl.uniform_4_f32(a.u_bg_color.as_ref(), bg4[0], bg4[1], bg4[2], bg4[3]);
                gl.uniform_4_f32(a.u_accent1.as_ref(), a1[0], a1[1], a1[2], a1[3]);
                gl.uniform_4_f32(a.u_accent2.as_ref(), a2[0], a2[1], a2[2], a2[3]);
                gl.uniform_4_f32(a.u_border_color.as_ref(), bd4[0], bd4[1], bd4[2], bd4[3]);
                gl.uniform_1_f32(a.u_intensity.as_ref(), intensity);
                ShaderPipeline::draw_fullscreen_tri(gl, guard.vao);
                gl.use_program(None);
            }
        }
    });

    painter.add(PaintCallback {
        rect,
        callback: Arc::new(cb),
    });
}

pub fn paint_seasonal_gpu(
    painter: &Painter,
    rect: Rect,
    shaders: &SharedShaders,
    theme_id: &str,
    time: f32,
    is_light: bool,
) {
    let season: i32 = match theme_id {
        "winter" => 1,
        "spring" => 2,
        "summer" => 3,
        "autumn" => 4,
        _ => return,
    };
    if rect.width() < 2.0 || rect.height() < 2.0 {
        return;
    }
    let sh = Arc::clone(shaders);
    let size = [rect.width(), rect.height()];
    let light_f = if is_light { 1.0_f32 } else { 0.0_f32 };

    let cb = egui_glow::CallbackFn::new(move |_info, painter_gl| {
        let gl = painter_gl.gl();
        let guard = sh.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ref s) = guard.seasonal {
            unsafe {
                gl.use_program(Some(s.prog));
                gl.uniform_2_f32(s.u_size.as_ref(), size[0], size[1]);
                gl.uniform_1_f32(s.u_time.as_ref(), time);
                gl.uniform_1_i32(s.u_season.as_ref(), season);
                gl.uniform_1_f32(s.u_is_light.as_ref(), light_f);
                ShaderPipeline::draw_fullscreen_tri(gl, guard.vao);
                gl.use_program(None);
            }
        }
    });

    painter.add(PaintCallback {
        rect,
        callback: Arc::new(cb),
    });
}

#[inline]
fn det_hash01(seed: u32) -> f32 {
    let mut x = seed.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    x = ((x >> ((x >> 28).wrapping_add(4))) ^ x).wrapping_mul(277_803_737);
    let out = (x >> 22) ^ x;
    (out & 0x00FF_FFFF) as f32 / 16_777_216.0
}

fn rotated_quad_shape(center: Pos2, half_w: f32, half_h: f32, angle: f32, color: Color32) -> Shape {
    let (s, c) = angle.sin_cos();
    let rot = |dx: f32, dy: f32| Pos2::new(center.x + dx * c - dy * s, center.y + dx * s + dy * c);
    // Tapered diamond / petal / leaf quad
    Shape::convex_polygon(
        vec![
            rot(0.0, -half_h),
            rot(half_w, 0.0),
            rot(0.0, half_h),
            rot(-half_w, 0.0),
        ],
        color,
        Stroke::NONE,
    )
}

/// Lightweight batched native `egui::Painter` seasonal particles (snowflakes, sakura petals,
/// golden fireflies, autumn leaves). Touches <1% of screen pixels with ZERO GL `PaintCallback`
/// flushes and ZERO GL state switches.
pub fn paint_seasonal_particles(
    painter: &Painter,
    rect: Rect,
    theme_id: &str,
    time: f32,
    is_light: bool,
) {
    let season: u8 = match theme_id {
        "winter" => 1,
        "spring" => 2,
        "summer" => 3,
        "autumn" => 4,
        _ => return,
    };
    if rect.width() < 2.0 || rect.height() < 2.0 {
        return;
    }

    const PARTICLE_COUNT: usize = 54;
    let p = painter.with_clip_rect(rect);
    let w = rect.width();
    let h = rect.height();

    for i in 0..PARTICLE_COUNT {
        let base = (i as u32).wrapping_mul(17).wrapping_add(season as u32 * 997);
        let h1 = det_hash01(base);
        let h2 = det_hash01(base + 1);
        let h3 = det_hash01(base + 2);
        let h4 = det_hash01(base + 3);
        let is_near = (i & 1) == 0;
        let depth = if is_near { 1.0_f32 } else { 0.62_f32 };

        let speed = match season {
            3 => -(0.022 + h3 * 0.020) * depth, // Summer fireflies drift gently upward
            1 => (0.032 + h3 * 0.026) * depth,  // Winter snow
            2 => (0.038 + h3 * 0.028) * depth,  // Spring sakura
            _ => (0.042 + h3 * 0.030) * depth,  // Autumn leaves
        };

        let y_frac = (h2 + time * speed).rem_euclid(1.0);
        let sway_amp = (10.0 + h4 * 22.0) * depth;
        let sway_freq = 0.55 + h3 * 0.75;
        let drift_x = if season == 2 || season == 4 {
            time * (0.012 + h4 * 0.010) * depth
        } else {
            0.0
        };
        let x_base = ((h1 + drift_x).rem_euclid(1.0)) * w;
        let x = rect.left() + (x_base + (time * sway_freq + h1 * 12.56).sin() * sway_amp).rem_euclid(w);
        let y = rect.top() + y_frac * h;
        let pos = Pos2::new(x, y);

        match season {
            1 => {
                // Winter: crisp snowflakes
                let r = (2.1 + h4 * 2.4) * depth;
                let alpha = ((if is_light { 135.0 } else { 155.0 }) * depth * (0.65 + 0.35 * h3))
                    .round()
                    .clamp(24.0, 210.0) as u8;
                let col = if is_light {
                    Color32::from_rgba_unmultiplied(14, 148, 235, alpha)
                } else if h3 > 0.45 {
                    Color32::from_rgba_unmultiplied(226, 243, 255, alpha)
                } else {
                    Color32::from_rgba_unmultiplied(255, 255, 255, alpha)
                };
                if is_near && r >= 3.0 {
                    let spin = time * (0.45 + h3 * 0.55) * if h2 > 0.5 { 1.0 } else { -1.0 } + h1 * 6.283;
                    let stroke = Stroke::new(1.05_f32, col);
                    for arm in 0..3 {
                        let a = spin + (arm as f32) * std::f32::consts::FRAC_PI_3;
                        let (sa, ca) = a.sin_cos();
                        p.line_segment(
                            [
                                Pos2::new(pos.x - ca * r, pos.y - sa * r),
                                Pos2::new(pos.x + ca * r, pos.y + sa * r),
                            ],
                            stroke,
                        );
                    }
                    p.circle_filled(pos, 1.05, col);
                } else {
                    p.circle_filled(pos, r * 0.65, col);
                }
            }
            2 => {
                // Spring: tumbling sakura petals
                let r = (3.4 + h4 * 3.0) * depth;
                let spin = time * (0.9 + h3 * 1.1) * if h2 > 0.5 { 1.0 } else { -1.0 } + h1 * 6.283;
                let alpha = ((if is_light { 135.0 } else { 150.0 }) * depth)
                    .round()
                    .clamp(30.0, 200.0) as u8;
                let col = if is_light {
                    Color32::from_rgba_unmultiplied(219, 44, 122, alpha)
                } else if h3 > 0.5 {
                    Color32::from_rgba_unmultiplied(250, 184, 219, alpha)
                } else {
                    Color32::from_rgba_unmultiplied(245, 118, 182, alpha)
                };
                p.add(rotated_quad_shape(pos, r * 0.52, r, spin, col));
            }
            3 => {
                // Summer: softly pulsing golden fireflies
                let pulse = 0.32 + 0.68 * (0.5 + 0.5 * (time * (1.8 + h3 * 1.5) + h1 * 21.0).sin());
                let r = (1.6 + h4 * 1.5) * depth;
                let core_a = ((if is_light { 155.0 } else { 185.0 }) * pulse * depth)
                    .round()
                    .clamp(12.0, 210.0) as u8;
                let halo_a = ((core_a as f32) * 0.24).round() as u8;
                let (cr, cg, cb) = if is_light {
                    (217, 122, 8)
                } else if h3 > 0.5 {
                    (253, 224, 71)
                } else {
                    (254, 240, 138)
                };
                p.circle_filled(pos, r * 2.5, Color32::from_rgba_unmultiplied(cr, cg, cb, halo_a));
                p.circle_filled(pos, r, Color32::from_rgba_unmultiplied(cr, cg, cb, core_a));
            }
            _ => {
                // Autumn: warm falling rotated leaves
                let r = (3.8 + h4 * 3.4) * depth;
                let spin = time * (0.85 + h3 * 1.15) * if h2 > 0.5 { 1.0 } else { -1.0 } + h1 * 6.283;
                let alpha = ((if is_light { 145.0 } else { 155.0 }) * depth)
                    .round()
                    .clamp(32.0, 200.0) as u8;
                let col = if is_light {
                    if h3 > 0.5 {
                        Color32::from_rgba_unmultiplied(209, 88, 14, alpha)
                    } else {
                        Color32::from_rgba_unmultiplied(186, 110, 10, alpha)
                    }
                } else if h3 > 0.55 {
                    Color32::from_rgba_unmultiplied(251, 115, 22, alpha)
                } else {
                    Color32::from_rgba_unmultiplied(245, 158, 11, alpha)
                };
                p.add(rotated_quad_shape(pos, r * 0.58, r, spin, col));
            }
        }
    }
}
