use crate::fault::{Fail, Result, need};
use crate::shared::App;
use crate::who::Admin;
use axum::Json;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::response::{IntoResponse, Response};
use rusqlite::{Connection, OpenFlags};
use std::collections::BTreeSet;
use std::time::UNIX_EPOCH;
use vibesync_talk::Fault;
use vibesync_talk::admin::Backup;

const KEEP: usize = 7;
const NEWEST: usize = 3;
const DAY: i64 = 86400;

fn is_name(name: &str) -> bool {
    name.strip_suffix(".db").is_some_and(|stem| !stem.is_empty() && stem.bytes().all(|byte| byte.is_ascii_digit() || byte == b'-'))
}

fn all(app: &App) -> Result<Vec<Backup>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(app.backups())?.flatten() {
        let (name, data) = (entry.file_name().to_string_lossy().into_owned(), entry.metadata()?);
        if is_name(&name) {
            let made = data.modified()?.duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs() as i64);
            out.push(Backup { name, size: data.len(), made });
        }
    }
    out.sort_by(|one, two| two.name.cmp(&one.name));
    Ok(out)
}

fn save(app: &App) -> Result<()> {
    let name = jiff::Timestamp::now().strftime("%Y-%m-%d-%H%M%S.db").to_string();
    let (part, path) = (app.backups().join(format!("{name}.part")), app.backups().join(&name));
    let _ = std::fs::remove_file(&part);
    let link = Connection::open_with_flags(app.config.data.join("vibesync.db"), OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    link.busy_timeout(std::time::Duration::from_secs(30))?;
    link.execute("VACUUM INTO ?1", [part.to_string_lossy()])?;
    crate::people::renew(&Connection::open(&part)?)?;
    std::fs::rename(part, path)?;
    for old in surplus(all(app)?.into_iter().map(|backup| backup.name)) {
        std::fs::remove_file(app.backups().join(old))?;
    }
    Ok(())
}

fn surplus(names: impl Iterator<Item = String>) -> Vec<String> {
    let (mut days, mut out) = (BTreeSet::new(), Vec::new());
    for (at, name) in names.enumerate() {
        let is_new_day = days.len() < KEEP && days.insert(name.get(..10).unwrap_or_default().to_owned());
        if at >= NEWEST && !is_new_day {
            out.push(name);
        }
    }
    out
}

async fn aside<T: Send + 'static>(app: &App, job: impl FnOnce(&App) -> Result<T> + Send + 'static) -> Result<T> {
    let app = app.clone();
    tokio::task::spawn_blocking(move || job(&app)).await.map_err(|error| Fail::inside(&error))?
}

pub async fn daily(app: &App) -> Result<()> {
    let last = aside(app, all).await?.first().map_or(0, |backup| backup.made);
    if crate::db::now() - last >= DAY { aside(app, save).await } else { Ok(()) }
}

pub async fn list(State(app): State<App>, _: Admin) -> Result<Json<Vec<Backup>>> {
    aside(&app, all).await.map(Json)
}

pub async fn make(State(app): State<App>, _: Admin) -> Result<()> {
    app.gate.pass("backup", "", 6, std::time::Duration::from_secs(600))?;
    aside(&app, save).await
}

pub async fn load(State(app): State<App>, _: Admin, Path(name): Path<String>) -> Result<Response> {
    need(is_name(&name), Fault::Missing)?;
    let file = tokio::fs::File::open(app.backups().join(&name)).await.map_err(|_| Fault::Missing)?;
    let stream = futures_util::stream::unfold(file, |mut file| async {
        let mut part = vec![0; 256 * 1024];
        match tokio::io::AsyncReadExt::read(&mut file, &mut part).await {
            Ok(0) => None,
            Ok(count) => {
                part.truncate(count);
                Some((Ok(part), file))
            }
            Err(error) => Some((Err(error), file)),
        }
    });
    let head = [(CONTENT_TYPE, "application/octet-stream".into()), (CONTENT_DISPOSITION, format!("attachment; filename=\"vibesync-{name}\""))];
    Ok((head, Body::from_stream(stream)).into_response())
}

#[cfg(test)]
mod tests {
    use super::surplus;

    #[test]
    fn many_manual_backups_do_not_push_out_the_daily_ones() {
        let day = |day: u32, hour: u32| format!("2026-12-{day:02}-{hour:02}0000.db");
        let names = (0..9).rev().map(|hour| day(30, hour)).chain((20..30).rev().map(|own| day(own, 1)));
        let gone = surplus(names);
        assert_eq!(gone.iter().filter(|name| name.contains("-30-")).count(), 6);
        assert!(!gone.contains(&day(24, 1)) && gone.contains(&day(23, 1)));
    }
}
