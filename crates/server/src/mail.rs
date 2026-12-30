use crate::fault::{Fail, Result};
use crate::letters::Letter;
use crate::rules::{post, post_secret, rules};
use crate::shared::App;
use lettre::message::{Mailbox, MultiPart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use serde_json::json;
use std::time::Duration;
use vibesync_talk::Fault;
use vibesync_talk::admin::{Post, Safety, Way};

const RESEND: &str = "https://api.resend.com/emails";

fn wrong(error: impl std::fmt::Display) -> Fail {
    Fail::with(Fault::Mail, error)
}

async fn by_smtp(post: &Post, secret: String, letter: &Letter, address: &str) -> Result<()> {
    let to: Mailbox = letter.to.parse().map_err(wrong)?;
    let from: Mailbox = post.from.parse().map_err(wrong)?;
    let body = MultiPart::alternative_plain_html(letter.plain(address), letter.html(address));
    let message = Message::builder().from(from).to(to).subject(&letter.subject).multipart(body).map_err(wrong)?;
    let mut server = match post.safety {
        Safety::Tls => AsyncSmtpTransport::<Tokio1Executor>::relay(&post.host).map_err(wrong)?,
        Safety::Starttls => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&post.host).map_err(wrong)?,
        Safety::None => AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&post.host),
    };
    server = server.port(post.port).timeout(Some(Duration::from_secs(20)));
    if !post.user.is_empty() {
        server = server.credentials(Credentials::new(post.user.clone(), secret));
    }
    server.build().send(message).await.map_err(wrong)?;
    Ok(())
}

async fn by_resend(app: &App, post: &Post, secret: String, letter: &Letter, address: &str) -> Result<()> {
    let body = json!({
        "from": post.from,
        "to": [letter.to],
        "subject": letter.subject,
        "text": letter.plain(address),
        "html": letter.html(address),
    });
    let answer = app.web.post(RESEND).bearer_auth(secret).json(&body).send().await.map_err(wrong)?;
    if answer.status().is_success() {
        return Ok(());
    }
    let status = answer.status();
    let said: serde_json::Value = answer.json().await.unwrap_or_default();
    Err(wrong(format!("{status}: {}", said["message"].as_str().unwrap_or("Resend"))))
}

impl App {
    pub async fn send(&self, letter: &Letter) -> Result<()> {
        let app = self.clone();
        let (post, secret, address) = self.db.run(move |db| Ok((post(db)?, post_secret(db, &app.key)?, rules(db)?.address))).await?;
        match post.way {
            Way::None => Ok(()),
            Way::Smtp => by_smtp(&post, secret, letter, &address).await,
            Way::Resend => by_resend(self, &post, secret, letter, &address).await,
        }
    }

    pub fn send_later(&self, letters: Vec<Letter>) {
        if letters.is_empty() {
            return;
        }
        let app = self.clone();
        tokio::spawn(async move {
            for letter in letters {
                if let Err(fail) = app.send(&letter).await {
                    tracing::warn!("A mail was not sent: {}", fail.text.unwrap_or_default());
                }
            }
        });
    }
}
