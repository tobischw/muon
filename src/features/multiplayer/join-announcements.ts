// Announces each request to join (docs/multiplayer/ux.md §5): a toast that stays until it's
// answered, dismissed or lapses, and closes when the request is handled anywhere; and, while Muon
// is in the background, a system notification. Coming back to Muon after one opens the
// Multiplayer panel on that request, since the notification itself reports no click.
import { createElement } from "react";
import { toast } from "sonner";
import { sendNative } from "@/features/agents/notifications";
import { nativeNotificationsEnabled } from "@/features/preferences";
import { useRunners } from "@/features/runners/store";
import type { DeviceId } from "@/lib/protocol";
import { useWorkspace } from "@/store/workspace";
import { notifiesNatively, projectNameOf, requestChanges, requestNotification } from "./join-requests";
import { JoinRequestToast } from "./JoinRequest";
import { currentWaiting, type Requests, type WaitingPerson } from "./requests";
import { revealRequest, useRequests } from "./store";

const toastId = (device: DeviceId) => `join-request:${device}`;

function current(state: Requests): WaitingPerson[] {
  return currentWaiting(state, Date.now());
}

function projectName(person: WaitingPerson): string | null {
  return projectNameOf(person.projectId, useWorkspace.getState().projects, useRunners.getState().list);
}

/** Follows the requests list, from now on. Returns the function that stops. */
export function followJoinRequests(): () => void {
  let before = current(useRequests.getState());
  /** The request a system notification was last sent for, until Muon is focused again. */
  let notified: WaitingPerson | null = null;

  const unsubscribe = useRequests.subscribe((state) => {
    const after = current(state);
    const { arrived, gone } = requestChanges(before, after);
    before = after;
    for (const device of gone) toast.dismiss(toastId(device));
    for (const person of arrived) {
      announce(person);
      if (notifiesNatively(person, { focused: document.hasFocus(), enabled: nativeNotificationsEnabled() })) {
        const { title, body } = requestNotification(person, projectName(person));
        void sendNative(title, body);
        notified = person;
      }
    }
  });

  const onFocus = () => {
    const person = notified;
    notified = null;
    if (person && current(useRequests.getState()).some((p) => p.device === person.device)) revealRequest(person.projectId, person.device);
  };
  window.addEventListener("focus", onFocus);

  return () => {
    unsubscribe();
    window.removeEventListener("focus", onFocus);
  };
}

/** One toast per request, open until the request lapses; the same id replaces it if they ask again. */
function announce(person: WaitingPerson) {
  const id = toastId(person.device);
  const project = projectName(person);
  toast.custom(() => createElement(JoinRequestToast, { person, project, onDismiss: () => toast.dismiss(id) }), {
    id,
    duration: Math.max(person.expires - Date.now(), 1),
    unstyled: true,
  });
}
