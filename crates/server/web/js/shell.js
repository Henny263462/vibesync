import { h } from "./dom.js";
import { signOut, state } from "./session.js";
import { switchLanguage, t } from "./text.js";

let draw = () => {};
export const onGo = (call) => (draw = call);

export function go(path) {
  if (path !== location.pathname + location.hash) history.pushState(null, "", path);
  scrollTo(0, 0);
  return draw();
}

export const link = (path, props, ...kids) => {
  const click = (event) => {
    if (event.ctrlKey || event.metaKey || event.shiftKey || event.button) return;
    event.preventDefault();
    go(path);
  };
  return h("a", { href: path, onclick: click, ...props }, kids);
};

const brand = (path) => link(path, { class: "brand" }, h("img", { src: "/logo.svg", alt: "", width: 26, height: 26 }), state.about.name);
const language = (kind) => h("button", { type: "button", class: kind, onclick: switchLanguage }, t("English", "Deutsch"));

export function gate(title, lead, ...kids) {
  return h("div", { class: "gate" }, brand("/"), h("div", {}, h("h1", {}, title), lead && h("p", { class: "lead" }, lead)), kids);
}

export const more = (...kids) => h("div", { class: "more" }, kids, language("button light"));

export function frame(...kids) {
  const tabs = [["/", t("Freigaben", "Shared")], ["/account", t("Konto", "Account")]];
  if (state.me.admin) tabs.push(["/people", t("Personen", "People")], ["/server", t("Server", "Server")]);
  const own = location.pathname.startsWith("/space/") ? "/" : location.pathname;
  const tab = ([path, name]) =>
    link(path, { "aria-current": path === own ? "page" : undefined }, name, path === "/people" && state.waiting > 0 && h("span", { class: "count" }, state.waiting));
  const leave = async () => {
    await signOut();
    go("/login");
  };
  const out = h("button", { type: "button", class: "button light", onclick: leave }, t("Abmelden", "Sign out"));
  const top = h("header", { class: "top" }, h("div", {}, brand("/"), h("nav", { class: "tabs" }, tabs.map(tab)), h("div", { class: "side" }, language("button light"), out)));
  return [top, h("main", {}, kids)];
}

export const part = (title, lead, ...kids) => h("section", {}, h("h2", {}, title), lead && h("p", { class: "quiet" }, lead), kids);
