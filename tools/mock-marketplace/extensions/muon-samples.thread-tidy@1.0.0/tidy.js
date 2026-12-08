// Thread tidy's decisions, apart from Muon so they're tested on their own: which threads count as
// idle, what File in folder offers, and how a ticket number goes into a thread's name.

const DAY_MS = 24 * 60 * 60 * 1000;
const ACTIVE = new Set(["thinking", "working", "waiting"]);

/** Threads and forks; subagents and context agents follow their thread. */
export function isThread(agent) {
  return agent.kind === "thread" || agent.kind === "fork";
}

/**
 * Threads not in Done that haven't worked for `days`: since they started, or since this extension
 * last saw them working (`lastActive`, by id), whichever is later. Oldest first.
 */
export function idleThreads(agents, lastActive, now, days) {
  const since = (agent) => Math.max(agent.startedAt, lastActive[agent.id] ?? agent.startedAt);
  return agents
    .filter((a) => isThread(a) && !a.archived && !ACTIVE.has(a.status) && now - since(a) >= days * DAY_MS)
    .sort((a, b) => since(a) - since(b));
}

/** `lastActive` after an agent event: a thread that's working now is active now. */
export function noteActivity(lastActive, event, now) {
  const agent = event.agent;
  if (!agent || !isThread(agent) || !ACTIVE.has(agent.status)) return lastActive;
  return { ...lastActive, [agent.id]: now };
}

/** File in folder's rows: each folder from the setting, then the top level. */
export function folderItems(folders) {
  const named = folders.map((f) => f.trim()).filter(Boolean);
  return [...named.map((path) => ({ label: path, value: path })), { label: "Top level", description: "Out of any folder", value: "" }];
}

/** "Parent/Child" as the folder path Muon takes; "" is the top level (null). */
export function folderPath(value) {
  const names = value
    .split("/")
    .map((n) => n.trim())
    .filter(Boolean);
  return names.length > 0 ? names : null;
}

/** "LIN-42 · Fix the login redirect", replacing a ticket number the name already starts with. */
export function withTicket(ticket, title) {
  const id = ticket.trim().toUpperCase();
  const rest = title.replace(/^[A-Z][A-Z0-9]*-\d+ · /, "");
  return id ? `${id} · ${rest}` : rest;
}

/** A ticket number like LIN-42 or ABC-7. */
export function isTicket(text) {
  return /^[A-Za-z][A-Za-z0-9]*-\d+$/.test(text.trim());
}
