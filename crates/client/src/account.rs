use crate::api::Api;
use crate::error::{Error, Result};
use crate::sync::Sync;
use crate::vault::Kept;
use vibesync_keys::{Bytes, Kdf, Person, Rescue, create, fingerprint, relock, rescue, stretch, unlock};
use vibesync_talk::VERSION;
use vibesync_talk::account::*;

async fn blocking<T: Send + 'static>(job: impl FnOnce() -> vibesync_keys::Result<T> + Send + 'static) -> Result<T> {
    Ok(tokio::task::spawn_blocking(job).await.map_err(Error::local)??)
}

pub struct Joined {
    pub state: State,
    pub rescue: String,
}

pub struct SignUp {
    pub server: String,
    pub email: String,
    pub name: String,
    pub password: String,
    pub lang: String,
    pub code: String,
}

impl Sync {
    pub async fn about(&self, server: &str) -> Result<About> {
        let api = Api::new(server, None)?;
        self.run(async move {
            let about: About = api.get("/about").await?;
            if about.vibesync == VERSION { Ok(about) } else { Err(Error::Old) }
        })
        .await
    }

    pub async fn sign_up(&self, new: SignUp) -> Result<Joined> {
        let api = Api::new(&new.server, None)?;
        self.run(async move {
            let password = new.password;
            let fresh = blocking(move || create(&password)).await?;
            let register = Register { email: new.email, name: new.name, locks: fresh.locks, lang: new.lang, code: new.code };
            let done: Registered = api.ask("/register", &register).await?;
            Ok(Joined { state: done.state, rescue: fresh.rescue.text() })
        })
        .await
    }

    pub async fn confirm(&self, server: &str, email: &str, password: &str, code: &str) -> Result<State> {
        let (api, email, password, code) = (Api::new(server, None)?, email.to_owned(), password.to_owned(), code.to_owned());
        self.run(async move {
            let kdf: Kdf = api.ask("/start", &Email { email: email.clone() }).await?;
            let keys = blocking(move || stretch(&password, &kdf)).await?;
            let confirm = Confirm { email, auth: Bytes(keys.auth.bytes().to_vec()), code };
            Ok(api.ask::<Registered>("/confirm", &confirm).await?.state)
        })
        .await
    }

    pub async fn sign_in(&self, server: &str, email: &str, password: &str) -> Result<Me> {
        let (api, email, password) = (Api::new(server, None)?, email.to_owned(), password.to_owned());
        let device = self.0.setup.device();
        let kept = self.run(async move {
            let kdf: Kdf = api.ask("/start", &Email { email: email.clone() }).await?;
            let keys = blocking(move || stretch(&password, &kdf)).await?;
            let login = Login { email, auth: Bytes(keys.auth.bytes().to_vec()), device };
            let session: Session = api.ask("/login", &login).await?;
            let person = unlock(&keys, &session.secret)?;
            if person.public() != session.me.public {
                return Err(Error::KeyChanged);
            }
            Ok(Kept { server: api.base, token: session.token, person: Bytes(person.secret().to_vec()), me: session.me })
        });
        let kept = kept.await?;
        let me = kept.me.clone();
        self.0.enter(Some(kept))?;
        Ok(me)
    }

    pub async fn sign_out(&self) -> Result<()> {
        let login = self.login()?;
        login.persist(&[])?;
        self.0.enter(None)?;
        let _ = self.run(async move { login.api.tell("/me/logout", &()).await }).await;
        Ok(())
    }

    pub async fn rescue(&self, server: &str, email: &str, key: &str, password: &str) -> Result<String> {
        let (api, email, password) = (Api::new(server, None)?, email.to_owned(), password.to_owned());
        let key = Rescue::parse(key)?;
        self.run(async move {
            let ask = |locks| vibesync_talk::account::Rescue { email: email.clone(), proof: Bytes(key.proof().bytes().to_vec()), locks };
            let rescued: Rescued = api.ask("/rescue", &ask(None)).await?;
            let person = rescue(&key, &rescued.secret)?;
            let fresh = blocking(move || relock(person, &password)).await?;
            let _: Rescued = api.ask("/rescue", &ask(Some(fresh.locks))).await?;
            Ok(fresh.rescue.text())
        })
        .await
    }

    pub async fn mail_code(&self) -> Result<()> {
        let login = self.login()?;
        self.run(async move { login.api.tell("/me/code", &()).await }).await
    }

    pub async fn change_password(&self, proof: Known, password: &str) -> Result<String> {
        let (login, password) = (self.login()?, password.to_owned());
        self.run(async move {
            let proof = proof.prove(&login.api, &login.me().email).await?;
            let person = Person::from_slice(&login.kept.person)?;
            let fresh = blocking(move || relock(person, &password)).await?;
            login.api.tell("/me/locks", &Relock { proof, locks: fresh.locks }).await?;
            Ok(fresh.rescue.text())
        })
        .await
    }

    pub fn fingerprint(&self) -> Option<String> {
        self.me().map(|me| fingerprint(&me.public))
    }
}

pub enum Known {
    Password(String),
    Mail(String),
    Nothing,
}

impl Known {
    async fn prove(self, api: &Api, email: &str) -> Result<Proof> {
        Ok(match self {
            Self::Password(password) => {
                let kdf: Kdf = api.ask("/start", &Email { email: email.into() }).await?;
                Proof::Password(Bytes(blocking(move || stretch(&password, &kdf)).await?.auth.bytes().to_vec()))
            }
            Self::Mail(code) => Proof::Mail(code),
            Self::Nothing => Proof::Device,
        })
    }
}
