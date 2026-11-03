import { useState } from "react";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardFooter,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { Input, Label } from "@/components/ui/input";
import { Skeleton } from "@/components/ui/skeleton";
import { toast } from "@/components/ui/toast-store";
import { formatBytes } from "@/features/runs/format";
import { useHistorySettings, useSetRetention } from "@/features/runs/queries";
import type { HistorySettings } from "@/lib/ipc";

/** How much run history to keep, and how much there is. */
export function HistoryCard() {
  const { data, isPending, error } = useHistorySettings();

  return (
    <Card>
      <CardHeader>
        <CardTitle>Run history</CardTitle>
        <CardDescription>
          Finished runs older than this, or beyond each tool's newest runs, are deleted with their
          logs when DevSpace starts. Runs that are still going are never deleted.
        </CardDescription>
      </CardHeader>
      {isPending ? (
        <CardContent>
          <Skeleton className="h-16 w-full" />
        </CardContent>
      ) : error ? (
        <CardContent>
          <p className="text-sm text-error">Couldn't load history settings: {error.message}</p>
        </CardContent>
      ) : (
        // Remount when the saved values change, so the form starts from them.
        <RetentionForm key={JSON.stringify(data.retention)} settings={data} />
      )}
    </Card>
  );
}

function RetentionForm({ settings }: { settings: HistorySettings }) {
  const save = useSetRetention();
  const [days, setDays] = useState(String(settings.retention.keepDays));
  const [perTool, setPerTool] = useState(String(settings.retention.keepPerTool));

  const keepDays = Number(days);
  const keepPerTool = Number(perTool);
  const daysError =
    Number.isInteger(keepDays) && keepDays >= 1 && keepDays <= 3650 ? null : "1 to 3650 days";
  const perToolError =
    Number.isInteger(keepPerTool) && keepPerTool >= 10 && keepPerTool <= 10000
      ? null
      : "10 to 10,000 runs";
  const changed =
    keepDays !== settings.retention.keepDays || keepPerTool !== settings.retention.keepPerTool;
  const { runs, logBytes } = settings.stats;

  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        if (daysError || perToolError) return;
        save.mutate(
          { keepDays, keepPerTool },
          {
            onSuccess: (report) =>
              toast(
                report.runsDeleted > 0
                  ? `Saved. Deleted ${report.runsDeleted} old ${report.runsDeleted === 1 ? "run" : "runs"}.`
                  : "Saved",
                { variant: "success" },
              ),
            onError: (err) =>
              toast("Couldn't save", { description: err.message, variant: "error" }),
          },
        );
      }}
    >
      <CardContent className="flex flex-col gap-4">
        <div className="grid grid-cols-2 gap-4">
          <NumberField
            id="keep-days"
            label="Keep runs for"
            unit="days"
            value={days}
            onChange={setDays}
            error={daysError}
          />
          <NumberField
            id="keep-per-tool"
            label="Keep at most"
            unit="runs per tool"
            value={perTool}
            onChange={setPerTool}
            error={perToolError}
          />
        </div>
        <p className="text-xs text-fg-muted">
          <span className="font-mono text-fg">{runs}</span> {runs === 1 ? "run" : "runs"} ·{" "}
          <span className="font-mono text-fg">{formatBytes(logBytes ?? 0)}</span> of logs
        </p>
      </CardContent>
      <CardFooter>
        <span>Lowering these deletes older runs straight away.</span>
        <Button
          type="submit"
          size="sm"
          variant="primary"
          disabled={!changed || !!daysError || !!perToolError || save.isPending}
        >
          Save
        </Button>
      </CardFooter>
    </form>
  );
}

function NumberField({
  id,
  label,
  unit,
  value,
  onChange,
  error,
}: {
  id: string;
  label: string;
  unit: string;
  value: string;
  onChange: (value: string) => void;
  error: string | null;
}) {
  return (
    <div className="flex flex-col gap-1.5">
      <Label htmlFor={id}>{label}</Label>
      <div className="flex items-center gap-2">
        <Input
          id={id}
          inputMode="numeric"
          value={value}
          onChange={(e) => onChange(e.target.value)}
          aria-invalid={!!error}
          aria-describedby={error ? `${id}-error` : undefined}
          className="w-24 font-mono aria-invalid:border-error/60"
        />
        <span className="text-sm text-fg-muted">{unit}</span>
      </div>
      {error && (
        <p id={`${id}-error`} className="text-xs text-error">
          {error}
        </p>
      )}
    </div>
  );
}
