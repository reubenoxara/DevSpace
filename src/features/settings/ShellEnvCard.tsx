import { CircleAlert, RefreshCw } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardFooter,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { Skeleton } from "@/components/ui/skeleton";
import { useShellEnv } from "@/features/runs/queries";
import { cn } from "@/lib/utils";

/** The `PATH` runs get from the user's login shell, and why it failed if it did. */
export function ShellEnvCard() {
  const { data, isPending, refresh } = useShellEnv();
  const entries = data?.path?.split(":").filter(Boolean) ?? [];

  return (
    <Card>
      <CardHeader>
        <CardTitle>Shell environment</CardTitle>
        <CardDescription>
          Runs get the environment of your login shell, so <code className="font-mono">node</code>,{" "}
          <code className="font-mono">gh</code> and <code className="font-mono">claude</code> are
          found as they are in a terminal. It's read once when DevSpace starts and never saved.
        </CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-3">
        {isPending ? (
          <Skeleton className="h-20 w-full" />
        ) : (
          <>
            {data?.error && (
              <div
                role="alert"
                className="flex items-start gap-2 rounded-sm border border-error/40 bg-error/5 px-3 py-2 text-sm text-error"
              >
                <CircleAlert className="mt-0.5 size-4 shrink-0" strokeWidth={1.5} />
                <span>
                  {data.error} Runs use DevSpace's own environment until this works, so some
                  commands may not be found.
                </span>
              </div>
            )}
            <div className="text-xs text-fg-muted">
              <span className="font-mono text-fg">{data?.shell}</span> · PATH
            </div>
            <ol
              aria-label="PATH"
              className="flex max-h-48 flex-col overflow-y-auto rounded-sm border border-border bg-bg py-1 font-mono text-xs"
            >
              {entries.map((entry, i) => (
                <li key={`${i}-${entry}`} className="px-3 py-0.5 text-fg select-text">
                  {entry}
                </li>
              ))}
            </ol>
          </>
        )}
      </CardContent>
      <CardFooter>
        <span>Changed your shell set-up? Read it again.</span>
        <Button size="sm" onClick={() => refresh.mutate()} disabled={refresh.isPending}>
          <RefreshCw className={cn(refresh.isPending && "animate-spin")} strokeWidth={1.5} />
          Refresh
        </Button>
      </CardFooter>
    </Card>
  );
}
