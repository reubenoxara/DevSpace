import { useState } from "react";
import { Link, useNavigate } from "react-router";
import { FileInput, RefreshCw } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { Checkbox } from "@/components/ui/checkbox";
import { EmptyState } from "@/components/ui/empty-state";
import { Page } from "@/components/ui/page";
import { Skeleton } from "@/components/ui/skeleton";
import { toast } from "@/components/ui/toast-store";
import {
  IpcError,
  type ImportChoice,
  type ImportKey,
  type ImportOption,
  type ImportPlan,
  type ImportTarget,
} from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { GROUP_PATH } from "./names";
import { useImportClients, useImportPlan } from "./queries";

/** A target's key in the page's state: its name, or the plain files. */
const keyOf = (t: ImportTarget) => t.name ?? "\u0000shared";

/** What an option shows: a secret's hint, never its value. */
function shown(o: ImportOption, secret: boolean) {
  if (o.empty) return "(empty)";
  if (secret) return o.hint ?? "•••• (short)";
  return o.value ?? "";
}

/** Settings › Clients › Import: from the tools' own files, once, picking where they disagree. */
export function ImportClientsPage() {
  const plan = useImportPlan();
  return (
    <Page
      title="Import clients"
      description="From the client files and shared settings your manifests list (jira-pickup's and code-review's clients and env, Workflows' .env). Each client file becomes a repo, in the client its name suggests. Those files are only read, never changed."
    >
      {plan.isPending ? (
        <Skeleton className="h-64 w-full" />
      ) : plan.error ? (
        <div className="flex flex-col items-start gap-3">
          <p className="text-sm text-error">Couldn't read the tools' files: {plan.error.message}</p>
          {plan.error.message.startsWith("Group your repos") && (
            <Button asChild size="sm">
              <Link to={GROUP_PATH}>Group into clients</Link>
            </Button>
          )}
        </div>
      ) : (
        <ImportForm key={plan.data.version} plan={plan.data} onReload={() => void plan.refetch()} />
      )}
    </Page>
  );
}

function ImportForm({ plan, onReload }: { plan: ImportPlan; onReload: () => void }) {
  const navigate = useNavigate();
  const run = useImportClients();
  const [stale, setStale] = useState(false);
  const [include, setInclude] = useState<Record<string, boolean>>(() =>
    Object.fromEntries(plan.targets.map((t) => [keyOf(t), !t.exists && !t.problem])),
  );
  const [picks, setPicks] = useState<Record<string, Record<string, string>>>({});

  if (plan.sources.length === 0) {
    return (
      <EmptyState
        icon={FileInput}
        title="Nothing to import"
        description="No manifest lists a dotenv file that exists. Client files come from the manifests' configFiles."
      />
    );
  }

  const pickOf = (t: ImportTarget, k: ImportKey) => picks[keyOf(t)]?.[k.key] ?? k.defaultPick;
  const chosen = plan.targets.filter((t) => include[keyOf(t)]);
  const unpicked = chosen.flatMap((t) =>
    t.keys.filter((k) => k.state === "conflict" && !pickOf(t, k)).map((k) => `${k.key}`),
  );

  const submit = () => {
    const choices: ImportChoice[] = chosen.map((t) => ({
      name: t.name,
      picks: Object.fromEntries(
        t.keys.flatMap((k) => {
          const p = k.state === "conflict" ? pickOf(t, k) : null;
          return p ? [[k.key, p]] : [];
        }),
      ),
    }));
    run.mutate(
      { version: plan.version, choices },
      {
        onSuccess: (r) => {
          const parts = [
            r.created.length > 0 && `added ${r.created.join(", ")}`,
            r.clients.length > 0 &&
              `made ${r.clients.length === 1 ? "the client" : "the clients"} ${r.clients.join(", ")}`,
            r.updated.length > 0 && `updated ${r.updated.join(", ")}`,
            r.logins && "saved your logins",
          ].filter(Boolean);
          toast("Imported", {
            description: parts.length > 0 ? `DevSpace ${parts.join("; ")}.` : "Nothing changed.",
            variant: "success",
          });
          navigate("/settings");
        },
        onError: (err) => {
          if (err instanceof IpcError && err.error.kind === "conflict") setStale(true);
          else toast("Couldn't import", { description: err.message, variant: "error" });
        },
      },
    );
  };

  return (
    <div className="flex flex-col gap-6">
      {stale && (
        <div
          role="alert"
          className="flex items-center gap-3 rounded-sm border border-error/40 bg-error/5 px-3 py-2 text-sm text-error"
        >
          <span className="flex-1">
            A file changed since this was read, so nothing was imported. Read them again and check
            your picks.
          </span>
          <Button size="sm" onClick={onReload}>
            <RefreshCw strokeWidth={1.5} />
            Read again
          </Button>
        </div>
      )}

      <details className="rounded-md border border-border bg-bg-subtle px-4 py-3 text-sm">
        <summary className="cursor-pointer text-fg-muted">
          Reads {plan.sources.length} {plan.sources.length === 1 ? "file" : "files"}
        </summary>
        <ul className="mt-2 flex flex-col gap-1">
          {plan.sources.map((s) => (
            <li key={s.id} className="flex gap-3 font-mono text-xs">
              <span className="min-w-0 flex-1 truncate text-fg-muted" title={s.label}>
                {s.label}
              </span>
              <span className="text-fg-subtle">{s.client ?? "logins"}</span>
            </li>
          ))}
        </ul>
      </details>

      {plan.targets.map((t) => (
        <TargetCard
          key={keyOf(t)}
          target={t}
          included={!!include[keyOf(t)]}
          onInclude={(on) => setInclude((prev) => ({ ...prev, [keyOf(t)]: on }))}
          pickOf={(k) => pickOf(t, k)}
          onPick={(k, id) =>
            setPicks((prev) => ({ ...prev, [keyOf(t)]: { ...prev[keyOf(t)], [k]: id } }))
          }
        />
      ))}

      <div className="sticky bottom-0 flex h-14 items-center justify-between gap-4 border-t border-border bg-bg py-3">
        <span className={cn("text-xs", unpicked.length > 0 ? "text-warning" : "text-fg-subtle")}>
          {chosen.length === 0
            ? "Tick what to import."
            : unpicked.length > 0
              ? `Pick a value for ${unpicked.length} ${unpicked.length === 1 ? "setting" : "settings"} where the files disagree.`
              : `Imports ${chosen.length} of ${plan.targets.length}. Repos already in DevSpace are only changed when ticked.`}
        </span>
        <Button
          variant="primary"
          disabled={chosen.length === 0 || unpicked.length > 0 || run.isPending || stale}
          onClick={submit}
        >
          Import
        </Button>
      </div>
    </div>
  );
}

function TargetCard({
  target: t,
  included,
  onInclude,
  pickOf,
  onPick,
}: {
  target: ImportTarget;
  included: boolean;
  onInclude: (on: boolean) => void;
  pickOf: (k: ImportKey) => string | null | undefined;
  onPick: (key: string, id: string) => void;
}) {
  const title = t.name ?? "Your logins";
  const conflicts = t.keys.filter((k) => k.state === "conflict");
  const added = t.keys.filter((k) => k.state === "new");
  const same = t.keys.filter((k) => k.state === "same");
  const checkboxId = `import-${keyOf(t)}`;
  return (
    <Card role="region" aria-label={title} className={cn(!included && "opacity-70")}>
      <CardHeader className="flex flex-row items-center gap-3">
        <Checkbox
          id={checkboxId}
          checked={included}
          disabled={!!t.problem}
          onCheckedChange={(v) => onInclude(v === true)}
          aria-label={`Import ${title}`}
        />
        <CardTitle className={cn(t.name && "font-mono")}>
          <label htmlFor={checkboxId}>{title}</label>
        </CardTitle>
        {t.client && (
          <span className="text-xs text-fg-muted">
            in <span className="font-mono text-fg">{t.client}</span>
          </span>
        )}
        {t.newClient && <Badge variant="accent">New client</Badge>}
        {t.exists && <Badge variant="warning">Already in DevSpace</Badge>}
        {t.spellings.length > 1 && (
          <span className="text-xs text-fg-subtle">Spelled {t.spellings.join(", ")}</span>
        )}
        <span className="ml-auto text-xs text-fg-muted">
          {added.length} new · {same.length} the same · {conflicts.length} differ
        </span>
      </CardHeader>
      <CardContent className="flex flex-col gap-4">
        {t.problem && <p className="text-sm text-error">{t.problem}</p>}
        {t.exists && !included && (
          <p className="text-xs text-fg-muted">
            Left as it is in DevSpace. Tick it to add what it's missing and choose where the files
            disagree with it.
          </p>
        )}
        {conflicts.map((k) => (
          <fieldset key={k.key} className="flex flex-col gap-1.5" disabled={!included}>
            <legend className="mb-1 font-mono text-xs text-fg">
              {k.key}
              <span className="ml-2 font-sans text-fg-subtle">differs, pick one</span>
            </legend>
            {k.options.map((o) => {
              const id = `${keyOf(t)}-${k.key}-${o.id}`;
              const value = shown(o, k.secret);
              return (
                <label
                  key={o.id}
                  htmlFor={id}
                  className="flex cursor-pointer items-start gap-3 rounded-sm border border-border px-3 py-2 hover:bg-bg-hover has-checked:border-border-strong"
                >
                  <input
                    id={id}
                    type="radio"
                    name={`${keyOf(t)}-${k.key}`}
                    checked={pickOf(k) === o.id}
                    onChange={() => onPick(k.key, o.id)}
                    aria-label={`${k.key}: ${value} from ${o.from.join(", ")}`}
                    className="mt-0.5 accent-accent"
                  />
                  <span className="flex min-w-0 flex-col gap-0.5">
                    <span className="truncate font-mono text-xs text-fg">{value}</span>
                    <span className="truncate font-mono text-xs text-fg-subtle">
                      {o.from.join(" · ")}
                    </span>
                  </span>
                </label>
              );
            })}
          </fieldset>
        ))}
        {added.length > 0 && (
          <div className="flex flex-col gap-1">
            <span className="text-xs text-fg-muted">Added</span>
            <ul className="flex flex-col gap-0.5">
              {added.map((k) => {
                const o = k.options[0];
                return (
                  <li key={k.key} className="flex gap-3 font-mono text-xs">
                    <span className="w-48 shrink-0 text-fg">{k.key}</span>
                    <span className="min-w-0 flex-1 truncate text-fg-muted">
                      {o ? shown(o, k.secret) : ""}
                    </span>
                    <span className="max-w-72 truncate text-fg-subtle" title={o?.from.join(", ")}>
                      {o?.from.length === 1 ? o.from[0] : `${o?.from.length ?? 0} files`}
                    </span>
                  </li>
                );
              })}
            </ul>
          </div>
        )}
        {same.length > 0 && (
          <p className="text-xs text-fg-subtle">
            Already the same in DevSpace: {same.map((k) => k.key).join(", ")}
          </p>
        )}
      </CardContent>
    </Card>
  );
}
