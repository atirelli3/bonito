//! `/` `?` `n` `N` `*` `#`: search on the pane that has the focus.

use super::{App, Focus};
use crate::jumps::Spot;

/// The last search, which `n` and `N` repeat.
#[derive(Clone)]
pub(super) struct Query {
    text: String,
    /// Only the whole word matches, and the case counts (`*` and `#`).
    whole: bool,
    forward: bool,
}

impl App {
    /// `/` and `?`: remembers the search, then looks for it.
    pub(super) fn search(&mut self, text: String, whole: bool, forward: bool) {
        self.search = Some(Query {
            text,
            whole,
            forward,
        });
        self.find(false);
    }

    /// `n`, or `N` if `reverse`: the last search again.
    pub(super) fn repeat_search(&mut self, reverse: bool) {
        if self.search.is_some() {
            self.find(reverse);
        } else {
            self.message = Some("no previous search".to_string());
        }
    }

    /// `*` and `#`: the whole word under the cursor.
    pub(super) fn search_word(&mut self, forward: bool) {
        let rows = self.rows;
        let Some(pane) = self.focused_mut() else {
            return self.nothing_to_search();
        };
        match pane.go_to_word(rows) {
            Some(word) => self.search(word, true, forward),
            None => self.message = Some("no word under the cursor".to_string()),
        }
    }

    fn nothing_to_search(&mut self) {
        self.message = Some("nothing to search yet".to_string());
    }

    /// Moves the focused pane to the next match of the last search (the other way if `reverse`); a jump in the code
    /// leaves the line it started from in the jumplist.
    fn find(&mut self, reverse: bool) {
        let Some(query) = self.search.clone() else {
            return;
        };
        let forward = query.forward != reverse;
        let rows = self.rows;
        let before = (self.focus == Focus::Code).then(|| self.here()).flatten();
        let Some(pane) = self.focused_mut() else {
            return self.nothing_to_search();
        };
        let from = (pane.line(), pane.col());
        if !pane.find(&query.text, query.whole, forward, rows) {
            self.message = Some(format!("not found: {}", query.text));
            return;
        }
        let to = (pane.line(), pane.col());
        let wrapped = if forward { to <= from } else { to >= from };
        self.message = wrapped.then(|| {
            let (hit, then) = if forward {
                ("BOTTOM", "TOP")
            } else {
                ("TOP", "BOTTOM")
            };
            format!("search hit {hit}, continuing at {then}")
        });
        self.record_jump(before);
    }

    /// Leaves `before` in the jumplist if the cursor has since changed line.
    pub(super) fn record_jump(&mut self, before: Option<Spot>) {
        if let Some(before) = before
            && self.here().is_some_and(|now| now.line != before.line)
        {
            self.jumps.record(before);
        }
    }
}
