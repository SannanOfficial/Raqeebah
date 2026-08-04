pub struct Environment {
    pub database_url: String,
}

impl Environment {
    pub fn environment() -> Result<Self, std::env::VarError> {
        Ok(Environment {
            database_url: std::env::var("DATABASE_URL")?,
        })
    }
}
