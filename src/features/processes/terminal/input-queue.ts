// Keystrokes on their way to a process. Each write is a separate request, and requests can finish
// out of order, so one goes at a time; what's typed meanwhile goes together in the next. Pure.

export type Send = (text: string) => Promise<void>;

/** Returns `type`, which queues text to send in order. A failed send is reported and skipped. */
export function inputQueue(send: Send, onError: (err: unknown) => void): (text: string) => void {
  let waiting = "";
  let sending = false;

  const drain = async () => {
    sending = true;
    while (waiting) {
      const text = waiting;
      waiting = "";
      try {
        await send(text);
      } catch (err) {
        onError(err);
      }
    }
    sending = false;
  };

  return (text) => {
    waiting += text;
    if (!sending) void drain();
  };
}
