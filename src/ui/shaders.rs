use std::sync::{Arc, Mutex};

use eframe::egui_glow;
use eframe::glow::{self, HasContext};
use egui::{Color32, PaintCallback, Painter, Rect};

const QUAD_VSH: &str = include_str!("../../assets/shaders/quad.vsh");
const GLASS_SURFACE_FSH: &str = include_str!("../../assets/shaders/glass_surface.fsh");
const WAVE_HERO_FSH: &str = include_str!("../../assets/shaders/wave_hero.fsh");
const AMBIENT_GLOW_FSH: &str = include_str!("../../assets/shaders/ambient_glow.fsh");
const SEASONAL_FSH: &str = include_str!("../../assets/shaders/seasonal.fsh");
const SHIMMER_FSH: &str = include_str!("../../assets/shaders/shimmer.fsh");

pub struct ShaderPipeline {
    vao: Option<glow::VertexArray>,
    glass_prog: Option<glow::Program>,
    wave_prog: Option<glow::Program>,
    ambient_prog: Option<glow::Program>,
    seasonal_prog: Option<glow::Program>,
    shimmer_prog: Option<glow::Program>,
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
            Self {
                vao,
                glass_prog: compile_program(gl, QUAD_VSH, GLASS_SURFACE_FSH, "glass_surface"),
                wave_prog: compile_program(gl, QUAD_VSH, WAVE_HERO_FSH, "wave_hero"),
                ambient_prog: compile_program(gl, QUAD_VSH, AMBIENT_GLOW_FSH, "ambient_glow"),
                seasonal_prog: compile_program(gl, QUAD_VSH, SEASONAL_FSH, "seasonal"),
                shimmer_prog: compile_program(gl, QUAD_VSH, SHIMMER_FSH, "shimmer"),
            }
        };
        Arc::new(Mutex::new(pipeline))
    }

    pub fn empty() -> SharedShaders {
        Arc::new(Mutex::new(Self {
            vao: None,
            glass_prog: None,
            wave_prog: None,
            ambient_prog: None,
            seasonal_prog: None,
            shimmer_prog: None,
        }))
    }

    unsafe fn draw_fullscreen_tri(gl: &glow::Context, vao: Option<glow::VertexArray>) {
        if let Some(v) = vao {
            gl.bind_vertex_array(Some(v));
            gl.enable(glow::BLEND);
            gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_vertex_array(None);
            // ВАЖНО: восстанавливаем premultiplied-alpha состояние egui_glow,
            // иначе все последующие элементы egui на этом кадре начинают мигать!
            gl.blend_func_separate(
                glow::ONE,
                glow::ONE_MINUS_SRC_ALPHA,
                glow::ONE_MINUS_DST_ALPHA,
                glow::ONE,
            );
        }
    }
}

pub fn paint_glass_surface(
    painter: &Painter,
    rect: Rect,
    _shaders: &SharedShaders,
    radius: f32,
    bg: Color32,
    border: Color32,
    specular: Color32,
    _accent: Color32,
    _hover: f32,
) {
    if rect.width() < 2.0 || rect.height() < 2.0 {
        return;
    }
    let r = radius.min(rect.width() * 0.5).min(rect.height() * 0.5).clamp(0.0, 255.0) as u8;
    let cr = egui::CornerRadius::same(r);
    painter.rect_filled(rect, cr, bg);
    if border.a() > 0 {
        painter.rect_stroke(
            rect,
            cr,
            egui::Stroke::new(1.0, border),
            egui::StrokeKind::Inside,
        );
    }
    if specular.a() > 0 && rect.width() > (r as f32) * 2.0 + 4.0 {
        let inset = (r as f32 * 0.65).max(4.0);
        painter.line_segment(
            [
                egui::Pos2::new(rect.left() + inset, rect.top() + 1.0),
                egui::Pos2::new(rect.right() - inset, rect.top() + 1.0),
            ],
            egui::Stroke::new(1.0, specular),
        );
    }
}

pub fn paint_wave_hero_shader(
    painter: &Painter,
    rect: Rect,
    _shaders: &SharedShaders,
    _time: f32,
    radius: f32,
    _audio_level: f32,
    bg: Color32,
    _accent1: Color32,
    _accent2: Color32,
    border: Color32,
    is_light: bool,
) {
    if rect.width() < 2.0 || rect.height() < 2.0 {
        return;
    }
    let r = radius.min(rect.width() * 0.5).min(rect.height() * 0.5).clamp(0.0, 255.0) as u8;
    let cr = egui::CornerRadius::same(r);
    painter.rect_filled(rect, cr, bg);
    if border.a() > 0 {
        painter.rect_stroke(
            rect,
            cr,
            egui::Stroke::new(1.0, border),
            egui::StrokeKind::Inside,
        );
    }
    let spec_a = if is_light { 165 } else { 16 };
    let inset = (r as f32 * 0.65).max(4.0);
    if rect.width() > inset * 2.0 + 4.0 {
        painter.line_segment(
            [
                egui::Pos2::new(rect.left() + inset, rect.top() + 1.0),
                egui::Pos2::new(rect.right() - inset, rect.top() + 1.0),
            ],
            egui::Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, spec_a)),
        );
    }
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
        if let Some(prog) = guard.ambient_prog {
            unsafe {
                gl.use_program(Some(prog));
                if let Some(loc) = gl.get_uniform_location(prog, "u_size") {
                    gl.uniform_2_f32(Some(&loc), size[0], size[1]);
                }
                if let Some(loc) = gl.get_uniform_location(prog, "u_time") {
                    gl.uniform_1_f32(Some(&loc), time);
                }
                if let Some(loc) = gl.get_uniform_location(prog, "u_radius") {
                    gl.uniform_1_f32(Some(&loc), radius);
                }
                if let Some(loc) = gl.get_uniform_location(prog, "u_bg_color") {
                    gl.uniform_4_f32(Some(&loc), bg4[0], bg4[1], bg4[2], bg4[3]);
                }
                if let Some(loc) = gl.get_uniform_location(prog, "u_accent1") {
                    gl.uniform_4_f32(Some(&loc), a1[0], a1[1], a1[2], a1[3]);
                }
                if let Some(loc) = gl.get_uniform_location(prog, "u_accent2") {
                    gl.uniform_4_f32(Some(&loc), a2[0], a2[1], a2[2], a2[3]);
                }
                if let Some(loc) = gl.get_uniform_location(prog, "u_border_color") {
                    gl.uniform_4_f32(Some(&loc), bd4[0], bd4[1], bd4[2], bd4[3]);
                }
                if let Some(loc) = gl.get_uniform_location(prog, "u_intensity") {
                    gl.uniform_1_f32(Some(&loc), intensity);
                }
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

    let cb = egui_glow::CallbackFn::new(move |_info, painter_gl| {
        let gl = painter_gl.gl();
        let guard = sh.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(prog) = guard.seasonal_prog {
            unsafe {
                gl.use_program(Some(prog));
                if let Some(loc) = gl.get_uniform_location(prog, "u_size") {
                    gl.uniform_2_f32(Some(&loc), size[0], size[1]);
                }
                if let Some(loc) = gl.get_uniform_location(prog, "u_time") {
                    gl.uniform_1_f32(Some(&loc), time);
                }
                if let Some(loc) = gl.get_uniform_location(prog, "u_season") {
                    gl.uniform_1_i32(Some(&loc), season);
                }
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

pub fn paint_shimmer_gpu(
    painter: &Painter,
    rect: Rect,
    shaders: &SharedShaders,
    time: f32,
    radius: f32,
    base: Color32,
    highlight: Color32,
) {
    if rect.width() < 2.0 || rect.height() < 2.0 {
        return;
    }
    let sh = Arc::clone(shaders);
    let size = [rect.width(), rect.height()];
    let b4 = color_to_vec4(base);
    let h4 = color_to_vec4(highlight);

    let cb = egui_glow::CallbackFn::new(move |_info, painter_gl| {
        let gl = painter_gl.gl();
        let guard = sh.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(prog) = guard.shimmer_prog {
            unsafe {
                gl.use_program(Some(prog));
                if let Some(loc) = gl.get_uniform_location(prog, "u_size") {
                    gl.uniform_2_f32(Some(&loc), size[0], size[1]);
                }
                if let Some(loc) = gl.get_uniform_location(prog, "u_time") {
                    gl.uniform_1_f32(Some(&loc), time);
                }
                if let Some(loc) = gl.get_uniform_location(prog, "u_radius") {
                    gl.uniform_1_f32(Some(&loc), radius);
                }
                if let Some(loc) = gl.get_uniform_location(prog, "u_base_color") {
                    gl.uniform_4_f32(Some(&loc), b4[0], b4[1], b4[2], b4[3]);
                }
                if let Some(loc) = gl.get_uniform_location(prog, "u_highlight_color") {
                    gl.uniform_4_f32(Some(&loc), h4[0], h4[1], h4[2], h4[3]);
                }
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
