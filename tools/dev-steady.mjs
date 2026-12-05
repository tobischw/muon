// `pnpm dev:steady`: runs the app without hot reload or Rust rebuilds (vite.config.ts), and runs it
// again when Muon asks. The Restart button on the stale-engine banner (src/features/handshake)
// creates the MUON_RESTART_FLAG file and quits; `tauri dev` then rebuilds the engine on the way up.
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import process from "node:process";

const dir = mkdtempSync(join(tmpdir(), "muon-dev-"));
const flag = join(dir, "restart");
const env = { ...process.env, MUON_STEADY: "1", MUON_RESTART_FLAG: flag };

let status = 0;
do {
  rmSync(flag, { force: true });
  const run = spawnSync("pnpm", ["exec", "tauri", "dev", "--no-watch", ...process.argv.slice(2)], { stdio: "inherit", env });
  status = run.status ?? 1;
} while (existsSync(flag));

rmSync(dir, { recursive: true, force: true });
process.exit(status);
