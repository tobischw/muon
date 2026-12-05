// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { ResizableSidebar } from "./ResizableSidebar";
import { useSidebarWidths } from "./sidebar-width";

const limits = { min: 180, max: 400, initial: 224 };

function renderSidebar() {
  render(
    <ResizableSidebar id="test" label="Categories" limits={limits}>
      <p>Rows</p>
    </ResizableSidebar>,
  );
  const handle = screen.getByRole("separator", { name: "Resize Categories" });
  const width = () => screen.getByRole("navigation", { name: "Categories" }).parentElement!.style.width;
  return { handle, width };
}

describe("ResizableSidebar", () => {
  beforeEach(() => useSidebarWidths.setState({ widths: {} }));
  afterEach(cleanup);

  it("starts at the initial width and moves with the arrow keys, within the limits", () => {
    const { handle, width } = renderSidebar();
    expect(width()).toBe("224px");
    fireEvent.keyDown(handle, { key: "ArrowRight" });
    expect(width()).toBe("240px");
    for (let i = 0; i < 20; i++) fireEvent.keyDown(handle, { key: "ArrowLeft" });
    expect(width()).toBe("180px");
  });

  it("resets to the initial width on a double-click", () => {
    useSidebarWidths.setState({ widths: { test: 300 } });
    const { handle, width } = renderSidebar();
    expect(width()).toBe("300px");
    fireEvent.doubleClick(handle);
    expect(width()).toBe("224px");
  });
});
