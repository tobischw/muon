import { lazy, Suspense, useEffect } from "react";
import { slugOf } from "./docs/routes";
import { usePath } from "./router";
import { Details } from "./sections/Details";
import { Download } from "./sections/Download";
import { Footer } from "./sections/Footer";
import { Hero } from "./sections/Hero";
import { Nav } from "./sections/Nav";
import { NoEditor } from "./sections/NoEditor";
import { Pillars } from "./sections/Pillars";
import { LANDING_TITLE } from "./seo";

// The docs bring markdown rendering, which the landing page doesn't need to load.
const Docs = lazy(() => import("./docs/Docs").then((module) => ({ default: module.Docs })));

export function App() {
  const slug = slugOf(usePath());
  // The static HTML has the right title; this restores it on the way back from the docs.
  useEffect(() => {
    if (slug === null) document.title = LANDING_TITLE;
  }, [slug]);
  if (slug !== null) {
    return (
      <Suspense fallback={null}>
        <Docs slug={slug} />
      </Suspense>
    );
  }
  return (
    <>
      <Nav />
      <main>
        <Hero />
        <NoEditor />
        <Pillars />
        <Details />
        <Download />
      </main>
      <Footer />
    </>
  );
}
