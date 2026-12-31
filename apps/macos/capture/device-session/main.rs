#[cfg(target_os = "macos")]
mod session;

#[cfg(target_os = "macos")]
fn main() -> std::process::ExitCode {
    session::main()
}

#[cfg(not(target_os = "macos"))]
fn main() {}
