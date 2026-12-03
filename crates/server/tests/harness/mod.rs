//! A real server, against a real database, in process.
//!
//! Each test gets its own Postgres **schema** rather than its own database.
//! Creating a database needs the `CREATEDB` privilege that an ordinary
//! application role does not have; creating a schema needs only ownership of
//! the database it already uses. `?options=-csearch_path%3D<schema>` in the
//! connection string points every unqualified name at it, so the migrations
//! and the server code run unchanged and a test can never see — or damage —
//! whatever else lives in that database.

#![allow(dead_code)] // Each test binary uses a different part of this.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, Response, StatusCode};
use hmac::{Hmac, KeyInit, Mac};
use http_body_util::BodyExt;
use serde_json::Value;
use server::environment::Environment;
use server::shutdown::Controller;
use server::{ServerState, app, capabilities, integrity, keys, live, ratelimit, shutdown, signing};
use sha2::Sha256;
use sqlx::{AssertSqlSafe, PgPool, postgres::PgPoolOptions};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tower::ServiceExt;
use uuid::Uuid;

type HmacSha256 = Hmac<Sha256>;

/// A service seeded straight into the database, and the key that signs for it.
pub struct Credentials {
    pub service_id: Uuid,
    pub project_id: Uuid,
    pub project_name: String,
    pub process_name: String,
    /// The HMAC key is the stored `api_key_hash`, not the API key — see
    /// `crates/server/src/auth.rs`.
    pub hmac_key: String,
}

pub struct TestServer {
    pub pool: PgPool,
    schema: String,
    admin_url: String,
    scratch: PathBuf,

    /// `Option` only so `flush_signatures` can drop it. Present at all other
    /// times.
    state: Option<ServerState>,
    signer_task: Option<tokio::task::JoinHandle<()>>,
    embed_task: Option<tokio::task::JoinHandle<()>>,

    /// Dropping this would tell every stream the server is shutting down.
    _controller: Controller,
}

impl TestServer {
    pub async fn start() -> Option<TestServer> {
        Self::with_limits(0, 0).await
    }

    /// A server with similarity search switched on.
    ///
    /// Returns `None` when pgvector is not installed, so these tests skip the
    /// same way the suite skips without a database rather than failing on a
    /// machine that simply lacks the extension.
    pub async fn with_vector() -> Option<TestServer> {
        let mut server = Self::with_limits(0, 0).await?;

        let Some(embedder) = dev_embedder() else {
            eprintln!("skipping: no embedding model at models/potion-base-8M");
            server.finish().await;
            return None;
        };

        let dimensions = embedder.dimensions();

        let mut capabilities =
            server::capabilities::detect_and_apply(&server.pool, true, dimensions as i32).await;

        if !capabilities.vector {
            eprintln!("skipping: pgvector is not available on this database");
            server.finish().await;
            return None;
        }

        // The same setup the server runs, including the check that the deployed
        // `tombstone_event` knows how to erase the queue — so a test schema
        // missing that migration fails here rather than silently losing the
        // redaction guarantee.
        let runtime = server::embed_worker::setup(&server.pool, embedder)
            .await
            .expect("the embedding runtime should set up against a migrated schema");

        capabilities.vector = true;

        if let Some(state) = server.state.as_mut() {
            state.capabilities = capabilities;
            state.embedding = Some(runtime);
        }

        Some(server)
    }

    /// A server with substring search switched on.
    ///
    /// `start` leaves `capabilities` at its default, where `trigram` is false —
    /// so substring search is unavailable unless a test asks for it, the same
    /// way it is unavailable on a deployment without the extension. Returns
    /// `None` when pg_trgm is not installed, so these tests skip rather than
    /// fail on a machine that simply lacks it.
    pub async fn with_trigram() -> Option<TestServer> {
        let mut server = Self::with_limits(0, 0).await?;

        let capabilities = server::capabilities::detect_and_apply(&server.pool, false, 0).await;

        if !capabilities.trigram {
            eprintln!("skipping: pg_trgm is not available on this database");
            server.finish().await;
            return None;
        }

        if let Some(state) = server.state.as_mut() {
            state.capabilities = capabilities;
        }

        Some(server)
    }

    /// `events_per_second = 0` disables the token bucket. Pass real numbers to
    /// test the limiter itself.
    pub async fn with_limits(events_per_second: u32, burst_events: u32) -> Option<TestServer> {
        Self::build(events_per_second, burst_events, LoginLimits::OFF).await
    }

    /// A server whose login limits are live. Ingest metering stays off, so a
    /// login test does not have to reason about two limiters at once.
    pub async fn with_login_limits(login: LoginLimits) -> Option<TestServer> {
        Self::build(0, 0, login).await
    }

    async fn build(
        events_per_second: u32,
        burst_events: u32,
        login_limits: LoginLimits,
    ) -> Option<TestServer> {
        let admin_url = database_url()?;

        let admin = connect(&admin_url, 1).await;
        sweep_abandoned_schemas(&admin).await;

        // The creation time rides in the name so the sweep above can tell a
        // live schema from an abandoned one without a side table.
        let schema = format!(
            "rq_test_{}_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("the clock is before 1970")
                .as_secs(),
            Uuid::new_v4().simple()
        );
        sqlx::query(AssertSqlSafe(format!("CREATE SCHEMA {schema}")))
            .execute(&admin)
            .await
            .expect("could not create the test schema");
        admin.close().await;

        let pool = connect(&scoped_url(&admin_url, &schema), 5).await;

        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .expect("could not apply migrations to the test schema");

        let scratch = scratch_dir(&schema);
        std::fs::create_dir_all(&scratch).expect("could not create the scratch directory");

        let (controller, shutdown) = shutdown::channel();
        let signer = Arc::new(load_signer(&scratch));
        let integrity = integrity::IntegrityStore::open(&integrity_url(&scratch))
            .await
            .expect("could not open the integrity store");

        let (signer_worker, signer_task) =
            server::signer_worker::spawn(pool.clone(), integrity.clone(), signer.clone());

        let state = ServerState {
            db: pool.clone(),
            // Built as a literal deliberately: `Environment::load` reads the
            // process's real argv, which under `cargo test` is the test
            // harness's own arguments.
            config: Arc::new(environment(
                &admin_url,
                &scratch,
                events_per_second,
                burst_events,
                login_limits,
            )),
            capabilities: capabilities::Capabilities::default(),
            signer,
            integrity,
            signer_worker,
            live: live::LiveHandle::new(),
            limits: ratelimit::RateLimiter::new(events_per_second, burst_events),
            login: server::login::LoginGuard::new(
                login_limits.attempts_per_minute,
                login_limits.global_attempts_per_second,
                login_limits.max_concurrent,
            ),
            shutdown,
            embedding: None,
        };

        Some(TestServer {
            pool,
            schema,
            admin_url,
            scratch,
            state: Some(state),
            signer_task: Some(signer_task),
            embed_task: None,
            _controller: controller,
        })
    }

    fn state(&self) -> &ServerState {
        self.state.as_ref().expect("state is only absent mid-flush")
    }

    /// A fresh router per request. `app` consumes the state, and cloning it is
    /// what axum does per request anyway.
    fn router(&self) -> Router {
        app(self.state().clone())
    }

    /// Signs everything the worker is holding, without sleeping.
    ///
    /// The worker batches at 100 events or five seconds, so a three-event test
    /// would otherwise have to wait one out. Dropping `ServerState` releases
    /// the last `SignerHandle`, which closes the channel — and a closed channel
    /// is exactly what makes the worker run its final unconditional flush. A
    /// new worker is then started so the server stays usable.
    ///
    /// This is the same ordering `main.rs` relies on at shutdown, so a test
    /// calling it also exercises that path.
    pub async fn flush_signatures(&mut self) {
        let state = self.state.take().expect("state is only absent mid-flush");

        let signer = state.signer.clone();
        let integrity = state.integrity.clone();
        let config = state.config.clone();
        let capabilities = state.capabilities;
        let live = state.live.clone();
        let limits = state.limits.clone();
        let login = state.login.clone();
        let shutdown = state.shutdown.clone();
        let embedding = state.embedding.clone();

        drop(state);

        if let Some(task) = self.signer_task.take() {
            task.await.expect("the signing worker panicked");
        }

        let (signer_worker, signer_task) =
            server::signer_worker::spawn(self.pool.clone(), integrity.clone(), signer.clone());

        self.signer_task = Some(signer_task);
        self.state = Some(ServerState {
            db: self.pool.clone(),
            config,
            capabilities,
            signer,
            integrity,
            signer_worker,
            live,
            limits,
            login,
            shutdown,
            embedding,
        });
    }

    /// The one-time countersigning `main.rs` runs at startup, against this
    /// server's own key and integrity store.
    pub async fn countersign(&self) -> server::countersign::Outcome {
        let state = self.state();
        server::countersign::run_once(&self.pool, &state.integrity, &state.signer)
            .await
            .expect("countersigning failed")
    }

    /// Starts the embedding worker.
    ///
    /// Separate from construction so a test can write events *before* the
    /// worker exists — which is how the tombstone-before-embedding race is
    /// reproduced deterministically rather than hoped for.
    pub async fn start_embedding(&mut self) {
        let Some(runtime) = self.state().embedding.clone() else {
            return;
        };

        self.embed_task = Some(server::embed_worker::spawn(
            self.pool.clone(),
            runtime,
            self.state().shutdown.clone(),
        ));
    }

    /// A session-authenticated JSON POST, for the routes that take a body
    /// rather than query parameters.
    pub async fn post_json_as(&self, path: &str, session: &str, body: &str) -> TestResponse {
        self.send(
            Request::builder()
                .method("POST")
                .uri(path)
                .header("cookie", format!("raqeebah_session={session}"))
                .header("content-type", "application/json")
                .body(Body::from(body.to_owned()))
                .unwrap(),
        )
        .await
    }

    /// Inserts a project and a service directly.
    ///
    /// Registering over HTTP would need an admin session and an Argon2 hash;
    /// most tests do not care about that path, and this keeps them fast.
    pub async fn seed_service(&self, project: &str, process: &str) -> Credentials {
        let api_key = keys::generate_api_key();
        let hmac_key = keys::hash_api_key(&api_key);

        let (project_id,): (Uuid,) = sqlx::query_as(
            "INSERT INTO projects (name) VALUES ($1) \
             ON CONFLICT (name) DO UPDATE SET updated_at = now() RETURNING id",
        )
        .bind(project)
        .fetch_one(&self.pool)
        .await
        .expect("could not seed the project");

        let (service_id,): (Uuid,) = sqlx::query_as(
            "INSERT INTO services (project_id, process_name, api_key_hash) \
             VALUES ($1, $2, $3) RETURNING id",
        )
        .bind(project_id)
        .bind(process)
        .bind(&hmac_key)
        .fetch_one(&self.pool)
        .await
        .expect("could not seed the service");

        Credentials {
            service_id,
            project_id,
            project_name: project.to_string(),
            process_name: process.to_string(),
            hmac_key,
        }
    }

    /// An unauthenticated JSON POST.
    ///
    /// `/auth/login` is the only route that reads a body without already
    /// holding a credential, which is exactly why it needs its own limits.
    pub async fn post_json(&self, path: &str, body: &str) -> TestResponse {
        self.send(
            Request::builder()
                .method("POST")
                .uri(path)
                .header("content-type", "application/json")
                .body(Body::from(body.to_owned()))
                .unwrap(),
        )
        .await
    }

    /// Creates a user with a password the caller knows, so a test can drive a
    /// real sign-in rather than minting a session behind the endpoint's back.
    pub async fn seed_user(&self, email: &str, password: &str, role: server::users::Role) {
        server::users::create_user(&self.pool, email, password, role)
            .await
            .expect("could not create the user");
    }

    /// How many audit entries exist. The login limiter's job includes keeping
    /// this from growing once per refused guess.
    pub async fn audit_count(&self) -> i64 {
        let (n,): (i64,) = sqlx::query_as("SELECT count(*) FROM audit_log")
            .fetch_one(&self.pool)
            .await
            .expect("could not count the audit log");
        n
    }

    /// Creates a user and a session, returning the raw cookie value.
    pub async fn seed_session(&self, email: &str, role: server::users::Role) -> String {
        let id = server::users::create_user(&self.pool, email, "correct-horse-battery", role)
            .await
            .expect("could not create the user");

        server::sessions::create(&self.pool, id, 1)
            .await
            .expect("could not create the session")
            .token
    }

    pub async fn get(&self, path: &str) -> TestResponse {
        self.send(
            Request::builder()
                .method("GET")
                .uri(path)
                .body(Body::empty())
                .unwrap(),
        )
        .await
    }

    pub async fn get_as(&self, path: &str, session: &str) -> TestResponse {
        self.send(
            Request::builder()
                .method("GET")
                .uri(path)
                .header("cookie", format!("raqeebah_session={session}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
    }

    /// A correctly signed POST.
    pub async fn post_signed(&self, path: &str, creds: &Credentials, body: &str) -> TestResponse {
        let timestamp = chrono::Utc::now().timestamp();
        self.post_raw(
            path,
            creds.service_id,
            timestamp,
            &creds.hmac_key,
            body,
            body,
        )
        .await
    }

    /// A POST whose signature and headers can each be wrong independently,
    /// which is what the rejection matrix needs.
    ///
    /// `signed_body` is what the signature covers; `sent_body` is what actually
    /// goes on the wire. Passing different values is how "the body was altered
    /// after signing" is expressed.
    pub async fn post_raw(
        &self,
        path: &str,
        service_id: Uuid,
        timestamp: i64,
        hmac_key: &str,
        signed_body: &str,
        sent_body: &str,
    ) -> TestResponse {
        let signature = sign(hmac_key, timestamp, signed_body.as_bytes());

        self.send(
            Request::builder()
                .method("POST")
                .uri(path)
                .header("x-service-id", service_id.to_string())
                .header("x-timestamp", timestamp.to_string())
                .header("x-signature", signature)
                .header("content-type", "application/json")
                .body(Body::from(sent_body.to_owned()))
                .unwrap(),
        )
        .await
    }

    pub async fn send(&self, request: Request<Body>) -> TestResponse {
        let response = self
            .router()
            .oneshot(request)
            .await
            .expect("the router is infallible");

        TestResponse::read(response).await
    }

    /// Drops the schema. Called explicitly because a `Drop` impl cannot await.
    pub async fn finish(mut self) {
        if let Some(state) = self.state.take() {
            drop(state);
        }
        if let Some(task) = self.signer_task.take() {
            let _ = task.await;
        }
        if let Some(task) = self.embed_task.take() {
            task.abort();
            let _ = task.await;
        }
        self.pool.close().await;

        let admin = connect(&self.admin_url, 1).await;
        sqlx::query(AssertSqlSafe(format!(
            "DROP SCHEMA IF EXISTS {} CASCADE",
            self.schema
        )))
        .execute(&admin)
        .await
        .expect("could not drop the test schema");
        admin.close().await;

        let _ = std::fs::remove_dir_all(&self.scratch);
    }
}

pub struct TestResponse {
    pub status: StatusCode,
    pub retry_after: Option<String>,
    pub body: String,
}

impl TestResponse {
    async fn read(response: Response<Body>) -> TestResponse {
        let status = response.status();
        let retry_after = response
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);

        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("could not read the response body")
            .to_bytes();

        TestResponse {
            status,
            retry_after,
            body: String::from_utf8_lossy(&bytes).into_owned(),
        }
    }

    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body)
            .unwrap_or_else(|e| panic!("response was not json ({e}): {}", self.body))
    }

    /// The stable machine-readable code from the error envelope. Asserting on
    /// this rather than the status alone is what pins the contract the CLI's
    /// retry classification depends on.
    pub fn error_code(&self) -> String {
        self.json()["error"]
            .as_str()
            .unwrap_or_else(|| panic!("no error code in: {}", self.body))
            .to_string()
    }
}

/// Mirrors `verify_signature` in `crates/server/src/auth.rs`: the key is the
/// stored hash, and the message is the decimal timestamp followed immediately
/// by the raw body, with no separator.
pub fn sign(hmac_key: &str, timestamp: i64, body: &[u8]) -> String {
    let mut mac = HmacSha256::new_from_slice(hmac_key.as_bytes()).expect("any key length");
    mac.update(timestamp.to_string().as_bytes());
    mac.update(body);
    hex::encode(mac.finalize().into_bytes())
}

/// A run identifier that cannot collide with another test's.
///
/// `one_lifecycle_event_per_run` is `(run_id, status, timestamp)` and is **not**
/// scoped by `service_id`, so two parallel tests sharing a literal run id at the
/// same instant would silently see `inserted: false` across service boundaries —
/// which looks exactly like a chain bug and is not one.
pub fn run_id() -> String {
    Uuid::new_v4().to_string()
}

pub fn event(run: &str, key: &str, status: &str, message: Option<&str>) -> Value {
    serde_json::json!({
        "idempotency_key": key,
        "run_id": run,
        "status": status,
        "message": message,
        "metadata": {},
        "timestamp": chrono::Utc::now().to_rfc3339(),
    })
}

pub fn batch(events: Vec<Value>) -> String {
    serde_json::json!({ "events": events }).to_string()
}

/// Where the tests get a database, and what happens when there isn't one.
///
/// Skipping locally keeps `cargo test` usable for someone without Postgres. In
/// CI that would be indistinguishable from passing, so there it is fatal: a
/// green build must never be able to mean no integration test ran.
fn database_url() -> Option<String> {
    let configured = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .ok()
        .filter(|url| !url.trim().is_empty());

    if configured.is_none() {
        assert!(
            std::env::var("CI").is_err(),
            "integration tests need a database: set TEST_DATABASE_URL or DATABASE_URL"
        );
        eprintln!(
            "skipping: no TEST_DATABASE_URL or DATABASE_URL set, so the integration \
             tests have no database to run against"
        );
    }

    configured
}

/// Drops test schemas left behind by a previous run.
///
/// `finish()` cannot run when a test panics, and a failing assertion is exactly
/// when a test panics — so without this, every red run leaks a schema and the
/// database silently accumulates them. Startup is the only reliable place to
/// clean up, since `Drop` cannot await.
///
/// An hour is well beyond any test's lifetime, so this can never remove a
/// schema belonging to a run happening right now, including a parallel one.
async fn sweep_abandoned_schemas(admin: &PgPool) {
    const ABANDONED_AFTER_SECS: u64 = 3600;

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the clock is before 1970")
        .as_secs();

    let names: Vec<(String,)> =
        sqlx::query_as("SELECT nspname FROM pg_namespace WHERE nspname LIKE 'rq\\_test\\_%'")
            .fetch_all(admin)
            .await
            .unwrap_or_default();

    for (name,) in names {
        let created = name
            .strip_prefix("rq_test_")
            .and_then(|rest| rest.split('_').next())
            .and_then(|secs| secs.parse::<u64>().ok());

        // A name without a parseable timestamp predates this scheme; leave it
        // rather than guess.
        let Some(created) = created else { continue };

        if now.saturating_sub(created) > ABANDONED_AFTER_SECS {
            let _ = sqlx::query(AssertSqlSafe(format!(
                "DROP SCHEMA IF EXISTS {name} CASCADE"
            )))
            .execute(admin)
            .await;
        }
    }
}

async fn connect(url: &str, max_connections: u32) -> PgPool {
    PgPoolOptions::new()
        .max_connections(max_connections)
        .connect(url)
        .await
        .expect("could not reach the test database")
}

/// Points a connection at one schema, keeping any parameters already present.
///
/// `public` trails the test schema because an extension's types live in the
/// schema it was created in — pgvector's `vector` is `public.vector` — and a
/// search path of the test schema alone could not resolve it. Unqualified DDL
/// still lands in the test schema, since that is first.
fn scoped_url(base: &str, schema: &str) -> String {
    let separator = if base.contains('?') { '&' } else { '?' };
    format!("{base}{separator}options=-csearch_path%3D{schema},public")
}

/// The repository's own model directory, when it has been provisioned.
///
/// Loaded once per test binary rather than per server. The model is about 30 MB
/// and tests run in parallel, so loading it each time made the slower tests miss
/// their embedding deadline — a failure that looked like a bug in the worker and
/// was really just eight copies of the same file competing.
fn dev_embedder() -> Option<std::sync::Arc<server::embedder::Embedder>> {
    static MODEL: std::sync::OnceLock<Option<std::sync::Arc<server::embedder::Embedder>>> =
        std::sync::OnceLock::new();

    MODEL
        .get_or_init(|| {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .parent()?
                .parent()?
                .join("models/potion-base-8M");

            path.is_dir()
                .then(|| server::embedder::Embedder::load(&path).ok())
                .flatten()
                .map(std::sync::Arc::new)
        })
        .clone()
}

fn scratch_dir(schema: &str) -> PathBuf {
    std::env::temp_dir().join(schema)
}

/// SQLite needs a file. An in-memory database would give every pool connection
/// its own empty copy, so the table created on one would be missing on the next.
fn integrity_url(scratch: &std::path::Path) -> String {
    format!("sqlite://{}/integrity.db", scratch.display())
}

/// Writes the key before asking for it.
///
/// `load_or_create` prompts on stdin when the file is missing and stdin is a
/// terminal — which is exactly the case when someone runs `cargo test` by hand,
/// and it would hang the suite on an invisible prompt.
fn load_signer(scratch: &std::path::Path) -> signing::Signer_ {
    let path = scratch.join("signing_key");
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("OS entropy source unavailable");
    std::fs::write(&path, hex::encode(bytes)).expect("could not write the test signing key");

    signing::load_or_create(&path).expect("could not load the test signing key")
}

/// How hard the login guard should bite in a given test.
///
/// A struct rather than three positional `u32`s because they are all small
/// numbers of the same type, and transposing two of them would produce a test
/// that passes for the wrong reason.
#[derive(Clone, Copy)]
pub struct LoginLimits {
    pub attempts_per_minute: u32,
    pub global_attempts_per_second: u32,
    pub max_concurrent: u32,
}

impl LoginLimits {
    /// Buckets disabled, seats effectively unlimited — what every test that is
    /// not about login expects, and what keeps this change from silently
    /// rewriting the rest of the suite.
    pub const OFF: LoginLimits = LoginLimits {
        attempts_per_minute: 0,
        global_attempts_per_second: 0,
        max_concurrent: 64,
    };
}

fn environment(
    database_url: &str,
    scratch: &std::path::Path,
    ingest_events_per_second: u32,
    ingest_burst_events: u32,
    login: LoginLimits,
) -> Environment {
    Environment {
        database_url: database_url.to_string(),
        enable_vector: false,
        embedding_dims: 384,
        signing_key_path: scratch.join("signing_key").display().to_string(),
        integrity_store_path: integrity_url(scratch),
        reset_superadmin: None,
        repair_audit_actors: None,
        session_lifetime_days: 1,
        secure_cookies: false,
        ingest_events_per_second,
        ingest_burst_events,
        login_attempts_per_minute: login.attempts_per_minute,
        login_global_attempts_per_second: login.global_attempts_per_second,
        login_max_concurrent: login.max_concurrent,
        database_max_connections: server::environment::DEFAULT_MAX_CONNECTIONS,
        shutdown_timeout_seconds: 30,
        embedding_model_path: None,
    }
}
