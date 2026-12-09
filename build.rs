use std::{env, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=platform/windows.manifest");
    if env::var_os("CARGO_FEATURE_NATIVE_UI").is_none()
        || env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc")
    {
        return;
    }
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("Cargo project path"))
        .join("platform/windows.manifest");
    println!("cargo:rustc-link-arg-bin=anilib-native=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bin=anilib-native=/MANIFESTINPUT:{}", manifest.display());
}
