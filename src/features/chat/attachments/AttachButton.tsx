import { Paperclip } from "lucide-react";
import { useRef } from "react";
import { Button } from "@/components/ui/button";
import { useAttachments } from "./store";

/** Picks files to attach with the system file dialog. */
export function AttachButton({ attachKey, disabled }: { attachKey: string; disabled?: boolean }) {
  const add = useAttachments((s) => s.add);
  const input = useRef<HTMLInputElement>(null);

  return (
    <>
      <Button
        size="icon"
        variant="ghost"
        aria-label="Attach files"
        title="Attach files"
        disabled={disabled}
        onClick={() => input.current?.click()}
        className="size-8 rounded-lg text-muted-foreground"
      >
        <Paperclip className="size-4" />
      </Button>
      <input
        ref={input}
        type="file"
        multiple
        hidden
        onChange={(e) => {
          add(attachKey, Array.from(e.target.files ?? []));
          // Lets the same file be picked again after it's removed.
          e.target.value = "";
        }}
      />
    </>
  );
}
