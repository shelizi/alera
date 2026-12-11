use alera_cloud::{
    database::{require_hosted_postgres, validate_postgres_url, DeploymentMode, StartupSelection},
    maintenance, router, AppConfig, AppState,
};
use anyhow::Context;
use sqlx::postgres::PgPoolOptions;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .init();
    let mut args = std::env::args().skip(1);
    let command = args.next();
    let legacy_private = command.as_deref() == Some("private");
    let selection = StartupSelection::from_env(legacy_private)?;
    selection.require_supported()?;
    match command.as_deref() {
        Some("private") => return alera_cloud::private::run(args.collect()).await,
        Some(_) => anyhow::bail!("unknown command; use alera-cloud private help"),
        None if selection.mode == DeploymentMode::Private => {
            return alera_cloud::private::run(vec!["serve".to_owned()]).await
        }
        None => {}
    }
    let config = AppConfig::from_env()?;
    validate_postgres_url(&config.database_url)?;
    let bind = config.bind;
    let pool = PgPoolOptions::new()
        .max_connections(10)
        .acquire_timeout(config.http_timeout)
        .connect(&config.database_url)
        .await
        .context("connect to PostgreSQL")?;
    require_hosted_postgres(&pool).await?;
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .context("apply PostgreSQL migrations")?;
    maintenance::run_once(&pool)
        .await
        .context("run startup cleanup")?;
    let maintenance_task = maintenance::spawn(pool.clone());
    let state = AppState::from_config(pool.clone(), config)?;
    let listener = tokio::net::TcpListener::bind(bind)
        .await
        .with_context(|| format!("bind {bind}"))?;
    tracing::info!(address = %bind, "Alera cloud backend listening");
    axum::serve(listener, router(state))
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("serve HTTP")?;
    maintenance_task.abort();
    pool.close().await;
    Ok(())
}

async fn shutdown_signal() {
    if let Err(error) = tokio::signal::ctrl_c().await {
        tracing::error!(error = %error, "failed to install shutdown signal handler");
    }
}
