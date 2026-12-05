import { describe, expect, it, vi } from "vitest";
import { glideStep, ScrollGlide } from "./scroll-glide";

describe("glideStep", () => {
  it("moves part of the way toward the target each frame", () => {
    const next = glideStep(0, 200, 16);
    expect(next).toBeGreaterThan(0);
    expect(next).toBeLessThan(200);
  });

  it("covers most of the gap within a quarter second", () => {
    let top = 0;
    for (let t = 0; t < 240; t += 16) top = glideStep(top, 400, 16);
    expect(top).toBeGreaterThan(380);
  });

  it("arrives exactly instead of creeping by sub-pixel steps", () => {
    let top = 0;
    let frames = 0;
    while (top !== 300 && frames < 200) {
      top = Math.round(glideStep(top, 300, 16));
      frames++;
    }
    expect(top).toBe(300);
    expect(frames).toBeLessThan(60);
  });

  it("stays put at the target", () => {
    expect(glideStep(120, 120, 16)).toBe(120);
  });

  it("glides upward when the target is above", () => {
    expect(glideStep(300, 100, 16)).toBeLessThan(300);
  });
});

describe("ScrollGlide", () => {
  it("does not schedule a frame when already at the bottom", () => {
    const raf = vi.fn(() => 1);
    vi.stubGlobal("requestAnimationFrame", raf);
    const el = { scrollHeight: 800, clientHeight: 400, scrollTop: 400 } as HTMLElement;
    const glide = new ScrollGlide(el);
    glide.start();
    expect(glide.running).toBe(false);
    expect(raf).not.toHaveBeenCalled();
    vi.unstubAllGlobals();
  });
});
