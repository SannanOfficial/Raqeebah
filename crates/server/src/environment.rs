pub struct Environment {
    pub database_url: String,
}

impl Environment {
    pub fn load() -> Result<Self, String> {
        let args: Vec<String> = std::env::args().collect();

        let database_url = flag(&args, "--database-url")
            .or_else(|| std::env::var("DATABASE_URL").ok())
            .ok_or("DATABASE_URL not set")?;

        Ok(Environment { database_url })
    }
}

fn flag(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}
