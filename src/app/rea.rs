//! `:rea CMD [ARGS..]`: runs an allowed REA command on a thread of its own and shows its document as a new pane.

use super::{App, Loaded, Msg, Request};
use crate::keymap::View;
use crate::kuna::{self, Reply};
use crate::worker;
use std::sync::mpsc::Sender;
use std::thread::JoinHandle;

impl App {
    /// "running rea…" from the command until the answer.
    pub fn rea_note(&self) -> Option<&'static str> {
        (self.rea.is_some() || self.rea_job.is_some()).then_some("running rea…")
    }

    /// The thread running `:rea`, for the caller to join once kuna is stopped.
    pub fn take_rea_job(&mut self) -> Option<JoinHandle<()>> {
        self.rea_job.take()
    }

    /// `:rea CMD [ARGS..]`: opens a new pane for it and leaves it for `start_pending_rea`; the allow-list itself
    /// lives in `Kuna::rea`, so a refused command is only known once it answers. This does not call `self.jump`:
    /// that would `ask()` the generic kuna worker, which has no cmd or args to run `:rea` with.
    pub(super) fn rea_command(&mut self, argument: &str) {
        if self.rea_note().is_some() {
            return self.say("rea is running already");
        }
        let mut words = argument.split_whitespace();
        let Some(cmd) = words.next() else {
            return self.say(
                "usage: :rea CMD [ARGS..] (analyze function decompile instructions search xrefs trace | providers capabilities doctor)",
            );
        };
        let args: Vec<String> = words.map(str::to_string).collect();
        self.rea_number += 1;
        let number = self.rea_number;
        let title = match args.is_empty() {
            true => format!("rea {cmd}"),
            false => format!("rea {cmd} {}", args.join(" ")),
        };
        let request = Request {
            view: View::Rea,
            address: number,
        };
        self.leave();
        self.views.insert(request, Loaded::Loading);
        self.shown = Some(super::Shown {
            request,
            name: title,
        });
        self.focus = super::Focus::Code;
        self.rea = Some((number, cmd.to_string(), args));
    }

    /// Starts the `:rea` left, if any, on a thread of its own; the loop calls it after drawing. A failure here
    /// still resolves the pane `rea_command` already opened: nothing else will ever answer that request number.
    pub(super) fn start_pending_rea(&mut self, tx: &Sender<Msg>) {
        let Some((number, cmd, args)) = self.rea.take() else {
            return;
        };
        let request = Request {
            view: View::Rea,
            address: number,
        };
        let Some(kuna) = self.kuna.clone() else {
            return self.fail_rea(request, "there is no kuna to run rea with".to_string());
        };
        let binary = self.binary.clone();
        match worker::spawn_rea(kuna, binary, number, cmd, args, tx.clone()) {
            Ok(job) => self.rea_job = Some(job),
            Err(error) => self.fail_rea(request, format!("cannot start rea: {error}")),
        }
    }

    /// Resolves `request`'s pane to a failure and says why.
    fn fail_rea(&mut self, request: Request, why: String) {
        self.answered(request, Err(kuna::Error::Refused(why.clone())));
        self.say(&why);
    }

    /// The `:rea` answer arrived: joins its thread, then keeps it as the pane's content, or why it failed.
    pub(super) fn on_rea(&mut self, number: u64, answer: Result<Reply<Vec<String>>, kuna::Error>) {
        // The answer is the thread's last act, so this join is instant.
        if let Some(job) = self.rea_job.take() {
            let _ = job.join();
        }
        self.answered(
            Request {
                view: View::Rea,
                address: number,
            },
            answer,
        );
    }
}
