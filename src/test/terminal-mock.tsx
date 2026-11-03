// Stand-in for the xterm terminal, which jsdom can't render. In a test file:
//   vi.mock("@/features/runs/Terminal", () => import("@/test/terminal-mock"));
// Output written to it shows up as text; `typeInTerminal` sends keystrokes.
import { forwardRef, useImperativeHandle, useState } from "react";
import type { TerminalHandle } from "@/features/runs/Terminal";

let sendKeys: ((data: string) => void) | undefined;

/** Types into the open terminal, as the user would. */
export function typeInTerminal(data: string) {
  sendKeys?.(data);
}

export const Terminal = forwardRef<
  TerminalHandle,
  {
    onData?: (data: string) => void;
    onResize?: (cols: number, rows: number) => void;
    readOnly?: boolean;
  }
>(function Terminal({ onData, readOnly = false }, ref) {
  const [text, setText] = useState("");
  // Like xterm with `disableStdin`, a read-only terminal ignores typing.
  sendKeys = readOnly ? undefined : onData;
  const decoder = new TextDecoder();
  useImperativeHandle(ref, () => ({
    write: (data) => setText((t) => t + decoder.decode(data)),
    findNext: (q) => text.includes(q),
    findPrevious: (q) => text.includes(q),
    text: () => text,
    scrollToBottom: () => {},
    focus: () => {},
    size: () => ({ cols: 120, rows: 32 }),
  }));
  return (
    <pre data-testid="terminal" data-readonly={readOnly}>
      {text}
    </pre>
  );
});
