// @vitest-environment jsdom
// ABOUTME: J7's [Retry from here] at the panel boundary: what each kind of interrupted run (comment,
// ABOUTME: chat, Address all) sends again, when the control is offered, and when it goes.
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import type { CommentThread } from "../comments";
import { linkedChange, thread } from "../comments/threadFixture";
import type { RunStatus } from "./agentActivity";
import type { OpenDocumentsSnapshot } from "./referenceData";
import type { AgentWorkingCard, QuotedExcerpt, TimelineCard } from "./types";
import { mockClientHeight } from "./virtualListTestUtils";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
  isTauri: () => true,
}));
const activityHandlers: ((event: { payload: RunStatus }) => void)[] = [];
vi.mock("@tauri-apps/api/event", () => ({
  listen: (name: string, handler: (event: { payload: RunStatus }) => void) => {
    if (name === "agent://activity") activityHandlers.push(handler);
    return Promise.resolve(() => {});
  },
}));

const { TimelinePanel } = await import("./TimelinePanel");

const RETRY = "Retry from here";

/** The sidecar and the run queue, as far as these journeys read them. */
let threads: CommentThread[];
let history: TimelineCard[];
let runCount: number;
/** Ids of the batch run admissions asked for, so a test can end the run it started. */
let admittedRunIds: string[];
let linkedByRun: string[];

const calls = (command: string) =>
  invokeMock.mock.calls.filter(([name]) => name === command).map(([, args]) => args);

const updateThread = (id: string, change: (current: CommentThread) => Partial<CommentThread>) => {
  threads = threads.map((item) => (item.id === id ? { ...item, ...change(item) } : item));
};

function backend() {
  invokeMock.mockImplementation((command: string, args: Record<string, never>) => {
    const input = args as unknown as Record<string, unknown>;
    if (command === "load_transcript") return Promise.resolve(history);
    if (command === "load_comment_threads") return Promise.resolve(threads);
    if (command === "load_run_linked_comments") return Promise.resolve(linkedByRun);
    if (command === "start_run") {
      runCount += 1;
      return Promise.resolve({ id: `run-${runCount}`, queuedPosition: null });
    }
    if (command === "reply_comment") {
      updateThread(input.threadId as string, (current) => ({
        replies: [...current.replies, {
          id: `reply-${current.replies.length}`, parent_id: current.id, author: input.author as string,
          body: input.body as string, defense: false, published: false, edited_at: null, withdrawn_at: null,
        }],
      }));
      return Promise.resolve(threads);
    }
    if (command === "conclude_address_run") {
      updateThread(input.threadId as string, () => ({ pending_run: null, pending_runs: [] }));
      return Promise.resolve(threads);
    }
    if (command === "start_address_run") {
      runCount += 1;
      const id = (input.runId as string | undefined) ?? `run-${runCount}`;
      admittedRunIds.push(id);
      const ids = input.threadIds as string[];
      for (const threadId of ids) {
        updateThread(threadId, (current) => ({
          pending_run: id, targeting_run_ids: [...current.targeting_run_ids, id],
        }));
      }
      return Promise.resolve({
        run: { id, queuedPosition: null },
        threads,
        progress: { addressed: ids, skipped: [], untouched: [], interrupted: null },
      });
    }
    return Promise.resolve(undefined);
  });
}

function push(id: string, phase: RunStatus["phase"]) {
  act(() => activityHandlers[activityHandlers.length - 1]({
    payload: { id, phase, activity: [], elapsedSecs: 1 },
  }));
}

const failed: RunStatus["phase"] = { phase: "failed", message: "the CLI exited" };

const runCards = () => [...document.querySelectorAll<HTMLElement>('[data-card-kind="agent-working"]')];
const retryButtons = () => screen.queryAllByRole("button", { name: RETRY });

function send(text: string) {
  const input = screen.getByRole("textbox", { name: "Message" });
  fireEvent.change(input, { target: { value: text } });
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
}

function panel(props: Partial<Parameters<typeof TimelinePanel>[0]> = {}) {
  return (
    <TimelinePanel root="/project" commentPath="doc.md" commentThreads={threads} author="alice"
      commentNow={() => 42} itemHeight={1} {...props} />
  );
}

/** A failed run card as the transcript holds it after a reopen. */
function failedCard(runId: string, extra: Partial<AgentWorkingCard> = {}): AgentWorkingCard {
  return {
    id: runId, runId, kind: "agent-working", timestamp: "2027-01-01T00:00:00Z",
    phase: { phase: "failed", message: "the CLI exited" }, activity: [], elapsedSecs: 1, ...extra,
  };
}

const batchCard = (undelivered: string[], path = "doc.md") => failedCard("batch-1", {
  batchRun: { path },
  batchDelivery: {
    delivered: 0,
    undelivered: undelivered.map((commentId) => ({ commentId, label: commentId })),
  },
});

async function addressFromCard() {
  fireEvent.click(await screen.findByRole("button", { name: "Address with AI" }));
  await waitFor(() => expect(runCards()).toHaveLength(1));
}

let restoreHeight: () => void;
// Tall enough that the virtualized stream draws every card these journeys raise.
beforeAll(() => { restoreHeight = mockClientHeight(10_000); });
afterAll(() => restoreHeight());

beforeEach(() => {
  invokeMock.mockReset();
  activityHandlers.length = 0;
  sessionStorage.clear();
  threads = [thread("a")];
  history = [];
  runCount = 0;
  admittedRunIds = [];
  linkedByRun = [];
  backend();
});

describe("J7 [Retry from here] on a comment run", () => {
  it("retrying a comment run posts one reply naming @agent, even where the first post named a skill", async () => {
    threads = [thread("a", { body: "@tighten-prose too long" })];
    render(panel());
    await addressFromCard();
    push("run-1", failed);

    const retry = await screen.findByRole("button", { name: RETRY });
    fireEvent.click(retry);
    fireEvent.click(retry);

    await waitFor(() => expect(runCards()).toHaveLength(2));
    expect(calls("reply_comment")).toEqual([expect.objectContaining({ threadId: "a", body: "@agent" })]);
    expect(calls("start_address_run")).toHaveLength(2);
    expect(calls("start_address_run")[1]).toMatchObject({ threadIds: ["a"], batch: false, path: "doc.md" });
  });

  it("the retry is not offered while a live or queued run targets the thread", async () => {
    render(panel());
    await addressFromCard();
    push("run-1", failed);
    await screen.findByRole("button", { name: RETRY });

    fireEvent.click(screen.getByRole("button", { name: RETRY }));
    await waitFor(() => expect(runCards()).toHaveLength(2));

    // The new run holds the thread, so the interrupted run's card offers nothing.
    await waitFor(() => expect(retryButtons()).toEqual([]));
    push("run-2", failed);
    await waitFor(() => expect(retryButtons().length).toBeGreaterThan(0));
  });

  /** Nothing here holds `other.md`'s thread `a` as a card; `starter`'s retry starts a run on it. */
  async function retryOnClosedDocument(starter: AgentWorkingCard) {
    history = [
      failedCard("earlier", { origin: { kind: "comment", path: "other.md", threadId: "a" } }),
      starter,
    ];
    render(panel({ commentThreads: [], commentPath: "doc.md" }));
    await waitFor(() => expect(retryButtons()).toHaveLength(2));

    fireEvent.click(retryButtons()[1]);
    await waitFor(() => expect(runCards()).toHaveLength(3));
  }

  it("withholds the retry on a closed document's thread once a comment run's retry starts a run there", async () => {
    await retryOnClosedDocument(failedCard("starter", {
      origin: { kind: "comment", path: "other.md", threadId: "a" },
    }));

    await waitFor(() => expect(retryButtons()).toEqual([]));
  });

  it("withholds the retry on a closed document's thread once a batch run's retry starts a run there", async () => {
    await retryOnClosedDocument(batchCard(["a"], "other.md"));

    await waitFor(() => expect(retryButtons()).toEqual([]));
  });

  it("offers the retry after a reopen, and not for a resolved comment", async () => {
    history = [failedCard("old", { origin: { kind: "comment", path: "doc.md", threadId: "a" } })];
    const view = render(panel());
    await screen.findByRole("button", { name: RETRY });

    threads = [thread("a", { resolved: true })];
    view.rerender(panel());
    await waitFor(() => expect(retryButtons()).toEqual([]));
  });

  it("reads a closed document's threads to offer the retry on its run", async () => {
    history = [failedCard("old", { origin: { kind: "comment", path: "other.md", threadId: "a" } })];
    render(panel({ commentThreads: [], commentPath: "doc.md" }));

    expect(await screen.findByRole("button", { name: RETRY })).toBeTruthy();
    expect(calls("load_comment_threads")).toContainEqual({ root: "/project", path: "other.md" });
  });

  it("records where a run started elsewhere came from, so its card offers the retry", async () => {
    const card = failedCard("popover", { origin: { kind: "comment", path: "doc.md", threadId: "a" } });
    const view = render(panel());
    await waitFor(() => expect(activityHandlers.length).toBeGreaterThan(0));
    // The activity push beats the admission that carries the origin.
    push("popover", failed);
    view.rerender(panel({ incomingCards: [card] }));

    expect(await screen.findByRole("button", { name: RETRY })).toBeTruthy();
    await waitFor(() => expect(calls("append_transcript_event").map(({ event }) => event))
      .toContainEqual(expect.objectContaining({ id: "popover", origin: card.origin })));
  });
});

describe("J7 [Retry from here] on a chat run", () => {
  const quote: QuotedExcerpt = {
    documentPath: "doc.md",
    text: "the words as first quoted",
    anchor: {
      offset: 0, length: 25, text_snapshot: "the words as first quoted",
      context_before: "", context_after: "", base_revision: "r1",
    },
  };
  const snapshot = (content: string): OpenDocumentsSnapshot =>
    ({ active: { path: "doc.md", dirty: true, content }, alsoOpen: [] });

  it("retrying a chat run sends the original message and quote with the document's current text", async () => {
    let content = "first draft";
    const openDocuments = () => snapshot(content);
    const view = render(panel({ openDocuments, operationTargets: ["doc.md"] }));
    view.rerender(panel({ openDocuments, operationTargets: ["doc.md"], incomingQuote: quote }));
    send("Tighten this.");
    await waitFor(() => expect(calls("start_run")).toHaveLength(1));
    push("run-1", failed);
    content = "second draft, not saved";

    fireEvent.click(await screen.findByRole("button", { name: RETRY }));

    await waitFor(() => expect(calls("start_run")).toHaveLength(2));
    push("run-2", { phase: "running" });
    expect(runCards()).toHaveLength(2);
    const [first, second] = calls("start_run").map((args) => args.prompt as string);
    expect(second.split("\n")[0]).toBe("Tighten this.");
    expect(second).toContain("the words as first quoted");
    expect(second).toContain("second draft, not saved");
    expect(second).not.toContain("first draft");
    expect(first).toContain("first draft");
    const messages = calls("append_transcript_event")
      .map(({ event }) => event)
      .filter((event) => event.kind === "chat-message");
    expect(messages).toHaveLength(2);
    expect(messages[1]).toMatchObject({ body: "Tighten this.", quote, outboundContext: "carried doc.md as edited" });
    expect(messages[1].id).not.toBe(messages[0].id);
  });

  it("a chat run's card offers no second retry once pressed", async () => {
    render(panel());
    send("Draft it.");
    await waitFor(() => expect(calls("start_run")).toHaveLength(1));
    push("run-1", failed);

    const retry = await screen.findByRole("button", { name: RETRY });
    retry.focus();
    fireEvent.click(retry);
    fireEvent.click(retry);

    await waitFor(() => expect(calls("start_run")).toHaveLength(2));
    push("run-2", { phase: "running" });
    expect(calls("start_run")).toHaveLength(2);
    expect(retryButtons()).toEqual([]);
    expect(document.activeElement?.textContent).toContain("Agent stopped unexpectedly");
    await waitFor(() => expect(calls("append_transcript_event").map(({ event }) => event))
      .toContainEqual(expect.objectContaining({ id: "run-1", retried: true })));

    // The new run's own card offers it if that run fails too.
    push("run-2", failed);
    await waitFor(() => expect(retryButtons()).toHaveLength(1));
    expect(within(runCards()[1]).getByRole("button", { name: RETRY })).toBeTruthy();
  });

  it("offers the retry on a run that failed before it was acknowledged, and none on a stopped one", async () => {
    render(panel());
    await waitFor(() => expect(activityHandlers.length).toBeGreaterThan(0));
    send("Draft it.");
    push("run-1", failed);
    expect(await screen.findByRole("button", { name: RETRY })).toBeTruthy();

    send("And again.");
    await waitFor(() => expect(calls("start_run")).toHaveLength(2));
    push("run-2", { phase: "stopped", delivered: false });
    await waitFor(() => expect(runCards()).toHaveLength(2));
    expect(retryButtons()).toHaveLength(1);
  });
});

describe("J7 [Retry from here] after a reopen, however the run's failure arrived", () => {
  const chat = async () => send("Draft it.");
  const comment = async () => {
    fireEvent.click(await screen.findByRole("button", { name: "Address with AI" }));
  };
  const failOnceAdmitted = async (command: string) => {
    await waitFor(() => expect(calls(command)).toHaveLength(1));
    await act(async () => {});
    push("run-1", failed);
  };
  const rejectAdmission = (command: string) => {
    const answer = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation((name: string, args: unknown) =>
      name === command ? Promise.reject(new Error("no CLI")) : answer(name, args));
  };

  /** Fails a run, reopens the panel over what was saved, and expects the retry still offered. */
  async function expectRetryAfterReopen(fail: () => Promise<void>) {
    const view = render(panel());
    await waitFor(() => expect(activityHandlers.length).toBeGreaterThan(0));
    await fail();
    await screen.findByRole("button", { name: RETRY });
    await act(async () => {});

    history = calls("append_transcript_event").map(({ event }) => event);
    view.unmount();
    render(panel());

    await waitFor(() => expect(runCards()).toHaveLength(1));
    await waitFor(() => expect(retryButtons()).toHaveLength(1));
  }

  it("keeps a chat run that fails once admitted retryable after reopening", async () => {
    await expectRetryAfterReopen(async () => {
      await chat();
      await failOnceAdmitted("start_run");
    });
  });

  it("keeps a chat run whose first activity is the failure retryable after reopening", async () => {
    await expectRetryAfterReopen(async () => {
      await chat();
      push("run-1", failed);
    });
  });

  it("keeps a chat run whose admission is rejected retryable after reopening", async () => {
    await expectRetryAfterReopen(async () => {
      rejectAdmission("start_run");
      await chat();
    });
  });

  it("keeps a comment run that fails once admitted retryable after reopening", async () => {
    await expectRetryAfterReopen(async () => {
      await comment();
      await failOnceAdmitted("start_address_run");
    });
  });

  it("keeps a comment run whose first activity is the failure retryable after reopening", async () => {
    await expectRetryAfterReopen(async () => {
      await comment();
      push("run-1", failed);
    });
  });
});

describe("J7 [Retry from here] on an Address all run", () => {
  const dirty = (): OpenDocumentsSnapshot =>
    ({ active: { path: "doc.md", dirty: true, content: "unsaved words" }, alsoOpen: [] });

  it("retrying a batch run starts one batch run over the comments it delivered nothing for and posts nothing", async () => {
    threads = [
      thread("a", { linked_changes: [linkedChange("c1")] }), thread("b"), thread("c"),
    ];
    history = [batchCard(["b", "c"])];
    render(panel({ openDocuments: dirty }));

    const retry = await screen.findByRole("button", { name: RETRY });
    fireEvent.click(retry);
    fireEvent.click(retry);

    await waitFor(() => expect(runCards()).toHaveLength(2));
    expect(calls("start_address_run")).toHaveLength(1);
    expect(calls("start_address_run")[0]).toMatchObject({ threadIds: ["b", "c"], batch: true, path: "doc.md" });
    expect(calls("start_address_run")[0].referenceData).toContain("unsaved words");
    expect(calls("reply_comment")).toEqual([]);
    expect(retryButtons()).toEqual([]);
    // What the interrupted run delivered stays as it was, for the user to decide.
    expect(threads[0].linked_changes).toEqual([linkedChange("c1")]);
    for (const write of ["decide_linked_changes", "record_change_decisions", "link_changes"]) {
      expect(calls(write)).toEqual([]);
    }
  });

  it("a batch run's retry leaves out closed comments and threads in another run, and is not offered when none is left", async () => {
    threads = [
      thread("resolved", { resolved: true }),
      thread("withdrawn", { withdrawn_at: 1 }),
      thread("busy", { pending_run: "other", targeting_run_ids: ["other"] }),
      thread("left"),
    ];
    history = [batchCard(["resolved", "withdrawn", "busy", "deleted", "left"])];
    const view = render(panel());

    fireEvent.click(await screen.findByRole("button", { name: RETRY }));
    await waitFor(() => expect(calls("start_address_run")).toHaveLength(1));
    expect(calls("start_address_run")[0].threadIds).toEqual(["left"]);

    view.unmount();
    history = [batchCard(["resolved", "busy"])];
    render(panel());
    await waitFor(() => expect(runCards()).toHaveLength(1));
    expect(retryButtons()).toEqual([]);
  });

  it("offers the retry on a batch run that fails in this session, once its delivery is counted", async () => {
    threads = [thread("a"), thread("b")];
    render(panel());
    fireEvent.click(screen.getByRole("button", { name: /Address all/ }));
    fireEvent.click(screen.getByRole("button", { name: /^Address \d+ comments?$/ }));
    await waitFor(() => expect(runCards()).toHaveLength(1));
    push(admittedRunIds[0], failed);

    fireEvent.click(await screen.findByRole("button", { name: RETRY }));

    await waitFor(() => expect(runCards()).toHaveLength(2));
    expect(calls("start_address_run")[1]).toMatchObject({ threadIds: ["a", "b"], batch: true });
  });
});
