// SPDX-License-Identifier: GPL-3.0-or-later

//! Keep the original spelling of hosts, paths and query fields. Browser-style
//! URL normalization would change case-sensitive rules, signed query strings,
//! explicit ports and URLs without a trailing slash.

use std::net::Ipv6Addr;

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, percent_encode};

const fn escape_set(allowed: &[u8]) -> AsciiSet {
    let mut set = NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'_')
        .remove(b'.')
        .remove(b'~');
    let mut index = 0;
    while index < allowed.len() {
        set = set.remove(allowed[index]);
        index += 1;
    }
    set
}

const HOST: &AsciiSet = &escape_set(b"!$&'()*+,;=:[]<>\"");
const USER: &AsciiSet = &escape_set(b"$&+,;=");
const PATH: &AsciiSet = &escape_set(b"$&+,/:;=@");
const FRAGMENT: &AsciiSet = &escape_set(b"$&+,/:;=@?!()*");

fn valid_escapes(text: &str) -> bool {
    text.split('%').skip(1).all(|part| {
        part.as_bytes()
            .get(..2)
            .is_some_and(|digits| digits.iter().all(u8::is_ascii_hexdigit))
    })
}

fn encode(text: &str, set: &'static AsciiSet) -> String {
    let bytes = percent_decode_str(text).collect::<Vec<_>>();
    percent_encode(&bytes, set).to_string()
}

fn encode_path(text: &str, fragment: bool) -> String {
    // Keep existing escapes (including %2f) unless the component itself
    // requires escaping, in which case net/url re-encodes the whole component.
    let valid = text.bytes().all(|byte| {
        byte.is_ascii_alphanumeric()
            || b"-._~!$&'()*+,;=:@[]%/".contains(&byte)
            || (fragment && byte == b'?')
    });
    if valid {
        text.to_owned()
    } else {
        encode(text, if fragment { FRAGMENT } else { PATH })
    }
}

fn host_byte(byte: u8) -> bool {
    !byte.is_ascii() || byte.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:%]<>\"".contains(&byte)
}

fn ipv6_literal(address: &str) -> Option<Ipv6Addr> {
    let ip = match address.split_once("%25") {
        Some((ip, zone)) => {
            // RFC 6874 zone identifiers can contain escaped spaces, but
            // must not introduce host delimiters or control characters.
            if zone.is_empty()
                || !zone.bytes().all(host_byte)
                || percent_decode_str(zone).any(|byte| byte != b' ' && !host_byte(byte))
            {
                return None;
            }
            ip
        }
        None => address,
    };
    ip.parse().ok()
}

struct Authority<'a> {
    user: Option<&'a str>,
    hostname: &'a str,
    port: &'a str,
}

impl<'a> Authority<'a> {
    fn parse(scheme: &str, text: &'a str) -> Option<Self> {
        if !valid_escapes(text) {
            return None;
        }
        let (user, host) = match text.rsplit_once('@') {
            Some((user, host)) => {
                if !user.bytes().all(|byte| {
                    byte.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:%@".contains(&byte)
                }) {
                    return None;
                }
                (Some(user), host)
            }
            None => (None, text),
        };
        let (hostname, port) = if let Some(address) = host.strip_prefix('[') {
            let (address, port) = address.split_once(']')?;
            ipv6_literal(address)?;
            (&host[..address.len() + 2], port)
        } else {
            if !host.bytes().all(host_byte) {
                return None;
            }
            // Only percent signs and non-ASCII bytes may be escaped in a host.
            if host.split('%').skip(1).any(|part| {
                matches!(part.as_bytes().first(), Some(b'0'..=b'7')) && !part.starts_with("25")
            }) {
                return None;
            }
            // net/url rejects multiple colons only for the HTTP schemes.
            let port =
                if scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http") {
                    host.find(':')
                } else {
                    host.rfind(':')
                };
            host.split_at(port.unwrap_or(host.len()))
        };
        if !port.is_empty()
            && !port
                .strip_prefix(':')?
                .bytes()
                .all(|byte| byte.is_ascii_digit())
        {
            return None;
        }
        Some(Self {
            user,
            hostname,
            port,
        })
    }

    fn domain(&self) -> String {
        let name = self
            .hostname
            .strip_prefix('[')
            .and_then(|ip| ip.strip_suffix(']'))
            .unwrap_or(self.hostname);
        percent_decode_str(name).decode_utf8_lossy().into_owned()
    }

    fn write_to(&self, output: &mut String) {
        if let Some(user) = self.user {
            if let Some((username, password)) = user.split_once(':') {
                output.push_str(&encode(username, USER));
                output.push(':');
                output.push_str(&encode(password, USER));
            } else {
                output.push_str(&encode(user, USER));
            }
            output.push('@');
        }
        output.push_str(&encode(self.hostname, HOST));
        output.push_str(self.port);
    }
}

pub(super) struct UrlParts<'a> {
    scheme: &'a str,
    authority: Option<Authority<'a>>,
    path: &'a str,
    pub query: Option<&'a str>,
    fragment: &'a str,
}

fn is_valid_scheme(scheme: &str) -> bool {
    scheme
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphabetic)
        && scheme
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"+-.".contains(&byte))
}

impl<'a> UrlParts<'a> {
    pub fn parse(raw: &'a str) -> Option<Self> {
        let (raw, fragment) = raw.split_once('#').unwrap_or((raw, ""));
        if raw.bytes().any(|byte| byte.is_ascii_control()) || !valid_escapes(fragment) {
            return None;
        }
        let (location, query) = raw
            .split_once('?')
            .map_or((raw, None), |(location, query)| (location, Some(query)));
        let (scheme, rest) = match location.split_once(':') {
            Some((scheme, rest)) if !scheme.contains('/') => {
                if !is_valid_scheme(scheme) {
                    return None;
                }
                (scheme, rest)
            }
            _ => ("", location),
        };
        let (authority, path) = match rest.strip_prefix("//") {
            Some(rest) => {
                let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
                (Some(Authority::parse(scheme, host)?), path)
            }
            None => (None, rest),
        };
        if (scheme.is_empty() || path.starts_with('/')) && !valid_escapes(path) {
            return None;
        }
        Some(Self {
            scheme,
            authority,
            path,
            query,
            fragment,
        })
    }

    pub fn render(&self) -> String {
        let mut output = String::new();
        if !self.scheme.is_empty() {
            output.push_str(&self.scheme.to_ascii_lowercase());
            output.push(':');
        }
        if let Some(authority) = &self.authority
            && (authority.user.is_some()
                || !authority.hostname.is_empty()
                || !authority.port.is_empty()
                || !self.path.is_empty())
        {
            output.push_str("//");
            authority.write_to(&mut output);
        }
        if !self.scheme.is_empty() && !self.path.starts_with('/') {
            output.push_str(self.path);
        } else {
            output.push_str(&encode_path(self.path, false));
        }
        if let Some(query) = self.query {
            output.push('?');
            output.push_str(query);
        }
        if !self.fragment.is_empty() {
            output.push('#');
            output.push_str(&encode_path(self.fragment, true));
        }
        output
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum PreparedUrl {
    Browser(String),
    External(String),
}

pub(super) fn classify(raw: &str) -> Result<PreparedUrl, &'static str> {
    let cleaned = raw.replace(['\r', '\n'], "");
    let raw = cleaned.trim();
    if raw.is_empty() || raw.starts_with(['/', '.']) {
        return Err("Expected a browser link.");
    }
    let parts = UrlParts::parse(raw).ok_or("Invalid URL.")?;
    match parts.scheme.to_ascii_lowercase().as_str() {
        "" => UrlParts::parse(&format!("https://{raw}"))
            .map(|url| PreparedUrl::Browser(url.render()))
            .ok_or("Invalid host or URL."),
        "http" | "https" | "file" | "ftp" => Ok(PreparedUrl::Browser(parts.render())),
        "switchyard" => Err("A Switchyard link cannot open another Switchyard link."),
        _ => Ok(PreparedUrl::External(raw.to_owned())),
    }
}

#[must_use]
pub fn sanitize_url(raw: &str) -> String {
    match classify(raw) {
        Ok(PreparedUrl::Browser(url)) => url,
        _ => String::new(),
    }
}

pub fn extract_domain(raw: &str) -> String {
    let with_scheme;
    let raw = if raw
        .split_once("://")
        .is_some_and(|(scheme, _)| is_valid_scheme(scheme))
    {
        raw
    } else {
        with_scheme = format!("https://{raw}");
        &with_scheme
    };
    UrlParts::parse(raw)
        .and_then(|url| url.authority)
        .map_or_else(String::new, |host| host.domain())
}

pub(super) fn replace_domain(raw: String, find: &str, replacement: &str) -> String {
    let Some(mut url) = UrlParts::parse(&raw) else {
        return raw;
    };
    let Some(host) = &mut url.authority else {
        return raw;
    };
    if !host.domain().eq_ignore_ascii_case(find) {
        return raw;
    }
    host.hostname = replacement;
    url.render()
}

/// Invalid fields are ignored when parsing Switchyard links and retained
/// unchanged when removing tracking parameters.
pub(super) fn query_field(field: &str) -> Option<(&str, &str)> {
    if field.is_empty() || field.contains(';') || !valid_escapes(field) {
        return None;
    }
    Some(field.split_once('=').unwrap_or((field, "")))
}

pub(super) fn decode_query(text: &str) -> String {
    percent_decode_str(&text.replace('+', " "))
        .decode_utf8_lossy()
        .into_owned()
}

/// # Errors
/// Rejects a malformed Switchyard URL or a missing or empty target.
pub fn parse_switchyard_url(raw: &str) -> Result<(String, Vec<String>), &'static str> {
    let invalid = "invalid switchyard URL";
    let url = UrlParts::parse(raw).ok_or(invalid)?;
    let host = url.authority.ok_or(invalid)?;
    if !url.scheme.eq_ignore_ascii_case("switchyard")
        || host.hostname != "open"
        || !host.port.is_empty()
    {
        return Err(invalid);
    }

    let mut target = None;
    let mut browser = None;
    for (key, value) in url
        .query
        .unwrap_or_default()
        .split('&')
        .filter_map(query_field)
    {
        match decode_query(key).as_str() {
            "url" if target.is_none() => target = Some(decode_query(value)),
            "browser" if browser.is_none() => browser = Some(decode_query(value)),
            _ => {}
        }
    }

    let target = target
        .filter(|value| !value.is_empty())
        .ok_or("missing url parameter")?;
    let browsers = match browser {
        Some(value) if !value.is_empty() => value.split(',').map(String::from).collect(),
        _ => Vec::new(),
    };
    Ok((target, browsers))
}
