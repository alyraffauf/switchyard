// SPDX-License-Identifier: GPL-3.0-or-later

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use switchyard_core::Browser;
use unicode_segmentation::UnicodeSegmentation;

pub struct Picker<'a> {
    pub browsers: &'a [Browser],
    pub index: usize,
    pub action: Option<usize>,
    pub url: String,
    pub cursor: Option<usize>,
}

pub enum Outcome {
    Continue,
    Launch(Browser),
    Quit,
}

impl<'a> Picker<'a> {
    pub fn new(browsers: &'a [Browser], url: String) -> Self {
        Self {
            browsers,
            index: 0,
            action: None,
            url,
            cursor: None,
        }
    }

    pub fn selected(&self) -> Option<&Browser> {
        self.browsers.get(self.index)
    }

    pub fn insert(&mut self, text: &str) {
        if let Some(cursor) = &mut self.cursor {
            let clean: String = text.chars().filter(|c| !c.is_control()).collect();
            self.url.insert_str(*cursor, &clean);
            *cursor += clean.len();
        }
    }

    fn edit(&mut self, key: KeyEvent, pos: usize) {
        use KeyCode::{Backspace, Char, Delete, End, Enter, Esc, Home, Left, Right, Tab};
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let before = &self.url[..pos];
        let after = &self.url[pos..];
        let prev = || {
            before
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(i, _)| i)
        };
        let next = || pos + after.graphemes(true).next().map_or(0, str::len);
        let cursor = match (key.code, ctrl) {
            (Esc | Tab | Enter, _) => {
                self.cursor = None;
                return;
            }
            (Home, _) | (Char('a'), true) => 0,
            (End, _) | (Char('e'), true) => self.url.len(),
            (Left, _) | (Char('b'), true) => prev(),
            (Right, _) | (Char('f'), true) => next(),
            (Backspace, _) | (Char('h'), true) => {
                let start = prev();
                self.url.drain(start..pos);
                start
            }
            (Delete, _) | (Char('d'), true) => {
                self.url.drain(pos..next());
                pos
            }
            (Char('u'), true) => {
                self.url.drain(..pos);
                0
            }
            (Char('k'), true) => {
                self.url.truncate(pos);
                pos
            }
            (Char('w'), true) => {
                let start = before
                    .trim_end()
                    .rfind(char::is_whitespace)
                    .map_or(0, |i| i + self.url[i..].chars().next().unwrap().len_utf8());
                self.url.drain(start..pos);
                start
            }
            (Char(c), false) => {
                self.insert(&c.to_string());
                return;
            }
            _ => pos,
        };
        self.cursor = Some(cursor);
    }

    pub fn key(&mut self, key: KeyEvent, page: usize) -> Outcome {
        use KeyCode::{Char, Down, End, Enter, Esc, Home, Left, PageDown, PageUp, Right, Up};
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl && key.code == Char('c') {
            return Outcome::Quit;
        }
        if let Some(pos) = self.cursor {
            self.edit(key, pos);
            return Outcome::Continue;
        }
        match key.code {
            Char('q') => return Outcome::Quit,
            Char('/') => self.cursor = Some(self.url.len()),
            Esc | Left if self.action.is_some() => self.action = None,
            Right if self.action.is_none() => {
                if self.selected().is_some_and(|b| !b.actions.is_empty()) {
                    self.action = Some(0);
                }
            }
            Enter => {
                if let Some(browser) = self.selected() {
                    let mut browser = browser.clone();
                    if let Some(i) = self.action {
                        browser.name.clone_from(&browser.actions[i].name);
                        browser.exec.clone_from(&browser.actions[i].exec);
                    }
                    return Outcome::Launch(browser);
                }
            }
            code => {
                let (index, len) = match &mut self.action {
                    Some(i) => (i, self.browsers[self.index].actions.len()),
                    None => (&mut self.index, self.browsers.len()),
                };
                let last = len.saturating_sub(1);
                *index = match code {
                    Up | Char('k') => index.saturating_sub(1),
                    Down | Char('j') => (*index + 1).min(last),
                    Home | Char('g') => 0,
                    End | Char('G') => last,
                    PageUp | Left | Char('h') => index.saturating_sub(page),
                    PageDown | Char('l') => (*index + page).min(last),
                    _ => *index,
                };
            }
        }
        Outcome::Continue
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use KeyCode::*;
    use switchyard_core::Action;

    #[test]
    fn opening_another_browsers_actions_resets_selection() {
        let browsers = ["a", "b"].map(|id| Browser {
            id: id.into(),
            actions: ["private", "profile"]
                .map(|name| Action {
                    exec: format!("{id} {name}"),
                    ..Default::default()
                })
                .to_vec(),
            ..Default::default()
        });
        let mut picker = Picker::new(&browsers, String::new());
        for key in [
            Right,
            Down,
            Left,
            Down,
            Right,
            Char('/'),
            Char('é'),
            Char('🦀'),
            Left,
            Backspace,
            Enter,
        ] {
            picker.key(key.into(), 5);
        }
        let Outcome::Launch(browser) = picker.key(Enter.into(), 5) else {
            panic!("no action")
        };
        assert_eq!(browser.exec, "b private");
        assert_eq!(picker.url, "🦀");
    }
}
