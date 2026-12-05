import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

interface TabButtonProps {
  label: string;
  title?: string;
  onClick: () => void;
  className: string;
  children: ReactNode;
}

/**
 * A tab's trailing ✕ or pin, shared by dock and top-level tabs. -ml-1 tucks its padding
 * under the row's gap, so the glyph sits 8px from what precedes it.
 */
export function TabButton({ label, title, onClick, className, children }: TabButtonProps) {
  return (
    <button
      type="button"
      aria-label={label}
      title={title}
      onClick={(e) => {
        // The tab itself would activate on the click.
        e.stopPropagation();
        onClick();
      }}
      className={cn("-ml-1 grid size-5 shrink-0 place-items-center rounded", className)}
    >
      {children}
    </button>
  );
}
