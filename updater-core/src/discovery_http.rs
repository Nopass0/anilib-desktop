//! Anonymous blocking discovery adapter. Call on a background thread, never on
//! a UI/async runtime thread. Does not expose or fetch installer assets.

mod schedule;
pub use schedule::{CheckSchedule, Poll};

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use reqwest::{
    Url,
    blocking::{Client, Response},
    header::{self, HeaderMap, HeaderName},
    redirect::Policy,
};

use crate::{
    InstallState, Trust, VerifiedRelease,
    discovery::{self, Body, Listing, Request},
};

const REPO_LIST_PATH: &str = "/repos/Nopass0/anilib-desktop/releases";
const ASSET_HOST: &str = "release-assets.githubusercontent.com";
const API_HOST: &str = "api.github.com";
const API_VERSION: &str = "2022-11-28";
const UA: &str = "AniLib-Update-Discovery/1";
const PER_REQUEST: Duration = Duration::from_secs(8);
const CONNECT: Duration = Duration::from_secs(3);
const CHECK_BUDGET: Duration = Duration::from_secs(25);

/// Transport failures never include raw URLs, temporary CDN queries, or bodies.
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Policy(discovery::Error),
    Client,
    InvalidHeader,
    ForbiddenRedirect,
    RateLimited { retry_after_seconds: Option<u64> },
    HttpStatus(u16),
    Deadline,
    Transport,
    Clock,
}

/// Check whether a newer, signed release may be shown to the user.
///
/// No network request is made without a configured key. This checks only
/// anonymous metadata and detached signatures, not installer payloads.
/// Calling code should cache/throttle checks, request no more than once per
/// user action or reasonable interval, and suppress unsuccessful offers.
pub fn check_for_update(
    trust: Trust,
    installed: &InstallState,
) -> Result<Option<VerifiedRelease>, Error> {
    let mut listing = Listing::begin(trust).map_err(Error::Policy)?;
    if installed.channel != trust.channel || installed.trial.is_some() || installed.check(trust.channel).is_err() {
        return Err(Error::Policy(discovery::Error::InvalidTrust));
    }
    // Explicitly ignore ambient proxies, cookie jars, request retries, auth
    // and automatic redirects. Bundled WebPKI roots only.
    let client = Client::builder()
        .use_rustls_tls()
        .https_only(true)
        .no_proxy()
        .no_gzip()
        .no_brotli()
        .no_deflate()
        .no_zstd()
        .referer(false)
        .redirect(Policy::none())
        .retry(reqwest::retry::never())
        .connect_timeout(CONNECT)
        .timeout(PER_REQUEST)
        .user_agent(UA)
        .build()
        .map_err(|_| Error::Client)?;

    let deadline = Instant::now() + CHECK_BUDGET;
    while let Some(request) = listing.next_request() {
        let (body, has_next) = fetch(&client, &request, deadline)?;
        listing.ingest(body, has_next).map_err(Error::Policy)?;
    }
    let Some(candidate) = listing.choose(installed).map_err(Error::Policy)? else {
        return Ok(None);
    };
    let (manifest, _) = fetch(&client, candidate.manifest_request(), deadline)?;
    let (signature, _) = fetch(&client, candidate.signature_request(), deadline)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_| Error::Clock)?.as_secs();
    candidate.verify(manifest, signature, now, installed).map(Some).map_err(Error::Policy)
}

fn send(client: &Client, url: Url, api: bool, deadline: Instant) -> Result<Response, Error> {
    let remaining = deadline.checked_duration_since(Instant::now()).ok_or(Error::Deadline)?;
    if remaining.is_zero() {
        return Err(Error::Deadline);
    }
    let mut req = client
        .get(url)
        .timeout(remaining.min(PER_REQUEST))
        .header(header::ACCEPT_ENCODING, "identity");
    if api {
        req = req
            .header(header::ACCEPT, "application/vnd.github+json")
            .header("X-GitHub-Api-Version", API_VERSION);
    } else {
        req = req.header(header::ACCEPT, "application/octet-stream");
    }
    req.send().map_err(|error| if error.is_timeout() { Error::Deadline } else { Error::Transport })
}

fn fetch(client: &Client, request: &Request, deadline: Instant) -> Result<(Body, bool), Error> {
    // Requests can only be constructed by the bounded selector; check the
    // specific endpoint again before sending anything over the network.
    let url = plain_https(request.url()).ok_or(Error::ForbiddenRedirect)?;
    let api = !request.is_release_asset();
    if api {
        if url.host_str() != Some(API_HOST) || url.path() != REPO_LIST_PATH {
            return Err(Error::ForbiddenRedirect);
        }
    } else if url.host_str() != Some("github.com")
        || !url.path().starts_with("/Nopass0/anilib-desktop/releases/download/")
        || url.query().is_some()
    {
        return Err(Error::ForbiddenRedirect);
    }
    let mut response = send(client, url, api, deadline)?;
    if response.status().is_redirection() {
        // GitHub API must not redirect under any condition. Only a 302/307
        // from the canonical release asset can name a single CDN destination.
        if api || !matches!(response.status().as_u16(), 302 | 307) {
            return Err(Error::ForbiddenRedirect);
        }
        let location = field(response.headers(), header::LOCATION, 8192)?
            .ok_or(Error::ForbiddenRedirect)?;
        let cdn = cdn_redirect(location)?;
        drop(response);
        response = send(client, cdn, false, deadline)?;
        if response.status().is_redirection() {
            return Err(Error::ForbiddenRedirect);
        }
    }
    check_status(response.status().as_u16(), response.headers())?;
    let has_next = if api {
        github_has_next(field(response.headers(), header::LINK, 4096)?, request.listing_page().ok_or(Error::InvalidHeader)?)?
    } else {
        false
    };
    let length = field(response.headers(), header::CONTENT_LENGTH, 24)?
        .map(parse_number)
        .transpose()?;
    let encoding = field(response.headers(), header::CONTENT_ENCODING, 24)?.map(str::to_owned);
    let body = discovery::read_response(request, 200, length, encoding.as_deref(), response)
        .map_err(Error::Policy)?;
    Ok((body, has_next))
}

fn field(headers: &HeaderMap, name: HeaderName, max: usize) -> Result<Option<&str>, Error> {
    let values = headers.get_all(name);
    let mut iter = values.iter();
    let Some(value) = iter.next() else { return Ok(None) };
    if iter.next().is_some() || value.as_bytes().len() > max {
        return Err(Error::InvalidHeader);
    }
    value.to_str().map(Some).map_err(|_| Error::InvalidHeader)
}

fn parse_number(value: &str) -> Result<u64, Error> {
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::InvalidHeader);
    }
    value.parse().map_err(|_| Error::InvalidHeader)
}

fn check_status(status: u16, headers: &HeaderMap) -> Result<(), Error> {
    if status == 200 {
        return Ok(());
    }
    if status == 403 || status == 429 {
        let retry = field(headers, header::RETRY_AFTER, 64)?;
        let remaining = field(headers, HeaderName::from_static("x-ratelimit-remaining"), 24)?;
        if status == 429 || retry.is_some() || remaining == Some("0") {
            return Err(Error::RateLimited {
                retry_after_seconds: retry.and_then(|s| parse_number(s).ok()).map(|n| n.min(3600)),
            });
        }
    }
    Err(Error::HttpStatus(status))
}

fn plain_https(raw: &str) -> Option<Url> {
    if !raw.starts_with("https://") || !raw.is_ascii()
        || raw.bytes().any(|b| b.is_ascii_control() || b.is_ascii_whitespace() || b == b'\\')
    {
        return None;
    }
    let host_text = raw[8..].split(['/', '?', '#']).next()?;
    // Do not normalize ports, userinfo, IP literals or escaped authority.
    if host_text.is_empty() || host_text.ends_with('.') || host_text.contains([':', '@', '%', '[', ']']) {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    (url.scheme() == "https" && url.host_str() == Some(host_text) && url.port().is_none()
        && url.username().is_empty() && url.password().is_none() && url.fragment().is_none())
        .then_some(url)
}

fn cdn_redirect(raw: &str) -> Result<Url, Error> {
    let url = plain_https(raw).ok_or(Error::ForbiddenRedirect)?;
    // Only the currently supported GitHub release asset delivery endpoint,
    // not arbitrary *.githubusercontent.com hosts or another origin.
    if url.host_str() != Some(ASSET_HOST) || url.path() == "/" || url.query().is_none() {
        return Err(Error::ForbiddenRedirect);
    }
    Ok(url)
}

fn github_has_next(header: Option<&str>, current: u8) -> Result<bool, Error> {
    let Some(header) = header else { return Ok(false) };
    let mut relations = std::collections::BTreeSet::new();
    for entry in header.split(',') {
        let Some((raw_url, relation)) = entry.trim().split_once(">; ") else {
            return Err(Error::InvalidHeader);
        };
        let raw_url = raw_url.strip_prefix('<').ok_or(Error::InvalidHeader)?;
        let url = plain_https(raw_url).ok_or(Error::InvalidHeader)?;
        let alias = url.path().strip_prefix("/repositories/").and_then(|v| v.strip_suffix("/releases"));
        if url.host_str() != Some(API_HOST)
            || (url.path() != REPO_LIST_PATH && !alias.is_some_and(|x| parse_number(x).is_ok()))
        {
            return Err(Error::InvalidHeader);
        }
        let mut page = None;
        let mut page_size = None;
        for (key, value) in url.query_pairs() {
            match key.as_ref() {
                "page" if page.is_none() => page = Some(parse_number(&value)?),
                "per_page" if page_size.is_none() => page_size = Some(parse_number(&value)?),
                _ => return Err(Error::InvalidHeader),
            }
        }
        if page.is_none_or(|n| n == 0) || page_size != Some(20) {
            return Err(Error::InvalidHeader);
        }
        let relation = relation.strip_prefix("rel=\"").and_then(|s| s.strip_suffix('"'))
            .ok_or(Error::InvalidHeader)?;
        if !matches!(relation, "prev" | "next" | "first" | "last") || !relations.insert(relation)
            || (relation == "next" && page != Some(u64::from(current) + 1))
        {
            return Err(Error::InvalidHeader);
        }
    }
    Ok(relations.contains("next"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Channel;
    use reqwest::header::HeaderValue;
    use semver::Version;

    #[test]
    fn disabled_or_foreign_channel_never_builds_transport() {
        let installed = InstallState::new(Channel::Stable, Version::new(1, 0, 0), 10).unwrap();
        let mut trust = Trust { channel: Channel::Stable, asset_name: Channel::Stable.windows_asset_name(), public_key: None };
        assert!(matches!(check_for_update(trust, &installed), Err(Error::Policy(discovery::Error::Disabled))));
        trust.channel = Channel::Experimental;
        trust.asset_name = trust.channel.windows_asset_name();
        trust.public_key = Some([0; 32]); // non-secret fixture; not used
        assert!(matches!(check_for_update(trust, &installed), Err(Error::Policy(discovery::Error::InvalidTrust))));
    }

    #[test]
    fn only_exact_github_release_cdn_may_receive_one_redirect() {
        assert!(cdn_redirect("https://release-assets.githubusercontent.com/github-production-release-asset/1/a?token=fixture").is_ok());
        for denied in [
            "//release-assets.githubusercontent.com/file?x=y",
            "http://release-assets.githubusercontent.com/file?x=y",
            "https://release-assets.githubusercontent.com/without-parameters",
            "https://release-assets.githubusercontent.com./file?x=y",
            "https://release-assets.githubusercontent.com:443/file?x=y",
            "https://release-assets.githubusercontent.com.evil.invalid/file?x=y",
            "https://release-assets.githubusercontent.com@private.invalid/file?x=y",
            "https://name:secret@release-assets.githubusercontent.com/file?x=y",
            "https://release-assets.githubusercontent.com/file?x=y#private",
            "https://release-assets.githubusercontent.com\\@example.invalid/file?x=y",
            "https://release%2dassets.githubusercontent.com/file?x=y",
            "https://objects.githubusercontent.com/file?x=y",
            "https://127.0.0.1/file?x=y",
            "https://10.0.0.1/file?x=y",
            "https://[::1]/file?x=y",
        ] {
            assert_eq!(cdn_redirect(denied), Err(Error::ForbiddenRedirect));
        }
    }

    #[test]
    fn parses_expected_pagination_without_taking_destination_from_header() {
        assert_eq!(github_has_next(None, 1), Ok(false));
        assert_eq!(github_has_next(Some(
            "<https://api.github.com/repositories/123/releases?per_page=20&page=2>; rel=\"next\", <https://api.github.com/repositories/123/releases?page=4&per_page=20>; rel=\"last\""
        ), 1), Ok(true));
        assert_eq!(github_has_next(Some(
            "<https://api.github.com/repos/Nopass0/anilib-desktop/releases?per_page=20&page=1>; rel=\"prev\""
        ), 2), Ok(false));
        for denied in [
            "<https://api.github.com/repos/Nopass0/anilib-desktop/releases?per_page=20&page=7>; rel=\"next\"",
            "<https://private.invalid/releases?per_page=20&page=2>; rel=\"next\"",
            "<https://api.github.com/repos/other/repo/releases?per_page=20&page=2>; rel=\"next\"",
            "<https://api.github.com/repositories/not-numeric/releases?per_page=20&page=2>; rel=\"next\"",
            "<https://api.github.com/repositories/123/releases?per_page=200&page=2>; rel=\"next\"",
            "<https://api.github.com/repositories/123/releases?per_page=20&page=2&page=2>; rel=\"next\"",
            "<https://api.github.com/repositories/123/releases?per_page=20&page=2>; rel=\"alternate\"",
            "<https://api.github.com/repositories/123/releases?per_page=20&page=2>; rel=\"next",
        ] {
            assert_eq!(github_has_next(Some(denied), 1), Err(Error::InvalidHeader));
        }
    }

    #[test]
    fn duplicate_headers_and_rate_limits_fail_closed() {
        let mut headers = HeaderMap::new();
        headers.insert(header::RETRY_AFTER, HeaderValue::from_static("90"));
        assert_eq!(check_status(429, &headers), Err(Error::RateLimited { retry_after_seconds: Some(90) }));
        headers.append(header::RETRY_AFTER, HeaderValue::from_static("1"));
        assert_eq!(check_status(429, &headers), Err(Error::InvalidHeader));
        headers.clear();
        assert_eq!(check_status(403, &headers), Err(Error::HttpStatus(403)));
        assert_eq!(check_status(206, &headers), Err(Error::HttpStatus(206)));
        headers.insert("x-ratelimit-remaining", HeaderValue::from_static("0"));
        assert_eq!(check_status(403, &headers), Err(Error::RateLimited { retry_after_seconds: None }));
        headers.insert(header::CONTENT_LENGTH, HeaderValue::from_static("5, 5"));
        assert!(field(&headers, header::CONTENT_LENGTH, 24).unwrap().map(parse_number).transpose().is_err());
    }
}
