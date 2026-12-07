// @vitest-environment jsdom
// Dialogs open without restyling the page behind them (Radix's modal dialog turned pointer events
// off on the body, which made WebKit restyle every element), and still behave like modal ones: focus
// goes in and stays in, Esc and the backdrop close them, and focus goes back to the trigger.
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { afterEach, describe, expect, it } from "vitest";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle, DialogTrigger } from "./dialog";

/** A confirm like the app's: a field, Cancel and the action. `confirm` makes it ignore clicks outside. */
function Confirm({ title = "Leave muon?", confirm = false }: { title?: string; confirm?: boolean }) {
  const [open, setOpen] = useState(false);
  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger>Open {title}</DialogTrigger>
      <DialogContent onInteractOutside={confirm ? (event) => event.preventDefault() : undefined}>
        <DialogTitle>{title}</DialogTitle>
        <DialogDescription>Your threads stay.</DialogDescription>
        <input aria-label={`Reason for ${title}`} />
        <DialogFooter>
          <button type="button" onClick={() => setOpen(false)}>
            Cancel
          </button>
          <button type="button">Leave</button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

const open = (title = "Leave muon?") => act(() => fireEvent.click(screen.getByText(`Open ${title}`)));
// Radix listens for clicks outside a tick after opening, and puts focus back a tick after closing.
const tick = () => act(() => new Promise((resolve) => setTimeout(resolve, 0)));
const backdrop = () => [...document.querySelectorAll('[data-slot="dialog-overlay"]')].at(-1)!;
const press = async (element: Element) => {
  fireEvent.pointerDown(element, { button: 0 });
  fireEvent.mouseDown(element, { button: 0 });
  fireEvent.pointerUp(element, { button: 0 });
  fireEvent.mouseUp(element, { button: 0 });
  fireEvent.click(element, { button: 0 });
  await tick();
};

afterEach(cleanup);

describe("DialogContent", () => {
  it("opens without restyling the page, keeps focus in, and closes on Esc", async () => {
    render(<Confirm />);
    await open();

    const dialog = screen.getByRole("dialog", { name: "Leave muon?" });
    expect(document.body.style.pointerEvents).toBe("");
    expect(document.getElementById("root")?.getAttribute("aria-hidden") ?? null).toBeNull();
    expect(dialog.getAttribute("aria-modal")).toBe("true");
    const field = screen.getByLabelText("Reason for Leave muon?");
    expect(document.activeElement).toBe(field);

    // Focus moving to the page (WebKit's Tab skips buttons) comes back instead of closing it.
    const outside = document.body.appendChild(document.createElement("input"));
    act(() => outside.focus());
    expect(screen.queryByRole("dialog")).toBe(dialog);
    expect(document.activeElement).toBe(field);
    outside.remove();

    fireEvent.keyDown(field, { key: "Escape" });
    expect(screen.queryByRole("dialog")).toBeNull();
    await tick();
    expect(document.activeElement).toBe(screen.getByText("Open Leave muon?"));
  });

  it("closes on a click on the backdrop, and focus goes back to the trigger", async () => {
    render(<Confirm />);
    await open();
    await tick();

    await press(backdrop());
    expect(screen.queryByRole("dialog")).toBeNull();
    await tick();
    expect(document.activeElement).toBe(screen.getByText("Open Leave muon?"));
  });

  it("stays open on a backdrop click when it ignores clicks outside, as a confirm can", async () => {
    render(<Confirm confirm />);
    await open();
    await tick();

    await press(backdrop());
    expect(screen.queryByRole("dialog")).not.toBeNull();
  });

  it("leaves a dialog alone while another is open over it", async () => {
    render(
      <>
        <Confirm title="Share muon" />
        <Confirm title="Allow the extension?" />
      </>,
    );
    await open("Share muon");
    await open("Allow the extension?");
    await tick();
    const top = screen.getByLabelText("Reason for Allow the extension?");
    expect(document.activeElement).toBe(top);

    // Clicking in the dialog on top is a click outside the one below; neither closes.
    await press(screen.getAllByText("Leave").at(-1)!);
    expect(screen.getAllByRole("dialog")).toHaveLength(2);

    // Focus that wanders into the one below goes back to the one on top.
    act(() => screen.getByLabelText("Reason for Share muon").focus());
    expect(document.activeElement).toBe(top);
  });
});
