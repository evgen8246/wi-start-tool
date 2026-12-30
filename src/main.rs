use wi_start_tool::{cli, ui};

/// Detaches the auto-created console window when double-clicked from Explorer
/// (no CLI args and this process is the sole owner of the console).
#[cfg(windows)]
fn detach_standalone_console() {
    use windows::Win32::System::Console::{FreeConsole, GetConsoleProcessList};
    let mut pids = [0u32; 2];
    let count = unsafe { GetConsoleProcessList(&mut pids) };
    if count == 1 {
        unsafe {
            let _ = FreeConsole();
        }
    }
}

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        #[cfg(windows)]
        detach_standalone_console();
        if let Err(err) = ui::run() {
            eprintln!("error: {err}");
            return std::process::ExitCode::from(cli::EXIT_ERROR);
        }
        return std::process::ExitCode::from(cli::EXIT_OK);
    }
    std::process::ExitCode::from(cli::run(args))
}
