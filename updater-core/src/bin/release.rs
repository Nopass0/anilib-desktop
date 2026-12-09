//! Offline administrator CLI; it never publishes or generates signing keys.

use std::{
    env,
    ffi::{OsStr, OsString},
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

use anilib_updater_core::{
    Channel, InstallState,
    publisher::{Release, SignedManifest, parse_public_key_hex, sign_release, verify_pair},
};
use semver::Version;
use zeroize::Zeroizing;

const USAGE: &str = "\
Usage (no network):
  anilib-release sign CHANNEL VERSION SEQ ISSUED EXPIRES INSTALLER PUBLIC_KEY_HEX NEW_OUT_DIR
  anilib-release verify CHANNEL INSTALLED_VERSION HIGHEST_SEQ NOW INSTALLER PUBLIC_KEY_HEX JSON SIG

CHANNEL is stable or experimental. Timestamps are UTC Unix seconds.
sign reads the local PKCS#8 DER file named by ANILIB_UPDATE_SIGNING_KEY_FILE.
The environment variable must contain the path, not any private key bytes.";

fn main() -> ExitCode {
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    if args == ["--help"] {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("anilib-release: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[OsString]) -> Result<(), &'static str> {
    match args.first().and_then(|s| s.to_str()) {
        Some("sign") if args.len() == 9 => sign(&args[1..]),
        Some("verify") if args.len() == 9 => verify(&args[1..]),
        _ => Err("invalid arguments; use --help"),
    }
}

fn as_text(arg: &OsStr) -> Result<&str, &'static str> {
    arg.to_str().ok_or("expected a UTF-8 text argument")
}

fn channel(arg: &OsStr) -> Result<Channel, &'static str> {
    match as_text(arg)? {
        "stable" => Ok(Channel::Stable),
        "experimental" => Ok(Channel::Experimental),
        _ => Err("unknown channel"),
    }
}

fn version(arg: &OsStr) -> Result<Version, &'static str> {
    Version::parse(as_text(arg)?).map_err(|_| "invalid version")
}

fn number(arg: &OsStr) -> Result<u64, &'static str> {
    as_text(arg)?.parse().map_err(|_| "invalid unsigned numeric argument")
}

fn named_installer(path: &Path, expected: &str) -> Result<File, &'static str> {
    if path.file_name() != Some(OsStr::new(expected)) {
        return Err("installer basename does not match the selected channel");
    }
    let file = File::open(path).map_err(|_| "could not open installer")?;
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return Err("installer must be a regular file");
    }
    Ok(file)
}

fn read_bounded(path: &Path, maximum: usize) -> Result<Vec<u8>, &'static str> {
    let file = File::open(path).map_err(|_| "could not read required file")?;
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return Err("input must be a regular file");
    }
    let mut bytes = Vec::new();
    file.take(maximum as u64 + 1).read_to_end(&mut bytes).map_err(|_| "failed reading input")?;
    if bytes.is_empty() || bytes.len() > maximum {
        return Err("input file is empty or exceeds its bound");
    }
    Ok(bytes)
}

fn read_private_key() -> Result<Zeroizing<Vec<u8>>, &'static str> {
    let path = PathBuf::from(env::var_os("ANILIB_UPDATE_SIGNING_KEY_FILE").ok_or("no signing key file configured")?);
    let file = File::open(path).map_err(|_| "could not open the configured signing key file")?;
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return Err("signing key must be a regular file");
    }
    // Zeroize even on a partial read or error; never format key content or paths.
    let mut bytes = Zeroizing::new(Vec::with_capacity(4097));
    file.take(4097).read_to_end(&mut bytes).map_err(|_| "could not read the signing key")?;
    if bytes.is_empty() || bytes.len() > 4096 {
        return Err("invalid signing key size");
    }
    Ok(bytes)
}

fn read_public_key(path: &Path) -> Result<[u8; 32], &'static str> {
    let bytes = read_bounded(path, 128)?;
    let text = std::str::from_utf8(&bytes).map_err(|_| "invalid public key text")?;
    parse_public_key_hex(text).map_err(|_| "invalid public key")
}

fn write_new(path: &Path, bytes: &[u8]) -> Result<(), &'static str> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)
        .map_err(|_| "could not create output")?;
    file.write_all(bytes).and_then(|_| file.sync_all()).map_err(|_| "could not sync output")
}

fn sign(args: &[OsString]) -> Result<(), &'static str> {
    let channel = channel(&args[0])?;
    let version = version(&args[1])?;
    let release = Release {
        channel,
        version: &version,
        sequence: number(&args[2])?,
        issued_at: number(&args[3])?,
        expires_at: number(&args[4])?,
        asset_name: channel.windows_asset_name(),
    };
    let installer = named_installer(Path::new(&args[5]), release.asset_name)?;
    let public_key = read_public_key(Path::new(&args[6]))?;
    let pair = sign_release(release, installer, read_private_key()?, public_key)
        .map_err(|_| "signing failed: check pinned key, release identity, installer and key")?;
    let output = Path::new(&args[7]);
    fs::create_dir(output).map_err(|_| "output directory must be new")?;
    write_new(&output.join("update-v1.sig"), &pair.signature)?;
    // JSON is written last; if either output fails the operator must discard
    // this directory and use verify on both complete files before publishing.
    write_new(&output.join("update-v1.json"), &pair.json)?;
    println!("Prepared a signed manifest and detached signature.");
    Ok(())
}

fn verify(args: &[OsString]) -> Result<(), &'static str> {
    let channel = channel(&args[0])?;
    let installed = InstallState::new(channel, version(&args[1])?, number(&args[2])?)
        .map_err(|_| "invalid installed-version baseline")?;
    let now = number(&args[3])?;
    let name = channel.windows_asset_name();
    let installer = named_installer(Path::new(&args[4]), name)?;
    let public_key = read_public_key(Path::new(&args[5]))?;
    let pair = SignedManifest {
        json: read_bounded(Path::new(&args[6]), 16 * 1024)?,
        signature: read_bounded(Path::new(&args[7]), 64)?.try_into()
            .map_err(|_| "invalid detached signature size")?,
    };
    let version = verify_pair(channel, &installed, now, name, installer, public_key, &pair)
        .map_err(|_| "verification failed: manifest, signature, installer or release policy mismatch")?;
    println!("Verified update {version} and exact installer bytes.");
    Ok(())
}
