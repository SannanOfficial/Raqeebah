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

fn add_months(year: i32, month: u32, n: u32) -> (i32, u32) {
    let total = year * 12 + month as i32 - 1 + n as i32;
    (total / 12, (total % 12 + 1) as u32)
}
