use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-env-changed=SIXM_HOST_DLL");
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("sixm_host.dll");
    let bytes = if let Some(path) = env::var_os("SIXM_HOST_DLL") {
        let path = PathBuf::from(path);
        println!("cargo:rerun-if-changed={}", path.display());
        let bytes = fs::read(&path).expect("read SIXM_HOST_DLL");
        assert!(
            bytes.starts_with(b"MZ") && bytes.len() < 64 * 1024 * 1024,
            "SIXM_HOST_DLL must be a Windows DLL"
        );
        bytes
    } else {
        assert!(
            env::var("PROFILE").unwrap() != "release",
            "Release launchers must embed the host: run tools/build_launcher.ps1, or set SIXM_HOST_DLL to the pinned host DLL"
        );
        // Unit tests and development builds do not require a binary checkout.
        Vec::new()
    };
    fs::write(output, bytes).expect("stage embedded FasterMP host");
}
