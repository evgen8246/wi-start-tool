use eframe::egui;

use crate::core::{format_scan_human, run_scan};
use crate::platform::windows::WindowsProbe;
use crate::storage::load_embedded_catalog;

pub fn run() -> Result<(), String> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("wi-start-tool (v1 prototype)")
            .with_inner_size([640.0, 400.0]),
        ..Default::default()
    };

    eframe::run_native(
        "wi-start-tool",
        options,
        Box::new(|_cc| Ok(Box::new(ScanApp::new()))),
    )
    .map_err(|e| format!("failed to launch GUI: {e}"))
}

struct ScanApp {
    summary: String,
    json: Option<String>,
    status: String,
}

impl ScanApp {
    fn new() -> Self {
        let mut app = Self {
            summary: String::new(),
            json: None,
            status: String::new(),
        };
        app.refresh();
        app
    }

    fn refresh(&mut self) {
        let res = load_embedded_catalog().and_then(|catalog| run_scan(&WindowsProbe, &catalog));
        match res {
            Ok(scan) => {
                self.summary = format_scan_human(&scan);
                self.json = serde_json::to_string_pretty(&scan).ok();
                self.status = "Сканирование выполнено (только чтение).".to_string();
            }
            Err(err) => {
                self.summary = format!("error: {err}");
                self.json = None;
                self.status = "Ошибка сканирования.".to_string();
            }
        }
    }
}

impl eframe::App for ScanApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("wi-start-tool — сканирование системы");
            ui.add_space(6.0);

            ui.horizontal(|ui| {
                if ui.button("Повторить сканирование").clicked() {
                    self.refresh();
                }
                if ui
                    .add_enabled(self.json.is_some(), egui::Button::new("Копировать JSON"))
                    .clicked()
                {
                    if let Some(json) = &self.json {
                        ui.ctx().copy_text(json.clone());
                        self.status = "JSON скопирован в буфер обмена.".to_string();
                    }
                }
            });

            ui.add_space(4.0);
            ui.label(&self.status);
            ui.separator();

            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add(
                    egui::Label::new(egui::RichText::new(&self.summary).monospace())
                        .selectable(true),
                );
            });
        });
    }
}
