// Monaco is large; load it only when a file or diff is first opened.
import { lazy } from "react";

export const CodeView = lazy(() => import("./CodeView"));
export const DiffView = lazy(() => import("./DiffView"));
