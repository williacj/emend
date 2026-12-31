// @vitest-environment jsdom
// ABOUTME: #300 — when an "Address with AI" run completes normally, the backend has cleared the
// ABOUTME: run's pending mark, so TimelinePanel re-reads the threads it still shows as held. The
// ABOUTME: backend half lives in `src-tauri/tests/address_run_completion.rs`.
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { thread } from "../comments/threadFixture";
import type { CommentThread } from "../comments/types";
import type { RunStatus } from "./agentActivity";
import { createCommentCard } from "./types";

const loadCommentThreadsMock = vi.fn();
const resolveCommentMock = vi.fn();
const invokeMock = vi.fn();
const listenMock = vi.fn();
vi.mock("../comments/ipc", () => ({
  loadCommentThreads: (...args: unknown[]) => loadCommentThreadsMock(...args),
  resolveComment: (...args: unknown[]) => resolveCommentMock(...args),
}));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
  isTauri: () => true,
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: (...args: unknown[]) => listenMock(...args),
}));

const { TimelinePanel } = await import("./TimelinePanel");

function push(phase: RunStatus["phase"]) {
  const calls = listenMock.mock.calls;
  const handler = calls[calls.length - 1][1] as (event: { payload: RunStatus }) => void;
  act(() => handler({ payload: { id: "run-1", phase, activity: [], elapsedSecs: 0 } }));
}

const held = thread("a", { pending_run: "run-1", pending_run_started: true });
const released = thread("a");
const resolved = thread("a", { resolved: true });

/** Holds the first re-read open, to answer as things stood before a Resolve; every later read sees
 * the Resolve, as the backend's would. Returns the call that delivers the older answer. */
function holdFirstReread() {
  let finish!: (threads: CommentThread[]) => void;
  loadCommentThreadsMock
    .mockReturnValueOnce(new Promise<CommentThread[]>((resolve) => { finish = resolve; }))
    .mockResolvedValue([resolved]);
  return () => act(async () => { finish([released]); });
}

describe("timeline/TimelinePanel — a completed address run (#300)", () => {
  beforeEach(() => {
    loadCommentThreadsMock.mockReset();
    loadCommentThreadsMock.mockResolvedValue([released]);
    resolveCommentMock.mockReset();
    resolveCommentMock.mockResolvedValue([resolved]);
    invokeMock.mockReset();
    invokeMock.mockResolvedValue([]);
    listenMock.mockReset();
    listenMock.mockResolvedValue(() => {});
  });

  async function expectReread(phase: "completed" | "recovered") {
    const onCommentThreadsChange = vi.fn();
    render(
      <TimelinePanel
        commentThreads={[held]}
        commentPath="doc.md"
        root="/project"
        onCommentThreadsChange={onCommentThreadsChange}
      />,
    );

    push({ phase, reply: null });

    await waitFor(() => expect(onCommentThreadsChange).toHaveBeenCalledWith([released]));
    expect(loadCommentThreadsMock).toHaveBeenCalledWith("/project", "doc.md");
  }

  it("a completed run re-reads the threads it held, so they can be addressed again (#300)", async () => {
    await expectReread("completed");
  });

  it("a recovered run re-reads the threads it held too (#300)", async () => {
    await expectReread("recovered");
  });

  it("a completed run re-reads an inactive document without replacing the active threads (#300)", async () => {
    const card = createCommentCard("/project", "background.md", held, { id: "card-a" });
    const onCommentThreadsChange = vi.fn();
    render(
      <TimelinePanel
        initialCards={[card]}
        commentThreads={[thread("active")]}
        commentPath="active.md"
        root="/project"
        onCommentThreadsChange={onCommentThreadsChange}
      />,
    );
    await screen.findByText(/Addressing with AI/);

    push({ phase: "completed", reply: null });

    await waitFor(() => expect(screen.queryByText(/Addressing with AI/)).toBeNull());
    expect(loadCommentThreadsMock).toHaveBeenCalledWith("/project", "background.md");
    expect(onCommentThreadsChange).not.toHaveBeenCalled();
  });

  it("re-reads again when a late admission response restores the released mark (#300)", async () => {
    const onCommentThreadsChange = vi.fn();
    const panel = (threads: CommentThread[]) => (
      <TimelinePanel
        commentThreads={threads}
        commentPath="doc.md"
        root="/project"
        onCommentThreadsChange={onCommentThreadsChange}
      />
    );
    const { rerender } = render(panel([held]));
    push({ phase: "completed", reply: null });
    await waitFor(() => expect(onCommentThreadsChange).toHaveBeenCalledTimes(1));
    // Lets the finished re-read release its in-flight guard.
    await act(async () => {});

    rerender(panel([{ ...held }]));

    await waitFor(() => expect(loadCommentThreadsMock).toHaveBeenCalledTimes(2));
  });

  async function resolveDuringReread() {
    push({ phase: "completed", reply: null });
    await waitFor(() => expect(loadCommentThreadsMock).toHaveBeenCalledTimes(1));
    fireEvent.click(screen.getByRole("button", { name: "Resolve" }));
    await screen.findByText("Resolved");
  }

  it("keeps a Resolve made while the completion re-read is in flight (#300)", async () => {
    const deliverOlderAnswer = holdFirstReread();
    const onCommentThreadsChange = vi.fn();
    render(
      <TimelinePanel
        commentThreads={[held]}
        commentPath="doc.md"
        root="/project"
        onCommentThreadsChange={onCommentThreadsChange}
      />,
    );
    await resolveDuringReread();

    await deliverOlderAnswer();

    expect(screen.queryByText("Resolved")).not.toBeNull();
    expect(onCommentThreadsChange).not.toHaveBeenCalledWith([released]);
  });

  it("keeps a newer list from the owner while the completion re-read is in flight (#300)", async () => {
    const deliverOlderAnswer = holdFirstReread();
    const panel = (threads: CommentThread[]) => (
      <TimelinePanel commentThreads={threads} commentPath="doc.md" root="/project" />
    );
    const { rerender } = render(panel([held]));
    push({ phase: "completed", reply: null });
    await waitFor(() => expect(loadCommentThreadsMock).toHaveBeenCalledTimes(1));
    rerender(panel([resolved]));
    await screen.findByText("Resolved");

    await deliverOlderAnswer();

    expect(screen.queryByText("Resolved")).not.toBeNull();
  });

  it("keeps a Resolve made on an inactive document's card during the completion re-read (#300)", async () => {
    const deliverOlderAnswer = holdFirstReread();
    const card = createCommentCard("/project", "background.md", held, { id: "card-a" });
    render(
      <TimelinePanel initialCards={[card]} commentThreads={[]} commentPath="active.md" root="/project" />,
    );
    await resolveDuringReread();

    await deliverOlderAnswer();

    expect(screen.queryByText("Resolved")).not.toBeNull();
  });
});
