//! Tests for drawing: the rendered frame, the status line, and the selection highlight.

use super::*;
use crate::app::{Msg, Request};
use crate::keymap::View;
use crate::kuna::{Error, Function, Reply};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

fn function(name: &str) -> Function {
    let text = format!(r#"{{"name":"{name}","address":4198720,"size":32}}"#);
    serde_json::from_str(&text).expect("a function")
}

/// An app and the queue its requests for the worker go to.
fn new_app(binary: &str, version: &str, warning: Option<&str>) -> (App, Receiver<Request>) {
    let (requests, queue) = mpsc::channel();
    let warning = warning.map(str::to_string);
    let app = App::new(
        PathBuf::from(binary),
        version.to_string(),
        warning,
        requests,
    );
    (app, queue)
}

/// An app whose queue is gone: nothing it asks for is received.
fn app(binary: &str) -> App {
    new_app(binary, "1.1005", None).0
}

/// The rows of a `width` x `height` frame of `app`, one string per row.
fn rows(app: &App, width: u16, height: u16) -> Vec<String> {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("a test terminal");
    terminal.draw(|frame| render(frame, app)).expect("draws");
    let buffer = terminal.backend().buffer();
    match width {
        0 => Vec::new(),
        _ => buffer
            .content()
            .chunks(usize::from(width))
            .map(|row| row.iter().map(|cell| cell.symbol()).collect())
            .collect(),
    }
}

fn screen(app: &App, width: u16, height: u16) -> String {
    rows(app, width, height).join("\n")
}

fn ready(app: &mut App, names: &[&str]) {
    let data = names.iter().map(|name| function(name)).collect();
    let reply = Reply { data, notes: None };
    app.update(Msg::Functions(Ok(reply))).expect("updates");
}

#[test]
fn a_loading_frame_has_the_list_the_code_pane_and_the_status() {
    let rows = rows(&app("/samples/hello.elf"), 80, 12);
    assert!(
        rows[0].contains("Functions") && rows[0].contains("Code"),
        "{rows:?}"
    );
    assert!(rows[1].contains("loading…"), "{rows:?}");
    let status = rows[10..].join("\n");
    assert!(
        status.contains("loading… · hello.elf · kuna 1.1005"),
        "{status}"
    );
}

#[test]
fn a_ready_frame_lists_the_functions_and_counts_them() {
    let mut app = app("hello.elf");
    ready(&mut app, &["square", "add", "main", "_start"]);
    let screen = screen(&app, 80, 12);
    for name in ["square", "add", "main", "_start"] {
        assert!(screen.contains(name), "{screen}");
    }
    assert!(screen.contains("functions: 4 · hello.elf"), "{screen}");
}

#[test]
fn the_list_builds_only_the_rows_that_fit() {
    let names: Vec<String> = (0..50).map(|n| format!("fn_{n:02}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut app = app("big.elf");
    ready(&mut app, &names);
    assert_eq!(function_items(&app, 3).len(), 3);
    assert_eq!(function_items(&app, 0).len(), 0);
    assert_eq!(function_items(&app, 500).len(), 50);
    assert_eq!(function_items(&self::app("x.elf"), 0).len(), 1);
}

#[test]
fn a_failed_frame_shows_why_on_a_narrow_terminal_with_a_long_name() {
    let mut app = app(&format!("/samples/{}.elf", "d".repeat(150)));
    app.update(Msg::Functions(Err(Error::NotOnPath)))
        .expect("updates");
    let screen = screen(&app, 40, 8);
    assert!(screen.contains("failed · kuna not found"), "{screen}");
}

#[test]
fn the_options_in_use_are_shown_on_the_status_line_while_any_is_set() {
    let mut app = app("hello.elf");
    assert!(!status_line(&app).contains("options:"));
    type_text(&mut app, ":set! namestyle ghidra");
    enter(&mut app);
    assert!(status_line(&app).contains("decompile options: namestyle=ghidra"));
}

#[test]
fn a_reference_kuna_could_not_load_is_shown_on_the_status_line() {
    let mut app = app("hello.elf");
    let failed = Msg::Reference(Err(crate::kuna::Error::Cancelled));
    app.update(failed).expect("updates");
    let screen = screen(&app, 200, 12);
    assert!(
        screen.contains("options and docs could not be loaded"),
        "{screen}"
    );
}

#[test]
fn what_kuna_said_and_the_version_warning_are_both_shown() {
    let (mut app, _queue) = new_app("hello.elf", "1.1006", Some("tested with 1.1005"));
    let reply = Reply {
        data: vec![function("main")],
        notes: Some("repaired the header".to_string()),
    };
    app.update(Msg::Functions(Ok(reply))).expect("updates");
    let screen = screen(&app, 100, 12);
    assert!(screen.contains("repaired the header"), "{screen}");
    assert!(screen.contains("tested with 1.1005"), "{screen}");
}

#[test]
fn a_hostile_file_name_is_cleaned() {
    let line = status_line(&app("/samples/evil\u{1b}[2Jname\u{202e}.elf"));
    assert_eq!(line, "loading… · evil [2Jname .elf · kuna 1.1005");
}

#[test]
fn hostile_text_in_the_messages_is_cleaned() {
    let (mut app, _queue) = new_app("a.elf", "1", Some("warn\u{1b}[31m\u{202e}"));
    let reply = Reply {
        data: Vec::new(),
        notes: Some("note\u{1b}[2J".to_string()),
    };
    app.update(Msg::Functions(Ok(reply))).expect("updates");
    let line = status_line(&app);
    assert!(
        !line.contains('\u{1b}') && !line.contains('\u{202e}'),
        "{line:?}"
    );
    assert!(
        line.contains("note [2J") && line.contains("warn [31m"),
        "{line:?}"
    );
}

#[test]
fn a_long_file_name_is_cut() {
    let line = status_line(&app(&format!("/samples/{}", "n".repeat(70))));
    let name = line.rsplit(" · ").nth(1).expect("the name part");
    assert_eq!(name.chars().count(), NAME_LIMIT);
}

/// Types `text` as plain key presses.
fn type_text(app: &mut App, text: &str) {
    for c in text.chars() {
        let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
        app.update(Msg::Input(Ok(Event::Key(key))))
            .expect("updates");
    }
}

/// Where the cursor ends up after drawing `app` on a `width` x `height` terminal.
fn cursor_after(app: &App, width: u16, height: u16) -> (u16, u16) {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("a test terminal");
    terminal.draw(|frame| render(frame, app)).expect("draws");
    let position = terminal.get_cursor_position().expect("a cursor position");
    (position.x, position.y)
}

#[test]
fn an_open_prompt_is_on_the_last_row_with_the_cursor_after_it() {
    let mut app = app("hello.elf");
    type_text(&mut app, ":ab");
    let rows = rows(&app, 40, 8);
    assert!(rows[7].starts_with(":ab"), "{rows:?}");
    assert_eq!(cursor_after(&app, 40, 8), (3, 7));
}

#[test]
fn the_status_stays_above_the_prompt() {
    let mut app = app("hello.elf");
    type_text(&mut app, ":");
    let rows = rows(&app, 60, 8);
    assert!(rows[6].contains("loading… · hello.elf"), "{rows:?}");
}

#[test]
fn a_search_prompt_shows_its_leader() {
    let mut forward = app("hello.elf");
    type_text(&mut forward, "/foo");
    assert!(rows(&forward, 40, 8)[7].starts_with("/foo"));
    let mut backward = app("hello.elf");
    type_text(&mut backward, "?foo");
    assert!(rows(&backward, 40, 8)[7].starts_with("?foo"));
}

#[test]
fn a_prompt_longer_than_the_row_shows_its_end() {
    let mut app = app("hello.elf");
    type_text(&mut app, &format!(":{}END", "a".repeat(60)));
    let rows = rows(&app, 20, 8);
    // 19 columns of text and one blank under the cursor.
    assert_eq!(rows[7], format!("{}END ", "a".repeat(16)));
    assert_eq!(cursor_after(&app, 20, 8), (19, 7));
}

#[test]
fn a_prompt_that_exactly_fits_keeps_its_leader_and_the_cursor_after_it() {
    let mut app = app("hello.elf");
    type_text(&mut app, &format!(":{}", "a".repeat(18)));
    let rows = rows(&app, 20, 8);
    assert_eq!(rows[7], format!(":{} ", "a".repeat(18)));
    assert_eq!(cursor_after(&app, 20, 8), (19, 7));
}

#[test]
fn the_prompt_shows_on_terminals_too_short_for_the_status_area() {
    let mut app = app("hello.elf");
    type_text(&mut app, ":abc");
    for height in 1..=3 {
        let rows = rows(&app, 30, height);
        let last = rows.last().expect("a last row");
        assert!(last.starts_with(":abc"), "height {height}: {rows:?}");
        assert_eq!(cursor_after(&app, 30, height), (4, height - 1));
    }
}

#[test]
fn the_last_message_is_in_the_status_line() {
    let mut app = app("hello.elf");
    type_text(&mut app, ":nope");
    app.update(Msg::Input(Ok(Event::Key(KeyEvent::new(
        KeyCode::Enter,
        KeyModifiers::NONE,
    )))))
    .expect("updates");
    let line = status_line(&app);
    assert!(
        line.starts_with("loading… · not a command: nope · hello.elf"),
        "{line}"
    );
}

#[test]
fn no_prompt_without_a_prompt_and_pending_keys_show_on_the_right() {
    let mut app = app("hello.elf");
    assert!(!screen(&app, 30, 8).contains("2g"));
    type_text(&mut app, "2g");
    let rows = rows(&app, 30, 8);
    assert!(rows[7].trim_end().ends_with("2g"), "{rows:?}");
    assert!(rows[6].contains("loading…"), "{rows:?}");
}

#[test]
fn terminals_of_any_tiny_size_do_not_panic_with_a_prompt_open() {
    let mut app = app("hello.elf");
    type_text(&mut app, ":abc");
    for width in 0..=3 {
        for height in 0..=3 {
            rows(&app, width, height);
            cursor_after(&app, width, height);
        }
    }
}

#[test]
fn terminals_of_any_tiny_size_do_not_panic() {
    let mut app = app("hello.elf");
    ready(&mut app, &["main"]);
    for width in 0..=3 {
        for height in 0..=3 {
            rows(&app, width, height);
        }
    }
    assert!(screen(&app, 4, 3).contains("func"));
}

fn enter(app: &mut App) {
    let key = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
    app.update(Msg::Input(Ok(Event::Key(key))))
        .expect("updates");
}

/// An app that listed `main` and `add`, with `main` opened in the decompile view (not answered yet), and the
/// queue of requests.
fn opened() -> (App, Receiver<Request>) {
    let (mut app, queue) = new_app("hello.elf", "1.1005", None);
    ready(&mut app, &["main", "add"]);
    // What `run` does on a 100 x 12 screen.
    app.set_rows(text_rows(Rect::new(0, 0, 100, 12)));
    enter(&mut app);
    (app, queue)
}

fn answer_with(app: &mut App, lines: &[&str]) {
    let data = lines.iter().map(|line| line.to_string()).collect();
    let answer = Ok(Reply { data, notes: None });
    app.update(Msg::Code {
        view: View::Decompile,
        address: 4_198_720,
        generation: 0,
        answer,
    })
    .expect("updates");
}

#[test]
fn the_selected_function_is_reversed() {
    let mut app = app("hello.elf");
    ready(&mut app, &["square", "add"]);
    app.set_rows(text_rows(Rect::new(0, 0, 60, 10)));
    let mut terminal = Terminal::new(TestBackend::new(60, 10)).expect("a test terminal");
    terminal.draw(|frame| render(frame, &app)).expect("draws");
    let buffer = terminal.backend().buffer();
    let reversed = |y: u16| {
        buffer
            .cell((1, y))
            .is_some_and(|cell| cell.style().add_modifier.contains(Modifier::REVERSED))
    };
    assert!(reversed(1) && !reversed(2));
    type_text(&mut app, "j");
    terminal.draw(|frame| render(frame, &app)).expect("draws");
    let buffer = terminal.backend().buffer();
    let reversed = |y: u16| {
        buffer
            .cell((1, y))
            .is_some_and(|cell| cell.style().add_modifier.contains(Modifier::REVERSED))
    };
    assert!(!reversed(1) && reversed(2));
}

#[test]
fn a_char_wise_selection_in_the_list_reverses_only_the_selected_columns() {
    let mut app = app("hello.elf");
    ready(&mut app, &["alpha", "beta"]);
    app.set_rows(text_rows(Rect::new(0, 0, 60, 10)));
    type_text(&mut app, "vll");
    let mut terminal = Terminal::new(TestBackend::new(60, 10)).expect("a test terminal");
    terminal.draw(|frame| render(frame, &app)).expect("draws");
    let buffer = terminal.backend().buffer();
    let reversed = |x: u16| {
        buffer
            .cell((x, 1))
            .is_some_and(|cell| cell.style().add_modifier.contains(Modifier::REVERSED))
    };
    assert!(reversed(1) && reversed(2) && reversed(3) && !reversed(4));
}

#[test]
fn a_line_wise_selection_in_the_list_reverses_whole_rows() {
    let mut app = app("hello.elf");
    ready(&mut app, &["alpha", "beta", "gamma"]);
    app.set_rows(text_rows(Rect::new(0, 0, 60, 10)));
    type_text(&mut app, "Vj");
    let mut terminal = Terminal::new(TestBackend::new(60, 10)).expect("a test terminal");
    terminal.draw(|frame| render(frame, &app)).expect("draws");
    let buffer = terminal.backend().buffer();
    let reversed = |y: u16| {
        buffer
            .cell((1, y))
            .is_some_and(|cell| cell.style().add_modifier.contains(Modifier::REVERSED))
    };
    assert!(reversed(1) && reversed(2) && !reversed(3));
}

#[test]
fn the_list_scrolls_with_the_selection() {
    let names: Vec<String> = (0..50).map(|n| format!("fn_{n:02}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut app = app("big.elf");
    ready(&mut app, &names);
    app.set_rows(8);
    type_text(&mut app, "G");
    let screen = screen(&app, 60, 12);
    assert!(
        screen.contains("fn_49") && !screen.contains("fn_00"),
        "{screen}"
    );
}

#[test]
fn a_binary_without_functions_and_a_pane_without_a_view_say_so() {
    let mut app = app("hello.elf");
    assert!(screen(&app, 80, 12).contains("no function selected"));
    ready(&mut app, &[]);
    assert!(screen(&app, 80, 12).contains("no functions"));
}

#[test]
fn the_code_pane_shows_the_lines_under_the_name_and_the_view() {
    let (mut app, _queue) = opened();
    answer_with(&mut app, &["int main(void)", "{", "}"]);
    let screen = screen(&app, 100, 12);
    assert!(screen.contains("main · decompile"), "{screen}");
    assert!(screen.contains("int main(void)"), "{screen}");
}

#[test]
fn a_char_wise_selection_in_the_code_pane_is_reversed() {
    let (mut app, _queue) = opened();
    answer_with(&mut app, &["hello world"]);
    type_text(&mut app, "vll");
    let mut terminal = Terminal::new(TestBackend::new(20, 10)).expect("a test terminal");
    terminal.draw(|frame| render(frame, &app)).expect("draws");
    let buffer = terminal.backend().buffer();
    // The list takes 30% of a 20-wide screen (6 columns); the code pane's border and text follow at x=6/7.
    let reversed = |x: u16| {
        buffer
            .cell((x, 1))
            .is_some_and(|cell| cell.style().add_modifier.contains(Modifier::REVERSED))
    };
    assert!(reversed(7) && reversed(8) && reversed(9) && !reversed(10));
}

#[test]
fn a_line_wise_selection_in_the_code_pane_reverses_whole_lines() {
    let (mut app, _queue) = opened();
    answer_with(&mut app, &["one", "two", "three"]);
    type_text(&mut app, "Vj");
    let mut terminal = Terminal::new(TestBackend::new(20, 10)).expect("a test terminal");
    terminal.draw(|frame| render(frame, &app)).expect("draws");
    let buffer = terminal.backend().buffer();
    let reversed = |y: u16| {
        buffer
            .cell((7, y))
            .is_some_and(|cell| cell.style().add_modifier.contains(Modifier::REVERSED))
    };
    assert!(reversed(1) && reversed(2) && !reversed(3));
}

#[test]
fn while_a_view_loads_the_pane_and_the_status_say_so() {
    let (app, _queue) = opened();
    let screen = screen(&app, 100, 12);
    assert!(screen.contains("main · decompile"), "{screen}");
    assert!(screen.contains("loading…"), "{screen}");
    assert!(status_line(&app).contains("decompiling main…"), "{screen}");
}

#[test]
fn a_failed_view_shows_why_in_the_pane() {
    let (mut app, _queue) = opened();
    let answer = Err(Error::Cancelled);
    let failed = Msg::Code {
        view: View::Decompile,
        address: 4_198_720,
        generation: 0,
        answer,
    };
    app.update(failed).expect("updates");
    let rows = rows(&app, 100, 12);
    assert!(
        rows[1..10]
            .iter()
            .any(|row| row.contains("the kuna call was cancelled")),
        "{rows:?}"
    );
}

#[test]
fn the_cursor_is_in_the_code_pane_and_follows_the_keys() {
    let (mut app, _queue) = opened();
    answer_with(&mut app, &["int main(void)", "{", "}"]);
    assert_eq!(cursor_after(&app, 100, 12), (31, 1));
    type_text(&mut app, "j");
    assert_eq!(cursor_after(&app, 100, 12), (31, 2));
    type_text(&mut app, "kl");
    assert_eq!(cursor_after(&app, 100, 12), (32, 1));
}

#[test]
fn a_long_line_scrolls_sideways_to_keep_the_cursor_in_the_pane() {
    let (mut app, _queue) = opened();
    let long = format!("{}END", "a".repeat(197));
    answer_with(&mut app, &[&long]);
    type_text(&mut app, "$");
    let screen = screen(&app, 100, 12);
    assert!(screen.contains("END"), "{screen}");
    assert_eq!(cursor_after(&app, 100, 12), (98, 1));
}

#[test]
fn a_code_pane_scrolled_down_shows_the_cursor_line_and_puts_the_cursor_on_it() {
    let (mut app, _queue) = opened();
    let lines: Vec<String> = (0..30).map(|n| format!("line {n:02}")).collect();
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    answer_with(&mut app, &lines);
    type_text(&mut app, "G");
    let screen = screen(&app, 100, 12);
    assert!(
        screen.contains("line 29") && !screen.contains("line 00"),
        "{screen}"
    );
    assert_eq!(cursor_after(&app, 100, 12), (31, 8));
}

#[test]
fn the_disassembly_view_is_titled_as_one() {
    let (mut app, _queue) = opened();
    type_text(&mut app, "ga");
    let answer = Ok(Reply {
        data: vec!["0x201140  PUSH RAX".to_string()],
        notes: None,
    });
    let msg = Msg::Code {
        view: View::Disassembly,
        address: 4_198_720,
        generation: 0,
        answer,
    };
    app.update(msg).expect("updates");
    let screen = screen(&app, 100, 12);
    assert!(screen.contains("main · disassembly"), "{screen}");
    assert!(screen.contains("PUSH RAX"), "{screen}");
}

#[test]
fn the_notes_of_the_view_shown_reach_the_status_line() {
    let (mut app, _queue) = opened();
    let reply = Reply {
        data: vec!["x".to_string()],
        notes: Some("the listing stops at 0x18".to_string()),
    };
    let msg = Msg::Code {
        view: View::Decompile,
        address: 4_198_720,
        generation: 0,
        answer: Ok(reply),
    };
    app.update(msg).expect("updates");
    assert!(status_line(&app).contains("the listing stops at 0x18"));
}

#[test]
fn the_pane_with_the_focus_has_the_double_border() {
    let (mut app, _queue) = opened();
    let corners = |app: &App| {
        let rows = rows(app, 100, 12);
        (rows[0].chars().next(), rows[0].chars().nth(30))
    };
    assert_eq!(corners(&app), (Some('┌'), Some('╔')));
    let ctrl_w = KeyEvent::new(KeyCode::Char('w'), KeyModifiers::CONTROL);
    app.update(Msg::Input(Ok(Event::Key(ctrl_w))))
        .expect("updates");
    type_text(&mut app, "h");
    assert_eq!(corners(&app), (Some('╔'), Some('┌')));
}

#[test]
fn the_panes_show_the_screen_less_the_status_and_the_borders() {
    assert_eq!(text_rows(Rect::new(0, 0, 80, 12)), 8);
    assert_eq!(text_rows(Rect::new(0, 0, 80, 3)), 0);
    assert_eq!(text_rows(Rect::new(0, 0, 0, 0)), 0);
}

#[test]
fn terminals_of_any_tiny_size_do_not_panic_with_code_shown() {
    let (mut app, _queue) = opened();
    answer_with(&mut app, &["int main(void)", "{", "}"]);
    for width in 0..=3 {
        for height in 0..=3 {
            rows(&app, width, height);
            cursor_after(&app, width, height);
        }
    }
}
