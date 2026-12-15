// SPDX-License-Identifier: GPL-3.0-or-later

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use proptest::prelude::*;
use switchyard_core::{Action, Browser};
use unicode_width::UnicodeWidthStr;

use crate::picker::{Outcome, Picker};
use crate::view::{clipped, draw};

#[derive(Clone, Debug)]
enum PickerOp {
    Key {
        code: KeyCode,
        ctrl: bool,
        page: usize,
    },
    Paste(String),
}

fn unicode_text_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop::sample::select(vec![
            "a",
            "Z",
            " ",
            "\t",
            "\x07",
            "\x1b",
            "é",
            "e\u{0301}",
            "🦀",
            "中",
            "👩\u{200d}🔬",
            "🇺🇸",
            "\u{200b}",
            "/",
            ":",
            "?",
            "#",
        ]),
        0..=16,
    )
    .prop_map(|parts| parts.join(""))
}

fn picker_op_strategy() -> impl Strategy<Value = PickerOp> {
    prop_oneof![
        8 => (
            prop_oneof![
                Just(KeyCode::Up),
                Just(KeyCode::Down),
                Just(KeyCode::Left),
                Just(KeyCode::Right),
                Just(KeyCode::Home),
                Just(KeyCode::End),
                Just(KeyCode::PageUp),
                Just(KeyCode::PageDown),
                Just(KeyCode::Backspace),
                Just(KeyCode::Delete),
                Just(KeyCode::Enter),
                Just(KeyCode::Esc),
                Just(KeyCode::Tab),
                prop::sample::select(vec![
                    '/', 'q', 'j', 'k', 'g', 'G', 'h', 'l', 'a', 'e', 'b', 'f',
                    'd', 'u', 'w', ' ', 'é', '🦀', '中', '\x00', '\n',
                ])
                .prop_map(KeyCode::Char),
            ],
            any::<bool>(),
            1_usize..=10,
        )
            .prop_map(|(code, ctrl, page)| PickerOp::Key { code, ctrl, page }),
        2 => unicode_text_strategy().prop_map(PickerOp::Paste),
    ]
}

fn browsers_strategy() -> impl Strategy<Value = Vec<Browser>> {
    prop::collection::vec(
        (
            "[a-z]{1,6}\\.desktop",
            prop_oneof!["[a-zA-Z ]{1,12}", unicode_text_strategy()],
            prop::collection::vec(
                (
                    "[a-z]{1,6}",
                    prop_oneof!["[a-zA-Z ]{1,12}", unicode_text_strategy()],
                    "[a-z %]{1,12}",
                )
                    .prop_map(|(id, name, exec)| Action { id, name, exec }),
                0..=4,
            ),
        )
            .prop_map(|(id, name, actions)| Browser {
                id,
                name,
                exec: "browser %u".into(),
                actions,
                ..Default::default()
            }),
        0..=8,
    )
}

proptest! {
    #[test]
    fn picker_state_machine_preserves_cursor_and_selection_invariants(
        browsers in browsers_strategy(),
        initial_url in unicode_text_strategy(),
        ops in prop::collection::vec(picker_op_strategy(), 1..=60),
    ) {
        let mut picker = Picker::new(&browsers, initial_url);

        for op in ops {
            match op {
                PickerOp::Paste(text) => {
                    let before_url = picker.url.clone();
                    let before_cursor = picker.cursor;
                    picker.insert(&text);
                    if let Some(pos) = before_cursor {
                        let clean: String = text.chars().filter(|c| !c.is_control()).collect();
                        let mut expected = before_url;
                        expected.insert_str(pos, &clean);
                        prop_assert_eq!(&picker.url, &expected);
                        prop_assert_eq!(picker.cursor, Some(pos + clean.len()));
                    } else {
                        prop_assert_eq!(&picker.url, &before_url);
                        prop_assert_eq!(picker.cursor, None);
                    }
                }
                PickerOp::Key { code, ctrl, page } => {
                    let was_editing = picker.cursor.is_some();
                    let prev_index = picker.index;
                    let prev_action = picker.action;
                    let modifiers = if ctrl {
                        KeyModifiers::CONTROL
                    } else {
                        KeyModifiers::NONE
                    };
                    let outcome = picker.key(KeyEvent::new(code, modifiers), page);

                    match outcome {
                        Outcome::Quit => {
                            prop_assert!(
                                (ctrl && code == KeyCode::Char('c'))
                                    || (!was_editing && code == KeyCode::Char('q'))
                            );
                        }
                        Outcome::Launch(launched) => {
                            prop_assert!(!was_editing && code == KeyCode::Enter);
                            let expected_browser = &browsers[prev_index];
                            prop_assert_eq!(&launched.id, &expected_browser.id);
                            if let Some(action_idx) = prev_action {
                                prop_assert_eq!(
                                    &launched.name,
                                    &expected_browser.actions[action_idx].name
                                );
                                prop_assert_eq!(
                                    &launched.exec,
                                    &expected_browser.actions[action_idx].exec
                                );
                            } else {
                                prop_assert_eq!(&launched.name, &expected_browser.name);
                                prop_assert_eq!(&launched.exec, &expected_browser.exec);
                            }
                        }
                        Outcome::Continue => {}
                    }
                }
            }

            // Core invariants must hold after every single operation.
            if let Some(pos) = picker.cursor {
                prop_assert!(pos <= picker.url.len());
                prop_assert!(picker.url.is_char_boundary(pos));
            }
            if browsers.is_empty() {
                prop_assert_eq!(picker.index, 0);
                prop_assert_eq!(picker.action, None);
                prop_assert!(picker.selected().is_none());
            } else {
                prop_assert!(picker.index < browsers.len());
                prop_assert!(picker.selected().is_some());
                if let Some(action_idx) = picker.action {
                    prop_assert!(action_idx < browsers[picker.index].actions.len());
                }
            }
        }
    }

    #[test]
    fn view_draw_never_panics_across_arbitrary_states_and_terminal_sizes(
        browsers in browsers_strategy(),
        initial_url in unicode_text_strategy(),
        ops in prop::collection::vec(picker_op_strategy(), 0..=25),
        width in 0_u16..=120,
        height in 0_u16..=40,
        light in any::<bool>(),
        error in prop::option::of(unicode_text_strategy()),
    ) {
        let mut picker = Picker::new(&browsers, initial_url);
        for op in ops {
            match op {
                PickerOp::Paste(text) => picker.insert(&text),
                PickerOp::Key { code, ctrl, page } => {
                    let modifiers = if ctrl {
                        KeyModifiers::CONTROL
                    } else {
                        KeyModifiers::NONE
                    };
                    let _ = picker.key(KeyEvent::new(code, modifiers), page);
                }
            }
        }
        let mut sink = Vec::new();
        let page_size = draw(&mut sink, &picker, light, width, height, error.as_deref()).unwrap();
        prop_assert!(page_size >= 1);
    }

    #[test]
    fn view_draw_in_edit_mode_handles_tricky_unicode_and_tiny_widths(
        url in prop_oneof![
            prop::collection::vec(
                prop::sample::select(vec![
                    "a", "中", "🦀", "e\u{0301}", "👩\u{200d}🔬", "👨‍👩‍👧‍👦",
                    "🇺🇸", "#\u{fe0f}\u{20e3}", "\u{200b}", "\u{00ad}", "\u{fe0f}",
                    "\x07", "\x08", "\t", "\x1b", " ", "Z",
                ]),
                0..=24,
            )
            .prop_map(|segments| segments.join("")),
            any::<String>(),
        ],
        cursor_step in 0_usize..30,
        width in 0_u16..=20,
        height in 0_u16..=10,
        light in any::<bool>(),
    ) {
        let mut picker = Picker::new(&[], url);
        let _ = picker.key(KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE), 1);
        for _ in 0..cursor_step {
            let _ = picker.key(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE), 1);
        }
        let mut sink = Vec::new();
        let page_size = draw(&mut sink, &picker, light, width, height, None).unwrap();
        prop_assert!(page_size >= 1);
    }

    #[test]
    fn view_clipped_strips_control_chars_and_respects_width(
        text in prop_oneof![unicode_text_strategy(), any::<String>()],
        width in 0_u16..=80,
    ) {
        let rendered = clipped(&text, width);
        prop_assert!(!rendered.chars().any(char::is_control));
        prop_assert!(rendered.width() <= usize::from(width));
    }
}
