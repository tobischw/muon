import { ArrowLeft, ArrowRight } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { linkClick } from "@site/router";
import { docsTitle } from "@site/seo";
import { markdownFor } from "./content";
import { DocsHeader } from "./DocsHeader";
import { DocsMarkdown } from "./DocsMarkdown";
import { DocsSidebar } from "./DocsSidebar";
import { DocsToc } from "./DocsToc";
import { headingsOf, titleOf } from "./markdown";
import { DOCS_BASE, neighbors, pathOf } from "./routes";

/** A page shows "On this page" once it has this many sections. */
const TOC_MIN_HEADINGS = 3;

/** The docs at /docs: sidebar, page, "On this page", and links to the pages either side. */
export function Docs({ slug }: { slug: string }) {
  const [menuOpen, setMenuOpen] = useState(false);
  const markdown = markdownFor(slug);
  const headings = useMemo(() => (markdown ? headingsOf(markdown) : []), [markdown]);
  const title = markdown ? titleOf(markdown) : "Page not found";

  useEffect(() => {
    document.title = docsTitle(slug, title);
    setMenuOpen(false);
  }, [slug, title]);

  // A deep link with a #section: scroll to it once the page has rendered.
  useEffect(() => {
    const id = decodeURIComponent(window.location.hash.slice(1));
    if (id) document.getElementById(id)?.scrollIntoView();
  }, []);

  return (
    <>
      <DocsHeader menuOpen={menuOpen} onMenu={() => setMenuOpen((open) => !open)} />
      <div className="mx-auto max-w-7xl lg:grid lg:grid-cols-[16rem_minmax(0,1fr)] xl:grid-cols-[16rem_minmax(0,1fr)_14rem]">
        <DocsSidebar slug={slug} open={menuOpen} />
        <main className="min-w-0 px-5 pt-10 pb-24 sm:px-8 lg:px-12">
          <article className="mx-auto max-w-[46rem]">
            {markdown ? <DocsMarkdown markdown={markdown} /> : <NotFound />}
            {markdown && <Pager slug={slug} />}
          </article>
        </main>
        {headings.length >= TOC_MIN_HEADINGS ? <DocsToc headings={headings} /> : <div className="max-xl:hidden" />}
      </div>
    </>
  );
}

function Pager({ slug }: { slug: string }) {
  const { previous, next } = neighbors(slug);
  return (
    <nav aria-label="Pages" className="mt-16 grid gap-3 border-t pt-8 sm:grid-cols-2">
      {previous ? (
        <a href={pathOf(previous.slug)} onClick={linkClick(pathOf(previous.slug))} className="group rounded-lg border px-4 py-3 hover:bg-accent">
          <span className="flex items-center gap-1.5 text-sm text-muted-foreground">
            <ArrowLeft className="size-3.5" strokeWidth={2} /> Previous
          </span>
          <span className="mt-1 block font-medium">{previous.title}</span>
        </a>
      ) : (
        <span className="max-sm:hidden" />
      )}
      {next && (
        <a href={pathOf(next.slug)} onClick={linkClick(pathOf(next.slug))} className="group rounded-lg border px-4 py-3 text-right hover:bg-accent">
          <span className="flex items-center justify-end gap-1.5 text-sm text-muted-foreground">
            Next <ArrowRight className="size-3.5" strokeWidth={2} />
          </span>
          <span className="mt-1 block font-medium">{next.title}</span>
        </a>
      )}
    </nav>
  );
}

function NotFound() {
  return (
    <div className="docs-prose">
      <h1>Page not found</h1>
      <p>
        There's no docs page at this address.{" "}
        <a href={DOCS_BASE} onClick={linkClick(DOCS_BASE)}>
          Start from the introduction
        </a>
        .
      </p>
    </div>
  );
}
