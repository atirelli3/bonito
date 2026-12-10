//! bonito — a terminal UI for the kuna decompiler.

mod app;
mod args;
mod cache;
mod clipboard;
mod files;
mod jumps;
mod keymap;
mod kuna;
mod options;
mod session;
mod ui;
mod view;
mod worker;

use args::Command;
use std::error::Error;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::{env, fs};

/// The exit code for a failure after the command line was read.
const EXIT_FAILURE: u8 = 1;
/// The exit code for a command line that cannot be read.
const EXIT_USAGE: u8 = 2;

fn main() -> ExitCode {
    match args::parse(env::args_os().skip(1)) {
        Ok(Command::Help) => {
            // ponytail: a closed stdout is not worth a message: `bonito --help | head -0` just ends.
            let _ = writeln!(io::stdout(), "{}", args::USAGE);
            ExitCode::SUCCESS
        }
        Ok(Command::Open { binary, kuna }) => match open(binary, kuna) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                // ponytail: `eprintln!` panics on a hung-up terminal (SIGHUP); the exit code already says it failed.
                let _ = writeln!(io::stderr(), "bonito: {error}");
                ExitCode::from(EXIT_FAILURE)
            }
        },
        Err(message) => {
            eprintln!("bonito: {message}\n{}", args::USAGE);
            ExitCode::from(EXIT_USAGE)
        }
    }
}

/// Starts kuna on `binary` and runs the UI until the user quits; kuna is always stopped before this returns.
fn open(binary: PathBuf, explicit_kuna: Option<PathBuf>) -> Result<(), Box<dyn Error>> {
    require_file(&binary)?;
    let kuna = kuna::locate(explicit_kuna.as_deref(), &binary)?;
    require_terminal()?;
    session::run(binary, kuna, explicit_kuna.as_deref())
}

/// `path` must be an existing file; the error shows it escaped, since it is typed by the user.
fn require_file(path: &Path) -> Result<(), String> {
    match fs::metadata(path) {
        Ok(meta) if meta.is_file() => Ok(()),
        Ok(_) => Err(format!("{path:?} is not a file")),
        Err(error) => Err(format!("cannot open {path:?}: {error}")),
    }
}

/// The UI reads the keyboard and draws on the terminal, so both ends must be one.
// ponytail: crossterm falls back to /dev/tty when stdin is not a terminal; without this check a script could
// start the UI on the user's own terminal.
fn require_terminal() -> Result<(), String> {
    match io::stdin().is_terminal() && io::stdout().is_terminal() {
        true => Ok(()),
        false => Err("bonito needs an interactive terminal".to_string()),
    }
}
