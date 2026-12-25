//! Fail-closed verification and activation planning for AniLib releases.
//!
//! This library does not make HTTP requests, run installers, or write to an
//! installation. The host must isolate the staging directory and persist its
//! activation record before attempting the first launch.

use std::io::Read;

use ring::{
    digest::{Context, SHA256},
    signature::{ED25519, UnparsedPublicKey},
};
use semver::Version;
use serde::{Deserialize, Serialize};

#[cfg(feature = "publisher")]
pub mod publisher;
#[cfg(feature = "discovery")]
pub mod discovery;
#[cfg(feature = "discovery-http")]
pub mod discovery_http;

#[cfg(any(unix, windows))]
pub mod state_store;
/// Bounded, in-memory response format for a future private trial channel.
pub mod readiness;
pub mod trial_supervisor;

const MAX_MANIFEST: usize = 16 * 1024;
const MAX_ASSET: u64 = 512 * 1024 * 1024;
const MAX_LIFETIME: u64 = 31 * 24 * 60 * 60;
const DOMAIN: &[u8] = b"AniLib/update-manifest/v1\0";

/// Immutable update channel selected by the installed product, not the server.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Channel {
    Stable,
    Experimental,
}

impl Channel {
    /// Exact unversioned public Windows installer basename for this product.
    pub const fn windows_asset_name(self) -> &'static str {
        match self {
            Self::Stable => "AniLib-Setup.exe",
            Self::Experimental => "AniLib-GPUI-Nightly-Setup.exe",
        }
    }

    fn accepts(self, version: &Version) -> bool {
        if !version.build.is_empty() {
            return false;
        }
        match self {
            Self::Stable => version.pre.is_empty(),
            Self::Experimental => version
                .pre
                .as_str()
                .strip_prefix("experimental.")
                .is_some_and(|n| n.parse::<u64>().is_ok_and(|value| value > 0)),
        }
    }

    fn tag(self, version: &Version) -> String {
        match self {
            Self::Stable => format!("v{version}"),
            Self::Experimental => format!("gpui-v{version}"),
        }
    }
}

/// Publisher trust rooted in a key and exact installer name embedded at build.
///
/// A missing or invalid key disables updates; do not fetch the key remotely.
#[derive(Clone, Copy)]
pub struct Trust {
    pub channel: Channel,
    pub asset_name: &'static str,
    pub public_key: Option<[u8; 32]>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Disabled,
    InvalidSignature,
    InvalidManifest,
    WrongChannel,
    WrongAsset,
    InvalidTime,
    Replay,
    NotAnUpgrade,
    WrongPayload,
    Io,
    Busy,
    InvalidActivation,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema: u8,
    channel: Channel,
    version: Version,
    tag: String,
    sequence: u64,
    issued_at: u64,
    expires_at: u64,
    asset_name: String,
    asset_url: String,
    asset_bytes: u64,
    asset_sha256: String,
}

/// A release verified against a specific installed product and trusted key.
///
/// Private fields prevent callers from fabricating a validated release.
#[derive(Debug)]
pub struct VerifiedRelease {
    channel: Channel,
    version: Version,
    sequence: u64,
    issued_at: u64,
    expires_at: u64,
    trusted_key: [u8; 32],
    asset_name: &'static str,
    url: String,
    length: u64,
    sha256: [u8; 32],
}

/// Display-only data, without an installer URL or authority to download.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UpdateNotice {
    channel: Channel,
    version: Version,
}

impl UpdateNotice {
    /// Return the verified product channel for the update label.
    pub fn channel(&self) -> Channel { self.channel }

    /// Return the version to display; this is not an installation token.
    pub fn version(&self) -> &Version { &self.version }
}

impl VerifiedRelease {
    pub fn version(&self) -> &Version {
        &self.version
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn length(&self) -> u64 {
        self.length
    }

    /// Check whether the signed validity window includes trusted UTC epoch
    /// seconds `now`. Issuance is inclusive and expiry is exclusive.
    ///
    /// Returns [Error::InvalidTime] for an expired release or a clock before
    /// issuance. This does not check current installation state or trust
    /// changes: verify the manifest again after a trust change.
    pub fn require_fresh(&self, now: u64) -> Result<(), Error> {
        validate_window(self.issued_at, self.expires_at, now)
    }

    /// Derive a label for the current UI state, not an install decision.
    ///
    /// Pass current UTC epoch seconds and the latest installation snapshot
    /// at presentation time alongside the currently configured trust.
    /// A disabled checker, changed trust, mismatched channels, an active trial,
    /// invalid local records, already accepted versions or sequences, and stale metadata yield no notice.
    /// The UI must derive it again when the clock or install state changes.
    pub fn notice_at(&self, trust: Trust, now: u64, installed: &InstallState) -> Option<UpdateNotice> {
        if trust.channel != self.channel
            || trust.public_key != Some(self.trusted_key)
            || trust.asset_name != self.asset_name
            || installed.check(self.channel).is_err()
            || installed.trial.is_some()
            || self.sequence <= installed.highest_sequence
            || self.version <= installed.highest_version
            || self.require_fresh(now).is_err()
        {
            return None;
        }
        Some(UpdateNotice { channel: self.channel, version: self.version.clone() })
    }
}

fn validate_window(issued_at: u64, expires_at: u64, now: u64) -> Result<(), Error> {
    if issued_at > now || expires_at <= now
        || expires_at.saturating_sub(issued_at) > MAX_LIFETIME
    {
        Err(Error::InvalidTime)
    } else {
        Ok(())
    }
}

/// Verify the detached raw 64-byte signature before interpreting the JSON.
///
/// The signing input is the exact domain bytes followed by exact JSON bytes.
/// `now` is UTC epoch seconds from the trusted local system clock. Reverify
/// before using stale cached metadata. `installed` must persist across restart.
pub fn verify_manifest(
    trust: Trust,
    json: &[u8],
    detached_signature: &[u8],
    now: u64,
    installed: &InstallState,
) -> Result<VerifiedRelease, Error> {
    let key = trust.public_key.ok_or(Error::Disabled)?;
    if json.is_empty() || json.len() > MAX_MANIFEST {
        return Err(Error::InvalidManifest);
    }
    if detached_signature.len() != 64 {
        return Err(Error::InvalidSignature);
    }
    let mut signed = Vec::with_capacity(DOMAIN.len() + json.len());
    signed.extend_from_slice(DOMAIN);
    signed.extend_from_slice(json);
    UnparsedPublicKey::new(&ED25519, key)
        .verify(&signed, detached_signature)
        .map_err(|_| Error::InvalidSignature)?;
    let m: Manifest = serde_json::from_slice(json).map_err(|_| Error::InvalidManifest)?;
    if m.schema != 1 || m.sequence == 0 {
        return Err(Error::InvalidManifest);
    }
    if m.channel != trust.channel
        || m.channel != installed.channel
        || !m.channel.accepts(&m.version)
        || !m.channel.accepts(&installed.active)
        || m.tag != m.channel.tag(&m.version)
    {
        return Err(Error::WrongChannel);
    }
    validate_window(m.issued_at, m.expires_at, now)?;
    if m.sequence <= installed.highest_sequence {
        return Err(Error::Replay);
    }
    if m.version <= installed.highest_version {
        return Err(Error::NotAnUpgrade);
    }
    if trust.asset_name.is_empty()
        || !trust.asset_name.ends_with(".exe")
        || !trust.asset_name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        || m.asset_name != trust.asset_name
        || m.asset_bytes == 0
        || m.asset_bytes > MAX_ASSET
    {
        return Err(Error::WrongAsset);
    }
    let expected_url = format!(
        "https://github.com/Nopass0/anilib-desktop/releases/download/{}/{}",
        m.tag, trust.asset_name
    );
    if m.asset_url != expected_url {
        return Err(Error::WrongAsset);
    }
    Ok(VerifiedRelease {
        channel: m.channel,
        version: m.version,
        sequence: m.sequence,
        issued_at: m.issued_at,
        expires_at: m.expires_at,
        trusted_key: key,
        asset_name: trust.asset_name,
        url: expected_url,
        length: m.asset_bytes,
        sha256: parse_sha256(&m.asset_sha256).ok_or(Error::InvalidManifest)?,
    })
}

fn parse_sha256(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64 {
        return None;
    }
    fn nibble(b: u8) -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            _ => None,
        }
    }
    let mut hash = [0; 32];
    for (i, pair) in hex.as_bytes().chunks_exact(2).enumerate() {
        hash[i] = (nibble(pair[0])? << 4) | nibble(pair[1])?;
    }
    Some(hash)
}

/// Proof of byte verification, used to plan activation. The host must still
/// prevent staging replacement between verification and activation.
#[derive(Debug)]
pub struct VerifiedPayload {
    release: VerifiedRelease,
}

/// Verify the exact signed size and SHA-256 of a staged payload as a stream.
///
/// At most size + 1 bytes are read; the input should be a file opened from a
/// private staging directory. This function does not execute or reopen it.
pub fn verify_payload(
    release: VerifiedRelease,
    mut payload: impl Read,
) -> Result<VerifiedPayload, Error> {
    let mut bounded = payload.by_ref().take(release.length + 1);
    let mut context = Context::new(&SHA256);
    let mut count = 0u64;
    let mut buf = [0u8; 32 * 1024];
    loop {
        let n = match bounded.read(&mut buf) {
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(Error::Io),
            Ok(0) => break,
            Ok(n) => n,
        };
        context.update(&buf[..n]);
        count += n as u64;
    }
    if count != release.length || context.finish().as_ref() != release.sha256 {
        return Err(Error::WrongPayload);
    }
    Ok(VerifiedPayload { release })
}

/// One atomic persisted launcher record; application files remain in versioned slots.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct InstallState {
    channel: Channel,
    active: Version,
    highest_sequence: u64,
    highest_version: Version,
    trial: Option<Trial>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
struct Trial {
    version: Version,
    phase: Phase,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Phase {
    Staged,
    Started,
}

impl InstallState {
    /// Initialize a record for an existing trusted installation.
    pub fn new(channel: Channel, active: Version, highest_sequence: u64) -> Result<Self, Error> {
        if !channel.accepts(&active) {
            return Err(Error::WrongChannel);
        }
        Ok(Self { channel, highest_version: active.clone(), active, highest_sequence, trial: None })
    }

    pub fn active(&self) -> &Version {
        &self.active
    }

    /// Load and validate trusted local launcher state; fail closed on bad input.
    pub fn restore(bytes: &[u8], channel: Channel) -> Result<Self, Error> {
        if bytes.len() > MAX_MANIFEST {
            return Err(Error::InvalidActivation);
        }
        let s: Self = serde_json::from_slice(bytes).map_err(|_| Error::InvalidActivation)?;
        s.check(channel)?;
        Ok(s)
    }

    fn check(&self, channel: Channel) -> Result<(), Error> {
        if self.channel != channel
            || !channel.accepts(&self.active)
            || !channel.accepts(&self.highest_version)
            || self.highest_version < self.active
            || (self.highest_sequence == 0 && self.highest_version != self.active)
            || self.trial.as_ref().is_some_and(|t|
                !channel.accepts(&t.version) || t.version <= self.active
                    || t.version != self.highest_version || self.highest_sequence == 0
            )
        {
            return Err(Error::InvalidActivation);
        }
        Ok(())
    }

    /// Plan a one-shot launch without replacing the working application.
    ///
    /// Persist the returned record atomically after the immutable inactive slot
    /// is synced. Sample `now` from the trusted local UTC epoch clock after
    /// download and verification, directly before staging. An expired release
    /// cannot advance anti-replay state. An already accepted local trial is
    /// a distinct persisted decision; the manifest does not expire that trial.
    /// Do not touch the active slot or migrate its user data in place.
    pub fn stage(&self, payload: VerifiedPayload, now: u64) -> Result<Self, Error> {
        if self.trial.is_some() {
            return Err(Error::Busy);
        }
        let r = payload.release;
        r.require_fresh(now)?;
        if r.channel != self.channel {
            return Err(Error::WrongChannel);
        }
        if r.sequence <= self.highest_sequence {
            return Err(Error::Replay);
        }
        if r.version <= self.highest_version {
            return Err(Error::NotAnUpgrade);
        }
        let mut staged = self.clone();
        staged.highest_sequence = r.sequence;
        staged.highest_version = r.version.clone();
        staged.trial = Some(Trial { version: r.version, phase: Phase::Staged });
        Ok(staged)
    }

    /// Return the trial target and the record to persist *before* launching it.
    pub fn start_trial(&self) -> Result<(Self, Version), Error> {
        match &self.trial {
            Some(Trial { version, phase: Phase::Staged }) => {
                let mut started = self.clone();
                started.trial = Some(Trial { version: version.clone(), phase: Phase::Started });
                Ok((started, version.clone()))
            }
            _ => Err(Error::InvalidActivation),
        }
    }

    /// Confirm only after a bounded process-specific startup health handshake.
    pub fn confirm(&self, version: &Version) -> Result<Self, Error> {
        match &self.trial {
            Some(Trial { version: expected, phase: Phase::Started }) if version == expected => {
                Ok(Self { active: version.clone(), trial: None, ..self.clone() })
            }
            _ => Err(Error::InvalidActivation),
        }
    }

    /// Drop an interrupted or failed trial, keeping both active and anti-replay state.
    pub fn rollback(&self) -> Self {
        Self { trial: None, ..self.clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use serde_json::{Value, json};

    const CLOCK: u64 = 500;
    const ASSET: &str = "AniLib-Setup-x64.exe";
    const GPUI: &str = "AniLib-GPUI-Setup-x64.exe";
    const FIXTURE: &[u8] = b"abc";
    const HASH: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    fn versions() -> InstallState {
        InstallState::new(Channel::Stable, version("1.0.0"), 10).unwrap()
    }

    fn version(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    fn signer() -> (Ed25519KeyPair, Trust) {
        // Deterministic disposable key, used exclusively in unit tests.
        let key = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let public_key = Some(key.public_key().as_ref().try_into().unwrap());
        (key, Trust { channel: Channel::Stable, asset_name: ASSET, public_key })
    }

    fn manifest(channel: Channel, version: &str, sequence: u64, asset_name: &str) -> Value {
        let tag = channel.tag(&Version::parse(version).unwrap());
        json!({
            "schema": 1, "channel": channel, "version": version, "tag": tag,
            "sequence": sequence, "issued_at": 400, "expires_at": 600,
            "asset_name": asset_name,
            "asset_url": format!("https://github.com/Nopass0/anilib-desktop/releases/download/{tag}/{asset_name}"),
            "asset_bytes": FIXTURE.len(),
            "asset_sha256": HASH
        })
    }

    fn trusted() -> Value {
        manifest(Channel::Stable, "1.1.0", 11, ASSET)
    }

    fn sign(key: &Ed25519KeyPair, wire: &[u8]) -> Vec<u8> {
        key.sign(&[DOMAIN, wire].concat()).as_ref().to_vec()
    }

    fn verify(m: Value, installed: &InstallState) -> Result<VerifiedRelease, Error> {
        let (key, t) = signer();
        let wire = serde_json::to_vec(&m).unwrap();
        verify_manifest(t, &wire, &sign(&key, &wire), CLOCK, installed)
    }

    #[test]
    fn display_notice_rechecks_exact_trust_and_signed_time_without_install_authority() {
        let installed = versions();
        let (_, trust) = signer();
        let release = verify(trusted(), &installed).unwrap();
        for now in [400, 599] {
            let label = release.notice_at(trust, now, &installed).unwrap();
            assert_eq!(label.channel(), Channel::Stable);
            assert_eq!(label.version(), &version("1.1.0"));
        }
        for now in [399, 600] {
            assert!(release.notice_at(trust, now, &installed).is_none());
        }
        for changed in [
            Trust { public_key: None, ..trust },
            Trust { public_key: Some([9; 32]), ..trust },
            Trust { asset_name: GPUI, ..trust },
            Trust { channel: Channel::Experimental, ..trust },
        ] {
            assert!(release.notice_at(changed, CLOCK, &installed).is_none());
        }
    }

    #[test]
    fn offline_notice_projection_matches_the_settings_fixture() {
        let installed = versions();
        let (_, trust) = signer();
        let release = verify(trusted(), &installed).unwrap();
        let view = json!({
            "available": release.notice_at(trust, CLOCK, &installed),
            "unavailable": release.notice_at(trust, 600, &installed),
        });
        let expected: Value = serde_json::from_str(
            include_str!("../tests/fixtures/notice-display.json")
        ).unwrap();
        assert_eq!(view, expected);
    }

    #[test]
    fn checked_notice_is_not_replayed_after_trial_acceptance_or_rollback() {
        let installed = versions();
        let (_, trust) = signer();
        let candidate = verify(trusted(), &installed).unwrap();
        assert!(candidate.notice_at(trust, CLOCK, &installed).is_some());
        let payload = verify_payload(verify(trusted(), &installed).unwrap(), FIXTURE).unwrap();
        let staged = installed.stage(payload, CLOCK).unwrap();
        assert!(candidate.notice_at(trust, CLOCK, &staged).is_none());
        let restored = staged.rollback();
        assert_eq!(restored.active(), installed.active());
        assert!(candidate.notice_at(trust, CLOCK, &restored).is_none());
        let later = InstallState::new(Channel::Stable, version("2.0.0"), 10).unwrap();
        assert!(candidate.notice_at(trust, CLOCK, &later).is_none());
        let other = InstallState::new(Channel::Experimental, version("1.0.0-experimental.1"), 10).unwrap();
        assert!(candidate.notice_at(trust, CLOCK, &other).is_none());
    }

    #[test]
    fn validates_detached_signature_before_parsing_metadata() {
        let (key, mut t) = signer();
        let mut wire = serde_json::to_vec(&trusted()).unwrap();
        let signature = sign(&key, &wire);
        let installed = versions();
        assert!(verify_manifest(t, &wire, &signature, CLOCK, &installed).is_ok());
        wire.push(b' ');
        assert_eq!(verify_manifest(t, &wire, &signature, CLOCK, &installed).unwrap_err(), Error::InvalidSignature);
        t.public_key = Some([9; 32]);
        assert_eq!(verify_manifest(t, &wire, &sign(&key, &wire), CLOCK, &installed).unwrap_err(), Error::InvalidSignature);
        t.public_key = None;
        assert_eq!(verify_manifest(t, &wire, &[], CLOCK, &installed).unwrap_err(), Error::Disabled);
    }

    #[test]
    fn rejects_cross_channel_versions_tags_and_assets() {
        let mut m = trusted();
        m["tag"] = json!("gpui-v1.1.0");
        assert_eq!(verify(m, &versions()).unwrap_err(), Error::WrongChannel);
        let mut m = trusted();
        m["asset_name"] = json!(GPUI);
        assert_eq!(verify(m, &versions()).unwrap_err(), Error::WrongAsset);
        for url in [
            "http://github.com/Nopass0/anilib-desktop/releases/download/v1.1.0/AniLib-Setup-x64.exe",
            "https://github.com/Nopass0/other/releases/download/v1.1.0/AniLib-Setup-x64.exe",
            "https://github.com@evil.invalid/Nopass0/anilib-desktop/releases/download/v1.1.0/AniLib-Setup-x64.exe",
            "https://github.com/Nopass0/anilib-desktop/releases/download/v1.1.0/AniLib-Setup-x64.exe?next=untrusted",
        ] {
            let mut m = trusted();
            m["asset_url"] = json!(url);
            assert_eq!(verify(m, &versions()).unwrap_err(), Error::WrongAsset);
        }
        let m = manifest(Channel::Experimental, "1.1.0-experimental.1", 11, GPUI);
        assert_eq!(verify(m.clone(), &versions()).unwrap_err(), Error::WrongChannel);
        let (key, mut trust) = signer();
        trust.channel = Channel::Experimental;
        trust.asset_name = GPUI;
        let installed = InstallState::new(Channel::Experimental, version("1.0.0-experimental.1"), 10).unwrap();
        let wire = serde_json::to_vec(&m).unwrap();
        assert!(verify_manifest(trust, &wire, &sign(&key, &wire), CLOCK, &installed).is_ok());
        for v in ["1.1.0", "1.1.0-rc.1", "1.1.0-experimental.0", "1.1.0-experimental.1+meta"] {
            let wire = serde_json::to_vec(&manifest(Channel::Experimental, v, 11, GPUI)).unwrap();
            assert_eq!(verify_manifest(trust, &wire, &sign(&key, &wire), CLOCK, &installed).unwrap_err(), Error::WrongChannel);
        }
    }

    #[test]
    fn rejects_expired_replayed_and_noncanonical_metadata() {
        for (field, value, expected) in [
            ("schema", json!(2), Error::InvalidManifest),
            ("sequence", json!(10), Error::Replay),
            ("version", json!("1.1.0+bad"), Error::WrongChannel),
            ("issued_at", json!(501), Error::InvalidTime),
            ("expires_at", json!(CLOCK), Error::InvalidTime),
            ("expires_at", json!(MAX_LIFETIME + CLOCK), Error::InvalidTime),
            ("asset_sha256", json!(HASH.to_ascii_uppercase()), Error::InvalidManifest),
            ("asset_bytes", json!(MAX_ASSET + 1), Error::WrongAsset),
            ("unknown", json!(true), Error::InvalidManifest),
        ] {
            let mut m = trusted();
            m[field] = value;
            assert_eq!(verify(m, &versions()).unwrap_err(), expected);
        }
        assert_eq!(
            verify(manifest(Channel::Stable, "0.9.0", 11, ASSET), &versions()).unwrap_err(),
            Error::NotAnUpgrade
        );
        let (key, t) = signer();
        let wire = serde_json::to_vec(&trusted()).unwrap();
        let mut duplicate = b"{\"schema\":1,".to_vec();
        duplicate.extend_from_slice(&wire[1..]);
        assert_eq!(
            verify_manifest(t, &duplicate, &sign(&key, &duplicate), CLOCK, &versions()).unwrap_err(),
            Error::InvalidManifest
        );
        assert_eq!(
            verify_manifest(t, &vec![0; MAX_MANIFEST + 1], &[], CLOCK, &versions()).unwrap_err(),
            Error::InvalidManifest
        );
    }

    #[test]
    fn verifies_exact_stream_length_and_digest() {
        for incorrect in [b"ab".as_slice(), b"abcd".as_slice(), b"xyz".as_slice()] {
            let r = verify(trusted(), &versions()).unwrap();
            assert_eq!(verify_payload(r, incorrect).unwrap_err(), Error::WrongPayload);
        }
        let r = verify(trusted(), &versions()).unwrap();
        assert_eq!(r.length(), 3);
        assert!(verify_payload(r, FIXTURE).is_ok());
    }

    #[test]
    fn signed_window_is_rechecked_after_payload_verification() {
        let installed = versions();
        for (now, expected) in [(399, false), (400, true), (599, true), (600, false), (601, false)] {
            let release = verify(trusted(), &installed).unwrap();
            assert_eq!(release.require_fresh(now).is_ok(), expected);
            let payload = verify_payload(release, FIXTURE).unwrap();
            let result = installed.stage(payload, now);
            if expected {
                let staged = result.unwrap();
                assert_eq!(staged.active(), installed.active());
                assert_eq!(staged.highest_sequence, 11);
            } else {
                assert_eq!(result.unwrap_err(), Error::InvalidTime);
                assert!(verify(trusted(), &installed).is_ok());
            }
        }
    }

    #[test]
    fn persisted_trial_is_one_shot_and_rollback_blocks_replay() {
        let installed = versions();
        let verified = verify_payload(verify(trusted(), &installed).unwrap(), FIXTURE).unwrap();
        let staged = installed.stage(verified, CLOCK).unwrap();
        assert_eq!(staged.active(), &version("1.0.0"));
        assert_eq!(staged.confirm(&version("1.1.0")).unwrap_err(), Error::InvalidActivation);
        let (started, next) = staged.start_trial().unwrap();
        assert_eq!(next, version("1.1.0"));
        let bytes = serde_json::to_vec(&started).unwrap();
        assert_eq!(InstallState::restore(&bytes, Channel::Experimental).unwrap_err(), Error::InvalidActivation);
        let restored = InstallState::restore(&bytes, Channel::Stable).unwrap();
        assert_eq!(restored.start_trial().unwrap_err(), Error::InvalidActivation);
        assert_eq!(restored.confirm(&version("9.0.0")).unwrap_err(), Error::InvalidActivation);
        assert_eq!(restored.confirm(&next).unwrap().active(), &next);
        let rolled_back = restored.rollback();
        assert_eq!(rolled_back.active(), installed.active());
        assert_eq!(verify(trusted(), &rolled_back).unwrap_err(), Error::Replay);
        assert_eq!(
            verify(manifest(Channel::Stable, "1.0.1", 12, ASSET), &rolled_back).unwrap_err(),
            Error::NotAnUpgrade
        );
        assert!(verify(manifest(Channel::Stable, "1.1.1", 12, ASSET), &rolled_back).is_ok());
    }
}
