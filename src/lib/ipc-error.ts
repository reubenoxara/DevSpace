import type { AppError } from "./bindings";

/** Thrown by `ipc.*` when a Rust command returns an error. */
export class IpcError extends Error {
  readonly error: AppError;

  constructor(error: AppError) {
    super(error.message);
    this.name = "IpcError";
    this.error = error;
  }
}
