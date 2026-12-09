use std::{env, fs, path::PathBuf};

#[path = "platform/windows/icon_resource.rs"]
mod icon_resource;

fn main() {
    println!("cargo:rerun-if-changed=platform/windows.manifest");
    println!("cargo:rerun-if-changed=platform/windows/icon_resource.rs");
    println!("cargo:rerun-if-changed=assets/anilib.ico");
    if env::var_os("CARGO_FEATURE_NATIVE_UI").is_none()
        || env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc")
    {
        return;
    }
    let project = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("Cargo project path"));
    let manifest = project.join("platform/windows.manifest");
    let icon = fs::read(project.join("assets/anilib.ico")).expect("read official AniLib icon");
    let resource = icon_resource::compile(&icon).expect("invalid AniLib .ico file");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output path"))
        .join("anilib-icons.res");
    fs::write(&out, resource).expect("write Windows icon resource");
    println!("cargo:rustc-link-arg-bin=anilib-native={}", out.display());
    println!("cargo:rustc-link-arg-bin=anilib-native=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bin=anilib-native=/MANIFESTINPUT:{}", manifest.display());
}
