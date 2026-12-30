use crate::fault::{Result, need};
use crate::members;
use crate::shared::App;
use crate::spaces::may;
use crate::who::Who;
use axum::body::Bytes;
use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::response::Response;
use futures_util::stream::SplitSink;
use futures_util::{SinkExt, StreamExt};
use std::collections::HashSet;
use std::sync::atomic::Ordering;
use std::time::Duration;
use vibesync_talk::live::{Down, Up};
use vibesync_talk::space::Role;
use vibesync_talk::{Fault, MOST_SAY, pack, unpack};

const QUIET: Duration = Duration::from_secs(70);
const MOST: usize = 40;

pub async fn open(State(app): State<App>, who: Who, socket: WebSocketUpgrade) -> Result<Response> {
    need(app.hub.count(who.user) < MOST, Fault::Often)?;
    let most = MOST_SAY + 1024;
    Ok(socket.max_message_size(most).max_frame_size(most).on_upgrade(move |socket| talk(app, who, socket)))
}

async fn say(out: &mut SplitSink<WebSocket, Message>, data: Bytes) -> bool {
    matches!(tokio::time::timeout(QUIET, out.send(Message::Binary(data))).await, Ok(Ok(())))
}

async fn talk(app: App, who: Who, socket: WebSocket) {
    let (peer, mut waiting, load) = app.hub.join(who.user, who.device);
    app.hub.recheck(&app, who.user);
    let (mut out, mut incoming) = socket.split();
    let mut said = HashSet::new();
    if say(&mut out, pack(&Down::Hello { peer }).into()).await {
        loop {
            tokio::select! {
                next = waiting.recv() => {
                    let Some(data) = next else { break };
                    let size = data.len();
                    if !say(&mut out, data).await { break }
                    load.fetch_sub(size, Ordering::Relaxed);
                }
                next = tokio::time::timeout(QUIET, incoming.next()) => match next {
                    Ok(Some(Ok(Message::Binary(data)))) => match unpack::<Up>(&data) {
                        Some(Up::Beat {}) => {
                            if !say(&mut out, pack(&Down::Beat {}).into()).await { break }
                        }
                        Some(Up::Say { space, epoch, data }) => {
                            let down = Down::Said { space: space.clone(), peer, user: who.user, epoch, data };
                            if app.gate.pass("say", &peer.to_string(), 400, Duration::from_secs(10)).is_ok() && relay(&app, who, peer, &space, &down).await {
                                said.insert(space);
                            }
                        }
                        None => break,
                    },
                    Ok(Some(Ok(Message::Ping(_) | Message::Pong(_)))) => {}
                    _ => break,
                },
            }
        }
    }
    app.hub.leave(&app, peer, said).await;
}

async fn relay(app: &App, who: Who, peer: u64, space: &str, down: &Down) -> bool {
    let id = space.to_owned();
    let users = app.db.run(move |db| {
        may(db, &id, who.user, Role::Viewer)?;
        members::ids(db, &id)
    });
    match users.await {
        Ok(users) => {
            app.hub.send(&users, Some(peer), down);
            true
        }
        Err(_) => false,
    }
}
