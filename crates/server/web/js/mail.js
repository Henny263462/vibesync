import { get, post } from "./api.js";
import { button, field, form, h, say } from "./dom.js";
import { state } from "./session.js";
import { go, part } from "./shell.js";
import { t } from "./text.js";

const ways = [["none", t("Keine E-Mails", "No e-mails")], ["resend", "Resend"], ["smtp", "SMTP"]];
const safeties = [["starttls", "STARTTLS"], ["tls", "TLS"], ["none", t("Keine Verschlüsselung", "No encryption")]];
const ports = { starttls: 587, tls: 465, none: 25 };

export function mail(now) {
  const secret = (name) =>
    field(name, { name: "secret", type: "password", autocomplete: "new-password", required: !now.has_secret }, now.has_secret && t("Ist gespeichert. Leer lassen, um ihn zu behalten.", "It is stored. Leave empty to keep it."));
  const from = () => field(t("Absender", "Sender"), { name: "from", value: now.from, placeholder: "VibeSync <sync@example.com>" });
  const parts = {
    none: () => [h("p", { class: "quiet small" }, t("Einladungen verschickst du dann selbst als Link, und E-Mail-Adressen werden nicht bestätigt.", "You then send invitations yourself as links, and e-mail addresses are not confirmed."))],
    resend: () => [from(), secret(t("API-Schlüssel", "API key"))],
    smtp: () => {
      const port = field("Port", { name: "port", type: "number", min: 1, max: 65535, value: now.port });
      const safety = field(t("Verschlüsselung", "Encryption"), { name: "safety", options: safeties, value: now.safety });
      safety.addEventListener("change", (event) => (port.querySelector("input").value = ports[event.target.value]));
      const user = field(t("Benutzername", "User name"), { name: "user", value: now.user, required: false });
      return [from(), field("Server", { name: "host", value: now.host, placeholder: "smtp.example.com" }), h("div", { class: "pair" }, safety, port), user, secret(t("Passwort", "Password"))];
    },
  };
  const slot = h("div", { class: "stack" }, parts[now.way]());
  const way = field(t("Versand über", "Send with"), { name: "way", options: ways, value: now.way });
  way.addEventListener("change", (event) => slot.replaceChildren(...parts[event.target.value]()));
  const store = async (data) => {
    await post("/admin/post", { ...data, port: Number(data.port || 587) });
    state.about = await get("/about");
    say(t("Gespeichert", "Saved"));
    await go("/server");
  };
  const test = async () => {
    await post("/admin/post/test");
    say(t(`Eine Testmail ist unterwegs an ${state.me.email}.`, `A test mail is on its way to ${state.me.email}.`));
  };
  return part(
    t("E-Mail", "E-mail"),
    t("Für Bestätigungen, Einladungen und Sicherheitscodes.", "For confirmations, invitations and security codes."),
    h("div", { class: "narrow stack" }, form(t("Speichern", "Save"), store, way, slot), now.way !== "none" && h("div", { class: "row" }, button(t("Testmail an mich senden", "Send me a test mail"), test))),
  );
}
