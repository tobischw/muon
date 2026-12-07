// What makes a non-modal dialog behave like a modal one, without what makes Radix's modal dialog
// slow: it turns pointer events off on the body as it opens and back on as it closes, hides the page
// from assistive tech and locks its scrolling, and WebKit restyles every element each time, 0.25 to
// 0.5 s each way with long transcripts loaded. DialogContent covers the page with a backdrop and
// marks itself aria-modal; these handlers keep focus inside, as a focus trap would, and leave a
// dialog alone while another is open over it.
import { useCallback, useRef, type ComponentProps } from "react";
import type { Dialog as DialogPrimitive } from "radix-ui";

type ContentProps = ComponentProps<typeof DialogPrimitive.Content>;
type Handlers = Pick<ContentProps, "ref" | "onFocusOutside" | "onInteractOutside" | "onCloseAutoFocus">;

/** DialogContent's handlers that keep it acting modal. The caller's own, in `props`, run first. */
export function useModalBehavior(props: Handlers): Handlers {
  const { ref } = props;
  const content = useRef<HTMLDivElement | null>(null);
  const trigger = useRef<HTMLElement | null>(null);
  const setContent = useCallback(
    (node: HTMLDivElement | null) => {
      content.current = node;
      // The trigger names the dialog only while it's open.
      if (node) trigger.current = node.ownerDocument.querySelector<HTMLElement>(`[aria-controls="${node.id}"]`);
      if (typeof ref === "function") ref(node);
      else if (ref) ref.current = node;
    },
    [ref],
  );

  return {
    ref: setContent,
    onFocusOutside: (event) => {
      props.onFocusOutside?.(event);
      // Focus leaving doesn't close it, as it doesn't close a modal dialog: WebKit's Tab skips
      // buttons, so from a dialog's last field it goes to a field in the page. It comes back.
      event.preventDefault();
      const left = event.detail.originalEvent.relatedTarget;
      if (content.current && isTopDialog(content.current)) refocus(content.current, left);
    },
    onInteractOutside: (event) => {
      props.onInteractOutside?.(event);
      // A click in a dialog opened over this one is outside this one too.
      if (content.current && !isTopDialog(content.current)) event.preventDefault();
    },
    onCloseAutoFocus: (event) => {
      props.onCloseAutoFocus?.(event);
      if (event.defaultPrevented) return;
      // Radix leaves focus where it is after a click outside a non-modal dialog. Here that click
      // was on the backdrop, which closes it as Esc does, so focus goes back to the trigger.
      event.preventDefault();
      trigger.current?.focus();
    },
  };
}

/** Whether `content` is the open dialog on top: each one is portalled to the end of body as it opens. */
function isTopDialog(content: HTMLElement): boolean {
  const open = content.ownerDocument.querySelectorAll('[data-slot="dialog-content"]');
  return open[open.length - 1] === content;
}

/** Puts focus back on the element in the dialog it `left`, or on the dialog if it came from elsewhere. */
function refocus(content: HTMLElement, left: EventTarget | null): void {
  if (left instanceof HTMLElement && content.contains(left)) left.focus();
  if (!content.contains(content.ownerDocument.activeElement)) content.focus();
}
