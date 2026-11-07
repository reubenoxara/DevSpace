import { describe, expect, it, vi } from "vitest";
import { act, fireEvent, screen } from "@testing-library/react";
import type { AgentView, SessionView } from "@/lib/ipc";
import { at, makeAgentSession, makeManifest, makeProject, makeSessionView } from "@/test/fixtures";
import { ipc, resetIpc } from "@/test/ipc-mock";
import { renderApp } from "@/test/render";

vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"));

/**
 * Twice the largest real session so far (2026-11-04: 6 agents, 175 model
 * calls, 325 tool calls over a long run): 12 agents, 350 calls and 650 tool
 * calls across two hours.
 */
function bigView(): SessionView {
  const base = makeSessionView();
  const seconds = 7200;
  const agents: AgentView[] = Array.from({ length: 12 }, (_, i) => {
    const from = i === 0 ? 0 : 60 + i * 400;
    const to = i === 0 ? seconds : from + 1800;
    const calls = Array.from({ length: i === 0 ? 75 : 25 }, (_, n) => {
      const s = from + ((to - from) * (n + 1)) / 26;
      return { ...base.agents[1].calls[0], at: at(s), context: 20_000 + n * 2000 };
    });
    const tools = Array.from({ length: i === 0 ? 100 : 50 }, (_, n) => {
      const s = from + ((to - from) * n) / 51;
      return {
        name: n % 7 === 0 ? "Bash" : "Read",
        summary: `src/file-${n}.ts`,
        startedAt: at(s),
        endedAt: at(s + 5),
        isError: false,
        refused: n % 40 === 0,
      };
    });
    return {
      ...base.agents[i === 0 ? 0 : 1],
      index: i,
      parent: i === 0 ? null : 0,
      depth: i === 0 ? 0 : 1,
      description: i === 0 ? null : `Helper ${i}`,
      spawnedAt: i === 0 ? null : at(from),
      lastAt: at(to),
      resultAt: i === 0 ? null : at(to),
      calls,
      tools,
    };
  });
  return {
    ...base,
    summary: makeAgentSession({ startedAt: at(0), endedAt: at(seconds), agents: 12 }),
    agents,
  };
}

describe("scrubbing a large session", () => {
  it("redraws each playhead position quickly, without moving the graph", async () => {
    resetIpc();
    ipc.listProjects.mockResolvedValue([
      makeProject({ manifest: makeManifest({ agentLogs: "logs/*.jsonl" }) }),
    ]);
    ipc.agentSession.mockResolvedValue(bigView());
    renderApp("/runs/sessions/jira-pickup/logs/big.jsonl");
    const slider = await screen.findByRole("slider", { name: "Playhead" });
    const box = () => screen.getByRole("button", { name: /^Helper 7/ }).getAttribute("style");
    const before = box();

    const times: number[] = [];
    for (let n = 1; n <= 60; n++) {
      const start = performance.now();
      act(() => {
        fireEvent.change(slider, { target: { value: String(Date.parse(at((7200 * n) / 61))) } });
      });
      times.push(performance.now() - start);
    }
    // Nothing moves while scrubbing: the layout doesn't depend on the playhead.
    expect(box()).toBe(before);
    times.sort((a, b) => a - b);
    const median = times[30];
    const worst = times[59];
    console.log(
      `scrubbing 12 agents, 350 model calls, 650 tool calls in jsdom: median ${median.toFixed(1)} ms, worst ${worst.toFixed(1)} ms per position`,
    );
    // jsdom is several times slower than the app's WebKit view; this only
    // catches a redraw that has become far too slow.
    expect(median).toBeLessThan(250);
    // Building and scrubbing the large session takes a few seconds, more with
    // every test file running beside it; the median above is the real check.
  }, 30_000);
});
