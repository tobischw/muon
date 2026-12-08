// The Board panel: every active thread's task list in the project, as status columns or one
// swimlane per thread. It follows agent events (no polling): a changed list arrives whole in its
// `tasks` event, so the board reads lists only when it first shows a thread. Every change goes
// through muon.agents.editTasks, so the agent hears about it at its next step.
import { muon } from "../../_sdk/muon.js";
import {
  boardLists,
  boardThreads,
  canDrop,
  cardsByStatus,
  filterLists,
  planDrop,
  selectedThreads,
  threadLanes,
  threadOf,
  visibleColumns,
} from "./board.js";

const STATUS_GLYPH = { pending: "idle", in_progress: "working", blocked: "waiting", done: "done", cancelled: "cancelled" };
/** Task lists read at once; the host allows 50 calls a second per panel. */
const PARALLEL_READS = 6;

const $ = (id) => document.getElementById(id);

const state = {
  projectId: null,
  /** The project's agents (AgentSummary), by id. */
  agents: new Map(),
  /** Task lists by agent id, for the agents read so far. */
  tasks: new Map(),
  /** Remembered in storage. */
  view: { group: "status", showDone: false, showCancelled: false, collapsed: [] },
  /** "all", "this" (the thread in front) or picked thread ids. */
  selection: "all",
  text: "",
};
/** The card being dragged, and the drop it would make. */
let drag = null;
let renderWhenDropped = false;
let lastParams = "null";

const thisThread = () => muon.context?.threadId ?? null;

// ---- Data -------------------------------------------------------------------------------

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

async function readTasks(agentId) {
  for (let attempt = 0; ; attempt++) {
    try {
      return await muon.agents.tasks(agentId);
    } catch (err) {
      if (err.code === "not_found") return [];
      if (err.code !== "rate_limited" || attempt >= 4) throw err;
      await sleep(1000);
    }
  }
}

/** Agents whose lists the board may show: not context agents, and not in Done unless asked. */
function wanted() {
  return [...state.agents.values()].filter((agent) => {
    if (agent.kind === "context") return false;
    const thread = threadOf(agent.id, state.agents);
    return thread && (state.view.showDone || !thread.archived);
  });
}

/** Reads the lists the board may show and hasn't read yet. */
async function readMissing() {
  const queue = wanted()
    .map((a) => a.id)
    .filter((id) => !state.tasks.has(id));
  const worker = async () => {
    while (queue.length > 0) {
      const id = queue.shift();
      state.tasks.set(id, await readTasks(id));
    }
  };
  await Promise.all(Array.from({ length: Math.min(PARALLEL_READS, queue.length) }, worker));
}

async function reload() {
  state.projectId = muon.context?.projectId ?? null;
  state.agents = new Map();
  state.tasks = new Map();
  if (state.projectId) {
    const agents = await muon.agents.list({ projectId: state.projectId });
    state.agents = new Map(agents.map((a) => [a.id, a]));
    await readMissing();
  }
  render();
}

/** A list that changed, from its event. An agent the board hasn't met is looked up first. */
async function takeTasks(agentId, tasks) {
  if (!state.agents.has(agentId)) {
    const agent = await muon.agents.get(agentId);
    if (agent?.projectId !== state.projectId) return;
    state.agents.set(agent.id, agent);
  }
  state.tasks.set(agentId, tasks);
  renderSoon();
}

/** What a card or lane shows of an agent; other changes (cost, activity) leave the board alone. */
const shown = (agent) => agent && `${agent.title}|${agent.color}|${agent.archived}|${agent.parentId}|${agent.kind}`;

function onAgentEvent(event) {
  if (event.type === "tasks") {
    void takeTasks(event.agentId, event.tasks).catch(report);
    return;
  }
  if (!event.agent || event.agent.projectId !== state.projectId) return;
  const before = state.agents.get(event.agent.id);
  state.agents.set(event.agent.id, event.agent);
  if (shown(before) === shown(event.agent)) return;
  // A new thread, or one back from Done, needs its lists read.
  void readMissing().then(renderSoon, report);
}

/** The engine sends the changed list as a `tasks` event, which redraws the board. */
async function edit(agentId, ops) {
  if (ops.length === 0) return;
  try {
    await muon.agents.editTasks(agentId, ops);
  } catch (err) {
    await muon.ui.toast("Couldn't change the tasks", { kind: "error", description: err.message });
  }
}

function report(err) {
  console.error("board:", err);
}

// ---- View state ---------------------------------------------------------------------------

function saveView() {
  muon.storage.set("view", state.view).catch(report);
}

/** Opened from a thread's task list (`params.agentId`) or "Open board": show that thread. */
function followParams(params) {
  const key = JSON.stringify(params ?? null);
  if (key === lastParams) return;
  lastParams = key;
  if (params?.show === "thread") state.selection = "this";
  if (typeof params?.agentId === "string") {
    const thread = threadOf(params.agentId, state.agents);
    state.selection = !thread || thread.id === thisThread() ? "this" : [thread.id];
  }
}

// ---- Rendering --------------------------------------------------------------------------

let pending = null;
function renderSoon() {
  pending ??= setTimeout(() => {
    pending = null;
    render();
  }, 100);
}

function render() {
  // Replacing the cards mid-drag would cancel it.
  if (drag) {
    renderWhenDropped = true;
    return;
  }
  for (const tab of document.querySelectorAll("[data-group]")) tab.setAttribute("aria-selected", String(tab.dataset.group === state.view.group));
  $("show-done").checked = state.view.showDone;
  $("show-cancelled").checked = state.view.showCancelled;

  const all = boardLists([...state.agents.values()], state.tasks, { includeDone: state.view.showDone });
  const threads = boardThreads(all);
  if (Array.isArray(state.selection)) {
    const known = state.selection.filter((id) => threads.some((t) => t.id === id));
    state.selection = known.length > 0 ? known : "all";
  }
  const picked = selectedThreads(state.selection, thisThread());
  const shown = filterLists(all, { threads: picked, text: state.text });
  renderChips(threads);

  const board = $("board");
  board.className = state.view.group === "thread" ? "by-thread" : "by-status";
  board.replaceChildren(...(state.view.group === "thread" ? threadLanes(shown).map(lane) : [columns(cardsByStatus(shown), null)]));

  const empty = emptyState(all, shown);
  board.hidden = empty !== null;
  $("empty").hidden = empty === null;
  $("empty-title").textContent = empty?.title ?? "";
  $("empty-detail").textContent = empty?.detail ?? "";
  // A new task goes to the one thread in view.
  $("add").hidden = picked?.size !== 1;
}

function emptyState(all, shown) {
  if (!state.projectId) return { title: "Open a project to see its tasks", detail: "" };
  if (shown.length > 0) return null;
  if (all.length > 0 && state.text.trim()) return { title: "No tasks match", detail: "" };
  return { title: "No tasks yet", detail: "Agents add tasks when they plan multi-step work." };
}

function renderChips(threads) {
  const chips = [chip("All", null, state.selection === "all", () => select("all"))];
  if (thisThread()) chips.push(chip("This thread", null, state.selection === "this", () => select("this")));
  for (const thread of threads) {
    const on = Array.isArray(state.selection) && state.selection.includes(thread.id);
    chips.push(chip(thread.title, thread.color, on, () => toggleThread(thread.id)));
  }
  // One thread alone needs no chips.
  $("chips").replaceChildren(...(threads.length > 1 || thisThread() ? chips : []));
}

function chip(label, color, pressed, onClick) {
  const el = document.createElement("button");
  el.type = "button";
  el.className = "chip";
  el.setAttribute("aria-pressed", String(pressed));
  if (color !== null) el.append(dot(color));
  const text = document.createElement("span");
  text.textContent = label;
  el.append(text);
  el.addEventListener("click", onClick);
  return el;
}

function dot(color) {
  const el = document.createElement("span");
  el.className = "dot";
  el.style.background = `var(--agent-${color % 8})`;
  return el;
}

function select(selection) {
  state.selection = selection;
  render();
}

function toggleThread(threadId) {
  const picked = Array.isArray(state.selection) ? state.selection : [];
  select(picked.includes(threadId) ? picked.filter((id) => id !== threadId) : [...picked, threadId]);
}

function lane(thread) {
  const el = document.createElement("section");
  el.className = "lane";
  const open = !state.view.collapsed.includes(thread.id);
  const head = document.createElement("button");
  head.type = "button";
  head.className = "lane-head";
  head.setAttribute("aria-expanded", String(open));
  head.innerHTML = `<span class="chevron">›</span>`;
  const title = document.createElement("span");
  title.className = "m-truncate";
  title.textContent = thread.title;
  const count = document.createElement("span");
  count.className = "count m-muted m-text-xs m-tabular";
  count.textContent = String(thread.count);
  head.append(dot(thread.color), title, count);
  head.addEventListener("click", () => {
    state.view.collapsed = open ? [...state.view.collapsed, thread.id] : state.view.collapsed.filter((id) => id !== thread.id);
    saveView();
    render();
  });
  el.append(head);
  if (open) el.append(columns(thread.columns, thread.id));
  return el;
}

function columns(byStatus, laneThreadId) {
  const shown = visibleColumns(state.view.showCancelled);
  const el = document.createElement("div");
  el.className = "columns";
  el.style.setProperty("--columns", String(shown.length));
  el.append(...shown.map((c) => column(c, byStatus[c.status], laneThreadId)));
  return el;
}

function column({ status, title }, cards, laneThreadId) {
  const el = document.createElement("section");
  el.className = "column";
  el.innerHTML = `<header><span class="m-text-sm m-title"></span><span class="m-muted m-text-xs m-tabular"></span></header><div class="cards"></div>`;
  el.querySelector(".m-title").textContent = title;
  el.querySelector(".m-tabular").textContent = String(cards.length);
  const byKey = new Map(cards.map((c) => [c.key, c]));
  el.querySelector(".cards").append(...cards.map((c) => cardElement(c, laneThreadId !== null)));

  const targetOf = (event) => {
    const over = event.target.closest?.(".card");
    return { status, lane: laneThreadId, before: over ? (byKey.get(over.dataset.key) ?? null) : null, over };
  };
  el.addEventListener("dragover", (event) => {
    if (!drag) return;
    const target = targetOf(event);
    const allowed = canDrop(drag, target);
    // Not calling preventDefault is what refuses the drop (and shows the no-drop cursor).
    if (allowed) {
      event.preventDefault();
      event.dataTransfer.dropEffect = "move";
    }
    const sameList = target.before?.agentId === drag.agentId;
    mark(el, allowed ? "drop" : "refuse", allowed && sameList ? target.over : null);
  });
  el.addEventListener("dragleave", (event) => {
    if (!el.contains(event.relatedTarget)) mark(null);
  });
  el.addEventListener("drop", (event) => {
    event.preventDefault();
    const dropped = drag && planDrop(boardLists([...state.agents.values()], state.tasks, { includeDone: true }), drag, targetOf(event));
    mark(null);
    if (dropped) void edit(dropped.agentId, dropped.ops);
  });
  return el;
}

/** Shows where a drag would land, or that it can't; null clears it. */
function mark(columnEl, kind, beforeEl = null) {
  for (const el of document.querySelectorAll(".column.drop, .column.refuse")) {
    if (el !== columnEl) el.classList.remove("drop", "refuse");
  }
  for (const el of document.querySelectorAll(".card.before")) {
    if (el !== beforeEl) el.classList.remove("before");
  }
  if (columnEl) {
    columnEl.classList.toggle("drop", kind === "drop");
    columnEl.classList.toggle("refuse", kind === "refuse");
  }
  beforeEl?.classList.add("before");
  $("refused").hidden = kind !== "refuse";
}

function cardElement(card, inLane) {
  const { task } = card;
  const el = document.createElement("article");
  el.className = `card m-card ${task.status}`;
  el.draggable = true;
  el.tabIndex = 0;
  el.dataset.key = card.key;
  el.title = "Open in its thread";
  el.innerHTML = `<div class="head"><muon-status></muon-status><span class="title m-text-sm"></span><muon-button class="remove" variant="ghost" size="icon-xs" aria-label="Remove">×</muon-button></div>`;
  el.querySelector("muon-status").setAttribute("status", STATUS_GLYPH[task.status]);
  el.querySelector(".title").textContent = task.title;
  for (const text of [task.detail, task.note].filter(Boolean)) {
    const line = document.createElement("div");
    line.className = "line m-muted m-text-xs";
    line.textContent = text;
    el.append(line);
  }
  // Its thread, unless the lane already says so; a subagent's list names the subagent.
  const owner = inLane ? card.subagent : card.subagent ? `${card.threadTitle} · ${card.subagent}` : card.threadTitle;
  if (owner) {
    const meta = document.createElement("div");
    meta.className = "meta m-muted m-text-xs";
    const name = document.createElement("span");
    name.className = "m-truncate";
    name.textContent = owner;
    meta.append(dot(card.color), name);
    el.append(meta);
  }

  const open = () => muon.ui.openAgent(card.agentId, { taskId: task.id }).catch(report);
  el.addEventListener("click", (event) => {
    if (!event.target.closest(".remove")) void open();
  });
  el.addEventListener("keydown", (event) => {
    if (event.key === "Enter" && event.target === el) void open();
  });
  el.querySelector(".remove").addEventListener("click", () => void edit(card.agentId, [{ op: "remove", id: task.id }]));
  el.addEventListener("dragstart", (event) => {
    drag = card;
    event.dataTransfer.effectAllowed = "move";
    event.dataTransfer.setData("text/plain", task.title);
    el.classList.add("dragging");
  });
  el.addEventListener("dragend", () => {
    drag = null;
    el.classList.remove("dragging");
    mark(null);
    if (renderWhenDropped) {
      renderWhenDropped = false;
      render();
    }
  });
  return el;
}

// ---- Controls -----------------------------------------------------------------------------

for (const tab of document.querySelectorAll("[data-group]")) {
  tab.addEventListener("click", () => {
    state.view.group = tab.dataset.group;
    saveView();
    render();
  });
}
$("show-done").addEventListener("change", (event) => {
  state.view.showDone = event.target.checked;
  saveView();
  void readMissing().then(render, report);
});
$("show-cancelled").addEventListener("change", (event) => {
  state.view.showCancelled = event.target.checked;
  saveView();
  render();
});
$("filter").addEventListener("input", (event) => {
  state.text = event.target.value;
  render();
});
$("add").addEventListener("submit", (event) => {
  event.preventDefault();
  const input = $("title");
  const title = input.value.trim();
  const picked = selectedThreads(state.selection, thisThread());
  if (!title || picked?.size !== 1) return;
  input.value = "";
  void edit([...picked][0], [{ op: "add", title }]);
});

await muon.ready;
state.view = { ...state.view, ...((await muon.storage.get("view").catch(() => undefined)) ?? {}) };
muon.agents.onEvent(onAgentEvent);
muon.onContext((context) => {
  if ((context.projectId ?? null) !== state.projectId) {
    void reload()
      .then(() => {
        followParams(context.params);
        render();
      })
      .catch(report);
  } else {
    followParams(context.params);
    render();
  }
});
await reload();
followParams(muon.context?.params);
render();
