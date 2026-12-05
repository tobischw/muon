// The protocol handshake: is the running engine built from the same wire types as this UI?
// `pnpm dev:steady` loads the newest UI on ⌘R but keeps the engine it started with, so once an
// agent changes protocol.rs the two disagree and old-shaped data reaches code that expects new.
import type { EngineInfo } from "@/lib/protocol";

export type EngineCheck =
  | { kind: "current" }
  /** The engine predates the UI's wire types. `canRestart`: the launcher can rebuild and reopen it. */
  | { kind: "stale"; canRestart: boolean };

/** `info` null: the engine has no `engine_info` command, so it predates the handshake itself. */
export function compareEngine(uiProtocol: string, info: EngineInfo | null): EngineCheck {
  if (info?.protocol === uiProtocol) return { kind: "current" };
  return { kind: "stale", canRestart: info?.canRestart ?? false };
}

/** Asks the engine what it was built from; any failure means it's too old to say. */
export async function checkEngine(uiProtocol: string, engineInfo: () => Promise<EngineInfo>): Promise<EngineCheck> {
  const info = await engineInfo().catch(() => null);
  return compareEngine(uiProtocol, info);
}

export function staleEngineMessage(canRestart: boolean): string {
  const action = canRestart ? "Restart Muon" : "Quit and reopen Muon";
  return `Muon's engine is older than its interface. ${action} to finish updating.`;
}
