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

struct GlassProg {
    prog: glow::Program,
    u_size: Option<glow::UniformLocation>,
    u_radius: Option<glow::UniformLocation>,
    u_bg_color: Option<glow::UniformLocation>,
    u_border_color: Option<glow::UniformLocation>,
    u_specular_color: Option<glow::UniformLocation>,
    u_accent_color: Option<glow::UniformLocation>,
    u_hover: Option<glow::UniformLocation>,
}

struct WaveProg {
    prog: glow::Program,
    u_size: Option<glow::UniformLocation>,
    u_time: Option<glow::UniformLocation>,
    u_radius: Option<glow::UniformLocation>,
    u_audio_level: Option<glow::UniformLocation>,
    u_bg_color: Option<glow::UniformLocation>,
    u_accent1: Option<glow::UniformLocation>,
    u_accent2: Option<glow::UniformLocation>,
    u_border_color: Option<glow::UniformLocation>,
    u_is_light: Option<glow::UniformLocation>,
}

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

#[allow(dead_code)]
struct ShimmerProg {
    prog: glow::Program,
    u_size: Option<glow::UniformLocation>,
    u_time: Option<glow::UniformLocation>,
    u_radius: Option<glow::UniformLocation>,
    u_base_color: Option<glow::UniformLocation>,
    u_highlight_color: Option<glow::UniformLocation>,
}

pub struct ShaderPipeline {
    vao: Option<glow::VertexArray>,
    glass: Option<GlassProg>,
    wave: Option<WaveProg>,
    ambient: Option<AmbientProg>,
    seasonal: Option<SeasonalProg>,
    #[allow(dead_code)]
    shimmer: Option<ShimmerProg>,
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
            let glass = compile_program(gl, QUAD_VSH, GLASS_SURFACE_FSH, "glass_surface").map(|p| {
                GlassProg {
                    u_size: gl.get_uniform_location(p, "u_size"),
                    u_radius: gl.get_uniform_location(p, "u_radius"),
                    u_bg_color: gl.get_uniform_location(p, "u_bg_color"),
                    u_border_color: gl.get_uniform_location(p, "u_border_color"),
                    u_specular_color: gl.get_uniform_location(p, "u_specular_color"),
                    u_accent_color: gl.get_uniform_location(p, "u_accent_color"),
                    u_hover: gl.get_uniform_location(p, "u_hover"),
                    prog: p,
                }
            });
            let wave = compile_program(gl, QUAD_VSH, WAVE_HERO_FSH, "wave_hero").map(|p| WaveProg {
                u_size: gl.get_uniform_location(p, "u_size"),
                u_time: gl.get_uniform_location(p, "u_time"),
                u_radius: gl.get_uniform_location(p, "u_radius"),
                u_audio_level: gl.get_uniform_location(p, "u_audio_level"),
                u_bg_color: gl.get_uniform_location(p, "u_bg_color"),
                u_accent1: gl.get_uniform_location(p, "u_accent1"),
                u_accent2: gl.get_uniform_location(p, "u_accent2"),
                u_border_color: gl.get_uniform_location(p, "u_border_color"),
                u_is_light: gl.get_uniform_location(p, "u_is_light"),
                prog: p,
            });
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
            let shimmer =
                compile_program(gl, QUAD_VSH, SHIMMER_FSH, "shimmer").map(|p| ShimmerProg {
                    u_size: gl.get_uniform_location(p, "u_size"),
                    u_time: gl.get_uniform_location(p, "u_time"),
                    u_radius: gl.get_uniform_location(p, "u_radius"),
                    u_base_color: gl.get_uniform_location(p, "u_base_color"),
                    u_highlight_color: gl.get_uniform_location(p, "u_highlight_color"),
                    prog: p,
                });
            Self {
                vao,
                glass,
                wave,
                ambient,
                seasonal,
                shimmer,
            }
        };
        Arc::new(Mutex::new(pipeline))
    }

    pub fn empty() -> SharedShaders {
        Arc::new(Mutex::new(Self {
            vao: None,
            glass: None,
            wave: None,
            ambient: None,
            seasonal: None,
            shimmer: None,
        }))
    }

    unsafe fn draw_fullscreen_tri(gl: &glow::Context, vao: Option<glow::VertexArray>) {
        if let Some(v) = vao {
            gl.bind_vertex_array(Some(v));
            gl.enable(glow::BLEND);
            gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_vertex_array(None);
        }
    }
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
    if rect.width() < 2.0 || rect.height() < 2.0 {
        return;
    }
    let sh = Arc::clone(shaders);
    let size = [rect.width(), rect.height()];
    let bg4 = color_to_vec4(bg);
    let bd4 = color_to_vec4(border);
    let sp4 = color_to_vec4(specular);
    let ac4 = color_to_vec4(accent);

    let cb = egui_glow::CallbackFn::new(move |_info, painter_gl| {
        let gl = painter_gl.gl();
        let guard = sh.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ref g) = guard.glass {
            unsafe {
                gl.use_program(Some(g.prog));
                gl.uniform_2_f32(g.u_size.as_ref(), size[0], size[1]);
                gl.uniform_1_f32(g.u_radius.as_ref(), radius);
                gl.uniform_4_f32(g.u_bg_color.as_ref(), bg4[0], bg4[1], bg4[2], bg4[3]);
                gl.uniform_4_f32(g.u_border_color.as_ref(), bd4[0], bd4[1], bd4[2], bd4[3]);
                gl.uniform_4_f32(g.u_specular_color.as_ref(), sp4[0], sp4[1], sp4[2], sp4[3]);
                gl.uniform_4_f32(g.u_accent_color.as_ref(), ac4[0], ac4[1], ac4[2], ac4[3]);
                gl.uniform_1_f32(g.u_hover.as_ref(), hover);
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
    if rect.width() < 2.0 || rect.height() < 2.0 {
        return;
    }
    let sh = Arc::clone(shaders);
    let size = [rect.width(), rect.height()];
    let bg4 = color_to_vec4(bg);
    let a1 = color_to_vec4(accent1);
    let a2 = color_to_vec4(accent2);
    let bd4 = color_to_vec4(border);
    let light_f = if is_light { 1.0_f32 } else { 0.0_f32 };

    let cb = egui_glow::CallbackFn::new(move |_info, painter_gl| {
        let gl = painter_gl.gl();
        let guard = sh.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ref w) = guard.wave {
            unsafe {
                gl.use_program(Some(w.prog));
                gl.uniform_2_f32(w.u_size.as_ref(), size[0], size[1]);
                gl.uniform_1_f32(w.u_time.as_ref(), time);
                gl.uniform_1_f32(w.u_radius.as_ref(), radius);
                gl.uniform_1_f32(w.u_audio_level.as_ref(), audio_level);
                gl.uniform_4_f32(w.u_bg_color.as_ref(), bg4[0], bg4[1], bg4[2], bg4[3]);
                gl.uniform_4_f32(w.u_accent1.as_ref(), a1[0], a1[1], a1[2], a1[3]);
                gl.uniform_4_f32(w.u_accent2.as_ref(), a2[0], a2[1], a2[2], a2[3]);
                gl.uniform_4_f32(w.u_border_color.as_ref(), bd4[0], bd4[1], bd4[2], bd4[3]);
                gl.uniform_1_f32(w.u_is_light.as_ref(), light_f);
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

#[allow(dead_code)]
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
        if let Some(ref sh_p) = guard.shimmer {
            unsafe {
                gl.use_program(Some(sh_p.prog));
                gl.uniform_2_f32(sh_p.u_size.as_ref(), size[0], size[1]);
                gl.uniform_1_f32(sh_p.u_time.as_ref(), time);
                gl.uniform_1_f32(sh_p.u_radius.as_ref(), radius);
                gl.uniform_4_f32(sh_p.u_base_color.as_ref(), b4[0], b4[1], b4[2], b4[3]);
                gl.uniform_4_f32(sh_p.u_highlight_color.as_ref(), h4[0], h4[1], h4[2], h4[3]);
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
