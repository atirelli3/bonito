//! The view of what a FID database says about a function.

use super::{bounded, join_notes};
use crate::kuna::{self, Fid, Kuna, Reply, single_line};
use crate::options::Options;
use std::path::Path;

/// How many characters of the database's path the view shows.
const PATH_LIMIT: usize = 200;

/// Asks kuna what the database `:fid` set says about the function at `address`.
pub(super) fn fid_lines(
    kuna: &Kuna,
    binary: &Path,
    address: u64,
    options: &Options,
) -> Result<Reply<Vec<String>>, kuna::Error> {
    let Some(database) = options.fid() else {
        return Err(kuna::Error::Refused(
            "no FID database: give one with :fid DB".to_string(),
        ));
    };
    Ok(fid_reply(
        kuna.fid(binary, database, address)?,
        address,
        database,
    ))
}

/// The answer as lines: where it came from, the result in words, then one row per candidate. A name from a hash is
/// a guess: the view says so, and a status bonito does not know claims nothing.
pub(super) fn fid_reply(reply: Reply<Fid>, address: u64, database: &Path) -> Reply<Vec<String>> {
    let Reply { data, notes } = reply;
    let (result, names) = match data.status.as_str() {
        "single_candidate" => ("one candidate".to_string(), true),
        "ambiguous" => ("several candidates".to_string(), true),
        "no_match" => ("no candidate".to_string(), false),
        "unavailable" => {
            let why = data
                .reason
                .as_ref()
                .map_or("no reason given", |why| why.as_str());
            (format!("cannot be identified: {why}"), false)
        }
        other => (
            format!("unknown status {other:?}: no match is claimed"),
            false,
        ),
    };
    let mut lines = vec![
        format!(
            "database {}",
            single_line(&database.to_string_lossy(), PATH_LIMIT)
        ),
        format!(
            "address {address:#x} · {} · {}",
            data.instruction_boundary.as_str(),
            data.entry_source.as_str()
        ),
        format!("result {result}"),
        "a candidate is a guess, not an identification: kuna does not verify a name from its hash"
            .to_string(),
    ];
    if names {
        let evidence = data.specific_hash_evidence.iter();
        lines.extend(
            evidence.map(|evidence| format!("specific hash evidence: {}", evidence.as_str())),
        );
        let expected = usize::from(data.status.as_str() == "single_candidate");
        if (expected == 1 && data.candidates.len() != 1)
            || data.candidates.len() < 2 && expected == 0
        {
            lines.push(format!(
                "kuna listed {} candidates for this status",
                data.candidates.len()
            ));
        }
    }
    let agree = |yes: bool| if yes { "matches" } else { "differs" };
    let rows = data.candidates.iter().filter(|_| names).map(|candidate| {
        format!(
            "  {}  specific hash {} · size {}",
            candidate.name.as_str(),
            agree(candidate.specific_hash_matches),
            agree(candidate.code_unit_size_matches)
        )
    });
    let (rows, cut) = bounded(rows);
    lines.extend(rows);
    Reply {
        data: lines,
        notes: join_notes(notes, cut),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kuna::{Fid, Reply};
    use std::path::Path;

    const HIT: &str = include_str!("../../tests/fixtures/fid-query-hit.json");
    const INSIDE: &str = include_str!("../../tests/fixtures/fid-query-inside.json");
    const UNAVAILABLE: &str = include_str!("../../tests/fixtures/fid-query-unavailable.json");

    fn lines(text: &str) -> Reply<Vec<String>> {
        let fid: Fid = serde_json::from_str(text).expect("the recorded reply");
        fid_reply(
            Reply {
                data: fid,
                notes: None,
            },
            0x401000,
            Path::new("/dbs/audit.fid"),
        )
    }

    fn has(lines: &Reply<Vec<String>>, part: &str) -> bool {
        lines.data.iter().any(|line| line.contains(part))
    }

    #[test]
    fn a_single_candidate_is_said_to_be_a_guess_with_what_agrees() {
        let reply = lines(HIT);
        assert!(has(&reply, "database /dbs/audit.fid"), "{reply:?}");
        assert!(
            has(&reply, "address 0x401000 · instruction_start · discovered"),
            "{reply:?}"
        );
        assert!(has(&reply, "result one candidate"), "{reply:?}");
        assert!(has(&reply, "a guess, not an identification"), "{reply:?}");
        assert!(
            has(&reply, "specific hash evidence: matching_candidate"),
            "{reply:?}"
        );
        let row = reply
            .data
            .iter()
            .find(|line| line.contains("audit_mix"))
            .expect("a row");
        assert!(
            row.contains("specific hash matches") && row.contains("size matches"),
            "{row}"
        );
    }

    #[test]
    fn a_candidate_whose_specific_hash_differs_says_so() {
        let text = HIT.replace(
            "\"specific_hash_matches\": true",
            "\"specific_hash_matches\": false",
        );
        let reply = lines(&text);
        let row = reply
            .data
            .iter()
            .find(|line| line.contains("audit_mix"))
            .expect("a row");
        assert!(row.contains("specific hash differs"), "{row}");
    }

    #[test]
    fn no_match_and_an_unhashable_address_say_what_they_are() {
        let inside = lines(INSIDE);
        assert!(has(&inside, "result no candidate"), "{inside:?}");
        assert!(has(&inside, "inside_instruction"), "{inside:?}");
        let unavailable = lines(UNAVAILABLE);
        assert!(
            has(&unavailable, "result cannot be identified: too_short"),
            "{unavailable:?}"
        );
    }

    #[test]
    fn a_status_bonito_does_not_know_claims_no_match() {
        let reply = lines(&HIT.replace("single_candidate", "certain"));
        assert!(
            has(&reply, "unknown status \"certain\": no match is claimed"),
            "{reply:?}"
        );
        assert!(!has(&reply, "result one candidate"));
        assert!(
            !has(&reply, "specific hash evidence"),
            "an unknown status claims nothing: {reply:?}"
        );
        assert!(
            !reply.data.iter().any(|line| line.starts_with("  ")),
            "no rows: {reply:?}"
        );
    }

    #[test]
    fn several_candidates_are_listed_one_per_line() {
        let two = HIT.replace("\"status\": \"single_candidate\"", "\"status\": \"ambiguous\"").replace(
            "\"candidates\": [",
            "\"candidates\": [{\"name\": \"other\", \"specific_hash_matches\": false, \"code_unit_size_matches\": true},",
        );
        let reply = lines(&two);
        assert!(has(&reply, "result several candidates"), "{reply:?}");
        assert_eq!(
            reply.data.iter().filter(|l| l.starts_with("  ")).count(),
            2,
            "{reply:?}"
        );
    }

    #[test]
    fn a_status_that_disagrees_with_the_number_of_candidates_says_so() {
        let none = HIT.replace("\"candidates\": [", "\"candidates\": [], \"unused\": [");
        let reply = lines(&none);
        assert!(
            has(&reply, "kuna listed 0 candidates for this status"),
            "{reply:?}"
        );
        let agreeing = lines(HIT);
        assert!(!has(&agreeing, "kuna listed"), "{agreeing:?}");
    }

    #[test]
    fn a_hostile_database_path_is_cleaned() {
        let fid: Fid = serde_json::from_str(HIT).expect("parses");
        let path = Path::new("/d/\u{1b}[2Jx\u{202e}.fid");
        let reply = fid_reply(
            Reply {
                data: fid,
                notes: None,
            },
            0,
            path,
        );
        assert!(
            !reply.data[0].contains(['\u{1b}', '\u{202e}']),
            "{}",
            reply.data[0]
        );
    }
}
