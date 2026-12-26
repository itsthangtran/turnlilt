//! For macOS 14 the engine asks at run time which macOS it runs on. The answer is a function in
//! Clang's own library, which Rust leaves out when it links.

use std::env;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let output = Command::new("xcrun")
        .args(["clang", "--print-runtime-dir"])
        .output()
        .expect("clang from Xcode or its command line tools");
    let folder = String::from_utf8(output.stdout).expect("a path in UTF-8");
    println!(
        "cargo:rustc-link-arg={}/libclang_rt.osx.a",
        folder.trim_end()
    );
}
