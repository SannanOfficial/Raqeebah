use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "raqeebah",
    version,
    about = "Send process output and file changes to a Raqeebah server",
    // The wrapper is transparent: it prints what the child printed and exits
    // with the child's code. Saying so here is the fastest way to convey that
    // it can sit in front of anything.
    after_help = "\
raqeebah run is a transparent prefix. It stays in the foreground, forwards the
command's output to your terminal as well as to Raqeebah, and exits with the
command's own exit code — so it can be put in front of a cron entry, a systemd
ExecStart, or anything else without changing how that thing behaves.

Backgrounding is the caller's business, exactly as with time(1) or nohup(1)."
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Record where the server is, or store a service's credentials
    #[command(subcommand)]
    Init(Init),

    /// Run a command, sending its output to Raqeebah
    Run(Run),

    /// Follow a text file, sending new lines to Raqeebah
    Watch(Watch),
}

#[derive(Subcommand)]
pub enum Init {
    /// Record the Raqeebah server's base URL
    Server(InitServer),

    /// Store the credentials for one registered service
    ///
    /// Register the service in the dashboard first. The dashboard shows the
    /// exact command to run, including the service id; the API key is read
    /// from a prompt so it never enters shell history.
    Service(InitService),
}

#[derive(Parser)]
pub struct InitServer {
    /// Base URL of the Raqeebah server, e.g. https://raqeebah.example.com
    pub url: String,

    /// Store the URL even if the server could not be reached
    #[arg(long)]
    pub force: bool,
}

#[derive(Parser)]
pub struct InitService {
    /// Project name, exactly as registered in the dashboard
    pub project: String,

    /// Process name, exactly as registered in the dashboard
    pub process: String,

    /// The service id shown beside the key in the dashboard
    #[arg(long)]
    pub service_id: Option<uuid::Uuid>,

    /// Read the API key from stdin instead of prompting, for automation
    #[arg(long)]
    pub api_key_stdin: bool,

    /// Keep the names as typed even if the server records them differently
    #[arg(long)]
    pub as_typed: bool,

    /// Replace credentials that are already stored for this pair
    #[arg(long)]
    pub force: bool,
}

#[derive(Parser)]
pub struct Run {
    /// Project name, as configured
    pub project: String,

    /// Process name, as configured
    pub process: String,

    /// The command to run, and its arguments
    ///
    /// `--` is only needed when the command itself starts with a hyphen.
    #[arg(trailing_var_arg = true, allow_hyphen_values = true, required = true)]
    pub command: Vec<String>,

    /// Seconds to keep trying to deliver buffered events after the command exits
    #[arg(long, default_value_t = 10)]
    pub flush_timeout: u64,

    /// Bytes after which a line with no newline is shipped as a fragment
    #[arg(long, default_value_t = crate::lines::MAX_LINE_BYTES)]
    pub max_line_bytes: usize,
}

#[derive(Parser)]
pub struct Watch {
    /// Project name, as configured
    pub project: String,

    /// Process name, as configured
    pub process: String,

    /// The text file to follow
    pub file: std::path::PathBuf,

    /// Send the file's existing contents before following it
    ///
    /// Events are stamped with the time they are read, not the time the line
    /// was written, so replaying history files it under today's date.
    #[arg(long)]
    pub from_start: bool,

    /// Milliseconds between checks for new content
    #[arg(long, default_value_t = 250)]
    pub interval: u64,

    /// Seconds to keep trying to deliver buffered events on shutdown
    #[arg(long, default_value_t = 10)]
    pub flush_timeout: u64,

    /// Bytes after which a line with no newline is shipped as a fragment
    #[arg(long, default_value_t = crate::lines::MAX_LINE_BYTES)]
    pub max_line_bytes: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn the_grammar_is_internally_consistent() {
        Cli::command().debug_assert();
    }

    /// The README's examples have no `--`, and they must keep working. It is
    /// only needed when the command's own first token starts with a hyphen.
    #[test]
    fn a_command_is_accepted_with_or_without_the_separator() {
        let with = Cli::try_parse_from(["raqeebah", "run", "p", "q", "--", "python", "app.py"]);
        let without = Cli::try_parse_from(["raqeebah", "run", "p", "q", "python", "app.py"]);

        for parsed in [with, without] {
            let Command::Run(run) = parsed.unwrap().command else {
                panic!("expected run");
            };
            assert_eq!(run.command, ["python", "app.py"]);
        }
    }

    /// The child's flags belong to the child. Without `allow_hyphen_values`
    /// clap would try to interpret `-v` as its own and refuse.
    #[test]
    fn the_childs_own_flags_are_passed_through_untouched() {
        let Command::Run(run) = Cli::try_parse_from([
            "raqeebah",
            "run",
            "p",
            "q",
            "--",
            "ls",
            "-la",
            "--color=always",
        ])
        .unwrap()
        .command
        else {
            panic!("expected run");
        };
        assert_eq!(run.command, ["ls", "-la", "--color=always"]);
    }

    #[test]
    fn run_without_a_command_is_refused() {
        assert!(Cli::try_parse_from(["raqeebah", "run", "p", "q"]).is_err());
    }

    #[test]
    fn init_service_takes_the_service_id_but_never_the_key() {
        let Command::Init(Init::Service(init)) = Cli::try_parse_from([
            "raqeebah",
            "init",
            "service",
            "acme",
            "api",
            "--service-id",
            "6f1c0b3e-9a2d-4f18-bd77-2c4e1a5b9f30",
        ])
        .unwrap()
        .command
        else {
            panic!("expected init service");
        };
        assert_eq!(init.project, "acme");
        assert!(init.service_id.is_some());

        // A key on the command line would land in shell history and `ps`, so
        // there is deliberately no flag to put it there.
        assert!(
            Cli::try_parse_from([
                "raqeebah",
                "init",
                "service",
                "a",
                "b",
                "--api-key",
                "rqb_x"
            ])
            .is_err()
        );
    }
}
