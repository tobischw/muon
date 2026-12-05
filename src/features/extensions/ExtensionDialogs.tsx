import { useEffect } from "react";
import { ConsentDialog } from "./ConsentDialog";
import { CommandConfirmDialog, CommandOutputDialog } from "./contributions/CommandDialogs";
import { followDevConsent } from "./install";

/** Dialogs any part of the app can raise: install consent and contributed commands. Mount once. */
export function ExtensionDialogs() {
  useEffect(() => followDevConsent(), []);
  return (
    <>
      <ConsentDialog />
      <CommandConfirmDialog />
      <CommandOutputDialog />
    </>
  );
}
