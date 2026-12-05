import { useEffect, useState } from "react";
import { Check, Copy } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";

export function CopyButton({ text, label }: { text: string; label: string }) {
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 1500);
    return () => clearTimeout(timer);
  }, [copied]);

  const copy = () =>
    navigator.clipboard.writeText(text).then(
      () => setCopied(true),
      (err: unknown) => toast.error("Couldn't copy", { description: String(err) }),
    );

  return (
    <Button variant="ghost" size="icon-xs" aria-label={label} title={label} onClick={copy} className="text-muted-foreground">
      {copied ? <Check /> : <Copy />}
    </Button>
  );
}
