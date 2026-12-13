// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use tempfile::TempDir;

const BROWSER: &str = "[Desktop Entry]
Type=Application
Name=Test Browser
Icon=test-browser
Exec=test-browser %u
MimeType=text/html;x-scheme-handler/http;x-scheme-handler/https;
";

fn scanner(directory: &TempDir) -> Scanner {
    Scanner {
        include_no_display: true,
        directories: ["home", "system"]
            .map(|root| directory.path().join(root))
            .into(),
        locales: Vec::new(),
    }
}

fn write(directory: &TempDir, relative: &str, contents: &str) {
    let path = directory.path().join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

#[test]
fn scans_sorted_browsers_with_nested_ids_and_both_scheme_handlers() {
    let tmp = TempDir::new().unwrap();
    let scan = scanner(&tmp);
    write(&tmp, "home/vendor/web.desktop", BROWSER);
    write(
        &tmp,
        "system/alpha.desktop",
        "[Desktop Entry]\nType=Application\nName=Alpha\nExec=alpha\nMimeType= x-scheme-handler/https ;",
    );
    write(
        &tmp,
        "system/zeta.desktop",
        "[Desktop Entry]\nType=Application\nName=Zeta\nExec=zeta\nMimeType=x-scheme-handler/http;",
    );
    let installed = scan.installed();
    assert_eq!(
        installed.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(),
        ["alpha.desktop", "vendor-web.desktop", "zeta.desktop"]
    );
    let expected = Browser {
        id: "vendor-web.desktop".into(),
        name: "Test Browser".into(),
        icon: "test-browser".into(),
        exec: "test-browser %u".into(),
        actions: Vec::new(),
    };
    assert_eq!(installed[1], expected);
    assert_eq!(scan.find("vendor-web.desktop"), Some(expected));
}

#[test]
fn skips_non_browsers_missing_entries_and_all_switchyard_variants() {
    let tmp = TempDir::new().unwrap();
    let scan = scanner(&tmp);
    for (index, contents) in [
        BROWSER.replace("x-scheme-handler/http;x-scheme-handler/https;", ""),
        BROWSER.replace("MimeType", "NoMime"),
        format!("{BROWSER}Hidden=TRUE\n"),
        BROWSER.replace("Type=Application", "Type=Link"),
        BROWSER.replace("Type=Application", ""),
        BROWSER.replace("Exec=test-browser %u", "DBusActivatable=true"),
        BROWSER.replace("Exec=test-browser %u", r"Exec=\s\t"),
        BROWSER.replace("Exec=test-browser %u", "Exec=%u"),
    ]
    .iter()
    .enumerate()
    {
        let id = format!("{index}.desktop");
        write(&tmp, &format!("home/{id}"), contents);
        assert!(scan.find(&id).is_none());
    }
    for id in [
        "io.github.alyraffauf.Switchyard.desktop",
        "io.github.alyraffauf.Switchyard.Devel.desktop",
    ] {
        write(&tmp, &format!("system/{id}"), BROWSER);
        assert!(scan.find(id).is_none());
    }
    assert!(scan.find("missing.desktop").is_none());
    assert_eq!(scan.installed(), []);
}

#[test]
fn colliding_nested_and_flat_ids_use_the_same_profile_for_display_and_launch() {
    let tmp = TempDir::new().unwrap();
    let scan = scanner(&tmp);
    let id = "web-profile.desktop";
    write(&tmp, "home/web/profile.desktop", BROWSER);
    write(
        &tmp,
        "home/web-profile.desktop",
        &BROWSER.replace("test-browser %u", "other %u"),
    );
    let displayed = scan.installed();
    assert_eq!(displayed.len(), 1);
    assert_eq!(displayed[0].exec, "test-browser %u");
    assert_eq!(scan.find(id).as_ref(), displayed.first());
    let resolve = scanner(&tmp).resolver();
    assert_eq!(
        resolve(id, BrowserSource::Config).as_ref(),
        displayed.first()
    );

    write(
        &tmp,
        "home/web/profile.desktop",
        &format!("{BROWSER}Hidden=true\n"),
    );
    assert_eq!(scan.installed(), []);
    assert!(scan.find(id).is_none());
}

#[test]
fn lookup_ignores_files_without_the_desktop_suffix() {
    let tmp = TempDir::new().unwrap();
    let scan = scanner(&tmp);
    write(&tmp, "home/web", BROWSER);
    write(&tmp, "system/web.desktop", BROWSER);

    assert!(scan.find("web").is_none());
    assert_eq!(scan.installed(), [scan.find("web.desktop").unwrap()]);
}

#[test]
fn higher_priority_entry_wins_even_if_hidden() {
    let tmp = TempDir::new().unwrap();
    let scan = scanner(&tmp);
    write(&tmp, "system/web.desktop", BROWSER);
    write(
        &tmp,
        "home/web.desktop",
        &BROWSER.replace("Test Browser", "Personal"),
    );
    assert_eq!(scan.installed().len(), 1);
    assert_eq!(scan.installed()[0].name, "Personal");
    assert_eq!(scan.find("web.desktop").unwrap().name, "Personal");
    write(&tmp, "home/web.desktop", &format!("{BROWSER}Hidden=true\n"));
    assert_eq!(scan.installed(), []);
    assert!(scan.find("web.desktop").is_none());
}

#[test]
fn no_display_profiles_are_included_unless_explicitly_filtered() {
    let tmp = TempDir::new().unwrap();
    let mut scan = scanner(&tmp);
    write(
        &tmp,
        "home/private.desktop",
        &format!("{BROWSER}NoDisplay=true\n"),
    );
    write(&tmp, "system/public.desktop", BROWSER);
    assert_eq!(scan.installed().len(), 2);
    assert!(scan.find("private.desktop").is_some());
    scan.include_no_display = false;
    assert!(scan.find("private.desktop").is_none());
    assert_eq!(scan.installed(), [scan.find("public.desktop").unwrap()]);
}

#[test]
fn directory_with_desktop_suffix_does_not_hide_browser_or_actions() {
    for relative in ["home/vendor/web.desktop", "system/vendor-web.desktop"] {
        let tmp = TempDir::new().unwrap();
        let scan = scanner(&tmp);
        fs::create_dir_all(tmp.path().join("home/vendor-web.desktop")).unwrap();
        write(
            &tmp,
            relative,
            &format!(
                "{BROWSER}
[Desktop Action new]
Name=New Window
Exec=browser --new-window %u
"
            ),
        );
        let browser = scan.find("vendor-web.desktop").unwrap();
        assert_eq!(browser.actions[0].id, "new");
        assert_eq!(scan.installed(), [browser]);
    }
}

#[test]
fn localized_names_icons_and_actions_decode_escapes_and_fall_back() {
    let tmp = TempDir::new().unwrap();
    let mut scan = scanner(&tmp);
    write(
        &tmp,
        "home/web.desktop",
        &format!(
            r"{BROWSER}
Name[fr]=Café\sWeb
Name[fr_CA]=Fureteur Web
Name[fr_CA@work]=Travail
Icon[fr]=test-browser-fr

[Desktop Action work]
Name=Work\sProfile\\sync
Exec=browser --profile=work %u
[Desktop Action invalid]
Name=No command
[Desktop Action new]
Name=New Window
Name[fr]=Nouvelle fenêtre
Exec=browser --new-window %u
"
        ),
    );
    for (locale, name, french) in [
        ("", "Test Browser", false),
        ("de_DE.UTF-8", "Test Browser", false),
        ("C:POSIX:de:fr", "Café Web", true),
        ("fr_FR.UTF-8", "Café Web", true),
        ("fr_CA.UTF-8", "Fureteur Web", true),
        ("fr_CA.UTF-8@work", "Travail", true),
    ] {
        scan.locales = locale::candidates(locale);
        let browser = scan.find("web.desktop").unwrap();
        assert_eq!(browser.name, name);
        assert_eq!(
            browser.icon,
            if french {
                "test-browser-fr"
            } else {
                "test-browser"
            }
        );
        assert_eq!(browser.actions.len(), 2);
        assert_eq!(browser.actions[0].name, r"Work Profile\sync");
        assert_eq!(browser.actions[0].exec, "browser --profile=work %u");
        assert_eq!(
            browser.actions[1].name,
            if french {
                "Nouvelle fenêtre"
            } else {
                "New Window"
            }
        );
        assert_eq!(scan.installed(), [browser]);
    }
}

#[test]
fn desktop_string_escapes_are_decoded_in_browser_and_action_commands() {
    let tmp = TempDir::new().unwrap();
    let command = r#"browser "--profile=One\sTwo" %u"#;
    let entry = BROWSER.replace("test-browser %u", command);
    write(
        &tmp,
        "home/web.desktop",
        &format!("{entry}[Desktop Action work]\nName=Work\nExec={command}\n"),
    );

    let browser = scanner(&tmp).find("web.desktop").unwrap();
    assert_eq!(browser.exec, r#"browser "--profile=One Two" %u"#);
    assert_eq!(browser.actions[0].exec, browser.exec);
}

#[test]
fn a_link_can_select_a_desktop_id_by_stem_after_redirection() {
    use switchyard_core::{Route, config::Config, route, routing::Redirection};

    let tmp = TempDir::new().unwrap();
    write(&tmp, "home/test.desktop", BROWSER);
    let resolve = scanner(&tmp).resolver();
    assert!(resolve("test", BrowserSource::Config).is_none());
    let config = Config {
        redirections: vec![Redirection {
            find: "old.example".into(),
            replace: "new.example".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let result = route(
        "switchyard://open?url=https%3A%2F%2Fold.example%2Farticle&browser=test",
        &config,
        |id, url, source| {
            assert_eq!(url, "https://new.example/article");
            resolve(id, source).is_some()
        },
    )
    .unwrap();
    assert_eq!(result, Route::Launched);
}
