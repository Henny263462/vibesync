import { get, post } from "./api.js";
import { button, copy, h, say } from "./dom.js";
import { keys } from "./keys.js";
import { named } from "./session.js";
import { comeBack } from "./enter.js";
import { frame, gate, go, link, part } from "./shell.js";
import { roles, size, t } from "./text.js";

const kinds = {
  "vibenote/notebook": t("Notizbuch in VibeNote", "Notebook in VibeNote"),
  "vibenote/own": t("Persönliches in VibeNote", "Personal data in VibeNote"),
  "vibetasks/list": t("Liste in VibeTasks", "List in VibeTasks"),
  "vibetasks/book": t("Aufgaben in VibeTasks", "Tasks in VibeTasks"),
};

export const kindName = (kind) => kinds[kind] || kind.split("/")[0];

function people(space) {
  if (space.members < 2) return t("nur du", "only you");
  return t(`${space.members} Personen`, `${space.members} people`);
}

function row(space) {
  const about = [kindName(space.kind), people(space), size(space.size)].filter(Boolean).join(", ");
  return h(
    "li",
    {},
    link(`/space/${space.id}`, { class: "what" }, h("strong", {}, space.name), h("p", {}, about)),
    space.role !== "owner" && h("span", { class: "quiet small" }, t(`von ${space.owner}`, `from ${space.owner}`)),
  );
}

function offer(space) {
  const take = async () => {
    await post(`/spaces/${space.id}/accept`);
    say(t("Angenommen. Es erscheint gleich in deiner App.", "Accepted. It appears in your app shortly."));
    go("/");
  };
  const refuse = async () => {
    await post(`/spaces/${space.id}/leave`);
    go("/");
  };
  const about = t(`${kindName(space.kind)}, von ${space.owner}`, `${kindName(space.kind)}, from ${space.owner}`);
  return h(
    "li",
    {},
    h("div", { class: "what" }, h("strong", {}, space.name), h("p", {}, about)),
    h("div", { class: "row" }, button(t("Annehmen", "Accept"), take, ""), button(t("Ablehnen", "Decline"), refuse)),
  );
}

export async function home() {
  const spaces = (await Promise.all((await get("/spaces")).map(named))).sort((one, two) => one.name.localeCompare(two.name));
  const [open, own] = [spaces.filter((space) => !space.accepted), spaces.filter((space) => space.accepted)];
  const connect = h(
    "div",
    { class: "card" },
    h("p", {}, t("Öffne in deiner Vibe-App die Einstellungen und melde dich unter „Sync“ mit diesem Konto an. Diese Adresse gehört dazu:", "Open the settings in your Vibe app and sign in with this account under “Sync”. This is the address:")),
    h("div", { class: "row" }, h("span", { class: "code" }, location.origin), button(t("Kopieren", "Copy"), () => copy(location.origin))),
  );
  return frame(
    h("h1", {}, t("Freigaben", "Shared")),
    h("p", { class: "lead" }, t("Was deine Apps abgleichen und mit wem du es teilst. Den Inhalt siehst du in der App.", "What your apps keep in sync and who you share it with. You see the content in the app.")),
    open.length > 0 && part(t("Einladungen", "Invitations"), null, h("ul", { class: "list" }, open.map(offer))),
    own.length > 0 && h("ul", { class: "list" }, own.map(row)),
    own.length === 0 && part(t("Noch nichts da", "Nothing here yet"), null, connect),
  );
}

export async function join() {
  const code = location.hash.slice(1);
  const { id, proof } = await keys("knock", { code });
  const offered = await post("/knock", { id, proof });
  const own = await keys("join", { code, space: offered.space, epoch: offered.epoch, pack: offered.pack, label: offered.label });
  const enter = async () => {
    await post("/knock", { id, proof, seat: own.seat });
    say(t("Dabei. Es erscheint gleich in deiner App.", "You are in. It appears in your app shortly."));
    go("/");
  };
  return gate(
    own.name,
    t(`${offered.owner} teilt das mit dir. ${roles[offered.role]}.`, `${offered.owner} shares this with you. ${roles[offered.role]}.`),
    h("div", { class: "row" }, button(t("Beitreten", "Join"), enter, ""), button(t("Nicht jetzt", "Not now"), () => go("/"))),
  );
}

export function joinLater() {
  comeBack(location.pathname + location.hash);
  return gate(
    t("Du wurdest eingeladen", "You have been invited"),
    t("Melde dich an, dann siehst du, was mit dir geteilt wird.", "Sign in to see what is being shared with you."),
    h("div", { class: "row" }, link("/login", { class: "button" }, t("Anmelden", "Sign in")), link("/register", { class: "button calm" }, t("Konto anlegen", "Create account"))),
  );
}

