//! The Raqeebah CLI: a transparent wrapper and a file tailer.
//!
//! Both commands do the same three things — persist an event before trying to
//! send it, sign every request the way `crates/server/src/auth.rs` verifies it,
//! and never let a monitoring failure change what the wrapped work does.

mod buffer;
mod cli;
mod config;
mod credentials;
mod error;
mod event;
mod init;
mod lines;
mod run;
mod sender;
mod signals;
mod signing;
mod transport;
mod watch;

use clap::Parser;
use cli::{Cli, Command, Init};

fn main() -> std::process::ExitCode {
    let code = match dispatch(Cli::parse()) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("raqeebah: {e}");
            e.exit_code()
        }
    };

    // Clamped rather than wrapped. A child's exit code is already 0..=255 on
    // every platform this runs on; a negative or oversized value could only
    // come from a bug here, and it must not silently become 0.
    std::process::ExitCode::from(code.clamp(0, 255) as u8)
}

fn dispatch(cli: Cli) -> error::Result<i32> {
    match cli.command {
        Command::Init(Init::Server(args)) => init::server(args).map(|_| 0),
        Command::Init(Init::Service(args)) => init::service(args).map(|_| 0),
        Command::Run(args) => run::execute(args),
        Command::Watch(args) => watch::execute(args),
    }
}
