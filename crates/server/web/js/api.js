let token = sessionStorage.getItem("token");
let lost = () => {};

export const isSignedIn = () => Boolean(token);
export const onLost = (call) => (lost = call);

export function setToken(value) {
  token = value;
  if (value) sessionStorage.setItem("token", value);
  else sessionStorage.removeItem("token");
}

async function send(method, path, body) {
  const headers = token ? { authorization: `Bearer ${token}` } : {};
  if (body !== undefined) headers["content-type"] = "application/json";
  const options = { method, headers, body: body === undefined ? undefined : JSON.stringify(body) };
  const answer = await fetch(`/api${path}`, options).catch(() => {
    throw Object.assign(new Error("offline"), { fault: "offline" });
  });
  if (answer.ok) return answer;
  const { error = "server", text } = await answer.json().catch(() => ({}));
  if (answer.status === 401 && token && !body?.proof) lost();
  throw Object.assign(new Error(error), { fault: error, text });
}

async function read(answer) {
  const text = await (await answer).text();
  return text ? JSON.parse(text) : null;
}

export const get = (path) => read(send("GET", path));
export const post = (path, body = null) => read(send("POST", path, body));
export const cut = (path) => read(send("DELETE", path));
export const load = async (path) => (await send("GET", path)).blob();
