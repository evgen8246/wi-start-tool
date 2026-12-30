use wi_start_tool::{cli, ui};

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        if let Err(err) = ui::run() {
            eprintln!("error: {err}");
            return std::process::ExitCode::from(cli::EXIT_ERROR);
        }
        return std::process::ExitCode::from(cli::EXIT_OK);
    }
    std::process::ExitCode::from(cli::run(args))
}
