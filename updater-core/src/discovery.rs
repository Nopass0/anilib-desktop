//! Bound release discovery before verification, without an HTTP implementation.
//! See the transport contract in the README. No unsigned candidate is an offer.

use std::{collections::BTreeSet, io::Read};

use semver::Version;
use serde::Deserialize;

use crate::{Channel, Error as VerifyError, InstallState, Trust, VerifiedRelease, MAX_ASSET, MAX_MANIFEST, verify_manifest};

const MAX_PAGES: u8 = 4;
const PAGE_SIZE: usize = 20;
const PAGE_BYTES: u64 = 256 * 1024;
const MANIFEST_NAME: &str = "update-v1.json";
const SIGNATURE_NAME: &str = "update-v1.sig";
const REPOSITORY: &str = "Nopass0/anilib-desktop";

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Disabled,
    InvalidTrust,
    InvalidResponse,
    PayloadTooLarge,
    Io,
    InvalidListing,
    ListingIncomplete,
    AmbiguousListing,
    MissingAsset,
    WrongAsset,
    WrongResponse,
    MismatchedManifest,
    Verification(VerifyError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Listing(u8),
    Manifest,
    Signature,
}

/// A fixed initial HTTP request (GET only, no credentials), with a byte cap.
/// The transport must implement the documented redirect/timeout policy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    url: String,
    kind: Kind,
    limit: u64,
}

impl Request {
    pub fn url(&self) -> &str { &self.url }
    pub fn max_bytes(&self) -> u64 { self.limit }

    #[cfg(feature = "discovery-http")]
    pub(crate) fn listing_page(&self) -> Option<u8> {
        match self.kind { Kind::Listing(n) => Some(n), _ => None }
    }

    /// Listing requests may not redirect; asset requests are separately guarded.
    pub fn is_release_asset(&self) -> bool {
        !matches!(self.kind, Kind::Listing(_))
    }
}

/// Bounded response with evidence of the exact request it answers.
pub struct Body {
    request: Request,
    bytes: Vec<u8>,
}

/// Read at most one byte over the selected bound, even if Content-Length lies.
///
/// The transport must already validate TLS and reject forbidden redirects. Use
/// the raw, undecoded response, with HTTP decompression turned off. Github
/// list content encoding may be absent or explicitly identity only.
pub fn read_response(
    request: &Request,
    status: u16,
    content_length: Option<u64>,
    content_encoding: Option<&str>,
    input: impl Read,
) -> Result<Body, Error> {
    if status != 200 || content_encoding.is_some_and(|x| !x.eq_ignore_ascii_case("identity")){
        return Err(Error::InvalidResponse);
    }
    if content_length.is_some_and(|len| len > request.limit) {
        return Err(Error::PayloadTooLarge);
    }
    let mut bytes = Vec::new();
    input.take(request.limit + 1).read_to_end(&mut bytes).map_err(|_| Error::Io)?;
    let length = bytes.len() as u64;
    if length > request.limit {
        return Err(Error::PayloadTooLarge);
    }
    if length == 0
        || content_length.is_some_and(|len| len != length)
        || (request.is_release_asset() && length != request.limit)
    {
        return Err(Error::InvalidResponse);
    }
    Ok(Body { request: request.clone(), bytes })
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    published_at: Option<String>,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
    size: u64,
    browser_download_url: String,
}

struct Candidate {
    version: Version,
    release: Release,
}

/// A bounded state machine for pages from this one public repository only.
pub struct Listing {
    trust: Trust,
    page: u8,
    complete: bool,
    cap_hit: bool,
    seen: BTreeSet<String>,
    newest: Option<Candidate>,
}

impl Listing {
    /// Do not contact GitHub when this product lacks a trusted signing key.
    pub fn begin(trust: Trust) -> Result<Self, Error> {
        if trust.public_key.is_none() {
            return Err(Error::Disabled);
        }
        if trust.asset_name != trust.channel.windows_asset_name() {
            return Err(Error::InvalidTrust);
        }
        Ok(Self {
            trust, page: 1, complete: false, cap_hit: false,
            seen: BTreeSet::new(), newest: None,
        })
    }

    pub fn next_request(&self) -> Option<Request> {
        if self.complete || self.cap_hit {
            return None;
        }
        Some(Request {
            url: format!(
                "https://api.github.com/repos/{REPOSITORY}/releases?per_page={PAGE_SIZE}&page={}",
                self.page
            ),
            kind: Kind::Listing(self.page),
            limit: PAGE_BYTES,
        })
    }

    /// Add the expected page and explicitly report whether GitHub advertised a
    /// next page. The caller parses HTTPS response pagination; never follow the
    /// URL in a Link header. An ambiguous or malformed header must fail closed.
    pub fn ingest(&mut self, body: Body, has_next: bool) -> Result<(), Error> {
        if self.next_request().as_ref() != Some(&body.request) {
            return Err(Error::WrongResponse);
        }
        let releases: Vec<Release> = serde_json::from_slice(&body.bytes).map_err(|_| Error::InvalidListing)?;
        if releases.len() > PAGE_SIZE || (releases.len() < PAGE_SIZE && has_next) {
            return Err(Error::InvalidListing);
        }
        // A bounded plan can tolerate changing pages by stopping rather than
        // trusting potentially inconsistent duplicate releases.
        let mut seen = self.seen.clone();
        let mut best: Option<Candidate> = None;
        for release in releases {
            if release.draft
                || release.published_at.as_deref().is_none_or(str::is_empty)
                || release.prerelease != (self.trust.channel == Channel::Experimental)
            {
                continue;
            }
            let Some(version) = channel_version(self.trust.channel, &release.tag_name) else {
                continue;
            };
            if !seen.insert(release.tag_name.clone()) {
                return Err(Error::AmbiguousListing);
            }
            if best.as_ref().is_none_or(|previous| version > previous.version) {
                best = Some(Candidate { version, release });
            }
        }
        if let Some(candidate) = best {
            if self.newest.as_ref().is_none_or(|old| candidate.version > old.version) {
                self.newest = Some(candidate);
            }
        }
        self.seen = seen;
        if has_next {
            self.cap_hit = self.page == MAX_PAGES;
            self.page += 1;
        } else {
            self.complete = true;
        }
        Ok(())
    }

    /// Choose the greatest published channel version after the bounded listing.
    ///
    /// No downgrade, fallback to older signed metadata, or unsigned offer.
    /// A newer release with an incomplete publication is an error; retry later.
    pub fn choose(self, installed: &InstallState) -> Result<Option<PendingOffer>, Error> {
        if !self.complete {
            return Err(Error::ListingIncomplete);
        }
        if installed.channel != self.trust.channel || installed.trial.is_some() {
            return Err(Error::InvalidTrust);
        }
        let Some(newest) = self.newest else {
            return Ok(None);
        };
        if newest.version <= installed.highest_version {
            return Ok(None);
        }
        let manifest = asset(&newest.release, MANIFEST_NAME, MAX_MANIFEST as u64)?;
        let signature = asset(&newest.release, SIGNATURE_NAME, 64)?;
        if signature.size != 64 {
            return Err(Error::WrongAsset);
        }
        let installer = asset(&newest.release, self.trust.asset_name, MAX_ASSET)?;
        Ok(Some(PendingOffer {
            version: newest.version,
            trust: self.trust,
            manifest: Request { kind: Kind::Manifest, url: manifest.browser_download_url.clone(), limit: manifest.size },
            signature: Request { kind: Kind::Signature, url: signature.browser_download_url.clone(), limit: signature.size },
            installer_url: installer.browser_download_url.clone(),
            installer_size: installer.size,
        }))
    }
}

fn channel_version(channel: Channel, tag: &str) -> Option<Version> {
    if tag.len() > 128 {
        return None;
    }
    let prefix = match channel {
        Channel::Stable => "v",
        Channel::Experimental => "gpui-v",
    };
    let version = Version::parse(tag.strip_prefix(prefix)?).ok()?;
    (channel.accepts(&version) && channel.tag(&version) == tag).then_some(version)
}

fn asset<'a>(release: &'a Release, name: &str, limit: u64) -> Result<&'a Asset, Error> {
    let mut matches = release.assets.iter().filter(|a| a.name == name);
    let asset = matches.next().ok_or(Error::MissingAsset)?;
    if matches.next().is_some()
        || asset.state != "uploaded"
        || asset.size == 0
        || asset.size > limit
        || asset.browser_download_url
            != format!("https://github.com/{REPOSITORY}/releases/download/{}/{name}", release.tag_name)
    {
        return Err(Error::WrongAsset);
    }
    Ok(asset)
}

/// An untrusted candidate that permits only the two bounded metadata fetches.
/// This is intentionally not an installable or user-facing update.
pub struct PendingOffer {
    version: Version,
    trust: Trust,
    manifest: Request,
    signature: Request,
    installer_url: String,
    installer_size: u64,
}

impl PendingOffer {
    pub fn manifest_request(&self) -> &Request { &self.manifest }
    pub fn signature_request(&self) -> &Request { &self.signature }

    /// Return a signed release only when metadata and signature belong to
    /// these requests, and all signed installer facts match the listing.
    /// Pass current trusted UTC seconds and the currently persisted record.
    pub fn verify(
        self,
        manifest: Body,
        signature: Body,
        now: u64,
        installed: &InstallState,
    ) -> Result<VerifiedRelease, Error> {
        if manifest.request != self.manifest || signature.request != self.signature {
            return Err(Error::WrongResponse);
        }
        if installed.trial.is_some() {
            return Err(Error::InvalidTrust);
        }
        let release = verify_manifest(self.trust, &manifest.bytes, &signature.bytes, now, installed)
            .map_err(Error::Verification)?;
        if release.version() != &self.version
            || release.url() != self.installer_url
            || release.length() != self.installer_size
        {
            return Err(Error::MismatchedManifest);
        }
        Ok(release)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DOMAIN;
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use serde_json::{Value, json};

    fn version(s: &str) -> Version { Version::parse(s).unwrap() }

    fn trust(channel: Channel) -> (Ed25519KeyPair, Trust) {
        let fixture = Ed25519KeyPair::from_seed_unchecked(&[4; 32]).unwrap();
        let public_key = Some(fixture.public_key().as_ref().try_into().unwrap());
        (fixture, Trust { channel, asset_name: channel.windows_asset_name(), public_key })
    }

    fn installer(tag: &str, name: &str, bytes: u64) -> Value {
        json!({
            "name": name, "state": "uploaded", "size": bytes,
            "browser_download_url": format!("https://github.com/{REPOSITORY}/releases/download/{tag}/{name}"),
            "id": 123
        })
    }

    fn release(channel: Channel, tag: &str, wire_length: usize) -> Value {
        json!({
            "tag_name": tag,
            "draft": false,
            "prerelease": channel == Channel::Experimental,
            "published_at": "2026-12-09T20:15:00Z",
            "assets": [
                installer(tag, MANIFEST_NAME, wire_length as u64),
                installer(tag, SIGNATURE_NAME, 64),
                installer(tag, channel.windows_asset_name(), 3)
            ],
            "unrelated_api_detail": "ignored"
        })
    }

    fn signed(channel: Channel, expected: &str) -> (Vec<u8>, [u8; 64]) {
        let (key, _) = trust(channel);
        let tag = channel.tag(&version(expected));
        let name = channel.windows_asset_name();
        let json = serde_json::to_vec(&json!({
            "schema": 1,
            "channel": channel,
            "version": expected,
            "tag": tag,
            "sequence": 20,
            "issued_at": 100,
            "expires_at": 200,
            "asset_name": name,
            "asset_url": format!("https://github.com/{REPOSITORY}/releases/download/{tag}/{name}"),
            "asset_bytes": 3,
            "asset_sha256": "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        })).unwrap();
        let signature = key.sign(&[DOMAIN, &json].concat()).as_ref().try_into().unwrap();
        (json, signature)
    }

    fn page(listing: &Listing, items: &[Value]) -> Body {
        let wire = serde_json::to_vec(items).unwrap();
        read_response(&listing.next_request().unwrap(), 200, Some(wire.len() as u64), None, wire.as_slice()).unwrap()
    }

    fn choose(channel: Channel, items: &[Value]) -> Result<Option<PendingOffer>, Error> {
        let mut l = Listing::begin(trust(channel).1).unwrap();
        l.ingest(page(&l, items), false)?;
        let installed = if channel == Channel::Stable { "1.0.0" } else { "1.0.0-experimental.1" };
        let state = InstallState::new(channel, version(installed), 10).unwrap();
        l.choose(&state)
    }

    fn package_body(req: &Request, bytes: &[u8]) -> Body {
        read_response(req, 200, None, None, bytes).unwrap()
    }

    #[test]
    fn stable_selection_ignores_newer_wrong_branch_and_requires_authentic_pair() {
        let (bytes, sig) = signed(Channel::Stable, "2.0.0");
        let mut draft = release(Channel::Stable, "v9.0.0", bytes.len());
        draft["draft"] = json!(true);
        let mut bad_flag = release(Channel::Stable, "v8.0.0", bytes.len());
        bad_flag["prerelease"] = json!(true);
        let mut not_published = release(Channel::Stable, "v7.0.0", bytes.len());
        not_published["published_at"] = Value::Null;
        let pending = choose(Channel::Stable, &[
            release(Channel::Stable, "v1.2.0", bytes.len()),
            release(Channel::Experimental, "gpui-v10.0.0-experimental.4", bytes.len()),
            not_published, draft, bad_flag,
            release(Channel::Stable, "v2.0.0", bytes.len())
        ]).unwrap().unwrap();
        assert!(pending.manifest_request().url().ends_with("/v2.0.0/update-v1.json"));
        let installed = InstallState::new(Channel::Stable, version("1.0.0"), 10).unwrap();
        let m = package_body(pending.manifest_request(), &bytes);
        let s = package_body(pending.signature_request(), &sig);
        let ready = pending.verify(m, s, 150, &installed).unwrap();
        assert_eq!(ready.version(), &version("2.0.0"));
        assert_eq!(ready.length(), 3);
    }

    #[test]
    fn only_exact_experimental_tags_with_github_prerelease_flag() {
        let (wire, _) = signed(Channel::Experimental, "2.0.0-experimental.2");
        let mut bad_flag = release(Channel::Experimental, "gpui-v9.0.0-experimental.1", wire.len());
        bad_flag["prerelease"] = json!(false);
        let pending = choose(Channel::Experimental, &[
            bad_flag,
            release(Channel::Experimental, "gpui-v7.0.0-rc.1", wire.len()),
            release(Channel::Experimental, "gpui-v7.0.0-experimental.0", wire.len()),
            release(Channel::Stable, "v99.0.0", wire.len()),
            release(Channel::Experimental, "gpui-v2.0.0-experimental.2", wire.len()),
        ]).unwrap().unwrap();
        assert!(pending.signature_request().url().ends_with("/gpui-v2.0.0-experimental.2/update-v1.sig"));
    }

    #[test]
    fn incomplete_newest_fails_closed_without_fallback() {
        let old = release(Channel::Stable, "v1.1.0", 300);
        let mut incomplete = release(Channel::Stable, "v1.2.0", 300);
        incomplete["assets"].as_array_mut().unwrap().remove(1);
        assert!(matches!(choose(Channel::Stable, &[old, incomplete]), Err(Error::MissingAsset)));
        for url in [
            "http://github.com/Nopass0/anilib-desktop/releases/download/v1.2.0/update-v1.json",
            "https://github.com.example/Nopass0/anilib-desktop/releases/download/v1.2.0/update-v1.json",
            "https://github.com/Nopass0/anilib-desktop/releases/download/v1.2.0/update-v1.json?q=extra",
        ] {
            let mut malformed = release(Channel::Stable, "v1.2.0", 300);
            malformed["assets"][0]["browser_download_url"] = json!(url);
            assert!(matches!(choose(Channel::Stable, &[malformed]), Err(Error::WrongAsset)));
        }
        let mut duplicate = release(Channel::Stable, "v1.2.0", 300);
        let asset = duplicate["assets"][0].clone();
        duplicate["assets"].as_array_mut().unwrap().push(asset);
        assert!(matches!(choose(Channel::Stable, &[duplicate]), Err(Error::WrongAsset)));
    }

    #[test]
    fn rejects_tampering_cross_request_and_valid_but_mismatched_pair() {
        let (two, sig) = signed(Channel::Stable, "2.0.0");
        let current = InstallState::new(Channel::Stable, version("1.0.0"), 10).unwrap();
        let two_pending = || choose(Channel::Stable, &[release(Channel::Stable, "v2.0.0", two.len())]).unwrap().unwrap();
        let p = two_pending();
        let m = package_body(p.manifest_request(), &two);
        let mut bad_signature = sig;
        bad_signature[0] ^= 1;
        let s = package_body(p.signature_request(), &bad_signature);
        assert!(matches!(p.verify(m, s, 150, &current), Err(Error::Verification(VerifyError::InvalidSignature))));

        let alternate = || choose(Channel::Stable, &[release(Channel::Stable, "v3.0.0", two.len())]).unwrap().unwrap();
        let p = alternate();
        let m = package_body(two_pending().manifest_request(), &two);
        let s = package_body(p.signature_request(), &sig);
        assert!(matches!(p.verify(m, s, 150, &current), Err(Error::WrongResponse)));

        let p = alternate();
        let m = package_body(p.manifest_request(), &two);
        let s = package_body(p.signature_request(), &sig);
        assert!(matches!(p.verify(m, s, 150, &current), Err(Error::MismatchedManifest)));

        let mut wrong_length = release(Channel::Stable, "v2.0.0", two.len());
        wrong_length["assets"][2]["size"] = json!(4);
        let p = choose(Channel::Stable, &[wrong_length]).unwrap().unwrap();
        let m = package_body(p.manifest_request(), &two);
        let s = package_body(p.signature_request(), &sig);
        assert!(matches!(p.verify(m, s, 150, &current), Err(Error::MismatchedManifest)));
    }

    #[test]
    fn clamps_streams_and_rejects_partial_responses_or_encoding() {
        let p = choose(Channel::Stable, &[release(Channel::Stable, "v2.0.0", 100)]).unwrap().unwrap();
        let req = p.signature_request();
        assert!(matches!(read_response(req, 302, None, None, b"not fetched".as_slice()), Err(Error::InvalidResponse)));
        assert!(matches!(read_response(req, 200, Some(65), None, [0; 64].as_slice()), Err(Error::PayloadTooLarge)));
        assert!(matches!(read_response(req, 200, None, None, [0; 65].as_slice()), Err(Error::PayloadTooLarge)));
        assert!(matches!(read_response(req, 200, Some(64), None, [0; 63].as_slice()), Err(Error::InvalidResponse)));
        assert!(matches!(read_response(req, 200, None, Some("gzip"), [0; 64].as_slice()), Err(Error::InvalidResponse)));
        assert!(read_response(req, 200, Some(64), Some("identity"), [0; 64].as_slice()).is_ok());
    }

    #[test]
    fn pagination_requires_known_pages_and_fails_closed_at_cap() {
        let current = InstallState::new(Channel::Stable, version("1.0.0"), 10).unwrap();
        let mut config = trust(Channel::Stable).1;
        config.public_key = None;
        assert!(matches!(Listing::begin(config), Err(Error::Disabled)));
        let mut l = Listing::begin(trust(Channel::Stable).1).unwrap();
        let releases = (0..PAGE_SIZE).map(|i| release(Channel::Stable, &format!("v1.1.{i}"), 100)).collect::<Vec<_>>();
        let repeated = page(&l, &releases);
        l.ingest(page(&l, &releases), true).unwrap();
        assert!(matches!(l.ingest(repeated, true), Err(Error::WrongResponse)));
        assert!(matches!(l.ingest(page(&l, &releases), true), Err(Error::AmbiguousListing)));
        for i in 2..=MAX_PAGES {
            assert!(l.next_request().unwrap().url().ends_with(&format!("&page={i}")));
            let entries = (0..PAGE_SIZE).map(|j| release(Channel::Stable, &format!("v1.{i}.{j}"), 100)).collect::<Vec<_>>();
            l.ingest(page(&l, &entries), true).unwrap();
        }
        assert!(l.next_request().is_none());
        assert!(matches!(l.choose(&current), Err(Error::ListingIncomplete)));
        let mut l = Listing::begin(trust(Channel::Stable).1).unwrap();
        l.ingest(page(&l, &releases), true).unwrap();
        l.ingest(page(&l, &[release(Channel::Stable, "v2.0.0", 100)]), false).unwrap();
        assert!(l.choose(&current).unwrap().unwrap().manifest_request().url().ends_with("/v2.0.0/update-v1.json"));
    }
}
