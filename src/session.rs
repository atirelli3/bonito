//! The sessions: one on the binary, and one more on each unpacked image the user opens, all in one terminal.

use crate::app::{self, App, Msg, Reopen};
use crate::cache::Cache;
use crate::kuna::{self, Kuna};
use crate::worker;
use ratatui::DefaultTerminal;
use std::error::Error;
use std::panic;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};

/// Stops kuna and waits for its threads when dropped, however a session is left (an error or a panic too).
struct Stop {
    kuna: Arc<Kuna>,
    worker: Option<JoinHandle<()>>,
    reference: Option<JoinHandle<()>>,
    export: Option<JoinHandle<()>>,
    unpack: Option<JoinHandle<()>>,
    rea: Option<JoinHandle<()>>,
}

impl Drop for Stop {
    fn drop(&mut self) {
        self.kuna.cancel();
        for thread in [
            self.worker.take(),
            self.reference.take(),
            self.export.take(),
            self.unpack.take(),
            self.rea.take(),
        ]
        .into_iter()
        .flatten()
        {
            // ponytail: a thread that panicked already sent its error to the loop, which is gone: nothing to add.
            let _ = thread.join();
        }
    }
}

/// Runs the UI on `binary` until the user quits, then on each image `:unpack` made; kuna is always stopped before
/// this returns, and the terminal is given back once, after the last session.
pub fn run(
    binary: PathBuf,
    kuna: Kuna,
    explicit_kuna: Option<&Path>,
) -> Result<(), Box<dyn Error>> {
    let (tx, rx) = mpsc::channel();
    let mut terminal = None;
    let outcome = sessions(binary, kuna, explicit_kuna, &tx, &rx, &mut terminal);
    let restored = terminal.map(|_| ratatui::try_restore()).transpose();
    outcome?;
    restored?;
    Ok(())
}

/// A session on `binary`, then one on each unpacked image it asks to open, until one asks for none.
fn sessions(
    mut binary: PathBuf,
    mut kuna: Kuna,
    explicit_kuna: Option<&Path>,
    tx: &Sender<Msg>,
    rx: &Receiver<Msg>,
    terminal: &mut Option<DefaultTerminal>,
) -> Result<(), Box<dyn Error>> {
    let mut note = None;
    loop {
        let Some(reopen) = session(binary, Arc::new(kuna), note, tx, rx, terminal)? else {
            return Ok(());
        };
        // ponytail: this probe runs `kuna --version` with the old frame on screen and the signal thread already
        // installed, so a hung probe ends on a queued signal only after it returns (at most its 300 s deadline).
        kuna = kuna::locate(explicit_kuna, &reopen.path)?;
        drain(rx)?;
        binary = reopen.path;
        note = Some(reopen.note);
    }
}

/// One session: the cache, the app and the threads for `binary`; the image to open next, if `:unpack` made one.
fn session(
    binary: PathBuf,
    kuna: Arc<Kuna>,
    note: Option<String>,
    tx: &Sender<Msg>,
    rx: &Receiver<Msg>,
    terminal: &mut Option<DefaultTerminal>,
) -> Result<Option<Reopen>, Box<dyn Error>> {
    let (requests, queue) = mpsc::channel();
    let cache = Cache::open(&binary, kuna.version());
    let cache_warning = cache
        .as_ref()
        .err()
        .map(|error| format!("no cache: {error}"));
    let cache = cache.ok().map(Arc::new);
    let warning = warning([note, kuna.version_warning(), cache_warning]);
    let version = kuna.version().to_string();
    // ponytail: the app owns the options a decompile runs with and the worker reads the app's, so they cannot differ.
    let mut app = App::new(binary.clone(), version, warning, requests);
    app.use_kuna(Arc::clone(&kuna));
    let shared = app.shared();
    let exporting = cache.clone();
    if let Some(cache) = &exporting {
        app.use_cache(Arc::clone(cache));
    }
    let worker = worker::spawn_with(Arc::clone(&kuna), binary, shared, cache, queue, tx.clone())?;
    let mut stop = Stop {
        kuna: Arc::clone(&kuna),
        worker: Some(worker),
        reference: None,
        export: None,
        unpack: None,
        rea: None,
    };
    // ponytail: started once `Stop` exists, so a failed spawn still cancels kuna and joins the worker.
    stop.reference = Some(worker::spawn_reference(Arc::clone(&kuna), tx.clone())?);
    stop.export = exporting
        .map(|cache| worker::spawn_export(kuna, cache, tx.clone()))
        .transpose()?;
    // ponytail: the worker ends on `Kuna::cancel`, whatever order these drop in.
    // ponytail: only now, when the loop is about to read them: until here a signal keeps its default (fatal) action,
    // so a hung `kuna --version` can still be killed. Once is enough: the thread outlives the session.
    #[cfg(unix)]
    if terminal.is_none() {
        app::spawn_signals(tx.clone())?;
    }
    let outcome = interact(&mut app, tx, rx, terminal);
    stop.unpack = app.take_unpack_job();
    stop.rea = app.take_rea_job();
    outcome?;
    Ok(app.take_reopen())
}

/// The notes of a session's start, joined for the status line; none when there are none.
fn warning(notes: [Option<String>; 3]) -> Option<String> {
    let joined = notes.into_iter().flatten().collect::<Vec<_>>().join(" · ");
    (!joined.is_empty()).then_some(joined)
}

/// Takes over the terminal on the first session, then runs the loop; the terminal is given back by `run`.
fn interact(
    app: &mut App,
    tx: &Sender<Msg>,
    rx: &Receiver<Msg>,
    terminal: &mut Option<DefaultTerminal>,
) -> Result<(), Box<dyn Error>> {
    if terminal.is_none() {
        *terminal = Some(take_over(tx)?);
    }
    let terminal = terminal.as_mut().ok_or("the terminal is gone")?;
    app::run(terminal, app, rx, tx)
}

/// Puts the terminal in raw mode and starts the thread that reads its events; both live to the end of bonito.
fn take_over(tx: &Sender<Msg>) -> Result<DefaultTerminal, Box<dyn Error>> {
    let terminal = ratatui::try_init().map_err(|error| {
        // ponytail: best effort; if the terminal could not be taken over there is little to give back.
        let _ = ratatui::try_restore();
        format!("cannot start the terminal UI: {error}")
    })?;
    restore_the_terminal_on_main_thread_panics_only();
    if let Err(error) = app::spawn_input(tx.clone()) {
        // ponytail: the thread did not start: the error is what matters, a failed restore adds nothing.
        let _ = ratatui::try_restore();
        return Err(error.into());
    }
    Ok(terminal)
}

/// Makes the panic hook ratatui installed act on the main thread only: a worker's panic is reported through
/// the loop as an error, and must not take the terminal away while the loop is still drawing.
fn restore_the_terminal_on_main_thread_panics_only() {
    let hook = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        if thread::current().name() == Some("main") {
            hook(info);
        }
    }));
}

/// Drops what an ended session left in the queue (its answers, stale keys). What only the input and signal threads
/// can say still ends bonito: a failed terminal read (that thread has stopped) and SIGTERM or SIGHUP.
fn drain(rx: &Receiver<Msg>) -> Result<(), Box<dyn Error>> {
    for msg in rx.try_iter() {
        if let Msg::Input(Err(error)) = &msg {
            return Err(format!("cannot read the terminal: {error}").into());
        }
        #[cfg(unix)]
        if let Msg::Signal(name) = &msg {
            return Err(format!("stopped by {name}").into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kuna::Reply;
    use ratatui::crossterm::event::Event;
    use std::io;

    fn queue(messages: Vec<Msg>) -> Receiver<Msg> {
        let (tx, rx) = mpsc::channel();
        for msg in messages {
            tx.send(msg).expect("queues");
        }
        rx
    }

    fn stale_answer() -> Msg {
        Msg::Functions(Ok(Reply {
            data: Vec::new(),
            notes: None,
        }))
    }

    #[test]
    fn what_an_ended_session_left_is_dropped() {
        let rx = queue(vec![stale_answer(), Msg::Input(Ok(Event::Resize(80, 24)))]);
        drain(&rx).expect("only stale messages");
        assert!(rx.try_recv().is_err(), "the queue is empty");
    }

    #[test]
    fn a_failed_terminal_read_still_ends_bonito() {
        let failed = Msg::Input(Err(io::Error::other("the terminal went away")));
        let error =
            drain(&queue(vec![stale_answer(), failed])).expect_err("the input thread is gone");
        assert!(error.to_string().contains("went away"), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn a_signal_queued_between_sessions_still_ends_bonito() {
        let rx = queue(vec![stale_answer(), Msg::Signal("SIGTERM")]);
        let error = drain(&rx).expect_err("a signal");
        assert!(error.to_string().contains("SIGTERM"), "{error}");
    }

    #[test]
    fn the_start_notes_are_joined_and_none_means_no_warning() {
        assert_eq!(warning([None, None, None]), None);
        let notes = [Some("a".to_string()), None, Some("b".to_string())];
        assert_eq!(warning(notes).as_deref(), Some("a · b"));
    }
}
