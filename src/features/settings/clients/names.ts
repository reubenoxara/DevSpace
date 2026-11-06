import { SHARED } from "./queries";

/** Letters, digits, _ and -, starting with a letter or digit; never `shared`. */
export const VALID_CLIENT = /^[A-Za-z0-9][A-Za-z0-9_-]{0,63}$/;

export function clientNameProblem(name: string): string | null {
  if (name === "") return null;
  if (name.toLowerCase() === SHARED) return "`shared` is the shared settings' name.";
  if (!VALID_CLIENT.test(name)) {
    return "Use letters, digits, _ and -, starting with a letter or digit.";
  }
  return null;
}

export function clientPath(name: string) {
  return `/settings/clients/${encodeURIComponent(name)}`;
}
