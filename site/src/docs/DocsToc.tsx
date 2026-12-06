import type { Heading } from "./markdown";
import { useActiveHeading } from "./use-active-heading";

/** "On this page": the page's sections, with the one being read marked. Wide screens only. */
export function DocsToc({ headings }: { headings: Heading[] }) {
  const active = useActiveHeading(headings.map((heading) => heading.id));
  return (
    <nav aria-label="On this page" className="sticky top-14 h-[calc(100dvh-3.5rem)] overflow-y-auto py-10 pr-8 max-xl:hidden">
      <h2 className="mb-3 text-sm font-semibold tracking-tight">On this page</h2>
      <ul className="flex flex-col gap-2 text-sm">
        {headings.map((heading) => (
          <li key={heading.id} className={heading.level === 3 ? "pl-3" : undefined}>
            <a
              href={`#${heading.id}`}
              className={`block leading-snug ${heading.id === active ? "text-foreground" : "text-muted-foreground hover:text-foreground"}`}
            >
              {heading.text}
            </a>
          </li>
        ))}
      </ul>
    </nav>
  );
}
