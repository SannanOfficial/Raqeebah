use crate::cli::{InitServer, InitService};
use crate::config::{self, Server};
use crate::credentials::{ServiceCredentials, validate_key_shape};
use crate::error::{CliError, Result};
use chrono::Utc;
use raqeebah_core::transport::{Credential, Transport};
use serde::Deserialize;
use std::io::{BufRead, IsTerminal, Write};
use uuid::Uuid;

const WHOAMI_PATH: &str = "/services/whoami";

/// An endpoint that requires a dashboard session. A Raqeebah server answers it
/// with `401 unauthenticated`, which is a far more specific fingerprint than a
/// mere "something responded".
const PROBE_PATH: &str = "/runs";

#[derive(Deserialize)]
struct Whoami {
    project_name: String,
    process_name: String,
}

pub fn server(args: InitServer) -> Result<()> {
    let url = normalise_url(&args.url)?;

    warn_if_plaintext(&url);

    match Transport::new(&url).probe(PROBE_PATH) {
        Ok(e) if e.code == "unauthenticated" => {}
        Ok(e) => {
            // Something answered, but not the way a Raqeebah server does. Worth
            // saying out loud — the usual cause is a proxy or a wrong port.
            eprintln!(
                "raqeebah: {url}{PROBE_PATH} answered '{}' rather than asking for a session. \
                 Check that this is the Raqeebah server's address.",
                e.code
            );
            if !args.force {
                return Err(CliError::Config(
                    "nothing was written. Pass --force to record this URL anyway.".into(),
                ));
            }
        }
        Err(e) => {
            eprintln!("raqeebah: could not reach {url} ({e}).");
            if !args.force {
                return Err(CliError::Config(
                    "nothing was written. Pass --force to record this URL anyway — \
                     the server may simply not be running yet."
                        .into(),
                ));
            }
        }
    }

    let mut config = config::load()?;
    config.server = Some(Server { url: url.clone() });
    config::save(&config)?;

    println!("Server recorded: {url}");
    println!("Next: register a service in the dashboard, then run the");
    println!("`raqeebah init service …` command it shows you.");
    Ok(())
}

pub fn service(args: InitService) -> Result<()> {
    let mut config = config::load()?;
    let url = config.server_url()?.to_string();

    if config
        .credentials(&args.project, &args.process)
        .is_ok_and(|_| !args.force)
    {
        return Err(CliError::AlreadyConfigured {
            project: args.project.clone(),
            process: args.process.clone(),
        });
    }

    let service_id = resolve_service_id(args.service_id)?;
    let api_key = read_api_key(&args)?;
    validate_key_shape(&api_key)?;

    // Ask the server what it calls this service before anything is written.
    // Events carry no project or process name, so a typo here would be
    // invisible for the lifetime of the service.
    let credential = Credential {
        service_id,
        hmac_key: raqeebah_core::signing::hmac_key(&api_key),
    };

    let whoami: Whoami = Transport::new(&url).post_signed(WHOAMI_PATH, &credential, b"{}")?;

    check_names(&args, &whoami)?;

    config.set_credentials(
        &args.project,
        &args.process,
        ServiceCredentials {
            service_id,
            api_key,
            registered_at: Utc::now(),
        },
    );
    config::save(&config)?;

    println!(
        "Stored credentials for {} / {}.",
        args.project, args.process
    );
    println!(
        "Try it:\n    raqeebah run {} {} -- echo hello",
        args.project, args.process
    );
    Ok(())
}

/// Compares the names the user typed against the server's own record.
fn check_names(args: &InitService, whoami: &Whoami) -> Result<()> {
    if whoami.project_name == args.project && whoami.process_name == args.process {
        return Ok(());
    }

    if args.as_typed {
        eprintln!(
            "raqeebah: keeping '{} / {}' as typed; the server records this service as '{} / {}'.",
            args.project, args.process, whoami.project_name, whoami.process_name
        );
        return Ok(());
    }

    Err(CliError::Config(format!(
        "the server knows this service as '{} / {}', but you wrote '{} / {}'.\n\n\
         These names are how you will find this service in the dashboard, so a mismatch \
         here is permanent confusion later. Either re-run with the server's names:\n\n    \
         raqeebah init service {} {} --service-id {}\n\n\
         or pass --as-typed to keep yours.",
        whoami.project_name,
        whoami.process_name,
        args.project,
        args.process,
        shell_quote(&whoami.project_name),
        shell_quote(&whoami.process_name),
        args.service_id.map(|id| id.to_string()).unwrap_or_default(),
    )))
}

/// Quotes a name for the copyable command, since project names may contain
/// spaces. Single quotes, with the usual escape for an embedded one.
fn shell_quote(s: &str) -> String {
    if !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || "-_.".contains(c)) {
        return s.to_string();
    }
    format!("'{}'", s.replace('\'', r"'\''"))
}

fn resolve_service_id(provided: Option<Uuid>) -> Result<Uuid> {
    if let Some(id) = provided {
        return Ok(id);
    }

    if !std::io::stdin().is_terminal() {
        return Err(CliError::Usage(
            "--service-id is required. The dashboard shows it beside the API key, \
             on the same command it offers to copy."
                .into(),
        ));
    }

    // Prompted visibly. The service id is not a secret: it travels in cleartext
    // in every request header and the dashboard lists it in a table.
    print!("Service id: ");
    std::io::stdout().flush()?;

    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line)?;

    Uuid::parse_str(line.trim())
        .map_err(|_| CliError::Usage("that is not a valid service id.".into()))
}

/// Reads the API key without echoing it.
///
/// A key typed into a visible prompt lands in terminal scrollback, and on a
/// shared screen somewhere worse. `--api-key-stdin` covers automation, where
/// there is no terminal to hide it from.
fn read_api_key(args: &InitService) -> Result<String> {
    if args.api_key_stdin {
        let mut key = String::new();
        std::io::stdin().lock().read_line(&mut key)?;
        return Ok(key.trim_end_matches(['\n', '\r']).to_string());
    }

    if !std::io::stdin().is_terminal() {
        return Err(CliError::Usage(
            "no terminal to prompt on. Pipe the key in with --api-key-stdin.".into(),
        ));
    }

    rpassword::prompt_password(format!("API key for {} / {}: ", args.project, args.process))
        .map_err(CliError::Io)
}

/// Normalises a server URL, refusing shapes that would silently misroute.
fn normalise_url(raw: &str) -> Result<String> {
    let url = raw.trim().trim_end_matches('/');

    if url.is_empty() {
        return Err(CliError::Usage("the server URL is empty.".into()));
    }

    let Some((scheme, rest)) = url.split_once("://") else {
        return Err(CliError::Usage(format!(
            "'{url}' has no scheme. Write it in full, e.g. https://{url}"
        )));
    };

    if scheme != "http" && scheme != "https" {
        return Err(CliError::Usage(format!(
            "'{scheme}' is not a scheme this can use — http or https."
        )));
    }

    // The routes sit at the root: /events, /services/whoami. A base URL with a
    // path would produce /prefix/events, which is nowhere.
    if rest.contains('/') {
        return Err(CliError::Usage(format!(
            "'{url}' has a path. Raqeebah's routes are at the root, \
             so the URL should be just the scheme, host and port."
        )));
    }

    if rest.is_empty() {
        return Err(CliError::Usage("the server URL has no host.".into()));
    }

    Ok(url.to_string())
}

/// Says the one true thing about plain HTTP here.
///
/// The signature protects integrity and authenticity over any transport, so
/// this is not "insecure" in the usual sense — but the log contents themselves
/// travel in clear. The server binds without TLS, so this is the common case
/// and worth stating rather than implying.
fn warn_if_plaintext(url: &str) {
    let Some(rest) = url.strip_prefix("http://") else {
        return;
    };

    let host = rest.split(':').next().unwrap_or("");
    let loopback = host == "localhost" || host == "127.0.0.1" || host == "[::1]";

    if !loopback {
        eprintln!(
            "raqeebah: {url} is plain HTTP. The HMAC signature still proves who sent each \
             event and that it was not altered, but the log contents travel in clear text. \
             Put the server behind TLS if that matters here."
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_well_formed_url_is_kept_and_its_trailing_slash_dropped() {
        assert_eq!(
            normalise_url("https://raqeebah.example.com/").unwrap(),
            "https://raqeebah.example.com"
        );
        assert_eq!(
            normalise_url("  http://127.0.0.1:3000  ").unwrap(),
            "http://127.0.0.1:3000"
        );
    }

    /// A path would produce `/prefix/events`, which no route serves — and the
    /// failure would only show up on the first real event, long after setup.
    #[test]
    fn a_url_with_a_path_is_refused() {
        assert!(normalise_url("https://example.com/api").is_err());
        assert!(normalise_url("https://example.com/api/").is_err());
    }

    #[test]
    fn a_url_without_a_usable_scheme_is_refused() {
        assert!(normalise_url("raqeebah.example.com").is_err());
        assert!(normalise_url("ftp://example.com").is_err());
        assert!(normalise_url("https://").is_err());
        assert!(normalise_url("").is_err());
    }

    #[test]
    fn names_that_match_the_server_pass_and_a_mismatch_explains_itself() {
        let args = InitService {
            project: "acme-biling".into(),
            process: "nightly".into(),
            service_id: Some(Uuid::nil()),
            api_key_stdin: false,
            as_typed: false,
            force: false,
        };
        let server = Whoami {
            project_name: "acme-billing".into(),
            process_name: "nightly".into(),
        };

        let err = check_names(&args, &server).unwrap_err().to_string();
        assert!(err.contains("acme-billing"));
        assert!(err.contains("--as-typed"));
        assert!(err.contains("raqeebah init service acme-billing nightly"));

        let matching = Whoami {
            project_name: "acme-biling".into(),
            process_name: "nightly".into(),
        };
        assert!(check_names(&args, &matching).is_ok());
    }

    #[test]
    fn as_typed_accepts_a_mismatch() {
        let args = InitService {
            project: "mine".into(),
            process: "p".into(),
            service_id: Some(Uuid::nil()),
            api_key_stdin: false,
            as_typed: true,
            force: false,
        };
        let server = Whoami {
            project_name: "theirs".into(),
            process_name: "p".into(),
        };
        assert!(check_names(&args, &server).is_ok());
    }

    /// Project names come from the dashboard and may contain spaces, so the
    /// command the error suggests has to be pasteable as-is.
    #[test]
    fn suggested_commands_quote_names_that_need_it() {
        assert_eq!(shell_quote("acme-billing"), "acme-billing");
        assert_eq!(shell_quote("acme billing"), "'acme billing'");
        assert_eq!(shell_quote("it's"), r"'it'\''s'");
    }
}
