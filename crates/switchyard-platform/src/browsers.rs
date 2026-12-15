// SPDX-License-Identifier: GPL-3.0-or-later

use block2::RcBlock;
use objc2::rc::Retained;
use objc2_app_kit::{NSImage, NSWorkspace};
use objc2_foundation::{NSBundle, NSError, NSString, NSURL, ns_string};
use plist::{Dictionary, Value};
use std::{collections::HashSet, path::Path, process::Command};
use switchyard_core::Browser;

pub const APP_ID: &str = "io.github.alyraffauf.Switchyard";

fn web_url() -> Retained<NSURL> {
    NSURL::URLWithString(ns_string!("https://example.org/")).unwrap()
}

#[must_use]
pub fn installed() -> Vec<Browser> {
    let workspace = NSWorkspace::sharedWorkspace();
    let mut ids = HashSet::new();
    let mut browsers = Vec::new();
    for url in &workspace.URLsForApplicationsToOpenURL(&web_url()) {
        let Some(path) = url.path() else { continue };
        let path = path.to_string();
        let Ok(info) = Value::from_file(Path::new(&path).join("Contents/Info.plist")) else {
            continue;
        };
        if let Some(browser) = info.as_dictionary().and_then(|info| browser(&path, info))
            && ids.insert(browser.id.clone())
        {
            browsers.push(browser);
        }
    }
    browsers.sort_by(|a, b| a.name.cmp(&b.name));
    browsers
}

// Launch Services also returns background helpers, URL routers and applications
// handling just one scheme. Apply the same criteria as sw on macOS.
fn browser(path: &str, info: &Dictionary) -> Option<Browser> {
    let field = |key: &str| {
        info.get(key)
            .and_then(Value::as_string)
            .filter(|s| !s.is_empty())
    };
    let id = field("CFBundleIdentifier")?;
    if id.starts_with(APP_ID)
        || ["LSUIElement", "LSBackgroundOnly"].iter().any(|key| {
            info.get(key).is_some_and(|v| {
                v.as_boolean() == Some(true)
                    || v.as_signed_integer() == Some(1)
                    || matches!(v.as_string(), Some("1" | "YES" | "true"))
            })
        })
    {
        return None;
    }

    let types = info.get("CFBundleURLTypes")?.as_array()?;
    let mut http = false;
    let mut https = false;
    for entry in types.iter().filter_map(Value::as_dictionary) {
        if ["CFBundleTypeRole", "LSHandlerRank"].iter().any(|key| {
            entry
                .get(key)
                .and_then(Value::as_string)
                .is_some_and(|v| v.eq_ignore_ascii_case("none"))
        }) {
            continue;
        }
        if let Some(schemes) = entry.get("CFBundleURLSchemes").and_then(Value::as_array) {
            for scheme in schemes.iter().filter_map(Value::as_string) {
                http |= scheme == "http";
                https |= scheme == "https";
            }
        }
    }
    if !http || !https {
        return None;
    }
    let name = field("CFBundleDisplayName")
        .or_else(|| field("CFBundleName"))
        .or_else(|| Path::new(path).file_stem()?.to_str())?;
    Some(Browser {
        id: id.into(),
        name: name.into(),
        exec: path.into(),
        ..Default::default()
    })
}

#[must_use]
pub fn icon(browser: &Browser) -> Retained<NSImage> {
    NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(&browser.exec))
}

#[must_use]
pub fn launch(browser: &Browser, url: &str) -> bool {
    // The application path distinguishes multiple copies with the same bundle ID.
    let mut command = Command::new("/usr/bin/open");
    command.args(["-a", &browser.exec]);
    if !url.is_empty() {
        command.args(["--", url]);
    }
    command.status().is_ok_and(|status| status.success())
}

#[must_use]
pub fn open_external(target: &str) -> bool {
    NSURL::URLWithString(&NSString::from_str(target))
        .is_some_and(|url| NSWorkspace::sharedWorkspace().openURL(&url))
}

#[derive(Debug, PartialEq, Eq)]
pub enum DefaultBrowser {
    Switchyard,
    Other(String),
    Split,
    Unknown,
}

impl DefaultBrowser {
    pub(crate) fn from_handlers(https: Option<String>, http: Option<String>) -> Self {
        match (https, http) {
            (Some(secure), Some(plain)) if secure != plain => Self::Split,
            (Some(id), Some(_)) if id == APP_ID => Self::Switchyard,
            (Some(id), Some(_)) => Self::Other(id),
            _ => Self::Unknown,
        }
    }
}

fn handler(url: &NSURL) -> Option<String> {
    NSWorkspace::sharedWorkspace()
        .URLForApplicationToOpenURL(url)
        .and_then(|url| NSBundle::bundleWithURL(&url))
        .and_then(|bundle| bundle.bundleIdentifier())
        .map(|id| id.to_string())
}

#[must_use]
pub fn default_browser() -> DefaultBrowser {
    let (https, http) = handlers();
    DefaultBrowser::from_handlers(https, http)
}

fn handlers() -> (Option<String>, Option<String>) {
    let http = NSURL::URLWithString(ns_string!("http://example.org/")).unwrap();
    (handler(&web_url()), handler(&http))
}

/// Launch Services invokes the completion on a queue of its choice. A successful
/// request still needs verification against both registered scheme handlers.
pub fn request_default(completed: impl Fn(bool) + Send + Sync + 'static) {
    // A previous confirmation may have changed only one scheme. Ask just for
    // the missing handler on retry.
    let (https, http) = handlers();
    let need_https = https.as_deref() != Some(APP_ID);
    let need_http = http.as_deref() != Some(APP_ID);
    if !need_https && !need_http {
        completed(true);
        return;
    }
    let first = if need_https {
        ns_string!("https")
    } else {
        ns_string!("http")
    };
    let bundle = NSBundle::mainBundle().bundleURL();
    let second = bundle.clone();
    let finish = RcBlock::new(move |error: *mut NSError| completed(error.is_null()));
    // Let the first system confirmation finish before requesting the other scheme.
    let completion = RcBlock::new(move |error: *mut NSError| {
        if error.is_null() && need_https && need_http {
            NSWorkspace::sharedWorkspace()
                .setDefaultApplicationAtURL_toOpenURLsWithScheme_completionHandler(
                    &second,
                    ns_string!("http"),
                    Some(&finish),
                );
        } else {
            finish.call((error,));
        }
    });
    NSWorkspace::sharedWorkspace()
        .setDefaultApplicationAtURL_toOpenURLsWithScheme_completionHandler(
            &bundle,
            first,
            Some(&completion),
        );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn being_default_requires_both_web_schemes() {
        let ours = || Some(APP_ID.to_owned());
        let other = || Some("org.example.Browser".to_owned());
        assert_eq!(
            DefaultBrowser::from_handlers(ours(), ours()),
            DefaultBrowser::Switchyard
        );
        assert_eq!(
            DefaultBrowser::from_handlers(ours(), other()),
            DefaultBrowser::Split
        );
        assert_eq!(
            DefaultBrowser::from_handlers(other(), ours()),
            DefaultBrowser::Split
        );
        assert_eq!(
            DefaultBrowser::from_handlers(ours(), None),
            DefaultBrowser::Unknown
        );
    }

    #[test]
    fn only_foreground_browsers_claiming_both_schemes_are_candidates() {
        let mut info = Dictionary::new();
        info.insert("CFBundleIdentifier".into(), "org.example.Browser".into());
        let mut types = Vec::new();
        for scheme in ["http", "https"] {
            let mut entry = Dictionary::new();
            entry.insert(
                "CFBundleURLSchemes".into(),
                Value::Array(vec![scheme.into()]),
            );
            types.push(Value::Dictionary(entry));
        }
        info.insert("CFBundleURLTypes".into(), Value::Array(types));
        let parse = |data: &Dictionary| browser("/Applications/Example.app", data);
        assert_eq!(parse(&info).unwrap().name, "Example");
        for key in ["LSUIElement", "LSBackgroundOnly"] {
            info.insert(key.into(), true.into());
            assert!(parse(&info).is_none());
            info.remove(key);
        }
        info.get_mut("CFBundleURLTypes")
            .unwrap()
            .as_array_mut()
            .unwrap()[0]
            .as_dictionary_mut()
            .unwrap()
            .insert("LSHandlerRank".into(), "None".into());
        assert!(parse(&info).is_none());
    }
}
