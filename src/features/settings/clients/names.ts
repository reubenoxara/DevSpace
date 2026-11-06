import type { EnvVar, SourcedVar } from "@/lib/ipc";

/** Letters, digits, _ and -, starting with a letter or digit; never one of the store's own names. */
export const VALID_CLIENT = /^[A-Za-z0-9][A-Za-z0-9_-]{0,63}$/;

/** Names the store keeps for its own files and folders. */
const RESERVED = ["shared", "logins", "claude-accounts", "client"];

/** Why a client, repo or account name can't be used, or `null`. */
export function clientNameProblem(name: string): string | null {
  if (name === "") return null;
  if (RESERVED.includes(name.toLowerCase())) return `\`${name}\` is one of the store's own names.`;
  if (!VALID_CLIENT.test(name)) {
    return "Use letters, digits, _ and -, starting with a letter or digit.";
  }
  return null;
}

/** Why a Claude account name can't be used, or `null`: `default` is runs with no account. */
export function accountNameProblem(name: string): string | null {
  if (name.toLowerCase() === "default") {
    return "`default` means Claude Code's own login on this Mac.";
  }
  return clientNameProblem(name);
}

/** A client's page, or a repo's in Phase 16's flat layout (which has no client yet). */
export function clientPath(name: string) {
  return `/settings/clients/${encodeURIComponent(name)}`;
}

/** A repo's page under its client. */
export function repoPath(client: string | null | undefined, repo: string) {
  return client ? `${clientPath(client)}/${encodeURIComponent(repo)}` : clientPath(repo);
}

export const GROUP_PATH = "/settings/clients/group";

export const sameName = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();

/** "From Chill", "From Logins": where an inherited value comes from. */
export function sourceLabel(v: Pick<SourcedVar, "from" | "fromName">): string {
  switch (v.from) {
    case "client":
      return `From ${v.fromName ?? "the client"}`;
    case "logins":
      return "From Logins";
    case "shared":
      return "From the shared settings";
    case "repo":
      return "Its own";
    default:
      return "Not set";
  }
}

/** A value as the page may show it: a secret's hint, never the secret. */
export function shownValue(v: EnvVar): string {
  if (v.secret) return v.empty ? "Not set" : (v.hint ?? "set");
  return v.value ?? "";
}
