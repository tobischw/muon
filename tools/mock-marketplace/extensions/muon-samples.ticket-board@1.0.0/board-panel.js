// The Board panel: the active thread's task list as columns. Every change goes through
// muon.agents.editTasks, so the agent hears about it at its next step.
import { muon } from "../../_sdk/muon.js";
import { COLUMNS, dropOps, groupTasks } from "./board.js";

const STATUS_GLYPH = { pending: "idle", in_progress: "working", blocked: "waiting", done: "done", cancelled: "cancelled" };
let tasks = [];
let dragging = null;

const threadId = () => muon.context?.threadId ?? null;

async function load() {
  const thread = threadId();
  document.getElementById("hint").hidden = thread !== null;
  document.getElementById("add").hidden = thread === null;
  document.getElementById("board").hidden = thread === null;
  tasks = thread ? await muon.agents.tasks(thread) : [];
  render();
}

async function edit(ops) {
  if (ops.length === 0) return;
  try {
    await muon.agents.editTasks(threadId(), ops);
  } catch (err) {
    await muon.ui.toast("Couldn't change the tasks", { kind: "error", description: err.message });
  }
  await load();
}

function render() {
  const columns = groupTasks(tasks);
  document.getElementById("board").replaceChildren(...COLUMNS.map((c) => column(c, columns[c.status])));
}

function column({ status, title }, items) {
  const el = document.createElement("section");
  el.className = "column";
  el.innerHTML = `<header><span class="m-text-sm m-title"></span><span class="m-muted m-text-xs m-tabular"></span></header><div class="cards"></div>`;
  el.querySelector(".m-title").textContent = title;
  el.querySelector(".m-tabular").textContent = String(items.length);
  const cards = el.querySelector(".cards");
  cards.append(...items.map(card));

  el.addEventListener("dragover", (event) => {
    event.preventDefault();
    el.classList.add("drop");
  });
  el.addEventListener("dragleave", () => el.classList.remove("drop"));
  el.addEventListener("drop", (event) => {
    event.preventDefault();
    el.classList.remove("drop");
    if (dragging === null) return;
    const target = event.target.closest?.(".card");
    const before = target ? Number(target.dataset.id) : null;
    void edit(dropOps(tasks, dragging, status, before));
  });
  return el;
}

function card(task) {
  const el = document.createElement("article");
  el.className = `card m-card${task.status === "cancelled" ? " cancelled" : ""}`;
  el.draggable = true;
  el.dataset.id = String(task.id);
  el.innerHTML = `<muon-status></muon-status><div class="body"><div class="title m-text-sm"></div></div><muon-button class="remove" variant="ghost" size="icon-xs" aria-label="Remove">×</muon-button>`;
  el.querySelector("muon-status").setAttribute("status", STATUS_GLYPH[task.status]);
  el.querySelector(".title").textContent = task.title;
  for (const text of [task.detail, task.note].filter(Boolean)) {
    const line = document.createElement("div");
    line.className = "m-muted m-text-xs";
    line.textContent = text;
    el.querySelector(".body").append(line);
  }
  el.querySelector(".remove").addEventListener("click", () => void edit([{ op: "remove", id: task.id }]));
  el.addEventListener("dragstart", (event) => {
    dragging = task.id;
    event.dataTransfer.effectAllowed = "move";
    event.dataTransfer.setData("text/plain", String(task.id));
    el.classList.add("dragging");
  });
  el.addEventListener("dragend", () => {
    dragging = null;
    el.classList.remove("dragging");
  });
  return el;
}

document.getElementById("add").addEventListener("submit", (event) => {
  event.preventDefault();
  const input = document.getElementById("title");
  const title = input.value.trim();
  if (!title) return;
  input.value = "";
  void edit([{ op: "add", title }]);
});

await muon.ready;
muon.onContext(() => void load());
muon.agents.onEvent((event) => {
  if (event.type === "tasks" && event.agentId === threadId()) void load();
});
await load();
