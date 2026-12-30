use std::io::IsTerminal;

use crate::core::{run_scan, ScanResult, SystemProbe};
use crate::platform::windows::WindowsProbe;
use crate::storage::load_embedded_catalog;

pub const EXIT_OK: u8 = 0;
pub const EXIT_ERROR: u8 = 1;
pub const EXIT_USAGE: u8 = 2;
pub const EXIT_NOT_IMPLEMENTED: u8 = 3;
pub const EXIT_NON_INTERACTIVE: u8 = 4;

#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Help,
    Scan { json: bool },
    Plan { json: bool },
    Apply { plan_path: Option<String> },
    Rollback { log_path: Option<String> },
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
        "scan" => Ok(Command::Scan {
            json: parse_json_flag(it)?,
        }),
        "plan" => Ok(Command::Plan {
            json: parse_json_flag(it)?,
        }),
        "apply" => Ok(Command::Apply {
            plan_path: parse_optional_value_flag(it, "--plan")?,
        }),
        "rollback" => Ok(Command::Rollback {
            log_path: parse_optional_value_flag(it, "--log")?,
        }),
        other => Err(format!("unknown command '{other}'")),
    }
}

fn parse_json_flag<I: Iterator<Item = String>>(mut it: I) -> Result<bool, String> {
    let mut json = false;
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--json" => json = true,
            other => return Err(format!("unknown flag '{other}'")),
        }
    }
    Ok(json)
}

fn parse_optional_value_flag<I: Iterator<Item = String>>(
    mut it: I,
    flag: &str,
) -> Result<Option<String>, String> {
    let mut value = None;
    while let Some(arg) = it.next() {
        if arg == flag {
            let v = it
                .next()
                .ok_or_else(|| format!("flag '{flag}' requires a path value"))?;
            value = Some(v);
        } else {
            return Err(format!("unknown flag '{arg}'"));
        }
    }
    Ok(value)
}

pub fn run<I: IntoIterator<Item = String>>(args: I) -> u8 {
    let interactive = std::io::stdin().is_terminal();
    run_with_probe(args, &WindowsProbe, interactive)
}

pub fn run_with_probe<I: IntoIterator<Item = String>>(
    args: I,
    probe: &dyn SystemProbe,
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
            let result = match run_scan(probe, &catalog) {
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
                print_scan_human(&result);
            }
            EXIT_OK
        }
        Command::Plan { .. } => {
            eprintln!("plan is not implemented yet (scheduled for iteration 3)");
            EXIT_NOT_IMPLEMENTED
        }
        Command::Apply { .. } | Command::Rollback { .. } if !is_interactive => {
            eprintln!("error: apply and rollback require an interactive terminal");
            EXIT_NON_INTERACTIVE
        }
        Command::Apply { .. } => {
            eprintln!("apply is not implemented yet (scheduled for iteration 3)");
            EXIT_NOT_IMPLEMENTED
        }
        Command::Rollback { .. } => {
            eprintln!("rollback is not implemented yet (scheduled for iteration 3)");
            EXIT_NOT_IMPLEMENTED
        }
    }
}

fn print_scan_human(result: &ScanResult) {
    let s = &result.system;
    println!(
        "OS: {} {} {} ({})",
        s.os_name,
        s.edition_id,
        s.display_version,
        s.full_build()
    );
    println!("Arch: {}", s.architecture);
    println!("User SID: {}", s.user_sid);
    println!("Elevated: {}", s.is_elevated);
    println!("Target v1 supported: {}", s.is_supported_v1_target());
    println!(
        "Catalog v{} (schema {}): {} actions",
        result.catalog_version,
        result.schema_version,
        result.actions.len()
    );
}

fn print_help() {
    println!(
        "wi-start-tool (v1 prototype)

USAGE:
  wi-start-tool scan [--json]            Read-only system & catalog scan
  wi-start-tool plan [--json]            Build execution plan (iteration 3)
  wi-start-tool apply [--plan <path>]    Apply confirmed plan (interactive only, iteration 3)
  wi-start-tool rollback [--log <path>]  Rollback recorded tweaks (interactive only, iteration 3)
  wi-start-tool --help                   Show this help

EXIT CODES:
  0  Success
  1  Runtime or schema error
  2  Invalid CLI arguments
  3  Not implemented yet
  4  Interactive terminal required"
    );
}
