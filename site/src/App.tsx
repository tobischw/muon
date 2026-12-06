import { lazy, Suspense, useEffect } from "react";
import { slugOf } from "./docs/routes";
import { usePath } from "./router";
import { Details } from "./sections/Details";
import { Download } from "./sections/Download";
import { Footer } from "./sections/Footer";
import { Hero } from "./sections/Hero";
import { Nav } from "./sections/Nav";
import { Pillars } from "./sections/Pillars";

// The docs bring markdown rendering, which the landing page doesn't need to load.
const Docs = lazy(() => import("./docs/Docs").then((module) => ({ default: module.Docs })));

/** The landing page's title, as index.html sets it; the docs set their own. */
const LANDING_TITLE = "Muon: a desktop app for working with coding agents";

export function App() {
  const slug = slugOf(usePath());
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
        <Pillars />
        <Details />
        <Download />
      </main>
      <Footer />
    </>
  );
}
