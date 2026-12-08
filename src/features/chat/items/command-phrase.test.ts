import { describe, expect, it } from "vitest";
import { commandPhrase } from "./command-phrase";

/** `[command, phrase]` pairs, checked together so a failure names its command. */
function expectPhrases(cases: [string, string][]) {
  expect(cases.map(([command]) => [command, commandPhrase(command)])).toEqual(cases);
}

describe("commandPhrase", () => {
  it("says what the commands in a real thread do", () => {
    expectPhrases([
      ["git status --short; git log --oneline -3; git remote -v; ls docs", "Check git status and more"],
      ["git diff main...muon/add-muon-title", "Diff against main"],
      ["ls -la; git log --oneline | head; node -v; pnpm -v 2>/dev/null; npm -v", "List files and more"],
      ["env | grep -iE 'anthropic|eleven' | sed 's/=.*/=<set>/'; ls ~/.config 2>/dev/null", "Check environment and list files in .config"],
      ["rm -rf snapsody-scaffold && CI=1 pnpm create next-app@latest snapsody-scaffold --ts --yes", "Scaffold next-app"],
      ["rm -rf .git node_modules && cat package.json && ls -a && cp -R . /Users/me/snapsody", "Read package.json and more"],
    ]);
  });

  it("names git's everyday commands", () => {
    expectPhrases([
      ["git status", "Check git status"],
      ["git -C /tmp/repo status --porcelain", "Check git status"],
      ["git log --oneline -5 && git status --short", "Check repo status"],
      ["git diff", "Show changes"],
      ["git diff --stat", "Summarize changes"],
      ["git diff --cached", "Show staged changes"],
      ["git diff -- src/app.ts", "Diff app.ts"],
      ["git show HEAD~1:src/lib/api.ts", "Read api.ts at HEAD~1"],
      ["git add -A && git commit -m 'Fix the thing'", "Commit changes"],
      ["git add src/a.ts", "Stage changes"],
      ["git checkout -b feature/new-thing", "Create branch feature/new-thing"],
      ["git switch main", "Switch to main"],
      ["git branch -a", "List branches"],
      ["git push -u origin HEAD", "Push the branch"],
      ["git stash pop", "Restore stashed changes"],
      ["git rebase --continue", "Continue the rebase"],
      ["git worktree list", "List worktrees"],
      ["git bisect start", "Run git bisect"],
    ]);
  });

  it("knows tests, builds, checks and installs across ecosystems", () => {
    expectPhrases([
      ["npm test", "Run tests"],
      ["pnpm test", "Run tests"],
      ["yarn test --watch=false", "Run tests"],
      ["cargo test -p muon-core", "Run tests"],
      ["go test ./...", "Run tests"],
      ["python -m pytest tests/ -x", "Run tests"],
      ["npx vitest run src/a.test.ts", "Run tests"],
      ["make test", "Run tests"],
      ["npm run build", "Build the project"],
      ["cargo build --workspace 2>&1 | tail -5", "Build the project"],
      ["cd /Users/me/muon && npx tsc --noEmit", "Check types"],
      ["pnpm exec tsc --noEmit && pnpm test", "Check types and run tests"],
      ["CARGO_TARGET_DIR=target/x cargo clippy --workspace --all-targets -- -D warnings", "Lint the code"],
      ["npx prettier --check .", "Check formatting"],
      ["pnpm install", "Install dependencies"],
      ["npm i -D vitest", "Install vitest"],
      ["pnpm add @tanstack/react-query zod", "Install 2 packages"],
      ["pip install -r requirements.txt", "Install dependencies"],
      ["pnpm dev", "Start the dev server"],
      ["pnpm gen:protocol", "Run gen:protocol"],
      ["npx create-next-app@latest my-app", "Scaffold next-app"],
    ]);
  });

  it("reads, lists and searches by what they look at", () => {
    expectPhrases([
      ["ls", "List files"],
      ["ls -la src/components", "List files in components"],
      ["find . -name '*.ts' -not -path './node_modules/*'", "Find *.ts"],
      ["grep -rn 'commandPhrase' src", "Search commandPhrase"],
      ['rg -n "fn view" crates', "Search fn view"],
      ["rg -e 'a very long regular expression that goes on and on' src", "Search the code"],
      ["cat src/main.rs", "Read main.rs"],
      ["cat a.ts b.ts c.ts", "Read 3 files"],
      ["sed -n '1,80p' crates/muon-harness/src/tools/shell.rs", "Read shell.rs"],
      ["head -50 README.md && tail -n 20 CHANGELOG.md", "Read 2 files"],
      ["sed -i '' 's/a/b/' src/x.ts", "Edit x.ts"],
      ["tail -f /tmp/server.log", "Follow server.log"],
      ["wc -l src/**/*.ts", "Count lines in *.ts"],
      ["jq '.dependencies' package.json", "Read package.json"],
    ]);
  });

  it("writes files from here-documents and echoes", () => {
    expectPhrases([
      ["cat > src/app.ts <<'EOF'\nexport const x = 1;\nEOF", "Write app.ts"],
      ["cat <<EOF > notes.md\n# Notes\n&& not a command\nEOF\ngit status", "Write notes.md and check git status"],
      ["echo 'hello' > out.txt", "Write out.txt"],
      ["python3 - <<'EOF'\nimport json\nprint(json.dumps({}))\nEOF", "Run Python code"],
      ["node -e 'console.log(1)'", "Run Node code"],
      ["node scripts/build.js", "Run build.js"],
    ]);
  });

  it("looks past wrappers, variables and nested shells", () => {
    expectPhrases([
      ["sudo -u me npm ci", "Install dependencies"],
      ["NODE_ENV=production timeout 60 pnpm build", "Build the project"],
      ["bash -c 'cd app && npm run build'", "Build the project"],
      ["for f in src/*.ts; do wc -l $f; done", "Count lines"],
      ["if [ -f package.json ]; then cat package.json; fi", "Read package.json"],
      ["echo '---'; git status", "Check git status"],
      ["command -v pnpm", "Locate pnpm"],
      ["which node", "Locate node"],
      ["echo $PATH", "Check PATH"],
    ]);
  });

  it("keeps setup only when it's all there is", () => {
    expectPhrases([
      ["mkdir -p src/lib && cd src/lib", "Create lib and go to lib"],
      ["rm -rf dist", "Delete dist"],
      ["cd app && rm -rf node_modules && pnpm install", "Install dependencies"],
      ["sleep 3 && curl -s localhost:8080", "Fetch localhost:8080"],
      ["export FOO=1", "Set FOO"],
    ]);
  });

  it("names versions, the network and the system", () => {
    expectPhrases([
      ["node -v", "Check Node version"],
      ["node -v && pnpm -v && npm -v", "Check tool versions"],
      ["curl -s http://localhost:3000/api/health", "Fetch localhost:3000"],
      ["curl -X POST https://api.example.com/v1/things -d '{}'", "Send a request to api.example.com"],
      ["open http://localhost:5173", "Open localhost:5173"],
      ["lsof -i :3000", "Check open ports"],
      ["pkill -f 'vite'", "Stop vite"],
      ["gh pr view 42 --json title,body", "View the pull request"],
      ["docker compose up -d", "Start containers"],
      ["screencapture -x $MUON_ARTIFACTS/shot.png", "Take a screenshot"],
      ["printenv ANTHROPIC_API_KEY | head -c 4", "Check ANTHROPIC_API_KEY"],
      ["tar -xzf archive.tar.gz", "Extract archive.tar.gz"],
    ]);
  });

  it("falls back to the program, never the whole command", () => {
    expectPhrases([
      ["./scripts/release.sh v1.2.0", "Run release.sh"],
      ["kubectl get pods -n prod", "Run kubectl get"],
      ["some-tool --flag=value --other", "Run some-tool"],
      ["", "Run a command"],
      ["   ", "Run a command"],
    ]);
  });
});
