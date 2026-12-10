//! Runs `:rea CMD [ARGS..]` on a thread of its own and turns its document into pane lines.

use super::{guarded, rows_reply};
use crate::app::Msg;
use crate::kuna::{self, Kuna, Reply};
use serde_json::Value;
use std::env;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::thread::{self, JoinHandle};

/// Finds `rea` on `PATH`, runs `cmd` through kuna's provider and sends the answer as `Msg::Rea`; `number` is the
/// pane's request number. The loop stays free for keys and signals meanwhile.
pub fn spawn(
    kuna: Arc<Kuna>,
    binary: PathBuf,
    number: u64,
    cmd: String,
    args: Vec<String>,
    tx: Sender<Msg>,
) -> io::Result<JoinHandle<()>> {
    thread::Builder::new().spawn(move || {
        let answer = guarded(|| run_rea(&kuna, &binary, &cmd, &args));
        // ponytail: a closed channel means the loop is gone; nobody is left to tell.
        let _ = tx.send(Msg::Rea { number, answer });
    })
}

/// Locates `rea` on `PATH`, runs `cmd` on `binary`, and turns its document into lines.
fn run_rea(
    kuna: &Kuna,
    binary: &Path,
    cmd: &str,
    args: &[String],
) -> Result<Reply<Vec<String>>, kuna::Error> {
    let rea = kuna.locate_rea(env::var_os("PATH").as_deref())?;
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    Ok(rea_lines(kuna.rea(&rea, binary, cmd, &args)?))
}

/// REA's document, pretty-printed and cleaned the same way kuna's own multi-line text is.
fn rea_lines(reply: Reply<Value>) -> Reply<Vec<String>> {
    let pretty = serde_json::to_string_pretty(&reply.data)
        .unwrap_or_else(|_| "(rea's document could not be rendered)".to_string());
    let cleaned = kuna::multiline(&pretty);
    rows_reply(
        reply.notes,
        cleaned.lines().map(str::to_string),
        "(no output)",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_document_is_pretty_printed_into_lines() {
        let reply = rea_lines(Reply {
            data: json!({"operation": "analyze_function"}),
            notes: Some("kuna said".to_string()),
        });
        assert_eq!(
            reply.data,
            ["{", "  \"operation\": \"analyze_function\"", "}"]
        );
        assert_eq!(reply.notes.as_deref(), Some("kuna said"));
    }

    #[test]
    fn hostile_text_inside_the_document_is_cleaned() {
        let reply = rea_lines(Reply {
            data: json!({"message": "a\u{202e}hostile\u{202e}name"}),
            notes: None,
        });
        assert!(
            reply.data.iter().all(|line| !line.contains('\u{202e}')),
            "{:?}",
            reply.data
        );
    }

    #[test]
    fn an_empty_document_still_has_a_line() {
        let reply = rea_lines(Reply {
            data: Value::Null,
            notes: None,
        });
        assert_eq!(reply.data, ["null"]);
    }
}
