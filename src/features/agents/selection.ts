/** What the inspector shows: an agent, a role's box, an edge's handoffs, or one call. */
export type Selection =
  | { kind: "agent"; index: number }
  | { kind: "node"; key: string }
  | { kind: "edge"; key: string }
  | { kind: "call"; agent: number; n: number }
  | { kind: "tool"; agent: number; n: number };
