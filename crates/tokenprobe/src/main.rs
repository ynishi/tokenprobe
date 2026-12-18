//! The `tokenprobe` command: parses arguments, calls the library,
//! prints the result. It is built only with the `cli` feature (on by default).
//!
//! The argument parser's definition (clap's derive types in `cli::args`) is the
//! only description of the commands: help, the command list and validation come
//! from it, not from a second hand-kept table. Structured input is read from a
//! file argument, not pasted into the command line; the one exception is `hook`,
//! which Claude Code calls with its input on standard input and which has no
//! file to be given.
//!
//! `main` is the only place that touches the process: it reads the environment
//! variables once ([`read_environment`]), prints what [`cli::run`] returns on
//! standard output (nothing, when the text is empty) and its notices on standard
//! error, prints an error on standard error, and returns the exit code. What the
//! modules under `cli` may do instead of that is stated in the module doc of
//! `cli` (`src/cli/mod.rs`).
//!
//! ```text
//! argv ──clap──> Args ─┐
//! environment ─────────┴─> cli::run ──> Finished: text for stdout ──> its exit code (0 or 1)
//!    │                         │            └─ notices ──> stderr, a line each
//!    │                         │  └───> CliError ──> stderr ──> exit 2
//!    │                         ├─ announce (listen's first line) ──> stdout, flushed
//!    │                         ├─ out (export's lines) ──> buffered writer of stdout
//!    │                         └─ input (hook's input) <── stdin
//!    └─ a usage error of `hook`: drain stdin ──> one line on stderr ──> exit 0
//! ```
//!
//! What is printed where, and what each exit code promises, is the "Output"
//! and "Exit codes" parts of the "Command line" section of the crate doc in
//! `src/lib.rs`; the commands and their output are described there too.

mod cli;

use std::io::{BufWriter, Write};
use std::process::ExitCode;

use clap::Parser;

use cli::{
    Args, CliError, EXIT_COULD_NOT, Environment, Platform, drain, is_hook_usage_error, usage_notice,
};

fn main() -> ExitCode {
    let args = match Args::try_parse() {
        Ok(args) => args,
        Err(error) => {
            // The usage error of `hook` is not the parser's text with code 2: a
            // hook that exits with 2 stops the tool call it hooks. It is one
            // line, and the code is 0 whether or not the line could be written.
            if error.use_stderr() && is_hook_usage_error(std::env::args_os()) {
                drain(&mut std::io::stdin().lock());
                say(&usage_notice(&error));
                return ExitCode::SUCCESS;
            }
            // Help and version go to standard output and succeed; a usage error
            // goes to standard error with code 2.
            let code = if error.use_stderr() {
                ExitCode::from(EXIT_COULD_NOT)
            } else {
                ExitCode::SUCCESS
            };
            return match error.print() {
                Ok(()) => code,
                Err(_) => ExitCode::from(EXIT_COULD_NOT),
            };
        }
    };
    // The writer of standard output for `export` (see the rules in `cli`).
    let mut out = BufWriter::new(std::io::stdout());
    match cli::run(
        &args,
        &read_environment(),
        Platform::current(),
        &mut |text| print(text.to_owned()),
        &mut out,
        &mut std::io::stdin().lock(),
    )
    .and_then(|finished| {
        print(finished.text)?;
        for notice in &finished.notices {
            say(notice);
        }
        Ok(finished.code)
    }) {
        Ok(code) => ExitCode::from(code),
        Err(error) => fail(&error),
    }
}

/// Reads the environment variables that decide the ledger's location, and the
/// path of the running executable, which `setup --print` writes the hook command
/// with. This is the only place the program reads the environment.
fn read_environment() -> Environment {
    Environment {
        tokenprobe_ledger: std::env::var_os("TOKENPROBE_LEDGER"),
        xdg_data_home: std::env::var_os("XDG_DATA_HOME"),
        home: std::env::var_os("HOME"),
        appdata: std::env::var_os("APPDATA"),
        tokenprobe_work: std::env::var_os(tokenprobe::infra::ledger::WORK_VARIABLE),
        session_id: std::env::var_os(tokenprobe::infra::ledger::SESSION_VARIABLE),
        working_dir: std::env::current_dir().ok(),
        // A path that cannot be told, or made absolute, is none: `setup` says
        // so and writes the bare name.
        executable: std::env::current_exe()
            .and_then(|path| path.canonicalize())
            .ok(),
    }
}

/// Writes the output to standard output. An empty text is not written: a command
/// that has nothing to print (`hook`) leaves standard output untouched, and a
/// closed standard output does not fail it.
fn print(text: String) -> Result<(), CliError> {
    if text.is_empty() {
        return Ok(());
    }
    let mut stdout = std::io::stdout().lock();
    stdout
        .write_all(text.as_bytes())
        .and_then(|()| stdout.flush())
        .map_err(CliError::Write)
}

/// Prints a notice as one line on standard error. It is not an error and changes
/// no exit code; when standard error cannot be written there is nowhere left to
/// say so.
fn say(notice: &str) {
    match writeln!(std::io::stderr(), "tokenprobe: notice: {notice}") {
        Ok(()) | Err(_) => {}
    }
}

/// Prints the error as one line on standard error and returns its exit code.
fn fail(error: &CliError) -> ExitCode {
    // When standard error cannot be written there is nowhere left to say so;
    // the exit code is the same.
    match writeln!(std::io::stderr(), "tokenprobe: {}", error.line()) {
        Ok(()) | Err(_) => ExitCode::from(EXIT_COULD_NOT),
    }
}
