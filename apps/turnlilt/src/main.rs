use std::process::ExitCode;

use turnlilt_app::launch::LaunchOptions;

fn main() -> ExitCode {
    let options = LaunchOptions::parse(std::env::args_os().skip(1));
    match options.and_then(|options| options.prepare().map(|()| options)) {
        Ok(options) => {
            turnlilt_app::app::run(options);
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("Turnlilt: {message}");
            ExitCode::from(64)
        }
    }
}
