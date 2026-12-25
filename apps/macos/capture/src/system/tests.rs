use std::process::Command;

use crate::Report;

/// macOS 14.0 and 14.1 refuse to launch an app that refers to a function they do not have.
#[test]
fn the_binary_does_not_require_functions_of_macos_14_2() {
    // Keeps the capture code in this binary.
    std::hint::black_box(crate::system_audio as fn(Report) -> _);
    let binary = std::env::current_exe().unwrap();
    let output = Command::new("/usr/bin/nm")
        .arg("-u")
        .arg(binary)
        .output()
        .unwrap();
    let imports = String::from_utf8_lossy(&output.stdout);
    assert!(
        imports.contains("_AudioHardwareCreateAggregateDevice"),
        "{imports}"
    );
    assert!(!imports.contains("ProcessTap"), "{imports}");
}
