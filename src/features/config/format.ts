/** `644` for 0o644. */
export function formatMode(mode: number): string {
  return mode.toString(8).padStart(3, "0");
}
