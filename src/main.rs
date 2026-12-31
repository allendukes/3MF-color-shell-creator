// Don't open a console window behind the app on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod convert;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

use convert::{Converted, file_name};
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, RichText, Sense, Stroke, StrokeKind, vec2};

const DEFAULT_WIDTH: f64 = 0.65;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([460.0, 520.0])
            .with_min_inner_size([380.0, 400.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    // On Windows, files dropped onto the .exe icon arrive as arguments.
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();

    eframe::run_native(
        "Color Shell",
        options,
        Box::new(|cc| {
            let mut app = App::new();
            app.start(args, &cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )
}

/// One finished file: its name, the depth used, and how it went.
struct Row {
    name: String,
    width: f64,
    result: Result<Converted, String>,
}

struct App {
    width: f64,
    pending: usize,
    rows: Vec<Row>,
    notice: Option<String>,
    tx: Sender<Row>,
    rx: Receiver<Row>,
}

impl App {
    fn new() -> Self {
        let (tx, rx) = channel();
        Self { width: DEFAULT_WIDTH, pending: 0, rows: Vec::new(), notice: None, tx, rx }
    }

    /// Convert files on a background thread so the window stays responsive.
    fn start(&mut self, paths: Vec<PathBuf>, ctx: &egui::Context) {
        if paths.is_empty() {
            return;
        }
        let files = convert::expand(&paths);
        self.notice = files.is_empty().then(|| "No .3mf projects in that folder.".to_owned());
        self.pending += files.len();

        let (tx, ctx, width) = (self.tx.clone(), ctx.clone(), self.width);
        thread::spawn(move || {
            for file in files {
                let result = convert::convert(&file, width);
                let _ = tx.send(Row { name: file_name(&file), width, result });
                ctx.request_repaint();
            }
        });
    }

    fn show(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        while let Ok(row) = self.rx.try_recv() {
            self.pending -= 1;
            self.rows.insert(0, row);
        }
        let dropped: Vec<PathBuf> =
            ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        self.start(dropped, &ctx);

        ui.horizontal(|ui| {
            let label = ui.label("Color depth");
            ui.add(
                egui::DragValue::new(&mut self.width)
                    .range(0.0..=20.0)
                    .speed(0.01)
                    .max_decimals(2)
                    .suffix(" mm"),
            )
            .labelled_by(label.id)
            .on_hover_text("Drag, or click to type. 0 turns the limit off.");
            if self.width != DEFAULT_WIDTH && ui.button("Reset").clicked() {
                self.width = DEFAULT_WIDTH;
            }
        });
        ui.add_space(8.0);

        if self.drop_zone(ui).clicked() {
            let picked = rfd::FileDialog::new().add_filter("3MF project", &["3mf"]).pick_files();
            self.start(picked.unwrap_or_default(), &ctx);
        }
        ui.add_space(8.0);

        if let Some(notice) = &self.notice {
            ui.label(notice);
        }
        if self.pending > 0 {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(format!("Converting {}...", self.pending));
            });
        }
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for row in &self.rows {
                show_row(ui, row);
            }
        });
    }

    fn drop_zone(&self, ui: &mut egui::Ui) -> egui::Response {
        let hovering = ui.input(|i| !i.raw.hovered_files.is_empty());
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), 170.0), Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, "Choose .3mf files")
        });

        let visuals = ui.visuals();
        let active = hovering || response.hovered() || response.has_focus();
        let line = if active { visuals.selection.stroke.color } else { visuals.weak_text_color() };
        let fill = if hovering { visuals.selection.bg_fill.gamma_multiply(0.4) } else { visuals.faint_bg_color };
        let painter = ui.painter();
        painter.rect(rect, CornerRadius::same(10), fill, Stroke::new(1.5, line), StrokeKind::Inside);
        painter.text(
            rect.center() - vec2(0.0, 12.0),
            Align2::CENTER_CENTER,
            if hovering { "Release to convert" } else { "Drop .3mf projects here" },
            FontId::proportional(20.0),
            visuals.strong_text_color(),
        );
        painter.text(
            rect.center() + vec2(0.0, 16.0),
            Align2::CENTER_CENTER,
            "or click to choose files",
            FontId::proportional(14.0),
            visuals.text_color(),
        );
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| self.show(ui));
    }
}

fn show_row(ui: &mut egui::Ui, row: &Row) {
    ui.separator();
    let dark = ui.visuals().dark_mode;
    let pick = |on_dark, on_light| if dark { on_dark } else { on_light };
    match &row.result {
        Ok(done) => {
            let green = pick(Color32::from_rgb(110, 210, 130), Color32::from_rgb(20, 115, 50));
            ui.label(RichText::new(format!("Saved {}", file_name(&done.output))).strong().color(green));
            let old = done.old.as_deref().unwrap_or("not set");
            ui.label(format!("Color depth: changed from {old} to {} mm", row.width));
            if done.object_override {
                let amber = pick(Color32::from_rgb(240, 190, 90), Color32::from_rgb(140, 85, 0));
                ui.colored_label(amber, "An object in this project has its own color depth, which may override this.");
            }
            ui.horizontal(|ui| {
                if ui.button("Open in slicer").clicked() {
                    open(&done.output);
                }
                if ui.button("Show in folder").clicked() {
                    reveal(&done.output);
                }
            });
        }
        Err(message) => {
            let red = pick(Color32::from_rgb(255, 130, 120), Color32::from_rgb(180, 30, 25));
            ui.label(RichText::new(&row.name).strong().color(red));
            ui.label(message);
        }
    }
}

/// Open with the default app for .3mf files.
fn open(path: &Path) {
    #[cfg(target_os = "macos")]
    let _ = Command::new("open").arg(path).spawn();
    #[cfg(target_os = "windows")]
    let _ = Command::new("explorer").arg(path).spawn();
    #[cfg(target_os = "linux")]
    let _ = Command::new("xdg-open").arg(path).spawn();
}

/// Show the file in Finder or File Explorer.
fn reveal(path: &Path) {
    #[cfg(target_os = "macos")]
    let _ = Command::new("open").arg("-R").arg(path).spawn();
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        // Explorer needs the quotes around the path only, not the whole argument.
        let _ = Command::new("explorer").raw_arg(format!("/select,\"{}\"", path.display())).spawn();
    }
    #[cfg(target_os = "linux")]
    let _ = Command::new("xdg-open").arg(path.parent().unwrap_or(path)).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[derive(Debug)]
    struct FakeDrop(PathBuf);
    impl egui::DroppedFile for FakeDrop {
        fn path(&self) -> &Path {
            &self.0
        }
        fn bytes(&self) -> Result<Vec<u8>, String> {
            Err("unused".into())
        }
    }

    #[test]
    fn dropping_a_file_on_the_window_converts_it() {
        let ctx = egui::Context::default();
        let mut app = App::new();
        let mut input = egui::RawInput::default();
        input.dropped_files.push(Arc::new(FakeDrop("missing.3mf".into())));
        ctx.run_ui(input, |ui| app.show(ui)).textures_delta.clear();
        for _ in 0..100 {
            thread::sleep(std::time::Duration::from_millis(10));
            ctx.run_ui(egui::RawInput::default(), |ui| app.show(ui)).textures_delta.clear();
            if app.pending == 0 {
                break;
            }
        }
        assert_eq!(app.rows.len(), 1);
        assert_eq!(app.rows[0].name, "missing.3mf");
        assert!(app.rows[0].result.is_err());
    }
}
