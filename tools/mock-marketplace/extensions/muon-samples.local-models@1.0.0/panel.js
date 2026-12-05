// The Local models panel: what Ollama has pulled, and a "Pull model" that runs `ollama pull` in
// the active thread's worktree, so its progress shows in the thread's processes.
import { muon } from "../../_sdk/muon.js";

const $ = (id) => document.getElementById(id);
/** Ollama model names: letters, digits and . _ - : / */
const MODEL_NAME = /^[\w.\-:/]+$/;

function formatSize(bytes) {
  return bytes >= 1e9 ? `${(bytes / 1e9).toFixed(1)} GB` : `${Math.round(bytes / 1e6)} MB`;
}

function show(title, detail) {
  $("message").hidden = false;
  $("table").hidden = true;
  $("message").querySelector(".m-empty-title").textContent = title;
  $("message").querySelector(".m-muted").textContent = detail;
}

async function load() {
  const base = String((await muon.settings.get("localModels.ollamaUrl")) || "http://localhost:11434").replace(/\/$/, "");
  let response;
  try {
    response = await muon.net.fetch(`${base}/api/tags`);
  } catch (err) {
    if (err.code === "permission_denied") return show("Not allowed", `This extension may only connect to http://localhost:11434, not ${base}.`);
    return show("Ollama isn't running", "Start it with ollama serve, then refresh.");
  }
  if (response.status !== 200) return show("Ollama answered with an error", `HTTP ${response.status}`);
  const { models = [] } = JSON.parse(response.text);
  if (models.length === 0) return show("No models yet", "Pull one below.");
  $("message").hidden = true;
  $("table").hidden = false;
  $("rows").replaceChildren(
    ...models.map((model) => {
      const tr = document.createElement("tr");
      const name = document.createElement("td");
      name.className = "m-mono m-text-sm";
      name.textContent = model.name;
      const size = document.createElement("td");
      size.className = "size m-tabular m-muted";
      size.textContent = formatSize(model.size);
      tr.append(name, size);
      return tr;
    }),
  );
}

function updatePullHint() {
  $("pull-hint").textContent = muon.context?.threadId ? "Runs ollama pull in this thread; watch it in Processes." : "Open a thread to pull models.";
}

$("refresh").addEventListener("click", () => void load());
$("pull").addEventListener("submit", async (event) => {
  event.preventDefault();
  const threadId = muon.context?.threadId;
  const name = $("name").value.trim();
  if (!threadId || !name) return;
  if (!MODEL_NAME.test(name)) return void muon.ui.toast("That isn't a model name", { kind: "error" });
  await muon.ui.toast(`Pulling ${name}…`);
  const result = await muon.shell.run(threadId, `ollama pull '${name}'`);
  if (result.exitCode === 0) await muon.ui.toast(`Pulled ${name}`, { kind: "success" });
  else await muon.ui.toast(`Couldn't pull ${name}`, { kind: "error", description: result.timedOut ? "It took longer than the command timeout." : result.output.trim().split("\n").at(-1) });
  await load();
});

await muon.ready;
muon.onContext(updatePullHint);
updatePullHint();
await load();
