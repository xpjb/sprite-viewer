use std::path::{Path, PathBuf};

use eframe::egui;
use egui::{Color32, Pos2, Rect, Stroke, Vec2};

fn main() -> eframe::Result<()> {
    let arg_path = std::env::args_os().nth(1).map(PathBuf::from);
    let (folder, select_file) = match arg_path {
        None => (None, None),
        Some(p) if p.is_dir() => (Some(p), None),
        Some(p) if p.is_file() => (p.parent().map(|pp| pp.to_path_buf()), Some(p)),
        Some(p) => (Some(p), None),
    };

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1100.0, 800.0])
            .with_title("Sprite Viewer"),
        ..Default::default()
    };

    eframe::run_native(
        "Sprite Viewer",
        native_options,
        Box::new(|cc| Ok(Box::new(SpriteViewerApp::new(cc, folder, select_file)))),
    )
}

struct LoadedImage {
    path: PathBuf,
    texture: egui::TextureHandle,
    size_px: [usize; 2],
    rgba: Vec<u8>,
    dirty: bool,
}

struct SpriteViewerApp {
    folder: Option<PathBuf>,
    image_files: Vec<PathBuf>,
    current_index: usize,
    select_file: Option<PathBuf>,

    num_sprites_x: usize,
    num_sprites_y: usize,

    loaded: Option<LoadedImage>,
    load_error: Option<String>,
}

impl SpriteViewerApp {
    fn new(
        cc: &eframe::CreationContext<'_>,
        folder: Option<PathBuf>,
        select_file: Option<PathBuf>,
    ) -> Self {
        let mut app = Self {
            folder,
            image_files: Vec::new(),
            current_index: 0,
            select_file,
            num_sprites_x: 1,
            num_sprites_y: 1,
            loaded: None,
            load_error: None,
        };

        if app.folder.is_some() {
            app.rescan_folder();
            if let Some(sel) = app.select_file.take() {
                if let Some(idx) = app.image_files.iter().position(|p| p == &sel) {
                    app.current_index = idx;
                }
            }
            app.load_current(&cc.egui_ctx);
        }

        app
    }

    fn rescan_folder(&mut self) {
        self.image_files.clear();
        self.loaded = None;
        self.load_error = None;

        let Some(folder) = self.folder.as_ref() else {
            return;
        };

        let read_dir = match std::fs::read_dir(folder) {
            Ok(rd) => rd,
            Err(err) => {
                self.load_error = Some(format!("Failed to read folder: {err}"));
                return;
            }
        };

        for entry in read_dir.flatten() {
            let path = entry.path();
            if path.is_file() && is_supported_image(&path) {
                self.image_files.push(path);
            }
        }

        self.image_files.sort_by(|a, b| {
            a.file_name()
                .unwrap_or_default()
                .cmp(b.file_name().unwrap_or_default())
        });

        if self.current_index >= self.image_files.len() {
            self.current_index = 0;
        }
    }

    fn set_folder(&mut self, folder: PathBuf, ctx: &egui::Context) {
        self.folder = Some(folder);
        self.current_index = 0;
        self.select_file = None;
        self.rescan_folder();
        self.load_current(ctx);
    }

    fn current_path(&self) -> Option<&PathBuf> {
        self.image_files.get(self.current_index)
    }

    fn prev_file(&mut self, ctx: &egui::Context) {
        if self.image_files.is_empty() {
            return;
        }
        if self.current_index == 0 {
            self.current_index = self.image_files.len() - 1;
        } else {
            self.current_index -= 1;
        }
        self.load_current(ctx);
    }

    fn next_file(&mut self, ctx: &egui::Context) {
        if self.image_files.is_empty() {
            return;
        }
        self.current_index = (self.current_index + 1) % self.image_files.len();
        self.load_current(ctx);
    }

    fn load_current(&mut self, ctx: &egui::Context) {
        self.loaded = None;
        self.load_error = None;

        let Some(path) = self.current_path().cloned() else {
            if self.folder.is_some() {
                self.load_error = Some("No image files found in folder.".to_owned());
            }
            return;
        };

        match load_png_rgba(&path) {
            Ok((rgba, size_px)) => {
                let color = egui::ColorImage::from_rgba_unmultiplied(size_px, &rgba);
                let texture = ctx.load_texture(
                    path.file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("sprite"),
                    color,
                    egui::TextureOptions::NEAREST,
                );
                self.loaded = Some(LoadedImage {
                    path,
                    texture,
                    size_px,
                    rgba,
                    dirty: false,
                });
            }
            Err(err) => {
                self.load_error = Some(err);
            }
        }
    }

    fn shift_loaded_pixels(&mut self, ctx: &egui::Context, dx: i32, dy: i32) {
        let Some(loaded) = &mut self.loaded else {
            return;
        };
        if dx == 0 && dy == 0 {
            return;
        }

        let w = loaded.size_px[0];
        let h = loaded.size_px[1];
        if w == 0 || h == 0 {
            return;
        }

        shift_rgba_in_place(&mut loaded.rgba, w, h, dx, dy);
        loaded.dirty = true;

        // Re-upload to GPU.
        let color = egui::ColorImage::from_rgba_unmultiplied([w, h], &loaded.rgba);
        loaded.texture.set(color, egui::TextureOptions::NEAREST);

        // Also request repaint so the user sees the change immediately.
        ctx.request_repaint();
    }

    fn save_loaded_overwrite(&mut self) {
        let Some(loaded) = &mut self.loaded else {
            return;
        };

        let w = loaded.size_px[0] as u32;
        let h = loaded.size_px[1] as u32;
        let img = match image::RgbaImage::from_raw(w, h, loaded.rgba.clone()) {
            Some(img) => img,
            None => {
                self.load_error = Some("Internal error: invalid RGBA buffer size.".to_owned());
                return;
            }
        };

        if let Err(err) = img.save(&loaded.path) {
            self.load_error = Some(format!("Failed to save PNG: {err}"));
            return;
        }

        loaded.dirty = false;
    }
}

impl eframe::App for SpriteViewerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Folder drag & drop support (handy when launched without args).
        ctx.input(|i| {
            for f in &i.raw.dropped_files {
                if let Some(path) = &f.path {
                    if path.is_dir() {
                        // We'll accept the first dropped directory.
                        // (We can't mutate self from inside this closure.)
                    }
                }
            }
        });
        // Apply drag & drop outside the closure so we can mutate `self`.
        if let Some(folder) = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .find(|p| p.is_dir())
        }) {
            self.set_folder(folder, ctx);
        }

        // Keyboard navigation.
        if !ctx.wants_keyboard_input() {
            let prev = ctx.input(|i| i.key_pressed(egui::Key::PageUp));
            let next = ctx.input(|i| i.key_pressed(egui::Key::PageDown));
            if prev {
                self.prev_file(ctx);
            } else if next {
                self.next_file(ctx);
            }

            // Grid hotkeys:
            // - J/L: sprites X (-/+)
            // - K/I: sprites Y (-/+)
            if ctx.input(|i| i.key_pressed(egui::Key::J)) {
                self.num_sprites_x = self.num_sprites_x.saturating_sub(1).max(1);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::L)) {
                self.num_sprites_x = (self.num_sprites_x + 1).min(4096);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::K)) {
                self.num_sprites_y = self.num_sprites_y.saturating_sub(1).max(1);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::I)) {
                self.num_sprites_y = (self.num_sprites_y + 1).min(4096);
            }

            // Arrow keys shift the sprite pixels by 1.
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
                self.shift_loaded_pixels(ctx, -1, 0);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowRight)) {
                self.shift_loaded_pixels(ctx, 1, 0);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
                self.shift_loaded_pixels(ctx, 0, -1);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                self.shift_loaded_pixels(ctx, 0, 1);
            }

            // Save: Ctrl+S overwrites the PNG on disk.
            if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::S)) {
                self.save_loaded_overwrite();
            }
        }

        egui::SidePanel::left("left_panel")
            .default_width(280.0)
            .show(ctx, |ui| {
                ui.heading("Sprite Viewer");
                ui.separator();

                if let Some(folder) = &self.folder {
                    ui.label(format!("Folder: {}", folder.display()));
                } else {
                    ui.label("Folder: (none)");
                    ui.small("Tip: launch with a folder path, or drag & drop a folder into the window.");
                }

                ui.separator();

                ui.horizontal(|ui| {
                    ui.label("Sprites X");
                    ui.add(egui::DragValue::new(&mut self.num_sprites_x).range(1..=4096));
                    ui.small("(J/L)");
                });
                ui.horizontal(|ui| {
                    ui.label("Sprites Y");
                    ui.add(egui::DragValue::new(&mut self.num_sprites_y).range(1..=4096));
                    ui.small("(K/I)");
                });

                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Rescan folder").clicked() {
                        self.rescan_folder();
                        self.load_current(ctx);
                    }
                    if ui.button("Prev (PgUp)").clicked() {
                        self.prev_file(ctx);
                    }
                    if ui.button("Next (PgDn)").clicked() {
                        self.next_file(ctx);
                    }
                });

                ui.separator();
                if ui
                    .add_enabled(self.loaded.as_ref().is_some(), egui::Button::new("Save (Ctrl+S)"))
                    .clicked()
                {
                    self.save_loaded_overwrite();
                }

                let count = self.image_files.len();
                if count > 0 {
                    ui.label(format!("File {}/{}", self.current_index + 1, count));
                    if let Some(p) = self.current_path() {
                        ui.monospace(p.file_name().unwrap_or_default().to_string_lossy());
                    }
                } else if self.folder.is_some() {
                    ui.label("No PNG files found.");
                }

                if let Some(err) = &self.load_error {
                    ui.separator();
                    ui.colored_label(Color32::LIGHT_RED, err);
                }

                ui.separator();
                ui.small("Hotkeys: PgUp/PgDn prev/next, J/L sprites X, K/I sprites Y, arrows shift pixels, Ctrl+S save.");
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            let avail = ui.available_size_before_wrap();
            let (viewport_rect, _resp) = ui.allocate_exact_size(avail, egui::Sense::hover());

            ui.painter()
                .rect_filled(viewport_rect, 0.0, ui.visuals().extreme_bg_color);

            let Some(loaded) = &self.loaded else {
                let text = if self.folder.is_some() {
                    "No image loaded."
                } else {
                    "Launch with a folder path, or drop a folder here."
                };
                ui.painter().text(
                    viewport_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    text,
                    egui::FontId::proportional(18.0),
                    ui.visuals().text_color(),
                );
                return;
            };

            let img_w = loaded.size_px[0] as f32;
            let img_h = loaded.size_px[1] as f32;
            if img_w <= 0.0 || img_h <= 0.0 {
                return;
            }

            let scale = (viewport_rect.width() / img_w).min(viewport_rect.height() / img_h);
            let draw_size = Vec2::new(img_w * scale, img_h * scale);
            let draw_rect = Rect::from_center_size(viewport_rect.center(), draw_size);

            let uv = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0));
            ui.painter()
                .image(loaded.texture.id(), draw_rect, uv, Color32::WHITE);

            // Draw sprite grid lines.
            draw_grid(
                ui.painter(),
                draw_rect,
                loaded.size_px,
                self.num_sprites_x,
                self.num_sprites_y,
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 80)),
            );

            // Subtle outline around the image.
            ui.painter()
                .rect_stroke(
                    draw_rect,
                    0.0,
                    Stroke::new(1.0, Color32::from_gray(120)),
                    egui::StrokeKind::Inside,
                );

            // Filename overlay.
            let mut name = loaded
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy();
            if loaded.dirty {
                name = format!("{name} *").into();
            }
            ui.painter().text(
                draw_rect.left_top() + Vec2::new(6.0, 6.0),
                egui::Align2::LEFT_TOP,
                name,
                egui::FontId::monospace(14.0),
                ui.visuals().text_color(),
            );
        });

        // Keep repainting while keys are used / to feel responsive.
        ctx.request_repaint();
    }
}

fn is_supported_image(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    // Common formats supported by the `image` crate in its default configuration.
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "bmp" | "gif" | "tif" | "tiff" | "webp" | "tga" | "ico"
    )
}

fn load_png_rgba(path: &Path) -> Result<(Vec<u8>, [usize; 2]), String> {
    let dyn_img = image::open(path).map_err(|e| format!("Failed to open image: {e}"))?;
    let rgba = dyn_img.to_rgba8();
    let w = rgba.width() as usize;
    let h = rgba.height() as usize;
    Ok((rgba.into_raw(), [w, h]))
}

fn draw_grid(
    painter: &egui::Painter,
    rect: Rect,
    image_size_px: [usize; 2],
    nx: usize,
    ny: usize,
    stroke: Stroke,
) {
    if nx <= 1 && ny <= 1 {
        return;
    }
    if rect.width() <= 1.0 || rect.height() <= 1.0 {
        return;
    }

    let img_w = image_size_px[0] as f32;
    let img_h = image_size_px[1] as f32;
    if img_w <= 0.0 || img_h <= 0.0 {
        return;
    }

    let nx_usize = nx.max(1);
    let ny_usize = ny.max(1);
    let nx = nx_usize as f32;
    let ny = ny_usize as f32;

    let cell_w_px = img_w / nx;
    let cell_h_px = img_h / ny;
    if cell_w_px <= 0.0 || cell_h_px <= 0.0 {
        return;
    }

    let scale_x = rect.width() / img_w;
    let scale_y = rect.height() / img_h;

    // Vertical separators (between columns).
    for i in 1..nx_usize {
        let x_px = cell_w_px * i as f32;
        let x = rect.left() + x_px * scale_x;
        painter.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], stroke);
    }
    // Horizontal separators (between rows).
    for j in 1..ny_usize {
        let y_px = cell_h_px * j as f32;
        let y = rect.top() + y_px * scale_y;
        painter.line_segment([Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)], stroke);
    }
}

fn shift_rgba_in_place(rgba: &mut [u8], w: usize, h: usize, dx: i32, dy: i32) {
    // Shifts the entire image content by (dx, dy) pixels.
    // Newly uncovered pixels become transparent.
    if w == 0 || h == 0 {
        return;
    }
    if rgba.len() != w * h * 4 {
        return;
    }

    let mut out = vec![0u8; rgba.len()];

    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let src_x = x - dx;
            let src_y = y - dy;
            if src_x < 0 || src_y < 0 || src_x >= w as i32 || src_y >= h as i32 {
                continue;
            }

            let dst_i = ((y as usize * w + x as usize) * 4) as usize;
            let src_i = ((src_y as usize * w + src_x as usize) * 4) as usize;
            out[dst_i..dst_i + 4].copy_from_slice(&rgba[src_i..src_i + 4]);
        }
    }

    rgba.copy_from_slice(&out);
}
