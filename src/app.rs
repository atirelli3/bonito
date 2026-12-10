//! The application state, its workers and the event loop.

use crate::cache::Cache;
use crate::clipboard;
use crate::jumps::{Jumps, Spot};
use crate::keymap::{self, Action, Keymap, Motion, View};
use crate::kuna::{self, Function, Kuna, Reference, Reply};
use crate::options::Shared;
use crate::ui;
use crate::view::Pane;
use ratatui::Terminal;
use ratatui::backend::Backend;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind};
use ratatui::layout::Rect;
use std::collections::HashMap;
use std::error::Error;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender};
use std::thread::JoinHandle;

/// How many loaded views are kept: each can hold a hundred thousand lines.
const MAX_VIEWS: usize = 64;
/// What a mark key says outside the code pane.
const CODE_ONLY: &str = "marks are for the code pane";
/// How many characters of the binary's file name a view title keeps.
const NAME_LIMIT: usize = 100;

/// Everything the loop reacts to.
pub enum Msg {
    /// A terminal event, or the failure to read one.
    Input(io::Result<Event>),
    /// The answer to the functions request.
    Functions(Result<Reply<Vec<Function>>, kuna::Error>),
    /// The answer to the reference request: kuna's options, modes and docs.
    Reference(Result<Reply<Reference>, kuna::Error>),
    /// How the whole-binary export is going.
    Export(Export),
    /// The answer to `:unpack`: the image to open, or why there is none.
    Unpacked(Result<Reopen, kuna::Error>),
    /// The answer to `:rea`: its document as pane lines, or why it failed.
    Rea {
        number: u64,
        answer: Result<Reply<Vec<String>>, kuna::Error>,
    },
    /// The answer to a `Request`: the lines of that view of the function at `address`.
    Code {
        view: View,
        address: u64,
        /// The generation of the options the worker read before making it: a decompile made with older ones is stale.
        generation: u64,
        answer: Result<Reply<Vec<String>>, kuna::Error>,
    },
    /// SIGTERM or SIGHUP arrived: its name.
    #[cfg(unix)]
    Signal(&'static str),
}

/// How the whole-binary export into the cache is going.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Export {
    /// Nothing is being exported.
    Idle,
    /// How many functions are done and how many there will be, not known while the binary loads.
    Running { done: u64, total: Option<u64> },
    /// It is in the cache; `failed` of its `functions` could not be decompiled.
    Ready { functions: u64, failed: u64 },
    /// It is not in the cache, and this says why.
    Failed(String),
}

/// A view of the function at `address`, asked of the worker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Request {
    pub view: View,
    pub address: u64,
}

/// Which pane the keys move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    List,
    Code,
}

/// The view the code pane shows.
pub struct Shown {
    pub request: Request,
    /// The function's name, for the title.
    pub name: String,
}

/// What became of a request for a view.
pub enum Loaded {
    /// Asked for, not answered yet.
    Loading,
    /// The lines with the cursor the user left in them, and what kuna said while making them.
    Ready(Pane, Option<String>),
    /// kuna failed; this says why.
    Failed(String),
}

/// How a view is called in a pane title.
pub fn view_name(view: View) -> &'static str {
    match view {
        View::Decompile => "decompile",
        View::Disassembly => "disassembly",
        View::Xrefs => "xrefs",
        View::Strings => "strings",
        View::Crypto => "crypto",
        View::Blobs => "blobs",
        View::Catalog => "catalog",
        View::Modes => "modes",
        View::Docs => "docs",
        View::CallGraph => "call graph",
        View::Hex => "hex",
        View::PCode => "p-code",
        View::Summary => "summary",
        View::Images => "images",
        View::Fid => "fid",
        View::Rea => "rea",
    }
}

/// Whether `view` is of one function, asked for by its entry address, and not of the whole binary (address 0).
fn per_function(view: View) -> bool {
    match view {
        View::Decompile
        | View::Disassembly
        | View::Xrefs
        | View::Hex
        | View::PCode
        | View::Fid
        | View::CallGraph => true,
        View::Strings
        | View::Crypto
        | View::Blobs
        | View::Summary
        | View::Images
        | View::Catalog
        | View::Modes
        | View::Docs
        | View::Rea => false,
    }
}

/// The functions kuna found, as far as they are known.
pub enum Functions {
    /// The request is still running.
    Loading,
    /// kuna listed them, in address order.
    Ready(Vec<Function>),
    /// The request failed; the status line says why.
    Failed,
}

/// What the screen shows.
pub struct App {
    /// The binary being analysed.
    pub binary: PathBuf,
    /// The version of the kuna that is driven.
    pub kuna_version: String,
    /// The functions of the binary.
    pub functions: Functions,
    /// kuna's options, modes and docs.
    pub reference: Knowledge,
    /// How the whole-binary export is going.
    pub export: Export,
    /// What kuna said while still succeeding, or why the last request failed.
    pub status: Option<String>,
    /// What the last key or command answered ("not a command: x"); the next key clears it.
    pub message: Option<String>,
    /// Set when kuna is not the version bonito was tested with; it stays for the whole session.
    pub warning: Option<String>,
    /// Turns keys into actions; the screen shows its prompt and pending keys.
    pub keymap: Keymap,
    /// The pane the keys move.
    pub focus: Focus,
    /// The function names, with the selection as its cursor.
    pub list: Pane,
    /// The view the code pane shows, if one was opened.
    pub shown: Option<Shown>,
    views: HashMap<Request, Loaded>,
    jumps: Jumps,
    /// Lower case marks belong to the view they were set in (`Some`), upper case ones to the session (`None`).
    marks: HashMap<(Option<Request>, char), Spot>,
    search: Option<search::Query>,
    requests: Sender<Request>,
    /// The options a decompile runs with, shared with the worker.
    shared: Arc<Shared>,
    /// The cache of the binary, if there is one.
    cache: Option<Arc<Cache>>,
    /// The kuna that unpacks.
    kuna: Option<Arc<Kuna>>,
    /// An unpack `:unpack` asked for (the image, or none for the whole binary), not started yet.
    unpack: Option<Option<String>>,
    /// The thread that is unpacking.
    job: Option<JoinHandle<()>>,
    /// The unpacked image the next session opens.
    reopen: Option<unpack::Reopen>,
    /// A `:rea` asked for (the pane's request number, the command and its arguments), not started yet.
    rea: Option<(u64, String, Vec<String>)>,
    /// The thread running `:rea`.
    rea_job: Option<JoinHandle<()>>,
    /// The request number of the next `:rea`, like `:docs`'s topic number.
    rea_number: u64,
    /// The height of the panes' text, as drawn last.
    rows: usize,
    /// A `y` waiting to be written to the real terminal (an OSC 52 sequence), not written yet.
    clipboard: Option<String>,
    running: bool,
}

impl App {
    /// A new app for `binary`; `warning` is shown for the whole session, and views are asked for on `requests`.
    pub fn new(
        binary: PathBuf,
        kuna_version: String,
        warning: Option<String>,
        requests: Sender<Request>,
    ) -> Self {
        Self {
            binary,
            kuna_version,
            functions: Functions::Loading,
            reference: Knowledge::Loading,
            export: Export::Idle,
            cache: None,
            kuna: None,
            unpack: None,
            job: None,
            reopen: None,
            rea: None,
            rea_job: None,
            rea_number: 0,
            shared: Arc::default(),
            status: None,
            message: None,
            warning,
            keymap: Keymap::default(),
            focus: Focus::List,
            list: Pane::new(Vec::new()),
            shown: None,
            views: HashMap::new(),
            jumps: Jumps::default(),
            marks: HashMap::new(),
            search: None,
            requests,
            rows: 0,
            clipboard: None,
            running: true,
        }
    }

    /// Records that there is a cache for the binary.
    pub fn use_cache(&mut self, cache: Arc<Cache>) {
        self.cache = Some(cache);
    }

    /// Takes the clipboard write `y` left pending, if any; the caller is the one with a real terminal to write it
    /// to.
    pub fn take_clipboard(&mut self) -> Option<String> {
        self.clipboard.take()
    }

    /// Takes the height of the panes' text; the cursors stay in view.
    pub fn set_rows(&mut self, rows: usize) {
        self.rows = rows;
        self.list.keep_visible(rows);
        if let Some(pane) = self.code_mut() {
            pane.keep_visible(rows);
        }
    }

    /// The view in the code pane and what became of it.
    pub fn current(&self) -> Option<(&Shown, &Loaded)> {
        let shown = self.shown.as_ref()?;
        Some((shown, self.views.get(&shown.request)?))
    }

    /// "decompiling main…" while the code pane waits for kuna.
    pub fn loading(&self) -> Option<String> {
        let (shown, Loaded::Loading) = self.current()? else {
            return None;
        };
        let verb = match shown.request.view {
            View::Decompile => "decompiling",
            View::Disassembly => "disassembling",
            View::CallGraph => "loading the call graph of",
            View::Fid => "identifying",
            View::Rea => "running",
            View::Xrefs
            | View::Strings
            | View::Crypto
            | View::Blobs
            | View::Catalog
            | View::Modes
            | View::Docs
            | View::Hex
            | View::PCode
            | View::Summary
            | View::Images => "loading",
        };
        Some(format!("{verb} {}…", shown.name))
    }

    /// What kuna said while making the view shown, or why it failed.
    pub fn view_note(&self) -> Option<&str> {
        match self.current()?.1 {
            Loaded::Ready(_, notes) => notes.as_deref(),
            Loaded::Failed(why) => Some(why),
            Loaded::Loading => None,
        }
    }

    /// Whether the loop should keep going.
    pub fn running(&self) -> bool {
        self.running
    }

    /// Applies one message; a terminal that can no longer be read, or a signal, is an error that ends the loop.
    pub fn update(&mut self, msg: Msg) -> io::Result<()> {
        match msg {
            Msg::Input(Err(error)) => {
                let message = format!("cannot read the terminal: {error}");
                return Err(io::Error::new(error.kind(), message));
            }
            Msg::Input(Ok(Event::Key(key))) if key.kind == KeyEventKind::Press => self.on_key(key),
            Msg::Input(Ok(_)) => {}
            Msg::Functions(Ok(reply)) => {
                let names = reply.data.iter().map(|f| f.name.as_str().to_string());
                self.list = Pane::new(names.collect());
                self.functions = Functions::Ready(reply.data);
                self.status = reply.notes;
            }
            Msg::Functions(Err(error)) => {
                self.functions = Functions::Failed;
                self.status = Some(error.to_string());
            }
            Msg::Reference(answer) => self.on_reference(answer),
            Msg::Export(status) => self.export = status,
            Msg::Unpacked(answer) => self.on_unpacked(answer),
            Msg::Rea { number, answer } => self.on_rea(number, answer),
            Msg::Code {
                view,
                address,
                generation,
                answer,
            } => self.on_code(Request { view, address }, generation, answer),
            #[cfg(unix)]
            Msg::Signal(name) => return Err(io::Error::other(format!("stopped by {name}"))),
        }
        Ok(())
    }

    /// Keeps the answer for `request`, unless that view is loaded already.
    fn answered(&mut self, request: Request, answer: Result<Reply<Vec<String>>, kuna::Error>) {
        if matches!(self.views.get(&request), Some(Loaded::Ready(..))) {
            return;
        }
        let loaded = match answer {
            Ok(reply) => Loaded::Ready(Pane::new(reply.data), reply.notes),
            Err(error) => Loaded::Failed(error.to_string()),
        };
        self.views.insert(request, loaded);
        self.evict();
    }

    /// Drops loaded views other than the one shown while more than `MAX_VIEWS` are kept.
    // ponytail: the victims are arbitrary and a dropped view loses its cursor; a dropped decompile comes back from the cache.
    fn evict(&mut self) {
        let keep = self.shown.as_ref().map(|shown| shown.request);
        while self.views.len() > MAX_VIEWS {
            let victim = self
                .views
                .iter()
                .find(|(request, loaded)| {
                    Some(**request) != keep && matches!(loaded, Loaded::Ready(..))
                })
                .map(|(request, _)| *request);
            match victim {
                Some(request) => self.views.remove(&request),
                None => break,
            };
        }
    }

    /// Feeds the key to the keymap and applies the action it completes; the last message goes with the key. Esc
    /// also clears a visual selection on the focused pane directly: `Keymap` only knows about keys, and already
    /// returns no action for a bare Esc, so the pane-level clear happens here instead of through `Action`.
    fn on_key(&mut self, key: KeyEvent) {
        self.message = None;
        if key.code == KeyCode::Esc {
            self.with_pane(|pane, _| pane.clear_visual());
        }
        if let Some(action) = self.keymap.key(key) {
            self.apply(action);
        }
    }

    /// Does what `action` asks.
    // Every action is named so a new one cannot be dropped by accident.
    fn apply(&mut self, action: Action) {
        match action {
            Action::Quit => self.running = false,
            Action::Command(line) => self.command(&line),
            Action::Move { motion, count } => self.move_cursor(motion, count),
            Action::Scroll(to) => self.with_pane(|pane, rows| pane.scroll(to, rows)),
            Action::Pane(to) => self.focus_pane(to),
            Action::Open(view) => self.open_view(view),
            Action::Follow => match self.focus {
                Focus::List => self.open_view(View::Decompile),
                Focus::Code => self.follow(),
            },
            Action::Back => self.walk(true),
            Action::Forward => self.walk(false),
            Action::SetMark(mark) => self.set_mark(mark),
            Action::JumpMark { mark, exact } => self.jump_mark(mark, exact),
            Action::Search { text, forward } => self.search(text, false, forward),
            Action::SearchNext { reverse } => self.repeat_search(reverse),
            Action::SearchWord { forward } => self.search_word(forward),
            Action::Visual { linewise } => self.with_pane(|pane, _| pane.visual(linewise)),
            Action::Yank => self.yank(),
        }
    }

    /// `y`: copies the focused pane's selection to the system clipboard (as an OSC 52 sequence, written out once
    /// a real terminal is drawing); nothing selected says so instead.
    fn yank(&mut self) {
        let text = match self.focus {
            Focus::List => self.list.yank(),
            Focus::Code => self.code_mut().and_then(Pane::yank),
        };
        match text {
            Some(text) => {
                let characters = text.chars().count();
                self.clipboard = Some(clipboard::osc52_sequence(&text));
                self.message = Some(format!("yanked {characters} characters"));
            }
            None => self.message = Some("nothing selected".to_string()),
        }
    }

    /// Moves the cursor of the pane that has the focus; a jump motion in the code leaves its line in the jumplist.
    fn move_cursor(&mut self, motion: Motion, count: Option<u32>) {
        let jump = self.focus == Focus::Code
            && matches!(
                motion,
                Motion::Top
                    | Motion::Bottom
                    | Motion::MatchBrace
                    | Motion::ParagraphBack
                    | Motion::ParagraphForward
            );
        let before = jump.then(|| self.here()).flatten();
        self.with_pane(|pane, rows| pane.motion(motion, count, rows));
        self.record_jump(before);
    }

    /// The view shown with the cursor in it; the top while it loads.
    fn here(&self) -> Option<Spot> {
        let (shown, loaded) = self.current()?;
        let (line, col) = match loaded {
            Loaded::Ready(pane, _) => (pane.line(), pane.col()),
            Loaded::Loading | Loaded::Failed(_) => (0, 0),
        };
        Some(Spot {
            request: shown.request,
            name: shown.name.clone(),
            line,
            col,
        })
    }

    /// Leaves the view shown in the jumplist.
    fn leave(&mut self) {
        if let Some(here) = self.here() {
            self.jumps.record(here);
        }
    }

    /// Leaves the view shown in the jumplist, then shows `request`.
    fn jump(&mut self, request: Request, name: String) {
        self.leave();
        self.open(request, name);
    }

    /// Shows `spot` again, cursor included, without touching the jumplist.
    // ponytail: a view dropped from the cache (`evict`) comes back with the cursor at the top.
    fn go(&mut self, spot: Spot) {
        self.open(spot.request, spot.name);
        let rows = self.rows;
        if let Some(pane) = self.code_mut() {
            pane.go(spot.line, spot.col, rows);
        }
    }

    /// `Ctrl-o` (`back`) or `Ctrl-i`; nowhere to go is silent.
    fn walk(&mut self, back: bool) {
        let spot = if back {
            self.here().and_then(|here| self.jumps.back(here))
        } else {
            self.jumps.forward()
        };
        if let Some(spot) = spot {
            self.go(spot);
        }
    }

    /// Enter in the code: opens the function named by the word under the cursor, in the view shown.
    fn follow(&mut self) {
        let Some((shown, Loaded::Ready(pane, _))) = self.current() else {
            self.message = Some("nothing to follow yet".to_string());
            return;
        };
        let view = shown.request.view;
        let graph = view == View::CallGraph;
        let word = if graph {
            row_address(pane)
        } else {
            pane.word()
        };
        let view = if per_function(view) {
            view
        } else {
            View::Decompile
        };
        let Some(word) = word else {
            let why = if graph {
                "no function on this line"
            } else {
                "no word under the cursor"
            };
            self.message = Some(why.to_string());
            return;
        };
        match self.lookup(&word, false) {
            Ok((address, name)) => self.jump(Request { view, address }, name),
            Err(why) => self.message = Some(why),
        }
    }

    /// The functions of the binary, or why they are not known.
    fn listed(&self) -> Result<&[Function], &'static str> {
        match &self.functions {
            Functions::Loading => Err("the functions are still loading"),
            Functions::Failed => Err("the functions could not be listed"),
            Functions::Ready(list) => Ok(list),
        }
    }

    /// The address and name of the function `word` names (see `function_named`), or why there is none.
    fn lookup(&self, word: &str, contained: bool) -> Result<(u64, String), String> {
        let list = self.listed().map_err(str::to_string)?;
        function_named(list, word, contained)
            .map(|function| (function.address, function.name.as_str().to_string()))
            .ok_or_else(|| format!("no function: {word}"))
    }

    /// The key a mark is kept under: a lower case mark belongs to the view shown.
    fn mark_key(&self, mark: char) -> (Option<Request>, char) {
        let scope = self.shown.as_ref().map(|shown| shown.request);
        (scope.filter(|_| mark.is_ascii_lowercase()), mark)
    }

    /// The cursor of the code pane, once its lines are there, or why a mark cannot be set.
    fn mark_spot(&self) -> Result<Spot, &'static str> {
        match (self.focus, self.current()) {
            (Focus::Code, Some((_, Loaded::Ready(..)))) => self.here().ok_or(CODE_ONLY),
            (Focus::Code, _) => Err("nothing to mark yet"),
            (Focus::List, _) => Err(CODE_ONLY),
        }
    }

    /// `m` and a letter: remembers the cursor of the code pane.
    fn set_mark(&mut self, mark: char) {
        match self.mark_spot() {
            Ok(spot) => {
                self.marks.insert(self.mark_key(mark), spot);
            }
            Err(why) => self.message = Some(why.to_string()),
        }
    }

    /// `'` or `` ` `` and a letter: goes to the mark's line (first non-blank character) or, `exact`, its column.
    fn jump_mark(&mut self, mark: char, exact: bool) {
        if self.focus != Focus::Code {
            self.message = Some(CODE_ONLY.to_string());
            return;
        }
        let Some(spot) = self.marks.get(&self.mark_key(mark)).cloned() else {
            self.message = Some(format!("mark not set: {mark}"));
            return;
        };
        self.leave();
        self.go(spot);
        if !exact {
            self.with_pane(|pane, rows| pane.motion(Motion::FirstNonBlank, None, rows));
        }
    }

    /// Lets `change` act on the pane that has the focus, with the height of the panes.
    fn with_pane(&mut self, change: impl FnOnce(&mut Pane, usize)) {
        let rows = self.rows;
        if let Some(pane) = self.focused_mut() {
            change(pane, rows);
        }
    }

    /// The pane that has the focus; none while the code pane has nothing loaded.
    fn focused_mut(&mut self) -> Option<&mut Pane> {
        match self.focus {
            Focus::List => Some(&mut self.list),
            Focus::Code => self.code_mut(),
        }
    }

    /// The pane of the view shown, once kuna has answered.
    fn code_mut(&mut self) -> Option<&mut Pane> {
        let request = self.shown.as_ref()?.request;
        match self.views.get_mut(&request) {
            Some(Loaded::Ready(pane, _)) => Some(pane),
            _ => None,
        }
    }

    /// `Ctrl-w`: the focus moves to the other pane, but the code pane takes it only with something to show.
    fn focus_pane(&mut self, to: keymap::Pane) {
        let code = match to {
            keymap::Pane::Left => false,
            keymap::Pane::Right => true,
            keymap::Pane::Next | keymap::Pane::Prev => self.focus == Focus::List,
        };
        if code && self.shown.is_none() {
            self.message = Some("no code open".to_string());
            return;
        }
        self.focus = if code { Focus::Code } else { Focus::List };
    }

    /// The function under the list's cursor.
    fn selected(&self) -> Option<&Function> {
        match &self.functions {
            Functions::Ready(list) => list.get(self.list.line()),
            Functions::Loading | Functions::Failed => None,
        }
    }

    /// `gd` `ga` `gr` `gh` `gp` `gc`, or Enter in the list: `view` of the selected function, or of the one shown (the
    /// selected one when the view shown is of the whole binary); `gs` `gi` `:crypto` `:blobs` `:unpack --list`: the
    /// whole binary.
    fn open_view(&mut self, view: View) {
        if !per_function(view) {
            let name = self.binary_name();
            return self.jump(Request { view, address: 0 }, name);
        }
        // A view of the whole binary has no function: the list's selection stands in for it.
        let shown = self
            .shown
            .as_ref()
            .filter(|shown| self.focus == Focus::Code && per_function(shown.request.view));
        let target = match shown {
            Some(shown) => Some((shown.request.address, shown.name.clone())),
            None => self
                .selected()
                .map(|function| (function.address, function.name.as_str().to_string())),
        };
        let nothing = self.listed().err().unwrap_or("no function selected");
        match target {
            Some((address, name)) => self.jump(Request { view, address }, name),
            None => self.message = Some(nothing.to_string()),
        }
    }

    /// Shows `request` in the code pane and gives it the focus; a view not loaded is asked for. Leaves no visual
    /// selection behind on the view left, as vim leaves no visual mode active in a buffer once you jump away.
    // ponytail: a view still loading is asked for again, as the worker drops requests a newer one replaced.
    fn open(&mut self, request: Request, name: String) {
        if let Some(previous) = self.shown.as_ref().map(|shown| shown.request)
            && let Some(Loaded::Ready(pane, _)) = self.views.get_mut(&previous)
        {
            pane.clear_visual();
        }
        self.shown = Some(Shown { request, name });
        self.focus = Focus::Code;
        let rows = self.rows;
        match self.views.get_mut(&request) {
            Some(Loaded::Ready(pane, _)) => return pane.keep_visible(rows),
            // A `:rea` still loading has no generic worker to ask again: its own thread will still answer it.
            Some(Loaded::Loading) if request.view == View::Rea => return,
            _ => {}
        }
        self.ask(request);
    }

    /// Marks `request` as loading and asks the worker for it; a worker that has stopped is a failed view.
    fn ask(&mut self, request: Request) {
        self.views.insert(request, Loaded::Loading);
        if self.requests.send(request).is_err() {
            let why = "the kuna worker has stopped".to_string();
            self.views.insert(request, Loaded::Failed(why));
        }
    }

    /// The file name of the binary, cleaned: the title of a view of the whole binary.
    fn binary_name(&self) -> String {
        let name = self.binary.file_name().unwrap_or(self.binary.as_os_str());
        kuna::single_line(&name.to_string_lossy(), NAME_LIMIT)
    }

    /// Runs a `:` command: `q` `q!` `quit`, `e NAME|0xADDR` (`edit`), `crypto` `blobs` `catalog` `modes`,
    /// `docs [TOPIC]`, `export DIR`, `unpack [IMAGE|--list]`, `fid [DB]`, `rea CMD [ARGS..]`, `set` `set!` `mode`
    /// and `mode!`.
    fn command(&mut self, line: &str) {
        let line = line.trim();
        let (name, argument) = line
            .split_once(char::is_whitespace)
            .map_or((line, ""), |(name, rest)| (name, rest.trim()));
        match (name, argument) {
            ("q" | "q!" | "quit", "") => self.running = false,
            ("e" | "edit", "") => self.message = Some(":e needs a name or an address".to_string()),
            ("e" | "edit", word) => match self.lookup(word, true) {
                Ok((address, function)) => {
                    let request = Request {
                        view: View::Decompile,
                        address,
                    };
                    self.jump(request, function);
                }
                Err(why) => self.message = Some(why),
            },
            ("set", args) => self.set_command(args, false),
            ("set!", args) => self.set_command(args, true),
            ("mode", name) => self.mode_command(name, false),
            ("mode!", name) => self.mode_command(name, true),
            ("catalog", "") => self.open_reference(View::Catalog),
            ("modes", "") => self.open_reference(View::Modes),
            ("docs", topic) => self.open_docs(topic),
            ("export", "") => self.message = Some("usage: :export DIR".to_string()),
            ("export", dir) => self.export_command(dir),
            ("unpack", argument) => self.unpack_command(argument),
            ("fid", database) => self.fid_command(database),
            ("rea", argument) => self.rea_command(argument),
            ("crypto", "") => self.open_view(View::Crypto),
            ("blobs", "") => self.open_view(View::Blobs),
            ("", _) => {}
            _ => self.message = Some(format!("not a command: {line}")),
        }
    }
}

/// The `0x…` address on the call graph row the cursor is on (`name  0x…  tags`).
// ponytail: a name or kind from the binary can hold `0x…` too; Enter then opens another listed function.
fn row_address(pane: &Pane) -> Option<String> {
    let row = pane.lines().get(pane.line())?;
    row.split_whitespace()
        .find(|word| word.starts_with("0x"))
        .map(str::to_string)
}

/// A backend that can also take raw bytes straight to the terminal, bypassing ratatui's own buffered cells —
/// what a `y` needs to send a bare OSC 52 sequence, which draws nothing ratatui's diffing would track. Most
/// backends (`TestBackend` included) have nowhere real to send it, so the default is `None`.
pub(crate) trait RawWrite: Backend {
    fn raw_write(&mut self) -> Option<&mut dyn Write> {
        None
    }
}

impl<W: Write> RawWrite for ratatui::backend::CrosstermBackend<W> {
    fn raw_write(&mut self) -> Option<&mut dyn Write> {
        Some(self)
    }
}

impl RawWrite for ratatui::backend::TestBackend {}

/// Draws the app and applies messages until it quits or the terminal fails; no sender left is an error too. An
/// unpack `:unpack` asked for, or a `:rea` asked for, starts on `tx`'s behalf once the screen shows it.
pub fn run<B: RawWrite>(
    terminal: &mut Terminal<B>,
    app: &mut App,
    rx: &Receiver<Msg>,
    tx: &Sender<Msg>,
) -> Result<(), Box<dyn Error>>
where
    B::Error: 'static,
{
    while app.running() {
        app.set_rows(ui::text_rows(Rect::from(terminal.size()?)));
        terminal.draw(|frame| ui::render(frame, app))?;
        if let Some(sequence) = app.take_clipboard()
            && let Some(writer) = terminal.backend_mut().raw_write()
        {
            writer.write_all(sequence.as_bytes())?;
            writer.flush()?;
        }
        app.start_pending(tx);
        app.start_pending_rea(tx);
        let msg = rx.recv().map_err(|_| "the event sources stopped")?;
        app.update(msg)?;
    }
    Ok(())
}

mod events;
mod lookup;
mod options;
mod rea;
mod search;
mod unpack;

pub use events::spawn_input;
#[cfg(unix)]
pub use events::spawn_signals;
pub use options::Knowledge;
pub use unpack::Reopen;

use lookup::function_named;

#[cfg(test)]
mod tests;
