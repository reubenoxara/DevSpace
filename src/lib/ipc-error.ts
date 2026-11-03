import type { AppError } from "./bindings";

/** Thrown by `ipc.*` when a Rust command returns an error. */
export class IpcError extends Error {
  readonly error: AppError;

  constructor(error: AppError) {
    // `invalidInputs` carries a message per input; the run form shows those itself.
    super(typeof error.message === "string" ? error.message : "Some inputs aren't valid.");
    this.name = "IpcError";
    this.error = error;
  }
}
