// The Pull request panel: inspect the active thread's branch, create a PR directly
// or with the agent, and follow an existing PR's status and checks.
import { muon } from "../../_sdk/muon.js";
import {
  buildCreateCommand,
  buildInspectCommand,
  buildPushCommand,
  commitsToMarkdown,
  defaultPrBody,
  defaultPrTitle,
  isOpenPr,
  lastErrorLine,
  parseInspectOutput,
  parseRepoFromPrUrl,
  prStateInfo,
  splitUpstream,
  summarizeChecks,
} from "./pr.js";

const $ = (id) => document.getElementById(id);

const EMPTY_ICONS = {
  pr: `<svg class="icon icon-lg" viewBox="0 0 24 24"><circle cx="18" cy="18" r="3"/><circle cx="6" cy="6" r="3"/><path d="M13 6h3a2 2 0 0 1 2 2v7"/><line x1="6" x2="6" y1="9" y2="21"/></svg>`,
  terminal: `<svg class="icon icon-lg" viewBox="0 0 24 24"><polyline points="4 17 10 11 4 5"/><line x1="12" x2="20" y1="19" y2="19"/></svg>`,
  alert: `<svg class="icon icon-lg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="10"/><line x1="12" x2="12" y1="8" y2="12"/><line x1="12" x2="12.01" y1="16" y2="16"/></svg>`,
};

const state = {
  threadId: null,
  /** Current create-PR inspection payload, if in create mode. */
  create: null,
  /** Current existing PR payload, if in PR mode. */
  pr: null,
  /** Base branch chosen by the user for the current thread. */
  selectedBase: "",
  /** Thread+branch key for preserving user edits across refreshes. */
  draftKey: null,
  dirtyTitle: false,
  dirtyBody: false,
  previewing: false,
  detailsOpen: false,
  loading: false,
  submitting: false,
  loadToken: 0,
};

function plural(count, one, many = `${one}s`) {
  return `${count} ${count === 1 ? one : many}`;
}

function setLoading(busy) {
  state.loading = busy;
  $("refresh").disabled = busy || state.submitting;
  $("refresh-icon").classList.toggle("spinning", busy);
}

function showView(name) {
  $("view-empty").hidden = name !== "empty";
  $("view-create").hidden = name !== "create";
  $("view-pr").hidden = name !== "pr";
}

function showEmpty({ icon = "pr", title, detail = "", cmd = "", showRefresh = false }) {
  state.create = null;
  state.pr = null;
  showView("empty");
  $("empty-icon").innerHTML = EMPTY_ICONS[icon] ?? EMPTY_ICONS.pr;
  $("empty-title").textContent = title;
  $("empty-detail").textContent = detail;
  $("empty-detail").hidden = !detail;
  $("empty-cmd").textContent = cmd;
  $("empty-cmd").hidden = !cmd;
  $("empty-actions").hidden = !showRefresh;
}

function setPreviewMode(preview) {
  state.previewing = preview;
  $("tab-write").setAttribute("aria-selected", String(!preview));
  $("tab-preview").setAttribute("aria-selected", String(preview));
  $("pr-body").hidden = preview;
  $("pr-preview-wrap").hidden = !preview;
  if (preview) {
    const text = $("pr-body").value.trim();
    $("pr-preview").hidden = !text;
    $("pr-preview-empty").hidden = Boolean(text);
    if (text) $("pr-preview").text = text;
  }
}

function setCreateError(message) {
  $("create-error").hidden = !message;
  $("create-error-text").textContent = message || "";
}

function setSubmitting(busy, statusText = "") {
  state.submitting = busy;
  $("refresh").disabled = busy || state.loading;
  $("base-select").disabled = busy;
  $("pr-title").toggleAttribute("disabled", busy);
  $("pr-body").toggleAttribute("disabled", busy);
  $("pr-draft").disabled = busy;
  $("insert-commits").disabled = busy;
  $("open-with-agent").disabled = busy;
  $("submit-status").hidden = !busy;
  $("submit-status-text").textContent = statusText;
  updateCreateButtons();
}

function updateCreateButtons() {
  const data = state.create;
  if (!data) return;
  const draft = $("pr-draft").checked;
  const sameBranch = data.branch === data.base;
  const hasCommits = data.commitCount > 0;
  const hasDirtyOnly = !hasCommits && data.dirtyFiles.length > 0;
  const titleReady = $("pr-title").value.trim().length > 0;
  const canCreate = !state.submitting && !sameBranch && hasCommits && titleReady;

  const submitBtn = $("create-submit");
  const agentBtn = $("open-with-agent");
  submitBtn.textContent = draft ? "Create draft PR" : "Create PR";
  submitBtn.disabled = !canCreate;

  // When uncommitted files exist with no commits yet, promote "Open with agent" as the primary action.
  submitBtn.setAttribute("variant", hasDirtyOnly ? "outline" : "primary");
  agentBtn.setAttribute("variant", hasDirtyOnly ? "primary" : "outline");
  agentBtn.disabled = state.submitting || sameBranch;
}

function renderDrawer(data) {
  const hasDetails = data.commits.length > 0 || data.files.length > 0;
  $("toggle-details").hidden = !hasDetails;
  if (!hasDetails) {
    state.detailsOpen = false;
    $("details-drawer").hidden = true;
    $("toggle-details").setAttribute("aria-expanded", "false");
    return;
  }

  $("toggle-details").setAttribute("aria-expanded", String(state.detailsOpen));
  $("details-drawer").hidden = !state.detailsOpen;

  $("drawer-commits-section").hidden = data.commits.length === 0;
  const shownCommits = data.commits.slice(0, 10);
  const commitNodes = shownCommits.map((commit) => {
    const li = document.createElement("li");
    li.className = "commit-row";
    const hash = document.createElement("span");
    hash.className = "commit-hash";
    hash.textContent = commit.hash;
    const subject = document.createElement("span");
    subject.className = "m-truncate";
    subject.textContent = commit.subject;
    subject.title = commit.subject;
    li.append(hash, subject);
    return li;
  });
  if (data.commitCount > shownCommits.length) {
    const more = document.createElement("li");
    more.className = "commit-row m-muted m-text-xs";
    more.textContent = `+ ${data.commitCount - shownCommits.length} more`;
    commitNodes.push(more);
  }
  $("drawer-commits").replaceChildren(...commitNodes);

  $("drawer-files-section").hidden = data.files.length === 0;
  const fileNodes = data.files.map((file) => {
    const li = document.createElement("li");
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "file-row";
    btn.title = `Open ${file.path}`;
    btn.addEventListener("click", () => {
      if (state.threadId) void muon.ui.openFile(state.threadId, file.path);
    });

    const mark = document.createElement("span");
    mark.className = "file-status";
    mark.textContent = file.status;

    const slash = file.path.lastIndexOf("/");
    const nameWrap = document.createElement("span");
    nameWrap.className = "file-name-wrap";
    const baseName = document.createElement("span");
    baseName.className = "file-base";
    baseName.textContent = slash >= 0 ? file.path.slice(slash + 1) : file.path;
    nameWrap.append(baseName);
    if (slash > 0) {
      const dir = document.createElement("span");
      dir.className = "file-dir";
      dir.textContent = file.path.slice(0, slash);
      nameWrap.append(dir);
    }

    const diff = document.createElement("span");
    diff.className = "file-diff m-tabular";
    if (file.binary) {
      const bin = document.createElement("span");
      bin.className = "m-muted";
      bin.textContent = "bin";
      diff.append(bin);
    } else {
      const add = document.createElement("span");
      add.className = "stat-add";
      add.textContent = `+${file.additions}`;
      const del = document.createElement("span");
      del.className = "stat-del";
      del.textContent = `−${file.deletions}`;
      diff.append(add, del);
    }

    btn.append(mark, nameWrap, diff);
    li.append(btn);
    return li;
  });
  $("drawer-files").replaceChildren(...fileNodes);
}

function renderCreate(data) {
  state.create = data;
  state.pr = null;
  showView("create");

  $("topbar-label").textContent = data.repo ?? "Pull request";
  // Once shared under a name, that's the branch the pull request comes from.
  const shared = splitUpstream(data.upstream);
  const headName = shared?.branch ?? data.branch;
  $("create-branch").textContent = headName;
  $("create-branch-pill").title = shared ? `${data.branch} → ${data.upstream}` : data.branch;
  $("create-branch-btn").hidden = Boolean(shared);

  const baseSelect = $("base-select");
  baseSelect.replaceChildren(
    ...data.baseBranches.map((name) => {
      const option = document.createElement("option");
      option.value = name;
      option.textContent = name;
      option.selected = name === data.base;
      return option;
    }),
  );
  baseSelect.value = data.base;

  $("create-commits-count").textContent = plural(data.commitCount, "commit");
  $("create-files-count").textContent = plural(data.files.length, "file");
  const hasDiff = data.files.length > 0 && (data.additions > 0 || data.deletions > 0);
  $("create-diff-counts").hidden = !hasDiff;
  $("create-add").textContent = `+${data.additions}`;
  $("create-del").textContent = `−${data.deletions}`;

  if (!data.upstream) {
    $("create-push-state").textContent = "Local";
  } else if (data.unpushedCount > 0) {
    $("create-push-state").textContent = `${data.unpushedCount} unpushed`;
  } else {
    $("create-push-state").textContent = "Pushed";
  }

  renderDrawer(data);

  // Notice banner: same branch, dirty tree, or zero commits ahead.
  const notice = $("create-notice");
  const noticeText = $("create-notice-text");
  if (data.branch === data.base) {
    notice.hidden = false;
    notice.dataset.tone = "warning";
    noticeText.textContent = `This thread is on ${data.base}. Switch to another branch to open a pull request.`;
  } else if (data.dirtyFiles.length > 0 && data.commitCount === 0) {
    notice.hidden = false;
    notice.dataset.tone = "warning";
    noticeText.textContent = `${plural(data.dirtyFiles.length, "uncommitted file")}. Commit them first, or choose Open with agent to commit and open the PR.`;
  } else if (data.dirtyFiles.length > 0) {
    notice.hidden = false;
    notice.dataset.tone = "warning";
    noticeText.textContent = `${plural(data.dirtyFiles.length, "uncommitted file")} will stay out of the PR unless you commit them first.`;
  } else if (data.commitCount === 0) {
    notice.hidden = false;
    notice.dataset.tone = "info";
    noticeText.textContent = `No commits ahead of ${data.base} yet.`;
  } else {
    notice.hidden = true;
  }

  // Initialize title and body once per thread+branch without overwriting user edits.
  const nextDraftKey = `${state.threadId}:${data.branch}`;
  if (state.draftKey !== nextDraftKey) {
    state.draftKey = nextDraftKey;
    state.dirtyTitle = false;
    state.dirtyBody = false;
    $("pr-draft").checked = false;
    setPreviewMode(false);
    setCreateError("");
  }
  if (!state.dirtyTitle) {
    $("pr-title").value = defaultPrTitle(headName, data.commits);
  }
  if (!state.dirtyBody) {
    $("pr-body").value = defaultPrBody(data.commits);
  }
  $("insert-commits").hidden = data.commits.length === 0;

  updateCreateButtons();
}

function renderExistingPr(pr) {
  state.pr = pr;
  state.create = null;
  showView("pr");

  $("topbar-label").textContent = parseRepoFromPrUrl(pr.url) ?? `Pull request #${pr.number}`;
  const info = prStateInfo(pr);
  $("pr-state-pill").dataset.tone = info.tone;
  $("pr-state-label").textContent = info.label;
  $("pr-number").textContent = `#${pr.number}`;

  const reviewEl = $("pr-review");
  if (info.review) {
    reviewEl.hidden = false;
    reviewEl.dataset.tone = info.review.tone;
    reviewEl.textContent = info.review.label;
  } else {
    reviewEl.hidden = true;
  }

  const titleLink = $("pr-title-link");
  titleLink.textContent = pr.title;
  titleLink.href = pr.url;

  const refs = pr.headRefName && pr.baseRefName ? `${pr.headRefName} → ${pr.baseRefName}` : "";
  $("pr-refs").textContent = refs;

  const hasDiffStats = typeof pr.changedFiles === "number";
  $("pr-diff-sep").hidden = !refs || !hasDiffStats;
  $("pr-files-label").hidden = !hasDiffStats;
  $("pr-diff-counts").hidden = !hasDiffStats;
  if (hasDiffStats) {
    $("pr-files-label").textContent = plural(pr.changedFiles, "file");
    $("pr-add").textContent = `+${pr.additions ?? 0}`;
    $("pr-del").textContent = `−${pr.deletions ?? 0}`;
  }

  const body = (pr.body ?? "").trim();
  $("pr-body-details").hidden = !body;
  if (body) $("pr-body-md").text = body;

  const summary = summarizeChecks(pr.statusCheckRollup ?? []);
  $("pr-checks-summary").textContent = summary.summary || (summary.items.length === 0 ? "None" : "");

  if (summary.items.length === 0) {
    const li = document.createElement("li");
    li.className = "m-muted m-text-sm";
    li.style.padding = "4px 2px";
    li.textContent = "No checks reported yet.";
    $("pr-checks").replaceChildren(li);
    return;
  }

  $("pr-checks").replaceChildren(
    ...summary.items.map((check) => {
      const li = document.createElement("li");
      const row = document.createElement(check.url ? "button" : "div");
      if (check.url) {
        row.type = "button";
        row.dataset.clickable = "true";
        row.addEventListener("click", () => void muon.ui.openUrl(check.url));
      }
      row.className = "m-list-row check-row";
      const status = document.createElement("muon-status");
      status.setAttribute("status", check.glyph);
      const name = document.createElement("span");
      name.className = "m-truncate";
      name.textContent = check.name;
      name.title = check.name;
      const meta = document.createElement("span");
      meta.className = "m-list-row-meta";
      meta.textContent = check.label;
      row.append(status, name, meta);
      li.append(row);
      return li;
    }),
  );
}

/** The thread row's "Pull request open" mark follows what the panel last found. */
function markPr(threadId, open) {
  void muon.ui.setThreadMark(threadId, "prOpen", open).catch(() => {});
}

async function load({ keepView = false } = {}) {
  const token = ++state.loadToken;
  const threadId = muon.context?.threadId ?? null;
  if (threadId !== state.threadId) {
    state.threadId = threadId;
    state.selectedBase = "";
    state.draftKey = null;
    state.detailsOpen = false;
  }

  if (!threadId) {
    $("topbar-label").textContent = "Pull request";
    showEmpty({
      icon: "pr",
      title: "Open a thread",
      detail: "This panel shows the pull request for the active thread's branch.",
    });
    return;
  }

  if (!keepView && !state.create && !state.pr) {
    showEmpty({
      icon: "pr",
      title: "Checking branch…",
      detail: "Reading git status and pull request details.",
    });
  }

  setLoading(true);
  try {
    const result = await muon.shell.run(threadId, buildInspectCommand(state.selectedBase));
    if (token !== state.loadToken) return;

    const parsed = parseInspectOutput(result);
    switch (parsed.kind) {
      case "no_gh":
        $("topbar-label").textContent = "Pull request";
        showEmpty({
          icon: "terminal",
          title: "GitHub CLI is not installed",
          detail: "Install gh and sign in, then refresh this panel.",
          cmd: "brew install gh && gh auth login",
          showRefresh: true,
        });
        return;
      case "signed_out":
        $("topbar-label").textContent = "Pull request";
        showEmpty({
          icon: "terminal",
          title: "Not signed in to GitHub",
          detail: "Sign in with the GitHub CLI in a terminal, then refresh.",
          cmd: "gh auth login",
          showRefresh: true,
        });
        return;
      case "not_git":
        $("topbar-label").textContent = "Pull request";
        showEmpty({
          icon: "pr",
          title: "Not a git repository",
          detail: "Pull requests require a git repository with a GitHub remote.",
        });
        return;
      case "no_remote":
        $("topbar-label").textContent = "Pull request";
        showEmpty({
          icon: "pr",
          title: "No GitHub remote found",
          detail: parsed.detail || "Add a GitHub origin remote to open pull requests.",
          showRefresh: true,
        });
        return;
      case "detached_head":
        $("topbar-label").textContent = "Pull request";
        showEmpty({
          icon: "alert",
          title: "Detached HEAD",
          detail: "Check out a branch before you create a pull request.",
          showRefresh: true,
        });
        return;
      case "error":
        $("topbar-label").textContent = "Pull request";
        showEmpty({
          icon: "alert",
          title: "Could not read pull request",
          detail: parsed.detail || "Check your git and GitHub CLI setup, then refresh.",
          showRefresh: true,
        });
        return;
      case "pr":
        markPr(threadId, isOpenPr(parsed.pr));
        renderExistingPr(parsed.pr);
        return;
      case "create":
        markPr(threadId, false);
        renderCreate(parsed);
        return;
    }
  } catch (err) {
    if (token !== state.loadToken) return;
    showEmpty({
      icon: "alert",
      title: "Could not read pull request",
      detail: err?.message ?? String(err),
      showRefresh: true,
    });
  } finally {
    if (token === state.loadToken) setLoading(false);
  }
}

async function submitCreatePr(event) {
  event?.preventDefault();
  const data = state.create;
  if (!data || !state.threadId || state.submitting) return;

  const title = $("pr-title").value.trim();
  const body = $("pr-body").value.trim();
  const base = $("base-select").value || data.base;
  const draft = $("pr-draft").checked;

  if (!title) {
    setCreateError("Enter a title before you create the pull request.");
    $("pr-title").focus();
    return;
  }
  if (data.branch === base) {
    setCreateError(`The current branch is ${base}. Switch to another branch first.`);
    return;
  }
  if (data.commitCount === 0) {
    setCreateError(`There are no commits ahead of ${base}. Commit your changes first, or choose Open with agent.`);
    return;
  }

  setCreateError("");
  let head = splitUpstream(data.upstream)?.branch ?? null;

  try {
    if (!head) {
      // Muon's own dialog names the branch from the thread's title and asks before it pushes.
      setSubmitting(true, "Naming the branch…");
      const created = await createBranch();
      if (!created) return;
      if (!created.remote) {
        setCreateError(`${created.name} is only on this Mac. Push it to origin to open a pull request.`);
        return;
      }
      head = created.name;
    } else if (data.unpushedCount > 0) {
      setSubmitting(true, "Pushing branch…");
      const pushRes = await muon.shell.run(state.threadId, buildPushCommand(data.upstream));
      if (pushRes.exitCode !== 0) {
        setCreateError(lastErrorLine(pushRes.output) || "Could not push the branch to origin.");
        return;
      }
    }

    setSubmitting(true, "Creating pull request…");
    const createRes = await muon.shell.run(state.threadId, buildCreateCommand({ base, head, title, body, draft }));
    if (createRes.exitCode !== 0) {
      setCreateError(lastErrorLine(createRes.output) || "Could not create the pull request.");
      return;
    }

    state.dirtyTitle = false;
    state.dirtyBody = false;
    void muon.ui.toast(draft ? "Draft pull request created" : "Pull request created", { kind: "success" });
    await load({ keepView: true });
  } catch (err) {
    setCreateError(err?.message ?? String(err));
  } finally {
    setSubmitting(false);
  }
}

/** Asks Muon to name and push a branch from this thread; null when the user cancels. */
async function createBranch() {
  try {
    return await muon.commands.execute("muon.createBranch", { threadId: state.threadId });
  } catch (err) {
    setCreateError(err?.message ?? String(err));
    return null;
  }
}

async function runOpenWithAgent() {
  try {
    await muon.commands.execute("muon.pr-helper.openPr");
  } catch (err) {
    void muon.ui.toast("Could not run Open PR", { kind: "error", description: err?.message ?? String(err) });
  }
}

// ---- Wire up controls -------------------------------------------------------------------

$("refresh").addEventListener("click", () => void load({ keepView: true }));
$("create-branch-btn").addEventListener("click", async () => {
  if (await createBranch()) await load({ keepView: true });
});
$("empty-refresh").addEventListener("click", () => void load());

$("base-select").addEventListener("change", (event) => {
  state.selectedBase = event.target.value;
  void load({ keepView: true });
});

$("toggle-details").addEventListener("click", () => {
  state.detailsOpen = !state.detailsOpen;
  if (state.create) renderDrawer(state.create);
});

$("pr-title").addEventListener("input", () => {
  state.dirtyTitle = true;
  setCreateError("");
  updateCreateButtons();
});

$("pr-body").addEventListener("input", () => {
  state.dirtyBody = true;
  setCreateError("");
});

$("pr-draft").addEventListener("change", updateCreateButtons);

$("tab-write").addEventListener("click", () => setPreviewMode(false));
$("tab-preview").addEventListener("click", () => setPreviewMode(true));

$("insert-commits").addEventListener("click", () => {
  if (!state.create?.commits.length) return;
  const bullets = commitsToMarkdown(state.create.commits);
  const current = $("pr-body").value.trim();
  $("pr-body").value = current ? `${current}\n\n${bullets}` : bullets;
  state.dirtyBody = true;
  if (state.previewing) setPreviewMode(true);
});

$("create-form").addEventListener("submit", (event) => void submitCreatePr(event));

// Cmd/Ctrl+Enter inside the form submits directly.
$("create-form").addEventListener("keydown", (event) => {
  if ((event.metaKey || event.ctrlKey) && event.key === "Enter") {
    event.preventDefault();
    void submitCreatePr();
  }
});

$("open-with-agent").addEventListener("click", () => void runOpenWithAgent());
$("pr-update-agent").addEventListener("click", () => void runOpenWithAgent());

$("pr-title-link").addEventListener("click", (event) => {
  event.preventDefault();
  if (state.pr?.url) void muon.ui.openUrl(state.pr.url);
});

$("pr-open-github").addEventListener("click", () => {
  if (state.pr?.url) void muon.ui.openUrl(state.pr.url);
});

await muon.ready;
muon.onContext(() => void load({ keepView: false }));
void load();
