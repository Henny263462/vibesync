use crate::fault::{Fail, Result};
use crate::shared::App;
use crate::who::Who;
use axum::extract::{Request, State};
use axum::http::header::CONTENT_LENGTH;
use axum::middleware::Next;
use axum::response::Response;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use vibesync_talk::Fault;

const MEGA: u64 = 1024 * 1024;
const ALL: usize = 288;
const EACH: usize = 72;
const LEAST: u64 = 8;
const PATIENCE: Duration = Duration::from_secs(60);
const LONGEST: Duration = Duration::from_secs(600);

pub struct Load {
    all: Arc<Semaphore>,
    people: Mutex<HashMap<i64, Arc<Semaphore>>>,
}

impl Default for Load {
    fn default() -> Self {
        Self { all: Arc::new(Semaphore::new(ALL)), people: Mutex::default() }
    }
}

impl Load {
    fn person(&self, user: i64) -> Arc<Semaphore> {
        let mut people = self.people.lock().unwrap_or_else(|broken| broken.into_inner());
        people.retain(|_, own| Arc::strong_count(own) > 1);
        people.entry(user).or_insert_with(|| Arc::new(Semaphore::new(EACH))).clone()
    }

    async fn enter(&self, user: i64, size: u64) -> Result<(OwnedSemaphorePermit, OwnedSemaphorePermit, Arc<Semaphore>)> {
        let own = self.person(user);
        let share = u32::try_from(size.div_ceil(MEGA).clamp(LEAST, EACH as u64)).unwrap_or(LEAST as u32);
        let both = async {
            let first = own.clone().acquire_many_owned(share).await;
            Some((first.ok()?, self.all.clone().acquire_many_owned(share).await.ok()?))
        };
        let (first, second) = tokio::time::timeout(PATIENCE, both).await.ok().flatten().ok_or(Fault::Often)?;
        Ok((first, second, own))
    }
}

pub async fn share(State(app): State<App>, who: Who, request: Request, next: Next) -> Result<Response> {
    let size = request.headers().get(CONTENT_LENGTH).and_then(|size| size.to_str().ok()?.parse().ok());
    let has_none = request.method() == axum::http::Method::GET;
    let _held = app.load.enter(who.user, size.unwrap_or(if has_none { 0 } else { u64::MAX })).await?;
    tokio::time::timeout(LONGEST, next.run(request)).await.map_err(|_| Fail::from(Fault::Often))
}
