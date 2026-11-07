// Stand-ins for the code review App's files: the agent's reports and PR files,
// and the App's own data. Use with `mockCodeReview()` after `resetIpc()`.
import { ipc } from "@/test/ipc-mock";
import { makeApp, makeManifest, makeParam, makeProject, makeRun, makeTool } from "@/test/fixtures";
import type { AppFileEntry, Project, Run, WaitingPull, WaitingPulls, WaitingRepo } from "@/lib/ipc";

export const DIFF = `diff --git a/web/middleware.ts b/web/middleware.ts
index 1111111..2222222 100644
--- a/web/middleware.ts
+++ b/web/middleware.ts
@@ -10,4 +10,5 @@ const A = 1;
 const B = 2;
-const C = 3;
+const C = 4;
+const D = 5;
 const E = 6;
@@ -100,2 +101,3 @@ function f() {
 return 1;
+// added
 }
diff --git a/web/new.ts b/web/new.ts
new file mode 100644
index 0000000..3333333
--- /dev/null
+++ b/web/new.ts
@@ -0,0 +1,2 @@
+export const x = 1;
+export const y = 2;
\\ No newline at end of file
diff --git a/web/gone.ts b/web/gone.ts
deleted file mode 100644
--- a/web/gone.ts
+++ /dev/null
@@ -1 +0,0 @@
-old
`;

export const NAME = "acme__site-ABC-1-pr7";
export const SHA = "0123456789abcdef0123456789abcdef01234567";
export const STATE = `state/${NAME}.0123456789ab.json`;

export const REPORT = `status: done
verdict: request-changes

**Verdict:** request-changes
**Ticket:** ABC-1 Make it better

Adds the thing. Sort the matcher before merge.

## Suggested review comments

\`web/middleware.ts:12\`
this now runs middleware on every image - can we keep the old exclusions?

\`web/new.ts:2\`
could we name this one?

## Questions for you
- Was the CDN plan dropped?
  - ask on PR: is the CDN plan still happening?

---

# Details

All the rest.
`;

export const PULL = {
  number: 7,
  url: "https://github.com/acme/site/pull/7",
  title: "Make it better",
  body: "Adds the thing.",
  author: { login: "bob" },
  baseRefName: "main",
  headRefName: "feature/ABC-1",
  headRefOid: SHA,
  comments: [],
  reviews: [],
  review_threads: [],
};

const entry = (name: string, modified = 1_762_000_000): AppFileEntry => ({
  name,
  isDir: false,
  size: 100,
  modified,
});

/** The agents project with the code-review agent's tool, as the manifest scan builds it. */
export function agentsProject(): Project {
  return makeProject({
    id: "agents",
    clients: ["Chill_Backend", "Acme_Site"],
    clientOptions: [
      { name: "Chill_Backend", group: "Chill" },
      { name: "Acme_Site", group: "Acme" },
    ],
    manifest: makeManifest({
      id: "agents",
      name: "Agents",
      agents: "*/agent.json",
      apps: "../apps/*/app.json",
      tools: [
        makeTool({
          id: "code-review",
          name: "Code review",
          command: ["/Applications/DevSpace.app/Contents/MacOS/DevSpace", "__agent", "code-review"],
          params: [
            makeParam({ name: "client", type: "client", label: "Client", required: true }),
            makeParam({ name: "target", type: "string", label: "Ticket or PR", required: true }),
            makeParam({ name: "in_notes", type: "file", label: "Discussed notes" }),
          ],
          env: [
            makeParam({ name: "DRY_RUN", type: "boolean", label: "Dry run" }),
            makeParam({ name: "FULL", type: "boolean", label: "Full review" }),
            makeParam({ name: "REVISE", type: "boolean", label: "Revise" }),
            makeParam({ name: "CLAUDE_MODEL", type: "enum", label: "Model", options: ["opus"] }),
          ],
        }),
      ],
    }),
  });
}

export function codeReviewProject(): Project {
  return makeProject({
    id: "code-review",
    manifest: makeManifest({
      id: "code-review",
      name: "Code review",
      tools: [
        makeTool({
          id: "post-review",
          name: "Create draft review",
          kind: "script",
          command: ["node", "post-review.ts", "{review}"],
          params: [makeParam({ name: "review", type: "file", label: "Review", required: true })],
          env: [makeParam({ name: "DRY_RUN", type: "boolean", label: "Dry run" })],
          confirm:
            "Creates a pending review on the PR with the comments you approved. Only you can see it until you submit it on GitHub.",
          publishes: true,
        }),
        makeTool({
          id: "submit-review",
          name: "Submit review",
          kind: "script",
          command: ["node", "submit-review.ts", "{result}", "{event}"],
          params: [
            makeParam({ name: "result", type: "file", label: "Draft review", required: true }),
            makeParam({
              name: "event",
              type: "enum",
              label: "Submit as",
              required: true,
              options: ["COMMENT", "APPROVE", "REQUEST_CHANGES"],
            }),
          ],
          confirm: "Submits your draft review on GitHub. Everyone on the PR will see it.",
          publishes: true,
        }),
      ],
    }),
  });
}

/** The draft review's result file, as post-review writes it. */
export const RESULT_PATH = `drafts/${NAME}.result.json`;

export function draftResult(overrides: Record<string, unknown> = {}): string {
  return JSON.stringify({
    repo: "acme/site",
    pr: 7,
    reviewId: 99,
    nodeId: "PRR_1",
    url: "https://github.com/acme/site/pull/7#pullrequestreview-99",
    createdAt: "2026-11-06T10:00:00Z",
    commit_id: SHA,
    body: "Two small things on the **middleware**.",
    ...overrides,
  });
}

/** A PR waiting on the user's review. */
export function waitingPull(overrides: Partial<WaitingPull> = {}): WaitingPull {
  return {
    number: 7,
    title: "Make it better",
    author: "bob",
    branch: "feature/ABC-1",
    url: "https://github.com/acme/site/pull/7",
    updatedAt: new Date(Date.now() - 2 * 3600_000).toISOString(),
    isDraft: false,
    headSha: SHA,
    reasons: ["review"],
    ticketKey: "ABC-1",
    ...overrides,
  };
}

export function waitingRepo(overrides: Partial<WaitingRepo> = {}): WaitingRepo {
  return {
    repo: "Acme_Site",
    client: "Acme",
    slug: "acme/site",
    pulls: [],
    error: null,
    ...overrides,
  };
}

export function waiting(repos: WaitingRepo[]): WaitingPulls {
  return { repos, fetchedAt: new Date(Date.now() - 3 * 60_000).toISOString() };
}

/** A run of the code-review agent on `target`. */
export function reviewRun(overrides: Partial<Run> = {}, target = "ABC-1 pr7"): Run {
  return makeRun({
    id: "run-review-1",
    projectId: "agents",
    toolId: "code-review",
    toolName: "Code review",
    status: "succeeded",
    client: "Chill_Backend",
    inputs: { params: { client: "Chill_Backend", target }, env: {} },
    argv: ["DevSpace", "__agent", "code-review"],
    endedAt: new Date().toISOString(),
    ...overrides,
  });
}

export type CodeReviewFiles = {
  /** Agent outputs by path (`reports/…`, `pulls/…`). */
  outputs?: Record<string, string>;
  /** The App's own files by path, with their version. */
  appFiles?: Record<string, { text: string; version: string }>;
  /** Runs by tool id. */
  runs?: Record<string, Run[]>;
};

/** The code review App with one report, `acme__site-ABC-1-pr7`, unless told otherwise. */
export function mockCodeReview(files: CodeReviewFiles = {}) {
  const outputs: Record<string, string> = files.outputs ?? {
    [`reports/${NAME}.md`]: REPORT,
    [`pulls/${NAME}.json`]: JSON.stringify(PULL),
    [`pulls/${NAME}.diff`]: DIFF,
    [`pulls/${NAME}.sha`]: `${SHA}\n`,
  };
  ipc.listApps.mockResolvedValue([
    makeApp({
      tools: [
        { projectId: "code-review", toolId: "post-review", name: "Create draft review" },
        { projectId: "code-review", toolId: "submit-review", name: "Submit review" },
      ],
    }),
  ]);
  ipc.listProjects.mockResolvedValue([agentsProject(), codeReviewProject()]);
  ipc.listAgentOutputs.mockImplementation(async (_p, _a, _agent, dir) =>
    Object.keys(outputs)
      .filter((path) => path.startsWith(`${dir}/`))
      .map((path) => entry(path.slice(dir.length + 1))),
  );
  ipc.readAgentOutput.mockImplementation(async (_p, _a, _agent, path) =>
    path in outputs ? { text: outputs[path], version: "o1" } : null,
  );
  const appFiles = files.appFiles ?? {};
  ipc.readAppFile.mockImplementation(async (_p, _a, path) => appFiles[path] ?? null);
  ipc.listAppFiles.mockImplementation(async (_p, _a, dir) =>
    Object.keys(appFiles)
      .filter((path) => path.startsWith(`${dir}/`))
      .map((path) => entry(path.slice(dir.length + 1))),
  );
  const runs = files.runs ?? {};
  ipc.listRuns.mockImplementation(async (filter) => runs[filter.toolId ?? ""] ?? []);
}
