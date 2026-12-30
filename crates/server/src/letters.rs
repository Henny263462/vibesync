use crate::people::Person;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Letter {
    pub to: String,
    pub subject: String,
    pub text: String,
    pub code: Option<String>,
    pub path: Option<(String, String)>,
}

fn pick(lang: &str, de: &str, en: &str) -> String {
    if lang == "de" { de.into() } else { en.into() }
}

fn grouped(code: &str) -> String {
    code.as_bytes().chunks(4).map(String::from_utf8_lossy).collect::<Vec<_>>().join("-")
}

impl Letter {
    fn new(to: &str, subject: String, text: String) -> Self {
        Self { to: to.into(), subject, text, code: None, path: None }
    }

    pub fn confirm(to: &str, lang: &str, code: &str) -> Self {
        let subject = pick(lang, "Bestätige deine E-Mail-Adresse", "Confirm your e-mail address");
        let text = pick(
            lang,
            "Gib diesen Code ein, um dein Konto fertig einzurichten. Er gilt eine Stunde. Wenn du dich nicht registriert hast, musst du nichts tun.",
            "Enter this code to finish your account. It is valid for one hour. If you did not sign up, you do not have to do anything.",
        );
        Self { code: Some(grouped(code)), ..Self::new(to, subject, text) }
    }

    pub fn already(person: &Person) -> Self {
        let subject = pick(&person.lang, "Du hast schon ein Konto", "You already have an account");
        let text = pick(
            &person.lang,
            "Jemand wollte mit deiner Adresse ein neues Konto anlegen. Du hast aber schon eins und kannst dich einfach anmelden. Wenn du das nicht warst, musst du nichts tun.",
            "Someone tried to create a new account with your address. You already have one and can simply sign in. If this was not you, you do not have to do anything.",
        );
        let button = pick(&person.lang, "Anmelden", "Sign in");
        Self { path: Some((button, "/login".into())), ..Self::new(&person.email, subject, text) }
    }

    pub fn proof(person: &Person, code: &str) -> Self {
        let subject = pick(&person.lang, "Dein Sicherheitscode", "Your security code");
        let text = pick(
            &person.lang,
            "Mit diesem Code änderst du dein Passwort oder löschst dein Konto. Gib ihn niemandem weiter. Er gilt eine Stunde.",
            "This code changes your password or deletes your account. Do not give it to anyone. It is valid for one hour.",
        );
        Self { code: Some(grouped(code)), ..Self::new(&person.email, subject, text) }
    }

    pub fn request(to: &str, lang: &str, email: &str) -> Self {
        let subject = pick(lang, "Neue Anfrage für ein Konto", "New request for an account");
        let text = pick(lang, "möchte ein Konto auf deinem Server.", "would like an account on your server.");
        let button = pick(lang, "Anfrage ansehen", "See the request");
        Self { path: Some((button, "/people".into())), ..Self::new(to, subject, format!("{email} {text}")) }
    }

    pub fn approved(person: &Person) -> Self {
        let subject = pick(&person.lang, "Dein Konto ist bereit", "Your account is ready");
        let text =
            pick(&person.lang, "Deine Anfrage wurde angenommen. Du kannst dich jetzt anmelden.", "Your request was accepted. You can sign in now.");
        let button = pick(&person.lang, "Anmelden", "Sign in");
        Self { path: Some((button, "/login".into())), ..Self::new(&person.email, subject, text) }
    }

    pub fn ticket(to: &str, from: &Person, code: &str) -> Self {
        let subject = pick(&from.lang, "Einladung zu VibeSync", "Invitation to VibeSync");
        let text = pick(
            &from.lang,
            "lädt dich ein, ein Konto anzulegen. Damit gleichst du deine Vibe-Apps ab und arbeitest mit anderen zusammen.",
            "invites you to create an account. It keeps your Vibe apps in sync and lets you work with others.",
        );
        let button = pick(&from.lang, "Konto anlegen", "Create account");
        Self { path: Some((button, format!("/register#{code}"))), ..Self::new(to, subject, format!("{} {text}", from.email)) }
    }

    pub fn shared(to: &Person, from: &Person) -> Self {
        let subject = pick(&to.lang, "Jemand möchte etwas mit dir teilen", "Someone wants to share something with you");
        let text = pick(
            &to.lang,
            "möchte mit dir zusammenarbeiten. Was es ist, siehst du erst nach dem Anmelden, weil der Server es nicht lesen kann.",
            "wants to work with you. You see what it is after signing in, because the server cannot read it.",
        );
        let button = pick(&to.lang, "Ansehen", "Take a look");
        Self { path: Some((button, "/".into())), ..Self::new(&to.email, subject, format!("{} {text}", from.email)) }
    }

    pub fn test(to: &str, lang: &str) -> Self {
        let subject = pick(lang, "Testmail von VibeSync", "Test mail from VibeSync");
        let text = pick(lang, "Der Mailversand funktioniert.", "Sending mail works.");
        Self::new(to, subject, text)
    }

    pub fn plain(&self, address: &str) -> String {
        let mut out = self.text.clone();
        if let Some(code) = &self.code {
            out += &format!("\n\n{code}");
        }
        if let Some((button, path)) = self.path.as_ref().filter(|_| !address.is_empty()) {
            out += &format!("\n\n{button}: {address}{path}");
        }
        out
    }

    pub fn html(&self, address: &str) -> String {
        let mut body =
            format!("<h1 style=\"margin:0 0 12px;font-size:22px\">{}</h1><p style=\"margin:0\">{}</p>", safe(&self.subject), safe(&self.text));
        if let Some(code) = &self.code {
            body += &format!("<p style=\"margin:24px 0 0;font-size:28px;font-weight:650;letter-spacing:2px\">{}</p>", safe(code));
        }
        if let Some((button, path)) = self.path.as_ref().filter(|_| !address.is_empty()) {
            let style =
                "display:inline-block;background:#c94817;color:#fff;font-weight:600;padding:12px 20px;border-radius:10px;text-decoration:none";
            body +=
                &format!("<p style=\"margin:24px 0 0\"><a href=\"{}\" style=\"{style}\">{}</a></p>", safe(&format!("{address}{path}")), safe(button));
        }
        let style = "max-width:520px;margin:0 auto;padding:32px 24px;font:16px/1.6 system-ui,sans-serif;color:#17181b";
        format!("<!DOCTYPE html><html><body style=\"margin:0;background:#fff\"><div style=\"{style}\">{body}</div></body></html>")
    }
}

fn safe(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_show_the_code_and_escape_names() {
        let letter = Letter::confirm("a@b.de", "de", "ABCD1234");
        assert!(letter.plain("").contains("ABCD-1234") && letter.html("").contains("ABCD-1234"));
        let letter = Letter::request("a@b.de", "en", "<x>@b.de");
        assert!(letter.html("https://s.de").contains("&lt;x&gt;@b.de") && letter.html("https://s.de").contains("https://s.de/people"));
        assert!(!letter.html("").contains("href"));
    }
}
