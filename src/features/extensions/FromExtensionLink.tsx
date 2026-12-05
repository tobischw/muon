import { useExtensions } from "./store";
import { showExtension } from "./view";

/** "from Local models": names the extension that contributes something, and opens it. */
export function FromExtensionLink({ extensionId }: { extensionId: string }) {
  const name = useExtensions((s) => s.list?.extensions.find((e) => e.id === extensionId)?.displayName ?? extensionId);
  return (
    <button
      type="button"
      onClick={() => showExtension(extensionId)}
      className="shrink-0 text-xs text-muted-foreground underline-offset-2 hover:text-foreground hover:underline"
    >
      from {name}
    </button>
  );
}
