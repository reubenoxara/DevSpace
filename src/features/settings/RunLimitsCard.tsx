import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Input, Label } from "@/components/ui/input";
import { ipc, type RunLimits } from "@/lib/ipc";

/** How many agent runs go at once, overall and per Claude account. */
export function RunLimitsCard() {
  const client = useQueryClient();
  const queue = useQuery({ queryKey: ["runQueue"], queryFn: ipc.runQueue });
  const [draft, setDraft] = useState<RunLimits | null>(null);
  const [error, setError] = useState<string | null>(null);
  const saved = queue.data?.limits;
  if (!saved) return null;
  const current = draft ?? saved;
  const changed = current.agents !== saved.agents || current.perAccount !== saved.perAccount;
  const number = (v: string) => Math.max(0, Math.min(50, Number.parseInt(v || "0", 10) || 0));
  return (
    <Card role="region" aria-label="Agent runs at once">
      <CardHeader>
        <CardTitle>Agent runs at once</CardTitle>
        <CardDescription>
          Agent runs past these wait, queued, and start in order. Scripts never wait. 0 means no
          limit.
        </CardDescription>
      </CardHeader>
      <CardContent className="flex items-end gap-4">
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="limit-agents">In all</Label>
          <Input
            id="limit-agents"
            type="number"
            min={0}
            max={50}
            className="w-24 font-mono"
            value={current.agents}
            onChange={(e) => setDraft({ ...current, agents: number(e.target.value) })}
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="limit-account">Per Claude account</Label>
          <Input
            id="limit-account"
            type="number"
            min={0}
            max={50}
            className="w-24 font-mono"
            value={current.perAccount}
            onChange={(e) => setDraft({ ...current, perAccount: number(e.target.value) })}
          />
        </div>
        <Button
          disabled={!changed}
          onClick={() =>
            void ipc
              .setRunLimits(current)
              .then(() => client.invalidateQueries({ queryKey: ["runQueue"] }))
              .catch((e: unknown) => setError(e instanceof Error ? e.message : String(e)))
          }
        >
          Save limits
        </Button>
        {error && <p className="text-sm text-error">{error}</p>}
      </CardContent>
    </Card>
  );
}
