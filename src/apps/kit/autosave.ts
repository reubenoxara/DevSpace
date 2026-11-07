import { useCallback, useEffect, useRef, useState } from "react";
import type { AppFileSaved, AppSummary } from "@/lib/ipc";
import { useWriteAppFile, type AppFileWrite } from "./queries";

export type AutosaveStatus =
  { kind: "idle" } | { kind: "saving" } | { kind: "saved" } | { kind: "error"; message: string };

/** Saves one file at a time, each over the version the last one wrote. */
class Saver {
  pending: string | null = null;
  private busy: Promise<AppFileSaved | null> | null = null;
  private stopped = false;
  private timer: ReturnType<typeof setTimeout> | undefined;

  constructor(
    public write: (w: AppFileWrite) => Promise<AppFileSaved>,
    public path: string,
    private version: string | null,
    public onStatus: (s: AutosaveStatus) => void,
  ) {}

  later(text: string, delay: number) {
    this.pending = text;
    clearTimeout(this.timer);
    this.timer = setTimeout(() => void this.now(), delay);
  }

  async now(): Promise<AppFileSaved | null> {
    clearTimeout(this.timer);
    if (this.busy) {
      await this.busy;
      return this.now();
    }
    if (this.pending === null || this.stopped) return null;
    const text = this.pending;
    this.pending = null;
    this.onStatus({ kind: "saving" });
    this.busy = this.write({ path: this.path, text, version: this.version })
      .then((saved) => {
        this.version = saved.version;
        if (this.pending === null) this.onStatus({ kind: "saved" });
        return saved;
      })
      .catch((err: unknown) => {
        // A conflict (or any failure) stops saving until the file is opened again.
        this.stopped = true;
        this.onStatus({ kind: "error", message: err instanceof Error ? err.message : String(err) });
        return null;
      })
      .finally(() => {
        this.busy = null;
      });
    const saved = await this.busy;
    return saved && this.pending !== null ? this.now() : saved;
  }
}

/**
 * Saves a file in the App's data folder a moment after the last change
 * (`delay` ms), over the version it was read at. Saves go one at a time; a
 * pending one is made when the page closes. A conflict stops saving and says
 * so ("Changed since this was opened: open it again").
 */
export function useAutosave(
  app: Pick<AppSummary, "projectId" | "id">,
  path: string,
  version: string | null,
  delay = 500,
) {
  const write = useWriteAppFile(app).mutateAsync;
  const [status, setStatus] = useState<AutosaveStatus>({ kind: "idle" });
  const saver = useRef<Saver | null>(null);
  if (saver.current === null) saver.current = new Saver(write, path, version, setStatus);

  useEffect(() => {
    const s = saver.current;
    if (!s) return;
    s.write = write;
    s.path = path;
  }, [write, path]);

  useEffect(
    () => () => {
      // Closing the page: save what's waiting.
      const s = saver.current;
      if (s && s.pending !== null) void s.now();
    },
    [],
  );

  const save = useCallback((text: string) => saver.current?.later(text, delay), [delay]);
  /** Saves what's pending now; resolves once it's written. */
  const flush = useCallback(() => saver.current?.now() ?? Promise.resolve(null), []);

  return { save, flush, status };
}
