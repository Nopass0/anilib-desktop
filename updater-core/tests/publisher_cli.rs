#![cfg(feature = "publisher")]

use std::{fs, path::PathBuf, process::Command};

use ring::{
    rand::{SecureRandom, SystemRandom},
    signature::{Ed25519KeyPair, KeyPair},
};

struct TestFiles(PathBuf);

impl TestFiles {
    fn new() -> Self {
        let mut nonce = [0u8; 16];
        SystemRandom::new().fill(&mut nonce).unwrap();
        let name = nonce.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let root = std::env::temp_dir().join(format!("anilib-publisher-test-{name}"));
        fs::create_dir(&root).unwrap();
        Self(root)
    }
}

impl Drop for TestFiles {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn administrator_can_sign_and_verify_without_a_private_key_in_verifier() {
    let files = TestFiles::new();
    let root = &files.0;
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    let key = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
    let public_hex = key.public_key().as_ref().iter().map(|b| format!("{b:02x}")).collect::<String>();
    fs::write(root.join("disposable-test-key.der"), pkcs8.as_ref()).unwrap();
    fs::write(root.join("pinned-pub.hex"), public_hex).unwrap();
    fs::write(root.join("AniLib-Setup.exe"), b"test binary bytes").unwrap();

    let binary = env!("CARGO_BIN_EXE_anilib-release");
    let output = Command::new(binary).current_dir(root)
        .env("ANILIB_UPDATE_SIGNING_KEY_FILE", "disposable-test-key.der")
        .args(["sign", "stable", "1.1.0", "3", "100", "200", "AniLib-Setup.exe", "pinned-pub.hex", "out"])
        .output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(fs::metadata(root.join("out/update-v1.sig")).unwrap().len(), 64);
    let original = fs::read(root.join("out/update-v1.json")).unwrap();

    let output = Command::new(binary).current_dir(root)
        .env("ANILIB_UPDATE_SIGNING_KEY_FILE", "disposable-test-key.der")
        .args(["sign", "stable", "1.2.0", "4", "100", "200", "AniLib-Setup.exe", "pinned-pub.hex", "out"])
        .output().unwrap();
    assert!(!output.status.success());
    assert_eq!(original, fs::read(root.join("out/update-v1.json")).unwrap());

    let verify = || Command::new(binary).current_dir(root)
        .env_remove("ANILIB_UPDATE_SIGNING_KEY_FILE")
        .args(["verify", "stable", "1.0.0", "2", "150", "AniLib-Setup.exe", "pinned-pub.hex", "out/update-v1.json", "out/update-v1.sig"])
        .output().unwrap();
    let output = verify();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    fs::write(root.join("AniLib-Setup.exe"), b"tamper").unwrap();
    assert!(!verify().status.success());
}
