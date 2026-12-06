import { useEffect, useRef, type KeyboardEvent, type ReactNode, type RefObject } from "react";
import { Search, X } from "lucide-react";
import { cn } from "@/lib/utils";
import { matchCountLabel, searchKeyAction } from "./search";
import { SEARCH_FIELD, SEARCH_FIELD_BUTTON, SEARCH_ICON, SEARCH_KBD } from "./styles";

interface SearchFieldProps {
  value: string;
  onChange: (value: string) => void;
  /** The field's accessible name, e.g. "Search threads". */
  label: string;
  placeholder?: string;
  inputRef?: RefObject<HTMLInputElement | null>;
  /** Focuses and selects the field whenever this changes to a new non-zero value (a shortcut's request). */
  focusRequest?: number;
  autoFocus?: boolean;
  /** ↓ from the field: move focus into the results. */
  onArrowDown?: () => void;
  /** Enter and ⇧Enter, for stepping through matches. */
  onEnter?: (direction: "next" | "previous") => void;
  /** Escape on an empty field. Without it, the field blurs. */
  onLeave?: () => void;
  /** How many results match, shown quietly at the end; omit while there's nothing to count. */
  count?: number | null;
  /** The shortcut that focuses this field, hinted while it's empty. */
  shortcut?: string;
  /** The query can't be used as typed (an invalid pattern). */
  invalid?: boolean;
  /** Small buttons at the end: filter or sort menus, option toggles. */
  trailing?: ReactNode;
  className?: string;
}

/** The one search field: icon, input, match count, clear button, then whatever `trailing` adds. */
export function SearchField({
  value,
  onChange,
  label,
  placeholder = "Search",
  inputRef,
  focusRequest = 0,
  autoFocus,
  onArrowDown,
  onEnter,
  onLeave,
  count,
  shortcut,
  invalid = false,
  trailing,
  className,
}: SearchFieldProps) {
  const ownRef = useRef<HTMLInputElement>(null);
  const ref = inputRef ?? ownRef;

  useEffect(() => {
    if (focusRequest === 0) return;
    ref.current?.focus();
    ref.current?.select();
  }, [focusRequest, ref]);

  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    const action = searchKeyAction(e.key, e.shiftKey, value !== "");
    if (action === "clear") {
      // Kept from dialogs and app shortcuts: this Escape only empties the field.
      e.preventDefault();
      e.stopPropagation();
      onChange("");
    } else if (action === "leave") {
      if (onLeave) {
        e.stopPropagation();
        onLeave();
      } else e.currentTarget.blur();
    } else if (action === "results" && onArrowDown) {
      e.preventDefault();
      onArrowDown();
    } else if ((action === "next" || action === "previous") && onEnter) {
      e.preventDefault();
      onEnter(action);
    }
  };

  return (
    <div className={cn(SEARCH_FIELD, className)}>
      <Search aria-hidden className={SEARCH_ICON} />
      <input
        ref={ref}
        type="text"
        role="searchbox"
        aria-label={label}
        aria-invalid={invalid || undefined}
        placeholder={placeholder}
        value={value}
        autoFocus={autoFocus}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={onKeyDown}
        spellCheck={false}
        autoComplete="off"
        autoCorrect="off"
        autoCapitalize="off"
        className="h-full min-w-0 flex-1 bg-transparent outline-none placeholder:text-muted-foreground aria-invalid:text-status-failed"
      />
      {typeof count === "number" && (
        <span aria-live="polite" className="shrink-0 px-1 text-xs text-muted-foreground tabular-nums">
          {matchCountLabel(count)}
        </span>
      )}
      {value ? (
        <button
          type="button"
          aria-label="Clear search"
          title="Clear"
          onClick={() => {
            onChange("");
            ref.current?.focus();
          }}
          className={SEARCH_FIELD_BUTTON}
        >
          <X className="size-3.5" />
        </button>
      ) : (
        shortcut && <kbd className={SEARCH_KBD}>{shortcut}</kbd>
      )}
      {trailing}
    </div>
  );
}

interface SearchFieldButtonProps {
  label: string;
  /** Given, the button is a toggle (case, regex) and shows whether it's on. */
  pressed?: boolean;
  disabled?: boolean;
  onClick: () => void;
  children: ReactNode;
}

/** An icon button for a search field's `trailing` slot. */
export function SearchFieldButton({ label, pressed, disabled, onClick, children }: SearchFieldButtonProps) {
  return (
    <button type="button" aria-label={label} title={label} aria-pressed={pressed} disabled={disabled} onClick={onClick} className={SEARCH_FIELD_BUTTON}>
      {children}
    </button>
  );
}
