use crate::error::{Error, Result};
use crate::event::{Event, State};
use crate::login::Login;
use crate::sync::Inner;
use crate::trade::Trade;
use futures_util::{SinkExt, StreamExt};
use rustls::ClientConfig;
use rustls_platform_verifier::BuilderVerifierExt;
use std::sync::{Arc, Weak};
use std::time::Duration;
use tokio::sync::mpsc::unbounded_channel;
use tokio::time::{Instant, sleep, sleep_until, timeout};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{Error as Broken, Message, protocol::WebSocketConfig};
use tokio_tungstenite::{Connector, connect_async_tls_with_config};
use vibesync_talk::live::{Down, Up};
use vibesync_talk::{Fault, pack, unpack};

const GATHER: Duration = Duration::from_millis(40);
const BEAT: Duration = Duration::from_secs(25);
const QUIET: Duration = Duration::from_secs(60);
const LONGEST: Duration = Duration::from_secs(30);

type Line = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn connect(login: &Login) -> Result<Line> {
    let offline = |error: Broken| match error {
        Broken::Http(answer) if answer.status() == 401 => Error::Refused(Fault::Login, None),
        other => Error::Offline(other.to_string()),
    };
    let address = format!("{}/api/live", login.api.base.replacen("http", "ws", 1));
    let mut request = address.into_client_request().map_err(offline)?;
    let bearer = format!("Bearer {}", login.kept.token).parse().map_err(|_| Error::SignedOut)?;
    request.headers_mut().insert("authorization", bearer);
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = ClientConfig::builder_with_provider(provider).with_safe_default_protocol_versions();
    let config = config.and_then(|config| config.with_platform_verifier()).map_err(|error| Error::Offline(error.to_string()))?;
    let secure = Connector::Rustls(Arc::new(config.with_no_client_auth()));
    let limits = WebSocketConfig::default().max_message_size(Some(80 << 20)).max_frame_size(Some(80 << 20));
    let open = connect_async_tls_with_config(request, Some(limits), true, Some(secure));
    let done = timeout(Duration::from_secs(15), open).await.map_err(|_| Error::Offline("no answer".into()))?;
    Ok(done.map_err(offline)?.0)
}

pub(crate) async fn run(inner: Weak<Inner>, login: Arc<Login>) {
    let mut wait = Duration::from_secs(1);
    loop {
        let Some(events) = inner.upgrade().map(|inner| inner.events.clone()) else { return };
        let trade = Trade { login: &login, events: &events };
        let set = |state| inner.upgrade().map(|inner| inner.set_state(state));
        set(State::Working);
        let started = Instant::now();
        let ended = match connect(&login).await {
            Ok(line) => talk(&inner, &trade, line).await,
            Err(Error::Refused(fault, text)) => Err(Error::Refused(fault, text)),
            Err(_) => trade.all().await,
        };
        login.set_line(None);
        trade.note_peer(0);
        if ended.as_ref().err().and_then(Error::fault) == Some(Fault::Login) {
            if let Some(inner) = inner.upgrade() {
                inner.lost(&login);
            }
            return;
        }
        if let Err(error) = &ended {
            tracing::debug!("sync paused: {error}");
        }
        set(State::Offline);
        wait = if started.elapsed() > QUIET { Duration::from_secs(1) } else { (wait * 2).min(LONGEST) };
        let _ = login.persist(&[]);
        let pause = Instant::now() + wait;
        loop {
            tokio::select! {
                () = sleep_until(pause) => break,
                () = login.again.notified() => break,
                () = login.wake.notified() => {
                    sleep(GATHER).await;
                    let _ = login.persist(&[]);
                }
            }
        }
    }
}

async fn talk(inner: &Weak<Inner>, trade: &Trade<'_>, line: Line) -> Result<()> {
    let (mut out, mut incoming) = line.split();
    let (say, mut said) = unbounded_channel();
    let broken = |error: Broken| Error::Offline(error.to_string());
    let (mut beat, mut heard) = (tokio::time::interval(BEAT), Instant::now());
    let mut push_at: Option<Instant> = None;
    let mut retry = tokio::time::interval(QUIET);
    retry.reset();
    loop {
        let push = async {
            match push_at {
                Some(at) => sleep_until(at).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            next = incoming.next() => {
                let next = next.ok_or_else(|| Error::Offline("closed".into()))?.map_err(broken)?;
                heard = Instant::now();
                let Message::Binary(data) = next else { continue };
                match unpack::<Down>(&data) {
                    Some(Down::Hello { peer }) => {
                        trade.note_peer(peer);
                        trade.all().await?;
                        trade.login.set_line(Some(say.clone()));
                        if let Some(inner) = inner.upgrade() {
                            inner.set_state(State::Live);
                        }
                    }
                    Some(Down::Changes { space, prev, changes }) => trade.hear(&space, prev, &changes).await?,
                    Some(Down::Spaces {}) => trade.all().await?,
                    Some(Down::Said { space, peer, user, epoch, data }) => {
                        if let Ok(data) = trade.login.hear(&space, epoch, &data) {
                            let _ = trade.events.send(Event::Said { space, peer, user, data });
                        }
                    }
                    Some(Down::Gone { peer }) => drop(trade.events.send(Event::Gone { peer })),
                    Some(Down::Beat {}) | None => {}
                }
            }
            () = trade.login.wake.notified() => push_at = push_at.or(Some(Instant::now() + GATHER)),
            () = trade.login.again.notified() => trade.all().await?,
            () = push => {
                push_at = None;
                trade.push().await?;
            }
            Some(up) = said.recv() => out.send(Message::Binary(pack(&up).into())).await.map_err(broken)?,
            _ = retry.tick() => {
                if !trade.login.is_sent() {
                    trade.push().await?;
                }
            }
            _ = beat.tick() => {
                if heard.elapsed() > QUIET {
                    return Err(Error::Offline("quiet".into()));
                }
                out.send(Message::Binary(pack(&Up::Beat {}).into())).await.map_err(broken)?;
                if inner.strong_count() == 0 {
                    return Ok(());
                }
            }
        }
    }
}
