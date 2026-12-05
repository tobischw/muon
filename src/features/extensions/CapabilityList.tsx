import type { Capability } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { capabilityMark, groupCapabilities } from "./model";

interface CapabilityListProps {
  capabilities: readonly Capability[];
  /** Capability ids an update adds or changes; marked "New" or "Changed" and listed first in their group. */
  newIds?: readonly string[];
  className?: string;
}

/** What an extension can do, grouped by risk, highest first, with the exact commands and hosts. */
export function CapabilityList({ capabilities, newIds = [], className }: CapabilityListProps) {
  const sections = groupCapabilities(capabilities, newIds);
  if (sections.length === 0) return <p className={cn("text-sm text-muted-foreground", className)}>Nothing beyond its own settings.</p>;
  return (
    <div className={cn("flex flex-col gap-4", className)}>
      {sections.map((section) => (
        <section key={section.group} aria-label={section.title} className="flex flex-col gap-1.5">
          <h3 className="text-sm font-semibold">{section.title}</h3>
          <ul className="flex flex-col gap-1.5">
            {section.items.map((item) => {
              const { capability, isNew } = item;
              const mark = capabilityMark(item);
              return (
                <li key={capability.id} className="flex flex-col gap-0.5 text-sm">
                  <span className="flex items-baseline gap-2">
                    <span className={cn(isNew ? "font-medium text-foreground" : "text-muted-foreground")}>{capability.text}</span>
                    {mark && <span className="shrink-0 rounded-sm border px-1 text-[11px] leading-4 font-medium">{mark}</span>}
                  </span>
                  {mark === "Changed" && (
                    <code className="selectable font-mono text-xs break-all whitespace-pre-wrap text-muted-foreground line-through">
                      {capability.previousDetail}
                    </code>
                  )}
                  {capability.detail && (
                    <code className="selectable font-mono text-xs break-all whitespace-pre-wrap text-muted-foreground">{capability.detail}</code>
                  )}
                </li>
              );
            })}
          </ul>
        </section>
      ))}
    </div>
  );
}
