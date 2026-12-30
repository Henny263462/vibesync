import { get, load, post } from "./api.js";
import { button, check, field, form, h, save, say } from "./dom.js";
import { mail } from "./mail.js";
import { state } from "./session.js";
import { frame, go, part } from "./shell.js";
import { day, size, t } from "./text.js";

const GIGA = 1024 ** 3;

const entries = [
  ["open", t("Jeder", "Everyone"), t("Wer die Adresse kennt, kann ein Konto anlegen.", "Whoever knows the address can create an account.")],
  ["request", t("Auf Anfrage", "On request"), t("Du nimmst jedes neue Konto selbst an.", "You accept each new account yourself.")],
  ["invite", t("Nur mit Einladung", "Only with an invitation"), t("Du verschickst Links unter „Personen“.", "You send links under “People”.")],
  ["closed", t("Niemand", "Nobody"), t("Nur bereits verschickte Einladungen gelten weiter.", "Only invitations already sent keep working.")],
];

function choice([value, name, hint], current) {
  const input = h("input", { type: "radio", name: "entry", value, checked: value === current });
  return h("label", { class: "check" }, input, h("span", {}, name, h("span", { class: "hint quiet small" }, hint)));
}

function rulesForm(rules) {
  const store = async ({ name, address, entry, limit, confirm }) => {
    await post("/admin/rules", { name, address, entry, confirm: Boolean(confirm), limit: Math.round(Number(limit) * GIGA) });
    state.about = await get("/about");
    say(t("Gespeichert", "Saved"));
  };
  return form(
    t("Speichern", "Save"),
    store,
    h("fieldset", { class: "choice" }, h("legend", {}, t("Wer darf ein Konto anlegen?", "Who may create an account?")), entries.map((entry) => choice(entry, rules.entry))),
    check(t("Neue Konten müssen ihre E-Mail-Adresse bestätigen", "New accounts have to confirm their e-mail address"), { name: "confirm", checked: rules.confirm }, !state.about.mail && t("Wirkt, sobald der Mailversand eingerichtet ist.", "Takes effect once sending mail is set up.")),
    field(t("Speicher pro Konto in GB", "Storage per account in GB"), { name: "limit", type: "number", min: 0, step: "any", value: rules.limit / GIGA }),
    field(t("Name des Servers", "Name of the server"), { name: "name", value: rules.name, maxlength: 60 }),
    field(t("Adresse des Servers", "Address of the server"), { name: "address", type: "url", required: false, value: rules.address || location.origin }, t("Steht in den Links in E-Mails.", "Used for the links in e-mails.")),
  );
}

function backupRow(backup) {
  const take = async () => save(await load(`/admin/backups/${backup.name}`), `vibesync-${backup.name}`);
  return h("li", {}, h("div", { class: "what" }, h("strong", {}, day(backup.made)), h("p", {}, size(backup.size))), button(t("Herunterladen", "Download"), take, "light"));
}

export async function server() {
  const [sum, rules, mailing, backups] = await Promise.all(["overview", "rules", "post", "backups"].map((name) => get(`/admin/${name}`)));
  const fact = (name, value) => h("div", {}, h("dt", {}, name), h("dd", {}, value));
  const backup = async () => {
    await post("/admin/backups");
    await go("/server");
  };
  return frame(
    h("h1", {}, t("Server", "Server")),
    h("dl", { class: "facts" }, fact(t("Konten", "Accounts"), sum.users), fact(t("Gerade verbunden", "Connected now"), sum.online), fact(t("Freigaben", "Shared"), sum.spaces), fact(t("Belegt", "Used"), size(sum.used)), fact("Version", sum.version)),
    part(t("Anmeldung", "Sign-up"), null, h("div", { class: "narrow" }, rulesForm(rules))),
    mail(mailing),
    part(
      t("Backups", "Backups"),
      t("Jeden Tag entsteht eins, die letzten sieben bleiben. Große Dateien liegen im Ordner „blobs“ und sind nicht dabei.", "One is made every day, the last seven are kept. Large files are in the folder “blobs” and are not included."),
      h("ul", { class: "list" }, backups.map(backupRow)),
      h("div", { class: "row narrow" }, button(t("Jetzt sichern", "Back up now"), backup)),
    ),
  );
}
