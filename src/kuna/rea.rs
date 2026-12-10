//! REA (`rea-agents`): an optional second engine, found on `PATH`, driven through kuna's own provider. A command
//! not in the exact-name allow-list, an empty one, or an argument that starts with `-`, is refused before anything
//! runs.
// ponytail: nothing outside tests calls this yet; the allow goes with #106 (`:rea`).
#![allow(dead_code)]

use super::{Error, Kuna, Limits, Output, Reply, on_path, query_args, run, single_line};
use serde::Deserialize;
use serde_json::Value;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

/// REA's own executable name.
const REA_EXE: &str = "rea";
/// How many characters of a wrapped error are kept.
const ERROR_LIMIT: usize = 300;
/// Commands run on the open binary through kuna: `rea CMD <binary> ARGS.. --provider kuna --json`.
const NATIVE: &[&str] = &[
    "analyze",
    "function",
    "decompile",
    "instructions",
    "search",
    "xrefs",
    "trace",
];
/// Commands with no target: `rea CMD --json` (`doctor` also gets `--provider kuna`).
const GLOBAL: &[&str] = &["providers", "capabilities", "doctor"];

impl Kuna {
    /// Finds `rea` on `PATH` and confirms `--version` looks like one, reusing this session's scratch directory and
    /// stop flag so a cancel during the probe still kills it.
    #[cfg(not(windows))]
    pub fn locate_rea(&self, search_path: Option<&OsStr>) -> Result<PathBuf, Error> {
        let path = on_path(OsStr::new(REA_EXE), search_path).ok_or_else(not_on_path)?;
        let limits = Limits::new(&self.stop, self.scratch.path());
        let output = run(&path, ["--version"], &limits).map_err(reworded)?;
        let version = output.stdout.trim();
        match looks_like_a_version(version) {
            true => Ok(path),
            false => Err(Error::Refused(format!("that is not rea: {version:?}"))),
        }
    }

    #[cfg(windows)]
    pub fn locate_rea(&self, _search_path: Option<&OsStr>) -> Result<PathBuf, Error> {
        Err(windows_refusal())
    }

    /// Runs `rea CMD [ARGS..]` through kuna's provider; `rea` is the path `locate_rea` already found.
    #[cfg(not(windows))]
    pub fn rea(
        &self,
        rea: &Path,
        binary: &Path,
        cmd: &str,
        args: &[&str],
    ) -> Result<Reply<Value>, Error> {
        let rea_args = rea_args(cmd, binary, args)?;
        let env = [("REA_KUNA_COMMAND", self.path.as_os_str())];
        let limits = Limits {
            env: &env,
            ..Limits::new(&self.stop, self.scratch.path())
        };
        rea_reply(run(rea, rea_args, &limits))
    }

    #[cfg(windows)]
    pub fn rea(
        &self,
        _rea: &Path,
        _binary: &Path,
        _cmd: &str,
        _args: &[&str],
    ) -> Result<Reply<Value>, Error> {
        Err(windows_refusal())
    }
}

fn not_on_path() -> Error {
    Error::Refused("rea not found on PATH (npm i -g rea-agents)".to_string())
}

/// `rea --version` prints a bare `X.Y.Z`, with no name to check against; this only rejects output that is not even
/// version-shaped, not a program that happens to print one.
fn looks_like_a_version(text: &str) -> bool {
    text.split('.')
        .next()
        .is_some_and(|major| !major.is_empty() && major.bytes().all(|byte| byte.is_ascii_digit()))
}

#[cfg(windows)]
fn windows_refusal() -> Error {
    Error::Refused("rea needs Linux or macOS (or WSL2)".to_string())
}

/// The arguments for `cmd`, or why bonito refuses to run it at all.
fn rea_args(cmd: &str, binary: &Path, args: &[&str]) -> Result<Vec<OsString>, Error> {
    if let Some(flag) = args.iter().find(|arg| arg.starts_with('-')) {
        return Err(Error::Refused(format!(
            "rea: {flag:?} looks like a flag, not an argument"
        )));
    }
    if NATIVE.contains(&cmd) {
        let mut out = query_args(cmd, binary, args)?;
        out.extend([
            OsString::from("--provider"),
            OsString::from("kuna"),
            OsString::from("--json"),
        ]);
        return Ok(out);
    }
    if GLOBAL.contains(&cmd) {
        let mut out: Vec<OsString> = vec![OsString::from(cmd)];
        out.extend(args.iter().map(OsString::from));
        if cmd == "doctor" {
            out.extend([OsString::from("--provider"), OsString::from("kuna")]);
        }
        out.push(OsString::from("--json"));
        return Ok(out);
    }
    Err(Error::Refused(format!(
        "rea: {cmd:?} is not an allowed command ({})",
        NATIVE
            .iter()
            .chain(GLOBAL)
            .copied()
            .collect::<Vec<_>>()
            .join(" ")
    )))
}

/// What REA's typed error puts on stdout when it exits 1.
#[derive(Deserialize)]
struct ReaError {
    code: String,
    message: String,
    #[serde(default)]
    remediation: Option<ReaRemediation>,
}

#[derive(Deserialize)]
struct ReaRemediation {
    action: String,
}

/// Turns `run`'s result into REA's JSON document, or why it could not be read.
fn rea_reply(result: Result<Output, Error>) -> Result<Reply<Value>, Error> {
    let output = result.map_err(reworded)?;
    let data = serde_json::from_str(&output.stdout).map_err(|source| {
        let notes = output
            .notes
            .as_deref()
            .map(|notes| format!(" ({})", single_line(notes, ERROR_LIMIT)))
            .unwrap_or_default();
        Error::Refused(format!(
            "rea's JSON is not what bonito expects: {}{notes}",
            single_line(&source.to_string(), ERROR_LIMIT)
        ))
    })?;
    Ok(Reply {
        data,
        notes: output.notes,
    })
}

/// A `kuna::Error` worded for kuna, turned into one worded for rea: every variant `run` can return from a rea call.
fn reworded(error: Error) -> Error {
    match error {
        Error::Failed {
            code,
            stderr,
            stdout,
        } => failed_as_rea(code, &stderr, &stdout),
        Error::TimedOut(limit) => Error::Refused(format!(
            "rea did not finish in {} s and was stopped",
            limit.as_secs()
        )),
        Error::TooLarge(limit) => Error::Refused(format!(
            "rea printed more than {} MiB and was stopped",
            limit / (1024 * 1024)
        )),
        Error::BadOutput(source) => Error::Refused(format!(
            "rea wrote output that is not valid UTF-8: {source}"
        )),
        Error::Cancelled => Error::Refused("the rea call was cancelled".to_string()),
        Error::Scratch { dir, source } => Error::Refused(format!(
            "cannot make a private directory for rea in {dir:?}: {source}"
        )),
        Error::Control(source) => Error::Refused(format!("cannot control rea: {source}")),
        Error::Read(source) => Error::Refused(format!("cannot read rea's output: {source}")),
        other => other,
    }
}

/// REA's typed error read off `stdout`, or a plain exit message if `stdout` was not that document. Every field
/// read from `stdout` traces back to the analysed binary, so it is cut to `ERROR_LIMIT` and one line, the same as
/// kuna's own error text.
fn failed_as_rea(code: Option<i32>, stderr: &str, stdout: &str) -> Error {
    if let Ok(error) = serde_json::from_str::<ReaError>(stdout) {
        let code = single_line(&error.code, ERROR_LIMIT);
        let message = single_line(&error.message, ERROR_LIMIT);
        let remediation = error
            .remediation
            .map(|remediation| format!(" ({})", single_line(&remediation.action, ERROR_LIMIT)))
            .unwrap_or_default();
        return Error::Refused(format!("rea: {code}: {message}{remediation}"));
    }
    let unparsed = match stdout.is_empty() {
        true => String::new(),
        false => format!(" ({})", single_line(stdout, ERROR_LIMIT)),
    };
    match code {
        Some(code) => Error::Refused(format!("rea exited with {code}: {stderr}{unparsed}")),
        None => Error::Refused(format!("rea was stopped by a signal: {stderr}{unparsed}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kuna::Scratch;
    use std::io;
    use std::sync::atomic::AtomicBool;
    use std::time::Duration;

    fn fake_kuna() -> Kuna {
        Kuna {
            path: PathBuf::from("/bin/sh"),
            version: "0".to_string(),
            stop: AtomicBool::new(false),
            scratch: Scratch::new().expect("scratch"),
        }
    }

    /// Every command that runs, observes a live device, or launches a tool: the wildcards once proposed for this
    /// allow-list (`agents/memory/kuna.md`, "REA": `inspect-*` / `compare*`) would have let all of these through,
    /// since REA's catalog now has `inspect-adb-device`, `inspect-web-page` and similar live commands.
    const DISALLOWED: &[&str] = &[
        "capture-process",
        "capture-electron-scenario",
        "capture-adb-screen",
        "capture-browser-scenario",
        "capture-native-ui-scenario",
        "debug-with-gdb",
        "debug-with-rizin",
        "instrument-with-frida",
        "execute-rizin-command",
        "cutter-command",
        "observe-web-execution",
        "observe-javascript-runtime",
        "observe-native-ui",
        "observe-native-calls",
        "inspect-adb-device",
        "list-adb-devices",
        "install-adb-package",
        "inspect-web-page",
        "inspect-electron-page",
        "inspect-jeb-client",
        "compare-wasm-interfaces",
        "environment-serve",
        "setup",
        "update",
        "uninstall",
        "mcp",
        "extract-artifact",
        "inspect-yara-matches",
    ];

    #[test]
    fn every_running_or_live_command_is_refused() {
        for cmd in DISALLOWED {
            let result = rea_args(cmd, Path::new("hello.elf"), &[]);
            assert!(
                matches!(result, Err(Error::Refused(_))),
                "{cmd} should be refused: {result:?}"
            );
        }
    }

    #[test]
    fn every_allowed_command_is_not_refused() {
        for cmd in NATIVE.iter().chain(GLOBAL) {
            assert!(
                rea_args(cmd, Path::new("hello.elf"), &[]).is_ok(),
                "{cmd} should be allowed"
            );
        }
    }

    #[test]
    fn an_empty_command_is_refused() {
        assert!(matches!(
            rea_args("", Path::new("hello.elf"), &[]),
            Err(Error::Refused(_))
        ));
    }

    #[test]
    fn an_argument_that_looks_like_a_flag_is_refused() {
        assert!(matches!(
            rea_args(
                "function",
                Path::new("hello.elf"),
                &["--provider", "ghidra"]
            ),
            Err(Error::Refused(_))
        ));
        assert!(matches!(
            rea_args("function", Path::new("hello.elf"), &["-x"]),
            Err(Error::Refused(_))
        ));
    }

    #[test]
    fn a_native_command_runs_on_the_absolute_binary_through_kuna() {
        let args = rea_args("function", Path::new("hello.elf"), &["main"]).expect("allowed");
        let args: Vec<String> = args
            .into_iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert_eq!(args[0], "function");
        assert!(Path::new(&args[1]).is_absolute(), "{args:?}");
        assert_eq!(&args[2..], ["main", "--provider", "kuna", "--json"]);
    }

    #[test]
    fn a_global_command_has_no_binary_argument() {
        let args = rea_args("providers", Path::new("hello.elf"), &[]).expect("allowed");
        assert_eq!(
            args,
            vec![OsString::from("providers"), OsString::from("--json")]
        );
    }

    #[test]
    fn doctor_also_gets_the_kuna_provider() {
        let args = rea_args("doctor", Path::new("hello.elf"), &[]).expect("allowed");
        assert_eq!(
            args,
            vec![
                OsString::from("doctor"),
                OsString::from("--provider"),
                OsString::from("kuna"),
                OsString::from("--json"),
            ]
        );
    }

    #[test]
    fn looks_like_a_version_accepts_a_bare_semver_and_rejects_prose() {
        assert!(looks_like_a_version("7.1.0"));
        assert!(looks_like_a_version("26"));
        assert!(!looks_like_a_version(""));
        assert!(!looks_like_a_version("not a version"));
    }

    #[cfg(unix)]
    #[test]
    fn locate_rea_says_how_to_install_when_nothing_is_on_path() {
        let kuna = fake_kuna();
        let error = kuna
            .locate_rea(Some(OsStr::new("")))
            .expect_err("nothing on path")
            .to_string();
        assert!(error.contains("npm i -g rea-agents"), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn rea_runs_through_kuna_and_reports_a_failure_worded_for_rea() {
        let kuna = fake_kuna();
        let error = kuna
            .rea(
                Path::new("/bin/sh"),
                Path::new("hello.elf"),
                "providers",
                &[],
            )
            .expect_err("sh is not rea")
            .to_string();
        assert!(error.starts_with("rea "), "{error}");
        assert!(!error.contains("kuna"), "{error}");
    }

    #[test]
    fn rea_reply_parses_a_successful_document() {
        let stdout = include_str!("../../tests/fixtures/rea/function-main.json").to_string();
        let reply = rea_reply(Ok(Output {
            stdout,
            notes: None,
        }))
        .expect("parses");
        assert_eq!(reply.data["operation"], "analyze_function");
    }

    #[test]
    fn rea_reply_parses_the_recorded_providers_document_too() {
        let stdout = include_str!("../../tests/fixtures/rea/providers.json").to_string();
        let reply = rea_reply(Ok(Output {
            stdout,
            notes: None,
        }))
        .expect("parses");
        assert!(reply.data["capabilities"].is_array(), "{:?}", reply.data);
    }

    #[test]
    fn rea_reply_turns_a_recorded_failure_into_rea_worded_text() {
        let stdout =
            include_str!("../../tests/fixtures/rea/function-missing-error.json").to_string();
        let error = failed_as_rea(Some(1), "", &stdout).to_string();
        assert!(error.starts_with("rea: invalid_request:"), "{error}");
        assert!(error.contains("Use search_procedures"), "{error}");
    }

    #[test]
    fn a_failure_whose_stdout_is_not_reas_json_keeps_it_as_a_note() {
        let error = failed_as_rea(Some(2), "boom", "not json").to_string();
        assert_eq!(error, "rea exited with 2: boom (not json)");
    }

    #[test]
    fn a_failure_with_no_stderr_or_recognised_stdout_still_says_the_exit() {
        let error = failed_as_rea(Some(2), "", "").to_string();
        assert_eq!(error, "rea exited with 2: ");
    }

    #[test]
    fn every_kuna_worded_error_run_can_return_is_reworded_for_rea() {
        let cases = [
            (Error::Cancelled, "the rea call was cancelled"),
            (
                Error::TimedOut(Duration::from_secs(5)),
                "rea did not finish in 5 s and was stopped",
            ),
            (
                Error::TooLarge(2 * 1024 * 1024),
                "rea printed more than 2 MiB and was stopped",
            ),
        ];
        for (error, expected) in cases {
            assert_eq!(reworded(error).to_string(), expected);
        }
        for error in [
            Error::Scratch {
                dir: PathBuf::from("/tmp/x"),
                source: io::Error::other("nope"),
            },
            Error::Control(io::Error::other("nope")),
            Error::Read(io::Error::other("nope")),
            Error::BadOutput(String::from_utf8(vec![0xff]).unwrap_err()),
        ] {
            let text = reworded(error).to_string();
            assert!(text.contains("rea"), "{text}");
            assert!(!text.contains("kuna"), "{text}");
        }
    }

    #[test]
    fn rea_reply_keeps_stderr_notes_when_the_json_does_not_parse() {
        let output = Output {
            stdout: "not json".to_string(),
            notes: Some("a loader note".to_string()),
        };
        let error = rea_reply(Ok(output)).expect_err("not json").to_string();
        assert!(error.contains("a loader note"), "{error}");
    }
}
