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
    /// Password attempts a minute for one account. Zero disables the buckets;
    /// the concurrency cap below always applies, because that one protects the
    /// process rather than enforcing a policy.
    pub login_attempts_per_minute: u32,
    /// Password attempts a second across every account combined — the bound an
    /// attacker cycling through addresses cannot slip.
    pub login_global_attempts_per_second: u32,
    /// Password verifications running at once. Argon2 costs ~19 MB and tens of
    /// milliseconds each, so this is what stands between a login flood and an
    /// unresponsive server.
    pub login_max_concurrent: u32,
    /// Size of the Postgres pool.
    pub database_max_connections: u32,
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

        // The login limits are safety limits too, and for the endpoint an
        // unauthenticated stranger can reach, so they parse strictly as well.
        let login_attempts_per_minute = strict(
            &args,
            "--login-attempts-per-minute",
            "LOGIN_ATTEMPTS_PER_MINUTE",
            crate::login::DEFAULT_ATTEMPTS_PER_MINUTE,
        )?;

        let login_global_attempts_per_second = strict(
            &args,
            "--login-global-attempts-per-second",
            "LOGIN_GLOBAL_ATTEMPTS_PER_SECOND",
            crate::login::DEFAULT_GLOBAL_ATTEMPTS_PER_SECOND,
        )?;

        let login_max_concurrent = strict(
            &args,
            "--login-max-concurrent",
            "LOGIN_MAX_CONCURRENT",
            crate::login::DEFAULT_MAX_CONCURRENT,
        )?;

        let database_max_connections = strict(
            &args,
            "--database-max-connections",
            "DATABASE_MAX_CONNECTIONS",
            DEFAULT_MAX_CONNECTIONS,
        )?;

        let shutdown_timeout_seconds = strict(
            &args,
            "--shutdown-timeout-seconds",
            "SHUTDOWN_TIMEOUT_SECONDS",
            30u64,
        )?;

        validate_limits(ingest_events_per_second, ingest_burst_events)?;
        validate_login_limits(login_max_concurrent, database_max_connections)?;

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
            login_attempts_per_minute,
            login_global_attempts_per_second,
            login_max_concurrent,
            database_max_connections,
            shutdown_timeout_seconds,
        })
    }
}

/// The default Postgres pool.
///
/// Twenty rather than ten because this server also holds SSE streams open and
/// serves a dashboard, and the ingest in-flight cap is sized against it.
pub const DEFAULT_MAX_CONNECTIONS: u32 = 20;

/// Cross-field rules for the login limits.
///
/// The failure this prevents is subtle and would only show under load: password
/// verification holds a pool connection while it hashes, so if enough
/// verifications can run at once to drain the pool, a login flood starves ingest
/// and the dashboard — which is the outage the limit exists to prevent, arrived
/// at through the limit's own configuration.
fn validate_login_limits(max_concurrent: u32, max_connections: u32) -> Result<(), String> {
    if max_concurrent == 0 {
        return Err("--login-max-concurrent must be at least 1".into());
    }

    if max_connections == 0 {
        return Err("--database-max-connections must be at least 1".into());
    }

    // Half the pool, so a login flood can never take more than its share.
    if max_concurrent > max_connections / 2 {
        return Err(format!(
            "--login-max-concurrent ({max_concurrent}) is more than half of \
             --database-max-connections ({max_connections}); a login flood could park \
             enough of the pool to starve ingest and the dashboard"
        ));
    }

    Ok(())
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

    /// The configuration that would defeat the limit it configures: enough
    /// concurrent password checks to park the pool, so a login flood starves
    /// ingest and the dashboard — the outage the cap exists to prevent,
    /// reached through the cap's own settings.
    #[test]
    fn login_concurrency_may_not_swallow_the_pool() {
        assert!(validate_login_limits(4, 20).is_ok());
        assert!(validate_login_limits(10, 20).is_ok());

        let err = validate_login_limits(11, 20).unwrap_err();
        assert!(err.contains("--login-max-concurrent"), "{err}");
        assert!(err.contains("starve"), "{err}");

        // A pool that cannot seat even one verification is misconfigured too.
        assert!(validate_login_limits(1, 1).is_err());
        assert!(validate_login_limits(0, 20).is_err());
        assert!(validate_login_limits(4, 0).is_err());
    }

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
