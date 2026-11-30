use std::{
    fs::File,
    io::BufReader,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

use eframe::egui::{self, Color32, ColorImage, RichText, TextureHandle, TextureOptions, Vec2};
use image::{codecs::gif::GifDecoder, imageops::{self, FilterType}, AnimationDecoder, RgbaImage};

mod ray_scene;
use ray_scene::{RayRenderer, RaySettings};
mod history_ui;
use history_ui::HistoryBrowser;

const CLIPS: &[(&str, &str)] = &[
    ("High jump smash", "male-high-jump-smash.gif"),
    ("High clear", "male-high-clear.gif"),
    ("High clear · knee tuck", "male-high-clear-knee-tuck.gif"),
    ("High clear · dust", "male-high-clear-dust-and-poof.gif"),
    ("Fast backtrack · drop", "male-fast-backtrack-drop-shot.gif"),
    ("Backtrack · jump drop", "male-growing-backtrack-jump-drop.gif"),
    ("Walking · young to adult", "male-walking-young-to-adult.gif"),
    ("Growing up", "male-player-growing-up.gif"),
    ("Female drop shot", "female-drop-shot-reference.gif"),
];

const BG: Color32 = Color32::from_rgb(13, 16, 23);
const PANEL: Color32 = Color32::from_rgb(24, 29, 40);
const MUTED: Color32 = Color32::from_rgb(157, 169, 187);
const LIME: Color32 = Color32::from_rgb(193, 246, 105);

struct Clip {
    name: String,
    frames: Vec<RgbaImage>,
    size: [usize; 2],
}

struct Processed {
    frame_index: usize,
    render_scale: f32,
    sharpness: f32,
    low: RgbaImage,
    high: RgbaImage,
    next_high: RgbaImage,
}

struct FrameLab {
    court_fullscreen:bool,
    ray_view: bool,
    history_view: bool,
    history: HistoryBrowser,
    ray_settings: RaySettings,
    ray_renderer: Option<RayRenderer>,
    ray_texture: Option<egui::TextureId>,
    drawn_settings: Option<RaySettings>,
    last_draw: Option<Instant>,
    ray_gpu: String,
    frame_rate: FrameRateMeter,
    ray_error: Option<String>,
    assets: PathBuf,
    selected: usize,
    receiver: Option<Receiver<Result<Clip, String>>>,
    clip: Option<Clip>,
    error: Option<String>,
    start: Instant,
    paused_at: f32,
    paused: bool,
    base_fps: u32,
    render_scale: f32,
    sharpness: f32,
    multiplier: usize,
    dynamic: bool,
    target_fps: u32,
    processed: Option<Processed>,
    base_texture: Option<TextureHandle>,
    output_texture: Option<TextureHandle>,
    shown_frame: Option<usize>,
    shown_step: Option<usize>,
    shown_multiplier: Option<usize>,
}

fn find_assets() -> Result<PathBuf, String> {
    let mut candidates = Vec::new();
    if let Ok(current) = std::env::current_dir() {
        candidates.push(current.join("docs/animations"));
        candidates.push(current.join("../docs/animations"));
    }
    if let Ok(exe) = std::env::current_exe() {
        for ancestor in exe.ancestors().take(6) {
            candidates.push(ancestor.join("docs/animations"));
        }
    }
    candidates.into_iter().find(|path| path.join(CLIPS[0].1).is_file())
        .ok_or_else(|| "Could not find docs/animations. Run from the repository root or keep the demo folder beside docs.".to_string())
}

fn decode_clip(path: &Path, name: &str) -> Result<Clip, String> {
    let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let decoder = GifDecoder::new(BufReader::new(file)).map_err(|e| format!("GIF decode: {e}"))?;
    let mut frames = Vec::new();
    let stride = if path.file_name().unwrap_or_default().to_string_lossy().contains("growing-backtrack")
        || path.file_name().unwrap_or_default().to_string_lossy().contains("walking-young") { 2 } else { 1 };
    for (index, frame) in decoder.into_frames().enumerate() {
        let frame = frame.map_err(|e| format!("GIF frame {index}: {e}"))?;
        if index % stride != 0 { continue; }
        let original = frame.into_buffer();
        let (width, height) = original.dimensions();
        let max_side = width.max(height) as f32;
        let factor = (480.0 / max_side).min(1.0);
        let target_width = ((width as f32 * factor).round() as u32).max(1);
        let target_height = ((height as f32 * factor).round() as u32).max(1);
        frames.push(imageops::resize(&original, target_width, target_height, FilterType::Triangle));
    }
    let first = frames.first().ok_or("GIF contains no frames")?;
    let size = [first.width() as usize, first.height() as usize];
    Ok(Clip { name: name.to_string(), frames, size })
}

fn to_color_image(image: &RgbaImage) -> ColorImage {
    ColorImage::from_rgba_unmultiplied(
        [image.width() as usize, image.height() as usize], image.as_raw(),
    )
}

fn prepare_frame(source: &RgbaImage, scale: f32, sharpness: f32) -> (RgbaImage, RgbaImage) {
    let width = source.width();
    let height = source.height();
    let low_width = ((width as f32 * scale).round() as u32).max(16);
    let low_height = ((height as f32 * scale).round() as u32).max(16);
    let low = imageops::resize(source, low_width, low_height, FilterType::Triangle);
    let up = imageops::resize(&low, width, height, FilterType::CatmullRom);
    let high = if sharpness > 0.05 {
        imageops::unsharpen(&up, 1.2, (12.0 - sharpness * 10.0).round() as i32)
    } else { up };
    (low, high)
}

fn blend(first: &RgbaImage, second: &RgbaImage, alpha: f32) -> RgbaImage {
    if alpha <= 0.0 { return first.clone(); }
    let mut output = first.clone();
    for (out, next) in output.as_mut().iter_mut().zip(second.as_raw()) {
        *out = (*out as f32 * (1.0 - alpha) + *next as f32 * alpha).round() as u8;
    }
    output
}

fn advance_phase(phase: f32, elapsed_seconds: f32) -> f32 {
    let frame_step = elapsed_seconds.min(1.0 / 30.0);
    (phase + frame_step / ray_scene::SMASH_SECONDS).fract()
}

#[derive(Default)]
struct FrameRateMeter {
    frames: u32,
    elapsed: Duration,
    fps: Option<f32>,
}

impl FrameRateMeter {
    fn record(&mut self, interval: Duration) {
        self.frames += 1;
        self.elapsed += interval;
        if self.elapsed >= Duration::from_secs(1) {
            self.fps = Some(self.frames as f32 / self.elapsed.as_secs_f32());
            self.frames = 0;
            self.elapsed = Duration::ZERO;
        }
    }

    fn label(&self, playing: bool) -> String {
        if !playing {
            return "Paused".into();
        }
        self.fps.map_or_else(|| "—".into(), |fps| format!("{fps:.0} FPS"))
    }
}

#[cfg(test)]
mod playback_tests {
    use super::*;

    #[test]
    fn fps_uses_frames_over_elapsed_wall_time() {
        let mut meter = FrameRateMeter::default();
        for _ in 0..25 {
            meter.record(Duration::from_millis(10));
            meter.record(Duration::from_millis(30));
        }
        assert_eq!(meter.label(true), "50 FPS");
        assert_eq!(meter.label(false), "Paused");
    }

    #[test]
    fn a_delayed_presentation_does_not_skip_the_stroke() {
        let before = 0.42;
        let after = advance_phase(before, 0.8);
        assert!((after - before) * ray_scene::SMASH_SECONDS < 0.034);
        let normal = advance_phase(before, 1.0 / 60.0);
        assert!(((normal - before) * ray_scene::SMASH_SECONDS - 1.0 / 60.0).abs() < 1e-6);
        assert!(advance_phase(0.999, 0.1) < 0.012);
    }
}

impl FrameLab {
    fn new(cc: &eframe::CreationContext<'_>, startup_error: Option<String>) -> Self {
        let init=cc.wgpu_render_state.as_ref().ok_or_else(||startup_error.unwrap_or_else(||"Vulkan presentation is unavailable".into())).and_then(|state| {
            let renderer=RayRenderer::on_device(state.device.clone(),state.queue.clone(),state.adapter.get_info().name)?;
            let texture=state.renderer.write().register_native_texture(&state.device,&renderer.display_view(),wgpu::FilterMode::Linear);
            Ok((renderer,texture))
        });
        let (ray_renderer,ray_texture,ray_gpu,ray_error)=match init {
            Ok((renderer,id))=>{let gpu=renderer.gpu().to_owned();(Some(renderer),Some(id),gpu,None)},
            Err(err)=>(None,None,String::new(),Some(err)),
        };
        let assets_result = find_assets();
        let assets = assets_result.as_ref().cloned().unwrap_or_default();
        let mut app = Self {
            court_fullscreen:false, ray_view: true, history_view: false, history: HistoryBrowser::new(),
            ray_settings: RaySettings::default(), ray_renderer, drawn_settings:None, last_draw:None,
            ray_texture, ray_gpu, frame_rate: FrameRateMeter::default(), ray_error,
            assets, selected: 0, receiver: None, clip: None, error: assets_result.err(),
            start: Instant::now(), paused_at: 0.0, paused: false, base_fps: 10,
            render_scale: 0.42, sharpness: 0.55, multiplier: 6, dynamic: false,
            target_fps: 60, processed: None, base_texture: None, output_texture: None,
            shown_frame: None, shown_step: None, shown_multiplier: None,
        };
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = BG;
        visuals.window_fill = PANEL;
        visuals.widgets.active.bg_fill = LIME;
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(66, 79, 81);
        cc.egui_ctx.set_visuals(visuals);
        if app.error.is_none() { app.select_clip(0); }
        app
    }

    fn select_clip(&mut self, index: usize) {
        self.selected = index;
        self.clip = None;
        self.processed = None;
        self.base_texture = None;
        self.output_texture = None;
        self.shown_frame = None;
        self.shown_step = None;
        self.shown_multiplier = None;
        self.error = None;
        self.start = Instant::now();
        self.paused_at = 0.0;
        self.paused = false;
        let path = self.assets.join(CLIPS[index].1);
        let name = CLIPS[index].0.to_string();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(decode_clip(&path, &name));
        });
        self.receiver = Some(receiver);
    }

    fn poll_load(&mut self) {
        let Some(receiver) = &self.receiver else { return; };
        if let Ok(result) = receiver.try_recv() {
            match result { Ok(clip) => self.clip = Some(clip), Err(err) => self.error = Some(err) }
            self.receiver = None;
            self.start = Instant::now();
        }
    }

    fn draw_court(&mut self,ctx:&egui::Context) {
        if ctx.current_pass_index()!=0 {return;}
        let Some(renderer)=self.ray_renderer.as_mut() else {return};
        let now=Instant::now();
        if self.ray_settings.animate_player {
            if let Some(last)=self.last_draw {
                let elapsed = now.duration_since(last);
                self.frame_rate.record(elapsed);
                // A stalled or obscured window must not jump across the entire court
                // when the compositor resumes presenting frames.
                self.ray_settings.player_phase=advance_phase(self.ray_settings.player_phase,elapsed.as_secs_f32());
            } else {
                self.frame_rate = FrameRateMeter::default();
            }
            self.last_draw=Some(now);
            ctx.request_repaint();
        } else {
            self.last_draw=None;
        }
        if self.drawn_settings!=Some(self.ray_settings) {
            renderer.draw(self.ray_settings);
            self.drawn_settings=Some(self.ray_settings);
        }
    }

    fn active_multiplier(&self) -> usize {
        if self.dynamic {
            ((self.target_fps as f32 / self.base_fps as f32).ceil() as usize).clamp(1, 6)
        } else { self.multiplier }
    }

    fn time(&self) -> f32 {
        if self.paused { self.paused_at } else { self.paused_at + self.start.elapsed().as_secs_f32() }
    }

    fn update_frames(&mut self, ctx: &egui::Context) {
        let Some(clip) = &self.clip else { return; };
        let timeline = self.time() * self.base_fps as f32;
        let index = timeline.floor() as usize % clip.frames.len();
        let next = (index + 1) % clip.frames.len();
        let multiplier = self.active_multiplier();
        let step = ((timeline.fract() * multiplier as f32).floor() as usize).min(multiplier - 1);
        let needs_processing = self.processed.as_ref().is_none_or(|cache| {
            cache.frame_index != index || cache.render_scale != self.render_scale || cache.sharpness != self.sharpness
        });
        if needs_processing {
            let (low, high) = prepare_frame(&clip.frames[index], self.render_scale, self.sharpness);
            let (_, next_high) = prepare_frame(&clip.frames[next], self.render_scale, self.sharpness);
            self.processed = Some(Processed { frame_index: index, render_scale: self.render_scale,
                sharpness: self.sharpness, low, high, next_high });
            self.shown_frame = None;
        }
        let cache = self.processed.as_ref().unwrap();
        if self.shown_frame != Some(index) {
            let image = to_color_image(&cache.low);
            match &mut self.base_texture {
                Some(texture) => texture.set(image, TextureOptions::NEAREST),
                None => self.base_texture = Some(ctx.load_texture("base-render", image, TextureOptions::NEAREST)),
            }
            self.shown_frame = Some(index);
        }
        if self.shown_step != Some(step) || self.shown_multiplier != Some(multiplier) || needs_processing {
            let alpha = step as f32 / multiplier as f32;
            let image = if alpha == 0.0 { cache.high.clone() } else { blend(&cache.high, &cache.next_high, alpha) };
            let image = to_color_image(&image);
            match &mut self.output_texture {
                Some(texture) => texture.set(image, TextureOptions::LINEAR),
                None => self.output_texture = Some(ctx.load_texture("reconstructed", image, TextureOptions::LINEAR)),
            }
            self.shown_step = Some(step);
            self.shown_multiplier = Some(multiplier);
        }
    }
}

impl eframe::App for FrameLab {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.ray_view {self.draw_court(ctx);} else {self.last_draw=None;}
        if self.court_fullscreen {
            egui::CentralPanel::default().frame(egui::Frame::new().fill(Color32::BLACK)).show(ctx,|ui| {
                if let Some(texture)=&self.ray_texture {
                    let rect=ui.max_rect();
                    let scale=(rect.width()/ray_scene::WIDTH as f32).min(rect.height()/ray_scene::HEIGHT as f32);
                    let size=Vec2::new(ray_scene::WIDTH as f32*scale,ray_scene::HEIGHT as f32*scale);
                    ui.put(egui::Rect::from_center_size(rect.center(),size),egui::Image::new((*texture,size)));
                }
            });
            let exit_clicked = egui::Area::new("exit-court".into()).fixed_pos([12.0,12.0]).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let exit = ui.button("Exit fullscreen").clicked();
                    ui.label(RichText::new(self.frame_rate.label(self.ray_settings.animate_player))
                        .monospace().color(Color32::WHITE).background_color(PANEL));
                    exit
                }).inner
            }).inner;
            if exit_clicked || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.court_fullscreen=false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            }
            return;
        }
        self.poll_load();
        if !self.ray_view && !self.history_view { self.update_frames(ctx); ctx.request_repaint_after(Duration::from_millis(16)); }

        egui::TopBottomPanel::top("header").frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin::symmetric(24, 18))).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("R").size(28.0).strong().color(LIME));
                ui.vertical(|ui| {
                    ui.label(RichText::new(if self.history_view { "BADMINTON  /  HISTORY" } else { "BADMINTON  /  RAY TRACING" }).size(19.0).strong().color(Color32::WHITE));
                    ui.label(RichText::new(if self.history_view { "Origins, players, equipment and brands" } else { "Hardware ray queries · Rust desktop demo" }).size(12.0).color(MUTED));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(if self.history_view { "HISTORY  ·  SOURCED MARKDOWN" } else if self.ray_view { "VULKAN  ·  GPU RAY QUERIES" } else { "GIF PROCESSING  ·  CPU" }).size(11.0).strong().color(LIME));
                });
            });
            ui.add_space(12.0);
            let previous_view = self.ray_view;
            let mut selection = if self.history_view { 2 } else if self.ray_view { 0 } else { 1 };
            ui.horizontal(|ui| {
                ui.selectable_value(&mut selection, 0, "Ray Traced Court");
                ui.selectable_value(&mut selection, 1, "Animation Lab");
                ui.selectable_value(&mut selection, 2, "History");
            });
            self.ray_view = selection == 0;
            self.history_view = selection == 2;
            if self.ray_view != previous_view {
                self.ray_settings.active = self.ray_view;
                self.last_draw=None;
                ctx.request_repaint();
            }
        });

        if self.history_view {
            self.history.show(ctx);
            return;
        }

        if self.ray_view {
            egui::SidePanel::left("ray-controls").resizable(false).default_width(294.0).frame(egui::Frame::new().fill(PANEL).inner_margin(egui::Margin::same(20))).show(ctx, |ui| {
                ui.add_space(8.0);
                ui.label(RichText::new("01  LIGHTING").size(12.0).strong().color(LIME));
                ui.add_space(10.0);
                let previous = self.ray_settings;
                ui.checkbox(&mut self.ray_settings.shadows, "Ray traced shadows");
                ui.label(RichText::new("Sample the overhead light and side windows for soft shadows.").size(11.0).color(MUTED));
                ui.add_space(16.0);
                ui.label(RichText::new("Light position").color(Color32::WHITE));
                ui.add(egui::Slider::new(&mut self.ray_settings.light_x, -5.0..=5.0).text("X"));
                ui.add_space(24.0);
                ui.label(RichText::new("02  CAMERA").size(12.0).strong().color(LIME));
                ui.add_space(10.0);
                ui.checkbox(&mut self.ray_settings.follow_player,"Follow player");
                ui.label(RichText::new("Orbit angle").color(Color32::WHITE));
                ui.add(egui::Slider::new(&mut self.ray_settings.camera_angle, -1.4..=1.4).text("rad"));
                ui.label(RichText::new("Camera distance").color(Color32::WHITE));
                ui.add(egui::Slider::new(&mut self.ray_settings.camera_distance, 3.5..=10.1).text("m"));
                ui.add_space(24.0);
                ui.label(RichText::new("03  PLAYER").size(12.0).strong().color(LIME));
                ui.add_space(10.0);
                ui.checkbox(&mut self.ray_settings.animate_player, "Play smash motion");
                if !self.ray_settings.animate_player {
                    let mut seconds = self.ray_settings.player_phase*ray_scene::SMASH_SECONDS;
                    if ui.add(egui::Slider::new(&mut seconds,0.0..=ray_scene::SMASH_SECONDS).text("s").fixed_decimals(2)).changed() {
                        self.ray_settings.player_phase = seconds/ray_scene::SMASH_SECONDS;
                    }
                    if ui.small_button("Show racket contact").clicked() {
                        self.ray_settings.player_phase = ray_scene::SMASH_CONTACT/ray_scene::SMASH_END;
                    }
                }
                ui.label(RichText::new("The high-jump smash follows the timing of the Animation Lab reference. Pause to inspect takeoff, contact and landing.").size(11.0).color(MUTED));
                if self.ray_settings != previous { ctx.request_repaint(); }
                ui.add_space(24.0);
                ui.separator();
                ui.add_space(12.0);
                ui.label(RichText::new("HOW IT WORKS").size(11.0).strong().color(LIME));
                ui.label(RichText::new("The court, player, racket and shuttle are triangle geometry in a GPU acceleration structure. Two samples per pixel resolve thin edges. Secondary rays pick up the room in the floor finish.").size(11.0).color(MUTED));
            });

            egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin::same(24))).show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.label(RichText::new("Explore a ray traced badminton court").size(25.0).strong().color(Color32::WHITE));
                    ui.add_space(5.0);
                    ui.label(RichText::new("Watch the player swing, move the light and camera, and toggle shadow rays.").size(13.0).color(MUTED));
                    ui.add_space(18.0);
                    if ui.button("Fullscreen court").clicked() {
                        self.court_fullscreen=true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
                    }
                    ui.columns(3, |columns| {
                        metric(&mut columns[0], "RENDERER", "Vulkan".into(), "hardware ray queries");
                        metric(&mut columns[1], "IMAGE", format!("{} × {}", ray_scene::WIDTH, ray_scene::HEIGHT), "render resolution");
                        metric(&mut columns[2], "FRAME RATE", self.frame_rate.label(self.ray_settings.animate_player), "1-second average");
                    });
                    ui.add_space(20.0);
                    if let Some(error) = &self.ray_error {
                        ui.colored_label(Color32::from_rgb(255, 158, 137), error);
                    } else if let Some(texture) = &self.ray_texture {
                        let width = (ui.available_width()-24.0).max(1.0);
                        let size = Vec2::new(width, width * ray_scene::HEIGHT as f32 / ray_scene::WIDTH as f32);
                        video_card(ui, "GPU RAY TRACING", "Soft shadows and floor reflections", *texture, size, LIME);
                        ui.add_space(12.0);
                        ui.label(RichText::new(format!("GPU: {}", self.ray_gpu)).size(12.0).color(MUTED));
                    } else {
                        ui.spinner(); ui.label("Initializing Vulkan ray tracing…");
                    }
                    ui.add_space(18.0);
                    ui.label(RichText::new("Ray tracing occurs in the 3D court scene. Animation Lab uses separate prerecorded GIFs and CPU image filters.").size(12.0).color(MUTED));
                });
            });
            return;
        }

        egui::SidePanel::left("controls").resizable(false).default_width(294.0).frame(egui::Frame::new().fill(PANEL).inner_margin(egui::Margin::same(20))).show(ctx, |ui| {
            ui.add_space(8.0);
            ui.label(RichText::new("01  SOURCE CLIP").size(12.0).strong().color(LIME));
            ui.add_space(7.0);
            let mut selection = self.selected;
            egui::ComboBox::from_id_salt("clip-picker").selected_text(CLIPS[selection].0).width(ui.available_width())
                .show_ui(ui, |ui| { for (index, (name, _)) in CLIPS.iter().enumerate() { ui.selectable_value(&mut selection, index, *name); } });
            if selection != self.selected { self.select_clip(selection); }
            ui.add_space(20.0);
            ui.label(RichText::new("02  SPATIAL UPSCALING").size(12.0).strong().color(LIME));
            ui.add_space(8.0);
            ui.label(RichText::new("Render resolution").color(Color32::WHITE));
            ui.add(egui::Slider::new(&mut self.render_scale, 0.25..=1.0).custom_formatter(|v, _| format!("{:.0}%", v * 100.0)));
            ui.label(RichText::new("Left: nearest-neighbor low-res input. Right: CPU resize + sharpening.").size(11.0).color(MUTED));
            ui.add_space(12.0);
            ui.label(RichText::new("Sharpening").color(Color32::WHITE));
            ui.add(egui::Slider::new(&mut self.sharpness, 0.0..=1.0));
            ui.add_space(22.0);
            ui.label(RichText::new("03  FRAME BLENDING").size(12.0).strong().color(LIME));
            ui.add_space(8.0);
            ui.label(RichText::new("Source cadence").color(Color32::WHITE));
            ui.add(egui::Slider::new(&mut self.base_fps, 6..=24).suffix(" fps"));
            ui.add_space(8.0);
            ui.checkbox(&mut self.dynamic, "Dynamic multiplier");
            if self.dynamic {
                ui.add(egui::Slider::new(&mut self.target_fps, 30..=144).suffix(" fps target"));
            } else {
                ui.horizontal_wrapped(|ui| {
                    for value in [1, 2, 4, 6] {
                        ui.selectable_value(&mut self.multiplier, value, format!("{value}×"));
                    }
                });
            }
            ui.add_space(6.0);
            ui.label(RichText::new("Intermediate images use simple frame blending, which can ghost.").size(11.0).color(MUTED));
            ui.add_space(20.0);
            if ui.button(if self.paused { "Resume animation" } else { "Pause animation" }).clicked() {
                if self.paused { self.start = Instant::now(); self.paused = false; }
                else { self.paused_at = self.time(); self.paused = true; }
            }
            ui.add_space(20.0);
            ui.separator();
            ui.add_space(10.0);
            ui.label(RichText::new("ANIMATION LAB").size(11.0).strong().color(LIME));
            ui.label(RichText::new("These filters run on the CPU and use prerecorded GIFs. Open Ray Traced Court for the 3D GPU scene.").size(11.0).color(MUTED));
        });

        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin::same(24))).show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.label(RichText::new("See what fewer rendered pixels and extra display frames look like").size(24.0).strong().color(Color32::WHITE));
                ui.add_space(5.0);
                ui.label(RichText::new("Explore the badminton clips side by side with illustrative CPU filters.").size(13.0).color(MUTED));
                ui.add_space(20.0);
                let multiplier = self.active_multiplier();
                let output_fps = self.base_fps as usize * multiplier;
                ui.columns(3, |columns| {
                    metric(&mut columns[0], "RENDER INPUT", format!("{} FPS", self.base_fps), "illustrative cadence");
                    metric(&mut columns[1], "DISPLAY OUTPUT", format!("{} FPS", output_fps), "theoretical frame slots");
                    metric(&mut columns[2], "EXTRA FRAMES", format!("{} / {}", multiplier - 1, multiplier), "blended demonstration");
                });
                ui.add_space(20.0);
                if let Some(error) = &self.error {
                    ui.colored_label(Color32::from_rgb(255, 158, 137), error);
                } else if self.clip.is_none() {
                    ui.spinner(); ui.label("Decoding badminton animation…");
                } else if let (Some(base), Some(output), Some(clip)) = (&self.base_texture, &self.output_texture, &self.clip) {
                    let width = ((ui.available_width() - 18.0) / 2.0 - 26.0).max(160.0);
                    let size = Vec2::new(width, width * clip.size[1] as f32 / clip.size[0] as f32);
                    ui.columns(2, |columns| {
                        video_card(&mut columns[0], "A  /  LOW-RES RENDER", "Nearest-neighbor upscale", base.id(), size, Color32::from_rgb(255, 167, 119));
                        video_card(&mut columns[1], "B  /  RECONSTRUCTED CONCEPT", "CPU spatial upscale + frame blend", output.id(), size, LIME);
                    });
                    ui.add_space(13.0);
                    ui.label(RichText::new(format!("Now playing: {}  ·  {} source frames", clip.name, clip.frames.len())).size(12.0).color(MUTED));
                }
                ui.add_space(24.0);
                ui.separator();
                ui.add_space(14.0);
                ui.label(RichText::new("HOW TO READ THIS DEMO").size(12.0).strong().color(LIME));
                ui.add_space(6.0);
                ui.label(RichText::new("Reduce the render scale, then compare blocky input with the CPU-resized image. Raise the multiplier to add blended display frames between source frames. Dynamic mode chooses a multiplier from your target. These operations are illustrative and do not measure GPU performance.").size(12.0).color(MUTED));
            });
        });
    }
}

fn metric(ui: &mut egui::Ui, label: &str, value: String, detail: &str) {
    egui::Frame::new().fill(PANEL).corner_radius(12).inner_margin(egui::Margin::same(14)).show(ui, |ui| {
        ui.label(RichText::new(label).size(10.0).strong().color(MUTED));
        ui.add_space(5.0);
        ui.label(RichText::new(value).size(24.0).strong().color(Color32::WHITE));
        ui.label(RichText::new(detail).size(10.0).color(MUTED));
    });
}

fn video_card(ui: &mut egui::Ui, heading: &str, subtitle: &str, texture: egui::TextureId, size: Vec2, accent: Color32) {
    egui::Frame::new().fill(PANEL).corner_radius(14).inner_margin(egui::Margin::same(12)).show(ui, |ui| {
        ui.label(RichText::new(heading).size(12.0).strong().color(accent));
        ui.label(RichText::new(subtitle).size(11.0).color(MUTED));
        ui.add_space(10.0);
        ui.add(egui::Image::new((texture, size)).corner_radius(7));
    });
}

fn main() -> eframe::Result {
    if std::env::args().any(|arg| arg == "--export-models") {
        ray_scene::export_models().expect("write original badminton GLBs");
        return Ok(());
    }
    if std::env::args().any(|arg| arg == "--verify-history") {
        println!("{}", HistoryBrowser::verify().expect("history content and portraits must load"));
        return Ok(());
    }
    if std::env::args().any(|arg| arg == "--verify-ray") {
        let mut renderer = RayRenderer::new().expect("Vulkan ray-query renderer must initialize");
        let settings = RaySettings::default();
        let (lit, lit_ms) = renderer.render(RaySettings { shadows: false, ..settings }, 0.0).expect("unshadowed ray render must finish");
        let (shadowed, shadow_ms) = renderer.render(settings, 0.0).expect("shadowed ray render must finish");
        let (action, action_ms) = renderer.render(settings, ray_scene::SMASH_CONTACT/ray_scene::SMASH_END).expect("player action must render");
        assert_eq!(lit.len(), (ray_scene::WIDTH * ray_scene::HEIGHT * 4) as usize);
        let changed = lit.iter().zip(&shadowed).filter(|(a, b)| a != b).count();
        assert!(changed > 1000, "shadow rays should change visible pixels");
        let moved = action.iter().zip(&shadowed).filter(|(a, b)| a != b).count();
        assert!(moved > 1000, "player motion should change visible pixels");
        let output = Path::new(env!("CARGO_MANIFEST_DIR")).join("dist");
        std::fs::create_dir_all(&output).expect("create output folder");
        for (name, pixels) in [("ray-traced-shadows-off.png", &lit), ("ray-traced-shadows-on.png", &shadowed), ("ray-traced-player-action.png", &action)] {
            image::save_buffer(output.join(name), pixels, ray_scene::WIDTH, ray_scene::HEIGHT, image::ColorType::Rgba8).expect("save ray render");
        }
        println!("{}: {}×{}; shadows off {:.1} ms, on {:.1} ms, action {:.1} ms; {} shadow and {} motion differences", renderer.gpu(), ray_scene::WIDTH, ray_scene::HEIGHT, lit_ms, shadow_ms, action_ms, changed, moved);
        return Ok(());
    }
    if std::env::args().any(|arg| arg == "--verify-smash") {
        let reference = find_assets().expect("reference GIF folder").join(CLIPS[0].1);
        let clip = decode_clip(&reference,"High jump smash").expect("load reference GIF");
        let mut renderer = RayRenderer::new().expect("Vulkan renderer");
        let settings = RaySettings { camera_angle:1.4,camera_distance:4.2,..RaySettings::default() };
        let mut sheet = RgbaImage::new(6*280,640);
        for (column,frame) in [0usize,50,66,71,83,93].into_iter().enumerate() {
            let x=column as i64*280;
            let ref_image=imageops::thumbnail(&clip.frames[frame],280,320);
            imageops::replace(&mut sheet,&ref_image,x+(280-ref_image.width()) as i64/2,(320-ref_image.height()) as i64/2);
            let (pixels,_) = renderer.render(settings,frame as f32/ray_scene::SMASH_END).expect("render reference pose");
            let render=RgbaImage::from_raw(ray_scene::WIDTH,ray_scene::HEIGHT,pixels).unwrap();
            let crop=imageops::crop_imm(&render,ray_scene::WIDTH/2-585,0,946,ray_scene::HEIGHT);
            let panel=imageops::thumbnail(&crop.to_image(),280,320);
            imageops::replace(&mut sheet,&panel,x,320);
        }
        // Exercise the same history and display-resolution render path as playback.
        let mut prior_luma:Option<f32>=None;
        let mut max_luma_step=0.0_f32;
        let preview_path=Path::new(env!("CARGO_MANIFEST_DIR")).join("dist/baseline-smash.gif");
        let mut preview=image::codecs::gif::GifEncoder::new_with_speed(std::io::BufWriter::new(File::create(preview_path).unwrap()),22);
        preview.set_repeat(image::codecs::gif::Repeat::Infinite).unwrap();
        let mut frames:Vec<u32>=(0..=138).step_by(2).collect();
        frames.extend([67,69,71,73]);
        frames.sort_unstable();
        for (i,&frame) in frames.iter().enumerate() {
            let (pixels,_)=renderer.render_live(RaySettings::default(),frame as f32/ray_scene::SMASH_END).expect("render continuous smash");
            let mut samples=0;
            let mut sum=0_u64;
            for p in pixels.chunks_exact(4).step_by(509) {
                sum+=u64::from(p[0])+2*u64::from(p[1])+u64::from(p[2]);
                samples+=1;
            }
            let luma=sum as f32/(4*samples) as f32;
            assert!(luma>25.0 && luma<235.0,"blank or blown-out frame at {i}");
            if let Some(prev)=prior_luma {max_luma_step=max_luma_step.max((luma-prev).abs());}
            prior_luma=Some(luma);
            let end=frames.get(i+1).map_or(ray_scene::SMASH_SECONDS*1000.0,|next| *next as f32*20.0);
            let delay=image::Delay::from_numer_denom_ms((end-frame as f32*20.0).round() as u32,1);
            let image=RgbaImage::from_raw(ray_scene::WIDTH,ray_scene::HEIGHT,pixels).unwrap();
            let thumb=imageops::thumbnail(&image,576,324);
            preview.encode_frame(image::Frame::from_parts(thumb,0,0,delay)).expect("write smash preview frame");
        }
        let paused=RaySettings {animate_player:false,..settings};
        let phase=ray_scene::SMASH_CONTACT/ray_scene::SMASH_END;
        let (first,_)=renderer.render_live(paused,phase).expect("paused contact");
        let (again,_)=renderer.render_live(paused,phase).expect("repeat paused contact");
        assert!(first==again,"paused contact must be pixel-stable");
        assert!(max_luma_step<15.0,"unexpected full-frame brightness jump");
        println!("{} playback frames, greatest mean brightness step {max_luma_step:.2}/255, paused contact pixel-identical",frames.len());
        sheet.save(Path::new(env!("CARGO_MANIFEST_DIR")).join("dist/smash-comparison.png")).expect("save reference comparison");
        return Ok(());
    }
    if std::env::args().any(|arg| arg == "--verify-assets") {
        let assets = find_assets().expect("animation folder is required");
        for (name, file) in CLIPS {
            let clip = decode_clip(&assets.join(file), name).expect("animation must decode");
            assert!(clip.frames.iter().all(|frame| [frame.width() as usize, frame.height() as usize] == clip.size));
            println!("{}: {} frames, {}×{}", name, clip.frames.len(), clip.size[0], clip.size[1]);
        }
        return Ok(());
    }
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1440.0, 900.0]).with_min_inner_size([1024.0, 640.0]),
        ..Default::default()
    };
    let startup_error=match RayRenderer::request_gpu() {
        Ok(setup)=>{
            options.renderer=eframe::Renderer::Wgpu;
            options.wgpu_options.wgpu_setup=eframe::egui_wgpu::WgpuSetup::Existing(setup);
            options.wgpu_options.present_mode=wgpu::PresentMode::Fifo;
            options.wgpu_options.desired_maximum_frame_latency=Some(1);
            None
        }
        Err(error)=>{options.renderer=eframe::Renderer::Glow;Some(error)}
    };
    eframe::run_native("Badminton Ray Tracing", options, Box::new(move |cc| Ok(Box::new(FrameLab::new(cc,startup_error)))))
}
