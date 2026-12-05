// Runs the update state machine (model.ts) against tauri-plugin-updater. The plugin fetches
// latest.json from the endpoint in tauri.conf.json and verifies every download against the
// configured public key before it can be installed.
//
// Found updates download in the background; nothing installs until the user chooses to restart.

import { relaunch } from "@tauri-apps/plugin-process";
import { check, type DownloadEvent, type Update } from "@tauri-apps/plugin-updater";
import { toast } from "sonner";
import { create } from "zustand";
import { openPreferencesAt } from "@/features/preferences/host";
import { settingValue } from "@/features/preferences/store";
import { CHECK_AUTOMATICALLY, canCheck, initialUpdateState, reduceUpdate, UPDATES_SECTION, type UpdateEvent, type UpdateState } from "./model";

/** Long enough after launch not to compete with loading threads. */
const FIRST_CHECK_DELAY_MS = 15_000;
const CHECK_INTERVAL_MS = 4 * 60 * 60 * 1000;

/** Automatic checks run only in release builds; "Check now" works in any build. */
export const AUTOMATIC_CHECKS = import.meta.env.PROD;

export const useUpdates = create<UpdateState>(() => initialUpdateState);

/** The plugin's handle on the found update, which holds the downloaded bytes until install. */
let pending: Update | null = null;
/** The version the "ready" toast was shown for, so it shows once. */
let announced: string | null = null;

function dispatch(event: UpdateEvent): void {
  useUpdates.setState((state) => reduceUpdate(state, event));
}

function message(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

/** Checks for an update and downloads it if there is one. Errors land in the state, for Settings to show. */
export async function checkForUpdates(): Promise<void> {
  if (!canCheck(useUpdates.getState())) return;
  dispatch({ type: "checkStarted" });
  let update: Update | null;
  try {
    update = await check();
  } catch (err) {
    dispatch({ type: "checkFailed", error: message(err), at: Date.now() });
    return;
  }
  if (!update) {
    dispatch({ type: "upToDate", at: Date.now() });
    return;
  }
  pending = update;
  dispatch({
    type: "found",
    update: { version: update.version, currentVersion: update.currentVersion, notes: update.body ?? "" },
    at: Date.now(),
  });
  await download(update);
}

async function download(update: Update): Promise<void> {
  const onEvent = (event: DownloadEvent) => {
    if (event.event === "Started") dispatch({ type: "downloadStarted", total: event.data.contentLength ?? null });
    else if (event.event === "Progress") dispatch({ type: "progress", bytes: event.data.chunkLength });
  };
  try {
    await update.download(onEvent);
  } catch (err) {
    pending = null;
    void update.close().catch(() => {});
    dispatch({ type: "downloadFailed", error: message(err) });
    return;
  }
  dispatch({ type: "downloaded" });
  announceReady(update.version);
}

/** The one toast updates make: when a download is ready to install. */
function announceReady(version: string): void {
  if (announced === version) return;
  announced = version;
  toast(`Muon ${version} is ready`, {
    description: "Restart to update.",
    action: { label: "Details", onClick: () => openPreferencesAt(UPDATES_SECTION) },
  });
}

/** Installs the downloaded update and relaunches. The caller has already warned about working threads. */
export async function restartToUpdate(): Promise<void> {
  const update = pending;
  if (!update || useUpdates.getState().phase !== "ready") return;
  dispatch({ type: "installStarted" });
  try {
    await update.install();
    await relaunch();
  } catch (err) {
    dispatch({ type: "installFailed", error: message(err) });
  }
}

/** The menu's "Check for Updates…": the result shows in Settings. */
export function checkFromMenu(): void {
  openPreferencesAt(UPDATES_SECTION);
  void checkForUpdates();
}

/** Checks shortly after launch and then every few hours, while the setting allows. Returns a stop function. */
export function followUpdates(): () => void {
  if (!AUTOMATIC_CHECKS) return () => {};
  const tick = () => {
    if (settingValue<boolean>(CHECK_AUTOMATICALLY, true)) void checkForUpdates();
  };
  const first = setTimeout(tick, FIRST_CHECK_DELAY_MS);
  const every = setInterval(tick, CHECK_INTERVAL_MS);
  return () => {
    clearTimeout(first);
    clearInterval(every);
  };
}
