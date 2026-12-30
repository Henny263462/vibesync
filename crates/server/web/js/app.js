import { onLost } from "./api.js";
import { account } from "./account.js";
import { h } from "./dom.js";
import { comeBack, login, register, rescue } from "./enter.js";
import { home, join, joinLater } from "./home.js";
import { people } from "./people.js";
import { server } from "./server.js";
import { forget, start, state } from "./session.js";
import { gate, go, link, onGo } from "./shell.js";
import { space } from "./space.js";
import { t, trouble } from "./text.js";

const open = { "/login": login, "/register": register, "/rescue": rescue };
const signed = { "/": home, "/account": account, "/join": join };
const admin = { "/people": people, "/server": server };

function pick(path) {
  if (state.about.setup) return register;
  if (!state.me) {
    if (path === "/join") return joinLater;
    if (open[path]) return open[path];
    if (path !== "/") comeBack(path);
    return login;
  }
  if (path.startsWith("/space/")) return space;
  return signed[path] || (state.me.admin && admin[path]) || home;
}

let turn = 0;

async function draw() {
  const own = ++turn;
  let page;
  try {
    if (!state.about) await start();
    page = await pick(location.pathname)();
  } catch (error) {
    if (!state.about) state.about = { name: "VibeSync" };
    const again = h("button", { type: "button", class: "button", onclick: () => location.reload() }, t("Neu laden", "Reload"));
    page = gate(t("Das hat nicht geklappt", "That did not work"), trouble(error), h("div", { class: "row" }, again, link("/", { class: "button calm" }, t("Zur Übersicht", "To the overview"))));
  }
  if (own !== turn || !page) return;
  document.querySelectorAll("dialog").forEach((box) => box.close());
  document.body.replaceChildren(...[page].flat());
}

onGo(draw);
onLost(async () => {
  comeBack(location.pathname + location.hash);
  await forget();
  go("/login");
});
addEventListener("popstate", draw);

await start().catch(async (error) => {
  if (state.about && error.fault !== "offline") await forget();
});
draw();
