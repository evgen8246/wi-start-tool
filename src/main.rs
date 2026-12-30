use wi_start_tool::cli;

fn main() -> std::process::ExitCode {
    std::process::ExitCode::from(cli::run(std::env::args().skip(1)))
}
