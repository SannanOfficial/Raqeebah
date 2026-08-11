pub struct Environment {
    pub database_url: String,
    pub enable_vector: bool,
    pub embedding_dims: i32,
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

        Ok(Environment {
            database_url,
            enable_vector,
            embedding_dims,
        })
    }
}

fn flag(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}
