import { Children, type ReactNode } from "react";
import { LinkedText } from "./LinkedText";

/** Links file paths in the direct text children of an element. */
export function linkChildren(children: ReactNode): ReactNode {
  return Children.map(children, (child) => (typeof child === "string" ? <LinkedText text={child} /> : child));
}
