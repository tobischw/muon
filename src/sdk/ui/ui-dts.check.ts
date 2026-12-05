// Compile-time check (run by tsc) that ui.d.ts matches ui.js: the same elements, each
// implementing what its declaration promises.
import type * as Declared from "./ui.d.ts";
import type { ELEMENTS } from "./index";

type D = (typeof Declared)["ELEMENTS"];
type A = typeof ELEMENTS;

type Missing = Exclude<keyof A, keyof D> | Exclude<keyof D, keyof A>;
type Mismatched = { [K in keyof D & keyof A]: InstanceType<A[K]> extends InstanceType<D[K]> ? never : K }[keyof D & keyof A];

export const elementsMatch: [Missing] extends [never] ? true : Missing = true;
export const membersMatch: [Mismatched] extends [never] ? true : Mismatched = true;
