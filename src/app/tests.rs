//! Tests for the app state, the loop and the worker.
use super::*;
use crate::cache::{Cache, Key};
use crate::kuna::{Kuna, Scratch};
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyModifiers};
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

/// An app and the queue its requests for the worker go to.
fn app_with(binary: &str, version: &str, warning: Option<&str>) -> (App, Receiver<Request>) {
    let (requests, queue) = mpsc::channel();
    let app = App::new(
        PathBuf::from(binary),
        version.to_string(),
        warning.map(str::to_string),
        requests,
    );
    (app, queue)
}

/// An app whose queue is gone: nothing it asks for is received.
fn app() -> App {
    app_with("/samples/hello.elf", "1.1005", None).0
}

fn function(name: &str) -> Function {
    let text = format!(r#"{{"name":"{name}","address":4198720,"size":32}}"#);
    serde_json::from_str(&text).expect("a function")
}

fn answer(names: &[&str], notes: Option<&str>) -> Msg {
    Msg::Functions(Ok(Reply {
        data: names.iter().map(|name| function(name)).collect(),
        notes: notes.map(str::to_string),
    }))
}

fn key(code: KeyCode, modifiers: KeyModifiers, kind: KeyEventKind) -> Msg {
    Msg::Input(Ok(Event::Key(KeyEvent::new_with_kind(
        code, modifiers, kind,
    ))))
}

fn press(code: KeyCode) -> Msg {
    key(code, KeyModifiers::NONE, KeyEventKind::Press)
}

#[test]
fn q_quits() {
    let mut app = app();
    app.update(press(KeyCode::Char('q'))).expect("updates");
    assert!(!app.running());
}

#[test]
fn ctrl_c_quits() {
    let mut app = app();
    let ctrl_c = key(
        KeyCode::Char('c'),
        KeyModifiers::CONTROL,
        KeyEventKind::Press,
    );
    app.update(ctrl_c).expect("updates");
    assert!(!app.running());
}

#[test]
fn other_keys_and_a_key_release_do_not_quit() {
    let mut app = app();
    app.update(press(KeyCode::Char('x'))).expect("updates");
    app.update(press(KeyCode::Char('c'))).expect("updates");
    let release = key(
        KeyCode::Char('q'),
        KeyModifiers::NONE,
        KeyEventKind::Release,
    );
    app.update(release).expect("updates");
    app.update(Msg::Input(Ok(Event::Resize(80, 24))))
        .expect("updates");
    assert!(app.running());
}

/// Types `text` as plain key presses.
fn type_text(app: &mut App, text: &str) {
    for c in text.chars() {
        app.update(press(KeyCode::Char(c))).expect("updates");
    }
}

fn enter(app: &mut App) {
    app.update(press(KeyCode::Enter)).expect("updates");
}

#[test]
fn colon_q_enter_quits_but_not_before_enter() {
    let mut app = app();
    type_text(&mut app, ":q");
    assert!(app.running());
    enter(&mut app);
    assert!(!app.running());
}

#[test]
fn quit_commands_quit() {
    for command in [":quit", ":q!", ":q", ": q "] {
        let mut app = app();
        type_text(&mut app, command);
        enter(&mut app);
        assert!(!app.running(), "{command}");
    }
}

#[test]
fn zz_quits() {
    let mut app = app();
    type_text(&mut app, "ZZ");
    assert!(!app.running());
}

#[test]
fn an_unknown_command_is_reported_and_the_app_keeps_running() {
    let mut app = app();
    type_text(&mut app, ":nope now");
    enter(&mut app);
    assert!(app.running());
    assert_eq!(app.message.as_deref(), Some("not a command: nope now"));
    assert_eq!(app.status, None);
}

#[test]
fn a_bad_command_does_not_hide_why_kuna_failed() {
    let mut app = app();
    app.update(Msg::Functions(Err(kuna::Error::NotOnPath)))
        .expect("updates");
    let why = app.status.clone();
    type_text(&mut app, ":help");
    enter(&mut app);
    assert_eq!(app.message.as_deref(), Some("not a command: help"));
    assert_eq!(app.status, why);
    assert!(why.is_some());
}

#[test]
fn a_late_answer_from_kuna_does_not_erase_a_command_message() {
    let mut app = app();
    type_text(&mut app, ":nope");
    enter(&mut app);
    app.update(answer(&["main"], Some("repaired the header")))
        .expect("updates");
    assert_eq!(app.message.as_deref(), Some("not a command: nope"));
    assert_eq!(app.status.as_deref(), Some("repaired the header"));
}

#[test]
fn the_next_key_clears_the_message() {
    let mut app = app();
    type_text(&mut app, ":nope");
    enter(&mut app);
    assert!(app.message.is_some());
    type_text(&mut app, "j");
    assert_eq!(app.message, None);
}

#[test]
fn a_blank_command_says_nothing() {
    let mut app = app();
    type_text(&mut app, ":   ");
    enter(&mut app);
    assert_eq!(app.message, None);
    assert!(app.running());
}

#[test]
fn escape_closes_a_prompt_without_running_it() {
    let mut app = app();
    type_text(&mut app, ":q");
    app.update(press(KeyCode::Esc)).expect("updates");
    assert_eq!(app.keymap.prompt(), None);
    assert!(app.running());
}

#[test]
fn q_is_text_inside_a_prompt() {
    let mut app = app();
    type_text(&mut app, ":qq");
    assert!(app.running());
    enter(&mut app);
    assert_eq!(app.message.as_deref(), Some("not a command: qq"));
}

#[test]
fn ctrl_c_in_a_prompt_closes_it_and_a_second_one_quits() {
    let mut app = app();
    let ctrl_c = || {
        key(
            KeyCode::Char('c'),
            KeyModifiers::CONTROL,
            KeyEventKind::Press,
        )
    };
    type_text(&mut app, ":ab");
    app.update(ctrl_c()).expect("updates");
    assert!(app.running());
    assert_eq!(app.keymap.prompt(), None);
    app.update(ctrl_c()).expect("updates");
    assert!(!app.running());
}

#[test]
fn motions_on_a_list_that_is_not_there_yet_are_silent() {
    let mut app = app();
    type_text(&mut app, "5jggGzz");
    assert!(app.running());
    assert_eq!(
        (app.status.as_deref(), app.message.as_deref()),
        (None, None)
    );
    assert!(matches!(app.functions, Functions::Loading));
}

#[test]
fn the_call_graph_with_no_function_to_show_says_why() {
    let mut app = app();
    type_text(&mut app, "gc");
    assert_eq!(
        app.message.as_deref(),
        Some("the functions are still loading")
    );
    assert!(app.running());
}

#[test]
fn a_view_with_no_function_to_show_says_why() {
    let mut app = app();
    type_text(&mut app, "gd");
    assert_eq!(
        app.message.as_deref(),
        Some("the functions are still loading")
    );
    app.update(Msg::Functions(Err(kuna::Error::Cancelled)))
        .expect("updates");
    enter(&mut app);
    assert_eq!(
        app.message.as_deref(),
        Some("the functions could not be listed")
    );
    let (mut app, _queue) = listed(&[]);
    enter(&mut app);
    assert_eq!(app.message.as_deref(), Some("no function selected"));
    assert!(app.shown.is_none());
}

#[test]
fn the_functions_fill_the_list_and_keep_the_version_warning() {
    let (mut app, _queue) = app_with("a", "9", Some("old kuna"));
    app.update(answer(&["main", "add"], None)).expect("updates");
    assert!(matches!(&app.functions, Functions::Ready(list) if list.len() == 2));
    assert_eq!(app.list.lines(), ["main", "add"]);
    assert_eq!(app.warning.as_deref(), Some("old kuna"));
    assert_eq!(app.status, None);
}

#[test]
fn what_kuna_said_while_succeeding_does_not_replace_the_warning() {
    let (mut app, _queue) = app_with("a", "9", Some("old kuna"));
    app.update(answer(&["main"], Some("repaired the header")))
        .expect("updates");
    assert_eq!(app.status.as_deref(), Some("repaired the header"));
    assert_eq!(app.warning.as_deref(), Some("old kuna"));
}

#[test]
fn a_failed_call_does_not_replace_the_warning() {
    let (mut app, _queue) = app_with("a", "9", Some("old kuna"));
    app.update(Msg::Functions(Err(kuna::Error::Cancelled)))
        .expect("updates");
    assert_eq!(app.warning.as_deref(), Some("old kuna"));
}

#[test]
fn a_failed_call_shows_its_error() {
    let mut app = app();
    app.update(Msg::Functions(Err(kuna::Error::Cancelled)))
        .expect("updates");
    assert!(matches!(app.functions, Functions::Failed));
    assert_eq!(app.status.as_deref(), Some("the kuna call was cancelled"));
    assert!(app.running());
}

#[test]
fn a_terminal_that_cannot_be_read_is_an_error() {
    let mut app = app();
    let failure = Msg::Input(Err(io::Error::other("gone")));
    assert!(app.update(failure).is_err());
}

#[cfg(unix)]
#[test]
fn a_signal_stops_the_app_with_an_error_naming_it() {
    let error = app().update(Msg::Signal("SIGTERM")).expect_err("stops");
    assert_eq!(error.to_string(), "stopped by SIGTERM");
}

#[cfg(unix)]
#[test]
fn a_hangup_reaches_the_loop_as_a_message() {
    let (tx, rx) = mpsc::channel();
    spawn_signals(tx).expect("starts");
    signal_hook::low_level::raise(signal_hook::consts::SIGHUP).expect("raises");
    let msg = rx.recv_timeout(std::time::Duration::from_secs(2));
    assert!(matches!(msg, Ok(Msg::Signal("SIGHUP"))));
}

#[cfg(unix)]
#[test]
fn a_repeated_signal_reaches_the_loop_too() {
    let (tx, rx) = mpsc::channel();
    spawn_signals(tx).expect("starts");
    for _ in 0..2 {
        signal_hook::low_level::raise(signal_hook::consts::SIGHUP).expect("raises");
        let msg = rx.recv_timeout(std::time::Duration::from_secs(2));
        assert!(
            matches!(msg, Ok(Msg::Signal("SIGHUP"))),
            "{:?}",
            msg.is_ok()
        );
    }
}

fn screen(terminal: &Terminal<TestBackend>) -> String {
    let buffer = terminal.backend().buffer();
    buffer.content().iter().map(|cell| cell.symbol()).collect()
}

/// A sender for what the loop starts itself; nothing reads its end.
fn spare() -> Sender<Msg> {
    mpsc::channel().0
}

fn terminal() -> Terminal<TestBackend> {
    Terminal::new(TestBackend::new(100, 3)).expect("a test terminal")
}

#[test]
fn the_loop_draws_each_answer_and_stops_on_q() {
    let (tx, rx) = mpsc::channel();
    tx.send(answer(&["main"], None)).expect("sends");
    tx.send(press(KeyCode::Char('q'))).expect("sends");
    let mut terminal = terminal();
    run(&mut terminal, &mut app(), &rx, &spare()).expect("runs");
    let screen = screen(&terminal);
    assert!(
        screen.contains("functions: 1 · hello.elf · kuna 1.1005"),
        "{screen}"
    );
}

#[test]
fn the_loop_fails_when_every_sender_is_gone() {
    let (tx, rx) = mpsc::channel::<Msg>();
    drop(tx);
    let mut terminal = terminal();
    let error = run(&mut terminal, &mut app(), &rx, &spare()).expect_err("fails");
    assert_eq!(error.to_string(), "the event sources stopped");
    assert!(screen(&terminal).contains("loading"));
}

#[test]
fn the_loop_returns_a_terminal_read_failure() {
    let (tx, rx) = mpsc::channel();
    tx.send(Msg::Input(Err(io::Error::other("gone"))))
        .expect("sends");
    let mut terminal = terminal();
    let error = run(&mut terminal, &mut app(), &rx, &spare()).expect_err("fails");
    assert_eq!(error.to_string(), "cannot read the terminal: gone");
}

const ALPHA: u64 = 0x10;
const BETA: u64 = 0x20;
const GAMMA: u64 = 0x30;

fn function_at(name: &str, address: u64) -> Function {
    let text = format!(r#"{{"name":"{name}","address":{address},"size":32}}"#);
    serde_json::from_str(&text).expect("a function")
}

/// An app after kuna listed `functions`, and its queue.
fn listed(functions: &[(&str, u64)]) -> (App, Receiver<Request>) {
    let (mut app, queue) = app_with("/samples/hello.elf", "1.1005", None);
    let data = functions
        .iter()
        .map(|&(name, address)| function_at(name, address))
        .collect();
    let reply = Reply { data, notes: None };
    app.update(Msg::Functions(Ok(reply))).expect("updates");
    (app, queue)
}

fn three() -> (App, Receiver<Request>) {
    listed(&[("alpha", ALPHA), ("beta", BETA), ("gamma", GAMMA)])
}

fn code(view: View, address: u64, lines: &[&str], notes: Option<&str>) -> Msg {
    Msg::Code {
        view,
        address,
        generation: 0,
        answer: Ok(Reply {
            data: lines.iter().map(|line| line.to_string()).collect(),
            notes: notes.map(str::to_string),
        }),
    }
}

fn failed(view: View, address: u64) -> Msg {
    Msg::Code {
        view,
        address,
        generation: 0,
        answer: Err(kuna::Error::Cancelled),
    }
}

fn ctrl(app: &mut App, c: char) {
    let press = key(KeyCode::Char(c), KeyModifiers::CONTROL, KeyEventKind::Press);
    app.update(press).expect("updates");
}

/// `Ctrl-w` and then `c`.
fn ctrl_w(app: &mut App, c: char) {
    ctrl(app, 'w');
    type_text(app, &c.to_string());
}

fn code_pane(app: &App) -> &Pane {
    match app.current() {
        Some((_, Loaded::Ready(pane, _))) => pane,
        _ => panic!("no code is shown"),
    }
}

fn asked(view: View, address: u64) -> Request {
    Request { view, address }
}

#[test]
fn j_and_k_move_the_selection_in_the_list() {
    let (mut app, _queue) = three();
    type_text(&mut app, "j");
    assert_eq!(app.list.line(), 1);
    type_text(&mut app, "G");
    assert_eq!(app.list.line(), 2);
    type_text(&mut app, "gg");
    assert_eq!(app.list.line(), 0);
    type_text(&mut app, "k");
    assert_eq!(app.list.line(), 0);
}

#[test]
fn enter_opens_the_selected_function_in_decompile_and_asks_for_it() {
    let (mut app, queue) = three();
    type_text(&mut app, "j");
    enter(&mut app);
    assert_eq!(queue.try_recv(), Ok(asked(View::Decompile, BETA)));
    assert_eq!(app.focus, Focus::Code);
    assert_eq!(app.loading().as_deref(), Some("decompiling beta…"));
    assert!(queue.try_recv().is_err());
}

#[test]
fn ga_opens_the_disassembly_and_gd_the_decompilation_of_the_selection() {
    let (mut app, queue) = three();
    type_text(&mut app, "ga");
    assert_eq!(queue.try_recv(), Ok(asked(View::Disassembly, ALPHA)));
    assert_eq!(app.loading().as_deref(), Some("disassembling alpha…"));
    ctrl_w(&mut app, 'h');
    type_text(&mut app, "jgd");
    assert_eq!(queue.try_recv(), Ok(asked(View::Decompile, BETA)));
}

#[test]
fn in_the_code_gd_and_ga_switch_the_view_of_the_function_shown() {
    let (mut app, queue) = three();
    type_text(&mut app, "j");
    enter(&mut app);
    queue.try_recv().expect("asked");
    type_text(&mut app, "ga");
    assert_eq!(queue.try_recv(), Ok(asked(View::Disassembly, BETA)));
    assert_eq!(app.loading().as_deref(), Some("disassembling beta…"));
}

#[test]
fn the_answer_replaces_loading_with_the_lines() {
    let (mut app, _queue) = three();
    enter(&mut app);
    app.update(code(
        View::Decompile,
        ALPHA,
        &["int f(void)", "{", "}"],
        None,
    ))
    .expect("updates");
    assert_eq!(app.loading(), None);
    assert_eq!(code_pane(&app).lines(), ["int f(void)", "{", "}"]);
}

#[test]
fn j_moves_the_pane_that_has_the_focus() {
    let (mut app, _queue) = three();
    enter(&mut app);
    app.update(code(View::Decompile, ALPHA, &["a", "b", "c"], None))
        .expect("updates");
    type_text(&mut app, "j");
    assert_eq!((code_pane(&app).line(), app.list.line()), (1, 0));
    ctrl_w(&mut app, 'h');
    type_text(&mut app, "j");
    assert_eq!((code_pane(&app).line(), app.list.line()), (1, 1));
}

#[test]
fn a_view_already_loaded_opens_again_without_asking() {
    let (mut app, queue) = three();
    enter(&mut app);
    queue.try_recv().expect("asked once");
    app.update(code(View::Decompile, ALPHA, &["x"], None))
        .expect("updates");
    ctrl_w(&mut app, 'h');
    enter(&mut app);
    assert!(queue.try_recv().is_err(), "it was cached");
    assert_eq!(app.focus, Focus::Code);
    assert_eq!(code_pane(&app).lines(), ["x"]);
}

#[test]
fn a_view_that_never_answered_is_asked_for_again() {
    let (mut app, queue) = three();
    enter(&mut app);
    ctrl_w(&mut app, 'h');
    enter(&mut app);
    assert_eq!(queue.try_recv(), Ok(asked(View::Decompile, ALPHA)));
    assert_eq!(queue.try_recv(), Ok(asked(View::Decompile, ALPHA)));
}

#[test]
fn a_failed_view_says_why_and_is_asked_for_again_when_reopened() {
    let (mut app, queue) = three();
    enter(&mut app);
    queue.try_recv().expect("asked");
    app.update(failed(View::Decompile, ALPHA)).expect("updates");
    assert_eq!(app.view_note(), Some("the kuna call was cancelled"));
    assert_eq!(app.status, None);
    assert!(matches!(
        app.current(),
        Some((_, Loaded::Failed(why))) if why == "the kuna call was cancelled"
    ));
    ctrl_w(&mut app, 'h');
    enter(&mut app);
    assert_eq!(queue.try_recv(), Ok(asked(View::Decompile, ALPHA)));
    assert_eq!(app.loading().as_deref(), Some("decompiling alpha…"));
}

#[test]
fn a_late_failure_does_not_replace_a_view_that_loaded() {
    let (mut app, _queue) = three();
    enter(&mut app);
    app.update(code(View::Decompile, ALPHA, &["a", "b", "c"], None))
        .expect("updates");
    type_text(&mut app, "jj");
    app.update(failed(View::Decompile, ALPHA)).expect("updates");
    assert_eq!(code_pane(&app).lines(), ["a", "b", "c"]);
    assert_eq!(code_pane(&app).line(), 2);
    assert_eq!(app.view_note(), None);
}

#[test]
fn an_answer_for_a_view_no_longer_shown_leaves_the_status_alone_and_is_kept() {
    let (mut app, _queue) = three();
    enter(&mut app);
    ctrl_w(&mut app, 'h');
    type_text(&mut app, "j");
    enter(&mut app);
    let late = code(View::Decompile, ALPHA, &["late"], Some("repaired"));
    app.update(late).expect("updates");
    assert_eq!((app.status.as_deref(), app.view_note()), (None, None));
    ctrl_w(&mut app, 'h');
    type_text(&mut app, "k");
    enter(&mut app);
    assert_eq!(code_pane(&app).lines(), ["late"]);
    assert_eq!(app.view_note(), Some("repaired"));
}

#[test]
fn the_notes_shown_are_those_of_the_view_shown() {
    let (mut app, _queue) = three();
    enter(&mut app);
    app.update(code(View::Decompile, ALPHA, &["a"], Some("cut short")))
        .expect("updates");
    assert_eq!(app.view_note(), Some("cut short"));
    ctrl_w(&mut app, 'h');
    type_text(&mut app, "j");
    enter(&mut app);
    assert_eq!(app.view_note(), None, "beta is still loading");
    app.update(code(View::Decompile, BETA, &["b"], None))
        .expect("updates");
    assert_eq!(app.view_note(), None);
}

#[test]
fn a_failure_of_a_view_no_longer_shown_does_not_reach_the_status() {
    let (mut app, _queue) = three();
    enter(&mut app);
    ctrl_w(&mut app, 'h');
    type_text(&mut app, "j");
    enter(&mut app);
    app.update(failed(View::Decompile, ALPHA)).expect("updates");
    assert_eq!((app.status.as_deref(), app.view_note()), (None, None));
}

#[test]
fn what_kuna_said_about_the_shown_view_is_its_note() {
    let (mut app, _queue) = three();
    enter(&mut app);
    app.update(code(View::Decompile, ALPHA, &["x"], Some("repaired")))
        .expect("updates");
    assert_eq!(app.view_note(), Some("repaired"));
    assert_eq!(app.status, None);
}

#[test]
fn a_view_without_notes_keeps_what_kuna_said_about_the_functions() {
    let (mut app, _queue) = app_with("a", "9", None);
    app.update(answer(&["main"], Some("repaired the header")))
        .expect("updates");
    enter(&mut app);
    app.update(code(View::Decompile, 4_198_720, &["x"], None))
        .expect("updates");
    assert_eq!(app.status.as_deref(), Some("repaired the header"));
}

#[test]
fn a_second_answer_does_not_move_the_cursor_the_user_is_reading_with() {
    let (mut app, _queue) = three();
    enter(&mut app);
    app.update(code(View::Decompile, ALPHA, &["a", "b", "c"], None))
        .expect("updates");
    type_text(&mut app, "jj");
    app.update(code(View::Decompile, ALPHA, &["new"], None))
        .expect("updates");
    assert_eq!(code_pane(&app).line(), 2);
    assert_eq!(code_pane(&app).lines(), ["a", "b", "c"]);
}

#[test]
fn ctrl_w_moves_the_focus_between_the_panes() {
    let (mut app, _queue) = three();
    enter(&mut app);
    for (key, want) in [
        ('h', Focus::List),
        ('l', Focus::Code),
        ('w', Focus::List),
        ('w', Focus::Code),
        ('W', Focus::List),
    ] {
        ctrl_w(&mut app, key);
        assert_eq!(app.focus, want, "after Ctrl-w {key}");
    }
}

#[test]
fn the_code_pane_cannot_take_the_focus_while_it_shows_nothing() {
    let (mut app, _queue) = three();
    ctrl_w(&mut app, 'l');
    assert_eq!(app.focus, Focus::List);
    assert_eq!(app.message.as_deref(), Some("no code open"));
}

/// The export note after the app is told `status`.
fn export_note_after(app: &mut App, status: Export) -> Option<String> {
    app.update(Msg::Export(status)).expect("updates");
    app.export_note()
}

#[test]
fn the_export_progress_reaches_the_status_note() {
    let mut app = app();
    assert_eq!(app.export_note(), None);
    let running = |done, total| Export::Running { done, total };
    let note = export_note_after(&mut app, running(0, None));
    assert_eq!(note.as_deref(), Some("exporting…"));
    let note = export_note_after(&mut app, running(120, Some(3153)));
    assert_eq!(note.as_deref(), Some("exporting 120/3153 functions"));
    let ready = Export::Ready {
        functions: 134,
        failed: 0,
    };
    assert_eq!(
        export_note_after(&mut app, ready),
        None,
        "nothing to say once it is cached"
    );
    let some_failed = Export::Ready {
        functions: 134,
        failed: 3,
    };
    let note = export_note_after(&mut app, some_failed).expect("a note");
    assert!(note.contains("3 of 134"), "{note}");
    let note = export_note_after(&mut app, Export::Failed("disk full".to_string()));
    assert_eq!(note.as_deref(), Some("no cache export: disk full"));
}

/// A cache of the hello.elf fixture under `scratch`.
fn test_cache(scratch: &Scratch) -> Arc<Cache> {
    let hello = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/hello.elf");
    let key = Key::of(&hello, "1.1005").expect("a key");
    Arc::new(Cache::open_in(scratch.path(), key).expect("opens"))
}

#[test]
fn export_says_why_it_cannot_copy_and_needs_a_folder_name() {
    let (mut app, _queue) = three();
    colon(&mut app, "export");
    let usage = app.message.clone().expect("a message");
    assert!(usage.contains("usage"), "{usage}");
    colon(&mut app, "export /tmp/never");
    assert_eq!(
        app.message.as_deref(),
        Some("there is no cache to export from")
    );
    let scratch = Scratch::new().expect("a directory");
    app.use_cache(test_cache(&scratch));
    let out = scratch.path().join("out");
    colon(&mut app, &format!("export {}", out.display()));
    let said = app.message.clone().expect("a message");
    assert!(said.contains("no finished export"), "{said}");
    assert!(!out.exists());
}

#[test]
fn export_copies_the_finished_export_and_says_how_many_files() {
    let (mut app, _queue) = three();
    let scratch = Scratch::new().expect("a directory");
    let cache = test_cache(&scratch);
    let partial = cache.partial_dir();
    std::fs::create_dir(&partial).expect("makes the folder");
    std::fs::write(partial.join("hello.elf.c"), "int main(void);").expect("writes");
    std::fs::write(partial.join("index.jsonl"), "{}\n").expect("writes");
    cache.publish().expect("publishes");
    app.use_cache(cache);
    let out = scratch.path().join("out");
    colon(&mut app, &format!("export {}", out.display()));
    let said = app.message.clone().expect("a message");
    assert!(said.starts_with("exported 2 files to "), "{said}");
    assert!(out.join("hello.elf.c").is_file());
    colon(&mut app, &format!("export {}", out.display()));
    let again = app.message.clone().expect("a message");
    assert!(again.contains("exists"), "{again}");
}

#[test]
fn with_a_cache_the_options_note_says_the_cache_is_not_used() {
    let (mut app, _queue) = three();
    colon(&mut app, "set! namestyle ghidra");
    let plain = app.options_note().expect("options are set");
    assert!(
        !plain.contains("cache"),
        "no cache, nothing to say: {plain}"
    );
    let scratch = Scratch::new().expect("a directory");
    app.use_cache(test_cache(&scratch));
    let note = app.options_note().expect("options are set");
    assert!(note.contains("(cache not used)"), "{note}");
    colon(&mut app, "set namestyle&");
    assert_eq!(app.options_note(), None);
}

#[test]
fn gc_asks_for_the_call_graph_of_the_selected_function() {
    let (mut app, queue) = three();
    type_text(&mut app, "jgc");
    assert_eq!(queue.try_recv(), Ok(asked(View::CallGraph, BETA)));
    let shown = app.shown.as_ref().map(|shown| shown.request.view);
    assert_eq!(shown, Some(View::CallGraph));
    assert_eq!(
        app.loading().as_deref(),
        Some("loading the call graph of beta…")
    );
}

#[test]
fn enter_on_a_graph_row_follows_its_address_not_the_punctuated_name() {
    let (mut app, queue) = three();
    type_text(&mut app, "gc");
    queue.try_recv().expect("asked");
    let lines = [
        "alpha  0x10",
        "callers: none direct",
        "callees",
        "  be@ta  0x20",
    ];
    app.update(code(View::CallGraph, ALPHA, &lines, None))
        .expect("updates");
    type_text(&mut app, "jjj");
    enter(&mut app);
    assert_eq!(queue.try_recv(), Ok(asked(View::CallGraph, BETA)));
}

#[test]
fn enter_on_a_graph_row_without_an_address_says_so() {
    let (mut app, queue) = three();
    type_text(&mut app, "gc");
    queue.try_recv().expect("asked");
    let lines = [
        "alpha  0x10",
        "callers: none direct",
        "callees",
        "  beta  0x20",
    ];
    app.update(code(View::CallGraph, ALPHA, &lines, None))
        .expect("updates");
    type_text(&mut app, "j");
    enter(&mut app);
    assert_eq!(app.message.as_deref(), Some("no function on this line"));
    assert!(queue.try_recv().is_err());
}

#[test]
fn gc_from_the_decompile_view_shows_the_graph_of_the_function_shown() {
    let (mut app, queue) = three();
    enter(&mut app);
    assert_eq!(queue.try_recv(), Ok(asked(View::Decompile, ALPHA)));
    type_text(&mut app, "gc");
    assert_eq!(queue.try_recv(), Ok(asked(View::CallGraph, ALPHA)));
}

#[test]
fn enter_on_a_callee_in_the_call_graph_opens_the_graph_of_that_callee() {
    let (mut app, queue) = three();
    type_text(&mut app, "gc");
    queue.try_recv().expect("asked");
    let lines = [
        "alpha  0x10",
        "callers: none direct",
        "callees",
        "  beta  0x20",
    ];
    app.update(code(View::CallGraph, ALPHA, &lines, None))
        .expect("updates");
    type_text(&mut app, "jjjw");
    enter(&mut app);
    assert_eq!(queue.try_recv(), Ok(asked(View::CallGraph, BETA)));
}

#[test]
fn gr_asks_for_the_callers_of_the_selected_function() {
    let (mut app, queue) = three();
    type_text(&mut app, "gr");
    assert_eq!(queue.try_recv(), Ok(asked(View::Xrefs, ALPHA)));
    let shown = app.shown.as_ref().map(|shown| shown.request.view);
    assert_eq!(shown, Some(View::Xrefs));
}

#[test]
fn the_binary_wide_views_are_asked_for_at_address_zero_and_titled_by_the_file() {
    for (keys, view) in [("gs", View::Strings), ("gi", View::Summary)] {
        let (mut app, queue) = three();
        type_text(&mut app, keys);
        assert_eq!(queue.try_recv(), Ok(asked(view, 0)), "{keys}");
        let name = app.shown.as_ref().map(|shown| shown.name.as_str());
        assert_eq!(name, Some("hello.elf"), "{keys}");
    }
}

#[test]
fn a_view_of_one_function_from_a_binary_wide_view_says_when_no_function_is_known() {
    let mut app = app();
    type_text(&mut app, "gs");
    type_text(&mut app, "gd");
    assert_eq!(
        app.message.as_deref(),
        Some("the functions are still loading")
    );
}

#[test]
fn colon_catalog_colon_modes_and_colon_docs_open_kunas_own_views_at_zero() {
    let commands = [
        (":catalog", View::Catalog),
        (":modes", View::Modes),
        (":docs", View::Docs),
    ];
    for (line, view) in commands {
        let (mut app, queue) = three();
        type_text(&mut app, line);
        enter(&mut app);
        assert_eq!(queue.try_recv(), Ok(asked(view, 0)), "{line}");
        let name = app.shown.as_ref().map(|shown| shown.name.as_str());
        assert_eq!(name, Some("kuna"), "{line}");
    }
}

/// Tells `app` the catalog (compareform, namestyle, objcsdk) and the modes (auto, reliable, aggressive, fast).
fn know_the_options(app: &mut App) {
    let catalog = include_str!("../../tests/fixtures/catalog-sample.json");
    let modes = include_str!("../../tests/fixtures/modes.json");
    let modes: serde_json::Value = serde_json::from_str(modes).expect("modes json");
    let reference = Reference {
        catalog: serde_json::from_str(catalog).expect("catalog"),
        modes: serde_json::from_value(modes["modes"].clone()).expect("modes"),
        topics: Vec::new(),
    };
    let reply = Reply {
        data: reference,
        notes: None,
    };
    app.update(Msg::Reference(Ok(reply))).expect("updates");
}

/// `alpha` decompiled and shown, as after Enter in the list.
fn decompiled(app: &mut App, queue: &Receiver<Request>) {
    enter(app);
    assert_eq!(queue.try_recv(), Ok(asked(View::Decompile, ALPHA)));
    let answer = code(View::Decompile, ALPHA, &["int main(void)"], None);
    let current = app.shared.generation();
    app.update(from_generation(current, answer))
        .expect("updates");
}

/// `msg`, an answer from the worker, made with the options of `generation`.
fn from_generation(generation: u64, msg: Msg) -> Msg {
    match msg {
        Msg::Code {
            view,
            address,
            answer,
            ..
        } => Msg::Code {
            view,
            address,
            generation,
            answer,
        },
        other => other,
    }
}

#[test]
fn set_changes_the_options_and_asks_again_for_the_decompile_shown() {
    let (mut app, queue) = three();
    know_the_options(&mut app);
    decompiled(&mut app, &queue);
    colon(&mut app, "set namestyle ghidra");
    assert_eq!(app.message.as_deref(), Some("namestyle = ghidra"));
    assert_eq!(app.options().to_string(), "namestyle=ghidra");
    assert_eq!(queue.try_recv(), Ok(asked(View::Decompile, ALPHA)));
    assert!(matches!(app.current(), Some((_, Loaded::Loading))));
}

#[test]
fn a_change_drops_the_cached_decompiles_and_keeps_the_other_views() {
    let (mut app, queue) = three();
    know_the_options(&mut app);
    decompiled(&mut app, &queue);
    let old = || Loaded::Failed("old".to_string());
    app.views.insert(asked(View::Decompile, BETA), old());
    app.views.insert(asked(View::Xrefs, BETA), old());
    colon(&mut app, "set namestyle ghidra");
    assert!(!app.views.contains_key(&asked(View::Decompile, BETA)));
    assert!(app.views.contains_key(&asked(View::Xrefs, BETA)));
}

#[test]
fn an_answer_made_with_older_options_is_dropped_and_other_views_stand() {
    let (mut app, queue) = three();
    know_the_options(&mut app);
    decompiled(&mut app, &queue);
    colon(&mut app, "set namestyle ghidra");
    queue.try_recv().expect("asked again");
    let stale = code(View::Decompile, ALPHA, &["stale"], None);
    app.update(from_generation(0, stale)).expect("updates");
    assert!(matches!(app.current(), Some((_, Loaded::Loading))));
    let fresh = code(View::Decompile, ALPHA, &["fresh"], None);
    app.update(from_generation(1, fresh)).expect("updates");
    let Some((_, Loaded::Ready(pane, _))) = app.current() else {
        panic!("the fresh answer is shown");
    };
    assert_eq!(pane.lines()[0], "fresh");
    let xrefs = code(View::Xrefs, ALPHA, &["x"], None);
    app.update(from_generation(0, xrefs)).expect("updates");
    let kept = app.views.get(&asked(View::Xrefs, ALPHA));
    assert!(matches!(kept, Some(Loaded::Ready(..))));
}

#[test]
fn a_change_made_from_the_list_keeps_the_focus_there_and_a_view_that_is_not_a_decompile_is_not_asked_again()
 {
    let (mut app, queue) = three();
    know_the_options(&mut app);
    type_text(&mut app, "gr");
    assert_eq!(queue.try_recv(), Ok(asked(View::Xrefs, ALPHA)));
    colon(&mut app, "set namestyle ghidra");
    assert!(queue.try_recv().is_err(), "xrefs do not depend on options");
    ctrl_w(&mut app, 'h');
    decompiled(&mut app, &queue);
    ctrl_w(&mut app, 'h');
    colon(&mut app, "set compareform canonical");
    assert_eq!(queue.try_recv(), Ok(asked(View::Decompile, ALPHA)));
    assert_eq!(app.focus, Focus::List);
}

#[test]
fn set_checks_the_catalog_and_says_what_is_wrong() {
    let (mut app, queue) = three();
    know_the_options(&mut app);
    let tries = [
        (
            "set nosuch x",
            "no such option: nosuch (see :catalog; :set! sends it anyway)",
        ),
        (
            "set namestyle bogus",
            "namestyle must be one of: angr, ghidra (:set! sends it anyway)",
        ),
        (
            "set namestyle -x",
            "option value \"-x\": must not start with -",
        ),
        ("set a b c", "usage: :set NAME VALUE, :set NAME&, :set NAME"),
    ];
    for (line, said) in tries {
        colon(&mut app, line);
        assert_eq!(app.message.as_deref(), Some(said), "{line}");
        assert!(app.options().is_default(), "{line}");
    }
    colon(&mut app, "set objcsdk /some/sdk");
    assert_eq!(app.message.as_deref(), Some("objcsdk = /some/sdk"));
    assert!(queue.try_recv().is_err(), "no decompile is shown");
}

#[test]
fn set_bang_skips_the_catalog_but_not_the_character_check() {
    let (mut app, _queue) = three();
    know_the_options(&mut app);
    colon(&mut app, "set! nosuch x");
    colon(&mut app, "set! namestyle bogus");
    assert_eq!(app.options().to_string(), "nosuch=x namestyle=bogus");
    colon(&mut app, "set! n -x");
    assert_eq!(
        app.message.as_deref(),
        Some("option value \"-x\": must not start with -")
    );
    assert_eq!(app.options().to_string(), "nosuch=x namestyle=bogus");
}

#[test]
fn set_before_the_catalog_is_known_says_so_but_set_bang_works() {
    let (mut app, _queue) = three();
    colon(&mut app, "set namestyle ghidra");
    assert_eq!(
        app.message.as_deref(),
        Some("the reference is still loading (:set! sends it anyway)")
    );
    assert!(app.options().is_default());
    colon(&mut app, "set! namestyle ghidra");
    assert_eq!(app.options().to_string(), "namestyle=ghidra");
}

#[test]
fn set_names_are_checked_everywhere_and_mode_is_not_an_option() {
    let (mut app, _queue) = three();
    know_the_options(&mut app);
    let tries = [
        (
            "set namestyle=ghidra",
            "option name \"namestyle=ghidra\": only letters, digits and _ are allowed",
        ),
        ("set &", "option name is empty"),
        (
            "set namestyle=ghidra&",
            "option name \"namestyle=ghidra\": only letters, digits and _ are allowed",
        ),
        (
            "set! mode x",
            "option name \"mode\": set the mode with :mode",
        ),
    ];
    for (line, said) in tries {
        colon(&mut app, line);
        assert_eq!(app.message.as_deref(), Some(said), "{line}");
    }
    assert!(app.options().is_default());
}

#[test]
fn a_value_that_would_open_a_network_path_is_refused_even_by_set_bang() {
    let (mut app, _queue) = three();
    know_the_options(&mut app);
    for line in [
        "set objcsdk //host/share",
        "set! objcsdk //host/share",
        "set! x http://h/p",
    ] {
        colon(&mut app, line);
        let said = app.message.clone().unwrap_or_default();
        assert!(said.contains("network"), "{line}: {said}");
    }
    assert!(app.options().is_default());
}

#[test]
fn mode_bang_sets_a_mode_without_the_list_but_not_without_the_character_check() {
    let (mut app, _queue) = three();
    colon(&mut app, "mode! reliable");
    assert_eq!(app.options().to_string(), "mode=reliable");
    colon(&mut app, "mode! -x");
    assert_eq!(app.options().to_string(), "mode=reliable");
    assert_eq!(
        app.message.as_deref(),
        Some("mode \"-x\": must not start with -")
    );
}

#[test]
fn set_lists_shows_and_resets_options() {
    let (mut app, queue) = three();
    know_the_options(&mut app);
    colon(&mut app, "set");
    assert_eq!(app.message.as_deref(), Some("no options set"));
    colon(&mut app, "set namestyle ghidra");
    colon(&mut app, "set");
    assert_eq!(
        app.message.as_deref(),
        Some("decompile options: namestyle=ghidra")
    );
    colon(&mut app, "set namestyle");
    assert_eq!(app.message.as_deref(), Some("namestyle = ghidra"));
    colon(&mut app, "set compareform");
    assert_eq!(
        app.message.as_deref(),
        Some("compareform is original (default)")
    );
    colon(&mut app, "set nosuch");
    assert_eq!(app.message.as_deref(), Some("nosuch is not set"));
    colon(&mut app, "set namestyle&");
    assert_eq!(
        app.message.as_deref(),
        Some("namestyle reset to its default")
    );
    assert!(app.options().is_default());
    colon(&mut app, "set namestyle&");
    assert_eq!(app.message.as_deref(), Some("namestyle is not set"));
    assert!(queue.try_recv().is_err());
}

#[test]
fn setting_what_is_already_set_asks_for_nothing() {
    let (mut app, queue) = three();
    know_the_options(&mut app);
    decompiled(&mut app, &queue);
    colon(&mut app, "set namestyle ghidra");
    queue.try_recv().expect("asked once");
    let generation = app.shared.generation();
    colon(&mut app, "set namestyle ghidra");
    assert_eq!(app.message.as_deref(), Some("namestyle = ghidra"));
    assert!(queue.try_recv().is_err());
    assert_eq!(app.shared.generation(), generation);
}

#[test]
fn mode_shows_sets_checks_and_clears_with_auto() {
    let (mut app, _queue) = three();
    know_the_options(&mut app);
    colon(&mut app, "mode");
    assert_eq!(
        app.message.as_deref(),
        Some("mode: auto (kuna picks by input size)")
    );
    colon(&mut app, "mode reliable");
    assert_eq!(app.message.as_deref(), Some("mode = reliable"));
    assert_eq!(app.options().to_string(), "mode=reliable");
    colon(&mut app, "mode");
    assert_eq!(app.message.as_deref(), Some("mode: reliable"));
    colon(&mut app, "mode bogus");
    assert_eq!(
        app.message.as_deref(),
        Some(
            "no such mode: bogus (known: auto, reliable, aggressive, fast; :mode! sends it anyway)"
        )
    );
    assert_eq!(app.options().to_string(), "mode=reliable");
    colon(&mut app, "mode auto");
    assert!(app.options().is_default());
}

#[test]
fn mode_before_the_modes_are_known_says_so() {
    let (mut app, _queue) = three();
    colon(&mut app, "mode reliable");
    assert_eq!(
        app.message.as_deref(),
        Some("the reference is still loading (:mode! sends it anyway)")
    );
}

/// Tells `app` kuna's topics: cli, options, agents, phases, modes.
fn know_the_topics(app: &mut App) {
    let topics = include_str!("../../tests/fixtures/docs-topics.json");
    let reference = Reference {
        catalog: Vec::new(),
        modes: Vec::new(),
        topics: serde_json::from_str(topics).expect("topics"),
    };
    let reply = Reply {
        data: reference,
        notes: None,
    };
    app.update(Msg::Reference(Ok(reply))).expect("updates");
}

#[test]
fn colon_docs_with_a_topic_opens_that_document_by_its_number() {
    let (mut app, queue) = three();
    know_the_topics(&mut app);
    type_text(&mut app, ":docs options");
    enter(&mut app);
    assert_eq!(queue.try_recv(), Ok(asked(View::Docs, 2)));
    let name = app.shown.as_ref().map(|shown| shown.name.as_str());
    assert_eq!(name, Some("options"));
}

#[test]
fn colon_docs_with_a_topic_kuna_does_not_have_lists_the_ones_it_has() {
    let (mut app, queue) = three();
    know_the_topics(&mut app);
    type_text(&mut app, ":docs nope");
    enter(&mut app);
    assert_eq!(
        app.message.as_deref(),
        Some("no topic: nope (known: cli, options, agents, phases, modes)")
    );
    assert!(queue.try_recv().is_err(), "nothing was asked for");
}

#[test]
fn what_kuna_said_loading_its_reference_and_a_failure_to_load_it_reach_the_status_line() {
    let mut app = app();
    assert_eq!(app.reference_note(), None);
    let reference = Reference {
        catalog: Vec::new(),
        modes: Vec::new(),
        topics: Vec::new(),
    };
    let said = Reply {
        data: reference,
        notes: Some("a loader repair".to_string()),
    };
    app.update(Msg::Reference(Ok(said))).expect("updates");
    assert_eq!(app.reference_note().as_deref(), Some("a loader repair"));
    let failed = Msg::Reference(Err(kuna::Error::Reported("kuna docs: bad".to_string())));
    app.update(failed).expect("updates");
    let note = app.reference_note().unwrap_or_default();
    assert_eq!(
        note,
        "kuna's options and docs could not be loaded: kuna reported: kuna docs: bad"
    );
    // The functions answer must not wipe it: it has a field of its own.
    app.update(answer(&["main"], None)).expect("updates");
    assert_eq!(app.reference_note().as_deref(), Some(note.as_str()));
}

#[test]
fn colon_docs_with_a_topic_says_when_the_reference_is_not_there_yet_or_failed() {
    let (mut app, queue) = three();
    type_text(&mut app, ":docs options");
    enter(&mut app);
    assert_eq!(
        app.message.as_deref(),
        Some("the reference is still loading")
    );
    let failed = Msg::Reference(Err(kuna::Error::Cancelled));
    app.update(failed).expect("updates");
    type_text(&mut app, ":docs options");
    enter(&mut app);
    let message = app.message.clone().unwrap_or_default();
    assert!(
        message.starts_with("the reference could not be loaded: "),
        "{message}"
    );
    assert!(queue.try_recv().is_err(), "nothing was asked for");
}

#[test]
fn colon_crypto_and_colon_blobs_open_their_views() {
    for (line, view) in [(":crypto", View::Crypto), (":blobs", View::Blobs)] {
        let (mut app, queue) = three();
        type_text(&mut app, line);
        enter(&mut app);
        assert_eq!(queue.try_recv(), Ok(asked(view, 0)), "{line}");
    }
}

#[test]
fn a_binary_wide_view_asks_no_function_so_the_list_selection_stands_in() {
    let (mut app, queue) = three();
    type_text(&mut app, "gs");
    queue.try_recv().expect("asked");
    type_text(&mut app, "gd");
    assert_eq!(queue.try_recv(), Ok(asked(View::Decompile, ALPHA)));
}

#[test]
fn enter_on_a_function_name_in_a_binary_wide_view_opens_its_decompilation() {
    let (mut app, queue) = three();
    type_text(&mut app, "gs");
    queue.try_recv().expect("asked");
    let lines = code(View::Strings, 0, &["beta"], None);
    app.update(lines).expect("updates");
    enter(&mut app);
    assert_eq!(queue.try_recv(), Ok(asked(View::Decompile, BETA)));
}

#[test]
fn gh_and_gp_ask_for_the_hex_and_the_p_code_of_the_selected_function() {
    for (keys, view) in [("gh", View::Hex), ("gp", View::PCode)] {
        let (mut app, queue) = three();
        type_text(&mut app, keys);
        assert_eq!(queue.try_recv(), Ok(asked(view, ALPHA)), "{keys}");
    }
}

#[test]
fn a_worker_that_is_gone_is_reported_not_waited_for() {
    let (mut app, queue) = three();
    drop(queue);
    enter(&mut app);
    assert_eq!(app.view_note(), Some("the kuna worker has stopped"));
    assert!(matches!(app.current(), Some((_, Loaded::Failed(_)))));
}

#[test]
fn gd_and_ga_in_the_code_use_the_function_shown_not_the_selection() {
    let (mut app, queue) = three();
    enter(&mut app);
    queue.try_recv().expect("asked");
    ctrl_w(&mut app, 'h');
    type_text(&mut app, "jj");
    ctrl_w(&mut app, 'l');
    type_text(&mut app, "ga");
    assert_eq!(queue.try_recv(), Ok(asked(View::Disassembly, ALPHA)));
}

#[test]
fn the_cursor_of_the_code_pane_stays_in_view_when_the_screen_shrinks() {
    let lines: Vec<String> = (0..30).map(|n| format!("line {n}")).collect();
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let (mut app, _queue) = three();
    app.set_rows(10);
    enter(&mut app);
    app.update(code(View::Decompile, ALPHA, &lines, None))
        .expect("updates");
    type_text(&mut app, "G");
    assert_eq!(code_pane(&app).top(), 20);
    app.set_rows(5);
    assert_eq!(code_pane(&app).top(), 25);
}

#[test]
fn a_view_left_in_the_background_fits_the_screen_when_it_is_shown_again() {
    let lines: Vec<String> = (0..30).map(|n| format!("line {n}")).collect();
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let (mut app, _queue) = three();
    app.set_rows(10);
    enter(&mut app);
    app.update(code(View::Decompile, ALPHA, &lines, None))
        .expect("updates");
    type_text(&mut app, "G");
    ctrl_w(&mut app, 'h');
    type_text(&mut app, "j");
    enter(&mut app);
    app.set_rows(5);
    ctrl_w(&mut app, 'h');
    type_text(&mut app, "k");
    enter(&mut app);
    assert_eq!((code_pane(&app).line(), code_pane(&app).top()), (29, 25));
}

#[test]
fn only_so_many_loaded_views_are_kept_and_the_one_shown_stays() {
    let names: Vec<(String, u64)> = (0..100).map(|n| (format!("f{n}"), n)).collect();
    let pairs: Vec<(&str, u64)> = names
        .iter()
        .map(|(name, at)| (name.as_str(), *at))
        .collect();
    let (mut app, _queue) = listed(&pairs);
    for at in 0..100 {
        enter(&mut app);
        app.update(code(View::Decompile, at, &["x"], None))
            .expect("updates");
        ctrl_w(&mut app, 'h');
        type_text(&mut app, "j");
    }
    assert!(app.views.len() <= MAX_VIEWS, "{}", app.views.len());
    ctrl_w(&mut app, 'l');
    assert_eq!(code_pane(&app).lines(), ["x"]);
}

#[test]
fn pages_use_the_height_of_the_panes() {
    let names: Vec<(String, u64)> = (0..100).map(|n| (format!("f{n}"), n)).collect();
    let pairs: Vec<(&str, u64)> = names
        .iter()
        .map(|(name, at)| (name.as_str(), *at))
        .collect();
    let (mut app, _queue) = listed(&pairs);
    app.set_rows(10);
    ctrl(&mut app, 'd');
    assert_eq!((app.list.line(), app.list.top()), (5, 5));
}

#[test]
fn a_smaller_screen_keeps_the_cursor_in_view() {
    let names: Vec<(String, u64)> = (0..30).map(|n| (format!("f{n}"), n)).collect();
    let pairs: Vec<(&str, u64)> = names
        .iter()
        .map(|(name, at)| (name.as_str(), *at))
        .collect();
    let (mut app, _queue) = listed(&pairs);
    app.set_rows(10);
    type_text(&mut app, "G");
    assert_eq!(app.list.top(), 20);
    app.set_rows(5);
    assert_eq!(app.list.top(), 25);
}

#[test]
fn the_loop_gives_the_app_the_height_of_its_panes() {
    let (tx, rx) = mpsc::channel();
    tx.send(press(KeyCode::Char('q'))).expect("sends");
    let mut terminal = Terminal::new(TestBackend::new(100, 12)).expect("a test terminal");
    let mut app = app();
    run(&mut terminal, &mut app, &rx, &spare()).expect("runs");
    // 12 rows less the 2-row status, less the 2 border rows.
    assert_eq!(app.rows, 8);
}

fn function_with(name: &str, address: u64, size: u64, aliases: &[&str]) -> Function {
    let aliases = serde_json::to_string(aliases).expect("json");
    let text =
        format!(r#"{{"name":"{name}","address":{address},"size":{size},"aliases":{aliases}}}"#);
    serde_json::from_str(&text).expect("a function")
}

fn found(word: &str) -> Option<u64> {
    let list = [
        function_with("main", 0x100, 16, &["entry"]),
        function_with("tail", 0x110, 0, &[]),
    ];
    function_named(&list, word, true).map(|function| function.address)
}

#[test]
fn a_function_is_found_by_name_alias_or_any_address_inside_it() {
    assert_eq!(found("main"), Some(0x100));
    assert_eq!(found("entry"), Some(0x100));
    assert_eq!(found("0x100"), Some(0x100));
    assert_eq!(found("0x10f"), Some(0x100));
    assert_eq!(found("0X10F"), Some(0x100));
    assert_eq!(
        found("0x110"),
        Some(0x110),
        "a size of 0 still has its entry"
    );
    for word in ["0x111", "0xzz", "0x", "nope", ""] {
        assert_eq!(found(word), None, "{word:?}");
    }
}

#[test]
fn an_address_is_the_function_that_starts_there_before_one_that_contains_it() {
    let list = [
        function_with("wide", 0x100, 0x100, &[]),
        function_with("inner", 0x120, 8, &[]),
    ];
    let name = |word| function_named(&list, word, true).map(|function| function.name.as_str());
    assert_eq!(name("0x120"), Some("inner"));
}

#[test]
fn an_address_inside_a_function_is_found_only_when_asked_for() {
    let list = [function_with("main", 0x100, 16, &[])];
    assert_eq!(
        function_named(&list, "0x104", true).map(|f| f.address),
        Some(0x100)
    );
    assert!(function_named(&list, "0x104", false).is_none());
    assert!(function_named(&list, "0x100", false).is_some());
    assert!(function_named(&list, "main", false).is_some());
}

fn colon(app: &mut App, line: &str) {
    type_text(app, &format!(":{line}"));
    enter(app);
}

/// alpha open in the code pane with `lines`, asked for and answered.
fn alpha_open(lines: &[&str]) -> (App, Receiver<Request>) {
    let (mut app, queue) = three();
    enter(&mut app);
    queue.try_recv().expect("asked");
    app.update(code(View::Decompile, ALPHA, lines, None))
        .expect("updates");
    (app, queue)
}

fn shown_name(app: &App) -> Option<&str> {
    app.shown.as_ref().map(|shown| shown.name.as_str())
}

#[test]
fn enter_on_a_function_name_in_the_code_opens_that_function() {
    let (mut app, queue) = alpha_open(&["beta(1);"]);
    enter(&mut app);
    assert_eq!(queue.try_recv(), Ok(asked(View::Decompile, BETA)));
    assert_eq!(app.loading().as_deref(), Some("decompiling beta…"));
}

#[test]
fn enter_on_an_address_in_the_disassembly_stays_in_the_disassembly() {
    let (mut app, queue) = three();
    type_text(&mut app, "ga");
    queue.try_recv().expect("asked");
    let listing = code(View::Disassembly, ALPHA, &["0x10  CALL 0x20"], None);
    app.update(listing).expect("updates");
    type_text(&mut app, "ww");
    enter(&mut app);
    assert_eq!(queue.try_recv(), Ok(asked(View::Disassembly, BETA)));
}

#[test]
fn enter_on_something_that_is_no_function_says_so_and_asks_for_nothing() {
    let (mut app, queue) = alpha_open(&["int v1;", "{"]);
    enter(&mut app);
    assert_eq!(app.message.as_deref(), Some("no function: int"));
    type_text(&mut app, "j");
    enter(&mut app);
    assert_eq!(app.message.as_deref(), Some("no word under the cursor"));
    assert!(queue.try_recv().is_err());
}

#[test]
fn enter_follows_only_an_entry_address_but_colon_e_takes_any_address_in_a_function() {
    let (mut app, queue) = alpha_open(&["0x34"]);
    enter(&mut app);
    assert_eq!(app.message.as_deref(), Some("no function: 0x34"));
    assert!(queue.try_recv().is_err());
    colon(&mut app, "e 0x34");
    assert_eq!(queue.try_recv(), Ok(asked(View::Decompile, BETA)));
}

#[test]
fn follow_and_marks_wait_for_the_code_to_load() {
    let (mut app, _queue) = three();
    enter(&mut app);
    enter(&mut app);
    assert_eq!(app.message.as_deref(), Some("nothing to follow yet"));
    type_text(&mut app, "ma");
    assert_eq!(app.message.as_deref(), Some("nothing to mark yet"));
}

#[test]
fn colon_e_jumps_to_a_function_by_name_or_address() {
    let (mut app, queue) = three();
    colon(&mut app, "e beta");
    assert_eq!(queue.try_recv(), Ok(asked(View::Decompile, BETA)));
    assert_eq!(app.focus, Focus::Code);
    assert_eq!(app.loading().as_deref(), Some("decompiling beta…"));
    colon(&mut app, "edit 0x30");
    assert_eq!(queue.try_recv(), Ok(asked(View::Decompile, GAMMA)));
}

#[test]
fn colon_e_with_nothing_to_open_says_why() {
    let mut early = app();
    colon(&mut early, "e main");
    assert_eq!(
        early.message.as_deref(),
        Some("the functions are still loading")
    );
    let (mut app, queue) = three();
    colon(&mut app, "e nope");
    assert_eq!(app.message.as_deref(), Some("no function: nope"));
    colon(&mut app, "e");
    assert_eq!(
        app.message.as_deref(),
        Some(":e needs a name or an address")
    );
    assert!(queue.try_recv().is_err());
}

#[test]
fn a_jump_with_g_is_walked_back_and_forth_with_ctrl_o_and_ctrl_i() {
    let (mut app, _queue) = alpha_open(&["a", "b", "c", "d", "e"]);
    type_text(&mut app, "jjG");
    assert_eq!(code_pane(&app).line(), 4);
    ctrl(&mut app, 'o');
    assert_eq!(code_pane(&app).line(), 2);
    ctrl(&mut app, 'i');
    assert_eq!(code_pane(&app).line(), 4);
}

#[test]
fn ordinary_moves_are_not_jumps_and_an_empty_jumplist_does_nothing() {
    let mut nothing_open = app();
    ctrl(&mut nothing_open, 'o');
    assert_eq!(nothing_open.message, None);
    let (mut app, _queue) = alpha_open(&["a", "b", "c"]);
    type_text(&mut app, "jj");
    ctrl(&mut app, 'o');
    assert_eq!((code_pane(&app).line(), app.message.as_deref()), (2, None));
    ctrl(&mut app, 'i');
    assert_eq!(code_pane(&app).line(), 2);
}

#[test]
fn ctrl_o_returns_to_the_function_left_and_ctrl_i_to_the_one_followed() {
    let (mut app, queue) = alpha_open(&["a", "b", "c"]);
    type_text(&mut app, "jj");
    colon(&mut app, "e beta");
    assert_eq!(queue.try_recv(), Ok(asked(View::Decompile, BETA)));
    app.update(code(View::Decompile, BETA, &["x", "y"], None))
        .expect("updates");
    ctrl(&mut app, 'o');
    assert_eq!(
        (shown_name(&app), code_pane(&app).line()),
        (Some("alpha"), 2)
    );
    assert!(queue.try_recv().is_err(), "alpha was loaded already");
    ctrl(&mut app, 'i');
    assert_eq!(shown_name(&app), Some("beta"));
}

#[test]
fn a_new_jump_after_ctrl_o_forgets_the_way_forward() {
    let (mut app, _queue) = alpha_open(&["a"]);
    colon(&mut app, "e beta");
    app.update(code(View::Decompile, BETA, &["b"], None))
        .expect("updates");
    ctrl(&mut app, 'o');
    colon(&mut app, "e gamma");
    app.update(code(View::Decompile, GAMMA, &["g"], None))
        .expect("updates");
    ctrl(&mut app, 'i');
    assert_eq!(shown_name(&app), Some("gamma"));
    ctrl(&mut app, 'o');
    assert_eq!(shown_name(&app), Some("alpha"));
}

#[test]
fn opening_from_the_list_leaves_the_view_shown_in_the_jumplist() {
    let (mut app, _queue) = alpha_open(&["a", "b", "c"]);
    type_text(&mut app, "jj");
    ctrl_w(&mut app, 'h');
    type_text(&mut app, "j");
    enter(&mut app);
    assert_eq!(shown_name(&app), Some("beta"));
    ctrl(&mut app, 'o');
    assert_eq!(
        (shown_name(&app), code_pane(&app).line()),
        (Some("alpha"), 2)
    );
}

fn at(app: &App) -> (usize, usize) {
    (code_pane(app).line(), code_pane(app).col())
}

#[test]
fn a_mark_returns_to_its_line_and_with_a_backtick_to_its_column() {
    let (mut app, _queue) = alpha_open(&["a", "  bb", "c", "d"]);
    type_text(&mut app, "jlmaG'a");
    assert_eq!(at(&app), (1, 2));
    type_text(&mut app, "G`a");
    assert_eq!(at(&app), (1, 1));
}

#[test]
fn a_jump_to_a_mark_can_be_undone_with_ctrl_o() {
    let (mut app, _queue) = alpha_open(&["a", "b", "c", "d"]);
    type_text(&mut app, "maG'a");
    assert_eq!(code_pane(&app).line(), 0);
    ctrl(&mut app, 'o');
    assert_eq!(code_pane(&app).line(), 3);
}

#[test]
fn a_lower_case_mark_belongs_to_its_view_and_an_upper_case_one_to_the_session() {
    let (mut app, _queue) = alpha_open(&["a", "b", "c"]);
    type_text(&mut app, "jmajmB");
    colon(&mut app, "e beta");
    app.update(code(View::Decompile, BETA, &["x"], None))
        .expect("updates");
    type_text(&mut app, "'a");
    assert_eq!(app.message.as_deref(), Some("mark not set: a"));
    type_text(&mut app, "'B");
    assert_eq!(
        (shown_name(&app), code_pane(&app).line()),
        (Some("alpha"), 2)
    );
}

#[test]
fn marks_are_for_the_code_pane() {
    let (mut app, _queue) = three();
    for keys in ["ma", "'a"] {
        type_text(&mut app, keys);
        assert_eq!(
            app.message.as_deref(),
            Some("marks are for the code pane"),
            "{keys}"
        );
    }
}

fn slash(app: &mut App, keys: &str) {
    type_text(app, keys);
    enter(app);
}

const SEARCHED: &[&str] = &["foo bar", "baz foo", "Foo foobar"];

#[test]
fn slash_jumps_to_the_next_match_and_n_and_capital_n_walk_on_and_back() {
    let (mut app, _queue) = alpha_open(SEARCHED);
    slash(&mut app, "/foo");
    assert_eq!(at(&app), (1, 4));
    type_text(&mut app, "n");
    assert_eq!(at(&app), (2, 0));
    type_text(&mut app, "N");
    assert_eq!(at(&app), (1, 4));
}

#[test]
fn a_search_that_wraps_says_so() {
    let (mut app, _queue) = alpha_open(SEARCHED);
    slash(&mut app, "/bar");
    assert_eq!((at(&app), app.message.as_deref()), ((0, 4), None));
    type_text(&mut app, "G");
    slash(&mut app, "/baz");
    assert_eq!(at(&app), (1, 0));
    assert_eq!(
        app.message.as_deref(),
        Some("search hit BOTTOM, continuing at TOP")
    );
    type_text(&mut app, "gg");
    slash(&mut app, "?foo");
    assert_eq!(at(&app), (2, 4));
    assert_eq!(
        app.message.as_deref(),
        Some("search hit TOP, continuing at BOTTOM")
    );
}

#[test]
fn question_mark_searches_backward_and_n_keeps_that_direction() {
    let (mut app, _queue) = alpha_open(SEARCHED);
    slash(&mut app, "?foo");
    assert_eq!(at(&app), (2, 4));
    type_text(&mut app, "n");
    assert_eq!(at(&app), (2, 0));
    type_text(&mut app, "N");
    assert_eq!(at(&app), (2, 4));
}

#[test]
fn star_and_hash_search_the_whole_word_under_the_cursor_case_sensitive() {
    let (mut app, _queue) = alpha_open(SEARCHED);
    type_text(&mut app, "*");
    assert_eq!(at(&app), (1, 4));
    type_text(&mut app, "n");
    assert_eq!(at(&app), (0, 0));
    type_text(&mut app, "#");
    assert_eq!(at(&app), (1, 4));
}

#[test]
fn a_search_that_finds_nothing_says_so_and_stays_put() {
    let (mut app, _queue) = alpha_open(SEARCHED);
    slash(&mut app, "/zzz");
    assert_eq!(app.message.as_deref(), Some("not found: zzz"));
    assert_eq!(at(&app), (0, 0));
    type_text(&mut app, "n");
    assert_eq!(app.message.as_deref(), Some("not found: zzz"));
}

#[test]
fn n_with_no_search_and_star_with_no_word_say_so() {
    let (mut app, _queue) = alpha_open(&["  ", "x"]);
    type_text(&mut app, "n");
    assert_eq!(app.message.as_deref(), Some("no previous search"));
    type_text(&mut app, "*");
    assert_eq!(app.message.as_deref(), Some("no word under the cursor"));
}

#[test]
fn a_search_in_the_code_leaves_its_line_in_the_jumplist() {
    let (mut app, _queue) = alpha_open(SEARCHED);
    slash(&mut app, "/baz");
    assert_eq!(at(&app), (1, 0));
    ctrl(&mut app, 'o');
    assert_eq!(code_pane(&app).line(), 0);
}

#[test]
fn a_search_in_the_list_moves_the_selection() {
    let (mut app, _queue) = three();
    slash(&mut app, "/gam");
    assert_eq!(app.list.line(), 2);
    type_text(&mut app, "N");
    assert_eq!(app.list.line(), 2);
    slash(&mut app, "?alp");
    assert_eq!(app.list.line(), 0);
}

#[test]
fn star_and_hash_start_from_the_beginning_of_the_word() {
    let (mut app, _queue) = alpha_open(&["foo bar foo", "a  foo foo"]);
    type_text(&mut app, "l#");
    assert_eq!(at(&app), (1, 7));
    assert_eq!(
        app.message.as_deref(),
        Some("search hit TOP, continuing at BOTTOM")
    );
    type_text(&mut app, "0l*");
    assert_eq!(at(&app), (1, 7));
}

#[test]
fn the_last_search_is_shared_by_both_panes() {
    let (mut app, _queue) = alpha_open(&["x", "gam", "y"]);
    ctrl_w(&mut app, 'h');
    slash(&mut app, "/gam");
    assert_eq!(app.list.line(), 2);
    ctrl_w(&mut app, 'l');
    type_text(&mut app, "n");
    assert_eq!(at(&app), (1, 0));
}

#[test]
fn searching_code_that_has_not_loaded_says_so() {
    let (mut app, _queue) = three();
    enter(&mut app);
    slash(&mut app, "/foo");
    assert_eq!(app.message.as_deref(), Some("nothing to search yet"));
}

/// The pinned kuna, located for `analysed`.
fn real_kuna(analysed: &Path) -> Arc<Kuna> {
    let name = if cfg!(windows) { "kuna.exe" } else { "kuna" };
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target/kuna")
        .join(name);
    Arc::new(kuna::locate(Some(&path), analysed).expect("run scripts/kuna.sh first"))
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// An app on `binary`, with the real kuna and a cache under `scratch`, and the queue its requests go to.
fn app_on(binary: &Path, scratch: &Scratch) -> (App, Receiver<Request>, Arc<Cache>) {
    let (requests, queue) = mpsc::channel();
    let kuna = real_kuna(binary);
    let key = Key::of(binary, kuna.version()).expect("a key");
    let cache = Arc::new(Cache::open_in(&scratch.path().join("cache"), key).expect("opens"));
    let mut app = App::new(
        binary.to_path_buf(),
        kuna.version().to_string(),
        None,
        requests,
    );
    app.use_kuna(kuna);
    app.use_cache(Arc::clone(&cache));
    (app, queue, cache)
}

/// Starts the unpack `:unpack` queued and applies its answer, as the loop does; whether there was one.
fn run_pending(app: &mut App) -> bool {
    let (tx, rx) = mpsc::channel();
    app.start_pending(&tx);
    if app.unpack_note().is_none() {
        return false;
    }
    let answer = rx
        .recv_timeout(Duration::from_secs(60))
        .expect("the unpack answered");
    app.update(answer).expect("updates");
    true
}

#[test]
fn colon_unpack_list_asks_for_the_images_of_the_whole_binary() {
    let (mut app, queue) = three();
    colon(&mut app, "unpack --list");
    assert_eq!(queue.try_recv(), Ok(asked(View::Images, 0)));
    let shown = app.shown.as_ref().map(|shown| shown.request.view);
    assert_eq!(shown, Some(View::Images));
    assert_eq!(view_name(View::Images), "images");
    assert!(!run_pending(&mut app), "listing needs no unpack");
}

#[test]
fn colon_unpack_without_a_cache_or_kuna_says_so_and_does_nothing() {
    let (mut app, _queue) = three();
    colon(&mut app, "unpack");
    assert_eq!(
        app.message.as_deref(),
        Some("there is no cache to unpack into")
    );
    assert!(!run_pending(&mut app));
    assert!(app.take_reopen().is_none() && app.running());
}

#[test]
fn colon_unpack_of_the_upx_fixture_opens_the_unpacked_image() {
    let scratch = Scratch::new().expect("a directory");
    let packed = fixture("upx_packed_x86_64");
    let (mut app, _queue, cache) = app_on(&packed, &scratch);
    colon(&mut app, "unpack");
    assert_eq!(app.unpack_note(), Some("unpacking…"));
    assert!(app.running(), "the screen shows `unpacking…` first");
    assert!(run_pending(&mut app), "the job ran");
    assert!(!app.running(), "this session is over");
    let reopen = app.take_reopen().expect("an image to open");
    assert_eq!(Some(reopen.path.clone()), cache.unpacked(None));
    assert_eq!(
        std::fs::metadata(&reopen.path).expect("a file").len(),
        31640
    );
    assert!(
        reopen.note.contains("upx") && reopen.note.contains("31640"),
        "{}",
        reopen.note
    );
    let listed = real_kuna(&reopen.path)
        .functions(&reopen.path)
        .expect("lists");
    assert!(listed.data.len() > 10, "the packed file listed none");
    assert!(!run_pending(&mut app), "nothing left to do");
}

#[test]
fn a_second_unpack_of_the_same_binary_opens_the_finished_file_without_kuna() {
    let scratch = Scratch::new().expect("a directory");
    let packed = fixture("upx_packed_x86_64");
    let (mut app, _queue, _cache) = app_on(&packed, &scratch);
    colon(&mut app, "unpack");
    assert!(run_pending(&mut app));
    let first = app.take_reopen().expect("an image");
    let (mut again, _queue, _cache) = app_on(&packed, &scratch);
    colon(&mut again, "unpack");
    assert!(!run_pending(&mut again), "no job: it is in the cache");
    let second = again.take_reopen().expect("an image");
    assert_eq!(second.path, first.path);
    assert!(second.note.contains("cache"), "{}", second.note);
}

#[test]
fn colon_unpack_of_a_file_that_is_not_packed_says_why_and_keeps_the_session() {
    let scratch = Scratch::new().expect("a directory");
    let (mut app, _queue, cache) = app_on(&fixture("hello.elf"), &scratch);
    colon(&mut app, "unpack");
    assert!(run_pending(&mut app));
    let said = app.message.clone().expect("kuna's reason");
    assert!(said.contains("no UPX PackHeader"), "{said}");
    assert!(app.running() && app.take_reopen().is_none());
    assert_eq!(cache.unpacked(None), None);
    let entries = std::fs::read_dir(scratch.path().join("cache"))
        .expect("a folder")
        .count();
    assert_eq!(entries, 0, "no partial file is left");
}

#[test]
fn colon_unpack_with_an_image_name_opens_that_image_of_a_dyld_cache() {
    let scratch = Scratch::new().expect("a directory");
    let dyld = fixture("dyld_cache_arm64e/dyld_shared_cache_arm64e");
    let (mut app, _queue, cache) = app_on(&dyld, &scratch);
    colon(&mut app, "unpack libcaller");
    assert!(run_pending(&mut app));
    let reopen = app.take_reopen().expect("an image");
    assert_eq!(Some(reopen.path.clone()), cache.unpacked(Some("libcaller")));
    assert_eq!(cache.unpacked(None), None, "not the whole cache");
    assert!(reopen.note.contains("dyld_shared_cache"), "{}", reopen.note);
    assert!(
        reopen
            .note
            .starts_with("unpacked libcaller of dyld_shared_cache_arm64e"),
        "{}",
        reopen.note
    );
}

#[test]
fn a_second_unpack_while_one_runs_is_refused() {
    let scratch = Scratch::new().expect("a directory");
    let (mut app, _queue, _cache) = app_on(&fixture("upx_packed_x86_64"), &scratch);
    colon(&mut app, "unpack");
    colon(&mut app, "unpack");
    assert_eq!(app.message.as_deref(), Some("an unpack is running already"));
    assert!(run_pending(&mut app), "the first one still runs");
}

#[test]
fn a_finished_unpack_is_not_opened_once_the_binary_changed() {
    let scratch = Scratch::new().expect("a directory");
    let copy = scratch.path().join("packed");
    std::fs::copy(fixture("upx_packed_x86_64"), &copy).expect("copies");
    let (mut app, _queue, _cache) = app_on(&copy, &scratch);
    colon(&mut app, "unpack");
    assert!(run_pending(&mut app));
    assert!(app.take_reopen().is_some());
    let (mut again, _queue, _cache) = app_on(&copy, &scratch);
    std::fs::write(&copy, "something else entirely").expect("changes");
    colon(&mut again, "unpack");
    let said = again.message.clone().expect("a message");
    assert!(said.contains("changed"), "{said}");
    assert!(again.take_reopen().is_none() && again.running());
}

#[test]
fn unpacking_what_an_unpack_made_says_it_is_not_packed() {
    let scratch = Scratch::new().expect("a directory");
    let (mut app, _queue, _cache) = app_on(&fixture("upx_packed_x86_64"), &scratch);
    colon(&mut app, "unpack");
    assert!(run_pending(&mut app));
    let unpacked = app.take_reopen().expect("an image").path;
    let (mut next, _queue, _cache) = app_on(&unpacked, &scratch);
    colon(&mut next, "unpack");
    assert!(run_pending(&mut next));
    let said = next.message.clone().expect("a reason");
    assert!(said.contains("no UPX PackHeader"), "{said}");
    assert!(next.take_reopen().is_none() && next.running());
}

#[test]
fn an_image_name_that_looks_like_a_flag_is_refused_before_kuna_runs() {
    let scratch = Scratch::new().expect("a directory");
    let dyld = fixture("dyld_cache_arm64e/dyld_shared_cache_arm64e");
    let (mut app, _queue, _cache) = app_on(&dyld, &scratch);
    colon(&mut app, "unpack --image");
    assert!(run_pending(&mut app));
    let said = app.message.clone().expect("a refusal");
    assert!(said.contains("not an image name"), "{said}");
    assert!(app.take_reopen().is_none());
}

fn fid_path() -> String {
    let db = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fid_audit_x86_64.fid");
    db.to_str().expect("utf-8").to_string()
}

/// An answer to a request for `view` at `address`, made with the options of `generation`.
fn answer_for(view: View, address: u64, generation: u64, line: &str) -> Msg {
    Msg::Code {
        view,
        address,
        generation,
        answer: Ok(Reply {
            data: vec![line.to_string()],
            notes: None,
        }),
    }
}

#[test]
fn colon_fid_without_a_database_says_how_to_give_one() {
    let (mut app, queue) = three();
    colon(&mut app, "fid");
    let said = app.message.clone().expect("a message");
    assert!(said.contains("usage: :fid DB"), "{said}");
    assert_eq!(queue.try_recv(), Err(mpsc::TryRecvError::Empty));
}

#[test]
fn colon_fid_with_a_database_sets_it_and_asks_about_the_selected_function() {
    let (mut app, queue) = three();
    colon(&mut app, &format!("fid {}", fid_path()));
    assert_eq!(app.options().fid(), Some(Path::new(&fid_path())));
    assert_eq!(queue.try_recv(), Ok(asked(View::Fid, ALPHA)));
    let shown = app.shown.as_ref().map(|shown| shown.request.view);
    assert_eq!(shown, Some(View::Fid));
    assert_eq!(app.options_note(), None, "no decompile option is set");
    assert_eq!(view_name(View::Fid), "fid");
}

#[test]
fn colon_fid_refuses_a_bad_database_and_keeps_the_one_set() {
    let (mut app, queue) = three();
    colon(&mut app, "fid /no/such/file.fid");
    let said = app.message.clone().expect("a message");
    assert!(said.contains("database"), "{said}");
    assert!(app.options().fid().is_none());
    assert_eq!(queue.try_recv(), Err(mpsc::TryRecvError::Empty));
    colon(&mut app, &format!("fid {}", fid_path()));
    colon(&mut app, "fid //srv/share/other.fid");
    assert_eq!(app.options().fid(), Some(Path::new(&fid_path())));
}

#[test]
fn colon_fid_alone_reuses_the_database_for_the_next_function() {
    let (mut app, queue) = three();
    colon(&mut app, &format!("fid {}", fid_path()));
    queue.try_recv().expect("asked");
    let ctrl_w = key(
        KeyCode::Char('w'),
        KeyModifiers::CONTROL,
        KeyEventKind::Press,
    );
    app.update(ctrl_w).expect("updates");
    type_text(&mut app, "hj");
    colon(&mut app, "fid");
    assert_eq!(queue.try_recv(), Ok(asked(View::Fid, BETA)));
}

#[test]
fn an_answer_made_with_an_older_database_is_dropped_and_the_new_one_asked_for() {
    let (mut app, queue) = three();
    colon(&mut app, &format!("fid {}", fid_path()));
    queue.try_recv().expect("asked");
    assert_eq!(app.shared().generation(), 1);
    app.update(answer_for(View::Fid, ALPHA, 0, "old database"))
        .expect("updates");
    assert!(
        matches!(app.current(), Some((_, Loaded::Loading))),
        "the stale answer is dropped"
    );
    app.update(answer_for(View::Fid, ALPHA, 1, "new database"))
        .expect("updates");
    assert!(matches!(app.current(), Some((_, Loaded::Ready(..)))));
}

#[test]
fn a_new_database_or_a_changed_option_reloads_the_fid_view_shown() {
    let (mut app, queue) = three();
    colon(&mut app, &format!("fid {}", fid_path()));
    queue.try_recv().expect("asked");
    app.update(answer_for(View::Fid, ALPHA, 1, "answer"))
        .expect("updates");
    colon(&mut app, "set! namestyle ghidra");
    assert_eq!(queue.try_recv(), Ok(asked(View::Fid, ALPHA)), "asked again");
    assert!(matches!(app.current(), Some((_, Loaded::Loading))));
    assert!(app.options().fid().is_some(), "the database stays");
}

#[test]
fn colon_fid_over_a_decompile_asks_once_for_the_fid_view_and_not_for_the_decompile() {
    let (mut app, queue) = three();
    type_text(&mut app, "gd");
    assert_eq!(queue.try_recv(), Ok(asked(View::Decompile, ALPHA)));
    colon(&mut app, &format!("fid {}", fid_path()));
    assert_eq!(queue.try_recv(), Ok(asked(View::Fid, ALPHA)));
    assert_eq!(
        queue.try_recv(),
        Err(mpsc::TryRecvError::Empty),
        "no second request"
    );
}

#[test]
fn switching_database_while_the_fid_view_is_shown_asks_once() {
    let (mut app, queue) = three();
    colon(&mut app, &format!("fid {}", fid_path()));
    queue.try_recv().expect("asked");
    let other = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fid_audit_x86_64.c");
    colon(&mut app, &format!("fid {}", other.display()));
    assert_eq!(queue.try_recv(), Ok(asked(View::Fid, ALPHA)));
    assert_eq!(
        queue.try_recv(),
        Err(mpsc::TryRecvError::Empty),
        "no second request"
    );
}

#[test]
fn colon_fid_says_which_database_it_took() {
    let (mut app, _queue) = three();
    colon(&mut app, &format!("fid {}", fid_path()));
    let said = app.message.clone().expect("a message");
    assert!(said.starts_with("FID database: "), "{said}");
}

#[test]
fn switching_database_drops_the_answer_of_the_old_one() {
    let (mut app, queue) = three();
    colon(&mut app, &format!("fid {}", fid_path()));
    queue.try_recv().expect("asked");
    app.update(answer_for(View::Fid, ALPHA, 1, "answer of A"))
        .expect("updates");
    assert!(matches!(app.current(), Some((_, Loaded::Ready(..)))));
    let other = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fid_audit_x86_64.c");
    colon(&mut app, &format!("fid {}", other.display()));
    assert!(
        matches!(app.current(), Some((_, Loaded::Loading))),
        "A's answer is gone"
    );
    assert_eq!(queue.try_recv(), Ok(asked(View::Fid, ALPHA)));
}

#[test]
fn colon_fid_with_the_same_database_asks_kuna_again() {
    let (mut app, queue) = three();
    colon(&mut app, &format!("fid {}", fid_path()));
    queue.try_recv().expect("asked");
    app.update(answer_for(View::Fid, ALPHA, 1, "answer"))
        .expect("updates");
    colon(&mut app, &format!("fid {}", fid_path()));
    assert_eq!(
        queue.try_recv(),
        Ok(asked(View::Fid, ALPHA)),
        "the file may have changed"
    );
    assert_eq!(app.shared().generation(), 1, "the options did not change");
}

fn rea_answer(number: u64, answer: Result<&[&str], &str>) -> Msg {
    Msg::Rea {
        number,
        answer: match answer {
            Ok(lines) => Ok(Reply {
                data: lines.iter().map(|line| line.to_string()).collect(),
                notes: None,
            }),
            Err(why) => Err(kuna::Error::Refused(why.to_string())),
        },
    }
}

/// Starts the `:rea` queued (there is no kuna in `three()`, so it never really runs) and clears the pending
/// marker, as the loop does before the next message arrives.
fn clear_pending_rea(app: &mut App) {
    let (tx, _rx) = mpsc::channel();
    app.start_pending_rea(&tx);
}

#[test]
fn colon_rea_without_a_command_says_the_usage() {
    let (mut app, queue) = three();
    colon(&mut app, "rea");
    let said = app.message.clone().expect("a message");
    assert!(said.starts_with("usage: :rea CMD"), "{said}");
    assert_eq!(queue.try_recv(), Err(mpsc::TryRecvError::Empty));
    assert!(app.rea_note().is_none());
}

#[test]
fn colon_rea_opens_a_loading_pane_titled_with_the_command_and_its_arguments() {
    let (mut app, _queue) = three();
    colon(&mut app, "rea function main");
    assert_eq!(app.rea_note(), Some("running rea…"));
    let shown = app.shown.as_ref().map(|shown| shown.name.clone());
    assert_eq!(shown, Some("rea function main".to_string()));
    assert!(matches!(app.current(), Some((_, Loaded::Loading))));
    assert_eq!(view_name(View::Rea), "rea");
}

#[test]
fn a_second_colon_rea_while_one_is_running_is_refused() {
    let (mut app, _queue) = three();
    colon(&mut app, "rea providers");
    colon(&mut app, "rea doctor");
    assert_eq!(app.message.as_deref(), Some("rea is running already"));
}

#[test]
fn a_successful_rea_answer_fills_the_pane_and_joins_the_job() {
    let (mut app, _queue) = three();
    colon(&mut app, "rea providers");
    clear_pending_rea(&mut app);
    app.update(rea_answer(1, Ok(&["{", "  \"a\": 1", "}"])))
        .expect("updates");
    assert!(app.rea_note().is_none(), "the pending marker is gone");
    assert_eq!(code_pane(&app).lines(), ["{", "  \"a\": 1", "}"]);
}

#[test]
fn a_refused_rea_answer_shows_why() {
    let (mut app, _queue) = three();
    colon(&mut app, "rea nope");
    clear_pending_rea(&mut app);
    app.update(rea_answer(
        1,
        Err("rea: \"nope\" is not an allowed command"),
    ))
    .expect("updates");
    assert!(app.rea_note().is_none(), "the pending marker is gone");
    let why = app.view_note().expect("a reason");
    assert!(why.contains("not an allowed command"), "{why}");
}

#[test]
fn rea_without_a_kuna_resolves_the_pane_instead_of_leaving_it_stuck() {
    let (mut app, _queue) = three();
    colon(&mut app, "rea providers");
    clear_pending_rea(&mut app);
    assert_eq!(
        app.message.as_deref(),
        Some("there is no kuna to run rea with")
    );
    assert!(app.rea_note().is_none(), "nothing is left running");
    let why = app
        .view_note()
        .expect("the pane resolved, not stuck loading");
    assert_eq!(why, "there is no kuna to run rea with");
}

#[test]
fn going_back_to_a_still_loading_rea_pane_does_not_ask_the_generic_worker() {
    let (mut app, queue) = three();
    colon(&mut app, "rea providers");
    colon(&mut app, "e beta");
    assert_eq!(
        queue.try_recv(),
        Ok(asked(View::Decompile, BETA)),
        "the jump itself asks"
    );
    ctrl(&mut app, 'o');
    assert!(
        matches!(app.current(), Some((_, Loaded::Loading))),
        "still loading, not corrupted by a spurious refusal"
    );
    assert_eq!(
        queue.try_recv(),
        Err(mpsc::TryRecvError::Empty),
        "the generic worker has no cmd or args to run :rea with"
    );
}

#[test]
fn an_evicted_rea_pane_cannot_be_asked_for_again() {
    let (mut app, queue) = three();
    colon(&mut app, "rea providers");
    assert_eq!(
        queue.try_recv(),
        Err(mpsc::TryRecvError::Empty),
        "rea never asks the generic worker"
    );
    app.ask(Request {
        view: View::Rea,
        address: 1,
    });
    assert_eq!(
        queue.try_recv(),
        Ok(asked(View::Rea, 1)),
        "a jump back to an evicted pane does"
    );
}

#[test]
fn y_in_the_code_pane_copies_the_char_wise_selection() {
    let (mut app, _queue) = alpha_open(&["hello", "world"]);
    type_text(&mut app, "vlly");
    assert_eq!(
        app.take_clipboard(),
        Some(crate::clipboard::osc52_sequence("hel"))
    );
    assert_eq!(app.message.as_deref(), Some("yanked 3 characters"));
}

#[test]
fn y_in_the_list_copies_the_line_wise_selection() {
    let mut app = app();
    app.update(answer(&["alpha", "beta", "gamma"], None))
        .expect("updates");
    type_text(&mut app, "Vjy");
    assert_eq!(
        app.take_clipboard(),
        Some(crate::clipboard::osc52_sequence("alpha\nbeta"))
    );
}

#[test]
fn y_with_nothing_selected_says_so_and_sets_no_clipboard() {
    let (mut app, _queue) = alpha_open(&["hello"]);
    type_text(&mut app, "y");
    assert_eq!(app.message.as_deref(), Some("nothing selected"));
    assert_eq!(app.take_clipboard(), None);
}

#[test]
fn escape_clears_the_visual_selection() {
    let (mut app, _queue) = alpha_open(&["hello"]);
    type_text(&mut app, "vll");
    app.update(press(KeyCode::Esc)).expect("updates");
    type_text(&mut app, "y");
    assert_eq!(app.message.as_deref(), Some("nothing selected"));
}

#[test]
fn opening_a_different_view_clears_a_lingering_visual_selection() {
    let (mut app, _queue) = alpha_open(&["hello"]);
    type_text(&mut app, "vll");
    colon(&mut app, "e beta");
    app.update(code(View::Decompile, BETA, &["x"], None))
        .expect("updates");
    ctrl(&mut app, 'o');
    type_text(&mut app, "y");
    assert_eq!(app.message.as_deref(), Some("nothing selected"));
}
