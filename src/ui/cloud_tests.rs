use super::*;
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
