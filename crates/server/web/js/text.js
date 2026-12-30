const stored = localStorage.getItem("vibesync-language");
export const lang = stored || (navigator.language.startsWith("de") ? "de" : "en");
document.documentElement.lang = lang;

export const t = (de, en) => (lang === "de" ? de : en);

export function switchLanguage() {
  localStorage.setItem("vibesync-language", lang === "de" ? "en" : "de");
  location.reload();
}

const units = ["B", "KB", "MB", "GB", "TB"];

export function size(bytes) {
  const step = bytes < 1 ? 0 : Math.min(4, Math.floor(Math.log2(bytes) / 10));
  const value = bytes / 1024 ** step;
  return `${value.toLocaleString(lang, { maximumFractionDigits: value < 10 ? 1 : 0 })} ${units[step]}`;
}

export const day = (time) => new Date(time * 1000).toLocaleDateString(lang, { day: "numeric", month: "long", year: "numeric" });

export function ago(time) {
  const minutes = Math.round((time * 1000 - Date.now()) / 60000);
  if (minutes > -2) return t("gerade eben", "just now");
  const say = new Intl.RelativeTimeFormat(lang, { numeric: "auto" });
  if (minutes > -60) return say.format(minutes, "minute");
  if (minutes > -1440) return say.format(Math.round(minutes / 60), "hour");
  if (minutes > -43200) return say.format(Math.round(minutes / 1440), "day");
  return day(time);
}

export const roles = { owner: t("Eigentümer", "Owner"), editor: t("Darf bearbeiten", "Can edit"), viewer: t("Darf lesen", "Can view") };

export function trouble(error) {
  const known = {
    bad: t("Das passt so nicht. Prüfe deine Eingaben.", "That does not fit. Check what you entered."),
    closed: t("Dieser Server nimmt gerade keine neuen Konten an.", "This server does not take new accounts at the moment."),
    code: t("Der Code stimmt nicht oder ist abgelaufen.", "The code is wrong or has expired."),
    epoch: t("Jemand hat gerade etwas geändert. Versuch es noch einmal.", "Someone just changed something. Try again."),
    forbidden: t("Das darfst du hier nicht.", "You may not do that here."),
    full: t("Der Speicher ist voll.", "The storage is full."),
    large: t("Das ist zu groß.", "That is too large."),
    last_admin: t("Der Server braucht mindestens einen Admin.", "The server needs at least one admin."),
    login: t("E-Mail oder Passwort stimmt nicht.", "The e-mail or password is wrong."),
    mail: t("Die E-Mail konnte nicht gesendet werden.", "The e-mail could not be sent."),
    missing: t("Das gibt es nicht oder nicht mehr.", "This does not exist or no longer exists."),
    often: t("Zu viele Versuche. Warte ein paar Minuten.", "Too many attempts. Wait a few minutes."),
    server: t("Auf dem Server ist etwas schiefgegangen.", "Something went wrong on the server."),
    taken: t("Mit dieser Adresse gibt es schon ein Konto.", "There already is an account with this address."),
    offline: t("Der Server ist nicht erreichbar.", "The server cannot be reached."),
    keys: t("Der Schlüssel passt nicht. Vielleicht fehlt ein Zeichen.", "The key does not fit. Maybe a character is missing."),
  };
  const states = {
    waiting: t("Deine Anfrage wurde noch nicht angenommen.", "Your request has not been accepted yet."),
    confirm: t("Deine E-Mail-Adresse ist noch nicht bestätigt.", "Your e-mail address is not confirmed yet."),
    blocked: t("Dieses Konto ist gesperrt.", "This account is blocked."),
  };
  if (error.fault === "state") return states[error.text] || known.forbidden;
  if (error.fault === "mail" && error.text) return `${known.mail} ${error.text}`;
  if (!known[error.fault]) console.error(error);
  return known[error.fault] || known.server;
}
