import { Link } from "react-router";
import { FolderSearch, FolderPlus } from "lucide-react";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { Page } from "@/components/ui/page";

export function ToolsPage() {
  return (
    <Page
      title="Tools"
      description="Scripts and agents found in your workspace folders."
      actions={
        <Button asChild>
          <Link to="/settings">
            <FolderPlus strokeWidth={1.5} />
            Add workspace
          </Link>
        </Button>
      }
    >
      <EmptyState
        icon={FolderSearch}
        title="No tools yet"
        description={
          <>
            Add a workspace folder in Settings. DevSpace looks inside it for{" "}
            <code className="font-mono text-fg">devspace.json</code> manifests.
          </>
        }
        action={
          <Button asChild variant="primary">
            <Link to="/settings">Open Settings</Link>
          </Button>
        }
      />
    </Page>
  );
}
