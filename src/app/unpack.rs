//! `:unpack`: unpacks the binary, or one image of a dyld shared cache, into the cache and has the loop open it.

use super::{App, Msg};
use crate::keymap::View;
use crate::kuna::{self, Kuna};
use crate::worker;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::thread::JoinHandle;

/// What the next session opens: the unpacked image and what to tell about it.
#[derive(Debug)]
pub struct Reopen {
    pub path: PathBuf,
    pub note: String,
}

impl App {
    /// Records the kuna that unpacks.
    pub fn use_kuna(&mut self, kuna: Arc<Kuna>) {
        self.kuna = Some(kuna);
    }

    /// The image to open once the loop has ended.
    pub fn take_reopen(&mut self) -> Option<Reopen> {
        self.reopen.take()
    }

    /// The thread that is unpacking, for the caller to join once kuna is stopped.
    pub fn take_unpack_job(&mut self) -> Option<JoinHandle<()>> {
        self.job.take()
    }

    /// "unpacking…" from the command until the answer.
    pub fn unpack_note(&self) -> Option<&'static str> {
        (self.unpack.is_some() || self.job.is_some()).then_some("unpacking…")
    }

    /// `:unpack --list` shows the images of a dyld cache; `:unpack [IMAGE]` opens a finished unpack at once and
    /// leaves any other for `start_pending`.
    pub(super) fn unpack_command(&mut self, argument: &str) {
        if argument == "--list" {
            return self.open_view(View::Images);
        }
        let Some(cache) = self.cache.clone() else {
            return self.say("there is no cache to unpack into");
        };
        if self.unpack_note().is_some() {
            return self.say("an unpack is running already");
        }
        let image = (!argument.is_empty()).then(|| argument.to_string());
        if let Some(path) = cache.unpacked(image.as_deref()) {
            if !cache.unchanged() {
                return self.say("the binary changed since bonito opened it: open it again");
            }
            let name = self.binary_name();
            let what = image.map_or(name.clone(), |image| format!("{image} of {name}"));
            let note = format!("unpacked {what} (from the cache)");
            return self.open_unpacked(Reopen { path, note });
        }
        self.unpack = Some(image);
    }

    /// Starts the unpack `:unpack` left, if any, on a thread of its own; the loop calls it after drawing.
    pub fn start_pending(&mut self, tx: &Sender<Msg>) {
        let Some(image) = self.unpack.take() else {
            return;
        };
        let (Some(kuna), Some(cache)) = (self.kuna.clone(), self.cache.clone()) else {
            return self.say("there is no kuna to unpack with");
        };
        let name = self.binary_name();
        match worker::spawn_unpack(kuna, self.binary.clone(), name, cache, image, tx.clone()) {
            Ok(job) => self.job = Some(job),
            Err(error) => self.say(&format!("cannot start the unpack: {error}")),
        }
    }

    /// The unpack ended: the image is opened, or why it failed is said and the session goes on.
    pub(super) fn on_unpacked(&mut self, answer: Result<Reopen, kuna::Error>) {
        // The answer is the thread's last act, so this join is instant.
        if let Some(job) = self.job.take() {
            let _ = job.join();
        }
        match answer {
            Ok(reopen) => self.open_unpacked(reopen),
            Err(error) => self.say(&format!("cannot unpack: {error}")),
        }
    }

    /// Ends this session; the next one opens the unpacked image.
    fn open_unpacked(&mut self, reopen: Reopen) {
        self.reopen = Some(reopen);
        self.running = false;
    }
}

impl Drop for App {
    /// An unpack or `:rea` thread nobody took (a panic in the loop) is waited for: `Stop` has stopped kuna by then.
    fn drop(&mut self) {
        for job in [self.job.take(), self.rea_job.take()].into_iter().flatten() {
            // ponytail: a thread that panicked already sent its error to the loop, which is gone: nothing to add.
            let _ = job.join();
        }
    }
}
