use crate::error::{ApiError, ApiResult};
use sqlx::{Postgres, QueryBuilder};

pub fn clean(values: &[String]) -> Option<Vec<String>> {
    let cleaned: Vec<String> = values
        .iter()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .collect();

    (!cleaned.is_empty()).then_some(cleaned)
}

pub fn clean_lower(values: &[String]) -> Option<Vec<String>> {
    clean(values).map(|v| v.into_iter().map(|s| s.to_lowercase()).collect())
}

pub fn validate_all(values: &[String], allowed: &[&str], field: &str) -> ApiResult<()> {
    for value in values {
        if !allowed.contains(&value.as_str()) {
            return Err(ApiError::BadRequest(format!(
                "{field} '{value}' is not one of {}",
                allowed.join(", ")
            )));
        }
    }
    Ok(())
}

pub fn push_text_filter(
    qb: &mut QueryBuilder<Postgres>,
    column: &str,
    include: Option<Vec<String>>,
    exclude: Option<Vec<String>>,
) {
    if let Some(values) = include {
        qb.push(format!(" AND {column} = ANY("));
        qb.push_bind(values);
        qb.push("::text[])");
    }

    if let Some(values) = exclude {
        qb.push(format!(" AND {column} <> ALL("));
        qb.push_bind(values);
        qb.push("::text[])");
    }
}

pub fn push_uuid_filter(
    qb: &mut QueryBuilder<Postgres>,
    column: &str,
    include: &[uuid::Uuid],
    exclude: &[uuid::Uuid],
) {
    if !include.is_empty() {
        qb.push(format!(" AND {column} = ANY("));
        qb.push_bind(include.to_vec());
        qb.push("::uuid[])");
    }

    if !exclude.is_empty() {
        qb.push(format!(" AND {column} <> ALL("));
        qb.push_bind(exclude.to_vec());
        qb.push("::uuid[])");
    }
}
