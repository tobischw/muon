// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { SearchField } from "./SearchField";

function Field(props: { onArrowDown?: () => void; onLeave?: () => void; count?: number }) {
  const [value, setValue] = useState("dev");
  return <SearchField value={value} onChange={setValue} label="Search things" {...props} />;
}

describe("SearchField", () => {
  afterEach(cleanup);

  it("clears on the first Escape and leaves on the next", () => {
    const onLeave = vi.fn();
    render(<Field onLeave={onLeave} />);
    const input = screen.getByRole("searchbox", { name: "Search things" }) as HTMLInputElement;
    fireEvent.keyDown(input, { key: "Escape" });
    expect(input.value).toBe("");
    expect(onLeave).not.toHaveBeenCalled();
    fireEvent.keyDown(input, { key: "Escape" });
    expect(onLeave).toHaveBeenCalledOnce();
  });

  it("clears from its button, moves into results on ↓, and shows the count", () => {
    const onArrowDown = vi.fn();
    render(<Field onArrowDown={onArrowDown} count={0} />);
    const input = screen.getByRole("searchbox") as HTMLInputElement;
    expect(screen.getByText("No matches")).toBeTruthy();
    fireEvent.keyDown(input, { key: "ArrowDown" });
    expect(onArrowDown).toHaveBeenCalledOnce();
    fireEvent.click(screen.getByRole("button", { name: "Clear search" }));
    expect(input.value).toBe("");
    expect(screen.queryByRole("button", { name: "Clear search" })).toBeNull();
  });
});
