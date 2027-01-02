// @vitest-environment jsdom
// ABOUTME: J7's quiet run on the timeline: the line on the run card, its one announcement, and that
// ABOUTME: it moves no focus or scroll and shows nothing while Timeline is collapsed.
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { RunStatus } from "./agentActivity";
import type { PermissionState } from "./permission";
import { mockClientHeight, mockRowHeights } from "./virtualListTestUtils";

const invokeMock = vi.fn();
const listenMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
  isTauri: () => true,
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: (...args: unknown[]) => listenMock(...args),
}));

const { TimelinePanel } = await import("./TimelinePanel");

function handlerFor(eventName: string) {
  const call = [...listenMock.mock.calls].reverse().find(([name]) => name === eventName);
  return call?.[1] as ((event: { payload: unknown }) => void) | undefined;
}

function push(eventName: string, payload: unknown) {
  const handler = handlerFor(eventName);
  if (!handler) throw new Error(`No listener for ${eventName}`);
  act(() => handler({ payload }));
}

function status(quietMinutes?: number, extra: Partial<RunStatus> = {}): RunStatus {
  return {
    id: "run-1", phase: { phase: "running" }, activity: [], elapsedSecs: 306, quietMinutes,
    quietPermissionRevision: quietMinutes === undefined ? undefined : 0, ...extra,
  };
}

function asking(revision: number, pending: boolean): PermissionState {
  return {
    projectId: "project-a",
    runId: "run-1",
    revision,
    requests: pending
      ? [{ id: "r", action: "Bash", detail: "ls", why: "look", requestedAtMs: Date.now(),
          allowExactCommand: true, allowScript: false }]
      : [],
  };
}

const line = (minutes: number) =>
  `No activity for ${minutes} minutes. It may still be working, or it may be stuck. Stop it if you no longer want to wait.`;

const cardLine = () => document.querySelector(".agent-working-card__quiet span:last-child")?.textContent;
const announcement = () => screen.getByTestId("quiet-run-announcement");

async function panel(props: Parameters<typeof TimelinePanel>[0] = {}) {
  const view = render(<TimelinePanel root="/project" {...props} />);
  await waitFor(() => expect(handlerFor("emend://agent/permission")).toBeDefined());
  return view;
}

describe("timeline/TimelinePanel — a quiet run (J7)", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    listenMock.mockReset();
    listenMock.mockResolvedValue(vi.fn());
    invokeMock.mockImplementation((command: string) => {
      if (command === "permission_state") return Promise.resolve({ ...asking(0, false), runId: null });
      if (command === "load_transcript") return Promise.resolve([]);
      return Promise.resolve(undefined);
    });
  });

  it("the quiet line counts minutes, keeps Stop, and is announced once each time it appears", async () => {
    await panel();
    push("agent://activity", status());
    expect(cardLine()).toBeUndefined();
    expect(announcement()).toHaveTextContent("");
    const composer = screen.getByRole("textbox", { name: "Message" });
    composer.focus();

    push("agent://activity", status(5));
    expect(cardLine()).toBe(line(5));
    expect(screen.getByRole("heading", { name: "Agent · working, no recent activity 5:06" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Stop" })).toBeEnabled();
    expect(announcement()).toHaveTextContent(line(5));
    expect(composer).toHaveFocus();

    push("agent://activity", status(6));
    expect(cardLine()).toBe(line(6));
    expect(announcement()).toHaveTextContent(line(5));

    push("agent://activity", status());
    expect(announcement()).toHaveTextContent("");
    push("agent://activity", status(5));
    expect(announcement()).toHaveTextContent(line(5));
  });

  it("the quiet line goes on output, on a permission request and when the run ends", async () => {
    await panel();
    push("agent://activity", status(5));
    const activity = [{ verb: "Reading", detail: "a.md" }];
    push("agent://activity", status(undefined, { activity }));
    expect(cardLine()).toBeUndefined();
    expect(screen.getByRole("heading", { name: "◔ Agent working… 5:06" })).toBeTruthy();
    // A quiet push read before that output, arriving after it.
    push("agent://activity", status(5));
    expect(cardLine()).toBeUndefined();
    expect(announcement()).toHaveTextContent("");

    push("agent://activity", status(5, { activity }));
    // Before the backend's next push says so.
    push("emend://agent/permission", asking(1, true));
    expect(cardLine()).toBeUndefined();
    expect(announcement()).toHaveTextContent("");
    expect(screen.getByRole("heading", { name: "◔ Agent working…" })).toBeTruthy();
    // Answered before the backend's next push, which then arrives.
    push("emend://agent/permission", asking(2, false));
    expect(cardLine()).toBeUndefined();
    expect(announcement()).toHaveTextContent("");
    push("agent://activity", status(undefined, { activity }));

    // A quiet push read before the request, arriving while it waits.
    push("emend://agent/permission", asking(3, true));
    push("agent://activity", status(5, { activity, quietPermissionRevision: 2 }));
    expect(cardLine()).toBeUndefined();
    push("emend://agent/permission", asking(4, false));
    expect(cardLine()).toBeUndefined();
    expect(announcement()).toHaveTextContent("");
    // The same, arriving after the last answer.
    push("agent://activity", status(5, { activity, quietPermissionRevision: 2 }));
    expect(cardLine()).toBeUndefined();
    expect(announcement()).toHaveTextContent("");

    // Five new minutes after the answer.
    push("agent://activity", status(5, { activity, quietPermissionRevision: 4 }));
    expect(cardLine()).toBe(line(5));
    expect(announcement()).toHaveTextContent(line(5));

    push("agent://activity", status(undefined, { phase: { phase: "stopped", delivered: false } }));
    expect(cardLine()).toBeUndefined();
    expect(screen.queryByText(/no recent activity/)).toBeNull();
  });

  it("a queued run shows no quiet line", async () => {
    await panel();
    push("agent://activity", status(5, { phase: { phase: "queued", position: 1 } } as never));
    expect(cardLine()).toBeUndefined();
  });

  it("a collapsed Timeline shows nothing for a quiet run", async () => {
    const onPendingPermissionChange = vi.fn();
    const view = await panel({ collapsed: true, onPendingPermissionChange });
    push("agent://activity", status(5));
    expect(document.querySelector(".timeline-panel")).toHaveAttribute("hidden");
    expect(screen.queryByRole("button", { name: "Show permission request in Timeline" })).toBeNull();
    expect(onPendingPermissionChange).not.toHaveBeenCalledWith(true);
    expect(announcement()).toHaveTextContent("");

    view.rerender(<TimelinePanel root="/project" onPendingPermissionChange={onPendingPermissionChange} />);
    expect(announcement()).toHaveTextContent(line(5));
  });

  it("scrolls nothing when the line appears, and follows the tail again once it has gone", async () => {
    const heights: Record<string, number> = { "run-1": 200 };
    const restoreRows = mockRowHeights(heights);
    const restoreClient = mockClientHeight(100);
    try {
      await panel();
      push("agent://activity", status());
      const list = screen.getByTestId("virtual-list");
      fireEvent.scroll(list, { target: { scrollTop: 100 } });

      heights["run-1"] = 260;
      push("agent://activity", status(5));
      expect(list.scrollTop).toBe(100);
      heights["run-1"] = 280;
      push("agent://activity", status(6));
      expect(list.scrollTop).toBe(100);

      heights["run-1"] = 220;
      push("agent://activity", status(undefined, { activity: [{ verb: "Reading", detail: "a.md" }] }));
      heights["run-1"] = 300;
      push("agent://activity", status(undefined, { activity: [
        { verb: "Reading", detail: "a.md" }, { verb: "Reading", detail: "b.md" },
      ] }));
      expect(list.scrollTop).toBe(200);
    } finally {
      restoreClient();
      restoreRows();
    }
  });

  it("holds a submitted turn's landing still while its run is quiet, and resumes it after", async () => {
    const heights: Record<string, number> = { "run-1": 200, earlier: 300 };
    const restoreRows = mockRowHeights(heights);
    const restoreClient = mockClientHeight(400);
    try {
      await panel({
        initialCards: [{
          kind: "chat-message", id: "earlier", timestamp: new Date().toISOString(),
          author: "user", body: "Earlier message",
        }],
        runRevealRequest: { runId: "run-1", nonce: 1, landing: "submitted-turn" },
      });
      push("agent://activity", status());
      const list = screen.getByTestId("virtual-list");
      const landed = list.scrollTop;

      heights["run-1"] = 260;
      push("agent://activity", status(5));
      expect(list.scrollTop).toBe(landed);
      heights["run-1"] = 280;
      push("agent://activity", status(6));
      expect(list.scrollTop).toBe(landed);

      heights["run-1"] = 200;
      push("agent://activity", status(undefined, { activity: [{ verb: "Reading", detail: "a.md" }] }));
      expect(list.scrollTop).toBe(landed);
      heights["run-1"] = 240;
      push("agent://activity", status(undefined, { activity: [
        { verb: "Reading", detail: "a.md" }, { verb: "Reading", detail: "b.md" },
      ] }));
      expect(list.scrollTop).toBe(landed + 40);
    } finally {
      restoreClient();
      restoreRows();
    }
  });
});
