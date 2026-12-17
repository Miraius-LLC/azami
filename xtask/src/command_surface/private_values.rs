//! Recognize private values in public text without copying them into diagnostics.

use std::{
    collections::BTreeSet,
    net::{IpAddr, Ipv4Addr},
};

const SEPARATORS: &[char] = &['=', ',', ';', '?', '#', '*', '(', ')'];

pub(super) fn forms(line: &str) -> BTreeSet<&'static str> {
    let mut found = BTreeSet::new();
    let delimiters = "`\"'<>{}|、。：「」『』（）";
    for mut token in
        line.split(|character: char| character.is_whitespace() || delimiters.contains(character))
    {
        while !token.is_empty() {
            // Keep query and fragment contents together until the URL ends.
            let (plain, url) = split_url(token);
            for word in plain.split(SEPARATORS) {
                scan_bare(normalize(word), &mut found);
            }
            let Some((scheme, rest)) = url else {
                break;
            };
            let (location, tail) = url_span(rest);
            scan_url(scheme, location, &mut found);
            token = tail;
        }
    }
    found
}

fn url_span(rest: &str) -> (&str, &str) {
    // A closing parenthesis with no opening parenthesis in the URL ends a Markdown link.
    let mut depth = 0;
    rest.match_indices(['(', ')'])
        .find(|(_, delimiter)| {
            depth += if *delimiter == "(" { 1 } else { -1 };
            depth < 0
        })
        .map_or((rest, ""), |(end, _)| (&rest[..end], &rest[end + 1..]))
}

fn scan_url(scheme: &str, location: &str, found: &mut BTreeSet<&'static str>) {
    let location = location.split(['?', '#']).next().unwrap_or(location);
    let authority = location.split('/').next().unwrap_or(location);
    let endpoint = authority.rsplit('@').next().unwrap_or(authority);
    let (host, _) = endpoint_parts(normalize(endpoint));
    scan_host(host, found);
    if scheme.eq_ignore_ascii_case("file") && home_path(&location[authority.len()..]) {
        found.insert("user home path");
    }
}

fn split_url(token: &str) -> (&str, Option<(&str, &str)>) {
    let token = normalize(token);
    if let Some((prefix, rest)) = token.split_once("://") {
        let start = prefix
            .rfind(|character| character == '[' || SEPARATORS.contains(&character))
            .map_or(0, |index| index + 1);
        let scheme = prefix[start..].trim_start_matches('_');
        if scheme
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphabetic)
            && scheme
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.'))
        {
            return (&prefix[..start], Some((scheme, rest)));
        }
    }
    (token, None)
}

fn normalize(token: &str) -> &str {
    let token = token.trim_end_matches(['.', ',', ';', '*']);
    if token.starts_with('_') && token.ends_with('_') {
        token.trim_matches('_')
    } else {
        token
    }
}

fn scan_bare(token: &str, found: &mut BTreeSet<&'static str>) {
    if home_path(token) {
        found.insert("user home path");
    }
    let endpoint = match token.split_once('@') {
        Some((user, endpoint)) if !user.contains([':', '/']) => endpoint,
        _ => token,
    };
    let (host, suffix) = endpoint_parts(endpoint);
    scan_host(host, found);
    if suffix.is_some_and(home_path) && (dns_labels(host.trim_end_matches('.')) || ip(host).is_ok())
    {
        found.insert("user home path");
    }
}

fn scan_host(host: &str, found: &mut BTreeSet<&'static str>) {
    if private_ip(host) {
        found.insert("private IP address");
    } else if private_dns_name(host) {
        found.insert("private hostname");
    }
}

fn home_path(token: &str) -> bool {
    let token = token.trim_start_matches('[');
    let path = token.strip_prefix("file://").unwrap_or(token);
    let Some(rest) = path
        .strip_prefix("/Users/")
        .or_else(|| path.strip_prefix("/home/"))
    else {
        return false;
    };
    let account = rest
        .split('/')
        .next()
        .unwrap_or_default()
        .trim_end_matches(['.', ':', ']']);
    !account.is_empty()
        && !matches!(account, "example" | "user" | "username")
        && account
            .chars()
            .all(|character| character.is_alphanumeric() || matches!(character, '-' | '_' | '.'))
}

fn endpoint_parts(endpoint: &str) -> (&str, Option<&str>) {
    if let Some(bracketed) = endpoint.strip_prefix('[')
        && let Some((host, suffix)) = bracketed.split_once(']')
    {
        return (host, suffix.strip_prefix(':'));
    }
    let authority = endpoint.split('/').next().unwrap_or(endpoint);
    if let Some((host, suffix)) = endpoint.split_once(':')
        && !host.contains('/')
        && !matches!(ip(authority), Ok(IpAddr::V6(_)))
    {
        return (host.trim_end_matches('.'), Some(suffix));
    }
    (authority.trim_end_matches(['.', ']']), None)
}

fn private_dns_name(host: &str) -> bool {
    if !host.contains('.') {
        return false;
    }
    let host = host.to_ascii_lowercase();
    [".local", ".internal", ".lan", ".home.arpa", ".ts.net"]
        .iter()
        .any(|suffix| host.ends_with(suffix) && host.len() > suffix.len())
        && dns_labels(&host)
}

fn dns_labels(host: &str) -> bool {
    host.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    })
}

fn ip(host: &str) -> Result<IpAddr, std::net::AddrParseError> {
    host.split_once('%')
        .map_or(host, |(address, _)| address)
        .parse()
}

fn private_ip(host: &str) -> bool {
    match ip(host) {
        Ok(IpAddr::V4(ip)) => private_ipv4(ip),
        Ok(IpAddr::V6(ip)) => {
            ip.is_unique_local()
                || ip.is_unicast_link_local()
                || ip.to_ipv4_mapped().is_some_and(private_ipv4)
        }
        Err(_) => false,
    }
}

fn private_ipv4(ip: Ipv4Addr) -> bool {
    let [first, second, ..] = ip.octets();
    ip.is_private() || ip.is_link_local() || (first == 100 && (64..=127).contains(&second))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_private_values_in_commands_links_and_prose() {
        for (text, form) in [
            (
                "OUT='/Users/sample-account/My Documents/log'",
                "user home path",
            ),
            (
                "See [/home/sample-account](file:///home/sample-account/log).",
                "user home path",
            ),
            ("https://sample-host.LOCAL.:8443/", "private hostname"),
            (
                "postgresql://role@db.internal:5432/example",
                "private hostname",
            ),
            ("**sample-host.lan**", "private hostname"),
            ("sample-host.home.arpa", "private hostname"),
            ("sample-host.example.ts.net", "private hostname"),
            ("接続先（sample-host.internal）。", "private hostname"),
            ("10.1.2.3,", "private IP address"),
            ("172.16.0.1", "private IP address"),
            ("192.168.1.2", "private IP address"),
            ("100.64.0.1:7420", "private IP address"),
            ("169.254.1.2", "private IP address"),
            ("https://[fd00::1]:7420/", "private IP address"),
            ("fe80::1%example", "private IP address"),
            ("::ffff:10.1.2.3", "private IP address"),
        ] {
            assert_eq!(forms(text), BTreeSet::from([form]), "{text}");
        }
    }

    #[test]
    fn handles_markdown_emphasis_and_scp_without_losing_ipv6_or_account_names() {
        let hostname = BTreeSet::from(["private hostname"]);
        let home = BTreeSet::from(["user home path"]);
        assert_eq!(
            forms("_sample-host.internal_ and __sample-host.lan__"),
            hostname
        );
        assert_eq!(
            forms("scp archive.tgz operator@sample-host.internal:incoming/"),
            hostname
        );
        assert_eq!(
            forms("scp sample-host.internal:/home/sample_account/file ."),
            BTreeSet::from(["private hostname", "user home path"])
        );
        assert_eq!(forms("_/home/_sample_account_/file_"), home);
        assert_eq!(
            forms("scp user@server.example:/Users/sample_account/file ."),
            home
        );
        assert_eq!(
            forms("scp user@[fd00::1]:/home/_sample_account/file ."),
            BTreeSet::from(["private IP address", "user home path"])
        );
        assert!(forms("scp user@[2001:db8::1]:/home/example/file .").is_empty());
        assert!(forms("cat ./settings.local").is_empty());
    }

    #[test]
    fn url_authority_is_checked_without_treating_query_or_fragment_as_endpoints() {
        for text in [
            "https://example.com/docs#version-1.2.3.local",
            "[page](https://example.com/docs?file=settings.local#chapter.internal)",
            "[https://example.com/?file=settings.local]",
            "URL=https://example.com?target=https://sample-host.internal&path=/home/sample-account/file",
            "https://example.com/about?metadata=(1;settings.local,10.1.2.3)",
        ] {
            assert!(forms(text).is_empty(), "{text}");
        }
        assert_eq!(
            forms("URL=https://operator@sample-host.internal:8443?file=settings.local"),
            BTreeSet::from(["private hostname"])
        );
        assert_eq!(
            forms("curl https://[fd00::1]:8443#sample-host.internal"),
            BTreeSet::from(["private IP address"])
        );
        assert_eq!(
            forms("[log](file://localhost/home/sample_account/log)"),
            BTreeSet::from(["user home path"])
        );
    }

    #[test]
    fn recognizes_private_values_before_sentence_punctuation() {
        for text in ["Connect to fd00::1.", "Connect to fe80::1%example."] {
            assert_eq!(
                forms(text),
                BTreeSet::from(["private IP address"]),
                "{text}"
            );
        }
        assert_eq!(
            forms("Connect to _sample-host.internal_."),
            BTreeSet::from(["private hostname"])
        );
    }

    #[test]
    fn scans_after_a_markdown_link_closes() {
        assert_eq!(
            forms("[public](https://example.com),[private](https://sample-host.internal)"),
            BTreeSet::from(["private hostname"])
        );
        assert_eq!(
            forms(
                "[public](https://example.com?metadata=(settings.local))[private](https://[fd00::1])"
            ),
            BTreeSet::from(["private IP address"])
        );
        assert!(
            forms("[public](https://example.com?file=settings.local)[docs](https://example.org#version.local)")
                .is_empty()
        );
    }

    #[test]
    fn accepts_reserved_examples_loopback_and_non_host_references() {
        for text in [
            "/home/example/.config /Users/user/config /home/username /Users/<name>/",
            "/absolute/home/Library/ ~/home/notes/file /home/$USER/test",
            "https://example.com/home/sample-account/page",
            "$HOME/.local/share /etc/worker.local .env.local settings.local.json",
            "localhost server.example.com server.example server.test server.invalid",
            "docs/lan and host.local.example.com",
            "127.0.0.1:7420 0.0.0.0 192.0.2.1 198.51.100.2 203.0.113.3",
            "[::1] [::] [2001:db8::1] 172.15.0.1 172.32.0.1 100.128.0.1",
        ] {
            assert!(forms(text).is_empty(), "{text}");
        }
    }
}
