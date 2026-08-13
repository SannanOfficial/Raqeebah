use crate::capabilities::create_trigram_index;
use chrono::{Datelike, Utc};
use sqlx::AssertSqlSafe;
use sqlx::PgPool;

pub async fn ensure_partitions(
    pool: &PgPool,
    months_ahead: u32,
    trigram: bool,
) -> Result<(), sqlx::Error> {
    let now = Utc::now();
    for offset in 0..=months_ahead {
        let (year, month) = add_months(now.year(), now.month(), offset);
        let (next_year, next_month) = add_months(year, month, 1);
        let name = format!("events_{year}_{month:02}");
        let sql = format!(
            "CREATE TABLE IF NOT EXISTS {name} PARTITION OF events \
     FOR VALUES FROM ('{year}-{month:02}-01 00:00:00+00') \
     TO ('{next_year}-{next_month:02}-01 00:00:00+00')"
        );
        sqlx::query(AssertSqlSafe(sql)).execute(pool).await?;
        if trigram {
            create_trigram_index(pool, &name).await?;
        }
    }
    Ok(())
}

pub async fn warn_on_default_partition(pool: &PgPool) -> Result<(), sqlx::Error> {
    let (count,): (i64,) = sqlx::query_as("SELECT count(*) FROM events_default")
        .fetch_one(pool)
        .await?;

    if count > 0 {
        tracing::warn!(
            rows = count,
            "events have landed in the default partition; they are queryable but \
             cannot be pruned by time — check for a gap in partition coverage or \
             a sender with a wrong clock"
        );
    }

    Ok(())
}

fn add_months(year: i32, month: u32, n: u32) -> (i32, u32) {
    let total = year * 12 + month as i32 - 1 + n as i32;
    (total / 12, (total % 12 + 1) as u32)
}
