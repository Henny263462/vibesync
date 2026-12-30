const worker = new Worker("/js/worker.js");
const open = new Map();
let last = 0;

worker.onmessage = ({ data }) => {
  const { good, bad } = open.get(data.id);
  open.delete(data.id);
  if ("good" in data) good(data.good);
  else bad(Object.assign(new Error(data.error), { fault: "keys" }));
};

export function keys(job, more = {}) {
  return new Promise((good, bad) => {
    open.set(++last, { good, bad });
    worker.postMessage({ id: last, job: { job, ...more } });
  });
}
