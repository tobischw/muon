import assert from "node:assert/strict";
import path from "node:path";
import test from "node:test";
import { pathToFileURL } from "node:url";

import { bundledDir } from "./helpers.mjs";

const pr = await import(pathToFileURL(path.join(bundledDir("pr-helper"), "pr.js")).href);

test("shellQuote escapes single quotes safely", () => {
  assert.equal(pr.shellQuote("plain"), "'plain'");
  assert.equal(pr.shellQuote("it's $(rm -rf /) `id`"), "'it'\\''s $(rm -rf /) `id`'");
});

test("buildCreateCommand passes body over stdin and supports draft flag", () => {
  const cmd = pr.buildCreateCommand({
    base: "main",
    title: "Fix 'auth' redirect",
    body: "Line 1\n\n`code` & $(nope)",
    draft: true,
  });
  assert.match(cmd, /^printf '%s' 'Line 1\n\n`code` & \$\(nope\)' \| gh pr create /);
  assert.match(cmd, /--base 'main'/);
  assert.match(cmd, /--title 'Fix '\\''auth'\\'' redirect'/);
  assert.match(cmd, /--body-file -/);
  assert.match(cmd, /--draft$/);

  const ready = pr.buildCreateCommand({ base: "main", title: "Add feature", body: "", draft: false });
  assert.doesNotMatch(ready, /--draft/);
});

test("buildCreateCommand opens the pull request from the named branch", () => {
  const cmd = pr.buildCreateCommand({ base: "main", head: "feature/fix-login", title: "Fix login" });
  assert.match(cmd, /--base 'main' --head 'feature\/fix-login' --title 'Fix login'/);
});

test("splitUpstream and buildPushCommand push only to the branch the thread tracks", () => {
  assert.deepEqual(pr.splitUpstream("origin/feature/fix-login"), { remote: "origin", branch: "feature/fix-login" });
  assert.equal(pr.splitUpstream(null), null);
  assert.equal(pr.splitUpstream(""), null);
  assert.equal(pr.buildPushCommand("origin/feature/fix-login"), "git push 'origin' 'HEAD:refs/heads/feature/fix-login'");
  assert.throws(() => pr.buildPushCommand(null), /isn't on a named branch/);
});

test("parseRepoSlug and parseRepoFromPrUrl read GitHub owner/repo names", () => {
  assert.equal(pr.parseRepoSlug("git@github.com:acme/muon.git"), "acme/muon");
  assert.equal(pr.parseRepoSlug("https://github.com/acme/muon.git"), "acme/muon");
  assert.equal(pr.parseRepoSlug("https://github.com/acme/muon"), "acme/muon");
  assert.equal(pr.parseRepoSlug(""), null);
  assert.equal(pr.parseRepoFromPrUrl("https://github.com/acme/muon/pull/42"), "acme/muon");
  assert.equal(pr.parseRepoFromPrUrl("not-a-url"), null);
});

test("parseInspectOutput classifies missing gh, non-git, signed out, and no remote", () => {
  assert.deepEqual(pr.parseInspectOutput({ exitCode: 127, output: "gh: command not found", timedOut: false }), { kind: "no_gh" });
  assert.deepEqual(pr.parseInspectOutput({ exitCode: 0, output: "===MUON_PR_PROBE===\nSTATE=no_gh\n", timedOut: false }), { kind: "no_gh" });
  assert.deepEqual(pr.parseInspectOutput({ exitCode: 0, output: "===MUON_PR_PROBE===\nSTATE=not_git\n", timedOut: false }), { kind: "not_git" });
  assert.deepEqual(
    pr.parseInspectOutput({
      exitCode: 0,
      output: "===MUON_PR_PROBE===\nSTATE=no_pr\n===PR_ERROR===\nTo get started with GitHub CLI, please run: gh auth login\n",
      timedOut: false,
    }),
    { kind: "signed_out" },
  );
  assert.equal(
    pr.parseInspectOutput({
      exitCode: 0,
      output:
        "===MUON_PR_PROBE===\nSTATE=no_pr\nBRANCH=main\nREMOTE_URL=\n===PR_ERROR===\nnone of the git remotes configured for this repository point to a known GitHub host\n",
      timedOut: false,
    }).kind,
    "no_remote",
  );
});

test("parseInspectOutput parses an existing PR payload", () => {
  const payload = {
    number: 42,
    title: "Improve PR panel",
    body: "## Summary\nCleaner UI.",
    state: "OPEN",
    isDraft: false,
    url: "https://github.com/acme/muon/pull/42",
    baseRefName: "main",
    headRefName: "muon/pr-panel-a1b2",
    additions: 120,
    deletions: 18,
    changedFiles: 3,
    reviewDecision: "APPROVED",
    statusCheckRollup: [],
  };
  const parsed = pr.parseInspectOutput({
    exitCode: 0,
    output: `===MUON_PR_PROBE===\nSTATE=pr\n===PR_JSON===\n${JSON.stringify(payload)}\n`,
    timedOut: false,
  });
  assert.equal(parsed.kind, "pr");
  assert.equal(parsed.pr.number, 42);
  assert.equal(parsed.pr.title, "Improve PR panel");
});

test("parseInspectOutput parses create-PR branch context, commits, diff stats, and dirty files", () => {
  const raw = [
    "===MUON_PR_PROBE===",
    "STATE=no_pr",
    "BRANCH=muon/add-create-pr-ui-ca94",
    "REMOTE_URL=git@github.com:acme/muon.git",
    "UPSTREAM=",
    "UNPUSHED=0",
    "DEFAULT_BASE=main",
    "BASE=main",
    "COMMIT_COUNT=2",
    "===PR_ERROR===",
    'no pull requests found for branch "muon/add-create-pr-ui-ca94"',
    "===BRANCHES===",
    "main",
    "release/1.0",
    "muon/add-create-pr-ui-ca94",
    "===COMMITS===",
    "a1b2c3d\x1fBuild create PR form\x1fAdds branch picker and preview.\x1e",
    "d4e5f6a\x1fParse git status in pr.js\x1f\x1e",
    "===NUMSTAT===",
    "45\t10\tsrc/panel.html",
    "12\t0\tsrc/{old.js => pr.js}",
    "-\t-\tassets/icon.png",
    "===NAME_STATUS===",
    "M\tsrc/panel.html",
    "R100\tsrc/old.js\tsrc/pr.js",
    "A\tassets/icon.png",
    "===DIRTY===",
    " M README.md",
    "?? notes.txt",
  ].join("\n");

  const parsed = pr.parseInspectOutput({ exitCode: 0, output: raw, timedOut: false });
  assert.equal(parsed.kind, "create");
  assert.equal(parsed.branch, "muon/add-create-pr-ui-ca94");
  assert.equal(parsed.base, "main");
  assert.deepEqual(parsed.baseBranches, ["main", "release/1.0"]);
  assert.equal(parsed.repo, "acme/muon");
  assert.equal(parsed.upstream, null);
  assert.equal(parsed.commitCount, 2);
  assert.equal(parsed.commits.length, 2);
  assert.deepEqual(parsed.commits[0], {
    hash: "a1b2c3d",
    subject: "Build create PR form",
    body: "Adds branch picker and preview.",
  });
  assert.equal(parsed.additions, 57);
  assert.equal(parsed.deletions, 10);
  assert.equal(parsed.files.length, 3);
  assert.deepEqual(parsed.files[1], { path: "src/pr.js", additions: 12, deletions: 0, binary: false, status: "R" });
  assert.equal(parsed.files[2].binary, true);
  assert.deepEqual(parsed.dirtyFiles, ["README.md", "notes.txt"]);
});

test("defaultPrTitle and defaultPrBody pick clean defaults", () => {
  assert.equal(pr.defaultPrTitle("muon/fix-login-a1b2", [{ subject: "Fix OAuth callback redirect" }]), "Fix OAuth callback redirect");
  assert.equal(pr.defaultPrTitle("muon/fix-login-a1b2", [{ subject: "One" }, { subject: "Two" }]), "Fix login");
  assert.equal(pr.defaultPrTitle("feat/dark_mode", []), "Dark mode");
  assert.equal(pr.defaultPrBody([{ subject: "One", body: "Explains why." }]), "Explains why.");
  assert.equal(pr.defaultPrBody([{ subject: "One", body: "A" }, { subject: "Two", body: "B" }]), "");
});

test("commitsToMarkdown formats commit bullets", () => {
  assert.equal(
    pr.commitsToMarkdown([
      { subject: "Add parser", body: "Handles renames." },
      { subject: "Add tests", body: "" },
    ]),
    "- Add parser\n  Handles renames.\n- Add tests",
  );
});

test("summarizeChecks counts outcomes and keeps check links", () => {
  const summary = pr.summarizeChecks([
    { name: "typecheck", conclusion: "SUCCESS", detailsUrl: "https://example.com/1" },
    { name: "clippy", conclusion: "FAILURE", detailsUrl: "https://example.com/2" },
    { name: "build", status: "IN_PROGRESS" },
    { name: "deploy", conclusion: "SKIPPED" },
  ]);
  assert.equal(summary.passed, 1);
  assert.equal(summary.failed, 1);
  assert.equal(summary.pending, 1);
  assert.equal(summary.skipped, 1);
  assert.equal(summary.summary, "1 failed, 1 running, 1 passed");
  assert.equal(summary.items[0].glyph, "done");
  assert.equal(summary.items[0].url, "https://example.com/1");
  assert.equal(summary.items[1].glyph, "failed");
  assert.equal(summary.items[2].glyph, "working");
  assert.equal(summary.items[3].glyph, "cancelled");
});

test("isOpenPr counts drafts as open, and merged or closed ones as not", () => {
  assert.equal(pr.isOpenPr({ state: "OPEN", isDraft: true }), true);
  assert.equal(pr.isOpenPr({ state: "open" }), true);
  assert.equal(pr.isOpenPr({ state: "MERGED" }), false);
  assert.equal(pr.isOpenPr({ state: "CLOSED" }), false);
});

test("prStateInfo maps draft, merged, closed, and review decisions", () => {
  assert.deepEqual(pr.prStateInfo({ state: "OPEN", isDraft: true, reviewDecision: "REVIEW_REQUIRED" }), {
    label: "Draft",
    tone: "draft",
    review: { label: "Review required", tone: "muted" },
  });
  assert.deepEqual(pr.prStateInfo({ state: "MERGED", isDraft: false, reviewDecision: "APPROVED" }), {
    label: "Merged",
    tone: "merged",
    review: { label: "Approved", tone: "done" },
  });
});
