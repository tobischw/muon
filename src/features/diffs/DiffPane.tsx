import { Suspense, type Ref } from "react";
import type { Load } from "@/hooks/use-load";
import type { FileVersions } from "@/lib/protocol";
import { PanelMessage } from "@/features/inspector/PanelMessage";
import { DiffView } from "@/features/inspector/monaco";
import type { DiffNavigator } from "@/features/inspector/monaco/DiffView";

interface DiffPaneProps {
  load: Load<FileVersions>;
  sideBySide: boolean;
  navigator?: Ref<DiffNavigator>;
}

/** A loaded diff in the Monaco diff editor, which loads on first use. */
export function DiffPane({ load, sideBySide, navigator }: DiffPaneProps) {
  if (load.status === "loading") return <PanelMessage>Loading…</PanelMessage>;
  if (load.status === "error") return <PanelMessage>{load.error}</PanelMessage>;
  return (
    <Suspense fallback={<PanelMessage>Loading editor…</PanelMessage>}>
      <DiffView versions={load.data} sideBySide={sideBySide} navigator={navigator} />
    </Suspense>
  );
}
