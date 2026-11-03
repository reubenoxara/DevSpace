// The only place the frontend talks to Rust. Wraps the generated bindings so
// callers get plain promises that throw `IpcError` on failure (which is what
// TanStack Query expects). Mock this module in tests.
import { commands, type AppError } from "./bindings";

export class IpcError extends Error {
  readonly error: AppError;

  constructor(error: AppError) {
    super(error.message);
    this.name = "IpcError";
    this.error = error;
  }
}

type CommandResult<T> = { status: "ok"; data: T } | { status: "error"; error: AppError };

async function unwrap<T>(result: Promise<CommandResult<T>>): Promise<T> {
  const r = await result;
  if (r.status === "error") throw new IpcError(r.error);
  return r.data;
}

export const ipc = {
  appInfo: () => unwrap(commands.appInfo()),
};

export type { AppError, AppInfo } from "./bindings";
