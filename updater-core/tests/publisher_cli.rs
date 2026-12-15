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

#[test]
fn stable_publisher_enforces_configured_key_and_time_window_at_cli() {
    let files = TestFiles::new();
    let root = &files.0;
    let installer = b"synthetic installer, no executable code";
    fs::write(root.join("AniLib-Setup.exe"), installer).unwrap();
    let random = SystemRandom::new();
    for (private, public) in [("stable.der", "stable.hex"), ("other.der", "other.hex")] {
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&random).unwrap();
        let key = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let hex: String = key.public_key().as_ref().iter().map(|b| format!("{b:02x}")).collect();
        fs::write(root.join(private), pkcs8.as_ref()).unwrap();
        fs::write(root.join(public), hex).unwrap();
    }
    let binary = env!("CARGO_BIN_EXE_anilib-release");
    let sign = |public: &str, output: &str| {
        Command::new(binary)
            .current_dir(root)
            .env("ANILIB_UPDATE_SIGNING_KEY_FILE", "stable.der")
            .args([
                "sign", "stable", "1.1.0", "3", "100", "200",
                "AniLib-Setup.exe", public, output,
            ])
            .output()
            .unwrap()
    };
    let rejected = sign("other.hex", "rejected");
    assert_eq!(rejected.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("check pinned key"));
    assert!(!root.join("rejected").exists());

    let signed = sign("stable.hex", "signed");
    assert!(signed.status.success(), "{}", String::from_utf8_lossy(&signed.stderr));
    let json = fs::read(root.join("signed/update-v1.json")).unwrap();
    let signature = fs::read(root.join("signed/update-v1.sig")).unwrap();

    for (now, accepted) in [("99", false), ("100", true), ("199", true), ("200", false)] {
        let verified = Command::new(binary)
            .current_dir(root)
            .env_remove("ANILIB_UPDATE_SIGNING_KEY_FILE")
            .args([
                "verify", "stable", "1.0.0", "2", now, "AniLib-Setup.exe",
                "stable.hex", "signed/update-v1.json", "signed/update-v1.sig",
            ])
            .output()
            .unwrap();
        assert_eq!(verified.status.code(), Some(if accepted { 0 } else { 1 }), "{now}");
        assert_eq!(
            String::from_utf8_lossy(&verified.stdout).contains("Verified update 1.1.0"),
            accepted,
            "{now}"
        );
    }
    assert_eq!(fs::read(root.join("AniLib-Setup.exe")).unwrap(), installer);
    assert_eq!(fs::read(root.join("signed/update-v1.json")).unwrap(), json);
    assert_eq!(fs::read(root.join("signed/update-v1.sig")).unwrap(), signature);
}
