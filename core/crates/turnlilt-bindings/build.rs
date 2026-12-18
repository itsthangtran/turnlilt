// Hashes the FFI source so the native host can detect a library built from a different interface.
// apps/macos/scripts/build.sh computes the same value with `shasum -a 256 src/lib.rs`.
use sha2::{Digest, Sha256};

fn main() {
    println!("cargo::rerun-if-changed=src/lib.rs");
    let digest = Sha256::digest(std::fs::read("src/lib.rs").expect("read src/lib.rs"));
    let hash = u64::from_be_bytes(digest[..8].try_into().expect("8 bytes"));
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    std::fs::write(
        out.join("interface_hash.rs"),
        format!("const INTERFACE_HASH: u64 = {hash:#018x};\n"),
    )
    .expect("write interface hash");
}
