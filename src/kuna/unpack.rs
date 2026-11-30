//! What `kuna unpack` prints: the packer it recognised, or the images of a dyld shared cache.
// ponytail: `:unpack` (#95) is the first caller; the allow goes with it.
#![allow(dead_code)]

use super::text::Text;
use super::{Error, Kuna, Reply, query_args};
use serde::Deserialize;
use std::ffi::OsString;
use std::fs;
use std::path::Path;

/// What `kuna unpack` wrote.
#[derive(Debug, Deserialize)]
pub struct Unpacked {
    /// `upx`, `neolite`, `pklite`, or `dyld_shared_cache` for one image of a cache.
    pub packer: Text,
    /// The image taken out of a dyld shared cache; kuna says nothing of one for any other file.
    #[serde(default)]
    pub image: Option<Text>,
    pub unpacked_size: u64,
}

/// One image of a dyld shared cache.
#[derive(Debug, Deserialize)]
pub struct Image {
    pub index: u64,
    pub address: u64,
    /// The install name, such as `/usr/lib/libSystem.B.dylib`.
    pub path: Text,
}

/// What `kuna unpack --list` prints: the images of a dyld shared cache.
#[derive(Debug, Deserialize)]
pub struct Images {
    pub arch: Text,
    pub images: Vec<Image>,
}

impl Kuna {
    /// Writes the unpacked `binary` to `output`, or, for a dyld shared cache, its image `image`; `output` must not exist.
    pub fn unpack(
        &self,
        binary: &Path,
        image: Option<&str>,
        output: &Path,
    ) -> Result<Reply<Unpacked>, Error> {
        if !output.is_absolute() {
            return Err(Error::Refused(format!(
                "the unpacked image goes to an absolute path, not {output:?}"
            )));
        }
        // `symlink_metadata`, not `exists`: a dangling link is something too, and kuna would write through it.
        if output.symlink_metadata().is_ok() {
            return Err(Error::Refused(format!("{output:?} already exists")));
        }
        let mut args = query_args("unpack", binary, &[])?;
        if let Some(name) = image {
            if name.is_empty() || name.starts_with('-') {
                return Err(Error::Refused(format!(
                    "{name:?} is not an image name: it is empty or starts with -"
                )));
            }
            args.extend([OsString::from("--image"), OsString::from(name)]);
        }
        args.extend([
            OsString::from("-o"),
            output.as_os_str().to_owned(),
            OsString::from("--json"),
        ]);
        let reply = match self.exec::<Unpacked>(args) {
            Ok(reply) => reply,
            Err(error) => {
                // ponytail: a stopped kuna can leave half a file; the path was free, so it is ours to remove.
                let _ = fs::remove_file(output);
                return Err(error);
            }
        };
        // kuna ignores `--image` on a file that is not a dyld cache and unpacks the whole file: not what was asked.
        if image.is_some() && reply.data.image.is_none() {
            let _ = fs::remove_file(output);
            return Err(Error::Refused(
                "that file is not a dyld shared cache, so there is no image to take out"
                    .to_string(),
            ));
        }
        if let Err(error) = check_size(output, reply.data.unpacked_size) {
            let _ = fs::remove_file(output);
            return Err(error);
        }
        Ok(reply)
    }

    /// The images of the dyld shared cache `binary`.
    pub fn images(&self, binary: &Path) -> Result<Reply<Images>, Error> {
        self.query("unpack", binary, &["--list"])
    }
}

/// Whether the file at `output` has the `said` bytes kuna reported; anything else is a truncated or foreign file.
fn check_size(output: &Path, said: u64) -> Result<(), Error> {
    let found = fs::metadata(output)
        .map_err(|error| Error::Reported(format!("the unpacked file cannot be read: {error}")))?
        .len();
    match found == said {
        true => Ok(()),
        false => Err(Error::Reported(format!(
            "the unpacked file is {found} bytes, kuna said {said}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kuna::parse;

    const UPX: &str = include_str!("../../tests/fixtures/unpack-upx.json");
    const IMAGE: &str = include_str!("../../tests/fixtures/unpack-image.json");
    const LIST: &str = include_str!("../../tests/fixtures/unpack-list.json");

    #[test]
    fn reads_the_recorded_upx_unpack() {
        let unpacked: Unpacked = parse(UPX).expect("parses");
        assert_eq!(unpacked.packer, "upx");
        assert_eq!(unpacked.unpacked_size, 31640);
        assert_eq!(unpacked.image, None);
    }

    #[test]
    fn reads_the_recorded_image_of_a_dyld_cache() {
        let unpacked: Unpacked = parse(IMAGE).expect("parses");
        assert_eq!(unpacked.packer, "dyld_shared_cache");
        assert_eq!(unpacked.unpacked_size, 32958);
        assert_eq!(
            unpacked.image.as_ref().map(|i| i.as_str()),
            Some("libcaller")
        );
    }

    #[test]
    fn reads_the_recorded_image_list() {
        let list: Images = parse(LIST).expect("parses");
        assert_eq!(list.arch, "arm64e");
        let paths: Vec<&str> = list.images.iter().map(|i| i.path.as_str()).collect();
        assert_eq!(
            paths,
            ["/usr/lib/libcaller.dylib", "/usr/lib/libcallee.dylib"]
        );
        assert_eq!(
            (list.images[1].index, list.images[1].address),
            (1, 0x180002000)
        );
    }

    #[test]
    fn a_renamed_key_bonito_relies_on_fails_loudly() {
        for key in ["packer", "unpacked_size"] {
            let text = UPX.replace(&format!("\"{key}\""), "\"renamed\"");
            assert!(parse::<Unpacked>(&text).is_err(), "{key} is required");
        }
        for key in ["images", "path", "address", "index", "arch"] {
            let text = LIST.replace(&format!("\"{key}\""), "\"renamed\"");
            assert!(parse::<Images>(&text).is_err(), "{key} is required");
        }
    }

    #[test]
    fn a_hostile_image_path_is_cleaned() {
        let text = LIST.replace("libcaller", "li\\u001b[2Jb\\u202ec");
        let list: Images = parse(&text).expect("parses");
        assert!(!list.images[0].path.contains(['\u{1b}', '\u{202e}']));
    }

    #[test]
    fn a_file_of_another_size_than_kuna_said_is_an_error_naming_both() {
        let scratch = crate::kuna::Scratch::new().expect("a directory");
        let file = scratch.path().join("out");
        std::fs::write(&file, "abc").expect("writes");
        assert!(check_size(&file, 3).is_ok());
        let message = check_size(&file, 5).expect_err("short").to_string();
        assert!(message.contains('3') && message.contains('5'), "{message}");
        assert!(check_size(&scratch.path().join("none"), 0).is_err());
    }
}
