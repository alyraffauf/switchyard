// SPDX-License-Identifier: GPL-3.0-or-later

use std::io::{self, Write};

use crossterm::{
    cursor::{Hide, MoveTo, Show},
    event::{self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyEventKind},
    execute, queue,
    style::{Color, Print, ResetColor, SetBackgroundColor, SetForegroundColor as Fg, Stylize},
    terminal::{self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen, SetTitle},
};
use switchyard_core::Browser;
use terminal_colorsaurus::{QueryOptions, ThemeMode, theme_mode};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::picker::{Outcome, Picker};

struct Screen;

impl Drop for Screen {
    fn drop(&mut self) {
        let _ = execute!(
            io::stdout(),
            ResetColor,
            Show,
            DisableBracketedPaste,
            LeaveAlternateScreen
        );
        let _ = terminal::disable_raw_mode();
    }
}

pub fn run(
    picker: &mut Picker,
    launch: impl Fn(&Browser, &str) -> io::Result<()>,
) -> io::Result<()> {
    let light = matches!(theme_mode(QueryOptions::default()), Ok(ThemeMode::Light));
    terminal::enable_raw_mode()?;
    let _screen = Screen;
    let mut out = io::stdout().lock();
    execute!(
        out,
        EnterAlternateScreen,
        SetTitle("Switchyard"),
        EnableBracketedPaste,
        Hide
    )?;
    let mut error = None;
    loop {
        let (width, height) = terminal::size()?;
        let page = draw(&mut out, picker, light, width, height, error.as_deref())?;
        out.flush()?;
        match event::read()? {
            Event::Key(key) if key.kind != KeyEventKind::Release => match picker.key(key, page) {
                Outcome::Launch(browser) => match launch(&browser, &picker.url) {
                    Ok(()) => return Ok(()),
                    Err(err) => error = Some(err.to_string()),
                },
                Outcome::Quit => return Ok(()),
                Outcome::Continue => error = None,
            },
            Event::Paste(text) => picker.insert(&text),
            _ => (),
        }
    }
}

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::Rgb { r, g, b }
}

pub(crate) fn clipped(text: &str, width: u16) -> String {
    let mut left = usize::from(width);
    let mut rendered = String::new();
    for grapheme in text.graphemes(true) {
        if grapheme.chars().any(char::is_control) {
            continue;
        }
        let Some(rest) = left.checked_sub(grapheme.width()) else {
            break;
        };
        rendered.push_str(grapheme);
        left = rest;
    }
    rendered
}

fn header(out: &mut impl Write, x: u16, y: u16, width: u16, text: &str) -> io::Result<()> {
    let label = clipped(text, width);
    queue!(
        out,
        MoveTo(x, y),
        SetBackgroundColor(rgb(79, 137, 93)),
        Fg(rgb(255, 253, 245)),
        Print(format!("{label:^width$}", width = width as usize)),
        ResetColor
    )
}

struct Palette {
    accent: Color,
    normal: Color,
    description: Color,
    subtle: Color,
    separator: Color,
}
impl Palette {
    fn new(light: bool) -> Self {
        Self {
            accent: if light {
                rgb(61, 107, 72)
            } else {
                rgb(109, 215, 145)
            },
            normal: if light {
                rgb(26, 26, 26)
            } else {
                rgb(221, 221, 221)
            },
            description: if light {
                rgb(136, 136, 136)
            } else {
                Color::AnsiValue(241)
            },
            subtle: if light {
                rgb(153, 153, 153)
            } else {
                rgb(102, 102, 102)
            },
            separator: if light {
                rgb(176, 176, 176)
            } else {
                Color::AnsiValue(240)
            },
        }
    }
}

fn centered(width: u16, text: &str) -> u16 {
    width.saturating_sub(u16::try_from(text.width()).unwrap_or(width)) / 2
}

pub(crate) fn draw(
    out: &mut impl Write,
    picker: &Picker,
    light: bool,
    width: u16,
    height: u16,
    error: Option<&str>,
) -> io::Result<usize> {
    let colors = Palette::new(light);
    let stage = width.min(70);
    let top = height.saturating_sub(22) / 2;
    let status = (top + 21).min(height.saturating_sub(1));
    let rows = (status.saturating_sub(top + 3)).min(17);
    let split = picker.action.is_some() && stage >= 42;
    let browser_width = if split {
        (stage - 5).min(55) * 30 / 55
    } else {
        stage.min(30)
    };
    let x = (width - if split { stage } else { browser_width }) / 2;
    let page = usize::from((rows / 3).max(1));
    queue!(out, Hide, Clear(ClearType::All))?;
    if picker.action.is_none() || split {
        draw_browsers(out, picker, &colors, (x, top, browser_width), status, page)?;
    }
    let mut page_size = page;
    if let Some(index) = picker.action {
        page_size = usize::from((rows / 2).max(1));
        let actions = picker.selected().map_or(&[][..], |b| &b.actions);
        let first = index / page_size * page_size;
        let (ax, aw) = if split {
            for y in top..status.saturating_sub(1) {
                queue!(
                    out,
                    MoveTo(x + browser_width + 2, y),
                    Fg(colors.separator),
                    Print('│')
                )?;
            }
            (x + browser_width + 5, (stage - browser_width - 5).min(25))
        } else {
            (x, browser_width)
        };
        header(out, ax, top, aw, "Actions")?;
        let visible = actions.iter().enumerate().skip(first).take(page_size);
        for (y, (i, action)) in (top + 2..).step_by(2).zip(visible) {
            let name = clipped(&action.name, aw.saturating_sub(2));
            queue!(out, MoveTo(ax, y))?;
            if i == index {
                queue!(out, Fg(colors.accent), Print(format!("│ {name}").bold()))?;
            } else {
                queue!(out, Fg(colors.normal), Print(format!("  {name}")))?;
            }
        }
    }
    draw_status(out, picker, &colors, width, status, error)?;
    queue!(out, ResetColor)?;
    Ok(page_size)
}

fn draw_browsers(
    out: &mut impl Write,
    picker: &Picker,
    colors: &Palette,
    (x, top, browser_width): (u16, u16, u16),
    status: u16,
    page: usize,
) -> io::Result<()> {
    let start = picker.index / page * page;
    header(out, x, top, browser_width, "Switchyard")?;
    if picker.browsers.is_empty() {
        queue!(
            out,
            MoveTo(x, top + 2),
            Fg(colors.description),
            Print(clipped("No browsers found", browser_width))
        )?;
    }
    let visible = picker.browsers.iter().enumerate().skip(start).take(page);
    for (y, (i, browser)) in (top + 2..).step_by(3).zip(visible) {
        let selected = i == picker.index;
        let name = clipped(&browser.name, browser_width.saturating_sub(2));
        let id = clipped(&browser.id, browser_width.saturating_sub(2));
        queue!(out, MoveTo(x, y))?;
        if selected {
            queue!(
                out,
                Fg(colors.accent),
                Print(format!("│ {name}").bold()),
                MoveTo(x, y + 1),
                Fg(colors.accent),
                Print("│ ")
            )?;
        } else {
            queue!(
                out,
                Fg(colors.normal),
                Print(format!("  {name}")),
                MoveTo(x, y + 1),
                Print("  ")
            )?;
        }
        queue!(out, Fg(colors.description), Print(id), ResetColor)?;
    }
    let pages = picker.browsers.len().div_ceil(page);
    if pages > 1 {
        let dots = clipped(
            &(0..pages)
                .map(|i| if i == start / page { '•' } else { '◦' })
                .collect::<String>(),
            browser_width,
        );
        queue!(
            out,
            MoveTo(x + centered(browser_width, &dots), status.saturating_sub(2)),
            Fg(colors.description),
            Print(dots)
        )?;
    }

    Ok(())
}

fn draw_status(
    out: &mut impl Write,
    picker: &Picker,
    colors: &Palette,
    width: u16,
    status: u16,
    error: Option<&str>,
) -> io::Result<()> {
    if let Some(error) = error {
        let message = clipped(error, width);
        queue!(
            out,
            MoveTo(centered(width, &message), status),
            Fg(Color::Red),
            Print(message)
        )?;
    } else if let Some(pos) = picker.cursor {
        let available = width.saturating_sub(4).min(30);
        let offset = (width.saturating_sub(available + 3)) / 2;
        let mut before = &picker.url[..pos];
        let mut len = before.width();
        while len > available as usize {
            let first = before.graphemes(true).next().unwrap();
            before = &before[first.len()..];
            len = len.saturating_sub(first.width());
        }
        let len = u16::try_from(len).unwrap_or(available);
        queue!(
            out,
            MoveTo(offset, status),
            Fg(colors.accent),
            Print("🔗 "),
            ResetColor
        )?;
        if picker.url.is_empty() {
            queue!(
                out,
                Fg(colors.subtle),
                Print(clipped("https://…", available))
            )?;
        } else {
            queue!(
                out,
                Print(before),
                Print(clipped(&picker.url[pos..], available - len))
            )?;
        }
        queue!(out, MoveTo(offset + 3 + len, status), Show)?;
    } else {
        let hint = if picker.action.is_some() {
            "← back  •  "
        } else if picker.selected().is_none_or(|b| b.actions.is_empty()) {
            ""
        } else {
            "→ actions  •  "
        };
        let text = format!("↑↓ navigate  •  ↩ launch  •  {hint}/ edit URL  •  q quit");
        let help = if text.width() <= usize::from(width) {
            text
        } else {
            clipped("↩ open   / URL   q quit", width)
        };
        queue!(
            out,
            MoveTo(centered(width, &help), status),
            Fg(colors.subtle),
            Print(help)
        )?;
    }

    Ok(())
}
