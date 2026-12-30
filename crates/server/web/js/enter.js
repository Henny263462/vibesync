import { post } from "./api.js";
import { copy, field, form, h, button, check, save, say } from "./dom.js";
import { keys } from "./keys.js";
import { isStrong, signIn, state, stretched, weak } from "./session.js";
import { gate, go, link, more } from "./shell.js";
import { lang, t } from "./text.js";

let after = "/";
export const comeBack = (path) => (after = path);

const mail = () => field(t("E-Mail", "E-mail"), { name: "email", type: "email", autocomplete: "username" });
const fresh = (name) => field(name, { name: "password", type: "password", autocomplete: "new-password", minlength: 10 }, t("Mindestens 10 Zeichen", "At least 10 characters"));

export function login() {
  const entry = state.about.entry !== "closed" && link("/register", {}, t("Konto anlegen", "Create account"));
  const enter = async ({ email, password }) => {
    await signIn(email, password);
    go(after);
    after = "/";
  };
  const password = field(t("Passwort", "Password"), { name: "password", type: "password", autocomplete: "current-password" });
  return gate(
    t("Anmelden", "Sign in"),
    null,
    form(t("Anmelden", "Sign in"), enter, mail(), password),
    more(entry, link("/rescue", {}, t("Passwort vergessen", "Forgot password"))),
  );
}

export function showKey(text, done, next = t("Weiter", "Continue")) {
  const forward = button(next, done, "");
  forward.disabled = true;
  const tick = (event) => (forward.disabled = !event.target.checked);
  const file = () => {
    const lines = [state.about.name, location.origin, "", t("Rettungsschlüssel", "Rescue key"), text, ""];
    save(new Blob([lines.join("\r\n")], { type: "text/plain" }), t("VibeSync-Rettungsschlüssel.txt", "VibeSync-rescue-key.txt"));
  };
  return [
    h("p", { class: "key code" }, text),
    h("div", { class: "row" }, button(t("Kopieren", "Copy"), () => copy(text)), button(t("Als Datei speichern", "Save as file"), file)),
    check(t("Ich habe den Schlüssel sicher aufbewahrt.", "I have stored the key in a safe place."), { onchange: tick }),
    h("div", { class: "row" }, forward),
  ];
}

const keyTitle = () => t("Dein Rettungsschlüssel", "Your rescue key");
export const keyLead = () =>
  t(
    "Deine Inhalte sind so verschlüsselt, dass auch der Server sie nicht lesen kann. Vergisst du dein Passwort, hilft nur dieser Schlüssel. Du siehst ihn nur jetzt.",
    "Your content is encrypted so that even the server cannot read it. If you forget your password, only this key helps. You see it only now.",
  );

function replace(page) {
  document.body.replaceChildren(page);
  scrollTo(0, 0);
}

function finish(account) {
  if (account.state === "active") return signIn(account.email, account.password).then(() => go(after));
  if (account.state === "waiting") {
    return replace(
      gate(
        t("Anfrage gesendet", "Request sent"),
        t("Sobald ein Admin sie annimmt, kannst du dich anmelden.", "You can sign in as soon as an admin accepts it."),
        more(link("/login", {}, t("Zur Anmeldung", "To sign-in"))),
      ),
    );
  }
  return replace(confirm(account));
}

function confirm(account) {
  const send = async ({ code }) => {
    const done = await post("/confirm", { email: account.email, auth: await stretched(account.email, account.password), code });
    await finish({ ...account, state: done.state });
  };
  const again = async () => {
    await post("/register", account.request);
    say(t("Ein neuer Code ist unterwegs.", "A new code is on its way."));
  };
  return gate(
    t("Sieh in dein Postfach", "Check your inbox"),
    t(`Wir haben einen Code an ${account.email} geschickt.`, `We sent a code to ${account.email}.`),
    form(t("Bestätigen", "Confirm"), send, field(t("Code aus der E-Mail", "Code from the e-mail"), { name: "code", autocomplete: "one-time-code" })),
    more(!account.request.code && button(t("Code noch einmal senden", "Send the code again"), again, "light")),
  );
}

export function register() {
  const { setup, entry } = state.about;
  const ticket = location.hash.slice(1);
  if (entry === "closed" && !setup && !ticket) {
    const lead = t("Dieser Server nimmt gerade keine neuen Konten an.", "This server does not take new accounts at the moment.");
    return gate(t("Keine Anmeldung möglich", "Sign-up is closed"), lead, more(link("/login", {}, t("Anmelden", "Sign in"))));
  }
  const enter = async ({ email, name, password, code = ticket }) => {
    if (!isStrong(password)) throw weak();
    const { locks, rescue } = await keys("create", { password });
    const request = { email, name, locks, lang, code };
    const done = await post("/register", request);
    if (setup) state.about.setup = false;
    const account = { email: email.trim(), password, state: done.state, request };
    replace(gate(keyTitle(), keyLead(), showKey(rescue, () => finish(account))));
  };
  const code = setup
    ? field(t("Einrichtungscode", "Setup code"), { name: "code" }, t("Er steht im Protokoll des Servers.", "It is in the log of the server."))
    : entry === "invite" && !ticket && field(t("Einladungscode", "Invitation code"), { name: "code" });
  const lead = setup
    ? t("Leg zuerst das Admin-Konto an. Alles Weitere stellst du danach ein.", "Create the admin account first. You set up everything else afterwards.")
    : entry === "request" && !ticket && t("Ein Admin nimmt deine Anfrage an.", "An admin accepts your request.");
  return gate(
    setup ? t("VibeSync einrichten", "Set up VibeSync") : t("Konto anlegen", "Create account"),
    lead,
    form(
      t("Konto anlegen", "Create account"),
      enter,
      code,
      field(t("Name", "Name"), { name: "name", autocomplete: "name", maxlength: 60 }),
      mail(),
      fresh(t("Passwort", "Password")),
    ),
    more(!setup && link("/login", {}, t("Ich habe schon ein Konto", "I already have an account"))),
  );
}

export function rescue() {
  const enter = async ({ email, key, password }) => {
    if (!isStrong(password)) throw weak();
    const { proof } = await keys("rescue", { text: key });
    const { secret } = await post("/rescue", { email, proof }).catch((error) => {
      if (error.fault === "login") throw t("E-Mail oder Rettungsschlüssel stimmt nicht.", "The e-mail or rescue key is wrong.");
      throw error;
    });
    await keys("rescued", { secret });
    const next = await keys("relock", { password });
    await post("/rescue", { email, proof, locks: next.locks });
    replace(gate(t("Dein neuer Rettungsschlüssel", "Your new rescue key"), t("Der alte gilt nicht mehr.", "The old one is no longer valid."), showKey(next.rescue, () => signIn(email, password).then(() => go("/")))));
  };
  return gate(
    t("Passwort vergessen", "Forgot password"),
    t(
      "Bist du auf einem Gerät noch angemeldet? Dann ändere das Passwort dort in den Einstellungen. Sonst brauchst du deinen Rettungsschlüssel.",
      "Still signed in on a device? Then change the password in the settings there. Otherwise you need your rescue key.",
    ),
    form(t("Passwort ändern", "Change password"), enter, mail(), field(t("Rettungsschlüssel", "Rescue key"), { name: "key", class: "code" }), fresh(t("Neues Passwort", "New password"))),
    more(link("/login", {}, t("Zur Anmeldung", "To sign-in"))),
  );
}
