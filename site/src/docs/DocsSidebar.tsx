import { useEffect, useRef } from "react";
import { linkClick } from "@site/router";
import { DOCS } from "./nav";
import { pathOf } from "./routes";

/** The docs' sections. A column beside the page on wide screens; a full-width menu on phones. */
export function DocsSidebar({ slug, open }: { slug: string; open: boolean }) {
  const ref = useRef<HTMLElement>(null);
  // Keep the current page in view in a long sidebar, e.g. on a deep link to the last section.
  useEffect(() => {
    const nav = ref.current;
    const current = nav?.querySelector<HTMLElement>("[aria-current=page]");
    if (!nav || !current) return;
    const top = current.offsetTop;
    if (top < nav.scrollTop || top > nav.scrollTop + nav.clientHeight - 48) nav.scrollTop = top - nav.clientHeight / 3;
  }, [slug, open]);
  return (
    <nav
      ref={ref}
      id="docs-sidebar"
      aria-label="Docs"
      className={`${open ? "max-lg:block" : "max-lg:hidden"} overscroll-contain bg-background max-lg:fixed max-lg:inset-x-0 max-lg:top-14 max-lg:bottom-0 max-lg:z-20 max-lg:overflow-y-auto max-lg:px-5 max-lg:pt-6 max-lg:pb-16 sm:max-lg:px-8 lg:sticky lg:top-14 lg:h-[calc(100dvh-3.5rem)] lg:overflow-y-auto lg:border-r lg:py-10 lg:pr-6 lg:pl-8`}
    >
      {DOCS.map((group) => (
        // Labels, not headings, so every page's outline starts with its own title.
        <div key={group.title} className="mb-7">
          <p className="mb-2 text-sm font-semibold tracking-tight">{group.title}</p>
          <ul className="flex flex-col gap-px">
            {group.pages.map((page) => {
              const current = page.slug === slug;
              return (
                <li key={page.slug}>
                  <a
                    href={pathOf(page.slug)}
                    onClick={linkClick(pathOf(page.slug))}
                    aria-current={current ? "page" : undefined}
                    className={`-mx-2.5 block rounded-md px-2.5 py-1.5 text-[15px] leading-snug ${
                      current ? "bg-accent font-medium text-foreground" : "text-muted-foreground hover:text-foreground"
                    }`}
                  >
                    {page.title}
                  </a>
                </li>
              );
            })}
          </ul>
        </div>
      ))}
    </nav>
  );
}
