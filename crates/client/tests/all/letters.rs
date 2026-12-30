use crate::host::{Host, PASSWORD, until};
use serde_json::json;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use vibesync::{AccountState, Fault, Known, SignUp};

type Letters = Arc<Mutex<Vec<String>>>;

async fn answer(link: TcpStream, letters: Letters) -> std::io::Result<()> {
    let mut link = BufReader::new(link);
    link.write_all(b"220 test\r\n").await?;
    let mut line = String::new();
    while link.read_line(&mut line).await? > 0 {
        let word = line[..4].to_uppercase();
        line.clear();
        if word == "DATA" {
            link.write_all(b"354 go\r\n").await?;
            let mut letter = String::new();
            while !letter.ends_with("\r\n.\r\n") {
                link.read_line(&mut letter).await?;
            }
            letters.lock().unwrap().push(letter);
        }
        link.write_all(b"250 fine\r\n").await?;
    }
    Ok(())
}

async fn mailbox() -> (u16, Letters) {
    let (door, letters) = (TcpListener::bind("127.0.0.1:0").await.unwrap(), Letters::default());
    let (port, all) = (door.local_addr().unwrap().port(), letters.clone());
    tokio::spawn(async move {
        while let Ok((link, _)) = door.accept().await {
            tokio::spawn(answer(link, all.clone()));
        }
    });
    (port, letters)
}

async fn letter(letters: &Letters, to: &str, subject: &str) -> String {
    let wanted = |text: &String| text.contains(&format!("To: {to}")) && text.contains(&format!("Subject: {subject}"));
    until(|| async { letters.lock().unwrap().iter().any(wanted) }).await;
    let mut letters = letters.lock().unwrap();
    let at = letters.iter().position(wanted).unwrap();
    letters.remove(at)
}

fn code(letter: &str) -> String {
    let is_code = |line: &&str| line.len() == 9 && line.as_bytes()[4] == b'-';
    letter.lines().find(is_code).unwrap().to_owned()
}

fn english(host: &Host, name: &str) -> SignUp {
    SignUp { lang: "en".into(), ..host.sign_up(name, "") }
}

#[tokio::test(flavor = "multi_thread")]
async fn letters_confirm_invite_and_prove() {
    let host = Host::start().await;
    let (anna, _) = host.person("anna").await;
    let raw = host.raw("anna").await;
    let (port, letters) = mailbox().await;
    raw.post("/admin/rules", json!({ "name": "T", "entry": "open", "confirm": true, "limit": 1 << 20, "address": "https://sync.example.com" })).await;
    raw.post("/admin/post", json!({ "way": "smtp", "from": "Sync <sync@example.com>", "host": "127.0.0.1", "port": port, "safety": "none" })).await;
    raw.post("/admin/post/test", json!({})).await;
    letter(&letters, "anna@example.com", "Testmail").await;
    let (ben, _) = host.device("ben");
    assert_eq!(ben.sign_up(english(&host, "ben")).await.unwrap().state, AccountState::Confirm);
    let first = ben.sign_in(&host.url, "ben@example.com", PASSWORD).await;
    assert_eq!(first.unwrap_err().fault(), Some(Fault::State));
    letter(&letters, "ben@example.com", "Confirm").await;
    let (eve, _) = host.device("eve");
    eve.sign_up(SignUp { password: "Passwort von Eve".into(), ..english(&host, "ben") }).await.unwrap();
    let stolen = code(&letter(&letters, "ben@example.com", "Confirm").await);
    assert_eq!(ben.confirm(&host.url, "ben@example.com", PASSWORD, &stolen).await.unwrap_err().fault(), Some(Fault::Code));
    ben.sign_up(english(&host, "ben")).await.unwrap();
    let mail = code(&letter(&letters, "ben@example.com", "Confirm").await);
    assert_eq!(ben.confirm(&host.url, "ben@example.com", PASSWORD, "AAAA-AAAA").await.unwrap_err().fault(), Some(Fault::Code));
    assert_eq!(ben.confirm(&host.url, "ben@example.com", PASSWORD, &mail.to_lowercase()).await.unwrap(), AccountState::Active);
    ben.sign_in(&host.url, "ben@example.com", PASSWORD).await.unwrap();
    assert_eq!(ben.sign_up(english(&host, "ben")).await.unwrap().state, AccountState::Confirm);
    letter(&letters, "ben@example.com", "You already").await;
    let space = anna.make_space("Geheimer Titel", "x").await.unwrap();
    let contact = anna.find_person("ben@example.com").await.unwrap();
    anna.add_member(&space, &contact, vibesync::Role::Editor).await.unwrap();
    let mail = letter(&letters, "ben@example.com", "Someone wants").await;
    assert!(mail.contains("anna@example.com") && !mail.contains("Geheimer"));
    ben.mail_code().await.unwrap();
    let mail = code(&letter(&letters, "ben@example.com", "Your security").await);
    ben.change_password(Known::Mail(mail), "ein anderes Passwort").await.unwrap();
    raw.post("/admin/tickets", json!({ "email": "cem@example.com", "uses": 1, "days": 1 })).await;
    assert!(letter(&letters, "cem@example.com", "Einladung").await.contains("https://sync.example.com/register#"));
    raw.post("/admin/rules", json!({ "name": "T", "entry": "invite", "confirm": true, "limit": 1 << 20, "address": "https://sync.example.com" }))
        .await;
    for name in ["ben", "nobody"] {
        assert_eq!(eve.sign_up(english(&host, name)).await.err().and_then(|error| error.fault()), Some(Fault::Code));
    }
    raw.post("/admin/post", json!({ "way": "smtp", "from": "Sync <sync@example.com>", "host": "127.0.0.1", "port": 1, "safety": "none" })).await;
    assert_eq!(raw.send("/admin/post/test", json!({})).await.1["error"], "mail");
}
