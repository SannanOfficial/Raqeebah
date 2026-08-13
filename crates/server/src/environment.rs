/// Report what would be repaired, or write it.
///
/// Reporting is the default because this is the only path in the product that
/// updates `audit_log`, and the cost of a mistyped command must be a printout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepairMode {
    Report,
    Apply,
}

pub struct Environment {
    pub database_url: String,
    pub enable_vector: bool,
    /// Kept so existing configs do not break, but no longer load-bearing: the
    /// width now comes from the model that will actually produce the vectors.
    pub embedding_dims: i32,
    /// A directory holding config.json, tokenizer.json and model.safetensors.
    /// Without one, similarity search stays off whatever `enable_vector` says.
    pub embedding_model_path: Option<String>,
    pub signing_key_path: String,
    pub integrity_store_path: String,
    pub reset_superadmin: Option<String>,
    pub repair_audit_actors: Option<RepairMode>,
    pub session_lifetime_days: i64,
    pub secure_cookies: bool,
    /// Sustained ingest budget per service. Zero disables the limit.
    pub ingest_events_per_second: u32,
    pub ingest_burst_events: u32,
    pub shutdown_timeout_seconds: u64,
}

impl Environment {
    pub fn load() -> Result<Self, String> {
        let args: Vec<String> = std::env::args().collect();

        let database_url = flag(&args, "--database-url")
            .or_else(|| std::env::var("DATABASE_URL").ok())
            .ok_or("DATABASE_URL not set")?;

        let enable_vector = flag(&args, "--enable-vector")
            .or_else(|| std::env::var("ENABLE_VECTOR").ok())
            .map(|v| v == "true" || v == "1")
            .unwrap_or(false);

        let embedding_dims = strict(&args, "--embedding-dims", "EMBEDDING_DIMS", 384i32)?;

        let embedding_model_path = flag(&args, "--embedding-model-path")
            .or_else(|| std::env::var("EMBEDDING_MODEL_PATH").ok())
            .filter(|path| !path.trim().is_empty());

        let signing_key_path = flag(&args, "--signing-key-path")
            .or_else(|| std::env::var("SIGNING_KEY_PATH").ok())
            .unwrap_or_else(|| "./raqeebah_key".to_string());

        let integrity_store_path = flag(&args, "--integrity-store-path")
            .or_else(|| std::env::var("INTEGRITY_STORE_PATH").ok())
            .unwrap_or_else(|| "sqlite://./raqeebah_integrity.db".to_string());

        let session_lifetime_days = flag(&args, "--session-lifetime-days")
            .or_else(|| std::env::var("SESSION_LIFETIME_DAYS").ok())
            .and_then(|v| v.parse().ok())
            .unwrap_or(30);

        let secure_cookies = flag(&args, "--secure-cookies")
            .or_else(|| std::env::var("SECURE_COOKIES").ok())
            .map(|v| v == "true" || v == "1")
            .unwrap_or(false);

        // These three parse strictly. Everything above falls back to a default
        // when the value will not parse, which is tolerable for a display
        // preference and wrong for a safety limit: `--ingest-events-per-second
        // 100O` (letter O) would silently become the default and the operator
        // would believe a limit they never set was in force.
        let ingest_events_per_second = strict(
            &args,
            "--ingest-events-per-second",
            "INGEST_EVENTS_PER_SECOND",
            crate::ratelimit::DEFAULT_EVENTS_PER_SECOND,
        )?;

        let ingest_burst_events = strict(
            &args,
            "--ingest-burst-events",
            "INGEST_BURST_EVENTS",
            crate::ratelimit::DEFAULT_BURST_EVENTS,
        )?;

        let shutdown_timeout_seconds = strict(
            &args,
            "--shutdown-timeout-seconds",
            "SHUTDOWN_TIMEOUT_SECONDS",
            30u64,
        )?;

        validate_limits(ingest_events_per_second, ingest_burst_events)?;

        if shutdown_timeout_seconds == 0 {
            return Err("--shutdown-timeout-seconds must be at least 1".into());
        }

        // Flag only, not an env var!
        let reset_superadmin = flag(&args, "--reset-superadmin");

        // Same reasoning, and more so: an env var set once in a unit file
        // would re-fire this on every restart.
        let repair_audit_actors = has_flag(&args, "--repair-audit-actors").then(|| {
            if has_flag(&args, "--apply") {
                RepairMode::Apply
            } else {
                RepairMode::Report
            }
        });

        if repair_audit_actors.is_none() && has_flag(&args, "--apply") {
            return Err("--apply has no meaning without --repair-audit-actors".into());
        }

        if repair_audit_actors.is_some() && reset_superadmin.is_some() {
            return Err(
                "--reset-superadmin and --repair-audit-actors are separate one-shot \
                 commands; run them one at a time"
                    .into(),
            );
        }

        Ok(Environment {
            database_url,
            enable_vector,
            embedding_dims,
            embedding_model_path,
            signing_key_path,
            integrity_store_path,
            reset_superadmin,
            repair_audit_actors,
            session_lifetime_days,
            secure_cookies,
            ingest_events_per_second,
            ingest_burst_events,
            shutdown_timeout_seconds,
        })
    }
}

/// Cross-field rules for the ingest limits.
///
/// Extracted so it can be tested — `load()` reads real argv and environment,
/// which is not reachable from a unit test.
fn validate_limits(events_per_second: u32, burst_events: u32) -> Result<(), String> {
    if events_per_second == 0 {
        return Ok(());
    }

    // The one that would otherwise be discovered in production. A burst below
    // the largest legal batch means a maximal batch can *never* be admitted:
    // the deficit never closes, the sender is refused forever, and because a
    // 429 is retryable rather than malformed, no amount of client-side
    // bisection can rescue it.
    if u64::from(burst_events) < crate::routes::events::MAX_BATCH_SIZE as u64 {
        return Err(format!(
            "--ingest-burst-events ({burst_events}) is below the largest accepted batch \
             ({}); a full batch could never be admitted",
            crate::routes::events::MAX_BATCH_SIZE
        ));
    }

    if burst_events < events_per_second {
        return Err(format!(
            "--ingest-burst-events ({burst_events}) is below --ingest-events-per-second \
             ({events_per_second}); a bucket that cannot hold one second of budget throttles \
             below its own nominal rate"
        ));
    }

    Ok(())
}

/// Parses a value, or fails.
///
/// Everything above falls back to a default when a value will not parse, which
/// is tolerable for a display preference and wrong for a safety limit:
/// `INGEST_EVENTS_PER_SECOND=1O00` (letter O) would silently become the default
/// and an operator would believe a limit they never set was in force.
fn strict<T: std::str::FromStr>(
    args: &[String],
    flag_name: &str,
    env_name: &str,
    default: T,
) -> Result<T, String> {
    match flag(args, flag_name).or_else(|| std::env::var(env_name).ok()) {
        None => Ok(default),
        // Trimmed because env files collect trailing spaces.
        Some(raw) => raw
            .trim()
            .parse()
            .map_err(|_| format!("{flag_name} expects a whole number, got '{raw}'")),
    }
}

/// A switch, not a parameter — `flag` would swallow the argument after it.
fn has_flag(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

fn flag(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(pairs: &[&str]) -> Vec<String> {
        pairs.iter().map(|s| s.to_string()).collect()
    }

    /// The whole reason `strict` exists. A safety limit that silently becomes
    /// its default on a typo is worse than no limit, because the operator
    /// believes a number that was never applied.
    #[test]
    fn a_typo_is_an_error_not_a_default() {
        let a = args(&["server", "--ingest-events-per-second", "1O00"]);
        let err = strict(
            &a,
            "--ingest-events-per-second",
            "NOT_SET_ANYWHERE",
            1000u32,
        )
        .unwrap_err();

        assert!(err.contains("--ingest-events-per-second"));
        assert!(
            err.contains("1O00"),
            "the message must quote what was given"
        );
    }

    #[test]
    fn an_absent_value_takes_the_default() {
        let a = args(&["server"]);
        assert_eq!(
            strict(
                &a,
                "--ingest-events-per-second",
                "NOT_SET_ANYWHERE",
                1000u32
            )
            .unwrap(),
            1000
        );
    }

    #[test]
    fn surrounding_whitespace_is_tolerated() {
        let a = args(&["server", "--ingest-events-per-second", " 250 "]);
        assert_eq!(
            strict(
                &a,
                "--ingest-events-per-second",
                "NOT_SET_ANYWHERE",
                1000u32
            )
            .unwrap(),
            250
        );
    }

    /// A burst below the largest legal batch rejects maximal batches forever,
    /// and a 429 is retryable rather than malformed, so no client-side
    /// bisection can rescue it. This must fail at startup, not in production.
    #[test]
    fn a_burst_below_the_largest_batch_is_refused() {
        let err = validate_limits(1000, 500).unwrap_err();
        assert!(err.contains("largest accepted batch"));

        assert!(validate_limits(1000, crate::routes::events::MAX_BATCH_SIZE as u32).is_ok());
    }

    #[test]
    fn a_burst_below_the_sustained_rate_is_refused() {
        assert!(validate_limits(5000, 2000).is_err());
        assert!(validate_limits(1000, 20_000).is_ok());
    }

    /// Zero means disabled, so the cross-field rules have nothing to say.
    #[test]
    fn a_disabled_limit_skips_validation() {
        assert!(validate_limits(0, 0).is_ok());
    }
}
