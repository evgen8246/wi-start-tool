use std::collections::HashSet;

use eframe::egui;

use crate::core::{
    apply_installer_plan, apply_plan, build_installer_plan, build_plan,
    format_installer_plan_human, format_log_human, format_plan_human, format_scan_human,
    irreversible_items, rollback_log, run_scan, Catalog, Confirmations, InstallerRequest, Plan,
    RunLog, RunStorage, ScanResult,
};
use crate::platform::windows::installer::{
    interpret_exit_code, request_system_reboot, resolve_silent_args, WindowsInstallerBackend,
};
use crate::platform::windows::WindowsProbe;
use crate::storage::{load_embedded_catalog, FileStorage};

pub fn run() -> Result<(), String> {
    let run_with = |renderer: eframe::Renderer| {
        let options = eframe::NativeOptions {
            renderer,
            viewport: egui::ViewportBuilder::default()
                .with_title("wi-start-tool (v1)")
                .with_inner_size([720.0, 520.0]),
            ..Default::default()
        };
        eframe::run_native(
            "wi-start-tool",
            options,
            Box::new(|_cc| Ok(Box::new(AppState::new()))),
        )
    };

    if let Err(wgpu_err) = run_with(eframe::Renderer::Wgpu) {
        if let Err(glow_err) = run_with(eframe::Renderer::Glow) {
            return Err(format!(
                "failed to launch GUI (wgpu: {wgpu_err}; glow fallback: {glow_err})"
            ));
        }
    }
    Ok(())
}

struct AppState {
    catalog: Option<Catalog>,
    storage: Option<FileStorage>,
    scan: Option<ScanResult>,
    summary: String,
    json: Option<String>,
    selected: HashSet<String>,
    plan: Option<Plan>,
    plan_confirmed: bool,
    irreversible_confirmed: bool,
    last_log: Option<RunLog>,
    rollback_confirmed: bool,
    log_text: String,
    interrupted_count: usize,
    installer_path_input: String,
    installer_args_input: String,
    installer_defer_reboot: bool,
    installer_requests: Vec<InstallerRequest>,
    installer_plan: Option<(Plan, Vec<(String, String)>)>,
    installer_confirmed: bool,
    reboot_recommended: bool,
    reboot_confirmed: bool,
    status: String,
}

impl AppState {
    fn new() -> Self {
        let storage = FileStorage::default_user_storage().ok();
        let mut app = Self {
            catalog: None,
            storage,
            scan: None,
            summary: String::new(),
            json: None,
            selected: HashSet::new(),
            plan: None,
            plan_confirmed: false,
            irreversible_confirmed: false,
            last_log: None,
            rollback_confirmed: false,
            log_text: String::new(),
            interrupted_count: 0,
            installer_path_input: String::new(),
            installer_args_input: String::new(),
            installer_defer_reboot: false,
            installer_requests: Vec::new(),
            installer_plan: None,
            installer_confirmed: false,
            reboot_recommended: false,
            reboot_confirmed: false,
            status: String::new(),
        };
        app.refresh();
        app
    }

    fn refresh(&mut self) {
        let catalog = match load_embedded_catalog() {
            Ok(c) => c,
            Err(err) => {
                self.summary = format!("error: {err}");
                self.json = None;
                self.status = "Ошибка загрузки каталога.".to_string();
                return;
            }
        };
        match run_scan(&WindowsProbe, &catalog) {
            Ok(scan) => {
                self.summary = format_scan_human(&scan);
                self.json = serde_json::to_string_pretty(&scan).ok();
                self.scan = Some(scan);
                self.catalog = Some(catalog);
                self.plan = None;
                self.plan_confirmed = false;
                self.irreversible_confirmed = false;
                if let Some(storage) = &self.storage {
                    self.interrupted_count = storage
                        .find_interrupted_logs()
                        .map(|v| v.len())
                        .unwrap_or(0);
                    self.last_log = storage.latest_applied_log().ok().flatten();
                    self.rollback_confirmed = false;
                }
                self.status = "Сканирование выполнено (только чтение).".to_string();
            }
            Err(err) => {
                self.summary = format!("error: {err}");
                self.json = None;
                self.status = "Ошибка сканирования.".to_string();
            }
        }
    }

    fn make_plan(&mut self) {
        let Some(catalog) = &self.catalog else {
            return;
        };
        let ids: Vec<String> = self.selected.iter().cloned().collect();
        match build_plan(&WindowsProbe, catalog, &ids) {
            Ok(plan) => {
                if let Some(storage) = &self.storage {
                    let _ = storage.save_plan(&plan);
                }
                self.plan = Some(plan);
                self.plan_confirmed = false;
                self.irreversible_confirmed = false;
                self.status = "План построен. Подтвердите выполнение.".to_string();
            }
            Err(err) => {
                self.status = format!("Ошибка плана: {err}");
            }
        }
    }

    fn execute_plan(&mut self) {
        let (Some(catalog), Some(storage), Some(plan)) =
            (&self.catalog, &self.storage, &self.plan)
        else {
            self.status = "Хранилище или план недоступны.".to_string();
            return;
        };
        match apply_plan(
            &WindowsProbe,
            storage,
            catalog,
            plan,
            Confirmations {
                plan_confirmed: self.plan_confirmed,
                irreversible_confirmed: self.irreversible_confirmed,
            },
        ) {
            Ok(log) => {
                self.log_text = format_log_human(&log);
                self.last_log = self.storage.as_ref().and_then(|s| s.latest_applied_log().ok().flatten());
                self.rollback_confirmed = false;
                self.plan = None;
                self.plan_confirmed = false;
                self.irreversible_confirmed = false;
                self.status = "Применение завершено.".to_string();
            }
            Err(err) => {
                self.status = format!("Ошибка применения: {err}");
            }
        }
    }

    fn rollback_last(&mut self) {
        let (Some(catalog), Some(storage), Some(source)) =
            (&self.catalog, &self.storage, &self.last_log)
        else {
            self.status = "Нет журнала для отката.".to_string();
            return;
        };
        match rollback_log(&WindowsProbe, storage, catalog, source, false) {
            Ok(log) => {
                self.log_text = format_log_human(&log);
                self.rollback_confirmed = false;
                self.status = "Откат завершён.".to_string();
            }
            Err(err) => {
                self.status = format!("Ошибка отката: {err}");
            }
        }
    }

    fn build_queue_plan(&mut self) {
        let Some(scan) = &self.scan else {
            self.status = "Сначала выполните сканирование.".to_string();
            return;
        };
        match build_installer_plan(
            &WindowsInstallerBackend,
            &scan.system,
            &self.installer_requests,
            |p, args| resolve_silent_args(p, args).map(|(_, a)| a),
        ) {
            Ok(pair) => {
                self.installer_plan = Some(pair);
                self.installer_confirmed = false;
                self.status = "Очередь установки подготовлена. Подтвердите запуск.".to_string();
            }
            Err(err) => {
                self.status = format!("Ошибка очереди установки: {err}");
            }
        }
    }

    fn run_queue_plan(&mut self) {
        let (Some(scan), Some(storage), Some((plan, _))) =
            (&self.scan, &self.storage, &self.installer_plan)
        else {
            self.status = "Нет подготовленной очереди установки.".to_string();
            return;
        };
        match apply_installer_plan(
            &WindowsInstallerBackend,
            storage,
            &scan.system,
            plan,
            self.installer_confirmed,
            interpret_exit_code,
        ) {
            Ok((log, reboot_needed)) => {
                self.log_text = format_log_human(&log);
                self.installer_plan = None;
                self.installer_confirmed = false;
                self.reboot_recommended = reboot_needed;
                self.reboot_confirmed = false;
                self.status = if reboot_needed {
                    "Установка завершена. Требуется перезагрузка.".to_string()
                } else {
                    "Установка завершена.".to_string()
                };
            }
            Err(err) => {
                self.status = format!("Ошибка установки: {err}");
            }
        }
    }
}

impl eframe::App for AppState {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("wi-start-tool — v1");
            ui.add_space(4.0);

            if self.interrupted_count > 0 {
                ui.colored_label(
                    egui::Color32::YELLOW,
                    format!(
                        "Обнаружены незавершённые запуски: {}. Повторите сканирование и проверьте состояние.",
                        self.interrupted_count
                    ),
                );
            }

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
                if ui
                    .add_enabled(!self.selected.is_empty(), egui::Button::new("Построить план"))
                    .clicked()
                {
                    self.make_plan();
                }
                if ui
                    .add_enabled(
                        self.last_log.is_some() && self.rollback_confirmed,
                        egui::Button::new("Откатить последний запуск"),
                    )
                    .clicked()
                {
                    self.rollback_last();
                }
            });
            if self.last_log.is_some() {
                ui.checkbox(
                    &mut self.rollback_confirmed,
                    "Подтверждаю откат обратимых настроек из последнего запуска",
                );
            }

            ui.label(&self.status);
            ui.separator();

            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add(
                    egui::Label::new(egui::RichText::new(&self.summary).monospace())
                        .selectable(true),
                );

                if let (Some(catalog), Some(scan)) = (&self.catalog, &self.scan) {
                    ui.add_space(8.0);
                    ui.strong("Выбор действий (вручную):");
                    for action in &catalog.actions {
                        let scan_item = scan.actions.iter().find(|s| s.action_id == action.id);
                        let applicable = scan_item.is_some_and(|s| s.applicable);
                        let mut checked = self.selected.contains(&action.id);
                        let label = format!("{} ({})", action.title, action.id);
                        if ui
                            .add_enabled(applicable, egui::Checkbox::new(&mut checked, label))
                            .changed()
                        {
                            if checked {
                                self.selected.insert(action.id.clone());
                            } else {
                                self.selected.remove(&action.id);
                            }
                        }
                    }
                }

                if let Some(plan) = &self.plan {
                    ui.add_space(8.0);
                    ui.separator();
                    ui.strong("Подтверждение плана:");
                    ui.add(
                        egui::Label::new(egui::RichText::new(format_plan_human(plan)).monospace())
                            .selectable(true),
                    );
                    ui.checkbox(&mut self.plan_confirmed, "Подтверждаю выполнение плана");
                    let irrev = irreversible_items(plan);
                    let has_irrev = !irrev.is_empty();
                    if has_irrev {
                        ui.colored_label(
                            egui::Color32::YELLOW,
                            "Необратимые операции в плане:",
                        );
                        for item in &irrev {
                            ui.label(format!("  - {} ({:?})", item.action_id, item.reversibility));
                        }
                        ui.checkbox(
                            &mut self.irreversible_confirmed,
                            "Подтверждаю выполнение всех необратимых операций",
                        );
                    }
                    let can_apply =
                        self.plan_confirmed && (!has_irrev || self.irreversible_confirmed);
                    if ui
                        .add_enabled(can_apply, egui::Button::new("Применить план"))
                        .clicked()
                    {
                        self.execute_plan();
                    }
                }

                ui.add_space(8.0);
                ui.separator();
                ui.strong("Пакетная тихая установка (MSI / EXE):");
                ui.horizontal(|ui| {
                    ui.label("Файл:");
                    ui.text_edit_singleline(&mut self.installer_path_input);
                });
                ui.horizontal(|ui| {
                    ui.label("Аргументы EXE:");
                    ui.text_edit_singleline(&mut self.installer_args_input);
                    ui.checkbox(&mut self.installer_defer_reboot, "Отложить при перезагрузке");
                });
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !self.installer_path_input.trim().is_empty(),
                            egui::Button::new("Добавить пакет"),
                        )
                        .clicked()
                    {
                        let args: Vec<String> = self
                            .installer_args_input
                            .split_whitespace()
                            .map(String::from)
                            .collect();
                        self.installer_requests.push(InstallerRequest {
                            path: self.installer_path_input.trim().to_string(),
                            args,
                            requires_reboot_before: self.installer_defer_reboot,
                        });
                        self.installer_path_input.clear();
                        self.installer_args_input.clear();
                        self.installer_defer_reboot = false;
                    }
                    if ui
                        .add_enabled(
                            !self.installer_requests.is_empty(),
                            egui::Button::new("Построить очередь"),
                        )
                        .clicked()
                    {
                        self.build_queue_plan();
                    }
                });
                if let Some((plan, skipped)) = &self.installer_plan {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(format_installer_plan_human(plan, skipped))
                                .monospace(),
                        )
                        .selectable(true),
                    );
                    if !plan.items.is_empty() {
                        ui.checkbox(
                            &mut self.installer_confirmed,
                            "Подтверждаю запуск очереди установки",
                        );
                        if ui
                            .add_enabled(
                                self.installer_confirmed,
                                egui::Button::new("Запустить очередь"),
                            )
                            .clicked()
                        {
                            self.run_queue_plan();
                        }
                    }
                }

                if self.reboot_recommended {
                    ui.add_space(6.0);
                    ui.colored_label(
                        egui::Color32::YELLOW,
                        "Для завершения установки требуется перезагрузка системы.",
                    );
                    ui.checkbox(&mut self.reboot_confirmed, "Подтверждаю перезагрузку сейчас");
                    if ui
                        .add_enabled(self.reboot_confirmed, egui::Button::new("Перезагрузить сейчас"))
                        .clicked()
                    {
                        if let Err(err) = request_system_reboot() {
                            self.status = format!("Ошибка перезагрузки: {err}");
                        }
                    }
                }

                if !self.log_text.is_empty() {
                    ui.add_space(8.0);
                    ui.separator();
                    ui.strong("Журнал последнего действия:");
                    ui.add(
                        egui::Label::new(egui::RichText::new(&self.log_text).monospace())
                            .selectable(true),
                    );
                }
            });
        });
    }
}
