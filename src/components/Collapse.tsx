import { useState, type ReactNode } from "react";
import { cn } from "@/lib/utils";

interface CollapseProps {
  open: boolean;
  children: ReactNode;
}

/**
 * Opens and closes its children with a quick height and opacity ease. Closed children
 * unmount once the collapse finishes, so a closed section costs nothing.
 */
export function Collapse({ open, children }: CollapseProps) {
  const [mounted, setMounted] = useState(open);
  if (open && !mounted) setMounted(true);

  return (
    <div
      inert={!open}
      onTransitionEnd={(e) => {
        if (e.target === e.currentTarget && !open) setMounted(false);
      }}
      className={cn(
        "grid transition-[grid-template-rows,opacity] duration-(--motion-base)",
        open ? "grid-rows-[1fr] opacity-100" : "grid-rows-[0fr] opacity-0",
      )}
    >
      <div className="min-h-0 overflow-hidden">{mounted && children}</div>
    </div>
  );
}
