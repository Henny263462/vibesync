use crate::db::now;
use crate::shared::App;
use std::time::Duration;

const HOUR: Duration = Duration::from_secs(3600);
const FORGET: i64 = 180 * 86400;
const UNCONFIRMED: i64 = 2 * 86400;

pub async fn run(app: App) {
    loop {
        let cleaned = app.db.run(|db| {
            db.execute("DELETE FROM codes WHERE ends < ?1", [now()])?;
            db.execute("DELETE FROM tickets WHERE ends < ?1", [now()])?;
            db.execute("DELETE FROM links WHERE ends < ?1", [now()])?;
            db.execute("DELETE FROM devices WHERE seen < ?1", [now() - FORGET])?;
            db.execute("DELETE FROM devices WHERE app = 'web' AND seen < ?1", [now() - 86400])?;
            db.execute("DELETE FROM users WHERE state = 'confirm' AND made < ?1", [now() - UNCONFIRMED])?;
            Ok(())
        });
        for (name, done) in [("cleaning", cleaned.await), ("purge", crate::blobs::purge(&app).await), ("backup", crate::backups::daily(&app).await)] {
            if let Err(fail) = done {
                tracing::error!("The {name} failed: {:?}", fail.fault);
            }
        }
        tokio::time::sleep(HOUR).await;
    }
}
