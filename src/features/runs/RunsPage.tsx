import { useSearchParams } from "react-router";
import { Page } from "@/components/ui/page";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { AgentSessions } from "@/features/agents/AgentSessions";
import { RunHistory } from "./RunHistory";

/** Runs DevSpace started, and every agent session, whoever started it (`?view=sessions`). */
export function RunsPage() {
  const [params, setParams] = useSearchParams();
  const view = params.get("view") === "sessions" ? "sessions" : "runs";

  return (
    <Page
      title="Runs"
      description={
        view === "runs"
          ? "Every run of every tool, newest first."
          : "Every agent session in your tools' logs, whether DevSpace started it or not."
      }
    >
      <Tabs
        value={view}
        // Each view has its own filters; switching starts the other one afresh.
        onValueChange={(v) => setParams(v === "sessions" ? { view: v } : {}, { replace: true })}
      >
        <TabsList>
          <TabsTrigger value="runs">Runs</TabsTrigger>
          <TabsTrigger value="sessions">Agent sessions</TabsTrigger>
        </TabsList>
        <TabsContent value="runs">
          <RunHistory
            emptyTitle="No runs yet"
            emptyDescription="Runs started from the app, the menu bar or a schedule will show up here with their logs."
          />
        </TabsContent>
        <TabsContent value="sessions">
          <AgentSessions />
        </TabsContent>
      </Tabs>
    </Page>
  );
}
