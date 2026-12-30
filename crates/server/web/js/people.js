import { cut, get, post } from "./api.js";
import { ask, button, copy, field, form, h, open } from "./dom.js";
import { refresh, state } from "./session.js";
import { frame, go, part } from "./shell.js";
import { ago, day, size, t } from "./text.js";

const GIGA = 1024 ** 3;
const draw = async () => {
  await refresh();
  await go("/people");
};
const edit = (user, change) => post(`/admin/users/${user.id}`, change);

async function remove(user) {
  const text = t("Das Konto und alles, was ihm gehört, wird vom Server gelöscht.", "The account and everything it owns is deleted from the server.");
  if (!(await ask(t(`${user.email} löschen?`, `Delete ${user.email}?`), text, t("Löschen", "Delete")))) return false;
  await cut(`/admin/users/${user.id}`);
  await draw();
  return true;
}

function request(user) {
  const take = async () => {
    await edit(user, { state: "active" });
    await draw();
  };
  const refuse = async () => {
    await cut(`/admin/users/${user.id}`);
    await draw();
  };
  return h(
    "li",
    {},
    h("div", { class: "what" }, h("strong", {}, user.name), h("p", {}, `${user.email}, ${ago(user.made)}`)),
    h("div", { class: "row" }, button(t("Annehmen", "Accept"), take, ""), button(t("Ablehnen", "Decline"), refuse)),
  );
}

function manage(user) {
  const isMe = user.id === state.me.id;
  const store = async ({ limit }) => {
    await edit(user, { limit: limit === "" ? null : Math.round(Number(limit) * GIGA) });
    box.close();
    await draw();
  };
  const act = (work) => async () => {
    await work();
    box.close();
    await draw();
  };
  const erase = async () => {
    if (await remove(user)) box.close();
  };
  const isActive = user.state === "active";
  const own = user.limit === null ? "" : user.limit / GIGA;
  const box = open(
    user.name,
    h("p", { class: "quiet" }, user.email),
    h(
      "div",
      { class: "stack" },
      form(
        t("Speichern", "Save"),
        store,
        field(t("Speicher in GB", "Storage in GB"), { name: "limit", type: "number", min: 0, step: "any", required: false, value: own }, t("Leer lassen für die Grenze des Servers", "Leave empty for the limit of the server")),
      ),
      !isMe &&
        h(
          "div",
          { class: "row" },
          button(isActive ? t("Sperren", "Block") : t("Freischalten", "Unblock"), act(() => edit(user, { state: isActive ? "blocked" : "active" }))),
          isActive && button(user.admin ? t("Kein Admin mehr", "No longer admin") : t("Zum Admin machen", "Make admin"), act(() => edit(user, { admin: !user.admin }))),
          button(t("Löschen", "Delete"), erase, "danger"),
        ),
    ),
  );
}

function userRow(user) {
  const states = { blocked: t("gesperrt", "blocked"), confirm: t("E-Mail nicht bestätigt", "e-mail not confirmed") };
  const seen = user.seen ? t(`zuletzt angemeldet ${ago(user.seen)}`, `last signed in ${ago(user.seen)}`) : t("noch nie angemeldet", "never signed in");
  return h(
    "li",
    {},
    h(
      "div",
      { class: "what" },
      h("strong", {}, user.name),
      user.admin && h("span", { class: "tag" }, "Admin"),
      states[user.state] && h("span", { class: "tag" }, states[user.state]),
      h("p", {}, `${user.email}, ${seen}`),
    ),
    h("span", { class: "quiet small" }, size(user.used)),
    button(t("Verwalten", "Manage"), () => manage(user), "light"),
  );
}

const address = (ticket) => `${location.origin}/register#${ticket.code}`;

function invite() {
  const make = async ({ email, uses, days }) => {
    const ticket = await post("/admin/tickets", { email, uses: email ? 1 : Number(uses), days: Number(days) });
    const text =
      email && state.about.mail
        ? t(`Die Einladung ist unterwegs an ${email}. Du kannst den Link auch selbst schicken.`, `The invitation is on its way to ${email}. You can also send the link yourself.`)
        : t("Schick diesen Link weiter. Damit kann man ein Konto anlegen.", "Pass this link on. It lets people create an account.");
    const done = async () => {
      box.close();
      await draw();
    };
    box.querySelector("form").replaceWith(
      h("div", { class: "stack" }, h("p", { class: "quiet" }, text), h("p", { class: "key code" }, address(ticket)), h("div", { class: "row" }, button(t("Fertig", "Done"), done), button(t("Kopieren", "Copy"), () => copy(address(ticket)), ""))),
    );
  };
  const hint = state.about.mail ? t("Mit Adresse geht die Einladung gleich per E-Mail raus.", "With an address, the invitation is sent by e-mail right away.") : t("Mit Adresse gilt die Einladung nur für sie.", "With an address, the invitation only works for it.");
  const box = open(
    t("Einladen", "Invite"),
    h(
      "div",
      { class: "stack" },
      form(
        t("Einladung erstellen", "Create invitation"),
        make,
        field(t("E-Mail (freiwillig)", "E-mail (optional)"), { name: "email", type: "email", required: false }, hint),
        h("div", { class: "pair" }, field(t("Konten", "Accounts"), { name: "uses", type: "number", min: 1, max: 1000, value: 1 }), field(t("Tage gültig", "Days valid"), { name: "days", type: "number", min: 1, max: 365, value: 7 })),
      ),
    ),
  );
}

function ticketRow(ticket) {
  const erase = async () => {
    await cut(`/admin/tickets/${ticket.code}`);
    await draw();
  };
  const uses = ticket.uses === 1 ? t("für ein Konto", "for one account") : t(`für ${ticket.uses} Konten`, `for ${ticket.uses} accounts`);
  return h(
    "li",
    {},
    h("div", { class: "what" }, h("strong", {}, ticket.email || uses), h("p", {}, `${t("gilt bis", "valid until")} ${day(ticket.ends)}`)),
    button(t("Link kopieren", "Copy link"), () => copy(address(ticket)), "light"),
    button(t("Löschen", "Delete"), erase, "light"),
  );
}

export async function people() {
  const [users, tickets] = await Promise.all([get("/admin/users"), get("/admin/tickets")]);
  const waiting = users.filter((user) => user.state === "waiting");
  return frame(
    h("h1", {}, t("Personen", "People")),
    waiting.length > 0 && part(t("Anfragen", "Requests"), null, h("ul", { class: "list" }, waiting.map(request))),
    part(t("Konten", "Accounts"), null, h("ul", { class: "list" }, users.filter((user) => user.state !== "waiting").map(userRow))),
    part(
      t("Einladungen", "Invitations"),
      t("Mit einer Einladung kann man immer ein Konto anlegen, egal wie die Anmeldung eingestellt ist.", "An invitation always lets people create an account, whatever the sign-up setting is."),
      tickets.length > 0 && h("ul", { class: "list" }, tickets.map(ticketRow)),
      h("div", { class: "row narrow" }, button(t("Einladen", "Invite"), invite, "")),
    ),
  );
}

