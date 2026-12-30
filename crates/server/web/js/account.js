import { cut, get, post } from "./api.js";
import { button, field, form, h, open, say } from "./dom.js";
import { keyLead, showKey } from "./enter.js";
import { keys } from "./keys.js";
import { forget, isStrong, proof, refresh, state, weak } from "./session.js";
import { frame, go, part } from "./shell.js";
import { ago, size, t } from "./text.js";

const apps = { web: t("Web", "Web"), vibenote: "VibeNote", vibetasks: "VibeTasks" };

function deviceRow(device) {
  const out = async () => {
    await cut(`/me/devices/${device.id}`);
    go("/account");
  };
  return h(
    "li",
    {},
    h(
      "div",
      { class: "what" },
      h("strong", {}, device.name || t("Unbekanntes Gerät", "Unknown device")),
      device.this && h("span", { class: "tag" }, t("dieser Browser", "this browser")),
      h("p", {}, `${apps[device.app] || device.app}, ${t("zuletzt", "last seen")} ${ago(device.seen)}`),
    ),
    !device.this && button(t("Abmelden", "Sign out"), out, "light"),
  );
}

function proofFields() {
  const password = field(t("Aktuelles Passwort", "Current password"), { name: "old", type: "password", autocomplete: "current-password" });
  const code = field(t("Code aus der E-Mail", "Code from the e-mail"), { name: "code", autocomplete: "one-time-code" });
  code.hidden = true;
  code.querySelector("input").disabled = true;
  const send = async () => {
    await post("/me/code");
    say(t("Ein Code ist unterwegs.", "A code is on its way."));
    password.hidden = password.querySelector("input").disabled = true;
    code.hidden = code.querySelector("input").disabled = false;
    swap.remove();
  };
  const swap = button(t("Passwort vergessen? Code per E-Mail senden", "Forgot it? Send a code by e-mail"), send, "light");
  return [password, code, state.about.mail && h("div", {}, swap)];
}

const wrong = (error) => {
  if (error.fault === "login") throw t("Das aktuelle Passwort stimmt nicht.", "The current password is wrong.");
  throw error;
};

function changePassword() {
  const change = async ({ old, code, password }) => {
    if (!isStrong(password)) throw weak();
    const proven = await proof({ password: old, code });
    const { locks, rescue } = await keys("relock", { password });
    await post("/me/locks", { proof: proven, locks }).catch(wrong);
    const done = () => {
      box.close();
      go("/account");
    };
    box.querySelector("form").replaceWith(h("div", { class: "stack" }, h("p", { class: "quiet" }, keyLead()), showKey(rescue, done, t("Fertig", "Done"))));
    box.querySelector("h2").textContent = t("Dein neuer Rettungsschlüssel", "Your new rescue key");
  };
  const next = field(t("Neues Passwort", "New password"), { name: "password", type: "password", autocomplete: "new-password", minlength: 10 }, t("Mindestens 10 Zeichen. Du bekommst auch einen neuen Rettungsschlüssel, und alle anderen Geräte werden abgemeldet.", "At least 10 characters. You also get a new rescue key, and all other devices are signed out."));
  const box = open(t("Passwort ändern", "Change password"), h("div", { class: "stack" }, form(t("Ändern", "Change"), change, proofFields(), next)));
}

function erase() {
  const remove = async ({ old, code }) => {
    await post("/me/erase", { proof: await proof({ password: old, code }) }).catch(wrong);
    box.close();
    await forget();
    go("/login");
  };
  const lead = t(
    "Alles, was dir gehört, wird vom Server gelöscht, auch für die Personen, mit denen du es teilst. Deine Dateien auf deinen Geräten bleiben.",
    "Everything you own is deleted from the server, also for the people you share it with. The files on your devices stay.",
  );
  const box = open(t("Konto löschen", "Delete account"), h("p", { class: "quiet" }, lead), h("div", { class: "stack" }, form(t("Endgültig löschen", "Delete for good"), remove, proofFields())));
}

export async function account() {
  const [devices, own] = await Promise.all([get("/me/devices"), keys("print", { public: state.me.public })]);
  const { me } = state;
  const rename = async ({ name }) => {
    await post("/me", { name });
    await refresh();
    say(t("Gespeichert", "Saved"));
  };
  return frame(
    h("h1", {}, me.name),
    h("p", { class: "lead" }, me.email),
    part(
      t("Speicher", "Storage"),
      null,
      h("div", { class: "narrow" }, h("meter", { min: 0, max: Math.max(me.limit, 1), value: me.used, high: me.limit * 0.9 }), h("p", { class: "quiet small" }, t(`${size(me.used)} von ${size(me.limit)} belegt`, `${size(me.used)} of ${size(me.limit)} used`))),
    ),
    part(t("Geräte", "Devices"), t("Hier bist du angemeldet.", "You are signed in here."), h("ul", { class: "list" }, devices.map(deviceRow))),
    part(
      t("Profil", "Profile"),
      t("Deinen Namen und deine E-Mail-Adresse sehen die Personen, mit denen du etwas teilst.", "The people you share something with see your name and e-mail address."),
      h("div", { class: "narrow" }, form(t("Speichern", "Save"), rename, field(t("Name", "Name"), { name: "name", value: me.name, maxlength: 60 }))),
    ),
    part(
      t("Sicherheit", "Security"),
      t(`Prüfcode deines Schlüssels: ${own.print}`, `Fingerprint of your key: ${own.print}`),
      h("div", { class: "row narrow" }, button(t("Passwort ändern", "Change password"), changePassword), button(t("Konto löschen", "Delete account"), erase, "danger")),
    ),
  );
}
