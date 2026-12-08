// Pure helpers for the Pull request panel: shell commands, probe output parsing,
// default PR title/body generation, and check summaries. No DOM or SDK imports.

export const PR_FIELDS =
  "number,title,body,state,isDraft,url,baseRefName,headRefName,additions,deletions,changedFiles,reviewDecision,statusCheckRollup";

const SIGNED_OUT = /gh auth login|not logged in|authentication required|token.*invalid|SAML/i;
const NO_PR = /no pull requests? found/i;
const NO_REMOTE = /no git remotes|none of the git remotes|could not determine base repository|not a git repository/i;

const PROBE_START = "===MUON_PR_PROBE===";
const SECTION = {
  prJson: "===PR_JSON===",
  prError: "===PR_ERROR===",
  branches: "===BRANCHES===",
  commits: "===COMMITS===",
  numstat: "===NUMSTAT===",
  nameStatus: "===NAME_STATUS===",
  dirty: "===DIRTY===",
};

/** Quotes a string for POSIX sh using single quotes. */
export function shellQuote(value) {
  return `'${String(value ?? "").replaceAll("'", "'\\''")}'`;
}

/**
 * Builds one shell command that checks `gh`, reads any existing PR for HEAD, or gathers
 * the branch context needed to create a PR.
 */
export function buildInspectCommand(selectedBase = "") {
  const wantedBase = shellQuote(selectedBase);
  return [
    "set -u",
    `printf '%s\\n' ${shellQuote(PROBE_START)}`,
    "if ! command -v gh >/dev/null 2>&1; then printf 'STATE=no_gh\\n'; exit 0; fi",
    "if ! git rev-parse --is-inside-work-tree >/dev/null 2>&1; then printf 'STATE=not_git\\n'; exit 0; fi",
    `if pr_json=$(gh pr view --json ${PR_FIELDS} 2>&1); then`,
    "  printf 'STATE=pr\\n'",
    `  printf '%s\\n' ${shellQuote(SECTION.prJson)}`,
    "  printf '%s\\n' \"$pr_json\"",
    "  exit 0",
    "fi",
    "printf 'STATE=no_pr\\n'",
    "branch=$(git symbolic-ref --quiet --short HEAD 2>/dev/null || true)",
    "remote_url=$(git remote get-url origin 2>/dev/null || true)",
    "upstream=$(git rev-parse --abbrev-ref --symbolic-full-name '@{u}' 2>/dev/null || true)",
    "unpushed=0",
    "if [ -n \"$upstream\" ]; then unpushed=$(git rev-list --count '@{u}..HEAD' 2>/dev/null || echo 0); fi",
    "default_base=$(git symbolic-ref --quiet --short refs/remotes/origin/HEAD 2>/dev/null | sed 's|^origin/||' || true)",
    "if [ -z \"$default_base\" ]; then",
    "  if git show-ref --verify --quiet refs/remotes/origin/main; then default_base=main;",
    "  elif git show-ref --verify --quiet refs/remotes/origin/master; then default_base=master;",
    "  elif git show-ref --verify --quiet refs/heads/main; then default_base=main;",
    "  elif git show-ref --verify --quiet refs/heads/master; then default_base=master;",
    "  else default_base=$(gh repo view --json defaultBranchRef -q .defaultBranchRef.name 2>/dev/null || true); fi",
    "fi",
    `base=${wantedBase}`,
    "if [ -z \"$base\" ]; then base=\"$default_base\"; fi",
    "base_ref=''",
    "if [ -n \"$base\" ]; then",
    "  if git show-ref --verify --quiet \"refs/remotes/origin/$base\"; then base_ref=\"origin/$base\";",
    "  elif git show-ref --verify --quiet \"refs/heads/$base\"; then base_ref=\"$base\"; fi",
    "fi",
    "commit_count=0",
    "if [ -n \"$base_ref\" ] && [ -n \"$branch\" ]; then",
    "  commit_count=$(git rev-list --count \"$base_ref..HEAD\" 2>/dev/null || echo 0)",
    "fi",
    "printf 'BRANCH=%s\\n' \"$branch\"",
    "printf 'REMOTE_URL=%s\\n' \"$remote_url\"",
    "printf 'UPSTREAM=%s\\n' \"$upstream\"",
    "printf 'UNPUSHED=%s\\n' \"$unpushed\"",
    "printf 'DEFAULT_BASE=%s\\n' \"$default_base\"",
    "printf 'BASE=%s\\n' \"$base\"",
    "printf 'COMMIT_COUNT=%s\\n' \"$commit_count\"",
    `printf '%s\\n' ${shellQuote(SECTION.prError)}`,
    "printf '%s\\n' \"$pr_json\"",
    `printf '%s\\n' ${shellQuote(SECTION.branches)}`,
    "git for-each-ref --format='%(refname:lstrip=3)' refs/remotes/origin 2>/dev/null | awk 'NF && $0 != \"HEAD\"' | head -n 40 || true",
    `printf '%s\\n' ${shellQuote(SECTION.commits)}`,
    "if [ -n \"$base_ref\" ] && [ -n \"$branch\" ]; then git log \"$base_ref..HEAD\" -n 30 --format='%h%x1f%s%x1f%b%x1e' 2>/dev/null || true; fi",
    `printf '%s\\n' ${shellQuote(SECTION.numstat)}`,
    "if [ -n \"$base_ref\" ] && [ -n \"$branch\" ]; then git diff --numstat \"$base_ref...HEAD\" 2>/dev/null || true; fi",
    `printf '%s\\n' ${shellQuote(SECTION.nameStatus)}`,
    "if [ -n \"$base_ref\" ] && [ -n \"$branch\" ]; then git diff --name-status \"$base_ref...HEAD\" 2>/dev/null || true; fi",
    `printf '%s\\n' ${shellQuote(SECTION.dirty)}`,
    "git status --porcelain 2>/dev/null || true",
  ].join("\n");
}

/**
 * Splits the branch a thread's branch tracks, `origin/feature/x`, into its remote and name.
 * Null when it tracks nothing: its work isn't on a named branch yet.
 */
export function splitUpstream(upstream) {
  const slash = upstream ? upstream.indexOf("/") : -1;
  if (slash <= 0) return null;
  return { remote: upstream.slice(0, slash), branch: upstream.slice(slash + 1) };
}

/**
 * Builds the shell command that pushes the thread's commits to the branch it tracks. A plain push,
 * so it only fast-forwards: someone else's commits there are never overwritten.
 */
export function buildPushCommand(upstream) {
  const target = splitUpstream(upstream);
  if (!target) throw new Error("This thread's work isn't on a named branch yet.");
  return `git push ${shellQuote(target.remote)} ${shellQuote(`HEAD:refs/heads/${target.branch}`)}`;
}

/**
 * Builds a shell-safe `gh pr create` command from the named branch `head`. Body passes on stdin
 * through `--body-file -` so newlines, quotes, and Markdown stay intact without temp files.
 */
export function buildCreateCommand({ base, head, title, body = "", draft = false }) {
  const args = ["gh", "pr", "create", "--base", shellQuote(base)];
  if (head) args.push("--head", shellQuote(head));
  args.push("--title", shellQuote(title), "--body-file", "-");
  if (draft) args.push("--draft");
  return `printf '%s' ${shellQuote(body)} | ${args.join(" ")}`;
}

/** Parses `owner/repo` from an SSH or HTTPS GitHub remote URL, or returns null. */
export function parseRepoSlug(remoteUrl) {
  if (!remoteUrl) return null;
  const trimmed = remoteUrl.trim().replace(/\.git$/, "");
  const ssh = trimmed.match(/^[^@]+@[^:]+:([^/]+\/[^/]+)$/);
  if (ssh) return ssh[1];
  const https = trimmed.match(/^https?:\/\/[^/]+\/([^/]+\/[^/]+)$/);
  if (https) return https[1];
  return null;
}

/** Parses `owner/repo` from a GitHub pull request URL, or returns null. */
export function parseRepoFromPrUrl(url) {
  if (!url) return null;
  const match = String(url).trim().match(/^https?:\/\/[^/]+\/([^/]+\/[^/]+)\/pull\/\d+/);
  return match ? match[1] : null;
}

/** Splits the probe output into key=value metadata and named text sections. */
function splitSections(raw) {
  const start = raw.indexOf(PROBE_START);
  const text = start === -1 ? raw : raw.slice(start + PROBE_START.length);
  const markers = new Set(Object.values(SECTION));
  const meta = {};
  const sections = Object.fromEntries(Object.values(SECTION).map((m) => [m, []]));
  let current = null;

  for (const line of text.replace(/\r\n/g, "\n").split("\n")) {
    if (markers.has(line)) {
      current = line;
      continue;
    }
    if (current) {
      sections[current].push(line);
    } else if (line.includes("=")) {
      const idx = line.indexOf("=");
      meta[line.slice(0, idx)] = line.slice(idx + 1);
    }
  }
  return {
    meta,
    section: (marker) => sections[marker].join("\n"),
  };
}

/** Parses commits formatted with `\x1f` between fields and `\x1e` between records. */
function parseCommits(text) {
  if (!text.trim()) return [];
  return text
    .split("\x1e")
    .map((record) => record.replace(/^\n+/, ""))
    .filter((record) => record.trim().length > 0)
    .map((record) => {
      const [hash = "", subject = "", ...bodyParts] = record.split("\x1f");
      return {
        hash: hash.trim(),
        subject: subject.trim(),
        body: bodyParts.join("\x1f").trim(),
      };
    })
    .filter((c) => c.hash && c.subject);
}

/** Parses `git diff --numstat` and `--name-status` into a unified file list. */
function parseDiffFiles(numstatText, nameStatusText) {
  const statusByPath = new Map();
  for (const line of nameStatusText.split("\n")) {
    if (!line.trim()) continue;
    const parts = line.split("\t");
    const code = parts[0]?.[0] ?? "M";
    const filePath = parts.length >= 3 ? parts[2] : parts[1];
    if (filePath) statusByPath.set(filePath, code);
  }

  const files = [];
  let additions = 0;
  let deletions = 0;
  for (const line of numstatText.split("\n")) {
    if (!line.trim()) continue;
    const [addRaw, delRaw, ...pathParts] = line.split("\t");
    if (pathParts.length === 0) continue;
    const rawPath = pathParts.join("\t");
    // Renames in numstat can look like `a/{old => new}.ts` or `old => new`.
    const cleanPath = rawPath.includes(" => ")
      ? rawPath.replace(/\{[^{}]* => ([^{}]*)\}/g, "$1").replace(/^.* => /, "")
      : rawPath;
    const binary = addRaw === "-" || delRaw === "-";
    const add = binary ? 0 : Number.parseInt(addRaw, 10) || 0;
    const del = binary ? 0 : Number.parseInt(delRaw, 10) || 0;
    additions += add;
    deletions += del;
    files.push({
      path: cleanPath,
      additions: add,
      deletions: del,
      binary,
      status: statusByPath.get(cleanPath) ?? "M",
    });
  }
  return { files, additions, deletions };
}

/** Parses `git status --porcelain` lines into uncommitted file paths. */
function parseDirtyFiles(text) {
  const paths = [];
  for (const line of text.split("\n")) {
    if (line.length < 4) continue;
    const raw = line.slice(3).trim();
    const renamed = raw.includes(" -> ") ? raw.split(" -> ").at(-1) : raw;
    if (renamed) paths.push(renamed.replace(/^"|"$/g, ""));
  }
  return paths;
}

/** Extracts the last meaningful error line from CLI output. */
export function lastErrorLine(output) {
  const lines = String(output ?? "")
    .trim()
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean);
  return lines.at(-1) ?? "";
}

/**
 * Parses the output of `buildInspectCommand` into a discriminated view model:
 * - `{ kind: "no_gh" | "not_git" | "signed_out" | "no_remote" | "detached_head" | "error", detail? }`
 * - `{ kind: "pr", pr }`
 * - `{ kind: "create", branch, base, defaultBase, baseBranches, repo, upstream, unpushedCount, commitCount, commits, files, additions, deletions, dirtyFiles }`
 */
export function parseInspectOutput(result) {
  if (result.exitCode === 127) return { kind: "no_gh" };
  if (result.timedOut) return { kind: "error", detail: "The GitHub CLI timed out." };

  const raw = result.output ?? "";
  if (!raw.includes(PROBE_START)) {
    if (SIGNED_OUT.test(raw)) return { kind: "signed_out" };
    return { kind: "error", detail: lastErrorLine(raw) || "Failed to inspect the repository." };
  }

  const { meta, section } = splitSections(raw);
  const state = meta.STATE;
  if (state === "no_gh") return { kind: "no_gh" };
  if (state === "not_git") return { kind: "not_git" };

  if (state === "pr") {
    const jsonText = section(SECTION.prJson);
    const start = jsonText.indexOf("{");
    if (start === -1) return { kind: "error", detail: "Could not read pull request JSON." };
    try {
      return { kind: "pr", pr: JSON.parse(jsonText.slice(start)) };
    } catch (err) {
      return { kind: "error", detail: err.message };
    }
  }

  const prError = section(SECTION.prError).trim();
  if (SIGNED_OUT.test(prError)) return { kind: "signed_out" };

  const branch = (meta.BRANCH ?? "").trim();
  const remoteUrl = (meta.REMOTE_URL ?? "").trim();
  if (NO_REMOTE.test(prError) || (!remoteUrl && !NO_PR.test(prError))) {
    return { kind: "no_remote", detail: lastErrorLine(prError) };
  }
  if (!NO_PR.test(prError) && prError.length > 0 && !/could not compute|not pushed|no commits/i.test(prError)) {
    // Still allow create if gh simply couldn't find a remote branch for HEAD yet.
    if (!/branch.*not found|not on any branch|failed to find/i.test(prError)) {
      return { kind: "error", detail: lastErrorLine(prError) };
    }
  }
  if (!branch) return { kind: "detached_head" };

  const defaultBase = (meta.DEFAULT_BASE ?? "").trim() || "main";
  const base = (meta.BASE ?? "").trim() || defaultBase;
  const rawBranches = section(SECTION.branches)
    .split("\n")
    .map((b) => b.trim())
    .filter((b) => b && b !== "HEAD" && b !== "origin" && b !== branch);

  const baseBranches = [];
  const seen = new Set();
  for (const name of [defaultBase, base, ...rawBranches]) {
    if (!name || name === branch || seen.has(name)) continue;
    seen.add(name);
    baseBranches.push(name);
  }
  if (baseBranches.length === 0 && base) baseBranches.push(base);

  const commits = parseCommits(section(SECTION.commits));
  const commitCount = Math.max(Number.parseInt(meta.COMMIT_COUNT ?? "0", 10) || 0, commits.length);
  const { files, additions, deletions } = parseDiffFiles(section(SECTION.numstat), section(SECTION.nameStatus));
  const dirtyFiles = parseDirtyFiles(section(SECTION.dirty));
  const upstream = (meta.UPSTREAM ?? "").trim() || null;
  const unpushedCount = Number.parseInt(meta.UNPUSHED ?? "0", 10) || 0;

  return {
    kind: "create",
    branch,
    base,
    defaultBase,
    baseBranches,
    repo: parseRepoSlug(remoteUrl),
    upstream,
    unpushedCount,
    commitCount,
    commits,
    files,
    additions,
    deletions,
    dirtyFiles,
  };
}

/**
 * Picks a clean default PR title: the single commit subject when there is 1 commit,
 * otherwise a humanized version of the branch slug (dropping `muon/` and trailing hash).
 */
export function defaultPrTitle(branch, commits = []) {
  if (commits.length === 1 && commits[0].subject) return commits[0].subject;
  if (branch) {
    const withoutPrefix = branch.replace(/^(muon|feat|fix|chore|docs|refactor|ci|test)\//i, "");
    const withoutHash = withoutPrefix.replace(/-[0-9a-f]{4,8}$/i, "");
    const words = withoutHash.replace(/[-_]+/g, " ").trim();
    if (words) return words.charAt(0).toUpperCase() + words.slice(1);
  }
  return commits[0]?.subject ?? "";
}

/** Picks a default PR body: the single commit's body if present, else empty. */
export function defaultPrBody(commits = []) {
  if (commits.length === 1 && commits[0].body) return commits[0].body;
  return "";
}

/** Formats commits as a Markdown bullet list for the "Insert commits" helper. */
export function commitsToMarkdown(commits = []) {
  return commits
    .map((c) => {
      const line = `- ${c.subject}`;
      return c.body ? `${line}\n  ${c.body.replace(/\n/g, "\n  ")}` : line;
    })
    .join("\n");
}

/** Maps a GitHub status check item to Muon's status glyph and label. */
export function normalizeCheck(check) {
  const outcome = (check.conclusion || check.state || check.status || "").toUpperCase();
  let glyph = "working";
  let category = "pending";
  let label = "Running";

  if (["SUCCESS"].includes(outcome)) {
    glyph = "done";
    category = "passed";
    label = "Passed";
  } else if (["NEUTRAL", "SKIPPED"].includes(outcome)) {
    glyph = "cancelled";
    category = "skipped";
    label = outcome === "SKIPPED" ? "Skipped" : "Neutral";
  } else if (["FAILURE", "ERROR", "TIMED_OUT", "ACTION_REQUIRED", "STARTUP_FAILURE"].includes(outcome)) {
    glyph = "failed";
    category = "failed";
    label = outcome === "TIMED_OUT" ? "Timed out" : "Failed";
  } else if (outcome === "CANCELLED") {
    glyph = "cancelled";
    category = "failed";
    label = "Cancelled";
  } else if (["QUEUED", "PENDING", "WAITING", "IN_PROGRESS", "EXPECTED"].includes(outcome)) {
    glyph = "working";
    category = "pending";
    label = outcome === "QUEUED" || outcome === "PENDING" ? "Queued" : "Running";
  }

  return {
    name: check.name || check.context || "Check",
    glyph,
    category,
    label,
    url: check.detailsUrl || check.targetUrl || null,
  };
}

/** Summarizes a PR's status checks for the section heading. */
export function summarizeChecks(rawChecks = []) {
  const items = rawChecks.map(normalizeCheck);
  let passed = 0;
  let failed = 0;
  let pending = 0;
  let skipped = 0;
  for (const item of items) {
    if (item.category === "passed") passed += 1;
    else if (item.category === "failed") failed += 1;
    else if (item.category === "pending") pending += 1;
    else skipped += 1;
  }
  const parts = [];
  if (failed > 0) parts.push(`${failed} failed`);
  if (pending > 0) parts.push(`${pending} running`);
  if (passed > 0) parts.push(`${passed} passed`);
  if (skipped > 0 && passed === 0 && failed === 0 && pending === 0) parts.push(`${skipped} skipped`);
  return {
    items,
    passed,
    failed,
    pending,
    skipped,
    summary: parts.join(", "),
  };
}

/** Formats a PR's state and review decision for display. */
/** Open for review, drafts included: what the thread's "Pull request open" mark says. */
export function isOpenPr(pr) {
  return (pr.state || "OPEN").toUpperCase() === "OPEN";
}

export function prStateInfo(pr) {
  const rawState = (pr.state || "OPEN").toUpperCase();
  let label = "Open";
  let tone = "open";
  if (pr.isDraft) {
    label = "Draft";
    tone = "draft";
  } else if (rawState === "MERGED") {
    label = "Merged";
    tone = "merged";
  } else if (rawState === "CLOSED") {
    label = "Closed";
    tone = "closed";
  }

  let review = null;
  if (pr.reviewDecision === "APPROVED") review = { label: "Approved", tone: "done" };
  else if (pr.reviewDecision === "CHANGES_REQUESTED") review = { label: "Changes requested", tone: "waiting" };
  else if (pr.reviewDecision === "REVIEW_REQUIRED") review = { label: "Review required", tone: "muted" };

  return { label, tone, review };
}
