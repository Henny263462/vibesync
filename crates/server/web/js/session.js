import { get, post, setToken, isSignedIn } from "./api.js";
import { keys } from "./keys.js";
import { t } from "./text.js";

export const state = { about: null, me: null, waiting: 0 };

export const isStrong = (password) => password.length >= 10;
export const weak = () => t("Nimm mindestens 10 Zeichen.", "Use at least 10 characters.");

export async function start() {
  state.about = await get("/about");
  document.title = state.about.name;
  const person = sessionStorage.getItem("person");
  if (!isSignedIn() || !person) return;
  await keys("restore", { person });
  await refresh();
}

export async function refresh() {
  state.me = await get("/me");
  state.waiting = state.me.admin ? (await get("/admin/overview")).waiting : 0;
}

export async function stretched(email, password) {
  return (await keys("stretch", { password, kdf: await post("/start", { email }) })).auth;
}

function browser() {
  const names = [["Edg/", "Edge"], ["OPR/", "Opera"], ["Firefox/", "Firefox"], ["Chrome/", "Chrome"], ["Safari/", "Safari"]];
  return (names.find(([sign]) => navigator.userAgent.includes(sign)) || ["", t("Browser", "Browser")])[1];
}

export async function signIn(email, password) {
  const auth = await stretched(email, password);
  const session = await post("/login", { email, auth, device: { name: browser(), app: "web" } });
  await keys("unlock", { secret: session.secret });
  setToken(session.token);
  sessionStorage.setItem("person", (await keys("keep")).person);
  await refresh();
}

export async function forget() {
  setToken(null);
  sessionStorage.clear();
  state.me = null;
  await keys("forget");
}

export async function signOut() {
  await post("/me/logout").catch(() => {});
  await forget();
}

export async function proof({ password, code }) {
  if (code) return { mail: code };
  if (password) return { password: await stretched(state.me.email, password) };
  return "device";
}

export const place = (space) => ({ space: space.id, epoch: space.epoch, ring: space.ring, by: space.by, label: space.label });

export async function named(space) {
  const label = await keys("name", { place: place(space) }).catch(() => null);
  return { ...space, name: label?.name || t("Nicht lesbar", "Not readable"), kind: label?.kind || "" };
}
