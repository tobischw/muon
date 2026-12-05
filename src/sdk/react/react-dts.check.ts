// Compile-time check (run by tsc) that the hand-written react.d.ts matches react.js: the same
// exports, and declared props that the real components accept. A mismatch fails the build
// with the offending names in the error.
import type * as Declared from "./react.d.ts";
import type * as Actual from "./components";

type D = typeof Declared;
type A = typeof Actual;

type PropsOf<T> = T extends (props: infer P) => unknown ? P : never;

/** Exports whose declared props let authors pass something the real component rejects. */
type Mismatched = {
  [K in keyof D & keyof A]: [PropsOf<D[K]>] extends [PropsOf<A[K]>] ? never : K;
}[keyof D & keyof A];

export const exportsMatch: [Exclude<keyof A, keyof D> | Exclude<keyof D, keyof A>] extends [never] ? true : Exclude<keyof A, keyof D> | Exclude<keyof D, keyof A> = true;
export const propsMatch: [Mismatched] extends [never] ? true : Mismatched = true;
