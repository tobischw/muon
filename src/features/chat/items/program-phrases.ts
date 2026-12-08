// What common programs do, in a few plain words: `git status` → "Check git status", `pnpm test` →
// "Run tests". The table behind `commandPhrase`. Pure.
import { fileName } from "@/lib/path";
import type { SimpleCommand } from "./shell-words";

/** A phrase for one command, and how it combines with the others in a chain. */
export interface Phrase {
  text: string;
  /** Setup around the real work (cd, mkdir, rm, export): left out when there's more. */
  minor?: boolean;
  /** Commands of one kind say it once for all of them: "Read 3 files". */
  kind?: PhraseKind;
}

export type PhraseKind = "read" | "list" | "version" | "repo";

/** How a rule reaches back for commands nested in another (`npx vitest`, `bash -c '…'`). */
export interface Nested {
  /** The phrase for a command given as words. */
  words: (words: string[]) => Phrase | null;
  /** The phrase for a whole command line. */
  line: (line: string) => Phrase;
}

type Rule = (args: string[], command: SimpleCommand, nested: Nested) => Phrase | string | null;

/** Longest a target (a file, branch, pattern or package) gets in a phrase. */
const MAX_TARGET_CHARS = 32;

/** The phrase for a program run with `args`, or null when it's only shell plumbing (`true`, `[`). */
export function programPhrase(program: string, args: string[], command: SimpleCommand, nested: Nested): Phrase | null {
  if (args.length === 1 && VERSION_FLAGS.has(args[0])) return { text: `Check ${displayName(program)} version`, kind: "version" };
  if (program.startsWith("create-")) return { text: scaffold(program) };
  const rule = Object.hasOwn(RULES, program) ? RULES[program] : undefined;
  const phrase = rule ? rule(args, command, nested) : unknown(program, args);
  return typeof phrase === "string" ? { text: phrase } : phrase;
}

/** A program's name as `programPhrase` knows it: `/usr/bin/git` → `git`, `python3.12` → `python`. */
export function programName(word: string): string {
  const name = fileName(word).toLowerCase();
  return /^(python|pip)[\d.]*$/.test(name) ? name.replace(/[\d.]+$/, "") : name;
}

const VERSION_FLAGS = new Set(["--version", "-v", "-V", "version"]);

const DISPLAY_NAMES: Record<string, string> = { node: "Node", python: "Python", ruby: "Ruby", go: "Go", rustc: "Rust", java: "Java", deno: "Deno", bun: "Bun" };

function displayName(program: string): string {
  return Object.hasOwn(DISPLAY_NAMES, program) ? DISPLAY_NAMES[program] : program;
}

/** An unfamiliar program: its name, and its subcommand when it has one (`kubectl get pods` → "Run kubectl get"). */
function unknown(program: string, args: string[]): string {
  if (/[/\\]/.test(program) || /\.\w+$/.test(program)) return `Run ${pathName(program)}`;
  const sub = args[0];
  return sub && /^[a-z][a-z-]{1,15}$/.test(sub) ? `Run ${program} ${sub}` : `Run ${short(program)}`;
}

// ---- Words -------------------------------------------------------------------------------------

/** A target (a branch, package or pattern) short enough for a row. */
function short(target: string): string {
  return target.length <= MAX_TARGET_CHARS ? target : `${target.slice(0, MAX_TARGET_CHARS - 1)}…`;
}

/** A file by its last part: `src/lib/api.ts` → `api.ts`. */
function pathName(path: string): string {
  return short(fileName(path.replace(/[\\/]+$/, "")) || path);
}

/** A target only known when the command runs (`$f`, `$(ls)`). */
function isVariable(target: string): boolean {
  return target.startsWith("$") || target.startsWith("`");
}

/** The arguments that aren't flags, skipping the values of `valued` flags (`-n 5`). */
function operands(args: string[], valued: readonly string[] = []): string[] {
  const out: string[] = [];
  for (let i = 0; i < args.length; i++) {
    const arg = args[i];
    if (arg === "--") return [...out, ...args.slice(i + 1)];
    if (valued.includes(arg)) i++;
    else if (!arg.startsWith("-") || arg === "-") out.push(arg);
  }
  return out;
}

/** The value after `flag` (`-e pattern`), or of `flag=value`. */
function flagValue(args: string[], ...flags: string[]): string | undefined {
  for (let i = 0; i < args.length; i++) {
    if (flags.includes(args[i])) return args[i + 1];
    const joined = flags.find((f) => f.startsWith("--") && args[i].startsWith(`${f}=`));
    if (joined) return args[i].slice(joined.length + 1);
  }
  return undefined;
}

function has(args: string[], ...flags: string[]): boolean {
  return args.some((arg) => flags.includes(arg));
}

/** "Read a.ts", or "Read 3 files". */
function files(verb: string, targets: string[], kind?: PhraseKind): Phrase | null {
  if (targets.length === 0) return null;
  if (targets.length > 1) return { text: `${verb} ${targets.length} files`, kind };
  return { text: isVariable(targets[0]) ? `${verb} files` : `${verb} ${pathName(targets[0])}`, kind };
}

/** A package name without its version: `next-app@latest` → `next-app`, `@scope/x@1` → `@scope/x`. */
function packageName(spec: string): string {
  return spec.replace(/(?<=.)@[^/]*$/, "");
}

// ---- Scripts and package managers --------------------------------------------------------------

/** What a project script does, by its usual names; `fallback` names it otherwise. */
function scriptPhrase(name: string, fallback: string): string {
  if (/^(test|tests|e2e|spec)(:|$)/.test(name)) return "Run tests";
  if (/^(build|compile|bundle)(:|$)/.test(name)) return "Build the project";
  if (/^(dev|serve|watch)(:|$)/.test(name)) return "Start the dev server";
  if (/^start(:|$)/.test(name)) return "Start the app";
  if (/^lint(:|$)/.test(name)) return "Lint the code";
  if (/^(typecheck|type-check|check-types|types|tsc)(:|$)/.test(name)) return "Check types";
  if (/^(format|fmt|prettier)(:|$)/.test(name)) return "Format code";
  return fallback;
}

/** pnpm's, yarn's and npm's own options before the command, with their values. */
const PM_OPTIONS = ["--filter", "-F", "-C", "--dir", "--prefix", "--cwd", "--workspace"];

function packageManager(pm: string, args: string[], nested: Nested): Phrase | string | null {
  let i = 0;
  while (args[i]?.startsWith("-")) i += PM_OPTIONS.includes(args[i]) ? 2 : 1;
  const [sub, ...rest] = args.slice(i);
  if (sub === undefined) return pm === "yarn" ? "Install dependencies" : `Run ${pm}`;
  const packages = operands(rest).map(packageName);
  switch (sub) {
    case "install":
    case "i":
    case "ci":
    case "add":
      if (packages.length === 0) return "Install dependencies";
      return packages.length === 1 ? `Install ${short(packages[0])}` : `Install ${packages.length} packages`;
    case "remove":
    case "rm":
    case "uninstall":
    case "un":
      return packages.length === 1 ? `Remove ${short(packages[0])}` : "Remove packages";
    case "update":
    case "up":
    case "upgrade":
      return "Update dependencies";
    case "test":
    case "t":
      return "Run tests";
    case "run":
    case "run-script":
      return rest[0] ? scriptPhrase(rest[0], `Run ${short(rest[0])}`) : "List scripts";
    case "exec":
    case "x":
    case "dlx":
      return nested.words(rest[0] === "--" ? rest.slice(1) : rest);
    case "create":
      return rest[0] ? `Scaffold ${short(packageName(rest[0]))}` : "Scaffold a project";
    case "init":
      return "Set up a project";
    case "outdated":
      return "Check outdated packages";
    case "audit":
      return "Audit dependencies";
    case "ls":
    case "list":
    case "why":
      return "List packages";
    case "view":
    case "info":
    case "show":
      return packages[0] ? `Look up ${short(packages[0])}` : `Run ${pm} ${sub}`;
    case "publish":
      return "Publish the package";
    default:
      // pnpm, yarn and bun run scripts by name (`pnpm build`); npm only knows its own commands.
      return scriptPhrase(sub, pm === "npm" ? `Run npm ${short(sub)}` : `Run ${short(sub)}`);
  }
}

/** `npx`'s own options, then the command it runs. */
function runner(args: string[], nested: Nested): Phrase | null {
  let i = 0;
  while (args[i]?.startsWith("-")) i += ["-p", "--package"].includes(args[i]) ? 2 : 1;
  return nested.words(args.slice(i));
}

/** `create-next-app@latest` → "Scaffold next-app". */
function scaffold(program: string): string {
  return `Scaffold ${short(packageName(program).replace(/^create-/, ""))}`;
}

// ---- git ---------------------------------------------------------------------------------------

/** git's own options before the subcommand, with their values. */
const GIT_OPTIONS = ["-C", "-c", "--git-dir", "--work-tree", "--namespace"];

function git(args: string[]): Phrase | string {
  let i = 0;
  while (args[i]?.startsWith("-")) i += GIT_OPTIONS.includes(args[i]) ? 2 : 1;
  const [sub, ...rest] = args.slice(i);
  const targets = operands(rest, ["-m", "-n", "--format", "-b", "-B", "-c"]);
  const look = (text: string): Phrase => ({ text, kind: "repo" });
  switch (sub) {
    case undefined:
      return "Run git";
    case "status":
      return look("Check git status");
    case "log":
    case "shortlog":
    case "reflog":
      return look("Check git history");
    case "diff":
      return gitDiff(rest);
    case "show": {
      const [ref = ""] = targets;
      if (ref.includes(":")) return `Read ${pathName(ref.slice(ref.indexOf(":") + 1))} at ${short(ref.slice(0, ref.indexOf(":")) || "index")}`;
      return look(ref ? `Show commit ${short(ref)}` : "Show the last commit");
    }
    case "add":
      // Staging is how a commit starts: `git add -A && git commit` says "Commit changes".
      return { text: "Stage changes", minor: true };
    case "commit":
      return "Commit changes";
    case "push":
      return "Push the branch";
    case "pull":
      return "Pull changes";
    case "fetch":
      return "Fetch from the remote";
    case "checkout":
    case "switch": {
      const created = flagValue(rest, "-b", "-B", "-c", "-C");
      if (created) return `Create branch ${short(created)}`;
      if (rest.includes("--") || targets.length > 1) return "Restore files";
      return targets[0] ? `Switch to ${short(targets[0])}` : "Switch branches";
    }
    case "branch": {
      const deleted = flagValue(rest, "-d", "-D", "--delete");
      if (deleted) return `Delete branch ${short(deleted)}`;
      if (has(rest, "-m", "-M")) return "Rename a branch";
      return targets.length === 1 && rest.length === 1 ? `Create branch ${short(targets[0])}` : look("List branches");
    }
    case "remote":
      return targets[0] === "add" ? "Add a remote" : look("List remotes");
    case "stash":
      if (targets[0] === "pop" || targets[0] === "apply") return "Restore stashed changes";
      return targets[0] === "list" ? look("List stashes") : "Stash changes";
    case "merge":
      if (has(rest, "--abort")) return "Abort the merge";
      return targets[0] ? `Merge ${short(targets[0])}` : "Merge";
    case "rebase":
      if (has(rest, "--abort")) return "Abort the rebase";
      if (has(rest, "--continue")) return "Continue the rebase";
      return targets[0] ? `Rebase onto ${short(targets[0])}` : "Rebase";
    case "reset":
      return "Reset changes";
    case "restore":
      return "Restore files";
    case "rm":
      return "Remove files from git";
    case "mv":
      return "Move files";
    case "tag":
      return targets[0] ? `Tag ${short(targets[0])}` : look("List tags");
    case "rev-parse":
    case "rev-list":
    case "merge-base":
    case "describe":
    case "symbolic-ref":
    case "name-rev":
      return look("Look up commits");
    case "blame":
      return targets.length > 0 ? `Blame ${pathName(targets[targets.length - 1])}` : "Blame a file";
    case "grep":
      return search(rest);
    case "ls-files":
    case "ls-tree":
      return look("List tracked files");
    case "init":
      return "Create a git repo";
    case "clone":
      return targets[0] ? `Clone ${pathName(targets[0].replace(/\.git$/, ""))}` : "Clone a repo";
    case "worktree":
      if (targets[0] === "add") return "Add a worktree";
      return targets[0] === "remove" ? "Remove a worktree" : look("List worktrees");
    case "cherry-pick":
      return "Cherry-pick a commit";
    case "revert":
      return "Revert a commit";
    case "config":
      return targets.length >= 2 ? "Change git config" : look("Check git config");
    case "apply":
      return "Apply a patch";
    case "clean":
      return "Delete untracked files";
    default:
      return `Run git ${short(sub)}`;
  }
}

/** `git diff`: what it compares, and whether it only counts the changes. */
function gitDiff(args: string[]): Phrase {
  const counts = has(args, "--stat", "--shortstat", "--numstat", "--name-only", "--name-status");
  const verb = counts ? "Summarize changes" : "Show changes";
  const afterDashes = args.indexOf("--");
  const paths = afterDashes === -1 ? [] : args.slice(afterDashes + 1);
  const targets = operands(afterDashes === -1 ? args : args.slice(0, afterDashes), ["-U", "--unified"]);
  const range = targets.find((t) => t.includes(".."));
  const looksLikePath = (t: string) => /[/\\]/.test(t) || /\.\w{1,5}$/.test(t);
  const path = paths[0] ?? targets.find(looksLikePath);
  const ref = range ? range.split(/\.{2,3}/).find(Boolean) : targets.find((t) => !looksLikePath(t));
  if (ref) return { text: counts ? `${verb} against ${short(ref)}` : `Diff against ${short(ref)}`, kind: "repo" };
  if (path) return { text: counts ? `${verb} in ${pathName(path)}` : `Diff ${pathName(path)}`, kind: "repo" };
  if (has(args, "--cached", "--staged")) return { text: counts ? "Summarize staged changes" : "Show staged changes", kind: "repo" };
  return { text: verb, kind: "repo" };
}

// ---- Reading, searching and files --------------------------------------------------------------

/** grep's and ripgrep's flags that take a value. */
const SEARCH_VALUED = ["-A", "-B", "-C", "-m", "--max-count", "-g", "--glob", "-t", "--type", "-T", "--type-not", "-d", "-D", "-f", "--max-depth", "-M", "--context", "--include", "--exclude", "--exclude-dir", "--color", "--colors"];

function search(args: string[]): string {
  const pattern = flagValue(args, "-e", "--regexp") ?? operands(args, SEARCH_VALUED)[0];
  if (pattern && pattern.length <= MAX_TARGET_CHARS && !pattern.includes("\n")) return `Search ${pattern}`;
  return "Search the code";
}

function find(args: string[]): Phrase | string {
  if (has(args, "-delete")) return "Delete files";
  const name = flagValue(args, "-name", "-iname", "-path", "-ipath", "-regex");
  if (name) return `Find ${short(name)}`;
  return listing(operands(args, ["-maxdepth", "-mindepth", "-type", "-newer", "-mtime", "-size", "-exec"]));
}

function listing(targets: string[]): Phrase {
  const [target] = targets;
  if (targets.length !== 1 || target === "." || target === "./") return { text: "List files", kind: "list" };
  if (/[*?]/.test(target)) return { text: `List ${pathName(target)}`, kind: "list" };
  return { text: `List files in ${pathName(target)}`, kind: "list" };
}

function read(args: string[], command: SimpleCommand, valued: string[] = []): Phrase | string | null {
  if (command.writes.length > 0) return `Write ${pathName(command.writes[0])}`;
  if (has(args, "-f", "-F", "--follow")) return `Follow ${pathName(operands(args, valued)[0] ?? "output")}`;
  return files("Read", operands(args, valued), "read");
}

function sed(given: string[]): Phrase | string | null {
  // BSD sed's `-i ''`: no backup file.
  const args = given.filter((arg, i) => !(arg === "" && given[i - 1] === "-i"));
  const inPlace = args.some((arg) => arg.startsWith("-i"));
  // The first operand is the script, unless `-e` gave it.
  const targets = operands(args, ["-e", "-f"]).slice(has(args, "-e", "-f") ? 0 : 1);
  if (inPlace) return files("Edit", targets);
  return files("Read", targets, "read");
}

function print(args: string[], command: SimpleCommand): Phrase | string | null {
  if (command.writes.length > 0) return `Write ${pathName(command.writes[0])}`;
  const variable = args.length === 1 ? /^\$\{?(\w+)\}?$/.exec(args[0]) : null;
  if (variable) return `Check ${variable[1]}`;
  // Separators and progress notes (`echo ---`) aren't the work.
  return { text: "Print a message", minor: true };
}

function copy(verb: string, args: string[]): string {
  const targets = operands(args, ["-t", "--target-directory"]);
  if (targets.length !== 2) return `${verb} files`;
  const [from, to] = targets.map((target) => (target === "." || target === "./" ? "this folder" : pathName(target)));
  const both = `${verb} ${from} to ${to}`;
  return both.length <= 48 ? both : `${verb} ${from}`;
}

// ---- Fetching, running and the system ----------------------------------------------------------

function httpRequest(args: string[]): string {
  const url = operands(args, ["-o", "-X", "-H", "-d", "--data", "-u", "-F", "--json", "-A", "-e", "-m", "--max-time", "-w"]).find((a) =>
    /^(https?:\/\/|localhost|127\.0\.0\.1|[\w-]+(\.[\w-]+)+(:\d+)?(\/|$))/.test(a),
  );
  const host = url ? short(urlHost(url)) : "a URL";
  if (has(args, "-o", "-O", "--output", "--remote-name")) return `Download from ${host}`;
  const method = flagValue(args, "-X", "--request");
  if ((method && method.toUpperCase() !== "GET") || has(args, "-d", "--data", "-F", "--form", "--json")) return `Send a request to ${host}`;
  return `Fetch ${host}`;
}

/** `https://www.example.com/a` → `example.com`; `localhost:3000/x` → `localhost:3000`. */
function urlHost(url: string): string {
  const withScheme = /^[\w.+-]+:\/\//.test(url) ? url : `http://${url}`;
  try {
    return new URL(withScheme).host.replace(/^www\./, "");
  } catch {
    return url;
  }
}

/** An interpreter (`python3 x.py`, `node -e '…'`) runs a file or code it's given. */
function interpreter(language: string): Rule {
  return (args, command, nested) => {
    const moduleName = flagValue(args, "-m");
    if (moduleName) return pythonModule(moduleName, args.slice(args.indexOf("-m") + 2), nested);
    if (has(args, "-c", "-e", "--eval", "-p", "--print") || args.includes("-") || (args.length === 0 && command.fedText)) return `Run ${language} code`;
    const file = operands(args, ["-r", "--require", "--import", "--loader"])[0];
    return file ? `Run ${pathName(file)}` : `Run ${language}`;
  };
}

function pythonModule(module: string, rest: string[], nested: Nested): Phrase | string | null {
  switch (module) {
    case "http.server":
      return "Start a web server";
    case "venv":
    case "virtualenv":
      return "Create a virtualenv";
    case "json.tool":
      return "Format JSON";
    case "unittest":
      return "Run tests";
    default:
      return nested.words([module, ...rest]);
  }
}

/** `bash -c '…'` runs the line it's given; `bash script.sh` a file. */
function shell(args: string[], command: SimpleCommand, nested: Nested): Phrase | string {
  const flag = args.findIndex((arg) => /^-[a-z]*c[a-z]*$/.test(arg));
  if (flag !== -1 && args[flag + 1] !== undefined) return nested.line(args[flag + 1]);
  const file = operands(args)[0];
  if (file) return `Run ${pathName(file)}`;
  return command.fedText ? "Run a shell script" : "Start a shell";
}

/** Subcommands to phrases for tools shaped like `tool <sub> …`, with a default. */
function subcommands(program: string, table: Record<string, string>): Rule {
  return (args) => pick(table, operands(args)[0]) ?? unknown(program, args);
}

function pick(table: Record<string, string>, key: string | undefined): string | undefined {
  return key !== undefined && Object.hasOwn(table, key) ? table[key] : undefined;
}

const TESTS = "Run tests";
const BUILD = "Build the project";
const LINT = "Lint the code";
const FORMAT: Rule = (args) => (has(args, "--check", "-c", "--diff", "-l") ? "Check formatting" : "Format code");

/** A dev tool whose subcommand says whether it builds or serves (`vite build`, `next dev`). */
const BUILD_TOOL: Rule = (args) => {
  const sub = operands(args)[0];
  if (sub === undefined || sub === "dev" || sub === "serve") return "Start the dev server";
  if (sub === "build") return BUILD;
  if (sub === "start" || sub === "preview") return "Start the app";
  return scriptPhrase(sub, `Run ${sub}`);
};

const nothing: Rule = () => null;

const DOCKER = subcommands("docker", {
  build: "Build an image",
  run: "Run a container",
  ps: "List containers",
  images: "List images",
  pull: "Pull an image",
  logs: "Read container logs",
  exec: "Run a command in a container",
  stop: "Stop containers",
});

const GH_PR: Record<string, string> = {
  view: "View the pull request",
  list: "List pull requests",
  create: "Open a pull request",
  checks: "Check CI",
  diff: "Diff the pull request",
  merge: "Merge the pull request",
  status: "Check pull requests",
  comment: "Comment on the pull request",
  checkout: "Check out a pull request",
};
const GH_ISSUE: Record<string, string> = { view: "View the issue", list: "List issues", create: "Open an issue", comment: "Comment on the issue" };

const RULES: Record<string, Rule> = {
  git,
  npm: (args, _, nested) => packageManager("npm", args, nested),
  pnpm: (args, _, nested) => packageManager("pnpm", args, nested),
  yarn: (args, _, nested) => packageManager("yarn", args, nested),
  bun: (args, command, nested) => (operands(args)[0]?.includes(".") ? interpreter("Bun")(args, command, nested) : packageManager("bun", args, nested)),
  npx: (args, _, nested) => runner(args, nested),
  bunx: (args, _, nested) => runner(args, nested),
  pnpx: (args, _, nested) => runner(args, nested),
  uvx: (args, _, nested) => runner(args, nested),
  uv: (args, _, nested) => {
    const [sub, ...rest] = operands(args);
    if (sub === "run") return nested.words(rest);
    if (sub === "pip") return nested.words(["pip", ...rest]);
    if (sub === "sync" || sub === "install") return "Install dependencies";
    return sub === "add" ? (rest[0] ? `Install ${short(rest[0])}` : "Install dependencies") : unknown("uv", args);
  },
  poetry: (args, _, nested) => (args[0] === "run" ? nested.words(args.slice(1)) : packageManager("poetry", args, nested)),
  pip: (args) => {
    const [sub, ...rest] = operands(args, ["-r", "--requirement", "-c", "-e"]);
    if (sub === "install" && (rest.length === 0 || has(args, "-r", "--requirement", "-e", "."))) return "Install dependencies";
    if (sub === "install") return rest.length === 1 ? `Install ${short(rest[0])}` : `Install ${rest.length} packages`;
    if (sub === "uninstall") return "Remove packages";
    return sub === "list" || sub === "freeze" || sub === "show" ? "List packages" : unknown("pip", args);
  },
  brew: (args) => {
    const [sub, ...rest] = operands(args);
    if (sub === "install") return rest.length === 1 ? `Install ${short(rest[0])}` : "Install packages";
    if (sub === "list") return "List installed packages";
    if (sub === "info") return rest[0] ? `Look up ${short(rest[0])}` : "Look up a package";
    return unknown("brew", args);
  },
  cargo: subcommands("cargo", {
    test: TESTS,
    nextest: TESTS,
    t: TESTS,
    build: BUILD,
    b: BUILD,
    check: "Check types",
    c: "Check types",
    clippy: LINT,
    fmt: "Format code",
    run: "Run the app",
    r: "Run the app",
    update: "Update dependencies",
    tree: "List dependencies",
    doc: "Build the docs",
    bench: "Run benchmarks",
    clean: "Clean build files",
    add: "Add a dependency",
    remove: "Remove a dependency",
    install: "Install a crate",
    publish: "Publish the crate",
  }),
  go: subcommands("go", {
    test: TESTS,
    build: BUILD,
    run: "Run the program",
    vet: LINT,
    fmt: "Format code",
    mod: "Tidy modules",
    get: "Add a dependency",
    install: "Install a package",
    generate: "Generate code",
  }),
  make: (args) => {
    const target = operands(args, ["-C", "-f", "-j"]).find((a) => !a.includes("="));
    return target ? scriptPhrase(target, `Run make ${short(target)}`) : BUILD;
  },
  just: (args) => (args[0] ? scriptPhrase(args[0], `Run just ${short(args[0])}`) : "Run just"),
  tsc: () => "Check types",
  vitest: () => TESTS,
  jest: () => TESTS,
  mocha: () => TESTS,
  pytest: () => TESTS,
  ava: () => TESTS,
  rspec: () => TESTS,
  playwright: subcommands("playwright", { test: TESTS, install: "Install browsers", screenshot: "Take a screenshot" }),
  cypress: () => TESTS,
  eslint: () => LINT,
  oxlint: () => LINT,
  flake8: () => LINT,
  pylint: () => LINT,
  mypy: () => "Check types",
  pyright: () => "Check types",
  "golangci-lint": () => LINT,
  swiftlint: () => LINT,
  stylelint: () => LINT,
  shellcheck: () => LINT,
  ruff: (args, command, nested) => (operands(args)[0] === "format" ? FORMAT(args, command, nested) : LINT),
  biome: (args, command, nested) => (operands(args)[0] === "format" ? FORMAT(args, command, nested) : LINT),
  prettier: FORMAT,
  black: FORMAT,
  rustfmt: FORMAT,
  gofmt: FORMAT,
  "swift-format": FORMAT,
  "clang-format": FORMAT,
  vite: BUILD_TOOL,
  next: BUILD_TOOL,
  nuxt: BUILD_TOOL,
  astro: BUILD_TOOL,
  webpack: () => BUILD,
  rollup: () => BUILD,
  esbuild: () => BUILD,
  tauri: (args) => (operands(args)[0] === "build" ? "Build the app" : "Start the app"),
  turbo: (args) => {
    const [sub, script] = operands(args);
    const task = sub === "run" ? script : sub;
    return task ? scriptPhrase(task, `Run ${short(task)}`) : "Run turbo";
  },
  xcodebuild: (args) => (operands(args).includes("test") ? TESTS : BUILD),
  swift: subcommands("swift", { build: BUILD, test: TESTS, run: "Run the app", package: "Manage packages" }),
  python: interpreter("Python"),
  node: interpreter("Node"),
  deno: (args, command, nested) => {
    const [sub, ...rest] = operands(args);
    if (sub === "test") return TESTS;
    if (sub === "task") return rest[0] ? scriptPhrase(rest[0], `Run ${short(rest[0])}`) : "List tasks";
    if (sub === "fmt") return "Format code";
    if (sub === "lint") return LINT;
    return interpreter("Deno")(sub === "run" ? args.slice(args.indexOf("run") + 1) : args, command, nested);
  },
  ruby: interpreter("Ruby"),
  perl: interpreter("Perl"),
  php: interpreter("PHP"),
  tsx: interpreter("TypeScript"),
  "ts-node": interpreter("TypeScript"),
  bash: shell,
  sh: shell,
  zsh: shell,
  ls: (args) => listing(operands(args)),
  tree: (args) => listing(operands(args, ["-L", "-I", "-P"])),
  eza: (args) => listing(operands(args)),
  exa: (args) => listing(operands(args)),
  find,
  fd: (args) => {
    const [pattern, dir] = operands(args, ["-e", "--extension", "-t", "--type", "-d", "--max-depth", "-E", "--exclude"]);
    return pattern ? `Find ${short(pattern)}` : listing(dir ? [dir] : []);
  },
  grep: search,
  egrep: search,
  fgrep: search,
  rg: search,
  ag: search,
  ack: search,
  cat: (args, command) => read(args, command),
  bat: (args, command) => read(args, command),
  less: (args, command) => read(args, command),
  more: (args, command) => read(args, command),
  nl: (args, command) => read(args, command),
  head: (args, command) => read(args, command, ["-n", "-c"]),
  tail: (args, command) => read(args, command, ["-n", "-c"]),
  sed,
  awk: (args) => files("Read", operands(args, ["-F", "-v", "-f"]).slice(1), "read"),
  wc: (args) => {
    const [file] = operands(args);
    return file && !isVariable(file) ? `Count lines in ${pathName(file)}` : "Count lines";
  },
  jq: (args) => {
    const file = operands(args, ["--arg", "--argjson", "--slurpfile", "--rawfile"]).slice(1)[0];
    return file ? { text: `Read ${pathName(file)}`, kind: "read" } : "Query JSON";
  },
  diff: (args) => {
    const targets = operands(args, ["-U", "-u"]).map(short);
    return targets.length === 2 && targets.join("").length <= 36 ? `Compare ${targets[0]} and ${targets[1]}` : "Compare files";
  },
  echo: print,
  printf: (args, command) => print(args.slice(1), command),
  tee: (args) => files("Write", operands(args)),
  touch: (args) => files("Create", operands(args)),
  mkdir: (args) => {
    const dirs = operands(args, ["-m"]);
    return { text: dirs.length === 1 ? `Create ${pathName(dirs[0])}` : "Create folders", minor: true };
  },
  rm: (args) => {
    const targets = operands(args);
    return { text: targets.length === 1 ? `Delete ${pathName(targets[0])}` : "Delete files", minor: true };
  },
  rmdir: (args) => ({ text: files("Delete", operands(args))?.text ?? "Delete folders", minor: true }),
  cp: (args) => copy("Copy", args),
  mv: (args) => copy("Move", args),
  ln: (args) => {
    const targets = operands(args);
    return targets.length > 0 ? `Link ${pathName(targets[targets.length - 1])}` : "Link files";
  },
  chmod: (args) => {
    const [mode, ...targets] = operands(args);
    return mode?.includes("x") && targets.length === 1 ? `Make ${pathName(targets[0])} executable` : "Change permissions";
  },
  chown: () => "Change owners",
  cd: (args) => ({ text: args[0] ? `Go to ${pathName(args[0])}` : "Go home", minor: true }),
  pushd: (args) => ({ text: args[0] ? `Go to ${pathName(args[0])}` : "Change folders", minor: true }),
  popd: () => ({ text: "Change folders", minor: true }),
  export: (args) => {
    const names = args.map((arg) => arg.split("=")[0]).filter((name) => /^\w+$/.test(name));
    return { text: names.length === 1 ? `Set ${names[0]}` : names.length > 0 ? "Set variables" : "Check environment", minor: names.length > 0 };
  },
  source: (args) => ({ text: args[0] ? `Load ${pathName(args[0])}` : "Load a script", minor: true }),
  ".": (args) => ({ text: args[0] ? `Load ${pathName(args[0])}` : "Load a script", minor: true }),
  sleep: (args) => ({ text: args[0] ? `Wait ${args[0].replace(/^(\d+(\.\d+)?)$/, "$1s")}` : "Wait", minor: true }),
  set: nothing,
  unset: nothing,
  true: nothing,
  false: nothing,
  ":": nothing,
  exit: nothing,
  return: nothing,
  wait: nothing,
  test: nothing,
  "[": nothing,
  "[[": nothing,
  clear: nothing,
  curl: httpRequest,
  wget: httpRequest,
  http: httpRequest,
  xh: httpRequest,
  open: (args) => {
    const app = flagValue(args, "-a");
    if (app) return `Open ${short(app)}`;
    const [target] = operands(args);
    if (!target) return "Open a file";
    return `Open ${/^\w+:\/\//.test(target) ? short(urlHost(target)) : pathName(target)}`;
  },
  "xdg-open": (args) => (args[0] ? `Open ${pathName(args[0])}` : "Open a file"),
  command: (args) => (has(args, "-v", "-V") && operands(args)[0] ? `Locate ${short(operands(args)[0])}` : unknown("command", args)),
  which: (args) => (args[0] ? `Locate ${short(operands(args)[0] ?? args[0])}` : "Locate a program"),
  whereis: (args) => (args[0] ? `Locate ${short(args[0])}` : "Locate a program"),
  type: (args) => (args[0] ? `Locate ${short(operands(args)[0] ?? args[0])}` : "Locate a program"),
  env: () => "Check environment",
  printenv: (args) => (args[0] ? `Check ${args[0]}` : "Check environment"),
  pwd: () => "Show the current folder",
  whoami: () => "Check the user",
  uname: () => "Check the system",
  sw_vers: () => "Check the macOS version",
  hostname: () => "Check the hostname",
  date: () => "Check the date",
  ps: () => "List processes",
  pgrep: () => "List processes",
  top: () => "List processes",
  kill: () => "Stop a process",
  pkill: (args) => {
    const [name] = operands(args, ["-s", "-u"]);
    return name ? `Stop ${short(name)}` : "Stop processes";
  },
  killall: (args) => (operands(args)[0] ? `Stop ${short(operands(args)[0])}` : "Stop processes"),
  lsof: (args) => (args.some((arg) => arg.startsWith("-i")) ? "Check open ports" : "List open files"),
  netstat: () => "Check open ports",
  du: () => "Check disk usage",
  df: () => "Check disk usage",
  tar: (args) => {
    const extracting = args.some((arg) => /^-?[a-z]*x/.test(arg) && !arg.startsWith("--"));
    const archive = flagValue(args, "-f", "--file") ?? operands(args).find((a) => /\.(tar|tgz|gz|bz2|xz|zst)$/.test(a));
    return extracting ? `Extract ${archive ? pathName(archive) : "an archive"}` : "Create an archive";
  },
  unzip: (args) => (operands(args)[0] ? `Extract ${pathName(operands(args)[0])}` : "Extract an archive"),
  zip: () => "Compress files",
  gzip: () => "Compress files",
  docker: (args, command, nested) => {
    const compose = args.indexOf("compose");
    if (compose !== -1 && operands(args)[0] === "compose") return RULES["docker-compose"](args.slice(compose + 1), command, nested);
    return DOCKER(args, command, nested);
  },
  "docker-compose": subcommands("docker compose", { up: "Start containers", down: "Stop containers", logs: "Read container logs", ps: "List containers", build: "Build images" }),
  gh: (args) => {
    const [area, action] = operands(args);
    if (area === "pr") return pick(GH_PR, action ?? "view") ?? `Run gh pr ${short(action ?? "")}`;
    if (area === "issue") return pick(GH_ISSUE, action ?? "list") ?? "Run gh issue";
    if (area === "run") return "Check CI runs";
    if (area === "api") return "Call the GitHub API";
    if (area === "repo") return action === "clone" ? "Clone a repo" : "View the repo";
    return unknown("gh", args);
  },
  screencapture: () => "Take a screenshot",
  osascript: () => "Run AppleScript",
  defaults: (args) => (operands(args)[0] === "write" ? "Change a setting" : "Read settings"),
  sips: () => "Convert an image",
  magick: () => "Convert an image",
  ffmpeg: () => "Convert media",
  pbcopy: () => "Copy to the clipboard",
  pbpaste: () => "Read the clipboard",
};
