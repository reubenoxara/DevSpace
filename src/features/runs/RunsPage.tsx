/**
 * The runs feature: the Run form (`RunForm`, params from the manifest, with the live command
 * preview), a run's page with its live terminal fed from the run log (`RunPage`, `Terminal`), and
 * run history (`RunHistory`, shared by this page and each tool's Runs tab, filters in the URL).
 */
import { useSearchParams } from "react-router";
import { QueueStrip } from "./QueueStrip";
import { Page } from "@/components/ui/page";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { AgentSessions } from "@/features/agents/AgentSessions";
import { Spend } from "@/features/agents/Spend";
import { RunHistory } from "./RunHistory";

const VIEWS = {
  runs: "Every run of every tool, newest first.",
  sessions: "Every agent session in your tools' logs, whether DevSpace started it or not.",
  spend: "What your agents cost, from their sessions' logs.",
} as const;
type View = keyof typeof VIEWS;

/**
 * Runs DevSpace started, every agent session whoever started it
 * (`?view=sessions`), and what the agents cost (`?view=spend`).
 */
export function RunsPage() {
  const [params, setParams] = useSearchParams();
  const requested = params.get("view");
  const view: View = requested === "sessions" || requested === "spend" ? requested : "runs";

  return (
    <Page title="Runs" description={VIEWS[view]}>
      <Tabs
        value={view}
        // Each view has its own filters; switching starts the other one afresh.
        onValueChange={(v) => setParams(v === "runs" ? {} : { view: v }, { replace: true })}
      >
        <TabsList>
          <TabsTrigger value="runs">Runs</TabsTrigger>
          <TabsTrigger value="sessions">Agent sessions</TabsTrigger>
          <TabsTrigger value="spend">Spend</TabsTrigger>
        </TabsList>
        <TabsContent value="runs">
          <QueueStrip />
          <RunHistory
            emptyTitle="No runs yet"
            emptyDescription="Runs started from the app, the menu bar or a schedule will show up here with their logs."
          />
        </TabsContent>
        <TabsContent value="sessions">
          <AgentSessions />
        </TabsContent>
        <TabsContent value="spend">
          <Spend />
        </TabsContent>
      </Tabs>
    </Page>
  );
}
