//! What `kuna fid query` prints: the names a function-identification database has for the function at an address.

use super::text::Text;
use super::{Error, Kuna, Reply, hex, query_args};
use serde::Deserialize;
use std::ffi::OsString;
use std::fs;
use std::path::Path;

/// The most bytes of a database bonito hands to kuna, which reads it whole into memory.
const DATABASE_LIMIT: u64 = 256 * 1024 * 1024;

/// One name the database has for the function's hash.
#[derive(Debug, Deserialize)]
pub struct Candidate {
    pub name: Text,
    pub specific_hash_matches: bool,
    pub code_unit_size_matches: bool,
}

/// What `kuna fid query` says of one address. A candidate is a guess: kuna says `identity_verified` is always false.
#[derive(Debug, Deserialize)]
pub struct Fid {
    /// `single_candidate`, `ambiguous`, `no_match` or `unavailable`.
    pub status: Text,
    /// `instruction_start`, `inside_instruction`, `undecoded` or `non_executable`.
    pub instruction_boundary: Text,
    /// `discovered`, or `user_supplied` when the query added the address.
    pub entry_source: Text,
    pub candidates: Vec<Candidate>,
    /// `matching_candidate`, `no_candidate_matches` or `no_candidates`, on a hit or a miss.
    #[serde(default)]
    pub specific_hash_evidence: Option<Text>,
    /// Why the address could not be hashed, when `status` is `unavailable`.
    #[serde(default)]
    pub reason: Option<Text>,
}

impl Kuna {
    /// The names the FID database `database` has for the function at `address` of `binary`, without renaming anything.
    pub fn fid(&self, binary: &Path, database: &Path, address: u64) -> Result<Reply<Fid>, Error> {
        check_database(database)?;
        let mut args = query_args("fid", binary, &[])?;
        args.insert(1, OsString::from("query"));
        args.extend([
            OsString::from("--db"),
            database.as_os_str().to_owned(),
            OsString::from("--addr"),
            OsString::from(hex(address)),
            OsString::from("--json"),
        ]);
        self.exec(args)
    }
}

/// Whether `path` starts with two separators, either kind in any mix: Windows reads that as a network share.
// ponytail: a mapped drive letter or a mounted share (`/mnt/smb`) looks like any other path and is not caught.
// Nor is a file swapped for a FIFO or a huge file between this check and kuna's open: kuna takes a path, not a handle.
fn names_a_network_location(path: &str) -> bool {
    let mut start = path.chars();
    matches!(
        (start.next(), start.next()),
        (Some('/' | '\\'), Some('/' | '\\'))
    )
}

/// Refuses `database` unless it is an absolute path to a regular file bonito may hand to kuna.
pub fn check_database(database: &Path) -> Result<(), Error> {
    check_database_within(database, DATABASE_LIMIT)
}

/// `check_database` with the most bytes a database may have.
fn check_database_within(database: &Path, limit: u64) -> Result<(), Error> {
    let refused = |why: String| Error::Refused(format!("database {database:?}: {why}"));
    if !database.is_absolute() || names_a_network_location(&database.to_string_lossy()) {
        return Err(refused(
            "not an absolute path, or a network location".to_string(),
        ));
    }
    let meta =
        fs::metadata(database).map_err(|error| refused(format!("cannot read it: {error}")))?;
    if !meta.is_file() {
        return Err(refused("not a file".to_string()));
    }
    match meta.len() > limit {
        true => Err(refused(format!(
            "too big: {} bytes, at most {limit}",
            meta.len()
        ))),
        false => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kuna::parse;

    const HIT: &str = include_str!("../../tests/fixtures/fid-query-hit.json");
    const INSIDE: &str = include_str!("../../tests/fixtures/fid-query-inside.json");
    const UNAVAILABLE: &str = include_str!("../../tests/fixtures/fid-query-unavailable.json");

    #[test]
    fn reads_the_recorded_single_candidate() {
        let fid: Fid = parse(HIT).expect("parses");
        assert_eq!(fid.status, "single_candidate");
        assert_eq!(
            (fid.instruction_boundary.as_str(), fid.entry_source.as_str()),
            ("instruction_start", "discovered")
        );
        assert_eq!(
            fid.specific_hash_evidence.as_ref().map(|e| e.as_str()),
            Some("matching_candidate")
        );
        assert_eq!(fid.reason, None);
        let [candidate] = fid.candidates.as_slice() else {
            panic!("one candidate: {:?}", fid.candidates);
        };
        assert_eq!(candidate.name, "audit_mix");
        assert!(candidate.specific_hash_matches && candidate.code_unit_size_matches);
    }

    #[test]
    fn reads_an_address_inside_an_instruction_and_one_that_cannot_be_hashed() {
        let inside: Fid = parse(INSIDE).expect("parses");
        assert_eq!(
            (inside.status.as_str(), inside.instruction_boundary.as_str()),
            ("no_match", "inside_instruction")
        );
        assert!(inside.candidates.is_empty());
        let unavailable: Fid = parse(UNAVAILABLE).expect("parses");
        assert_eq!(unavailable.status, "unavailable");
        assert_eq!(
            unavailable.reason.as_ref().map(|r| r.as_str()),
            Some("too_short")
        );
    }

    #[test]
    fn a_renamed_key_bonito_relies_on_fails_loudly() {
        for key in [
            "status",
            "instruction_boundary",
            "entry_source",
            "candidates",
        ] {
            let text = HIT.replace(&format!("\"{key}\""), "\"renamed\"");
            assert!(parse::<Fid>(&text).is_err(), "{key} is required");
        }
        for key in ["name", "specific_hash_matches", "code_unit_size_matches"] {
            let text = HIT.replace(&format!("\"{key}\""), "\"renamed\"");
            assert!(parse::<Fid>(&text).is_err(), "{key} is required");
        }
    }

    #[test]
    fn hostile_names_and_reasons_are_cleaned() {
        let text = HIT.replace("audit_mix", "au\\u001b[2Jdit\\u202e");
        let fid: Fid = parse(&text).expect("parses");
        assert!(!fid.candidates[0].name.contains(['\u{1b}', '\u{202e}']));
        let text = UNAVAILABLE.replace("too_short", "x\\u001b[2Jy");
        let fid: Fid = parse(&text).expect("parses");
        assert!(!fid.reason.expect("a reason").contains('\u{1b}'));
    }

    #[test]
    fn every_way_to_start_a_path_with_two_separators_is_a_network_location() {
        for path in [
            "//srv/share/a.fid",
            r"\\srv\share\a.fid",
            r"/\srv\a.fid",
            r"\/srv/a.fid",
        ] {
            assert!(names_a_network_location(path), "{path}");
        }
        for path in ["/tmp/a.fid", r"C:\dbs\a.fid", "/", "a"] {
            assert!(!names_a_network_location(path), "{path}");
        }
    }

    #[test]
    fn only_a_regular_file_within_the_limit_is_a_database() {
        let scratch = crate::kuna::Scratch::new().expect("a directory");
        let file = scratch.path().join("a.fid");
        std::fs::write(&file, "twelve bytes").expect("writes");
        assert!(check_database_within(&file, 12).is_ok());
        let too_big = check_database_within(&file, 11)
            .expect_err("over the limit")
            .to_string();
        assert!(too_big.contains("too big"), "{too_big}");
        let folder = check_database_within(scratch.path(), 1 << 20)
            .expect_err("a folder")
            .to_string();
        assert!(folder.contains("not a file"), "{folder}");
        let missing =
            check_database_within(&scratch.path().join("none"), 1 << 20).expect_err("missing");
        assert!(missing.to_string().contains("cannot read"), "{missing}");
        assert!(
            check_database_within(Path::new("a.fid"), 1 << 20).is_err(),
            "relative"
        );
    }
}
