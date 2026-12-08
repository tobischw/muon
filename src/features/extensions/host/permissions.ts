// Whether a frame may make a host call: the permission table in extension-host-api.ts plus the
// per-call rules (own panels, status items, commands and settings; `main`-only methods; the origin
// of a fetch; the event of a hook). Pure, so every rule has a test. The engine checks again for
// calls that reach it.
import {
  CORE_COMMANDS,
  HOST_METHOD_PERMISSIONS,
  SHOW_PANEL_COMMAND_PREFIX,
  type FrameContext,
  type HostError,
  type HostMethod,
} from "@/lib/extension-host-api";

/** What the bridge knows about a frame. It comes from Muon's own records, never from a message. */
export interface FrameIdentity {
  extensionId: string;
  version: string;
  surface: FrameContext["surface"];
  /** Permission ids the user granted. */
  granted: readonly string[];
  /** Setting keys the extension declares. */
  ownSettings: readonly string[];
  /** Ids of its panels and status items. */
  ownPanels: readonly string[];
  ownStatusItems: readonly string[];
}

/** Methods only a background (`main`) page may call. */
const MAIN_ONLY: ReadonlySet<HostMethod> = new Set(["hooks.on", "hooks.off", "commands.register", "commands.unregister"]);

export function isHostMethod(method: string): method is HostMethod {
  return Object.hasOwn(HOST_METHOD_PERMISSIONS, method);
}

const denied = (message: string): HostError => ({ code: "permission_denied", message });
const invalid = (message: string): HostError => ({ code: "invalid", message });

/** The origin of an http(s) URL, or null. */
export function webOrigin(url: string): string | null {
  try {
    const parsed = new URL(url);
    return parsed.protocol === "http:" || parsed.protocol === "https:" ? parsed.origin : null;
  } catch {
    return null;
  }
}

/** `network:*`, or `network:<origin>` for exactly the URL's origin. */
export function allowsUrl(granted: readonly string[], url: string): boolean {
  const origin = webOrigin(url);
  if (!origin) return false;
  return granted.some((permission) => {
    if (!permission.startsWith("network:")) return false;
    const target = permission.slice("network:".length);
    return target === "*" || webOrigin(target) === origin;
  });
}

/**
 * Whether `ui.openUrl` asks the user first. A link to an origin the extension may already fetch
 * from opens directly; any other could carry data out in its URL, so the user sees it first.
 */
export function openUrlNeedsConsent(granted: readonly string[], url: string): boolean {
  return !allowsUrl(granted, url);
}

function str(params: Record<string, unknown>, key: string): string | null {
  const value = params[key];
  return typeof value === "string" ? value : null;
}

/** Null when the call may go ahead, else the error to answer with. */
export function checkCall(frame: FrameIdentity, method: string, rawParams: unknown): HostError | null {
  if (!isHostMethod(method)) return { code: "not_found", message: `There's no method "${method}"` };
  if (rawParams !== undefined && (typeof rawParams !== "object" || rawParams === null || Array.isArray(rawParams))) {
    return invalid("Params must be an object");
  }
  const params = (rawParams ?? {}) as Record<string, unknown>;
  const has = (permission: string) => frame.granted.includes(permission);

  if (MAIN_ONLY.has(method) && frame.surface !== "main") return denied(`${method} works only in the background page`);

  const needed = HOST_METHOD_PERMISSIONS[method];
  if (needed === "network") {
    const url = str(params, "url");
    if (!url || !webOrigin(url)) return invalid("net.fetch needs an http(s) URL");
    if (!allowsUrl(frame.granted, url)) return denied(`Not allowed to connect to ${webOrigin(url)}`);
  } else if (needed === "hooks") {
    const event = str(params, "event");
    if (!event) return invalid("hooks.on needs an event");
    if (!has(`hooks:${event}`) && !has("hooks:*")) return denied(`Needs "hooks:${event}"`);
  } else if (needed !== null && !has(needed)) {
    return denied(`Needs "${needed}"`);
  }

  switch (method) {
    case "ui.openPanel": {
      const panelId = str(params, "panelId");
      return panelId && frame.ownPanels.includes(panelId) ? null : denied("Can only open the extension's own panels");
    }
    case "ui.setStatus": {
      const itemId = str(params, "itemId");
      return itemId && frame.ownStatusItems.includes(itemId) ? null : denied("Can only set the extension's own status items");
    }
    case "ui.setTitle":
      return frame.surface === "panel" ? null : denied("Only panels have a title");
    case "ui.openUrl":
      return webOrigin(str(params, "url") ?? "") ? null : invalid("Only http(s) URLs open");
    case "agents.configure": {
      // Full auto never asks before anything, so only the user turns it on (extension_host.rs checks too).
      const options = params.options;
      const mode = options && typeof options === "object" ? (options as Record<string, unknown>).mode : undefined;
      return mode === "fullAuto" ? denied("Extensions can't switch agents to Full auto") : null;
    }
    case "commands.execute": {
      const commandId = str(params, "commandId") ?? "";
      // It can push code, so it takes what pushing from a shell would; the user still confirms it.
      if (commandId === "muon.createBranch" && !has("shell")) return denied("Making a branch needs the shell permission");
      const allowed =
        commandId.startsWith(`${frame.extensionId}.`) ||
        (CORE_COMMANDS as readonly string[]).includes(commandId) ||
        commandId.startsWith(SHOW_PANEL_COMMAND_PREFIX);
      return allowed ? null : denied(`Can't run "${commandId}"`);
    }
    case "settings.get":
    case "settings.set": {
      const key = str(params, "key") ?? "";
      return frame.ownSettings.includes(key) || has("settings:write") ? null : denied(`Can't use the setting "${key}"`);
    }
    default:
      return null;
  }
}
