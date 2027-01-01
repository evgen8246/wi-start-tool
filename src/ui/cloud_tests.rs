use super::*;

#[test]
fn interrupted_driver_queue_displays_recovery_and_lock_warning() {
    let root = std::env::temp_dir().join(format!(
        "wi-ui-recovery-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("active.lock"), "test lock").unwrap();
    let mut app = AppState::initial(None);
    app.storage = Some(FileStorage::new(root.clone()));
    app.interrupted_count = 1;
    app.interrupted_driver_logs.push(DriverLog {
        schema_version: crate::core::DRIVER_LOG_SCHEMA_VERSION,
        plan_id: "test-plan".into(),
        started_at_unix: 1,
        finished_at_unix: None,
        restore_point_sequence: None,
        operations: vec![crate::core::DriverOperation {
            update_id: "test-update".into(),
            revision: 1,
            source: crate::core::DriverSource::WindowsUpdate,
            target_instance_ids: vec![],
            status: crate::core::DriverOperationStatus::InProgress,
            file_sha256: vec![],
            hresult: None,
            reboot_required: false,
            reason: None,
            before: vec![],
            after: vec![],
            target_driver_version: None,
        }],
    });
    let ctx = egui::Context::default();
    let palette = app.palette();
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        app.render_summary_sidebar(ui, palette);
    });
    output.textures_delta.clear();
    let contains = |part: &str| {
        output.shapes.iter().any(|clipped| {
            matches!(&clipped.shape, egui::Shape::Text(text) if text.galley.text().contains(part))
        })
    };
    assert!(contains("Незавершённых запусков"));
    assert!(contains("Незавершённых очередей драйверов"));
    assert!(contains("active.lock"));
    assert!(contains("Установка test-update могла начаться"));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn dashboard_content_is_visible_below_the_filter_bar() {
    use crate::core::{ActionScan, SystemInfo};

    let mut app = AppState::initial(None);
    let catalog = load_embedded_catalog().unwrap();
    let first_action = catalog.actions[0].id.clone();
    app.scan = Some(ScanResult {
        schema_version: 1,
        catalog_version: catalog.catalog_version,
        system: SystemInfo {
            os_name: "Windows 11".into(),
            edition_id: "Professional".into(),
            display_version: "26H2".into(),
            architecture: "x64".into(),
            build: 26300,
            ubr: 10251,
            user_sid: String::new(),
            is_elevated: true,
        },
        actions: vec![ActionScan {
            action_id: first_action.clone(),
            applicable: true,
            current_state: "enabled".into(),
            skip_reason: None,
            estimated_bytes: None,
        }],
    });
    app.catalog = Some(catalog);
    app.selected.insert(first_action.clone());

    for size in [Vec2::new(1080.0, 700.0), Vec2::new(820.0, 560.0)] {
        let ctx = egui::Context::default();
        let mut frame = eframe::Frame::_new_kittest();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| eframe::App::ui(&mut app, ui, &mut frame));
        output.textures_delta.clear();
        let card_rects: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(shape)
                    if shape.fill == app.palette().card
                        && (shape.rect.height() - 144.0).abs() < 0.1 =>
                {
                    Some(shape.rect)
                }
                _ => None,
            })
            .collect();
        assert!(card_rects.len() >= 2);
        assert!(card_rects.iter().all(|rect| rect.width() == card_rects[0].width()));
        let labels = ["Оценка очистки", first_action.as_str(), "Построить план"];
        for label in labels {
            let visible = output.shapes.iter().any(|clipped| {
                matches!(&clipped.shape, egui::Shape::Text(text) if text.galley.text() == label)
                    && clipped
                        .clip_rect
                        .contains_rect(clipped.shape.visual_bounding_rect())
            });
            assert!(visible, "label {label:?} is clipped at {size:?}");
        }
    }
}

#[test]
fn hardware_tab_themes_keyboard_progress_and_failure() {
    for dark in [false, true] {
        let mut app = AppState::initial(None);
        app.dark_mode = dark;
        let ctx = egui::Context::default();
        let p = app.palette();
        assert_eq!(p.dark, dark);
        apply_visuals(&ctx, p);
        let (tx, rx) = std::sync::mpsc::channel();
        app.driver_queue_receiver = Some(rx);
        app.driver_queue_in_progress = true;
        tx.send(DriverQueueMessage::Progress(
            DriverQueueProgress::CreatingRestorePoint,
        ))
        .unwrap();
        app.poll_driver_queue(&ctx);
        assert!(app.status.contains("точка восстановления"));
        for key in [false, true] {
            let mut input = egui::RawInput::default();
            if key {
                input.events.push(egui::Event::Key {
                    key: egui::Key::Tab,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Default::default(),
                });
            }
            let mut output = ctx.run_ui(input, |ui| app.render_hardware_tab(ui, p));
            output.textures_delta.clear();
            assert!(!output.shapes.is_empty());
        }
        assert!(ctx.memory(|m| m.focused().is_some()));
        assert!(!app.driver_plan_confirmed);
        app.driver_plan_confirmed = true;
        tx.send(DriverQueueMessage::Completed(Err("blocked-test".into())))
            .unwrap();
        app.poll_driver_queue(&ctx);
        assert!(!app.driver_queue_in_progress);
        assert!(!app.driver_plan_confirmed);
        app.start_driver_queue(&ctx);
        assert!(app.driver_queue_receiver.is_none());
        assert!(app.status.contains("blocked-test"));
    }
}

#[test]
fn keyboard_only_activates_enabled_confirmation_button() {
    for enabled in [false, true] {
        let ctx = egui::Context::default();
        let mut clicked = false;
        for press in [false, true] {
            let mut input = egui::RawInput::default();
            if press {
                input.events.push(egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Default::default(),
                });
            }
            let mut frame = ctx.run_ui(input, |ui| {
                let button = pill_button(ui, "Подтвердить", LIGHT.cta_bg, LIGHT.cta_fg, enabled);
                if !press && enabled {
                    button.request_focus();
                }
                clicked |= button.clicked();
            });
            frame.textures_delta.clear();
        }
        assert_eq!(clicked, enabled);
    }
}
