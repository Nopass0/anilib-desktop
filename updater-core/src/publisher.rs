//! Optional offline publisher primitives. No release upload or key generation.

use std::io::Read;

use ring::{
    digest::{Context, SHA256},
    signature::{Ed25519KeyPair, KeyPair},
};
use semver::Version;
use zeroize::Zeroizing;

use crate::{
    Channel, DOMAIN, Error as VerifyError, InstallState, MAX_ASSET, MAX_LIFETIME, Manifest,
    Trust, parse_sha256, verify_manifest, verify_payload,
};

/// Signed metadata staged separately from the already-built installer.
pub struct SignedManifest {
    pub json: Vec<u8>,
    pub signature: [u8; 64],
}

/// Exact release identity supplied by the operator; no timestamps are inferred.
pub struct Release<'a> {
    pub channel: Channel,
    pub version: &'a Version,
    pub sequence: u64,
    pub issued_at: u64,
    pub expires_at: u64,
    pub asset_name: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    InvalidRelease,
    InvalidKey,
    WrongKey,
    WrongAsset,
    Io,
    Verification(VerifyError),
}

/// Read a whitespace-terminated lowercase hex Ed25519 public key file.
///
/// This is the raw 32-byte trust root, not a PEM/DER SubjectPublicKeyInfo.
pub fn parse_public_key_hex(text: &str) -> Result<[u8; 32], Error> {
    parse_sha256(text.trim()).ok_or(Error::InvalidKey)
}

fn sha_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut hex = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(hex, "{byte:02x}").expect("write to String");
    }
    hex
}

fn digest_installer(mut input: impl Read) -> Result<(u64, String), Error> {
    let mut bounded = input.by_ref().take(MAX_ASSET + 1);
    let mut hash = Context::new(&SHA256);
    let mut count = 0u64;
    let mut buf = [0u8; 32 * 1024];
    loop {
        let n = match bounded.read(&mut buf) {
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(Error::Io),
            Ok(0) => break,
            Ok(n) => n,
        };
        count += n as u64;
        hash.update(&buf[..n]);
    }
    if count == 0 || count > MAX_ASSET {
        return Err(Error::WrongAsset);
    }
    Ok((count, sha_hex(hash.finish().as_ref())))
}

/// Prepare deterministic signed metadata using operator-supplied PKCS#8 DER.
///
/// This takes possession of an already-read zeroizing key buffer. The private
/// key is imported only after validating release inputs; the derived public
/// key must match the separately pinned expected channel public key. An
/// Ed25519 PKCS#8 v1 may lack a stored public key, so ring derives it and the
/// comparison still applies. No private material is returned.
pub fn sign_release(
    release: Release<'_>,
    installer: impl Read,
    der_key: Zeroizing<Vec<u8>>,
    public_key: [u8; 32],
) -> Result<SignedManifest, Error> {
    if !release.channel.accepts(release.version)
        || release.sequence == 0
        || release.expires_at <= release.issued_at
        || release.expires_at - release.issued_at > MAX_LIFETIME
    {
        return Err(Error::InvalidRelease);
    }
    if release.asset_name != release.channel.windows_asset_name() {
        return Err(Error::WrongAsset);
    }
    if der_key.is_empty() || der_key.len() > 4096 {
        return Err(Error::InvalidKey);
    }
    let signer = Ed25519KeyPair::from_pkcs8_maybe_unchecked(&der_key).map_err(|_| Error::InvalidKey)?;
    drop(der_key);
    if signer.public_key().as_ref() != public_key {
        return Err(Error::WrongKey);
    }
    let (asset_bytes, asset_sha256) = digest_installer(installer)?;
    let tag = release.channel.tag(release.version);
    let m = Manifest {
        schema: 1,
        channel: release.channel,
        version: release.version.clone(),
        asset_url: format!(
            "https://github.com/Nopass0/anilib-desktop/releases/download/{tag}/{}",
            release.asset_name,
        ),
        tag,
        sequence: release.sequence,
        issued_at: release.issued_at,
        expires_at: release.expires_at,
        asset_name: release.asset_name.to_owned(),
        asset_bytes,
        asset_sha256,
    };
    let json = serde_json::to_vec(&m).map_err(|_| Error::InvalidRelease)?;
    let signature = signer.sign(&[DOMAIN, &json].concat()).as_ref().try_into()
        .map_err(|_| Error::InvalidKey)?;
    Ok(SignedManifest { json, signature })
}

/// Verify a potentially published pair offline against local trusted settings.
///
/// Pass the local exact-named installer and an actual installed version and
/// epoch seconds, not values read from the untrusted signed pair. Verifies
/// both the release manifest and downloaded installer bytes.
pub fn verify_pair(
    channel: Channel,
    installed: &InstallState,
    now: u64,
    installer_name: &str,
    installer: impl Read,
    public_key: [u8; 32],
    pair: &SignedManifest,
) -> Result<Version, Error> {
    if installer_name != channel.windows_asset_name() {
        return Err(Error::WrongAsset);
    }
    let release = verify_manifest(
        Trust { channel, asset_name: channel.windows_asset_name(), public_key: Some(public_key) },
        &pair.json,
        &pair.signature,
        now,
        installed,
    ).map_err(Error::Verification)?;
    let version = release.version().clone();
    verify_payload(release, installer).map_err(Error::Verification)?;
    Ok(version)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::rand::SystemRandom;

    #[test]
    fn repeatable_release_pair_roundtrip_for_both_branches() {
        let fixture_key = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        let key = Ed25519KeyPair::from_pkcs8(fixture_key.as_ref()).unwrap();
        let expected = key.public_key().as_ref().try_into().unwrap();
        for (channel, old, new) in [
            (Channel::Stable, "1.2.0", "1.3.0"),
            (Channel::Experimental, "1.3.0-experimental.1", "1.3.0-experimental.2"),
        ] {
            let old = Version::parse(old).unwrap();
            let new = Version::parse(new).unwrap();
            let name = channel.windows_asset_name();
            let installer = b"not an executable, only a fixture".as_slice();
            let sign = || sign_release(
                Release { channel, version: &new, sequence: 3, issued_at: 100, expires_at: 200, asset_name: name },
                installer, Zeroizing::new(fixture_key.as_ref().to_vec()), expected,
            ).unwrap();
            let a = sign();
            let b = sign();
            assert_eq!(a.json, b.json);
            assert_eq!(a.signature, b.signature);
            let installed = InstallState::new(channel, old, 2).unwrap();
            assert_eq!(verify_pair(channel, &installed, 150, name, installer, expected, &a).unwrap(), new);
            assert_eq!(
                verify_pair(channel, &installed, 150, name, b"tampered".as_slice(), expected, &a),
                Err(Error::Verification(VerifyError::WrongPayload))
            );
            assert_eq!(
                verify_pair(channel, &installed, 150, "other.exe", installer, expected, &a),
                Err(Error::WrongAsset)
            );
            assert!(matches!(sign_release(
                Release { channel, version: &new, sequence: 3, issued_at: 100, expires_at: 200, asset_name: name },
                installer, Zeroizing::new(fixture_key.as_ref().to_vec()), [0; 32],
            ), Err(Error::WrongKey)));
        }
    }
}
