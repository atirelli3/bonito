//! Drawing: a function of the app state, nothing else.

use crate::app::{App, Focus, Functions, Loaded, view_name};
use crate::keymap::View;
use crate::kuna::single_line;
use crate::view::Pane;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, List, ListItem, Paragraph, Wrap};

/// The share of the width the function list takes, in percent.
const LIST_PERCENT: u16 = 30;
/// How many rows the status area has: a long message wraps instead of running off the screen.
const STATUS_ROWS: u16 = 2;
/// How many characters of the binary's file name the status line keeps.
const NAME_LIMIT: usize = 60;
/// How many characters of the whole status line are kept.
const STATUS_LIMIT: usize = 600;

/// Draws `app` into `frame`: the function list and the code pane side by side, the status below them.
pub fn render(frame: &mut Frame, app: &App) {
    let [body, status] = split_screen(frame.area());
    let [list, code] =
        Layout::horizontal([Constraint::Percentage(LIST_PERCENT), Constraint::Fill(1)]).areas(body);
    render_functions(frame, list, app);
    render_code(frame, code, app);
    render_status(frame, status, app);
}

/// The body and the status area of a screen of `area`.
fn split_screen(area: Rect) -> [Rect; 2] {
    Layout::vertical([Constraint::Min(1), Constraint::Length(STATUS_ROWS)]).areas(area)
}

/// How many rows of text each pane shows on a screen of `area`.
pub fn text_rows(area: Rect) -> usize {
    let [body, _] = split_screen(area);
    usize::from(Block::bordered().inner(body).height)
}

/// The last row of `area`.
fn last_row(area: Rect) -> Rect {
    Rect {
        y: area.bottom().saturating_sub(1),
        height: area.height.min(1),
        ..area
    }
}

/// The status area: the status line, with the pending keys at its right. An open prompt takes the last row of the
/// screen, so it shows even when the terminal is too short for the status area.
fn render_status(frame: &mut Frame, area: Rect, app: &App) {
    let status = Paragraph::new(status_line(app));
    if let Some((leader, text)) = app.keymap.prompt() {
        frame.render_widget(
            status,
            Rect {
                height: area.height.min(1),
                ..area
            },
        );
        render_prompt(frame, last_row(frame.area()), leader, text);
        return;
    }
    frame.render_widget(status.wrap(Wrap { trim: true }), area);
    let pending = app.keymap.pending();
    if !pending.is_empty() {
        frame.render_widget(Paragraph::new(pending).right_aligned(), last_row(area));
    }
}

/// The prompt on one row, showing its end when it is longer than the row, with the cursor after it.
// ponytail: one column per character; a wide character shifts the cursor.
fn render_prompt(frame: &mut Frame, area: Rect, leader: char, text: &str) {
    if area.is_empty() {
        return;
    }
    let shown = format!("{leader}{}", single_line(text, STATUS_LIMIT));
    let room = usize::from(area.width).saturating_sub(1);
    let skipped = shown.chars().count().saturating_sub(room);
    let tail: String = shown.chars().skip(skipped).collect();
    let column = u16::try_from(tail.chars().count()).unwrap_or_default();
    frame.render_widget(Paragraph::new(tail), area);
    frame.set_cursor_position((area.x + column, area.y));
}

/// A bordered pane; the one that has the focus has a double border.
fn pane_block<'a>(title: impl Into<Line<'a>>, focused: bool) -> Block<'a> {
    let border = if focused {
        BorderType::Double
    } else {
        BorderType::Plain
    };
    Block::bordered().border_type(border).title(title)
}

/// The function list, as many rows as fit.
fn render_functions(frame: &mut Frame, area: Rect, app: &App) {
    let block = pane_block("Functions", app.focus == Focus::List);
    let rows = usize::from(block.inner(area).height);
    frame.render_widget(List::new(function_items(app, rows)).block(block), area);
}

/// The list rows: the names in the window, at most `rows` of them so a huge binary costs one screen, not one
/// list. The selected one is reversed, as is every character a visual selection covers.
fn function_items(app: &App, rows: usize) -> Vec<ListItem<'_>> {
    match &app.functions {
        Functions::Loading => vec![ListItem::new("loading…")],
        Functions::Failed => vec![ListItem::new("failed")],
        Functions::Ready(list) if list.is_empty() => vec![ListItem::new("no functions")],
        Functions::Ready(_) => {
            let list = &app.list;
            let selection = list.selection();
            let names = list.lines().iter().enumerate();
            names
                .skip(list.top())
                .take(rows)
                .map(|(at, name)| {
                    let cols = selection.and_then(|s| s.row_range(at, name.chars().count()));
                    let item = ListItem::new(highlighted(name, cols));
                    match selection.is_none() && at == list.line() {
                        true => item.style(Style::new().add_modifier(Modifier::REVERSED)),
                        false => item,
                    }
                })
                .collect()
        }
    }
}

/// `text` with the half-open column range `cols` reversed (vim's visual highlight); the whole line as before
/// when `cols` is `None`.
fn highlighted(text: &str, cols: Option<(usize, usize)>) -> Line<'_> {
    let Some((start, end)) = cols else {
        return Line::raw(text);
    };
    let chars: Vec<char> = text.chars().collect();
    let start = start.min(chars.len());
    let end = end.min(chars.len()).max(start);
    let before: String = chars[..start].iter().collect();
    let selected: String = chars[start..end].iter().collect();
    let after: String = chars[end..].iter().collect();
    Line::from(vec![
        Span::raw(before),
        Span::styled(selected, Style::new().add_modifier(Modifier::REVERSED)),
        Span::raw(after),
    ])
}

/// The code pane: the lines of the view shown with the cursor in them, or what stands in their place.
fn render_code(frame: &mut Frame, area: Rect, app: &App) {
    let focused = app.focus == Focus::Code;
    let Some((shown, loaded)) = app.current() else {
        let none = Paragraph::new("no function selected").block(pane_block("Code", focused));
        frame.render_widget(none, area);
        return;
    };
    let title = format!("{} · {}", shown.name, view_name(shown.request.view));
    let block = pane_block(title, focused);
    let inner = block.inner(area);
    match loaded {
        Loaded::Loading => frame.render_widget(Paragraph::new("loading…").block(block), area),
        Loaded::Failed(why) => {
            let why = Paragraph::new(why.as_str()).wrap(Wrap { trim: true });
            frame.render_widget(why.block(block), area);
        }
        Loaded::Ready(pane, _) => {
            // ponytail: stateless, so the cursor sticks to the right edge when the line is wider than the pane.
            let first = (pane.col() + 1).saturating_sub(usize::from(inner.width).max(1));
            let selection = pane.selection();
            let lines: Vec<Line> = pane
                .lines()
                .iter()
                .enumerate()
                .skip(pane.top())
                .take(usize::from(inner.height))
                .map(|(row, line)| {
                    let cols = selection.and_then(|s| s.row_range(row, line.chars().count()));
                    highlighted(line, cols)
                })
                .collect();
            let scroll = (0, u16::try_from(first).unwrap_or(u16::MAX));
            frame.render_widget(Paragraph::new(lines).scroll(scroll).block(block), area);
            if focused && !inner.is_empty() {
                frame.set_cursor_position(cursor_in(inner, pane, first));
            }
        }
    }
}

/// Where the cursor of `pane` is on the screen, `inner` being the text area and `first` the first column shown.
// ponytail: one column per character; a wide character shifts the cursor.
fn cursor_in(inner: Rect, pane: &Pane, first: usize) -> (u16, u16) {
    let column = u16::try_from(pane.col().saturating_sub(first)).unwrap_or(0);
    let row = u16::try_from(pane.line().saturating_sub(pane.top())).unwrap_or(0);
    (
        inner.x + column.min(inner.width.saturating_sub(1)),
        inner.y + row.min(inner.height.saturating_sub(1)),
    )
}

/// `state`, what is loading, the last message, what kuna said, the version warning, then `name · kuna VERSION`;
/// cleaned for the terminal. The reasons come first: on a narrow terminal the end of the line is what gets cut.
fn status_line(app: &App) -> String {
    let state = match &app.functions {
        Functions::Loading => "loading…".to_string(),
        Functions::Ready(list) => format!("functions: {}", list.len()),
        Functions::Failed => "failed".to_string(),
    };
    let path = app.binary.as_path();
    let name = path.file_name().unwrap_or(path.as_os_str());
    let name = single_line(&name.to_string_lossy(), NAME_LIMIT);
    let mut parts = vec![state];
    parts.extend(app.loading());
    parts.extend(app.unpack_note().map(str::to_string));
    // `loading()` already says "running …" while the rea pane itself is shown; this note is only for a `:rea`
    // still running in the background, after the user moved away from its pane.
    let rea_pane_shown = matches!(
        app.current(),
        Some((shown, Loaded::Loading)) if shown.request.view == View::Rea
    );
    if !rea_pane_shown {
        parts.extend(app.rea_note().map(str::to_string));
    }
    parts.extend([&app.message, &app.status].into_iter().flatten().cloned());
    parts.extend(app.view_note().map(str::to_string));
    parts.extend(app.options_note());
    parts.extend(app.export_note());
    parts.extend(app.reference_note());
    parts.extend(app.warning.clone());
    parts.push(format!("{name} · kuna {}", app.kuna_version));
    single_line(&parts.join(" · "), STATUS_LIMIT)
}

#[cfg(test)]
mod tests;
