// Thread tidy's background page: the commands its menu items and ⌘K run, and the "idle" mark.
// It sees thread titles and status only (agents:read) and organizes with threads:organize, which
// renames, files and moves to Done but never deletes.
import { muon } from "../../_sdk/muon.js";
import { folderItems, folderPath, idleThreads, isThread, isTicket, noteActivity, withTicket } from "./tidy.js";

const HOUR_MS = 60 * 60 * 1000;

let lastActive = {};
/** Threads marked idle now. */
const marked = new Set();
/** The threads the last tidy moved, so Undo can bring them back. */
let lastMoved = [];

async function settings() {
  const [days, folders] = await Promise.all([muon.settings.get("threadTidy.idleDays"), muon.settings.get("threadTidy.folders")]);
  return { days: days ?? 3, folders: folders ?? [] };
}

/** The thread a command is for: the one right-clicked, or one the user picks. */
async function threadFor(args) {
  if (args?.agentId) return args.agentId;
  const threads = (await muon.agents.list()).filter((a) => isThread(a) && !a.archived);
  if (threads.length === 0) return null;
  const items = threads.sort((a, b) => b.startedAt - a.startedAt).map((t) => ({ label: t.title, value: t.id }));
  return muon.ui.pick("Which thread?", items);
}

async function setIdle(agentId, idle) {
  if (marked.has(agentId) === idle) return;
  if (idle) marked.add(agentId);
  else marked.delete(agentId);
  await muon.ui.setThreadMark(agentId, "idle", idle).catch(() => {});
}

async function markIdle() {
  const { days } = await settings();
  const agents = await muon.agents.list();
  const idle = new Set(idleThreads(agents, lastActive, Date.now(), days).map((a) => a.id));
  // Marks are kept across launches, so each thread is set once at the start.
  for (const agent of agents.filter(isThread)) {
    if (idle.has(agent.id)) marked.delete(agent.id);
    else marked.add(agent.id);
    await setIdle(agent.id, idle.has(agent.id));
  }
}

await muon.ready;
lastActive = (await muon.storage.get("lastActive")) ?? {};

muon.onCommand("fileThread", async (args) => {
  const agentId = await threadFor(args);
  if (!agentId) return;
  const picked = await muon.ui.pick("File in folder", folderItems((await settings()).folders));
  if (picked === null) return;
  await muon.agents.moveToFolder(agentId, folderPath(picked));
});

muon.onCommand("addTicket", async (args) => {
  const agentId = await threadFor(args);
  const agent = agentId && (await muon.agents.get(agentId));
  if (!agent) return;
  const ticket = await muon.ui.input("Ticket number", { placeholder: "LIN-42", message: agent.title });
  if (ticket === null) return;
  if (!isTicket(ticket)) {
    await muon.ui.toast(`“${ticket}” isn't a ticket number`, { kind: "error", description: "Write it like LIN-42." });
    return;
  }
  await muon.agents.rename(agentId, withTicket(ticket, agent.title));
});

muon.onCommand("tidyIdle", async (args) => {
  const { days } = await settings();
  const agents = await muon.agents.list(args?.projectId ? { projectId: args.projectId } : {});
  const idle = idleThreads(agents, lastActive, Date.now(), days);
  if (idle.length === 0) {
    await muon.ui.toast("No idle threads", { description: `None has sat for ${days} days.` });
    return;
  }
  const what = idle.length === 1 ? "1 idle thread" : `${idle.length} idle threads`;
  const ok = await muon.ui.confirm(`Move ${what} to Done?`, { message: idle.map((t) => t.title).join("\n"), confirmLabel: "Move to Done" });
  if (!ok) return;
  for (const thread of idle) await muon.agents.archive(thread.id, true);
  lastMoved = idle.map((t) => t.id);
  await muon.ui.toast(`Moved ${what} to Done`, { actions: [{ label: "Undo", command: "muon-samples.thread-tidy.undoTidy" }] });
});

muon.onCommand("undoTidy", async () => {
  for (const id of lastMoved) await muon.agents.archive(id, false).catch(() => {});
  lastMoved = [];
});

let saving = null;
muon.agents.onEvent((event) => {
  const next = noteActivity(lastActive, event, Date.now());
  if (next === lastActive) return;
  lastActive = next;
  // A working thread stops being idle; storage is written at most once a minute.
  void setIdle(event.agent.id, false);
  saving ??= setTimeout(() => {
    saving = null;
    void muon.storage.set("lastActive", lastActive);
  }, 60_000);
});

await markIdle();
setInterval(() => void markIdle(), HOUR_MS);
