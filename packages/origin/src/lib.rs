//! Shared validation of central server origins.

use std::net::IpAddr;

use http::Uri;
use url::Url;

/// The supplied value is not an origin supported by the client transport.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[error("Expected an HTTPS origin or an HTTP origin with a loopback IP literal")]
pub struct InvalidOrigin;

/// An origin parsed for both the HTTP transport and configuration provenance.
pub struct Origin {
    uri: Uri,
    url: Url,
}

impl Origin {
    #[must_use]
    pub fn into_uri(self) -> Uri {
        self.uri
    }

    #[must_use]
    pub fn into_url(self) -> Url {
        self.url
    }
}

/// Validate the original spelling before a URL parser can normalize the host.
///
/// # Errors
/// Rejects credentials, paths, queries, fragments, invalid ports, and HTTP
/// hosts other than loopback IP literals.
pub fn parse(origin: &str) -> Result<Origin, InvalidOrigin> {
    let invalid = InvalidOrigin;
    let url = Url::parse(origin).map_err(|_| invalid)?;
    let uri: Uri = origin
        .parse()
        .ok()
        .or_else(|| ascii_https_origin(origin))
        .ok_or(invalid)?;
    let authority = uri.authority().ok_or(invalid)?;
    if origin.contains('#')
        || authority.as_str().contains('@')
        || authority.host().is_empty()
        || (authority.as_str() != authority.host()
            && !authority.port_u16().is_some_and(|port| port != 0))
        || uri.path() != "/"
        || uri.query().is_some()
    {
        return Err(invalid);
    }
    match uri.scheme_str() {
        Some("https") => {}
        Some("http") if loopback_literal(authority.host()) => {}
        _ => return Err(invalid),
    }
    Ok(Origin { uri, url })
}

// Configuration has always supported internationalized HTTPS hostnames. Convert
// only the hostname so the URI checks still see the original port and suffix.
fn ascii_https_origin(origin: &str) -> Option<Uri> {
    let (scheme, address) = origin.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let host_end = address.find([':', '/', '?', '#']).unwrap_or(address.len());
    let (host, suffix) = address.split_at(host_end);
    if host.is_ascii()
        || host
            .chars()
            .any(|ch| ch.is_ascii_whitespace() || ch.is_control())
    {
        return None;
    }
    let url::Host::Domain(ascii) = url::Host::parse(host).ok()? else {
        return None;
    };
    format!("{scheme}://{ascii}{suffix}").parse().ok()
}

fn loopback_literal(host: &str) -> bool {
    let address = host
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'))
        .unwrap_or(host);
    address.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}
