import { t, trouble } from "./text.js";

export function h(tag, props, ...kids) {
  const node = document.createElement(tag);
  for (const [name, value] of Object.entries(props || {})) {
    if (value === undefined || value === false || value === null) continue;
    if (name.startsWith("on")) node.addEventListener(name.slice(2), value);
    else if (name === "value") node.value = value;
    else node.setAttribute(name, value === true ? "" : value);
  }
  node.append(...kids.flat(9).filter((kid) => kid !== null && kid !== undefined && kid !== false));
  return node;
}

export function say(text) {
  document.querySelector(".say")?.remove();
  const node = h("div", { class: "say", role: "status" }, text);
  (document.querySelector("dialog[open]") || document.body).append(node);
  setTimeout(() => node.remove(), 4000);
}

export async function busy(button, work) {
  button.disabled = true;
  try {
    return await work();
  } catch (error) {
    if (error) say(trouble(error));
  } finally {
    button.disabled = false;
  }
}

export const button = (text, work, kind = "calm") =>
  h("button", { type: "button", class: `button ${kind}`, onclick: (event) => busy(event.currentTarget, work) }, text);

export function field(text, props, hint) {
  const input = props.options
    ? h("select", { name: props.name }, props.options.map(([value, name]) => h("option", { value, selected: value === props.value }, name)))
    : h("input", { type: "text", required: true, autocomplete: "off", ...props });
  return h("label", {}, text, input, hint && h("span", { class: "hint" }, hint));
}

export const check = (text, props, hint) =>
  h("label", { class: "check" }, h("input", { type: "checkbox", ...props }), h("span", {}, text, hint && h("span", { class: "hint" }, hint)));

export function form(text, work, ...kids) {
  const wrong = h("p", { class: "bad", role: "alert", hidden: true });
  const go = h("button", { class: "button" }, text);
  const node = h("form", { novalidate: false }, kids, wrong, h("div", { class: "row" }, go));
  node.addEventListener("submit", async (event) => {
    event.preventDefault();
    wrong.hidden = true;
    go.disabled = true;
    try {
      await work(Object.fromEntries(new FormData(node)), node);
    } catch (error) {
      wrong.textContent = typeof error === "string" ? error : trouble(error);
      wrong.hidden = false;
    }
    go.disabled = false;
  });
  return node;
}

export function open(title, ...kids) {
  const box = h("dialog", {}, h("h2", {}, title), kids);
  box.addEventListener("close", () => box.remove());
  document.body.append(box);
  box.showModal();
  return box;
}

export function ask(title, text, go, kind = "danger") {
  return new Promise((done) => {
    let answer = false;
    const pick = (value) => () => {
      answer = value;
      box.close();
    };
    const calm = h("button", { type: "button", class: "button calm", onclick: pick(false) }, t("Abbrechen", "Cancel"));
    const main = h("button", { type: "button", class: `button ${kind}`, onclick: pick(true) }, go);
    const box = open(title, h("p", { class: "quiet" }, text), h("div", { class: "stack" }, h("div", { class: "row" }, calm, main)));
    box.addEventListener("close", () => done(answer));
  });
}

export async function copy(text) {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    const area = h("textarea", { value: text });
    (document.querySelector("dialog[open]") || document.body).append(area);
    area.select();
    document.execCommand("copy");
    area.remove();
  }
  say(t("Kopiert", "Copied"));
}

export function save(blob, name) {
  const link = h("a", { href: URL.createObjectURL(blob), download: name });
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 10000);
}
