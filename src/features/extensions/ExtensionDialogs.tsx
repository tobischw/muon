import { ConsentDialog } from "./ConsentDialog";
import { CommandConfirmDialog, CommandOutputDialog } from "./contributions/CommandDialogs";

/** Dialogs any part of the app can raise: install consent and contributed commands. Mount once. */
export function ExtensionDialogs() {
  return (
    <>
      <ConsentDialog />
      <CommandConfirmDialog />
      <CommandOutputDialog />
    </>
  );
}
