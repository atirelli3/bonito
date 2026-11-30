//! Where an unpacked image of the binary is kept: a file next to the entry, written to a partial name first.
// ponytail: `:unpack` (#95) is the first caller; the allow goes with it.
#![allow(dead_code)]

use super::{Cache, at, clean_name, fnv1a, remove_any};
use std::path::PathBuf;
use std::{fs, io, process};

impl Cache {
    /// Where the unpacked `image` of a dyld cache, or the whole binary when none, is kept: next to the entry.
    pub fn unpacked_path(&self, image: Option<&str>) -> PathBuf {
        let mut name = self.entry.clone().into_os_string();
        match image {
            None => name.push(".unpacked"),
            Some(image) => {
                let hash = fnv1a(image.as_bytes());
                name.push(format!(".{}-{hash:016x}.unpacked", clean_name(image)));
            }
        }
        PathBuf::from(name)
    }

    /// The finished unpacked file, if there is one: a regular file, never a link.
    pub fn unpacked(&self, image: Option<&str>) -> Option<PathBuf> {
        let path = self.unpacked_path(image);
        let meta = fs::symlink_metadata(&path).ok()?;
        meta.is_file().then_some(path)
    }

    /// A path no one has made yet for kuna to write the unpacked file to; what was left there is removed first.
    pub fn unpack_partial(&self, image: Option<&str>) -> io::Result<PathBuf> {
        let partial = self.partial_unpacked(image);
        remove_any(&partial)?;
        Ok(partial)
    }

    /// Makes the file kuna wrote to `unpack_partial` the finished one, if the binary is as it was; else no partial stays.
    pub fn publish_unpacked(&self, image: Option<&str>) -> io::Result<PathBuf> {
        let (partial, done) = (self.partial_unpacked(image), self.unpacked_path(image));
        let published = match fs::symlink_metadata(&partial) {
            Ok(_) if !self.unchanged() => Err(at(
                self.binary(),
                io::Error::other("the binary changed while it was unpacked"),
            )),
            Ok(meta) if meta.is_file() => {
                fs::rename(&partial, &done).map_err(|error| at(&done, error))
            }
            Ok(_) => Err(at(&partial, io::Error::other("not an unpacked file"))),
            Err(error) => Err(at(&partial, error)),
        };
        if published.is_err() {
            let _ = remove_any(&partial);
        }
        published.map(|()| done)
    }

    /// The name kuna writes to while it unpacks, this session's own.
    fn partial_unpacked(&self, image: Option<&str>) -> PathBuf {
        let mut name = self.unpacked_path(image).into_os_string();
        name.push(format!(".partial-{}", process::id()));
        PathBuf::from(name)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Cache, Key};
    use crate::kuna::Scratch;
    use std::fs;
    use std::path::{Path, PathBuf};

    /// A cache under `root/cache` of a real file `root/packed.exe`, which is what `publish_unpacked` checks.
    fn cache(root: &Path) -> Cache {
        let binary = root.join("packed.exe");
        fs::write(&binary, "MZ packed").expect("a binary");
        let key = Key::of(&binary, "1.1005").expect("a key");
        Cache::open_in(&root.join("cache"), key).expect("opens")
    }

    fn write_partial(cache: &Cache, image: Option<&str>, text: &str) -> PathBuf {
        let partial = cache.unpack_partial(image).expect("a fresh path");
        fs::write(&partial, text).expect("kuna writes");
        partial
    }

    #[test]
    fn every_image_has_a_path_of_its_own_next_to_the_entry() {
        let scratch = Scratch::new().expect("a directory");
        let cache = cache(scratch.path());
        let whole = cache.unpacked_path(None);
        let one = cache.unpacked_path(Some("libcaller"));
        let other = cache.unpacked_path(Some("libcallee"));
        let weird = cache.unpacked_path(Some("../../etc/pa ss\u{202e}wd"));
        let root = scratch.path().join("cache");
        assert_eq!(whole.parent(), Some(root.as_path()));
        for path in [&whole, &one, &other, &weird] {
            assert_eq!(path.parent(), Some(root.as_path()), "{path:?}");
            assert!(path.to_string_lossy().ends_with(".unpacked"), "{path:?}");
        }
        let all = [&whole, &one, &other, &weird];
        for (at, a) in all.iter().enumerate() {
            assert!(all[at + 1..].iter().all(|b| a != b), "{all:?}");
        }
        assert_eq!(one, cache.unpacked_path(Some("libcaller")));
    }

    #[test]
    fn a_finished_file_is_found_and_a_partial_one_is_not() {
        let scratch = Scratch::new().expect("a directory");
        let cache = cache(scratch.path());
        assert_eq!(cache.unpacked(None), None);
        let partial = write_partial(&cache, None, "MZ");
        assert_eq!(cache.unpacked(None), None, "not published yet");
        let done = cache.publish_unpacked(None).expect("publishes");
        assert_eq!(cache.unpacked(None), Some(done.clone()));
        assert_eq!(fs::read_to_string(&done).expect("reads"), "MZ");
        assert!(!partial.exists(), "renamed, not copied");
        assert_eq!(cache.unpacked(Some("libcaller")), None, "another image");
    }

    #[test]
    fn a_leftover_at_the_partial_path_is_cleared_before_kuna_writes() {
        let scratch = Scratch::new().expect("a directory");
        let cache = cache(scratch.path());
        let partial = cache.unpack_partial(None).expect("a path");
        fs::write(&partial, "old").expect("a leftover");
        let again = cache.unpack_partial(None).expect("cleared");
        assert_eq!(again, partial);
        assert!(!partial.exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_at_the_partial_path_is_removed_and_its_target_left_alone() {
        let scratch = Scratch::new().expect("a directory");
        let cache = cache(scratch.path());
        let victim = scratch.path().join("victim");
        fs::write(&victim, "mine").expect("a file");
        let partial = cache.unpack_partial(None).expect("a path");
        std::os::unix::fs::symlink(&victim, &partial).expect("a link");
        cache.unpack_partial(None).expect("cleared");
        assert!(fs::symlink_metadata(&partial).is_err(), "the link is gone");
        assert_eq!(fs::read_to_string(&victim).expect("reads"), "mine");
    }

    #[test]
    fn publishing_without_a_file_or_with_a_folder_is_an_error_and_leaves_nothing() {
        let scratch = Scratch::new().expect("a directory");
        let cache = cache(scratch.path());
        assert!(cache.publish_unpacked(None).is_err());
        let partial = cache.unpack_partial(None).expect("a path");
        fs::create_dir(&partial).expect("a folder");
        assert!(cache.publish_unpacked(None).is_err());
        assert!(!partial.exists(), "the failed partial is removed");
        assert_eq!(cache.unpacked(None), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_at_the_finished_path_is_not_served() {
        let scratch = Scratch::new().expect("a directory");
        let cache = cache(scratch.path());
        let elsewhere = scratch.path().join("elsewhere");
        fs::write(&elsewhere, "x").expect("a file");
        std::os::unix::fs::symlink(&elsewhere, cache.unpacked_path(None)).expect("a link");
        assert_eq!(cache.unpacked(None), None);
    }

    #[test]
    fn a_second_publish_replaces_the_first() {
        let scratch = Scratch::new().expect("a directory");
        let cache = cache(scratch.path());
        write_partial(&cache, None, "one");
        cache.publish_unpacked(None).expect("first");
        write_partial(&cache, None, "two");
        let done = cache.publish_unpacked(None).expect("second");
        assert_eq!(fs::read_to_string(done).expect("reads"), "two");
    }

    #[test]
    fn a_binary_that_changed_meanwhile_is_not_published() {
        let scratch = Scratch::new().expect("a directory");
        let cache = cache(scratch.path());
        let partial = write_partial(&cache, None, "unpacked");
        fs::write(
            scratch.path().join("packed.exe"),
            "MZ packed, then replaced",
        )
        .expect("changes");
        let error = cache.publish_unpacked(None).expect_err("refused");
        assert!(error.to_string().contains("changed"), "{error}");
        assert!(!partial.exists() && cache.unpacked(None).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_at_the_partial_path_is_not_published() {
        let scratch = Scratch::new().expect("a directory");
        let cache = cache(scratch.path());
        let elsewhere = scratch.path().join("elsewhere");
        fs::write(&elsewhere, "x").expect("a file");
        let partial = cache.unpack_partial(None).expect("a path");
        std::os::unix::fs::symlink(&elsewhere, &partial).expect("a link");
        assert!(cache.publish_unpacked(None).is_err());
        assert!(cache.unpacked(None).is_none());
        assert_eq!(fs::read_to_string(&elsewhere).expect("reads"), "x");
    }
}
