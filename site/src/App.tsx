import { Details } from "./sections/Details";
import { Download } from "./sections/Download";
import { Footer } from "./sections/Footer";
import { Hero } from "./sections/Hero";
import { Nav } from "./sections/Nav";
import { Pillars } from "./sections/Pillars";

export function App() {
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
