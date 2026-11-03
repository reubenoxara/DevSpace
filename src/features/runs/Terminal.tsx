import { forwardRef, useEffect, useImperativeHandle, useRef } from "react";
import { Terminal as XTerm } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { SearchAddon } from "@xterm/addon-search";
import "@xterm/xterm/css/xterm.css";

export type TerminalHandle = {
  write: (data: Uint8Array) => void;
  findNext: (term: string) => boolean;
  findPrevious: (term: string) => boolean;
  /** The whole buffer as plain text, for copying. */
  text: () => string;
  scrollToBottom: () => void;
  focus: () => void;
  size: () => { cols: number; rows: number } | null;
};

// Vercel dark: black background, Geist Mono, muted ANSI colours that match the tokens.
const THEME = {
  background: "#000000",
  foreground: "#ededed",
  cursor: "#ededed",
  cursorAccent: "#000000",
  selectionBackground: "#0070f366",
  black: "#1a1a1a",
  red: "#e5484d",
  green: "#00ac3a",
  yellow: "#f5a623",
  blue: "#0070f3",
  magenta: "#a855f7",
  cyan: "#06b6d4",
  white: "#a1a1a1",
  brightBlack: "#707070",
  brightRed: "#ff6369",
  brightGreen: "#3dd68c",
  brightYellow: "#ffc53d",
  brightBlue: "#3b9eff",
  brightMagenta: "#c084fc",
  brightCyan: "#22d3ee",
  brightWhite: "#ededed",
};

/**
 * The run's output. Keystrokes go to `onData` and size changes to `onResize`,
 * which the run page forwards to the running tool. `readOnly` ignores typing,
 * for runs that have ended.
 */
export const Terminal = forwardRef<
  TerminalHandle,
  {
    onData?: (data: string) => void;
    onResize?: (cols: number, rows: number) => void;
    readOnly?: boolean;
    className?: string;
  }
>(function Terminal({ onData, onResize, readOnly = false, className }, ref) {
  const container = useRef<HTMLDivElement>(null);
  const term = useRef<XTerm | null>(null);
  const search = useRef<SearchAddon | null>(null);
  const callbacks = useRef({ onData, onResize });
  callbacks.current = { onData, onResize };

  useEffect(() => {
    const el = container.current;
    if (!el) return;
    const xterm = new XTerm({
      theme: THEME,
      fontFamily: '"Geist Mono Variable", ui-monospace, "SF Mono", monospace',
      fontSize: 12,
      lineHeight: 1.35,
      scrollback: 20000,
      cursorBlink: false,
      convertEol: false,
      allowProposedApi: true,
    });
    const fit = new FitAddon();
    const searchAddon = new SearchAddon();
    xterm.loadAddon(fit);
    xterm.loadAddon(searchAddon);
    xterm.open(el);
    term.current = xterm;
    search.current = searchAddon;

    const dataSub = xterm.onData((d) => callbacks.current.onData?.(d));
    const resizeSub = xterm.onResize(({ cols, rows }) => callbacks.current.onResize?.(cols, rows));
    const observer = new ResizeObserver(() => {
      try {
        fit.fit();
      } catch {
        // Not laid out yet.
      }
    });
    observer.observe(el);
    // Fonts load asynchronously; refit once they're ready so columns are right.
    void document.fonts?.ready.then(() => fit.fit());

    return () => {
      observer.disconnect();
      dataSub.dispose();
      resizeSub.dispose();
      xterm.dispose();
      term.current = null;
    };
  }, []);

  useEffect(() => {
    if (term.current) term.current.options.disableStdin = readOnly;
  }, [readOnly]);

  useImperativeHandle(ref, () => ({
    write: (data) => term.current?.write(data),
    findNext: (q) => search.current?.findNext(q) ?? false,
    findPrevious: (q) => search.current?.findPrevious(q) ?? false,
    text: () => {
      const t = term.current;
      if (!t) return "";
      const lines: string[] = [];
      const buffer = t.buffer.active;
      for (let i = 0; i < buffer.length; i++) {
        lines.push(buffer.getLine(i)?.translateToString(true) ?? "");
      }
      return lines.join("\n").trimEnd();
    },
    scrollToBottom: () => term.current?.scrollToBottom(),
    focus: () => term.current?.focus(),
    size: () => (term.current ? { cols: term.current.cols, rows: term.current.rows } : null),
  }));

  return <div ref={container} className={className} data-testid="terminal" />;
});
