// Muon extension SDK: how an extension's page talks to Muon (docs/extensions-design.md §8, §19).
//
//   import { muon } from "muon-ext://localhost/_sdk/muon.js";
//   await muon.ready;
//   const agents = await muon.agents.list();
//
// Pages run in a sandboxed frame with no network and no access to the app. Every call below is a
// postMessage to Muon, which checks it against the permissions the user granted and answers or
// rejects with a `MuonError` (`code`: permission_denied, not_found, invalid, rate_limited, internal).
// Types: muon.d.ts, next to this file. Styles: muon.css is linked for you unless the manifest sets
// "styles": "none"; ui.js and react.js add components.
//
// Kept in step with src/lib/extension-host-api.ts by src/features/extensions/host/sdk.test.ts.

const PROTOCOL = 1;
const host = window.parent;

export class MuonError extends Error {
  constructor(code, message) {
    super(message);
    this.name = "MuonError";
    this.code = code;
  }
}

// ---- Wire -------------------------------------------------------------------------

let nextId = 1;
const waiting = new Map();

function post(message) {
  host.postMessage({ muon: PROTOCOL, ...message }, "*");
}

/** Calls a host method; resolves with its result or rejects with a MuonError. */
function call(method, params = {}) {
  return new Promise((resolve, reject) => {
    const id = nextId++;
    waiting.set(id, { resolve, reject });
    post({ id, method, params });
  });
}

/** Handlers for the host's own calls to this page. */
const frameMethods = {
  init(params) {
    state.extension = Object.freeze({ ...params.extension });
    state.context = params.context;
    applyTheme(params.theme);
    resolveReady();
    return null;
  },
  async command({ name, args }) {
    const handler = commandHandlers.get(name);
    if (!handler) throw new MuonError("not_found", `This page has no handler for the command "${name}"`);
    return (await handler(args)) ?? null;
  },
  async hook({ registrationId, input }) {
    const handler = hookHandlers.get(registrationId);
    // An unknown hook proceeds; the page may have just removed it.
    return handler ? ((await handler(input)) ?? null) : null;
  },
};

/** Handlers for the host's events. */
const events = {
  context(context) {
    state.context = context;
    emit(contextListeners, context);
  },
  theme(theme) {
    applyTheme(theme);
  },
  agentEvent(event) {
    emit(agentListeners, event);
  },
  settingChanged({ key, value }) {
    for (const listener of settingListeners) listener(key, value);
  },
};

async function answer(id, method, params) {
  try {
    const handler = Object.hasOwn(frameMethods, method) ? frameMethods[method] : null;
    if (!handler) throw new MuonError("not_found", `Unknown method "${method}"`);
    post({ id, result: (await handler(params)) ?? null });
  } catch (err) {
    post({ id, error: { code: err instanceof MuonError ? err.code : "internal", message: String(err?.message ?? err) } });
  }
}

window.addEventListener("message", (event) => {
  if (event.source !== host) return;
  const message = event.data;
  if (!message || message.muon !== PROTOCOL) return;
  if (typeof message.method === "string") {
    void answer(message.id, message.method, message.params ?? {});
  } else if (typeof message.event === "string") {
    if (Object.hasOwn(events, message.event)) events[message.event](message.data);
  } else if (waiting.has(message.id)) {
    const { resolve, reject } = waiting.get(message.id);
    waiting.delete(message.id);
    if (message.error) reject(new MuonError(message.error.code, message.error.message));
    else resolve(message.result);
  }
});

// ---- State and listeners ---------------------------------------------------------------

const state = { extension: null, context: null, theme: null };
let resolveReady;
const ready = new Promise((resolve) => (resolveReady = resolve));

const contextListeners = new Set();
const themeListeners = new Set();
const agentListeners = new Set();
const settingListeners = new Set();
const commandHandlers = new Map();
const hookHandlers = new Map();

function emit(listeners, value) {
  for (const listener of listeners) listener(value);
}

function listen(listeners, callback) {
  listeners.add(callback);
  return () => listeners.delete(callback);
}

/** Sets Muon's live token values and the `dark` class, so muon.css (and the author's CSS) match. */
function applyTheme(theme) {
  if (!theme) return;
  state.theme = theme;
  const root = document.documentElement;
  for (const [name, value] of Object.entries(theme.tokens)) root.style.setProperty(`--${name}`, value);
  root.classList.toggle("dark", theme.dark);
  root.style.colorScheme = theme.dark ? "dark" : "light";
  emit(themeListeners, theme);
}

function warn(what) {
  return (err) => console.error(`muon: ${what} failed:`, err);
}

// ---- The API -------------------------------------------------------------------------

export const muon = {
  /** Resolves once Muon has sent the page its context and theme. */
  ready,
  get extension() {
    return state.extension;
  },
  get context() {
    return state.context;
  },
  get theme() {
    return state.theme;
  },
  onContext: (callback) => listen(contextListeners, callback),
  onTheme: (callback) => listen(themeListeners, callback),

  agents: {
    list: (filter = {}) => call("agents.list", filter),
    get: (agentId) => call("agents.get", { agentId }),
    /**
     * Status, activity, cost and spawn events, and `waiting` with the request id to answer; text and
     * tool events, and what a waiting agent asks, need transcripts:read.
     */
    onEvent(callback) {
      if (agentListeners.size === 0) call("agents.subscribe").catch(warn("agents.onEvent"));
      agentListeners.add(callback);
      return () => {
        if (agentListeners.delete(callback) && agentListeners.size === 0) call("agents.unsubscribe").catch(warn("agents.onEvent"));
      };
    },
    transcript: (agentId) => call("agents.transcript", { agentId }),
    send: (agentId, text, opts = {}) => call("agents.send", { agentId, text, ...opts }),
    startThread: (opts) => call("agents.startThread", opts),
    stop: (agentId) => call("agents.stop", { agentId }),
    resume: (agentId) => call("agents.resume", { agentId }),
    fork: (agentId, turn) => call("agents.fork", { agentId, turn }),
    answerQuestion: (requestId, answers) => call("agents.answerQuestion", { requestId, answers }),
    resolvePermission: (requestId, decision) => call("agents.resolvePermission", { requestId, decision }),
    configure: (agentId, options) => call("agents.configure", { agentId, options }),
    tasks: (agentId) => call("agents.tasks", { agentId }),
    editTasks: (agentId, ops) => call("agents.editTasks", { agentId, ops }),
    rename: (agentId, title) => call("agents.rename", { agentId, title }),
    archive: (agentId, archived = true) => call("agents.archive", { agentId, archived }),
    /** `folder`: names from the top level, like ["Reviews"]; null moves it to the top level. */
    moveToFolder: (agentId, folder) => call("agents.moveToFolder", { agentId, folder }),
    pin: (agentId, pinned = true) => call("agents.pin", { agentId, pinned }),
  },

  files: {
    list: (threadId) => call("files.list", { threadId }),
    read: (threadId, path) => call("files.read", { threadId, path }),
    write: (threadId, path, text) => call("files.write", { threadId, path, text }),
  },

  shell: {
    run: (threadId, command) => call("shell.run", { threadId, command }),
  },

  ui: {
    toast: (message, opts = {}) => call("ui.toast", { message, ...opts }),
    openPanel: (panelId, params) => call("ui.openPanel", { panelId, params }),
    openFile: (threadId, path, line) => call("ui.openFile", { threadId, path, line }),
    openAgent: (agentId, opts = {}) => call("ui.openAgent", { agentId, ...opts }),
    openUrl: (url) => call("ui.openUrl", { url }),
    setTitle: (title) => call("ui.setTitle", { title }),
    setStatus: (itemId, text) => call("ui.setStatus", { itemId, text }),
    notify: (title, opts = {}) => call("ui.notify", { title, ...opts }),
    setThreadMark: (agentId, markId, on) => call("ui.setThreadMark", { agentId, markId, on }),
    setBadge: (panelId, count) => call("ui.setBadge", { panelId, count }),
    pick: (title, items, opts = {}) => call("ui.pick", { title, items, ...opts }),
    confirm: (title, opts = {}) => call("ui.confirm", { title, ...opts }),
    input: (title, opts = {}) => call("ui.input", { title, ...opts }),
  },

  commands: {
    execute: (commandId, args) => call("commands.execute", { commandId, args }),
    /** Background page only: lists a command in ⌘K while it's registered and the page runs. */
    register(command, handler) {
      commandHandlers.set(command.id, handler);
      call("commands.register", command).catch(warn(`commands.register("${command.id}")`));
      return () => {
        if (commandHandlers.get(command.id) !== handler) return;
        commandHandlers.delete(command.id);
        call("commands.unregister", { id: command.id }).catch(warn("commands.unregister"));
      };
    },
  },

  settings: {
    get: (key) => call("settings.get", { key }),
    set: (key, value) => call("settings.set", { key, value }),
    onChange: (callback) => listen(settingListeners, callback),
  },

  storage: {
    get: async (key) => (await call("storage.get", { key })) ?? undefined,
    set: (key, value) => call("storage.set", { key, value }),
    delete: (key) => call("storage.delete", { key }),
    keys: () => call("storage.keys"),
  },

  net: {
    fetch: (url, init = {}) => call("net.fetch", { url, ...init }),
  },

  providers: {
    /** Every provider this project can see, with its models and whether it runs locally. */
    list: () => call("providers.list"),
  },

  clipboard: {
    writeText: (text) => call("clipboard.writeText", { text }),
  },

  hooks: {
    /**
     * Background page only. Runs `handler` for `event` (tool events filtered by `matcher`, a regex
     * over tool names) and resolves to the function that removes it.
     */
    async on(event, matcher, handler) {
      const { registrationId } = await call("hooks.on", { event, matcher: matcher ?? null });
      hookHandlers.set(registrationId, handler);
      return () => {
        if (!hookHandlers.delete(registrationId)) return Promise.resolve();
        return call("hooks.off", { registrationId });
      };
    },
  },

  /** Background page only: handles a `code` command from the manifest. */
  onCommand(name, handler) {
    commandHandlers.set(name, handler);
    return () => {
      if (commandHandlers.get(name) === handler) commandHandlers.delete(name);
    };
  },
};

export default muon;
