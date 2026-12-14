use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use std::str::FromStr;
use std::time::Duration;

pub type DbPool = sqlx::PgPool;

pub const SESSION_TIME_ZONE: &str = "Europe/Berlin";

pub fn pool_options() -> PgPoolOptions {
    PgPoolOptions::new().after_connect(|connection, _meta| {
        Box::pin(async move {
            sqlx::query("SELECT set_config('TimeZone', $1, false)")
                .bind(SESSION_TIME_ZONE)
                .execute(&mut *connection)
                .await?;
            Ok(())
        })
    })
}

pub async fn create_pool(database_url: &str) -> Result<DbPool, sqlx::Error> {
    pool_options()
        .max_connections(20)
        .min_connections(2)
        .acquire_timeout(Duration::from_secs(5))
        .idle_timeout(Duration::from_secs(600))
        .connect_with(PgConnectOptions::from_str(database_url)?)
        .await
}

pub async fn run_migrations(pool: &DbPool) -> Result<(), sqlx::migrate::MigrateError> {
    sqlx::migrate!("../../migrations").run(pool).await
}
