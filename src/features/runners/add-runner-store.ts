// Whether "Add a runner" is open. Settings → Computers and ⌘K open it; App shows it.
import { create } from "zustand";

export const useAddRunner = create<{ open: boolean }>(() => ({ open: false }));

export function openAddRunner(): void {
  useAddRunner.setState({ open: true });
}

export function closeAddRunner(): void {
  useAddRunner.setState({ open: false });
}
