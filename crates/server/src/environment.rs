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
    pub embedding_dims: i32,
    pub signing_key_path: String,
    pub integrity_store_path: String,
    pub admin_token: Option<String>,
    pub reset_superadmin: Option<String>,
    pub repair_audit_actors: Option<RepairMode>,
    pub session_lifetime_days: i64,
    pub secure_cookies: bool,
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

        let embedding_dims = flag(&args, "--embedding-dims")
            .or_else(|| std::env::var("EMBEDDING_DIMS").ok())
            .and_then(|v| v.parse().ok())
            .unwrap_or(384);

        let signing_key_path = flag(&args, "--signing-key-path")
            .or_else(|| std::env::var("SIGNING_KEY_PATH").ok())
            .unwrap_or_else(|| "./raqeebah_key".to_string());

        let integrity_store_path = flag(&args, "--integrity-store-path")
            .or_else(|| std::env::var("INTEGRITY_STORE_PATH").ok())
            .unwrap_or_else(|| "sqlite://./raqeebah_integrity.db".to_string());

        let admin_token = flag(&args, "--admin-token")
            .or_else(|| std::env::var("ADMIN_TOKEN").ok())
            .filter(|t| !t.is_empty());

        let session_lifetime_days = flag(&args, "--session-lifetime-days")
            .or_else(|| std::env::var("SESSION_LIFETIME_DAYS").ok())
            .and_then(|v| v.parse().ok())
            .unwrap_or(30);

        let secure_cookies = flag(&args, "--secure-cookies")
            .or_else(|| std::env::var("SECURE_COOKIES").ok())
            .map(|v| v == "true" || v == "1")
            .unwrap_or(false);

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
            signing_key_path,
            integrity_store_path,
            admin_token,
            reset_superadmin,
            repair_audit_actors,
            session_lifetime_days,
            secure_cookies,
        })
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
