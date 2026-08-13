use crate::credentials::ServiceCredentials;
use crate::error::{CliError, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Bumped only when the shape changes incompatibly. Present from the first
/// write so a future version can migrate a file rather than mis-parse it.
const CURRENT_VERSION: u32 = 1;

const ENV_CONFIG: &str = "RAQEEBAH_CONFIG";
const ENV_DATA_DIR: &str = "RAQEEBAH_DATA_DIR";

#[derive(Serialize, Deserialize)]
pub struct Config {
    pub version: u32,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub server: Option<Server>,

    /// Keyed project → process → credentials.
    ///
    /// Nested maps rather than an array of tables, so a duplicate
    /// `(project, process)` is a *parse error* instead of a silent last-wins.
    /// This file decides which credential signs an entry in an append-only
    /// audit chain; a duplicate in it must be loud.
    #[serde(default)]
    pub services: BTreeMap<String, BTreeMap<String, ServiceCredentials>>,
}

#[derive(Serialize, Deserialize)]
pub struct Server {
    pub url: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            version: CURRENT_VERSION,
            server: None,
            services: BTreeMap::new(),
        }
    }
}

impl Config {
    pub fn server_url(&self) -> Result<&str> {
        self.server
            .as_ref()
            .map(|s| s.url.as_str())
            .ok_or(CliError::NoServer)
    }

    pub fn credentials(&self, project: &str, process: &str) -> Result<&ServiceCredentials> {
        self.services
            .get(project)
            .and_then(|p| p.get(process))
            .ok_or_else(|| CliError::NotConfigured {
                project: project.to_string(),
                process: process.to_string(),
                configured: self.pairs(),
                path: config_path().unwrap_or_else(|_| PathBuf::from("the config file")),
            })
    }

    pub fn pairs(&self) -> Vec<(String, String)> {
        self.services
            .iter()
            .flat_map(|(project, processes)| {
                processes
                    .keys()
                    .map(move |process| (project.clone(), process.clone()))
            })
            .collect()
    }

    pub fn set_credentials(
        &mut self,
        project: &str,
        process: &str,
        credentials: ServiceCredentials,
    ) {
        self.services
            .entry(project.to_string())
            .or_default()
            .insert(process.to_string(), credentials);
    }
}

pub fn config_path() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os(ENV_CONFIG) {
        return Ok(PathBuf::from(path));
    }
    Ok(project_dirs()?.config_dir().join("config.toml"))
}

/// Where the durable buffer lives.
///
/// On Windows this resolves under `%LOCALAPPDATA%`, never `%APPDATA%`: a
/// roaming profile must not try to synchronise a live SQLite database and its
/// `-wal` / `-shm` sidecars across machines.
///
/// On macOS `directories` returns the same directory for config and data. The
/// separation still holds because the buffer sits in its own subdirectory.
pub fn buffer_dir() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os(ENV_DATA_DIR) {
        return Ok(PathBuf::from(path).join("buffer"));
    }
    Ok(project_dirs()?.data_local_dir().join("buffer"))
}

fn project_dirs() -> Result<ProjectDirs> {
    ProjectDirs::from("com", "Raqeebah", "raqeebah").ok_or_else(|| {
        CliError::Config(format!(
            "could not determine a configuration directory for this platform. \
             Set {ENV_CONFIG} to a path to use instead."
        ))
    })
}

/// Reads the config, returning an empty one if the file does not exist.
///
/// A missing file is not an error here — the commands that need something from
/// it raise their own errors naming what is missing and how to supply it, and
/// those messages are far more useful than "no such file".
pub fn load() -> Result<Config> {
    let path = config_path()?;

    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Config::default()),
        Err(e) => {
            return Err(CliError::Config(format!(
                "could not read {}: {e}",
                path.display()
            )));
        }
    };

    warn_if_readable_by_others(&path);

    let config: Config = toml::from_str(&text).map_err(|e| {
        CliError::Config(format!(
            "{} is not valid Raqeebah configuration: {e}",
            path.display()
        ))
    })?;

    if config.version > CURRENT_VERSION {
        return Err(CliError::Config(format!(
            "{} was written by a newer version of Raqeebah (format {}). Upgrade the CLI.",
            path.display(),
            config.version
        )));
    }

    Ok(config)
}

/// Writes the config so that it is never observable at the wrong permissions.
///
/// The file is created with mode 0600 *before* anything is written to it, then
/// renamed into place. Writing first and chmod-ing afterwards leaves a window
/// at the process umask where the API key is world-readable, and a crash
/// mid-write would leave a truncated config where a working one used to be.
pub fn save(config: &Config) -> Result<()> {
    let path = config_path()?;

    let dir = path
        .parent()
        .ok_or_else(|| CliError::Config(format!("{} has no parent directory", path.display())))?;
    std::fs::create_dir_all(dir)?;
    restrict_dir(dir);

    let text = toml::to_string(config)
        .map_err(|e| CliError::Config(format!("could not serialize configuration: {e}")))?;

    let temp = path.with_extension(format!("toml.tmp.{}", std::process::id()));

    // create_new so a stale temp file from a crashed run is never silently
    // reused, and so two concurrent writers cannot interleave.
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    set_mode(&mut options);

    let mut file = options
        .open(&temp)
        .map_err(|e| CliError::Config(format!("could not create {}: {e}", temp.display())))?;

    let written = file
        .write_all(text.as_bytes())
        .and_then(|_| file.sync_all());

    if let Err(e) = written {
        let _ = std::fs::remove_file(&temp);
        return Err(CliError::Config(format!(
            "could not write {}: {e}",
            temp.display()
        )));
    }
    drop(file);

    std::fs::rename(&temp, &path).map_err(|e| {
        let _ = std::fs::remove_file(&temp);
        CliError::Config(format!("could not replace {}: {e}", path.display()))
    })?;

    announce_permissions(&path);
    Ok(())
}

#[cfg(unix)]
fn set_mode(options: &mut std::fs::OpenOptions) {
    use std::os::unix::fs::OpenOptionsExt;
    options.mode(0o600);
}

#[cfg(not(unix))]
fn set_mode(_options: &mut std::fs::OpenOptions) {}

#[cfg(unix)]
fn restrict_dir(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
}

#[cfg(not(unix))]
fn restrict_dir(_dir: &Path) {}

#[cfg(unix)]
fn announce_permissions(_path: &Path) {}

/// Windows has no mode bits to set, so the file inherits the profile's ACL.
/// That is usually adequate and occasionally is not, and the difference is
/// invisible — so say it once rather than imply a protection that was not
/// applied.
#[cfg(not(unix))]
fn announce_permissions(path: &Path) {
    eprintln!(
        "raqeebah: {} holds an API key and inherits this account's file permissions. \
         Restrict it if this machine has other users.",
        path.display()
    );
}

#[cfg(unix)]
fn warn_if_readable_by_others(path: &Path) {
    use std::os::unix::fs::PermissionsExt;

    let Ok(metadata) = std::fs::metadata(path) else {
        return;
    };

    let mode = metadata.permissions().mode() & 0o077;
    if mode != 0 {
        // Warn, do not refuse. An unusual umask is a reason to tell someone,
        // not a reason to strand them with no way to proceed.
        eprintln!(
            "raqeebah: {} is readable by other users (mode {:o}). \
             It holds an API key; consider chmod 600.",
            path.display(),
            metadata.permissions().mode() & 0o777
        );
    }
}

#[cfg(not(unix))]
fn warn_if_readable_by_others(_path: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn sample() -> Config {
        let mut config = Config {
            version: CURRENT_VERSION,
            server: Some(Server {
                url: "https://raqeebah.example.com".into(),
            }),
            services: BTreeMap::new(),
        };
        config.set_credentials(
            "acme.billing v2",
            "nightly-invoices",
            ServiceCredentials {
                service_id: Uuid::nil(),
                api_key: "rqb_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                    .into(),
                registered_at: "2026-08-13T10:04:11Z".parse().unwrap(),
            },
        );
        config
    }

    /// Project and process names come from whatever the dashboard accepted,
    /// which includes dots and spaces. TOML can express those as quoted key
    /// segments, and this is the test that catches it if the shape ever
    /// changes to something that cannot.
    #[test]
    fn names_with_dots_and_spaces_round_trip() {
        let text = toml::to_string(&sample()).unwrap();
        let parsed: Config = toml::from_str(&text).unwrap();

        let creds = parsed
            .credentials("acme.billing v2", "nightly-invoices")
            .unwrap();
        assert_eq!(creds.service_id, Uuid::nil());
        assert_eq!(parsed.server_url().unwrap(), "https://raqeebah.example.com");
    }

    /// The reason for nested maps over an array of tables. A file that lists
    /// one pair twice is ambiguous about which credential signs, and silently
    /// taking the last one would be the wrong kind of forgiving.
    #[test]
    fn a_duplicate_pair_is_a_parse_error() {
        let text = r#"
version = 1

[services."acme"."api"]
service_id = "00000000-0000-0000-0000-000000000000"
api_key = "rqb_a"
registered_at = "2026-08-13T10:04:11Z"

[services."acme"."api"]
service_id = "00000000-0000-0000-0000-000000000001"
api_key = "rqb_b"
registered_at = "2026-08-13T10:04:11Z"
"#;
        assert!(toml::from_str::<Config>(text).is_err());
    }

    #[test]
    fn a_missing_server_reports_the_command_that_sets_one() {
        let config = Config::default();
        let err = config.server_url().unwrap_err().to_string();
        assert!(err.contains("raqeebah init server"));
    }

    #[test]
    fn pairs_lists_every_configured_service() {
        let mut config = sample();
        config.set_credentials(
            "acme.billing v2",
            "api",
            ServiceCredentials {
                service_id: Uuid::nil(),
                api_key: "rqb_x".into(),
                registered_at: "2026-08-13T10:04:11Z".parse().unwrap(),
            },
        );
        let pairs = config.pairs();
        assert_eq!(pairs.len(), 2);
        assert!(pairs.contains(&("acme.billing v2".into(), "api".into())));
    }

    /// Scalars must precede tables in a TOML document, or re-reading what we
    /// wrote fails. Struct field order gives that today; this notices if
    /// someone reorders the fields.
    #[test]
    fn the_serialized_form_is_reparseable() {
        let text = toml::to_string(&sample()).unwrap();
        assert!(text.starts_with("version = 1"));
        toml::from_str::<Config>(&text).unwrap();
    }
}
