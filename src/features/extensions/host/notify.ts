// `muon.ui.notify`: a system notification that names the extension, only while Muon isn't in front
// and the user has system notifications on, and at most a few a minute per extension.
import { HOST_LIMITS } from "@/lib/extension-host-api";

const MINUTE_MS = 60_000;

/** When each extension's recent notifications went out. */
const sent = new Map<string, number[]>();

/** Records a notification for `extensionId` at `now` and says whether it's within the limit. */
export function withinNotifyLimit(extensionId: string, now: number): boolean {
  const recent = (sent.get(extensionId) ?? []).filter((at) => now - at < MINUTE_MS);
  if (recent.length >= HOST_LIMITS.notificationsPerMinute) {
    sent.set(extensionId, recent);
    return false;
  }
  sent.set(extensionId, [...recent, now]);
  return true;
}

/** The system notification's title: whose it is, then what it says. */
export function notificationTitle(extensionName: string, title: string): string {
  return `${extensionName}: ${title}`;
}
