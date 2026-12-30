use std::io::{self, IsTerminal, Write};
use std::path::PathBuf;

use crate::core::{
    apply_installer_plan, apply_plan, build_installer_plan, build_plan, format_hardware_human,
    format_installer_plan_human, format_log_human, format_plan_human, format_scan_human,
    irreversible_items, rollback_log, run_scan, Confirmations, InstallerRequest, RunStorage,
    StateBackend,
};
use crate::platform::windows::hardware::probe_hardware;
use crate::platform::windows::installer::{
    interpret_exit_code, request_system_reboot, resolve_silent_args, WindowsInstallerBackend,
};
use crate::platform::windows::WindowsProbe;
use crate::storage::{load_embedded_catalog, write_atomic, FileStorage};

pub const EXIT_OK: u8 = 0;
pub const EXIT_ERROR: u8 = 1;
pub const EXIT_USAGE: u8 = 2;
pub const EXIT_NON_INTERACTIVE: u8 = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallArg {
    pub path: String,
    pub exe_args: Vec<String>,
    pub requires_reboot_before: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Help,
    Scan {
        json: bool,
    },
    Hardware {
        json: bool,
    },
    Plan {
        select: Vec<String>,
        out: Option<String>,
        json: bool,
    },
    Apply {
        plan_path: String,
    },
    Rollback {
        log_path: String,
        overwrite_conflicts: bool,
    },
    Install {
        items: Vec<InstallArg>,
    },
}

pub fn parse_args<I: IntoIterator<Item = String>>(args: I) -> Result<Command, String> {
    let mut it = args.into_iter();
    let Some(cmd) = it.next() else {
        return Ok(Command::Help);
    };

    match cmd.as_str() {
        "-h" | "--help" | "help" => {
            if let Some(extra) = it.next() {
                return Err(format!("unexpected argument '{extra}'"));
            }
            Ok(Command::Help)
        }
        "scan" => {
            let mut json = false;
            while let Some(arg) = it.next() {
                match arg.as_str() {
                    "--json" => json = true,
                    other => return Err(format!("unknown flag '{other}'")),
                }
            }
            Ok(Command::Scan { json })
        }
        "hardware" => {
            let mut json = false;
            while let Some(arg) = it.next() {
                match arg.as_str() {
                    "--json" => json = true,
                    other => return Err(format!("unknown flag '{other}'")),
                }
            }
            Ok(Command::Hardware { json })
        }
        "plan" => {
            let mut select = Vec::new();
            let mut out = None;
            let mut json = false;
            while let Some(arg) = it.next() {
                match arg.as_str() {
                    "--json" => json = true,
                    "--select" => {
                        let v = it
                            .next()
                            .ok_or_else(|| "flag '--select' requires action IDs".to_string())?;
                        for id in v.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                            select.push(id.to_string());
                        }
                    }
                    "--out" => {
                        let v = it
                            .next()
                            .ok_or_else(|| "flag '--out' requires a path value".to_string())?;
                        out = Some(v);
                    }
                    other => return Err(format!("unknown flag '{other}'")),
                }
            }
            if select.is_empty() {
                return Err("plan requires --select <id1,id2>".to_string());
            }
            Ok(Command::Plan { select, out, json })
        }
        "apply" => {
            let mut plan_path = None;
            while let Some(arg) = it.next() {
                match arg.as_str() {
                    "--plan" => {
                        let v = it
                            .next()
                            .ok_or_else(|| "flag '--plan' requires a path value".to_string())?;
                        plan_path = Some(v);
                    }
                    other => return Err(format!("unknown flag '{other}'")),
                }
            }
            let plan_path = plan_path.ok_or_else(|| "apply requires --plan <path>".to_string())?;
            Ok(Command::Apply { plan_path })
        }
        "rollback" => {
            let mut log_path = None;
            let mut overwrite_conflicts = false;
            while let Some(arg) = it.next() {
                match arg.as_str() {
                    "--log" => {
                        let v = it
                            .next()
                            .ok_or_else(|| "flag '--log' requires a path value".to_string())?;
                        log_path = Some(v);
                    }
                    "--overwrite-conflicts" => overwrite_conflicts = true,
                    other => return Err(format!("unknown flag '{other}'")),
                }
            }
            let log_path = log_path.ok_or_else(|| "rollback requires --log <path>".to_string())?;
            Ok(Command::Rollback {
                log_path,
                overwrite_conflicts,
            })
        }
        "install" => {
            let mut items: Vec<InstallArg> = Vec::new();
            while let Some(arg) = it.next() {
                match arg.as_str() {
                    "--file" => {
                        let v = it
                            .next()
                            .ok_or_else(|| "flag '--file' requires a path value".to_string())?;
                        items.push(InstallArg {
                            path: v,
                            exe_args: Vec::new(),
                            requires_reboot_before: false,
                        });
                    }
                    "--exe-args" => {
                        let v = it
                            .next()
                            .ok_or_else(|| "flag '--exe-args' requires arguments".to_string())?;
                        let last = items
                            .last_mut()
                            .ok_or_else(|| "'--exe-args' must follow '--file <path>'".to_string())?;
                        for part in v.split_whitespace() {
                            last.exe_args.push(part.to_string());
                        }
                    }
                    "--requires-reboot-before" => {
                        let last = items.last_mut().ok_or_else(|| {
                            "'--requires-reboot-before' must follow '--file <path>'".to_string()
                        })?;
                        last.requires_reboot_before = true;
                    }
                    other => return Err(format!("unknown flag '{other}'")),
                }
            }
            if items.is_empty() {
                return Err("install requires at least one --file <path>".to_string());
            }
            Ok(Command::Install { items })
        }
        other => Err(format!("unknown command '{other}'")),
    }
}

pub fn run<I: IntoIterator<Item = String>>(args: I) -> u8 {
    let interactive = io::stdin().is_terminal();
    let storage = match FileStorage::default_user_storage() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: {e}");
            return EXIT_ERROR;
        }
    };
    run_with_deps(args, &WindowsProbe, &storage, interactive)
}

pub fn run_with_deps<I: IntoIterator<Item = String>>(
    args: I,
    backend: &dyn StateBackend,
    storage: &FileStorage,
    is_interactive: bool,
) -> u8 {
    let cmd = match parse_args(args) {
        Ok(c) => c,
        Err(err) => {
            eprintln!("error: {err}\n");
            print_help();
            return EXIT_USAGE;
        }
    };

    match cmd {
        Command::Help => {
            print_help();
            EXIT_OK
        }
        Command::Scan { json } => {
            let catalog = match load_embedded_catalog() {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("error: {e}");
                    return EXIT_ERROR;
                }
            };
            let result = match run_scan(backend, &catalog) {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("error: {e}");
                    return EXIT_ERROR;
                }
            };
            if json {
                match serde_json::to_string_pretty(&result) {
                    Ok(out) => println!("{out}"),
                    Err(e) => {
                        eprintln!("error: failed to serialize scan result: {e}");
                        return EXIT_ERROR;
                    }
                }
            } else {
                println!("{}", format_scan_human(&result));
                if let Ok(interrupted) = storage.find_interrupted_logs() {
                    if !interrupted.is_empty() {
                        eprintln!(
                            "warning: {} interrupted run log(s) detected in storage",
                            interrupted.len()
                        );
                    }
                }
            }
            EXIT_OK
        }
        Command::Hardware { json } => {
            let report = match probe_hardware() {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("error: {e}");
                    return EXIT_ERROR;
                }
            };
            if json {
                match serde_json::to_string_pretty(&report) {
                    Ok(out) => println!("{out}"),
                    Err(e) => {
                        eprintln!("error: failed to serialize hardware report: {e}");
                        return EXIT_ERROR;
                    }
                }
            } else {
                println!("{}", format_hardware_human(&report));
            }
            EXIT_OK
        }
        Command::Plan { select, out, json } => {
            let catalog = match load_embedded_catalog() {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("error: {e}");
                    return EXIT_ERROR;
                }
            };
            let plan = match build_plan(backend, &catalog, &select) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("error: {e}");
                    return EXIT_ERROR;
                }
            };
            if let Err(e) = storage.save_plan(&plan) {
                eprintln!("error: {e}");
                return EXIT_ERROR;
            }
            let saved_path = if let Some(path) = &out {
                let bytes = match serde_json::to_vec_pretty(&plan) {
                    Ok(b) => b,
                    Err(e) => {
                        eprintln!("error: {e}");
                        return EXIT_ERROR;
                    }
                };
                if let Err(e) = write_atomic(&PathBuf::from(path), &bytes) {
                    eprintln!("error: {e}");
                    return EXIT_ERROR;
                }
                PathBuf::from(path)
            } else {
                storage.plan_path(&plan.plan_id)
            };

            if json {
                println!("{}", serde_json::to_string_pretty(&plan).unwrap());
            } else {
                println!("{}", format_plan_human(&plan));
                println!("Saved plan: {}", saved_path.display());
            }
            EXIT_OK
        }
        Command::Apply { .. } | Command::Rollback { .. } | Command::Install { .. }
            if !is_interactive =>
        {
            eprintln!("error: apply, rollback, and install require an interactive terminal");
            EXIT_NON_INTERACTIVE
        }
        Command::Apply { plan_path } => {
            let catalog = match load_embedded_catalog() {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("error: {e}");
                    return EXIT_ERROR;
                }
            };
            let plan = match storage.load_plan_file(&PathBuf::from(&plan_path)) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("error: {e}");
                    return EXIT_ERROR;
                }
            };
            println!("{}", format_plan_human(&plan));
            let plan_confirmed = prompt_yes_no("Apply this plan? [y/N]: ");
            if !plan_confirmed {
                println!("Cancelled.");
                return EXIT_OK;
            }
            let irrev = irreversible_items(&plan);
            let irreversible_confirmed = if irrev.is_empty() {
                true
            } else {
                println!("Irreversible operations:");
                for item in irrev {
                    println!("  - {} ({:?})", item.action_id, item.reversibility);
                }
                prompt_yes_no("Confirm ALL irreversible operations above? [y/N]: ")
            };
            if !irreversible_confirmed {
                println!("Cancelled.");
                return EXIT_OK;
            }

            match apply_plan(
                backend,
                storage,
                &catalog,
                &plan,
                Confirmations {
                    plan_confirmed,
                    irreversible_confirmed,
                },
            ) {
                Ok(log) => {
                    println!("{}", format_log_human(&log));
                    println!("Saved log: {}", storage.log_path(&log.plan_id).display());
                    EXIT_OK
                }
                Err(e) => {
                    eprintln!("error: {e}");
                    EXIT_ERROR
                }
            }
        }
        Command::Rollback {
            log_path,
            overwrite_conflicts,
        } => {
            let catalog = match load_embedded_catalog() {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("error: {e}");
                    return EXIT_ERROR;
                }
            };
            let source_log = match storage.load_log_file(&PathBuf::from(&log_path)) {
                Ok(l) => l,
                Err(e) => {
                    eprintln!("error: {e}");
                    return EXIT_ERROR;
                }
            };
            println!("{}", format_log_human(&source_log));
            if !prompt_yes_no("Rollback recorded reversible settings? [y/N]: ") {
                println!("Cancelled.");
                return EXIT_OK;
            }
            match rollback_log(backend, storage, &catalog, &source_log, overwrite_conflicts) {
                Ok(log) => {
                    println!("{}", format_log_human(&log));
                    println!("Saved rollback log: {}", storage.log_path(&log.plan_id).display());
                    EXIT_OK
                }
                Err(e) => {
                    eprintln!("error: {e}");
                    EXIT_ERROR
                }
            }
        }
        Command::Install { items } => {
            let system = match backend.detect_system() {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("error: {e}");
                    return EXIT_ERROR;
                }
            };
            let requests: Vec<InstallerRequest> = items
                .into_iter()
                .map(|item| InstallerRequest {
                    path: item.path,
                    args: item.exe_args,
                    requires_reboot_before: item.requires_reboot_before,
                })
                .collect();
            let installer_backend = WindowsInstallerBackend;
            let (plan, skipped) = match build_installer_plan(
                &installer_backend,
                &system,
                &requests,
                |p, args| resolve_silent_args(p, args).map(|(_, a)| a),
            ) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("error: {e}");
                    return EXIT_ERROR;
                }
            };
            println!("{}", format_installer_plan_human(&plan, &skipped));
            if plan.items.is_empty() {
                println!("No runnable installers in queue.");
                return EXIT_OK;
            }
            if !prompt_yes_no("Run this installation queue? [y/N]: ") {
                println!("Cancelled.");
                return EXIT_OK;
            }
            match apply_installer_plan(
                &installer_backend,
                storage,
                &system,
                &plan,
                true,
                interpret_exit_code,
            ) {
                Ok((log, reboot_recommended)) => {
                    println!("{}", format_log_human(&log));
                    println!("Saved log: {}", storage.log_path(&log.plan_id).display());
                    if reboot_recommended {
                        println!("NOTE: A reboot is required to complete one or more installations.");
                        if prompt_yes_no("Reboot now? [y/N]: ") {
                            if let Err(e) = request_system_reboot() {
                                eprintln!("error: {e}");
                                return EXIT_ERROR;
                            }
                        }
                    }
                    EXIT_OK
                }
                Err(e) => {
                    eprintln!("error: {e}");
                    EXIT_ERROR
                }
            }
        }
    }
}

fn prompt_yes_no(prompt: &str) -> bool {
    print!("{prompt}");
    let _ = io::stdout().flush();
    let mut line = String::new();
    if io::stdin().read_line(&mut line).is_err() {
        return false;
    }
    matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes" | "д" | "да")
}

fn print_help() {
    println!(
        "wi-start-tool (v1)

USAGE:
  wi-start-tool scan [--json]                                Read-only system & catalog scan
  wi-start-tool hardware [--json]                            Read-only hardware & driver readiness check
  wi-start-tool plan --select <id1,id2> [--out <p>] [--json] Build execution plan
  wi-start-tool apply --plan <path>                          Apply confirmed plan (interactive only)
  wi-start-tool rollback --log <path> [--overwrite-conflicts] Rollback settings (interactive only)
  wi-start-tool install --file <p> [--exe-args \"<a>\"] [--requires-reboot-before] Batch silent install (interactive only; flags apply to preceding --file)
  wi-start-tool --help                                       Show this help

EXIT CODES:
  0  Success
  1  Runtime or schema error
  2  Invalid CLI arguments
  4  Interactive terminal required"
    );
}
