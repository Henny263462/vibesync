import { cut, get, post } from "./api.js";
import { ask, busy, button, copy, field, form, h, open, say } from "./dom.js";
import { keys } from "./keys.js";
import { kindName } from "./home.js";
import { named, place, state } from "./session.js";
import { frame, go, link, part } from "./shell.js";
import { day, roles, size, t } from "./text.js";

const levels = [["editor", roles.editor], ["viewer", roles.viewer]];

async function rotate(space, member) {
  for (let left = 3; left > 0; left--) {
    const now = (await get("/spaces")).find((own) => own.id === space.id);
    const rest = (await get(`/spaces/${space.id}/members`)).filter((own) => own.id !== member.id);
    const people = rest.map((own) => [own.id, own.public, own.vouch]);
    const next = await keys("rotate", { place: place(now), people });
    try {
      return await post(`/spaces/${space.id}/rotate`, { ...next, remove: [...next.remove, member.id] });
    } catch (error) {
      if (error.fault !== "epoch" || left === 1) throw error;
    }
  }
}

function memberRow(space, member, print, draw) {
  const isMe = member.id === state.me.id;
  const change = (event) => busy(event.target, () => post(`/spaces/${space.id}/members/${member.id}`, { role: event.target.value }).then(() => say(t("Gespeichert", "Saved"))));
  const remove = async () => {
    const text = t(
      "Neue Änderungen sieht die Person nicht mehr. Was sie schon geladen hat, behält sie.",
      "They no longer see new changes. They keep what they have already loaded.",
    );
    if (!(await ask(t(`${member.name} entfernen?`, `Remove ${member.name}?`), text, t("Entfernen", "Remove")))) return;
    await rotate(space, member);
    await draw();
  };
  const role = h("select", { "aria-label": t("Rechte", "Rights"), onchange: change }, levels.map(([value, name]) => h("option", { value, selected: value === member.role }, name)));
  const mayChange = space.role === "owner" && !isMe;
  return h(
    "li",
    {},
    h(
      "div",
      { class: "what" },
      h("strong", {}, member.name),
      isMe && h("span", { class: "tag" }, t("du", "you")),
      !member.accepted && h("span", { class: "tag" }, t("eingeladen", "invited")),
      h("p", {}, member.email, ", ", h("span", { title: t("Prüfcode des Schlüssels. Vergleicht ihn, wenn ihr ganz sicher gehen wollt.", "Fingerprint of the key. Compare it if you want to be completely sure.") }, print)),
    ),
    mayChange ? role : h("span", { class: "quiet small" }, roles[member.role]),
    mayChange && button(t("Entfernen", "Remove"), remove, "light"),
  );
}

function invite(space, draw) {
  const add = async ({ email, role }) => {
    const found = await post("/find", { email }).catch((error) => {
      if (error.fault === "missing") throw t("Zu dieser Adresse gibt es hier kein Konto. Schick stattdessen einen Link.", "There is no account for this address here. Send a link instead.");
      throw error;
    });
    const { seat } = await keys("share", { place: place(space), public: found.public });
    await post(`/spaces/${space.id}/members`, { user: found.id, role, epoch: space.epoch, seat });
    box.close();
    await draw();
  };
  const box = open(
    t("Person einladen", "Invite a person"),
    h("div", { class: "stack" }, form(t("Einladen", "Invite"), add, field(t("E-Mail", "E-mail"), { name: "email", type: "email" }), field(t("Rechte", "Rights"), { name: "role", options: levels, value: "editor" }))),
  );
}

function makeLink(space, draw) {
  const make = async ({ role, uses, days }) => {
    const { code, ...fresh } = await keys("link", { place: place(space) });
    await post(`/spaces/${space.id}/links`, { ...fresh, role, epoch: space.epoch, uses: Number(uses), days: Number(days) });
    const address = `${location.origin}/join#${code}`;
    const close = () => {
      box.close();
      return draw();
    };
    box.querySelector("form").replaceWith(
      h("div", { class: "stack" }, h("p", { class: "quiet" }, t("Du siehst den Link nur jetzt. Wer ihn hat, kann beitreten.", "You see the link only now. Whoever has it can join.")), h("p", { class: "key code" }, address), h("div", { class: "row" }, button(t("Fertig", "Done"), close), button(t("Kopieren", "Copy"), () => copy(address), ""))),
    );
  };
  const uses = [["1", t("eine Person", "one person")], ["5", t("5 Personen", "5 people")], ["30", t("30 Personen", "30 people")]];
  const days = [["1", t("einen Tag", "one day")], ["7", t("eine Woche", "one week")], ["30", t("30 Tage", "30 days")]];
  const box = open(
    t("Link erstellen", "Create a link"),
    h("div", { class: "stack" }, form(t("Link erstellen", "Create link"), make, field(t("Rechte", "Rights"), { name: "role", options: levels }), field(t("Gilt für", "Works for"), { name: "uses", options: uses }), field(t("Läuft ab nach", "Expires after"), { name: "days", options: days, value: "7" }))),
  );
}

function linkRow(space, own, draw) {
  const remove = async () => {
    await cut(`/spaces/${space.id}/links/${own.id}`);
    await draw();
  };
  const uses = own.uses === 1 ? t("noch eine Person", "one more person") : t(`noch ${own.uses} Personen`, `${own.uses} more people`);
  return h("li", {}, h("div", { class: "what" }, h("strong", {}, roles[own.role]), h("p", {}, `${uses}, ${t("bis", "until")} ${day(own.ends)}`)), button(t("Löschen", "Delete"), remove, "light"));
}

function leave(space) {
  const isOwner = space.role === "owner";
  const text = isOwner
    ? t("Alle Mitglieder verlieren den Zugriff, und die Daten auf dem Server werden gelöscht. Was auf euren Geräten liegt, bleibt dort.", "All members lose access and the data on the server is deleted. What is on your devices stays there.")
    : t("Du bekommst keine Änderungen mehr. Was auf deinem Gerät liegt, bleibt dort.", "You no longer get changes. What is on your device stays there.");
  const name = isOwner ? t("Vom Server löschen", "Delete from the server") : t("Verlassen", "Leave");
  const act = async () => {
    if (!(await ask(`${space.name}: ${name}?`, text, name))) return;
    await (isOwner ? cut(`/spaces/${space.id}`) : post(`/spaces/${space.id}/leave`));
    go("/");
  };
  return h("section", {}, h("p", { class: "quiet" }, text), h("div", { class: "row narrow" }, button(name, act, "danger")));
}

export async function space() {
  const id = location.pathname.split("/")[2];
  const found = (await get("/spaces")).find((own) => own.id === id && own.accepted);
  if (!found) return go("/");
  const own = await named(found);
  const isOwner = own.role === "owner";
  const [members, links] = await Promise.all([get(`/spaces/${id}/members`), isOwner ? get(`/spaces/${id}/links`) : []]);
  const prints = await Promise.all(members.map((member) => keys("print", { public: member.public })));
  const draw = () => go(location.pathname);
  return frame(
    link("/", { class: "back" }, t("← Freigaben", "← Shared")),
    h("h1", {}, own.name),
    h("p", { class: "lead" }, [kindName(own.kind), size(own.size)].filter(Boolean).join(", ")),
    h(
      "section",
      {},
      h("h2", {}, t("Personen", "People")),
      h("ul", { class: "list" }, members.map((member, at) => memberRow(own, member, prints[at].print, draw))),
      isOwner && h("div", { class: "row narrow" }, button(t("Person einladen", "Invite a person"), () => invite(own, draw), ""), button(t("Link erstellen", "Create a link"), () => makeLink(own, draw))),
    ),
    links.length > 0 && part(t("Offene Links", "Open links"), null, h("ul", { class: "list" }, links.map((one) => linkRow(own, one, draw)))),
    leave(own),
  );
}
