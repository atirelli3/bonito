//! The view of the images of a dyld shared cache.

use super::{guarded, join_notes, rows_reply};
use crate::app::{Msg, Reopen};
use crate::cache::Cache;
use crate::kuna::{self, Images, Kuna, Reply};
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::thread::{self, JoinHandle};

/// The images as `   0  0x180001000  /usr/lib/libSystem.B.dylib` lines; the note says how to open one.
pub(super) fn images_reply(reply: Reply<Images>) -> Reply<Vec<String>> {
    let Reply { data, notes } = reply;
    let rows = data.images.iter().map(|image| {
        format!(
            "{:>4}  {:#x}  {}",
            image.index,
            image.address,
            image.path.as_str()
        )
    });
    let how = format!(
        "dyld shared cache {}: open one with :unpack NAME",
        data.arch.as_str()
    );
    rows_reply(
        notes.into_iter().chain([how]),
        rows,
        "the cache has no images",
    )
}

/// Unpacks `binary`, or its `image` when it is a dyld cache, into `cache` on a thread of its own and sends the answer as
/// `Msg::Unpacked`; `name` is the binary as the screen calls it. The loop stays free for keys and signals meanwhile.
pub fn spawn(
    kuna: Arc<Kuna>,
    binary: std::path::PathBuf,
    name: String,
    cache: Arc<Cache>,
    image: Option<String>,
    tx: Sender<Msg>,
) -> io::Result<JoinHandle<()>> {
    thread::Builder::new().spawn(move || {
        let answer = guarded(|| unpack_into_cache(&kuna, &binary, &name, &cache, image.as_deref()));
        // ponytail: a closed channel means the loop is gone; nobody is left to tell.
        let _ = tx.send(Msg::Unpacked(answer));
    })
}

/// Has kuna write the unpacked image to a fresh path in the cache, then makes it the finished one.
fn unpack_into_cache(
    kuna: &Kuna,
    binary: &Path,
    name: &str,
    cache: &Cache,
    image: Option<&str>,
) -> Result<Reopen, kuna::Error> {
    let refused = |error: io::Error| kuna::Error::Refused(error.to_string());
    let partial = cache.unpack_partial(image).map_err(refused)?;
    let reply = kuna.unpack(binary, image, &partial)?;
    let path = cache.publish_unpacked(image).map_err(refused)?;
    let what = match image {
        Some(image) => format!("{image} of {name}"),
        None => name.to_string(),
    };
    let packer = reply.data.packer.as_str();
    let size = reply.data.unpacked_size;
    let note = join_notes(
        [format!("unpacked {what} ({packer}, {size} bytes)")]
            .into_iter()
            .chain(reply.notes),
        false,
    );
    Ok(Reopen {
        path,
        note: note.unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kuna::{Images, Reply};

    const LIST: &str = include_str!("../../tests/fixtures/unpack-list.json");

    fn list() -> Images {
        serde_json::from_str(LIST).expect("the recorded list")
    }

    #[test]
    fn lists_one_image_per_line_and_says_how_to_open_one() {
        let reply = images_reply(Reply {
            data: list(),
            notes: None,
        });
        assert_eq!(
            reply.data,
            [
                "   0  0x180001000  /usr/lib/libcaller.dylib",
                "   1  0x180002000  /usr/lib/libcallee.dylib"
            ]
        );
        let note = reply.notes.expect("a note");
        assert!(
            note.contains("arm64e") && note.contains(":unpack NAME"),
            "{note}"
        );
    }

    #[test]
    fn a_cache_without_images_says_so() {
        let mut images = list();
        images.images.clear();
        let reply = images_reply(Reply {
            data: images,
            notes: Some("kuna said".to_string()),
        });
        assert_eq!(reply.data, ["the cache has no images"]);
        assert!(reply.notes.expect("notes").starts_with("kuna said"));
    }
}
