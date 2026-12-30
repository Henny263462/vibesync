mod accounts;
mod admin;
mod backups;
mod blobs;
mod changes;
mod chores;
mod codes;
mod config;
mod db;
mod fault;
mod gate;
mod hub;
mod letters;
mod links;
mod live;
mod load;
mod mail;
mod me;
mod members;
mod packed;
mod people;
mod routes;
mod rules;
mod shared;
mod spaces;
mod tickets;
mod web;
mod who;

pub use config::Config;

use anyhow::{Context, Result, ensure};
use shared::App;
use std::net::SocketAddr;
use tokio::net::TcpListener;

pub async fn serve(listener: TcpListener, config: Config) -> Result<()> {
    let app = App::open(config)?;
    people::announce(&app).await?;
    blobs::tidy(&app);
    let chores = tokio::spawn(chores::run(app.clone()));
    let routes = routes::all(app).into_make_service_with_connect_info::<SocketAddr>();
    axum::serve(listener, routes).with_graceful_shutdown(stop()).await?;
    chores.abort();
    Ok(())
}

async fn stop() {
    #[cfg(unix)]
    {
        let mut end = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("signals work");
        tokio::select! { _ = end.recv() => {}, _ = tokio::signal::ctrl_c() => {} }
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
    tokio::spawn(async {
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        std::process::exit(0);
    });
}

pub async fn health(config: &Config) -> Result<()> {
    let address = format!("http://127.0.0.1:{}/api/about", config.listen.port());
    let answer = reqwest::get(address).await.context("no answer")?;
    ensure!(answer.status().is_success(), "status {}", answer.status());
    Ok(())
}
