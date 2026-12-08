import { useState, type FormEvent } from "react";
import { Button } from "@/components/ui/button";
import { CommandDialog, CommandEmpty, CommandInput, CommandItem, CommandList } from "@/components/ui/command";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { cancelled, pickValue, useHostDialogs, type DialogRequest, type OpenDialog } from "./dialogs";

/**
 * The dialogs extensions ask for (`muon.ui.pick`, `confirm`, `input`), one at a time. Each says
 * which extension asks, so none can pass as Muon's own. Mount once per window.
 */
export function HostDialogs() {
  const dialog = useHostDialogs((s) => s.queue[0]);
  if (!dialog) return null;
  const close = () => dialog.answer(cancelled(dialog.request));
  const { request } = dialog;
  if (request.kind === "pick") return <PickDialog key={dialog.id} dialog={dialog} request={request} onClose={close} />;
  return (
    <Dialog open onOpenChange={(open) => !open && close()}>
      <DialogContent className="max-w-md">
        {request.kind === "confirm" ? (
          <ConfirmBody key={dialog.id} dialog={dialog} request={request} onClose={close} />
        ) : (
          <InputBody key={dialog.id} dialog={dialog} request={request} onClose={close} />
        )}
      </DialogContent>
    </Dialog>
  );
}

type Body<K extends DialogRequest["kind"]> = { dialog: OpenDialog; request: Extract<DialogRequest, { kind: K }>; onClose: () => void };

function Heading({ from, title, message }: { from: string; title: string; message?: string }) {
  return (
    <DialogHeader>
      <p className="text-xs text-muted-foreground">{from}</p>
      <DialogTitle>{title}</DialogTitle>
      {message ? <DialogDescription className="whitespace-pre-wrap">{message}</DialogDescription> : <DialogDescription className="sr-only">{title}</DialogDescription>}
    </DialogHeader>
  );
}

function ConfirmBody({ dialog, request, onClose }: Body<"confirm">) {
  return (
    <>
      <Heading from={dialog.from} title={request.title} message={request.message} />
      <DialogFooter>
        <Button variant="ghost" onClick={onClose}>
          Cancel
        </Button>
        <Button onClick={() => dialog.answer(true)} autoFocus>
          {request.confirmLabel || "OK"}
        </Button>
      </DialogFooter>
    </>
  );
}

function InputBody({ dialog, request, onClose }: Body<"input">) {
  const [text, setText] = useState(request.value ?? "");
  const submit = (e: FormEvent) => {
    e.preventDefault();
    dialog.answer(text);
  };
  return (
    <form onSubmit={submit} className="contents">
      <Heading from={dialog.from} title={request.title} message={request.message} />
      <Input aria-label={request.title} value={text} onChange={(e) => setText(e.target.value)} placeholder={request.placeholder} autoFocus />
      <DialogFooter>
        <Button type="button" variant="ghost" onClick={onClose}>
          Cancel
        </Button>
        <Button type="submit">OK</Button>
      </DialogFooter>
    </form>
  );
}

function PickDialog({ dialog, request, onClose }: Body<"pick">) {
  return (
    <CommandDialog open onOpenChange={(open) => !open && onClose()} title={request.title} description={dialog.from} showCloseButton={false}>
      <p className="px-3 pt-3 text-xs text-muted-foreground">
        {dialog.from} · {request.title}
      </p>
      <CommandInput placeholder={request.placeholder || "Search…"} />
      <CommandList>
        <CommandEmpty>Nothing matches</CommandEmpty>
        {request.items.map((item, i) => (
          <CommandItem key={i} value={`${item.label} ${item.description ?? ""} ${i}`} onSelect={() => dialog.answer(pickValue(item))}>
            <span className="truncate">{item.label}</span>
            {item.description && <span className="ml-auto truncate text-sm text-muted-foreground">{item.description}</span>}
          </CommandItem>
        ))}
      </CommandList>
    </CommandDialog>
  );
}
