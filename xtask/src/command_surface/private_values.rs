//! Recognize private values in public text without copying them into diagnostics.

use std::{
    collections::BTreeSet,
    net::{IpAddr, Ipv4Addr},
};

pub(super) fn forms(line: &str) -> BTreeSet<&'static str> {
    let mut found = BTreeSet::new();
    let delimiters = "`\"'<>(){}|=,;?#*、。：「」『』（）";
    for token in
        line.split(|character: char| character.is_whitespace() || delimiters.contains(character))
    {
        if home_path(token) {
            found.insert("user home path");
        }
        if let Some(host) = endpoint_host(token) {
            if private_ip(host) {
                found.insert("private IP address");
            } else if private_dns_name(host) {
                found.insert("private hostname");
            }
        }
    }
    found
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

fn endpoint_host(token: &str) -> Option<&str> {
    let authority = token
        .split_once("://")
        .map_or(token, |(_, rest)| rest)
        .split('/')
        .next()?;
    let endpoint = authority.rsplit('@').next()?.trim_end_matches('.');
    if let Some(bracketed) = endpoint.strip_prefix('[') {
        return bracketed.split_once(']').map(|(host, _)| host);
    }

    let endpoint = endpoint.trim_end_matches(']');
    match endpoint.split_once(':') {
        Some((host, port)) if port.bytes().all(|byte| byte.is_ascii_digit()) => Some(host),
        _ => Some(endpoint),
    }
}

fn private_dns_name(host: &str) -> bool {
    if !host.contains('.') {
        return false;
    }
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    [".local", ".internal", ".lan", ".home.arpa", ".ts.net"]
        .iter()
        .any(|suffix| host.ends_with(suffix) && host.len() > suffix.len())
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}

fn private_ip(host: &str) -> bool {
    let address = host.split('%').next().unwrap_or(host);
    match address.parse::<IpAddr>() {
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
