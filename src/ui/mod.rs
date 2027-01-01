use std::collections::HashSet;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Stroke, Vec2};

use crate::core::{
    apply_driver_plan_with_progress, apply_installer_plan, apply_plan, build_driver_plan,
    build_installer_plan, build_manual_driver_plan, build_plan,
    format_installer_plan_human, format_log_human, format_plan_human, format_scan_human,
    expected_vendor_signer, irreversible_items, reboot_behavior_label, rollback_log, run_scan,
    update_contains_firmware,
    Action, ActionCategory, Catalog, Confirmations, DriverLog, DriverPlan, DriverQueueStorage, DriverUpdate,
    detect_device_vendor, detect_driver_vendor, official_support_page, DriverPackageDescriptor,
    DriverQueueProgress,
    DriverVendor, HardwareReport, InstallerRequest,
    Plan, RunLog, RunStorage, ScanResult, SystemProbe,
    UpdateIdentity, WuaSearchResult,
};
use crate::platform::windows::hardware::probe_hardware;
use crate::platform::windows::installer::{
    detect_exe_framework, interpret_exit_code, request_system_reboot, resolve_silent_args,
    WindowsInstallerBackend,
};
use crate::platform::windows::wua::{WindowsDriverQueueBackend, WindowsUpdateBackend};
use crate::platform::windows::driver_security::WindowsDriverSecurity;
use crate::platform::windows::WindowsProbe;
use crate::storage::{load_embedded_catalog, FileStorage};

pub fn run() -> Result<(), String> {
    // On Windows VMs/Sandbox, Vulkan probing can crash with 0xC0000005 before Rust fallback runs.
    // Default to DX12 + OpenGL unless the user explicitly configured WGPU_BACKEND.
    #[cfg(windows)]
    if std::env::var_os("WGPU_BACKEND").is_none() {
        std::env::set_var("WGPU_BACKEND", "dx12,gl");
    }

    let run_with = |renderer: eframe::Renderer| {
        let options = eframe::NativeOptions {
            renderer,
            viewport: egui::ViewportBuilder::default()
                .with_title("wi-start-tool (v1)")
                .with_inner_size([1080.0, 700.0])
                .with_min_inner_size([820.0, 560.0]),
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    All,
    Privacy,
    Cleanup,
    Apps,
    Hardware,
    Installers,
    Log,
}

#[derive(Clone, Copy)]
struct Palette {
    bg: Color32,
    card: Color32,
    card_muted: Color32,
    border: Color32,
    text: Color32,
    text_muted: Color32,
    chip_bg: Color32,
    chip_active_bg: Color32,
    chip_active_fg: Color32,
    accent_privacy: Color32,
    accent_cleanup: Color32,
    accent_apps: Color32,
    cta_bg: Color32,
    cta_fg: Color32,
    cta_secondary_bg: Color32,
    cta_secondary_fg: Color32,
    warn_bg: Color32,
    warn_fg: Color32,
    ok_bg: Color32,
    ok_fg: Color32,
    dark: bool,
}

enum DriverQueueMessage {
    Progress(DriverQueueProgress),
    Completed(Result<(DriverLog, bool), String>),
}

const LIGHT: Palette = Palette {
    bg: Color32::from_rgb(235, 231, 250),             // soft lavender canvas
    card: Color32::from_rgb(255, 255, 255),           // crisp white card
    card_muted: Color32::from_rgb(245, 243, 252),     // subtle muted row
    border: Color32::from_rgb(220, 214, 240),
    text: Color32::from_rgb(31, 22, 56),              // deep plum ink
    text_muted: Color32::from_rgb(104, 96, 130),
    chip_bg: Color32::from_rgb(255, 255, 255),
    chip_active_bg: Color32::from_rgb(39, 23, 70),    // deep plum active pill
    chip_active_fg: Color32::WHITE,
    accent_privacy: Color32::from_rgb(184, 206, 255), // soft periwinkle
    accent_cleanup: Color32::from_rgb(249, 174, 128), // warm peach
    accent_apps: Color32::from_rgb(156, 218, 220),    // pastel aqua
    cta_bg: Color32::from_rgb(245, 164, 98),          // warm orange button
    cta_fg: Color32::from_rgb(31, 22, 56),
    cta_secondary_bg: Color32::from_rgb(39, 23, 70),  // deep plum button
    cta_secondary_fg: Color32::WHITE,
    warn_bg: Color32::from_rgb(255, 239, 214),
    warn_fg: Color32::from_rgb(138, 72, 12),
    ok_bg: Color32::from_rgb(222, 245, 231),
    ok_fg: Color32::from_rgb(24, 102, 58),
    dark: false,
};

const DARK: Palette = Palette {
    bg: Color32::from_rgb(14, 38, 39),                // deep forest teal canvas
    card: Color32::from_rgb(22, 54, 56),              // elevated teal card
    card_muted: Color32::from_rgb(18, 45, 47),
    border: Color32::from_rgb(42, 82, 84),
    text: Color32::from_rgb(240, 244, 241),
    text_muted: Color32::from_rgb(156, 184, 182),
    chip_bg: Color32::from_rgb(24, 59, 61),
    chip_active_bg: Color32::from_rgb(246, 239, 226), // warm cream active pill
    chip_active_fg: Color32::from_rgb(14, 38, 39),
    accent_privacy: Color32::from_rgb(196, 181, 248), // soft lavender card
    accent_cleanup: Color32::from_rgb(248, 176, 136), // warm peach card
    accent_apps: Color32::from_rgb(172, 218, 224),    // soft teal card
    cta_bg: Color32::from_rgb(248, 176, 136),
    cta_fg: Color32::from_rgb(14, 38, 39),
    cta_secondary_bg: Color32::from_rgb(246, 239, 226),
    cta_secondary_fg: Color32::from_rgb(14, 38, 39),
    warn_bg: Color32::from_rgb(74, 50, 24),
    warn_fg: Color32::from_rgb(252, 212, 148),
    ok_bg: Color32::from_rgb(24, 72, 58),
    ok_fg: Color32::from_rgb(158, 236, 194),
    dark: true,
};

struct AppState {
    dark_mode: bool,
    tab: Tab,
    search: String,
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
    review_rx: Option<Receiver<Result<Vec<String>, String>>>,
    reboot_review: Vec<String>,
    interrupted_count: usize,
    interrupted_driver_logs: Vec<DriverLog>,
    installer_path_input: String,
    installer_args_input: String,
    installer_defer_reboot: bool,
    installer_requests: Vec<InstallerRequest>,
    installer_plan: Option<(Plan, Vec<(String, String)>)>,
    installer_confirmed: bool,
    installer_receiver: Option<Receiver<Result<(RunLog, bool), String>>>,
    reboot_recommended: bool,
    reboot_confirmed: bool,
    hardware: Option<HardwareReport>,
    hardware_json: Option<String>,
    hardware_error: Option<String>,
    driver_search: Option<WuaSearchResult>,
    driver_search_error: Option<String>,
    driver_search_receiver: Option<Receiver<Result<WuaSearchResult, String>>>,
    driver_search_in_progress: bool,
    selected_driver_updates: Vec<(String, u32)>,
    driver_plan: Option<DriverPlan>,
    driver_plan_confirmed: bool,
    downloaded_intel: Option<(String, String)>,
    download_rx: Option<Receiver<(String, Result<String,String>)>>,
    manual_driver_path_input: String,
    manual_driver_target: Option<String>,
    driver_queue_receiver: Option<Receiver<DriverQueueMessage>>,
    driver_queue_in_progress: bool,
    status: String,
}

impl AppState {
    fn new() -> Self {
        let storage = FileStorage::default_user_storage().ok();
        let mut app = Self::initial(storage);
        app.refresh();
        if let Some(storage) = &app.storage {
            match storage.pending_reboots() {
                Ok(logs) if !logs.is_empty() => {
                    let storage = storage.clone();
                    let (tx, rx) = std::sync::mpsc::channel();
                    app.review_rx = Some(rx);
                    std::thread::spawn(move || {
                        let _ = tx.send(probe_hardware().and_then(|report| recovery::review(&storage, &report)));
                    });
                }
                Err(e) => app.reboot_review.push(e),
                _ => {}
            }
        }
        app
    }

    fn initial(storage: Option<FileStorage>) -> Self {
        Self {
            dark_mode: false,
            tab: Tab::All,
            search: String::new(),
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
            review_rx: None,
            reboot_review: Vec::new(),
            interrupted_count: 0,
            interrupted_driver_logs: Vec::new(),
            installer_path_input: String::new(),
            installer_args_input: String::new(),
            installer_defer_reboot: false,
            installer_requests: Vec::new(),
            installer_plan: None,
            installer_confirmed: false,
            installer_receiver: None,
            reboot_recommended: false,
            reboot_confirmed: false,
            hardware: None,
            hardware_json: None,
            hardware_error: None,
            driver_search: None,
            driver_search_error: None,
            driver_search_receiver: None,
            driver_search_in_progress: false,
            selected_driver_updates: Vec::new(),
            driver_plan: None,
            driver_plan_confirmed: false,
            downloaded_intel: None,
            download_rx: None,
            manual_driver_path_input: String::new(),
            manual_driver_target: None,
            driver_queue_receiver: None,
            driver_queue_in_progress: false,
            status: String::new(),
        }
    }

    fn palette(&self) -> Palette {
        if self.dark_mode {
            DARK
        } else {
            LIGHT
        }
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
                    self.interrupted_driver_logs = storage
                        .find_interrupted_driver_logs()
                        .unwrap_or_default();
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
                self.last_log = self
                    .storage
                    .as_ref()
                    .and_then(|s| s.latest_applied_log().ok().flatten());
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

    fn run_queue_plan(&mut self, ctx: &egui::Context) {
        if self.installer_receiver.is_some() {
            return;
        }
        let (Some(scan), Some(storage), Some((plan, _))) =
            (&self.scan, &self.storage, &self.installer_plan)
        else {
            self.status = "Нет подготовленной очереди установки.".to_string();
            return;
        };
        let (storage, system, plan, confirmed) = (
            storage.clone(),
            scan.system.clone(),
            plan.clone(),
            self.installer_confirmed,
        );
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = apply_installer_plan(
                &WindowsInstallerBackend,
                &storage,
                &system,
                &plan,
                confirmed,
                interpret_exit_code,
            );
            let _ = sender.send(result);
        });
        self.installer_receiver = Some(receiver);
        self.installer_plan = None;
        self.installer_confirmed = false;
        self.status = "Очередь установки выполняется.".to_string();
        ctx.request_repaint();
    }

    fn poll_installer_queue(&mut self, ctx: &egui::Context) {
        let response = self.installer_receiver.as_ref().map(Receiver::try_recv);
        match response {
            Some(Err(TryRecvError::Empty)) => ctx.request_repaint_after(Duration::from_millis(200)),
            Some(Err(TryRecvError::Disconnected)) => {
                self.installer_receiver = None;
                self.status = "Очередь прервана. Проверьте журнал перед повторным запуском.".into();
            }
            Some(Ok(result)) => {
                self.installer_receiver = None;
                match result {
                    Ok((log, reboot_needed)) => {
                        self.log_text = format_log_human(&log);
                        self.reboot_recommended = reboot_needed;
                        self.reboot_confirmed = false;
                        let incomplete = log.operations.iter().any(|op| {
                            op.status != crate::core::OperationStatus::Applied
                        });
                        self.status = if incomplete {
                            "Очередь завершена с пропусками или ошибками. Проверьте журнал.".into()
                        } else if reboot_needed {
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
            None => {}
        }
    }

    fn check_hardware(&mut self) {
        match probe_hardware() {
            Ok(report) => {
                self.hardware_json = serde_json::to_string_pretty(&report).ok();
                if let Some(storage) = &self.storage {
                    self.review_rx = None;
                    self.reboot_review = recovery::review(storage, &report).unwrap_or_else(|e| vec![e]);
                }
                self.hardware = Some(report);
                self.hardware_error = None;
                self.driver_plan = None;
                self.driver_plan_confirmed = false;
                self.status = "Проверка комплектующих и драйверов выполнена (только чтение).".to_string();
            }
            Err(err) => {
                self.hardware_error = Some(err.clone());
                self.status = format!("Ошибка проверки железа: {err}");
            }
        }
    }

    fn start_driver_search(&mut self, ctx: &egui::Context) {
        if self.driver_search_in_progress {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(WindowsUpdateBackend.search_driver_updates());
        });
        self.driver_search = None;
        self.driver_search_error = None;
        self.selected_driver_updates.clear();
        self.driver_plan = None;
        self.driver_plan_confirmed = false;
        self.driver_search_receiver = Some(receiver);
        self.driver_search_in_progress = true;
        self.status = "Идёт read-only поиск драйверов в Windows Update.".to_string();
        ctx.request_repaint();
    }

    fn poll_driver_search(&mut self, ctx: &egui::Context) {
        let response = self
            .driver_search_receiver
            .as_ref()
            .map(Receiver::try_recv);
        match response {
            Some(Ok(Ok(result))) => {
                self.driver_search = Some(result);
                self.driver_search_receiver = None;
                self.driver_search_in_progress = false;
                let count = self
                    .driver_search
                    .as_ref()
                    .map(|result| result.updates.len())
                    .unwrap_or(0);
                self.status = format!("Windows Update завершил поиск. Предложений: {count}.");
            }
            Some(Ok(Err(error))) => {
                self.driver_search_error = Some(error.clone());
                self.driver_search_receiver = None;
                self.driver_search_in_progress = false;
                self.status = format!("Ошибка поиска Windows Update: {error}");
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.driver_search_error = Some("Фоновый поиск завершился без результата.".to_string());
                self.driver_search_receiver = None;
                self.driver_search_in_progress = false;
            }
            Some(Err(TryRecvError::Empty)) => {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            None => {}
        }
    }

    fn create_driver_plan(&mut self) {
        let Some(search) = self.driver_search.as_ref() else {
            return;
        };
        let Some(hardware) = self.hardware.as_ref() else {
            self.status = "Сначала обновите инвентаризацию устройств.".to_string();
            return;
        };
        let Some(storage) = self.storage.as_ref() else {
            self.status = "Не удалось открыть хранилище планов драйверов.".to_string();
            return;
        };
        let system = match WindowsProbe.detect_system() {
            Ok(system) => system,
            Err(error) => {
                self.status = format!("Не удалось обновить сведения о системе: {error}");
                return;
            }
        };
        let selected: Vec<_> = self
            .selected_driver_updates
            .iter()
            .map(|(update_id, revision)| UpdateIdentity {
                update_id: update_id.clone(),
                revision: *revision,
            })
            .collect();
        match build_driver_plan(&system, &hardware.devices, search, &selected) {
            Ok(plan) => match storage.save_driver_plan(&plan) {
                Ok(()) => {
                    self.driver_plan = Some(plan);
                    self.driver_plan_confirmed = false;
                    self.status = "План драйверов сохранён. Проверьте состав и подтвердите его.".to_string();
                }
                Err(error) => {
                    self.driver_plan = None;
                    self.driver_plan_confirmed = false;
                    self.status = format!("Не удалось сохранить план драйверов: {error}");
                }
            },
            Err(error) => {
                self.driver_plan = None;
                self.driver_plan_confirmed = false;
                self.status = format!("План драйверов заблокирован: {error}");
            }
        }
    }

    fn add_manual_driver_package(&mut self) {
        use std::path::Path;
        let Some(hardware) = self.hardware.as_ref() else {
            self.status = "Сначала обновите инвентаризацию устройств.".into();
            return;
        };
        let Some(target_id) = self.manual_driver_target.as_deref() else {
            self.status = "Выберите целевое устройство для ручного пакета.".into();
            return;
        };
        let Some(target) = hardware
            .devices
            .iter()
            .find(|device| device.instance_id.eq_ignore_ascii_case(target_id))
        else {
            self.status = "Выбранное устройство больше не найдено.".into();
            return;
        };
        let Some(vendor) = detect_device_vendor(
            target
                .installed_driver
                .as_ref()
                .map(|driver| driver.provider.as_str()),
            &target.manufacturer,
        ) else {
            self.status = "Для ручного пакета нужен однозначно распознанный AMD, NVIDIA, Intel или Realtek.".into();
            return;
        };
        let path = self.manual_driver_path_input.trim();
        if !Path::new(path)
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
        {
            self.status = "Укажите путь к EXE драйвера.".into();
            return;
        }
        let expected_publisher = expected_vendor_signer(vendor);
        let verified = match WindowsDriverSecurity.verify_signed_package_live(path, expected_publisher) {
            Ok(verified) => verified,
            Err(error) => {
                self.status = format!("Подпись ручного пакета не прошла проверку: {error}");
                return;
            }
        };
        if let Some((id, file)) = &self.downloaded_intel {
            use crate::platform::windows::vendor;
            if file.eq_ignore_ascii_case(path) && (id != target_id || !vendor::supported(target)
                || verified.sha256 != vendor::HASH) {
                self.status = "Устройство или файл Intel изменились. Повторите выбор.".into();
                return;
            }
        }
        let args = match resolve_silent_args(Path::new(path), &[]) {
            Ok((_, args)) => args,
            Err(error) => {
                self.status = format!("Нет безопасного тихого режима для этого EXE: {error}");
                return;
            }
        };
        let package = DriverPackageDescriptor {
            path: path.to_string(),
            expected_publisher: expected_publisher.to_string(),
            sha256: verified.sha256,
            args,
        };
        let system = match WindowsProbe.detect_system() {
            Ok(system) => system,
            Err(error) => {
                self.status = format!("Не удалось проверить систему: {error}");
                return;
            }
        };
        let mut manual_plan = match build_manual_driver_plan(
            &system,
            &hardware.devices,
            target_id,
            package,
        ) {
            Ok(plan) => plan,
            Err(error) => {
                self.status = format!("Ручной пакет отклонён: {error}");
                return;
            }
        };
        if let Some(mut existing) = self.driver_plan.take() {
            if existing.target_build != manual_plan.target_build
                || existing.target_user_sid != manual_plan.target_user_sid
                || existing.items.iter().any(|item| {
                    item.targets.iter().any(|device| {
                        device.instance_id.eq_ignore_ascii_case(target_id)
                    })
                })
            {
                self.driver_plan = Some(existing);
                self.status = "Ручной пакет конфликтует с текущим планом или целевым устройством.".into();
                return;
            }
            let mut item = manual_plan.items.remove(0);
            item.order = existing.items.len() as u32;
            existing.items.push(item);
            manual_plan = existing;
        }
        let Some(storage) = self.storage.as_ref() else {
            self.status = "Хранилище планов драйверов недоступно.".into();
            return;
        };
        match storage.save_driver_plan(&manual_plan) {
            Ok(()) => {
                self.driver_plan = Some(manual_plan);
                self.driver_plan_confirmed = false;
                self.status = "Подписанный ручной драйвер привязан к устройству. Проверьте и подтвердите весь план.".into();
            }
            Err(error) => {
                self.driver_plan = None;
                self.driver_plan_confirmed = false;
                self.status = format!("Не удалось сохранить ручной план: {error}");
            }
        }
    }

    fn start_driver_queue(&mut self, ctx: &egui::Context) {
        if self.driver_queue_in_progress || !self.driver_plan_confirmed {
            return;
        }
        let (Some(plan), Some(storage)) = (self.driver_plan.clone(), self.storage.clone()) else {
            self.status = "Подтверждённый план или хранилище недоступны.".to_string();
            return;
        };
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = apply_driver_plan_with_progress(
                &WindowsDriverQueueBackend,
                &storage,
                &plan,
                true,
                |progress| {
                    let _ = sender.send(DriverQueueMessage::Progress(progress));
                },
            );
            let _ = sender.send(DriverQueueMessage::Completed(result));
        });
        self.driver_queue_receiver = Some(receiver);
        self.driver_queue_in_progress = true;
        self.status = "Установка драйверов выполняется последовательно. Перезагрузка автоматически не запускается.".to_string();
        ctx.request_repaint();
    }

    fn poll_driver_queue(&mut self, ctx: &egui::Context) {
        let response = self
            .driver_queue_receiver
            .as_ref()
            .map(Receiver::try_recv);
        match response {
            Some(Ok(DriverQueueMessage::Completed(Ok((log, reboot_required))))) => {
                self.log_text = serde_json::to_string_pretty(&log).unwrap_or_default();
                self.driver_queue_receiver = None;
                self.driver_queue_in_progress = false;
                self.driver_plan = None;
                self.driver_plan_confirmed = false;
                self.reboot_recommended |= reboot_required;
                self.reboot_confirmed = false;
                let log_path = self
                    .storage
                    .as_ref()
                    .map(|storage| storage.driver_log_path(&log.plan_id).display().to_string())
                    .unwrap_or_else(|| "путь недоступен".into());
                self.status = if reboot_required {
                    format!("Очередь завершена. Требуется перезагрузка. Журнал: {log_path}")
                } else {
                    format!("Очередь драйверов завершена. Журнал: {log_path}")
                };
            }
            Some(Ok(DriverQueueMessage::Completed(Err(error)))) => {
                self.driver_queue_receiver = None;
                self.driver_queue_in_progress = false;
                self.driver_plan = None;
                self.driver_plan_confirmed = false;
                self.status = format!("Очередь драйверов остановлена: {error}");
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.driver_queue_receiver = None;
                self.driver_queue_in_progress = false;
                self.driver_plan = None;
                self.driver_plan_confirmed = false;
                self.status = "Очередь драйверов завершилась без результата.".into();
            }
            Some(Ok(DriverQueueMessage::Progress(progress))) => {
                self.status = match progress {
                    DriverQueueProgress::ValidatingPlan => "Повторно проверяются план, сборка, SID и устройства.".into(),
                    DriverQueueProgress::VerifyingSources => "Проверяется доверие выбранным источникам.".into(),
                    DriverQueueProgress::CreatingRestorePoint => "Создаётся и проверяется точка восстановления.".into(),
                    DriverQueueProgress::Installing { order, total, title } => format!("Пакет {order}/{total}: загружается, проверяется и устанавливается — {title}"),
                    DriverQueueProgress::SavingJournal => "Сохраняется итоговый журнал драйверов.".into(),
                    DriverQueueProgress::Completed => "Очередь драйверов завершена.".into(),
                };
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            Some(Err(TryRecvError::Empty)) => ctx.request_repaint_after(Duration::from_millis(100)),
            None => {}
        }
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if dropped.is_empty() {
            return;
        }
        let mut added = 0usize;
        let mut manual_driver_added = 0usize;
        let mut ignored = 0usize;
        for file in dropped {
            let path = file.path();
            let ext_ok = path
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("msi") || e.eq_ignore_ascii_case("exe"));
            if !ext_ok {
                ignored += 1;
                continue;
            }
            let path_str = path.to_string_lossy().to_string();
            if self.tab == Tab::Hardware
                && path
                    .extension()
                    .and_then(|extension| extension.to_str())
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
            {
                self.manual_driver_path_input = path_str;
                manual_driver_added += 1;
                continue;
            }
            if self.installer_requests.iter().any(|r| r.path == path_str) {
                continue;
            }
            let auto_args: Vec<String> = if path
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
            {
                detect_exe_framework(path)
                    .map(|fw| fw.silent_args().iter().map(|s| s.to_string()).collect())
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            self.installer_requests.push(InstallerRequest {
                path: path_str,
                args: auto_args,
                requires_reboot_before: false,
            });
            added += 1;
        }
        if added > 0 {
            self.tab = Tab::Installers;
            self.installer_plan = None;
            self.installer_confirmed = false;
            self.status = if ignored > 0 {
                format!("Добавлено установщиков: {added} (пропущено не MSI/EXE: {ignored}).")
            } else {
                format!("Добавлено установщиков: {added}. Укажите аргументы для EXE и постройте очередь.")
            };
        } else if manual_driver_added > 0 {
            self.status = format!("EXE добавлен как кандидат ручного драйвера ({manual_driver_added}). Выберите устройство и проверьте подпись перед добавлением в план.");
        } else if ignored > 0 {
            self.status = format!("Пропущено файлов: {ignored} (поддерживаются только .msi и .exe).");
        }
    }
}

fn apply_visuals(ctx: &egui::Context, p: Palette) {
    let mut visuals = if p.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.panel_fill = p.bg;
    visuals.window_fill = p.card;
    visuals.faint_bg_color = p.card_muted;
    visuals.extreme_bg_color = p.card;
    visuals.override_text_color = Some(p.text);
    visuals.widgets.noninteractive.bg_fill = p.card;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    visuals.widgets.inactive.bg_fill = p.chip_bg;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, p.border);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(10);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(10);
    visuals.widgets.active.corner_radius = CornerRadius::same(10);
    ctx.set_visuals(visuals);
}

fn card_frame(p: Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(16))
        .inner_margin(Margin::same(14))
}

fn pastel_card(fill: Color32) -> egui::Frame {
    egui::Frame::new()
        .fill(fill)
        .corner_radius(CornerRadius::same(16))
        .inner_margin(Margin::same(14))
}

fn pill_button(ui: &mut egui::Ui, label: &str, bg: Color32, fg: Color32, enabled: bool) -> egui::Response {
    let btn = egui::Button::new(RichText::new(label).color(fg).strong())
        .fill(if enabled { bg } else { bg.gamma_multiply(0.45) })
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(18))
        .min_size(Vec2::new(0.0, 32.0));
    ui.add_enabled(enabled, btn)
}

fn chip_button(ui: &mut egui::Ui, p: Palette, label: &str, active: bool) -> egui::Response {
    let (bg, fg, stroke) = if active {
        (p.chip_active_bg, p.chip_active_fg, Stroke::NONE)
    } else {
        (p.chip_bg, p.text, Stroke::new(1.0, p.border))
    };
    let btn = egui::Button::new(RichText::new(label).color(fg).size(12.5).strong())
        .fill(bg)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(16))
        .min_size(Vec2::new(0.0, 28.0));
    ui.add(btn)
}

fn fmt_mb(bytes: u64) -> String {
    let mb = bytes as f64 / (1024.0 * 1024.0);
    if mb >= 1024.0 {
        format!("{:.2} ГБ", mb / 1024.0)
    } else {
        format!("{:.0} МБ", mb)
    }
}

fn category_accent(p: Palette, cat: &ActionCategory) -> (Color32, &'static str) {
    match cat {
        ActionCategory::Privacy => (p.accent_privacy, "P"),
        ActionCategory::Cleanup => (p.accent_cleanup, "C"),
        ActionCategory::AppRemoval => (p.accent_apps, "A"),
        ActionCategory::Installer => (p.accent_cleanup, "I"),
    }
}

impl AppState {
    fn render_top_bar(&mut self, ui: &mut egui::Ui, p: Palette) {
        ui.horizontal(|ui| {
            // App badge tile
            egui::Frame::new()
                .fill(p.accent_cleanup)
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(10, 4))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("W")
                            .color(Color32::from_rgb(31, 22, 56))
                            .strong()
                            .size(16.0),
                    );
                });
            ui.label(RichText::new("wi-start-tool").strong().size(19.0).color(p.text));

            if let Some(scan) = &self.scan {
                let s = &scan.system;
                egui::Frame::new()
                    .fill(p.chip_bg)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(8, 3))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} {} · {}",
                                s.edition_id,
                                s.display_version,
                                s.full_build()
                            ))
                            .size(11.5)
                            .color(p.text_muted),
                        );
                    });
            }

            ui.add_space(6.0);
            let search_width = (ui.available_width() - 290.0).clamp(140.0, 320.0);
            egui::Frame::new()
                .fill(p.card)
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(CornerRadius::same(16))
                .inner_margin(Margin::symmetric(12, 4))
                .show(ui, |ui| {
                    ui.add_sized(
                        [search_width, 20.0],
                        egui::TextEdit::singleline(&mut self.search)
                            .frame(egui::Frame::NONE)
                            .hint_text("Поиск действия..."),
                    );
                });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let theme_label = if self.dark_mode { "Светлая" } else { "Тёмная" };
                if chip_button(ui, p, theme_label, false).clicked() {
                    self.dark_mode = !self.dark_mode;
                }
                if ui
                    .add_enabled(
                        self.json.is_some(),
                        egui::Button::new(RichText::new("JSON").color(p.text).size(12.5).strong())
                            .fill(p.chip_bg)
                            .stroke(Stroke::new(1.0, p.border))
                            .corner_radius(CornerRadius::same(16))
                            .min_size(Vec2::new(0.0, 28.0)),
                    )
                    .clicked()
                {
                    if let Some(json) = &self.json {
                        ui.ctx().copy_text(json.clone());
                        self.status = "JSON скопирован в буфер обмена.".to_string();
                    }
                }
                if chip_button(ui, p, "Сканировать", false).clicked() {
                    self.refresh();
                }
            });
        });
    }

    fn render_filter_chips(&mut self, ui: &mut egui::Ui, p: Palette) {
        let (total, priv_n, clean_n, apps_n) = match &self.catalog {
            Some(c) => (
                c.actions.len(),
                c.actions.iter().filter(|a| a.category == ActionCategory::Privacy).count(),
                c.actions.iter().filter(|a| a.category == ActionCategory::Cleanup).count(),
                c.actions.iter().filter(|a| a.category == ActionCategory::AppRemoval).count(),
            ),
            None => (0, 0, 0, 0),
        };

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
            if chip_button(ui, p, &format!("Все {total}"), self.tab == Tab::All).clicked() {
                self.tab = Tab::All;
            }
            if chip_button(
                ui,
                p,
                &format!("Конфиденциальность {priv_n}"),
                self.tab == Tab::Privacy,
            )
            .clicked()
            {
                self.tab = Tab::Privacy;
            }
            if chip_button(ui, p, &format!("Очистка {clean_n}"), self.tab == Tab::Cleanup).clicked()
            {
                self.tab = Tab::Cleanup;
            }
            if chip_button(ui, p, &format!("Приложения {apps_n}"), self.tab == Tab::Apps).clicked()
            {
                self.tab = Tab::Apps;
            }
            if chip_button(ui, p, "Железо", self.tab == Tab::Hardware).clicked() {
                self.tab = Tab::Hardware;
            }
            if chip_button(
                ui,
                p,
                &format!("Установщики {}", self.installer_requests.len()),
                self.tab == Tab::Installers,
            )
            .clicked()
            {
                self.tab = Tab::Installers;
            }
            if chip_button(ui, p, "Журнал", self.tab == Tab::Log).clicked() {
                self.tab = Tab::Log;
            }
        });
    }

    fn render_kpi_row(&self, ui: &mut egui::Ui, p: Palette) {
        let (Some(catalog), Some(scan)) = (&self.catalog, &self.scan) else {
            return;
        };
        let mut clean_bytes = 0u64;
        let mut priv_ok = 0usize;
        let mut apps_ok = 0usize;
        for a in &catalog.actions {
            if let Some(s) = scan.actions.iter().find(|x| x.action_id == a.id) {
                match a.category {
                    ActionCategory::Cleanup => {
                        if let Some(b) = s.estimated_bytes {
                            clean_bytes = clean_bytes.saturating_add(b);
                        }
                    }
                    ActionCategory::Privacy => {
                        if s.applicable {
                            priv_ok += 1;
                        }
                    }
                    ActionCategory::AppRemoval => {
                        if s.applicable {
                            apps_ok += 1;
                        }
                    }
                    ActionCategory::Installer => {}
                }
            }
        }

        let ink = Color32::from_rgb(31, 22, 56);
        ui.columns(3, |cols| {
            pastel_card(p.accent_cleanup).show(&mut cols[0], |ui| {
                ui.label(RichText::new("Оценка очистки").size(12.0).color(ink.gamma_multiply(0.75)));
                ui.label(RichText::new(fmt_mb(clean_bytes)).strong().size(22.0).color(ink));
                ui.label(RichText::new("кэши, temp и логи").size(11.0).color(ink.gamma_multiply(0.65)));
            });
            pastel_card(p.accent_privacy).show(&mut cols[1], |ui| {
                ui.label(RichText::new("Конфиденциальность").size(12.0).color(ink.gamma_multiply(0.75)));
                ui.label(RichText::new(format!("{priv_ok} доступно")).strong().size(22.0).color(ink));
                ui.label(RichText::new("обратимые настройки").size(11.0).color(ink.gamma_multiply(0.65)));
            });
            pastel_card(p.accent_apps).show(&mut cols[2], |ui| {
                ui.label(RichText::new("Встроенные AppX").size(12.0).color(ink.gamma_multiply(0.75)));
                ui.label(RichText::new(format!("{apps_ok} найдено")).strong().size(22.0).color(ink));
                ui.label(RichText::new("только текущий профиль").size(11.0).color(ink.gamma_multiply(0.65)));
            });
        });
    }

    fn render_action_list(&mut self, ui: &mut egui::Ui, p: Palette) {
        let (Some(catalog), Some(scan)) = (&self.catalog, &self.scan) else {
            card_frame(p).show(ui, |ui| {
                ui.label(RichText::new(&self.summary).monospace().color(p.text_muted));
            });
            return;
        };

        let query = self.search.trim().to_ascii_lowercase();
        let actions: Vec<&Action> = catalog
            .actions
            .iter()
            .filter(|a| match self.tab {
                Tab::All => true,
                Tab::Privacy => a.category == ActionCategory::Privacy,
                Tab::Cleanup => a.category == ActionCategory::Cleanup,
                Tab::Apps => a.category == ActionCategory::AppRemoval,
                Tab::Installers | Tab::Hardware | Tab::Log => false,
            })
            .filter(|a| {
                query.is_empty()
                    || a.title.to_ascii_lowercase().contains(&query)
                    || a.id.to_ascii_lowercase().contains(&query)
                    || a.impact.to_ascii_lowercase().contains(&query)
            })
            .collect();

        if actions.is_empty() {
            card_frame(p).show(ui, |ui| {
                ui.label(RichText::new("Ничего не найдено по фильтру.").color(p.text_muted));
            });
            return;
        }

        for action in actions {
            let scan_item = scan.actions.iter().find(|s| s.action_id == action.id);
            let applicable = scan_item.is_some_and(|s| s.applicable);
            let state_text = scan_item.map(|s| s.current_state.as_str()).unwrap_or("unknown");
            let skip_reason = scan_item.and_then(|s| s.skip_reason.as_deref());
            let est_bytes = scan_item.and_then(|s| s.estimated_bytes);
            let (accent, letter) = category_accent(p, &action.category);

            let (rect, response) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 144.0), egui::Sense::hover());
            response.on_hover_text(format!(
                "{}\n{}\n{}{}",
                action.title,
                action.id,
                action.impact,
                skip_reason.map(|r| format!("\n{r}")).unwrap_or_default()
            ));
            ui.painter().rect_filled(rect, 16.0, p.card);
            ui.painter().rect_stroke(
                rect,
                16.0,
                Stroke::new(1.0, p.border),
                egui::StrokeKind::Inside,
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                ui.set_clip_rect(ui.clip_rect().intersect(rect));
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect.shrink(14.0)), |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.set_min_height(116.0);
                    ui.horizontal(|ui| {
                        // Pastel letter tile
                        egui::Frame::new()
                            .fill(accent)
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::symmetric(11, 7))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(letter)
                                        .color(Color32::from_rgb(31, 22, 56))
                                        .strong()
                                        .size(16.0),
                                );
                            });

                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                let mut checked = self.selected.contains(&action.id);
                                if ui
                                    .add_enabled(
                                        applicable,
                                        egui::Checkbox::new(
                                            &mut checked,
                                            RichText::new(&action.title).strong().color(p.text),
                                        ),
                                    )
                                    .changed()
                                {
                                    if checked {
                                        self.selected.insert(action.id.clone());
                                    } else {
                                        self.selected.remove(&action.id);
                                    }
                                }
                                if let Some(b) = est_bytes {
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.label(
                                            RichText::new(format!("~{}", fmt_mb(b)))
                                                .strong()
                                                .color(p.text),
                                        );
                                    });
                                }
                            });
                            ui.horizontal_wrapped(|ui| {
                                let (badge_bg, badge_fg) = if applicable {
                                    (p.ok_bg, p.ok_fg)
                                } else {
                                    (p.warn_bg, p.warn_fg)
                                };
                                egui::Frame::new()
                                    .fill(badge_bg)
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(Margin::symmetric(6, 2))
                                    .show(ui, |ui| {
                                        ui.label(RichText::new(state_text).size(11.0).color(badge_fg));
                                    });
                                ui.label(RichText::new(&action.id).size(11.0).color(p.text_muted));
                            });
                            ui.label(RichText::new(&action.impact).size(11.5).color(p.text_muted));
                            if let Some(reason) = skip_reason {
                                ui.label(RichText::new(reason).size(11.0).color(p.warn_fg));
                            }
                        });
                    });
                });
            });
            ui.add_space(6.0);
        }
    }

    fn render_installers_tab(&mut self, ui: &mut egui::Ui, p: Palette) {
        let hovering_files = ui.ctx().input(|i| !i.raw.hovered_files.is_empty());
        let drop_fill = if hovering_files {
            p.accent_cleanup.gamma_multiply(0.35)
        } else {
            p.card_muted
        };
        let drop_stroke = if hovering_files {
            Stroke::new(2.0, p.cta_bg)
        } else {
            Stroke::new(1.5, p.border)
        };
        egui::Frame::new()
            .fill(drop_fill)
            .stroke(drop_stroke)
            .corner_radius(CornerRadius::same(16))
            .inner_margin(Margin::symmetric(16, 18))
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(if hovering_files {
                            "Отпустите файлы, чтобы добавить их в очередь"
                        } else {
                            "Перетащите сюда установщики .exe или .msi из Проводника"
                        })
                        .strong()
                        .size(14.5)
                        .color(p.text),
                    );
                    ui.label(
                        RichText::new("Можно перетащить сразу несколько файлов в любое место окна")
                            .size(11.5)
                            .color(p.text_muted),
                    );
                });
            });
        ui.add_space(8.0);

        card_frame(p).show(ui, |ui| {
            ui.label(
                RichText::new("Пакетная тихая установка (MSI / EXE)")
                    .strong()
                    .size(16.0)
                    .color(p.text),
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Файл:").color(p.text_muted));
                ui.add_sized(
                    [ui.available_width() - 8.0, 24.0],
                    egui::TextEdit::singleline(&mut self.installer_path_input)
                        .hint_text(r"C:\path\to\setup.msi или setup.exe"),
                );
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Аргументы EXE:").color(p.text_muted));
                ui.add_sized(
                    [220.0, 24.0],
                    egui::TextEdit::singleline(&mut self.installer_args_input)
                        .hint_text("/VERYSILENT /NORESTART"),
                );
                ui.checkbox(&mut self.installer_defer_reboot, "Отложить при перезагрузке");
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let can_add = !self.installer_path_input.trim().is_empty();
                if pill_button(ui, "Добавить пакет", p.cta_bg, p.cta_fg, can_add).clicked() {
                    let mut args: Vec<String> = self
                        .installer_args_input
                        .split_whitespace()
                        .map(String::from)
                        .collect();
                    let p_str = self.installer_path_input.trim().to_string();
                    if args.is_empty()
                        && std::path::Path::new(&p_str)
                            .extension()
                            .and_then(|s| s.to_str())
                            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                    {
                        if let Some(fw) = detect_exe_framework(std::path::Path::new(&p_str)) {
                            args = fw.silent_args().iter().map(|s| s.to_string()).collect();
                        }
                    }
                    self.installer_requests.push(InstallerRequest {
                        path: p_str,
                        args,
                        requires_reboot_before: self.installer_defer_reboot,
                    });
                    self.installer_path_input.clear();
                    self.installer_args_input.clear();
                    self.installer_defer_reboot = false;
                }
                let can_build = !self.installer_requests.is_empty();
                if pill_button(
                    ui,
                    "Построить очередь",
                    p.cta_secondary_bg,
                    p.cta_secondary_fg,
                    can_build,
                )
                .clicked()
                {
                    self.build_queue_plan();
                }
            });
        });

        if !self.installer_requests.is_empty() {
            ui.add_space(8.0);
            let mut remove_idx: Option<usize> = None;
            let mut edited = false;
            card_frame(p).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "Пакеты в очереди: {}",
                            self.installer_requests.len()
                        ))
                        .strong()
                        .color(p.text),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if chip_button(ui, p, "Очистить", false).clicked() {
                            self.installer_requests.clear();
                            self.installer_plan = None;
                            self.installer_confirmed = false;
                        }
                    });
                });
                ui.add_space(4.0);
                for (i, req) in self.installer_requests.iter_mut().enumerate() {
                    let is_exe = std::path::Path::new(&req.path)
                        .extension()
                        .and_then(|s| s.to_str())
                        .is_some_and(|e| e.eq_ignore_ascii_case("exe"));
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("{}.", i + 1)).strong().color(p.text));
                        ui.label(RichText::new(&req.path).size(12.0).color(p.text));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if chip_button(ui, p, "Убрать", false).clicked() {
                                remove_idx = Some(i);
                            }
                        });
                    });
                    ui.horizontal(|ui| {
                        if is_exe {
                            let hint = if req.args.is_empty() {
                                "тип EXE не определён — укажите аргументы".to_string()
                            } else {
                                "готово к тихой установке".to_string()
                            };
                            ui.label(
                                RichText::new("   Аргументы EXE:")
                                    .size(11.5)
                                    .color(p.text_muted),
                            );
                            let mut args_str = req.args.join(" ");
                            if ui
                                .add_sized(
                                    [240.0, 22.0],
                                    egui::TextEdit::singleline(&mut args_str)
                                        .hint_text("/VERYSILENT /S"),
                                )
                                .changed()
                            {
                                req.args = args_str.split_whitespace().map(String::from).collect();
                                edited = true;
                            }
                            ui.label(RichText::new(hint).size(11.0).color(p.text_muted));
                        } else {
                            ui.label(
                                RichText::new("   MSI: автоматически /qn /norestart")
                                    .size(11.5)
                                    .color(p.text_muted),
                            );
                        }
                        if ui
                            .checkbox(&mut req.requires_reboot_before, "Отложить при перезагрузке")
                            .changed()
                        {
                            edited = true;
                        }
                    });
                    ui.add_space(4.0);
                }
            });
            if let Some(idx) = remove_idx {
                self.installer_requests.remove(idx);
                self.installer_plan = None;
                self.installer_confirmed = false;
            } else if edited {
                self.installer_plan = None;
                self.installer_confirmed = false;
            }
        }

        let mut trigger_run_queue = false;
        if let Some((plan, skipped)) = &self.installer_plan {
            let plan_text = format_installer_plan_human(plan, skipped);
            let has_items = !plan.items.is_empty();
            ui.add_space(8.0);
            card_frame(p).show(ui, |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(plan_text)
                            .monospace()
                            .size(12.0)
                            .color(p.text),
                    )
                    .selectable(true),
                );
                if has_items {
                    ui.add_space(6.0);
                    ui.checkbox(
                        &mut self.installer_confirmed,
                        "Подтверждаю запуск очереди установки",
                    );
                    if pill_button(
                        ui,
                        "Запустить очередь",
                        p.cta_bg,
                        p.cta_fg,
                        self.installer_confirmed,
                    )
                    .clicked()
                    {
                        trigger_run_queue = true;
                    }
                }
            });
        }
        if trigger_run_queue {
            self.run_queue_plan(ui.ctx());
        }

    }

    fn render_reboot_prompt(&mut self, ui: &mut egui::Ui, p: Palette) {
        if self.reboot_recommended {
            ui.add_space(8.0);
            pastel_card(p.warn_bg).show(ui, |ui| {
                ui.label(
                    RichText::new("Для завершения установки требуется перезагрузка системы.")
                        .strong()
                        .color(p.warn_fg),
                );
                ui.checkbox(&mut self.reboot_confirmed, "Подтверждаю перезагрузку сейчас");
                if pill_button(
                    ui,
                    "Перезагрузить сейчас",
                    p.cta_secondary_bg,
                    p.cta_secondary_fg,
                    self.reboot_confirmed && !self.driver_queue_in_progress,
                )
                .clicked()
                {
                    self.reboot_confirmed = false;
                    if let Err(err) = request_system_reboot() {
                        self.status = format!("Ошибка перезагрузки: {err}");
                    }
                }
            });
        }
    }

    fn render_hardware_tab(&mut self, ui: &mut egui::Ui, p: Palette) {
        card_frame(p).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Комплектующие и готовность драйверов")
                            .strong()
                            .size(16.0)
                            .color(p.text),
                    );
                    ui.label(
                        RichText::new(
                            "Определяет плату, BIOS, CPU, ОЗУ, диски, проблемные PnP-устройства и Hardware ID для онлайн-поиска драйверов (только чтение).",
                        )
                        .size(11.5)
                        .color(p.text_muted),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if pill_button(ui, "Проверить железо", p.cta_bg, p.cta_fg, true).clicked() {
                        self.check_hardware();
                    }
                    if pill_button(
                        ui,
                        "Поиск Windows Update",
                        p.cta_secondary_bg,
                        p.cta_secondary_fg,
                        !self.driver_search_in_progress,
                    )
                    .clicked()
                    {
                        self.start_driver_search(ui.ctx());
                    }
                    if let Some(json) = self.hardware_json.clone() {
                        if chip_button(ui, p, "Копировать JSON", false).clicked() {
                            ui.ctx().copy_text(json);
                            self.status = "Отчёт о железе (JSON) скопирован в буфер.".to_string();
                        }
                    }
                });
            });
        });

        if self.driver_search_in_progress {
            ui.add_space(8.0);
            card_frame(p).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new());
                    ui.label(RichText::new("Поиск предложений Windows Update…").color(p.text));
                });
            });
        }
        if let Some(error) = &self.driver_search_error {
            ui.add_space(8.0);
            pastel_card(p.warn_bg).show(ui, |ui| {
                ui.label(RichText::new(format!("Поиск Windows Update завершился ошибкой: {error}"))
                    .color(p.warn_fg));
            });
        }
        if let Some(result) = self.driver_search.clone() {
            self.render_driver_candidates(ui, p, &result);
        }
        for line in &self.reboot_review {
            ui.label(line);
        }
        self.render_manual_driver_import(ui, p);

        if let Some(err) = &self.hardware_error {
            ui.add_space(8.0);
            pastel_card(p.warn_bg).show(ui, |ui| {
                ui.label(RichText::new(format!("Ошибка: {err}")).color(p.warn_fg));
            });
        }
        if let Some(report) = &self.hardware {
            if !report.inventory_errors.is_empty() {
                ui.add_space(8.0);
                pastel_card(p.warn_bg).show(ui, |ui| {
                    ui.label(RichText::new("Часть сведений об устройствах недоступна.").strong().color(p.warn_fg));
                    for error in &report.inventory_errors {
                        ui.label(RichText::new(error).size(11.0).color(p.warn_fg));
                    }
                });
            }
        }

        let Some(report) = &self.hardware else {
            ui.add_space(8.0);
            card_frame(p).show(ui, |ui| {
                ui.label(
                    RichText::new("Нажмите «Проверить железо», чтобы просканировать комплектующие и драйверы (обычно 2–3 секунды).")
                        .color(p.text_muted),
                );
            });
            return;
        };

        let ms_count = report
            .key_drivers
            .iter()
            .filter(|d| d.is_generic_microsoft)
            .count();
        let total_ram_gb: f64 = report
            .ram
            .iter()
            .map(|r| r.capacity_bytes as f64)
            .sum::<f64>()
            / (1024.0 * 1024.0 * 1024.0);
        let ink = Color32::from_rgb(31, 22, 56);
        ui.add_space(8.0);
        ui.columns(3, |cols| {
            pastel_card(if report.problem_devices.is_empty() {
                p.accent_apps
            } else {
                p.accent_cleanup
            })
            .show(&mut cols[0], |ui| {
                ui.label(RichText::new("Без драйвера / ошибки").size(12.0).color(ink.gamma_multiply(0.75)));
                ui.label(
                    RichText::new(format!("{}", report.problem_devices.len()))
                        .strong()
                        .size(22.0)
                        .color(ink),
                );
                ui.label(RichText::new("проблемных PnP-устройств").size(11.0).color(ink.gamma_multiply(0.65)));
            });
            pastel_card(p.accent_privacy).show(&mut cols[1], |ui| {
                ui.label(RichText::new("Драйверы Microsoft").size(12.0).color(ink.gamma_multiply(0.75)));
                ui.label(RichText::new(format!("{ms_count} / {}", report.key_drivers.len())).strong().size(22.0).color(ink));
                ui.label(RichText::new("кандидаты на драйвер вендора").size(11.0).color(ink.gamma_multiply(0.65)));
            });
            pastel_card(p.accent_cleanup).show(&mut cols[2], |ui| {
                ui.label(RichText::new("ОЗУ и накопители").size(12.0).color(ink.gamma_multiply(0.75)));
                ui.label(RichText::new(format!("{total_ram_gb:.0} ГБ · {} диск.", report.disks.len())).strong().size(22.0).color(ink));
                ui.label(RichText::new(format!("модулей ОЗУ: {}", report.ram.len())).size(11.0).color(ink.gamma_multiply(0.65)));
            });
        });

        ui.add_space(8.0);
        card_frame(p).show(ui, |ui| {
            let b = &report.board;
            ui.label(RichText::new("Плата, BIOS и CPU").strong().color(p.text));
            ui.add_space(3.0);
            ui.label(RichText::new(format!("Плата: {} {} ({})", b.manufacturer, b.product, b.version)).size(12.0).color(p.text));
            ui.label(RichText::new(format!("BIOS: {} {} ({})", b.bios_vendor, b.bios_version, b.bios_date)).size(12.0).color(p.text_muted));
            for cpu in &report.cpus {
                ui.label(
                    RichText::new(format!(
                        "CPU: {} ({}C/{}T, {} МГц)",
                        cpu.name, cpu.cores, cpu.threads, cpu.max_clock_mhz
                    ))
                    .size(12.0)
                    .color(p.text),
                );
            }
            ui.add_space(4.0);
            for stick in &report.ram {
                let gb = stick.capacity_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
                ui.label(
                    RichText::new(format!(
                        "ОЗУ: {gb:.0} ГБ · {} МГц · {} {}",
                        stick.speed_mhz, stick.manufacturer, stick.part_number
                    ))
                    .size(11.5)
                    .color(p.text_muted),
                );
            }
            for disk in &report.disks {
                let gb = disk.size_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
                ui.label(
                    RichText::new(format!(
                        "Диск: {} [{}/{}] {gb:.1} ГБ · fw {}",
                        disk.model, disk.bus_type, disk.media_type, disk.firmware
                    ))
                    .size(11.5)
                    .color(p.text_muted),
                );
            }
        });

        if !report.problem_devices.is_empty() {
            ui.add_space(8.0);
            pastel_card(p.warn_bg).show(ui, |ui| {
                ui.label(
                    RichText::new("Устройства без драйвера или с ошибкой:")
                        .strong()
                        .color(p.warn_fg),
                );
                for dev in &report.problem_devices {
                    ui.label(
                        RichText::new(format!(
                            "• [{}] {} — код {} ({})",
                            dev.class, dev.name, dev.problem_code, dev.status
                        ))
                        .size(12.0)
                        .color(p.warn_fg),
                    );
                    if let Some(hwid) = dev.hardware_ids.first() {
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!("   HWID: {hwid}"))
                                    .monospace()
                                    .size(11.0)
                                    .color(p.warn_fg),
                            )
                            .selectable(true),
                        );
                    }
                }
            });
        }

        let query = self.search.trim().to_ascii_lowercase();
        if !report.devices.is_empty() {
            let mut devices: Vec<_> = report
                .devices
                .iter()
                .filter(|device| {
                    query.is_empty()
                        || device.name.to_ascii_lowercase().contains(&query)
                        || device.class.to_ascii_lowercase().contains(&query)
                        || device.instance_id.to_ascii_lowercase().contains(&query)
                        || device
                            .hardware_ids
                            .iter()
                            .chain(device.compatible_ids.iter())
                            .any(|id| id.to_ascii_lowercase().contains(&query))
                        || device.installed_driver.as_ref().is_some_and(|driver| {
                            driver.provider.to_ascii_lowercase().contains(&query)
                                || driver.version.to_ascii_lowercase().contains(&query)
                        })
                })
                .collect();
            devices.sort_by(|left, right| {
                left.name
                    .cmp(&right.name)
                    .then_with(|| left.instance_id.cmp(&right.instance_id))
            });
            ui.add_space(8.0);
            card_frame(p).show(ui, |ui| {
                ui.label(
                    RichText::new(format!("Все PnP-устройства ({})", devices.len()))
                        .strong()
                        .color(p.text),
                );
                egui::ScrollArea::vertical()
                    .id_salt("hardware-device-inventory")
                    .max_height(280.0)
                    .show(ui, |ui| {
                        for device in &devices {
                            ui.separator();
                            ui.label(
                                RichText::new(format!("{} · {}", device.name, device.class))
                                    .strong()
                                    .color(p.text),
                            );
                            let instance_id = if device.instance_id.is_empty() {
                                "ID экземпляра недоступен"
                            } else {
                                &device.instance_id
                            };
                            ui.add(
                                egui::Label::new(
                                    RichText::new(instance_id)
                                        .monospace()
                                        .size(10.5)
                                        .color(p.text_muted),
                                )
                                .selectable(true),
                            );
                            let status = device.status.as_deref().unwrap_or("нет данных");
                            let problem = device.problem_code.unwrap_or(0);
                            let status_color = if problem != 0 || !status.eq_ignore_ascii_case("OK") {
                                p.warn_fg
                            } else {
                                p.text_muted
                            };
                            ui.label(
                                RichText::new(format!("PnP: {status} · код ошибки: {problem}"))
                                    .size(11.0)
                                    .color(status_color),
                            );
                            if let Some(driver) = &device.installed_driver {
                                ui.label(
                                    RichText::new(format!(
                                        "Драйвер: {} · v{} · {} · {}",
                                        driver.provider, driver.version, driver.date, driver.inf_name
                                    ))
                                    .size(11.0)
                                    .color(p.text_muted),
                                );
                            } else {
                                ui.label(
                                    RichText::new("Нет связанной записи установленного драйвера")
                                        .size(11.0)
                                        .color(p.warn_fg),
                                );
                            }
                            for hardware_id in &device.hardware_ids {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(hardware_id)
                                            .monospace()
                                            .size(10.0)
                                            .color(p.text_muted),
                                    )
                                    .selectable(true),
                                );
                            }
                        }
                    });
            });
        }
        let drivers: Vec<_> = report
            .key_drivers
            .iter()
            .filter(|d| {
                query.is_empty()
                    || d.device_name.to_ascii_lowercase().contains(&query)
                    || d.device_class.to_ascii_lowercase().contains(&query)
                    || d.provider.to_ascii_lowercase().contains(&query)
                    || d.hardware_id.to_ascii_lowercase().contains(&query)
            })
            .collect();

        ui.add_space(8.0);
        card_frame(p).show(ui, |ui| {
            ui.label(
                RichText::new(format!("Ключевые драйверы ({})", drivers.len()))
                    .strong()
                    .color(p.text),
            );
            ui.add_space(4.0);
            for drv in drivers {
                ui.horizontal_wrapped(|ui| {
                    let (bg, fg) = if drv.is_generic_microsoft {
                        (p.warn_bg, p.warn_fg)
                    } else {
                        (p.ok_bg, p.ok_fg)
                    };
                    egui::Frame::new()
                        .fill(bg)
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(6, 2))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(if drv.is_generic_microsoft {
                                    format!("{} · MS", drv.device_class)
                                } else {
                                    drv.device_class.clone()
                                })
                                .size(10.5)
                                .color(fg),
                            );
                        });
                    ui.label(RichText::new(&drv.device_name).strong().size(12.0).color(p.text));
                });
                ui.label(
                    RichText::new(format!(
                        "   {} · v{} · {}",
                        drv.provider, drv.version, drv.date
                    ))
                    .size(11.0)
                    .color(p.text_muted),
                );
                if !drv.hardware_id.is_empty() {
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("   {}", drv.hardware_id))
                                .monospace()
                                .size(10.5)
                                .color(p.text_muted),
                        )
                        .selectable(true),
                    );
                }
                ui.add_space(4.0);
            }
        });
    }

    fn render_log_tab(&self, ui: &mut egui::Ui, p: Palette) {
        if !self.log_text.is_empty() {
            card_frame(p).show(ui, |ui| {
                ui.label(RichText::new("Журнал последнего действия").strong().color(p.text));
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(&self.log_text).monospace().size(12.0).color(p.text),
                    )
                    .selectable(true),
                );
            });
            ui.add_space(8.0);
        }
        card_frame(p).show(ui, |ui| {
            ui.label(RichText::new("Сводка сканирования").strong().color(p.text));
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(
                    RichText::new(&self.summary)
                        .monospace()
                        .size(11.5)
                        .color(p.text_muted),
                )
                .selectable(true),
            );
        });
    }

    fn render_summary_sidebar(&mut self, ui: &mut egui::Ui, p: Palette) {
        let mut sel_bytes = 0u64;
        let mut sel_priv = 0usize;
        let mut sel_clean = 0usize;
        let mut sel_apps = 0usize;
        if let (Some(catalog), Some(scan)) = (&self.catalog, &self.scan) {
            for id in &self.selected {
                if let Some(a) = catalog.actions.iter().find(|x| &x.id == id) {
                    match a.category {
                        ActionCategory::Privacy => sel_priv += 1,
                        ActionCategory::Cleanup => {
                            sel_clean += 1;
                            if let Some(b) = scan
                                .actions
                                .iter()
                                .find(|s| s.action_id == a.id)
                                .and_then(|s| s.estimated_bytes)
                            {
                                sel_bytes = sel_bytes.saturating_add(b);
                            }
                        }
                        ActionCategory::AppRemoval => sel_apps += 1,
                        ActionCategory::Installer => {}
                    }
                }
            }
        }

        let ink = Color32::from_rgb(31, 22, 56);
        pastel_card(p.accent_cleanup).show(ui, |ui| {
            ui.label(RichText::new("Выбрано в план").size(12.5).color(ink.gamma_multiply(0.75)));
            ui.label(
                RichText::new(format!("{} действий", self.selected.len()))
                    .strong()
                    .size(28.0)
                    .color(ink),
            );
            if sel_bytes > 0 {
                ui.label(
                    RichText::new(format!("~{} освободится", fmt_mb(sel_bytes)))
                        .strong()
                        .size(13.5)
                        .color(ink),
                );
            }
            ui.add_space(6.0);
            ui.label(RichText::new(format!("Конфиденциальность: {sel_priv}")).size(12.0).color(ink));
            ui.label(RichText::new(format!("Очистка: {sel_clean}")).size(12.0).color(ink));
            ui.label(RichText::new(format!("Приложения: {sel_apps}")).size(12.0).color(ink));
            ui.add_space(10.0);
            let can_plan = !self.selected.is_empty();
            if pill_button(
                ui,
                "Построить план",
                Color32::from_rgb(39, 23, 70),
                Color32::WHITE,
                can_plan,
            )
            .clicked()
            {
                self.make_plan();
            }
        });

        let mut trigger_execute = false;
        if let Some(plan) = &self.plan {
            let plan_text = format_plan_human(plan);
            let irrev_lines: Vec<String> = irreversible_items(plan)
                .into_iter()
                .map(|item| format!("  - {} ({:?})", item.action_id, item.reversibility))
                .collect();
            let has_irrev = !irrev_lines.is_empty();
            ui.add_space(8.0);
            card_frame(p).show(ui, |ui| {
                ui.label(RichText::new("Подтверждение плана").strong().color(p.text));
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .max_height(150.0)
                    .id_salt("plan_preview")
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(plan_text)
                                    .monospace()
                                    .size(11.0)
                                    .color(p.text_muted),
                            )
                            .selectable(true),
                        );
                    });
                ui.add_space(6.0);
                ui.checkbox(&mut self.plan_confirmed, "Подтверждаю выполнение плана");
                if has_irrev {
                    ui.add_space(4.0);
                    ui.colored_label(p.warn_fg, "Необратимые операции в плане:");
                    for line in &irrev_lines {
                        ui.label(RichText::new(line).size(11.5).color(p.warn_fg));
                    }
                    ui.checkbox(
                        &mut self.irreversible_confirmed,
                        "Подтверждаю все необратимые операции",
                    );
                }
                ui.add_space(6.0);
                let can_apply = self.plan_confirmed && (!has_irrev || self.irreversible_confirmed);
                if pill_button(ui, "Применить план", p.cta_bg, p.cta_fg, can_apply).clicked() {
                    trigger_execute = true;
                }
            });
        }
        if trigger_execute {
            self.execute_plan();
        }

        if self.last_log.is_some() {
            ui.add_space(8.0);
            card_frame(p).show(ui, |ui| {
                ui.label(RichText::new("Откат").strong().color(p.text));
                ui.checkbox(
                    &mut self.rollback_confirmed,
                    "Подтверждаю откат обратимых настроек из последнего запуска",
                );
                if pill_button(
                    ui,
                    "Откатить последний запуск",
                    p.cta_secondary_bg,
                    p.cta_secondary_fg,
                    self.rollback_confirmed,
                )
                .clicked()
                {
                    self.rollback_last();
                }
            });
        }

        if self.interrupted_count > 0 {
            ui.add_space(8.0);
            pastel_card(p.warn_bg).show(ui, |ui| {
                ui.label(
                    RichText::new(format!(
                        "Незавершённых запусков: {}. Проверьте состояние и журнал.",
                        self.interrupted_count
                    ))
                    .size(12.0)
                    .color(p.warn_fg),
                );
            });
        }
        let mut refresh_interrupted_hardware = false;
        if !self.interrupted_driver_logs.is_empty() {
            ui.add_space(8.0);
            pastel_card(p.warn_bg).show(ui, |ui| {
                ui.label(RichText::new(format!(
                    "Незавершённых очередей драйверов: {}. Проверьте устройства и журнал до новой установки.",
                    self.interrupted_driver_logs.len()
                )).strong().color(p.warn_fg));
                for log in &self.interrupted_driver_logs {
                    let completed = log.operations.iter().filter(|op| {
                        matches!(op.status, crate::core::DriverOperationStatus::Succeeded | crate::core::DriverOperationStatus::Failed | crate::core::DriverOperationStatus::Skipped)
                    }).count();
                    ui.label(RichText::new(format!(
                        "План {} · точка {} · завершено позиций {}/{}",
                        log.plan_id,
                        log.restore_point_sequence.map(|n| n.to_string()).unwrap_or_else(|| "не подтверждена".into()),
                        completed,
                        log.operations.len()
                    )).size(11.0).color(p.text));
                    for operation in log.operations.iter().filter(|op| op.status == crate::core::DriverOperationStatus::InProgress) {
                        ui.label(RichText::new(format!(
                            "Установка {} могла начаться. Проверьте журнал и состояние устройства перед новым планом.",
                            operation.update_id
                        )).size(10.5).color(p.warn_fg));
                    }
                }
                ui.label(RichText::new("Если нужно, откройте «Защита системы» → «Восстановление системы» и выберите указанную точку. Повторный запуск требует нового поиска и нового подтверждённого плана.").size(11.0).color(p.text_muted));
                if let Some(lock) = self.storage.as_ref().and_then(|storage| storage.active_lock_description().ok().flatten()) {
                    ui.label(RichText::new(format!("Найден active.lock: {lock}. Не удаляйте его, пока не убедитесь, что другая операция приложения не работает.")).size(10.5).color(p.warn_fg));
                }
                refresh_interrupted_hardware = ui.button("Обновить состояние устройств перед продолжением").clicked();
            });
        }
        if refresh_interrupted_hardware {
            self.check_hardware();
        }
    }

    fn render_driver_candidates(&mut self, ui: &mut egui::Ui, p: Palette, result: &WuaSearchResult) {
        let query = self.search.trim().to_ascii_lowercase();
        let mut seen = HashSet::new();
        let mut candidates = Vec::new();
        for update in &result.updates {
            collect_visible_candidates(update, &query, &mut seen, &mut candidates);
        }
        let mut vendors = HashSet::new();
        if let Some(hardware) = &self.hardware {
            for device in &hardware.devices {
                if let Some(vendor) = detect_driver_vendor(&device.manufacturer) {
                    vendors.insert(vendor);
                }
            }
        }
        for update in &result.updates {
            for candidate in &update.devices {
                if let Some(vendor) = detect_driver_vendor(&candidate.provider) {
                    vendors.insert(vendor);
                }
            }
        }
        ui.add_space(8.0);
        card_frame(p).show(ui, |ui| {
            if !vendors.is_empty() {
                ui.label(RichText::new("Официальные страницы производителей").strong().color(p.text));
                ui.label(RichText::new("Для текущей модели нет локально подтверждённой прямой ссылки; используйте поиск производителя. При блокировке или CAPTCHA обход не выполняется.").size(11.0).color(p.text_muted));
                for vendor in [DriverVendor::Amd, DriverVendor::Nvidia, DriverVendor::Intel, DriverVendor::Realtek] {
                    if vendors.contains(&vendor) {
                        let page = official_support_page(vendor);
                        ui.horizontal(|ui| {
                            ui.hyperlink_to(format!("{} support", page.display_name), page.url);
                            if ui.small_button("Скопировать ссылку").clicked() {
                                ui.ctx().copy_text(page.url.to_string());
                            }
                        });
                    }
                }
                ui.separator();
            }
            ui.label(
                RichText::new(format!("Кандидаты Windows Update ({})", candidates.len()))
                    .strong()
                    .color(p.text),
            );
            if candidates.is_empty() {
                ui.label(RichText::new("Подходящих предложений не найдено.").color(p.text_muted));
            }
            egui::ScrollArea::vertical()
                .id_salt("wua-driver-candidates")
                .max_height(280.0)
                .show(ui, |ui| {
                    for update in candidates {
                        ui.separator();
                        let key = (
                            update.identity.update_id.to_ascii_uppercase(),
                            update.identity.revision,
                        );
                        let mut selected = self.selected_driver_updates.contains(&key);
                        if ui
                            .checkbox(&mut selected, RichText::new(&update.title).strong().color(p.text))
                            .changed()
                        {
                            if selected {
                                self.selected_driver_updates.push(key);
                            } else {
                                self.selected_driver_updates.retain(|candidate| candidate != &key);
                            }
                            self.driver_plan = None;
                            self.driver_plan_confirmed = false;
                        }
                        ui.label(
                            RichText::new(format!(
                                "UpdateID {} · ревизия {}",
                                update.identity.update_id, update.identity.revision
                            ))
                            .monospace()
                            .size(10.5)
                            .color(p.text_muted),
                        );
                        if let Some(bytes) = update.max_download_bytes {
                            ui.label(
                                RichText::new(format!("Размер до загрузки: {} МБ", bytes / 1_048_576))
                                    .size(11.0)
                                    .color(p.text_muted),
                            );
                        }
                        if update_contains_firmware(update) {
                            ui.label(
                                RichText::new("Firmware/UEFI: предложение будет заблокировано")
                                    .size(11.0)
                                    .color(p.warn_fg),
                            );
                        }
                        if !update.eula_accepted {
                            if let Some(text) = update.eula_text.as_deref().filter(|text| !text.trim().is_empty()) {
                                ui.collapsing("Лицензионное соглашение Windows Update", |ui| {
                                    egui::ScrollArea::vertical().max_height(140.0).show(ui, |ui| {
                                        ui.label(RichText::new(text).size(10.5).color(p.text_muted));
                                    });
                                });
                            } else {
                                ui.label(RichText::new("Лицензия недоступна; установка будет заблокирована.").size(11.0).color(p.warn_fg));
                            }
                        }
                        if update.devices.is_empty() {
                            ui.label(
                                RichText::new("Целевое устройство не определено. Требуется ручная проверка.")
                                    .size(11.0)
                                    .color(p.warn_fg),
                            );
                        }
                        for device in &update.devices {
                            let version = if device.version.is_empty() {
                                "версия не опубликована"
                            } else {
                                &device.version
                            };
                            let date = if device.date.is_empty() {
                                "дата неизвестна"
                            } else {
                                &device.date
                            };
                            ui.label(
                                RichText::new(format!(
                                    "{} · {} · {} · {} · {}",
                                    device.class, device.model, device.provider, version, date
                                ))
                                .size(11.0)
                                .color(p.text_muted),
                            );
                            for hardware_id in &device.hardware_ids {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(hardware_id)
                                            .monospace()
                                            .size(10.0)
                                            .color(p.text_muted),
                                    )
                                    .selectable(true),
                                );
                            }
                        }
                    }
                });
            let can_build = !self.selected_driver_updates.is_empty() && self.hardware.is_some();
            if pill_button(
                ui,
                "Создать план драйверов",
                p.cta_bg,
                p.cta_fg,
                can_build,
            )
            .clicked()
            {
                self.create_driver_plan();
            }
            if self.hardware.is_none() {
                ui.label(
                    RichText::new("Для сопоставления кандидатов сначала обновите инвентаризацию устройств.")
                        .size(11.0)
                        .color(p.text_muted),
                );
            }
            if let Some(plan) = &self.driver_plan {
                ui.separator();
                ui.label(RichText::new(format!("План {}", plan.plan_id)).strong().color(p.text));
                ui.label(
                    RichText::new(format!(
                        "Windows {} · SID {} · {} пакета(ов)",
                        plan.target_build,
                        plan.target_user_sid,
                        plan.items.len()
                    ))
                    .size(11.0)
                    .color(p.text_muted),
                );
                for item in &plan.items {
                    let targets = item
                        .targets
                        .iter()
                        .map(|target| format!("{} [{}]", target.name, target.instance_id))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let driver_details = item
                        .candidate
                        .devices
                        .iter()
                        .map(|device| {
                            format!(
                                "{} · {} · {} · v{} · {}",
                                if device.class.is_empty() { "класс неизвестен" } else { &device.class },
                                if device.model.is_empty() { "модель неизвестна" } else { &device.model },
                                if device.provider.is_empty() { "поставщик неизвестен" } else { &device.provider },
                                if device.version.is_empty() { "неизвестно" } else { &device.version },
                                if device.date.is_empty() { "дата неизвестна" } else { &device.date },
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("; ");
                    let size = item
                        .candidate
                        .max_download_bytes
                        .map(|bytes| format!("{} МБ", bytes / 1_048_576))
                        .unwrap_or_else(|| "неизвестен".to_string());
                    let reboot = reboot_behavior_label(item.candidate.reboot_behavior.as_deref());
                    let source_label = match &item.source {
                        crate::core::DriverSource::WindowsUpdate => "Windows Update".to_string(),
                        crate::core::DriverSource::Vendor { name } => format!("Vendor: {name}"),
                        crate::core::DriverSource::Manual => format!(
                            "Ручной EXE · {}",
                            item.manual_package
                                .as_ref()
                                .map(|package| package.expected_publisher.as_str())
                                .unwrap_or("издатель неизвестен")
                        ),
                    };
                    ui.label(
                        RichText::new(format!(
                            "{}. {} · {} · UpdateID {} r{} · размер {} · перезагрузка {}",
                            item.order + 1,
                            item.candidate.title,
                            source_label,
                            item.candidate.identity.update_id,
                            item.candidate.identity.revision,
                            size,
                            reboot
                        ))
                        .size(11.0)
                        .color(p.text),
                    );
                    ui.label(RichText::new(format!("{targets} · {driver_details}"))
                        .size(10.5)
                        .color(p.text_muted));
                }
                ui.checkbox(
                    &mut self.driver_plan_confirmed,
                    "Подтверждаю состав, порядок и показанные лицензии",
                );
                let can_run = self.driver_plan_confirmed && !self.driver_queue_in_progress;
                if pill_button(ui, "Установить выбранные драйверы", p.cta_bg, p.cta_fg, can_run)
                    .clicked()
                {
                    self.start_driver_queue(ui.ctx());
                }
            }
            if self.driver_queue_in_progress {
                ui.label(RichText::new("Очередь выполняется в фоне; не выключайте компьютер.").size(11.0).color(p.warn_fg));
            }
        });
    }

    fn render_manual_driver_import(&mut self, ui: &mut egui::Ui, p: Palette) {
        let devices: Vec<_> = self
            .hardware
            .as_ref()
            .map(|report| {
                report
                    .devices
                    .iter()
                    .filter(|device| !crate::core::device_is_firmware(device))
                    .map(|device| {
                        (
                            device.instance_id.clone(),
                            format!("{} · {} · {}", device.name, device.class, device.instance_id),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        card_frame(p).show(ui, |ui| {
            ui.label(RichText::new("Ручной подписанный драйвер").strong().color(p.text));
            ui.label(RichText::new("Скачайте EXE только с официальной страницы. Пакет привязывается к одному устройству и проходит проверку подписи, издателя, SHA-256, тихих аргументов и точки восстановления.").size(11.0).color(p.text_muted));
            ui.horizontal_wrapped(|ui| {
                for page in crate::core::VENDOR_SUPPORT_PAGES {
                    ui.hyperlink_to(page.display_name, page.url);
                    if ui.small_button(format!("Копировать ссылку {}", page.display_name)).clicked() {
                        ui.ctx().copy_text(page.url.to_string());
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label("Путь к EXE:");
                ui.text_edit_singleline(&mut self.manual_driver_path_input);
            });
            if self.manual_driver_target.as_ref().is_some_and(|id| !devices.iter().any(|(candidate, _)| candidate == id)) {
                self.manual_driver_target = None;
            }
            egui::ComboBox::from_id_salt("manual-driver-target")
                .selected_text(
                    self.manual_driver_target
                        .as_ref()
                        .and_then(|id| devices.iter().find(|(candidate, _)| candidate == id))
                        .map(|(_, label)| label.as_str())
                        .unwrap_or("Выберите целевое устройство"),
                )
                .show_ui(ui, |ui| {
                    for (id, label) in &devices {
                        ui.selectable_value(&mut self.manual_driver_target, Some(id.clone()), label);
                    }
                });
            use crate::platform::windows::vendor;
            if let Some(device) = self.hardware.as_ref().and_then(|h| h.devices.iter().find(|d|
                Some(&d.instance_id) == self.manual_driver_target.as_ref() && vendor::supported(d))) {
                ui.hyperlink_to("Intel AX210 · 24.60.0 · 45,2 МБ · условия лицензии", vendor::PAGE);
                ui.label("Возможна перезагрузка. После проверки файл можно отдельно добавить в план.");
                if ui.add_enabled(self.download_rx.is_none() && !self.driver_queue_in_progress,
                    egui::Button::new("Принимаю условия Intel и подтверждаю загрузку для AX210")).clicked() {
                    let device = device.clone();
                    let (tx, rx) = std::sync::mpsc::channel();
                    self.download_rx = Some(rx);
                    self.manual_driver_path_input.clear();
                    self.status = "Загрузка и проверка пакета Intel…".into();
                    let ctx = ui.ctx().clone();
                    std::thread::spawn(move || {
                        let result = vendor::download(&device);
                        let _ = tx.send((device.instance_id, result));
                        ctx.request_repaint();
                    });
                }
            }
            let can_add = !self.manual_driver_path_input.trim().is_empty()
                && self.manual_driver_target.is_some()
                && !self.driver_queue_in_progress;
            if pill_button(ui, "Проверить и добавить в план драйверов", p.cta_secondary_bg, p.cta_secondary_fg, can_add).clicked() {
                self.add_manual_driver_package();
            }
            if devices.is_empty() {
                ui.label(RichText::new("Сначала выполните проверку железа и выберите устройство.").size(10.5).color(p.warn_fg));
            }
        });
    }
}

fn collect_visible_candidates<'a>(
    update: &'a DriverUpdate,
    query: &str,
    seen: &mut HashSet<(String, u32)>,
    candidates: &mut Vec<&'a DriverUpdate>,
) {
    let matches_query = query.is_empty()
        || update.title.to_ascii_lowercase().contains(query)
        || update.identity.update_id.to_ascii_lowercase().contains(query)
        || update.devices.iter().any(|device| {
            device.model.to_ascii_lowercase().contains(query)
                || device.class.to_ascii_lowercase().contains(query)
                || device.provider.to_ascii_lowercase().contains(query)
                || device.hardware_ids.iter().any(|id| id.to_ascii_lowercase().contains(query))
        });
    let key = (update.identity.update_id.clone(), update.identity.revision);
    if matches_query && seen.insert(key) {
        candidates.push(update);
    }
    for component in &update.components {
        collect_visible_candidates(component, query, seen, candidates);
    }
}

impl eframe::App for AppState {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll_driver_search(ui.ctx());
        self.poll_driver_queue(ui.ctx());
        self.poll_installer_queue(ui.ctx());
        if self.installer_receiver.is_some() {
            ui.disable();
        }
        if let Some(rx) = &self.review_rx {
            match rx.try_recv() {
                Err(std::sync::mpsc::TryRecvError::Empty) => ui.ctx().request_repaint_after(std::time::Duration::from_millis(200)),
                result => {
                    self.review_rx = None;
                    self.reboot_review = result.unwrap_or_else(|_| Err("Сверка прервана".into())).unwrap_or_else(|e| vec![e]);
                }
            }
        }
        if let Some(reply) = self.download_rx.as_ref().map(Receiver::try_recv) {
            match reply {
                Err(std::sync::mpsc::TryRecvError::Empty) => (),
                result => {
                    self.download_rx = None;
                    self.status = match result {
                        Ok((id, Ok(path))) if self.manual_driver_target.as_ref() == Some(&id)
                            && self.manual_driver_path_input.is_empty() && !self.driver_queue_in_progress => {
                            self.downloaded_intel = Some((id, path.clone()));
                            self.manual_driver_path_input = path;
                            "Подпись и SHA-256 Intel проверены. Добавьте EXE в план.".into()
                        }
                        Ok((_, Ok(path))) => format!("Выбор изменился. Проверенный файл сохранён в {path}"),
                        Ok((id, Err(_))) if self.manual_driver_target.as_ref() == Some(&id)
                            && !self.driver_queue_in_progress => {
                            ui.ctx().open_url(egui::OpenUrl::new_tab(crate::platform::windows::vendor::PAGE));
                            "Загрузка Intel недоступна или не прошла проверку. Открыта официальная страница Intel.".into()
                        }
                        _ => "Загрузка Intel не завершена. Официальная ссылка доступна во вкладке «Железо».".into(),
                    };
                }
            }
        }
        self.handle_dropped_files(ui.ctx());
        let p = self.palette();
        apply_visuals(ui.ctx(), p);

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(p.bg).inner_margin(Margin::same(16)))
            .show(ui, |ui| {
                self.render_top_bar(ui, p);
                ui.add_space(10.0);
                self.render_filter_chips(ui, p);
                ui.add_space(10.0);

                ui.horizontal_top(|ui| {
                    let side_w = 276.0;
                    let main_w = (ui.available_width() - side_w - 14.0).max(360.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(main_w, ui.available_height()),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt("main_scroll")
                                .show(ui, |ui| {
                                    if self.tab == Tab::All {
                                        self.render_kpi_row(ui, p);
                                        ui.add_space(10.0);
                                    }
                                    match self.tab {
                                        Tab::Hardware => self.render_hardware_tab(ui, p),
                                        Tab::Installers => self.render_installers_tab(ui, p),
                                        Tab::Log => self.render_log_tab(ui, p),
                                        Tab::All | Tab::Privacy | Tab::Cleanup | Tab::Apps => {
                                            self.render_action_list(ui, p)
                                        }
                                    }
                                    self.render_reboot_prompt(ui, p);
                                });
                        },
                    );
                    ui.add_space(14.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(side_w, ui.available_height()),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt("side_scroll")
                                .show(ui, |ui| {
                                    self.render_summary_sidebar(ui, p);
                                    ui.add_space(8.0);
                                    ui.label(
                                        RichText::new(&self.status).size(11.5).color(p.text_muted),
                                    );
                                });
                        },
                    );
                });
            });
    }
}

mod recovery;

#[cfg(test)]
mod cloud_tests;
