import { Bell } from "lucide-react";

/** A reminder this thread's agent set went off: "Reminder: Hi". */
export function ReminderFiredRow({ message }: { message: string }) {
  return (
    <div className="flex items-center gap-2.5 text-sm text-muted-foreground">
      <Bell className="size-4 shrink-0" />
      <span className="min-w-0">Reminder: {message}</span>
    </div>
  );
}
