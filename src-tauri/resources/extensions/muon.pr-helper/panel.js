// The Pull request panel: the active thread's PR and its checks, from the GitHub CLI.
import { muon } from "../../_sdk/muon.js";

const $ = (id) => document.getElementById(id);
const FIELDS = "number,title,state,isDraft,url,reviewDecision,statusCheckRollup";
/** What gh prints when nobody is signed in. */
const SIGNED_OUT = /gh auth login|not logged in|authentication required/i;

/** A check's outcome as Muon's status glyph. */
function glyph(check) {
  const outcome = (check.conclusion || check.state || check.status || "").toUpperCase();
  if (["SUCCESS", "NEUTRAL", "SKIPPED"].includes(outcome)) return "done";
  if (["FAILURE", "ERROR", "CANCELLED", "TIMED_OUT", "ACTION_REQUIRED"].includes(outcome)) return "failed";
  return "working";
}

function show(title, detail, { canOpen = false } = {}) {
  $("message").hidden = false;
  $("message").querySelector(".m-empty-title").textContent = title;
  $("message").querySelector(".m-muted").textContent = detail;
  $("open").hidden = !canOpen;
  $("heading").replaceChildren();
  $("checks").replaceChildren();
}

async function load() {
  const threadId = muon.context?.threadId;
  if (!threadId) return show("Open a thread", "The panel shows the pull request for the thread's branch.");
  const result = await muon.shell.run(threadId, `gh pr view --json ${FIELDS}`);
  if (result.exitCode === 127) return show("GitHub CLI not installed", "Install it with brew install gh, then run gh auth login. Then Refresh.");
  if (result.exitCode !== 0 && SIGNED_OUT.test(result.output)) return show("Not signed in to GitHub", "Run gh auth login in a terminal, then Refresh.");
  if (result.exitCode !== 0) {
    const none = /no pull requests? found/i.test(result.output);
    return none ? show("No pull request yet", "Open one from this thread's branch.", { canOpen: true }) : show("Couldn't read the pull request", result.output.trim().split("\n").at(-1) ?? "");
  }
  const pr = JSON.parse(result.output.slice(result.output.indexOf("{")));
  $("message").hidden = true;
  $("open").hidden = true;

  const title = document.createElement("a");
  title.href = pr.url;
  title.className = "m-title m-truncate";
  title.textContent = `#${pr.number} ${pr.title}`;
  title.addEventListener("click", (event) => {
    event.preventDefault();
    void muon.ui.openUrl(pr.url);
  });
  const state = document.createElement("div");
  state.className = "m-row m-gap-2";
  const badge = document.createElement("span");
  badge.className = "m-badge m-badge-outline";
  badge.textContent = pr.isDraft ? "Draft" : pr.state.toLowerCase().replace(/^./, (c) => c.toUpperCase());
  state.append(badge);
  if (pr.reviewDecision) {
    const review = document.createElement("span");
    review.className = "m-muted m-text-sm";
    review.textContent = pr.reviewDecision.toLowerCase().replaceAll("_", " ");
    state.append(review);
  }
  $("heading").replaceChildren(title, state);

  const checks = pr.statusCheckRollup ?? [];
  $("checks").replaceChildren(
    ...checks.map((check) => {
      const li = document.createElement("li");
      li.className = "m-list-row check";
      const status = document.createElement("muon-status");
      status.setAttribute("status", glyph(check));
      const name = document.createElement("span");
      name.className = "m-truncate";
      name.textContent = check.name || check.context || "Check";
      li.append(status, name);
      return li;
    }),
  );
  if (checks.length === 0) $("checks").replaceChildren(Object.assign(document.createElement("li"), { className: "m-muted m-text-sm", textContent: "No checks." }));
}

function reload() {
  load().catch((err) => show("Couldn't read the pull request", err.message));
}

$("refresh").addEventListener("click", reload);
$("open").addEventListener("click", () => void muon.commands.execute("muon.pr-helper.openPr"));
await muon.ready;
muon.onContext(reload);
reload();
