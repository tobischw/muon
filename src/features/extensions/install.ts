// Installing and updating: plan, ask for consent when the plan needs it, install, then say so.
import { toast } from "sonner";
import { create } from "zustand";
import { api } from "@/lib/api";
import type { InstallPlan, InstallRequest } from "@/lib/protocol";
import { useUi } from "@/store/ui";
import { selectColorTheme } from "./contributions/color-theme";
import { devConsentKey, devLinksAwaitingConsent, needsConsent, publisherOf, withUpdates } from "./model";
import { errorMessage, refreshExtensions, useExtensions, type InstallProgress } from "./store";
import { showExtension } from "./view";

export interface ConsentRequest {
  plan: InstallPlan;
  /** Named in the trust notice. */
  publisher: string;
  answer: (install: boolean) => void;
}

/** Plans waiting for the user's answer; the dialog shows the first. */
export const useConsent = create<{ queue: ConsentRequest[] }>(() => ({ queue: [] }));

function askConsent(plan: InstallPlan, publisher: string): Promise<boolean> {
  return new Promise((resolve) => {
    const request: ConsentRequest = {
      plan,
      publisher,
      answer: (install) => {
        useConsent.setState((s) => ({ queue: s.queue.filter((r) => r !== request) }));
        resolve(install);
      },
    };
    useConsent.setState((s) => ({ queue: [...s.queue, request] }));
  });
}

function requestLabel(request: InstallRequest): string {
  return request.kind === "marketplace" ? request.id : request.path;
}

/**
 * Installs (or updates) an extension, asking first when it's new or gains capabilities.
 * Resolves true once installed; failures end in a toast.
 */
export async function installExtension(request: InstallRequest, publisher?: string): Promise<boolean> {
  let plan: InstallPlan;
  try {
    plan = await api.extensionPlanInstall(request);
  } catch (err) {
    toast.error(`Couldn't install ${requestLabel(request)}`, { description: errorMessage(err) });
    return false;
  }
  if (needsConsent(plan) && !(await askConsent(plan, publisher ?? publisherOf(plan.id)))) return false;

  setProgress(plan.id, { planId: plan.planId, phase: "downloading", received: 0, total: plan.size, error: null });
  try {
    const installed = await api.extensionInstall(plan.planId);
    await refreshExtensions();
    if (request.kind === "dev") toast.success(`Linked ${installed.displayName}`);
    else announceInstalled(installed.id, installed.displayName, plan.replaces !== null);
    return true;
  } catch (err) {
    toast.error(`Couldn't install ${plan.displayName}`, { description: errorMessage(err) });
    return false;
  } finally {
    setProgress(plan.id, null);
  }
}

function setProgress(id: string, progress: InstallProgress | null): void {
  useExtensions.setState((s) => {
    const { [id]: _done, ...rest } = s.installs;
    return { installs: progress ? { ...rest, [id]: progress } : rest };
  });
}

/** A toast with the most useful next step: use a theme it brings, try its editor themes, or look at it. */
function announceInstalled(id: string, name: string, updated: boolean): void {
  const contributions = useExtensions.getState().contributions;
  const theme = contributions?.themes.find((t) => t.extensionId === id);
  const editorTheme = contributions?.editorThemes.some((t) => t.extensionId === id);
  const action = theme
    ? { label: "Use theme", onClick: () => selectColorTheme(theme.id) }
    : editorTheme
      ? { label: "Try themes", onClick: () => useUi.getState().openPalette("editorTheme") }
      : { label: "Show", onClick: () => showExtension(id) };
  toast.success(updated ? `Updated ${name}` : `Installed ${name}`, { action });
}

/** Updates every extension that has one, one at a time so each consent is its own question. */
export async function updateAll(): Promise<void> {
  const pending = withUpdates(useExtensions.getState().list?.extensions ?? []);
  for (const extension of pending) {
    await installExtension({ kind: "marketplace", id: extension.id, source: null, version: null });
  }
}

/** Sets of dev capabilities already asked about this session, so a Cancel isn't asked again. */
const askedDev = new Set<string>();

/**
 * Asks again when a linked dev folder's reload adds capabilities: they stay off until approved.
 * Resolves to the function that stops following.
 */
export function followDevConsent(): () => void {
  return useExtensions.subscribe((state) => {
    for (const extension of devLinksAwaitingConsent(state.list?.extensions ?? [], askedDev)) {
      askedDev.add(devConsentKey(extension));
      void installExtension({ kind: "dev", path: extension.source.path });
    }
  });
}
