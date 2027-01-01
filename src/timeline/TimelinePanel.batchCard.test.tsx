// @vitest-environment jsdom
// ABOUTME: J4 Batch's one grouped revision card at the panel boundary (FR-CMT-5): what an
// ABOUTME: `Address all` run delivers, and nothing before it does.
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { CommentThread } from "../comments";
import { thread } from "../comments/threadFixture";
import type { RunStatus } from "./agentActivity";
import { createChangeSetCard, type TimelineCard } from "./types";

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

// The panel chooses the run's id before admission; this fixes it at the fixtures' one.
vi.mock("../comments/runId", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../comments/runId")>()),
  mintRunId: () => "run-1",
}));

const { TimelinePanel } = await import("./TimelinePanel");

const link = (changeId: string) =>
  ({ change_id: changeId, decision: null, delivery_id: "d1", run_id: "run-1", delivered_at: 1 });

const open = [thread("a"), thread("b")];
const pending = open.map(({ id }) => thread(id, { pending_run: "run-1" }));

/** The threads as the sidecar holds them once the run's changes are linked. */
let linked: CommentThread[] = pending;

/** What the sidecar history answers for the run, while none of `linked` has been deleted. */
const runLinks = () => linked
  .filter((item) => item.linked_changes.some((change) => change.run_id === "run-1"))
  .map((item) => item.id);

function delivery(changeSetId: string, ...changeIds: string[]) {
  const card = createChangeSetCard(
    changeSetId,
    "Delivered.",
    changeIds.map((id) => ({ id, kind: "insertion" as const, section: "§1", newText: id })),
    { id: `delivery-${changeSetId}`, doc: "doc.md", generation: "1" },
  );
  return { ...card, runId: "run-1" };
}

function panel(incomingCards: TimelineCard[] = []) {
  return (
    <TimelinePanel root="/project" commentPath="doc.md" commentThreads={open} author="alice"
      commentNow={() => 42} incomingCards={incomingCards} />
  );
}

const admission = {
  run: { id: "run-1", queuedPosition: null },
  threads: pending,
  progress: { addressed: ["a", "b"], skipped: [], untouched: [], interrupted: null },
};

function backend(admitted: Promise<unknown> = Promise.resolve(admission)) {
  invokeMock.mockImplementation((command: string) => {
    if (command === "load_transcript") return Promise.resolve([]);
    if (command === "start_address_run") return admitted;
    if (command === "load_comment_threads") return Promise.resolve(linked);
    if (command === "load_run_linked_comments") return Promise.resolve(runLinks());
    return Promise.resolve(undefined);
  });
}

function runBatch() {
  fireEvent.click(screen.getByRole("button", { name: /Address all/ }));
  fireEvent.click(screen.getByRole("button", { name: /^Address \d+ comments?$/ }));
}

async function admittedRun() {
  await waitFor(() => expect(document.querySelector('[data-card-kind="agent-working"]')).toBeTruthy());
}

function finish(phase: RunStatus["phase"], replies?: RunStatus["replies"]) {
  act(() => activityHandlers[activityHandlers.length - 1]({
    payload: { id: "run-1", phase, activity: [], elapsedSecs: 1, replies },
  }));
}

const changeSetCards = () => [...document.querySelectorAll('[data-card-kind="change-set"]')];

const persistedBatchCards = () => invokeMock.mock.calls
  .filter(([command]) => command === "append_transcript_event")
  .map(([, args]) => args.event)
  .filter((event) => event.kind === "change-set");

describe("timeline/TimelinePanel — an address run's one revision card (J4 Batch, FR-CMT-5)", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    activityHandlers.length = 0;
    sessionStorage.clear();
    linked =[thread("a", { linked_changes: [link("c1")] }), thread("b", { linked_changes: [link("c2")] })];
    backend();
  });

  it("says nothing about comments being addressed before the run delivers", async () => {
    render(panel());
    runBatch();
    await admittedRun();

    expect(changeSetCards()).toEqual([]);
    expect(document.body.textContent).not.toMatch(/addressed/i);
    expect(persistedBatchCards()).toEqual([]);
  });

  it("puts every delivery of the run on one card, grouped by the comment each change answers", async () => {
    const view = render(panel());
    runBatch();
    await admittedRun();

    view.rerender(panel([delivery("cs-1", "c1")]));
    await waitFor(() => expect(screen.getByText("ADDRESSED 1 COMMENT · Agent")).toBeTruthy());
    view.rerender(panel([delivery("cs-1", "c1"), delivery("cs-2", "c2")]));
    await waitFor(() => expect(screen.getByText("ADDRESSED 2 COMMENTS · Agent")).toBeTruthy());

    expect(changeSetCards()).toHaveLength(1);
    expect(screen.getByText(/2 changes · 0 replies · 0 defenses/)).toBeTruthy();
    await waitFor(() => expect(persistedBatchCards().slice(-1)[0]).toMatchObject({
      id: "batch-address-run-1",
      changes: [{ id: "c1", commentIds: ["a"] }, { id: "c2", commentIds: ["b"] }],
    }));
    expect(new Set(persistedBatchCards().map((card) => card.id))).toEqual(new Set(["batch-address-run-1"]));
  });

  it("puts a delivery that links to no comment on the run's one card, under its own heading", async () => {
    const view = render(panel());
    runBatch();
    await admittedRun();

    // `c9` is what the backend delivers for a direct write it converted: it names the run alone.
    view.rerender(panel([delivery("cs-1", "c1"), delivery("cs-2", "c9")]));

    await waitFor(() => expect(screen.getByText("Not linked to a comment (1)")).toBeTruthy());
    expect(changeSetCards()).toHaveLength(1);
    expect(screen.getByText("ADDRESSED 1 COMMENT · Agent")).toBeTruthy();
    expect(screen.getByText(/2 changes · 0 replies · 0 defenses/)).toBeTruthy();
  });

  it("keeps a delivery into another document on the run's one card, and decides it there", async () => {
    const decide = vi.fn((ids: string[]) => ids);
    const first = delivery("cs-1", "c1");
    const elsewhere = { ...delivery("cs-2", "c9"), doc: "other.md", generation: "7" };
    const on = (doc: string, generation: string, incoming: TimelineCard[]) => (
      <TimelinePanel root="/project" commentPath="doc.md" commentThreads={open} author="alice"
        commentNow={() => 42} incomingCards={incoming} onChangeSetDecide={decide}
        triageTarget={{ doc, generation }} />
    );
    const view = render(on("doc.md", "1", []));
    runBatch();
    await admittedRun();

    view.rerender(on("doc.md", "1", [first, elsewhere]));

    await waitFor(() => expect(screen.getByText("Not linked to a comment (1)")).toBeTruthy());
    expect(changeSetCards()).toHaveLength(1);
    expect(screen.getByText(/2 changes · 0 replies · 0 defenses/)).toBeTruthy();
    expect(screen.getByText("1 change is in other.md — open it to review it.")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Accept all" }));
    expect(decide.mock.calls).toEqual([[["c1"], "accept"]]);

    view.rerender(on("other.md", "7", [first, elsewhere]));
    fireEvent.click(screen.getByRole("button", { name: "Accept all" }));

    expect(decide.mock.calls[1]).toEqual([["c9"], "accept"]);
    await waitFor(() => expect(screen.getByText("2 changes decided")).toBeTruthy());
  });

  it("offers a defended comment's ordinary actions on its row, and no sweep dismisses it", async () => {
    linked = [thread("a", { linked_changes: [link("c1")] }), thread("b")];
    const view = render(panel());
    runBatch();
    await admittedRun();
    view.rerender(panel([delivery("cs-1", "c1")]));
    await waitFor(() => expect(changeSetCards()).toHaveLength(1));
    finish({ phase: "completed", reply: null }, [{ threadId: "b", defense: true }]);
    await waitFor(() => expect(screen.getByText(/1 change · 0 replies · 1 defense/)).toBeTruthy());
    const row = document.querySelector<HTMLElement>('.change-set-card__defense[data-comment-id="b"]')!;

    fireEvent.click(within(row).getByText(/defended:/));

    // The same card every other thread has: reply, resolve and ask again.
    const resolve = await within(row).findByRole("button", { name: "Resolve" });
    expect(within(row).getByRole("button", { name: "Reply" })).toBeTruthy();
    expect(within(row).getByRole("button", { name: "Address with AI" })).toBeTruthy();
    fireEvent.click(resolve);

    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("resolve_comment",
      expect.objectContaining({ path: "doc.md", threadId: "b" })));
    const closes = () => invokeMock.mock.calls.filter(([command]) => command === "resolve_comment").length;
    const before = closes();
    fireEvent.click(screen.getByRole("button", { name: "Accept all" }));
    expect(closes()).toBe(before);
  });

  it("folds in a delivery that arrives before the run's admission is answered", async () => {
    let answer!: (value: unknown) => void;
    backend(new Promise((resolve) => { answer = resolve; }));
    const view = render(panel());
    runBatch();

    view.rerender(panel([delivery("cs-1", "c1")]));
    await act(async () => answer(admission));

    await waitFor(() => expect(screen.getByText("ADDRESSED 1 COMMENT · Agent")).toBeTruthy());
    expect(changeSetCards()).toHaveLength(1);
    expect(changeSetCards()[0].getAttribute("data-card-id")).toBe("batch-address-run-1");
  });

  it("counts the replies and defenses the run posted once it ends", async () => {
    linked = [thread("a", { linked_changes: [link("c1")] }), thread("b")];
    const view = render(panel());
    runBatch();
    await admittedRun();
    view.rerender(panel([delivery("cs-1", "c1")]));
    await waitFor(() => expect(changeSetCards()).toHaveLength(1));

    finish({ phase: "completed", reply: null }, [{ threadId: "a", defense: false }, { threadId: "b", defense: true }]);

    await waitFor(() => expect(screen.getByText(/1 change · 1 reply · 1 defense/)).toBeTruthy());
    expect(document.querySelector('.change-set-card__defense[data-comment-id="b"]')).toBeTruthy();
    expect(changeSetCards()).toHaveLength(1);
  });

  it("raises the card for a run that only replied", async () => {
    linked = pending;
    render(panel());
    runBatch();
    await admittedRun();

    finish({ phase: "completed", reply: null }, [{ threadId: "a", defense: false }]);

    await waitFor(() => expect(screen.getByText("ADDRESSED 1 COMMENT · Agent")).toBeTruthy());
    expect(screen.getByText(/0 changes · 1 reply · 0 defenses/)).toBeTruthy();
  });

  /** What a reloaded webview finds: the transcript written so far, and the run still going. */
  function reload(mounted: ReturnType<typeof render>) {
    const saved = persistedBatchCards().slice(-1);
    mounted.unmount();
    invokeMock.mockReset();
    activityHandlers.length = 0;
    invokeMock.mockImplementation((command: string) => {
      if (command === "load_transcript")
        return Promise.resolve(saved.map((card) => ({ schema_version: 1, ...card })));
      if (command === "load_comment_threads") return Promise.resolve(linked);
      if (command === "load_run_linked_comments") return Promise.resolve(runLinks());
      return Promise.resolve(undefined);
    });
  }

  it("keeps one grouped card when the webview reloads between two deliveries", async () => {
    const first = render(panel());
    runBatch();
    await admittedRun();
    first.rerender(panel([delivery("cs-1", "c1")]));
    await waitFor(() => expect(persistedBatchCards()).toHaveLength(1));

    reload(first);
    render(panel([delivery("cs-2", "c2")]));

    await waitFor(() => expect(screen.getByText("ADDRESSED 2 COMMENTS · Agent")).toBeTruthy());
    expect(changeSetCards()).toHaveLength(1);
    expect(screen.getByText(/2 changes · 0 replies · 0 defenses/)).toBeTruthy();
  });

  it("groups a run's deliveries and replies when the webview reloads before it delivers", async () => {
    const first = render(panel());
    runBatch();
    await admittedRun();

    reload(first);
    const view = render(panel());
    view.rerender(panel([delivery("cs-1", "c1")]));
    await waitFor(() => expect(screen.getByText("ADDRESSED 1 COMMENT · Agent")).toBeTruthy());
    await waitFor(() => expect(activityHandlers.length).toBeGreaterThan(0));
    finish({ phase: "completed", reply: null }, [{ threadId: "b", defense: true }]);

    await waitFor(() => expect(screen.getByText(/1 change · 0 replies · 1 defense/)).toBeTruthy());
    expect(changeSetCards()).toHaveLength(1);
    expect(changeSetCards()[0].getAttribute("data-card-id")).toBe("batch-address-run-1");
  });

  it("shows only what a run that stopped part-way delivered", async () => {
    linked = [thread("a", { linked_changes: [link("c1")] }), thread("b")];
    const view = render(panel());
    runBatch();
    await admittedRun();
    view.rerender(panel([delivery("cs-1", "c1")]));
    await waitFor(() => expect(changeSetCards()).toHaveLength(1));

    finish({ phase: "stopped", delivered: true });

    await waitFor(() => expect(screen.getByText("ADDRESSED 1 COMMENT · Agent")).toBeTruthy());
    expect(screen.getByText(/1 change · 0 replies · 0 defenses/)).toBeTruthy();
  });

  it("keeps one grouped card when the webview reloads before admission answers", async () => {
    backend(new Promise(() => {}));
    const first = render(panel());
    runBatch();
    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("start_address_run",
      expect.objectContaining({ runId: "run-1" })));

    reload(first);
    render(panel([delivery("cs-1", "c1"), delivery("cs-2", "c2")]));

    await waitFor(() => expect(screen.getByText("ADDRESSED 2 COMMENTS · Agent")).toBeTruthy());
    expect(changeSetCards()).toHaveLength(1);
    expect(screen.getByText(/2 changes · 0 replies · 0 defenses/)).toBeTruthy();
  });

  it("does not claim zero addressed when the link read fails, and groups on retry", async () => {
    let readable = false;
    invokeMock.mockImplementation((command: string) => {
      if (command === "load_transcript") return Promise.resolve([]);
      if (command === "start_address_run") return Promise.resolve(admission);
      if (command === "load_comment_threads")
        return readable ? Promise.resolve(linked) : Promise.reject(new Error("read failed"));
      return Promise.resolve(undefined);
    });
    const view = render(panel());
    runBatch();
    await admittedRun();
    view.rerender(panel([delivery("cs-1", "c1")]));
    await waitFor(() => expect(changeSetCards()).toHaveLength(1));

    finish({ phase: "completed", reply: null }, [{ threadId: "b", defense: true }]);

    await waitFor(() => expect(screen.getByText(/1 change · 0 replies · 1 defense/)).toBeTruthy());
    expect(document.body.textContent).not.toMatch(/addressed \d/i);
    expect(screen.getByText(/couldn’t read which comments/i)).toBeTruthy();
    expect(document.querySelector('.change-set-card__defense[data-comment-id="b"]')).toBeTruthy();
    expect(screen.getByRole("button", { name: "Accept all" })).toBeTruthy();
    expect(persistedBatchCards().every((card) => card.commentGroups === undefined)).toBe(true);

    readable = true;
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));

    await waitFor(() => expect(screen.getByText("ADDRESSED 2 COMMENTS · Agent")).toBeTruthy());
    expect(screen.queryByText(/couldn’t read which comments/i)).toBeNull();
    expect(changeSetCards()).toHaveLength(1);
  });
});

describe("timeline/TimelinePanel — what an interrupted Address all delivered for (#334)", () => {
  const ids = ["a", "b", "c"];
  const targeted = (id: string, overrides: Partial<CommentThread> = {}) =>
    thread(id, { targeting_run_ids: ["run-1"], pending_run: "run-1", ...overrides });
  const three = ids.map((id) => thread(id));

  const admitted = (overrides: Record<string, unknown> = {}) => ({
    ...admission,
    threads: ids.map((id) => targeted(id)),
    progress: { addressed: ids, skipped: [], untouched: [], interrupted: null, ...overrides },
  });

  function threePanel() {
    return (
      <TimelinePanel root="/project" commentPath="doc.md" commentThreads={three} author="alice"
        commentNow={() => 42} />
    );
  }

  const runCard = () => document.querySelector<HTMLElement>('[data-card-kind="agent-working"]')!;
  const accounting = () => runCard().querySelector(".batch-delivery-status__counts")?.textContent;
  const undelivered = () => within(within(runCard()).getByRole("list", { name: "Comments with nothing delivered" }))
    .getAllByRole("listitem").map((item) => item.textContent);

  async function start(answer: unknown = admitted()) {
    backend(Promise.resolve(answer));
    const view = render(threePanel());
    runBatch();
    await admittedRun();
    return view;
  }

  beforeEach(() => {
    invokeMock.mockReset();
    activityHandlers.length = 0;
    sessionStorage.clear();
    linked = [targeted("a", { linked_changes: [link("c1")] }), targeted("b"), targeted("c")];
  });

  async function countsAndNames(phase: RunStatus["phase"]) {
    await start();

    finish(phase, [{ threadId: "b", defense: false }]);

    await waitFor(() => expect(accounting()).toBe("Delivered: 2 comments · Not delivered: 1 comment"));
    expect(undelivered()).toEqual(["finding c"]);
    expect(runCard().textContent).not.toMatch(/started/i);
  }

  it("counts and names the comments a stopped run delivered nothing for, a reply counting as delivered",
    () => countsAndNames({ phase: "stopped", delivered: true }));

  it("counts and names the comments a failed run delivered nothing for, a reply counting as delivered",
    () => countsAndNames({ phase: "failed", message: "the CLI exited" }));

  it("says nothing was addressed on the run card of a run that delivered nothing", async () => {
    linked = ids.map((id) => targeted(id));
    await start();

    finish({ phase: "stopped", delivered: false });

    await waitFor(() => expect(accounting()).toBe("Delivered: 0 comments · Not delivered: 3 comments"));
    expect(undelivered()).toEqual(["finding a", "finding b", "finding c"]);
    expect(runCard().textContent).not.toMatch(/addressed/i);
  });

  it("does not count another run's changes, and names an anchored comment by its quote and body", async () => {
    linked = [
      targeted("a", {
        anchor: { offset: 0, length: 5, text_snapshot: "brave", context_before: "", context_after: "", base_revision: "r1" },
        linked_changes: [{ ...link("c0"), run_id: "earlier" }],
      }),
    ];
    await start(admitted({ addressed: ["a"] }));

    finish({ phase: "failed", message: "the CLI exited" });

    await waitFor(() => expect(accounting()).toBe("Delivered: 0 comments · Not delivered: 1 comment"));
    expect(undelivered()).toEqual(["brave — finding a"]);
  });

  it("keeps the skipped report, and counts a comment left out of a partial admission", async () => {
    linked = [targeted("a", { linked_changes: [link("c1")] }), thread("b")];
    // `c` is deleted after admission: nothing reserves a comment the run never reached.
    await start({ ...admitted({ addressed: ["a"], skipped: ["b"], untouched: ["c"], interrupted: "disk full" }),
      threads: [...linked, thread("c")] });

    finish({ phase: "failed", message: "the CLI exited" });

    await waitFor(() => expect(accounting()).toBe("Delivered: 1 comment · Not delivered: 1 comment"));
    expect(undelivered()).toEqual(["finding c"]);
    expect(runCard().textContent).toContain("1 skipped");
  });

  it("gives a completed run no delivered / not delivered account", async () => {
    await start();

    finish({ phase: "completed", reply: null }, [{ threadId: "b", defense: false }]);

    await waitFor(() => expect(persistedBatchCards()).toHaveLength(1));
    expect(runCard().textContent).not.toMatch(/delivered:/i);
  });

  it("shows the same counts after the app is closed and reopened", async () => {
    const first = await start(admitted({ addressed: ids, skipped: ["d"] }));
    finish({ phase: "stopped", delivered: true }, [{ threadId: "b", defense: true }]);
    await waitFor(() => expect(accounting()).toBeTruthy());
    expect(runCard().textContent).toContain("1 skipped");
    const written = () => invokeMock.mock.calls
      .filter(([command]) => command === "append_transcript_event").map(([, args]) => args.event);
    await waitFor(() => expect(written().some((event) => event.batchDelivery)).toBe(true));
    const saved = written();
    first.unmount();
    // A closed app keeps the transcript and nothing of the window's session.
    sessionStorage.clear();
    invokeMock.mockReset();
    invokeMock.mockImplementation((command: string) =>
      Promise.resolve(command === "load_transcript" ? saved : undefined));

    render(threePanel());

    await waitFor(() => expect(accounting()).toBe("Delivered: 2 comments · Not delivered: 1 comment"));
    expect(undelivered()).toEqual(["finding c"]);
    expect(runCard().textContent).toContain("1 skipped");
    expect(document.querySelectorAll('[data-card-kind="agent-working"]')).toHaveLength(1);
  });

  async function recoversAccount(read: () => Promise<CommentThread[]>) {
    invokeMock.mockImplementation((command: string) => {
      if (command === "load_transcript") return Promise.resolve([]);
      if (command === "start_address_run")
        return Promise.resolve({
          ...admitted({ addressed: ["a", "b"], untouched: ["d"] }),
          threads: [targeted("a"), targeted("b"), targeted("c"), thread("d")],
        });
      if (command === "load_comment_threads") return read();
      if (command === "load_run_linked_comments") return Promise.resolve(runLinks());
      return Promise.resolve(undefined);
    });
    const first = render(threePanel());
    runBatch();
    await admittedRun();
    finish({ phase: "stopped", delivered: true }, [{ threadId: "b", defense: false }]);
    const written = () => invokeMock.mock.calls
      .filter(([command]) => command === "append_transcript_event").map(([, args]) => args.event);
    await waitFor(() => expect(written().some((event) => event.kind === "agent-working")).toBe(true));
    const saved = written();
    first.unmount();
    sessionStorage.clear();
    invokeMock.mockReset();
    invokeMock.mockImplementation((command: string) => {
      if (command === "load_transcript") return Promise.resolve(saved);
      if (command === "load_comment_threads") return Promise.resolve(linked);
      if (command === "load_run_linked_comments") return Promise.resolve(runLinks());
      return Promise.resolve(undefined);
    });

    render(threePanel());

    // `d` was left out of the partial admission and is gone since, which only the saved run card
    // can still say.
    await waitFor(() => expect(accounting()).toBe("Delivered: 2 comments · Not delivered: 2 comments"));
    expect(undelivered()).toEqual(["finding c", "finding d"]);
    await waitFor(() => expect(written().some((event) => event.batchDelivery)).toBe(true));
  }

  it("recovers the account when the app closes while its terminal read is still pending",
    () => recoversAccount(() => new Promise(() => {})));

  it("recovers the account when the app closes after its terminal read failed",
    () => recoversAccount(() => Promise.reject(new Error("read failed"))));

  it("counts a delivery to a comment deleted before the terminal read is recovered", async () => {
    invokeMock.mockImplementation((command: string) => {
      if (command === "load_transcript") return Promise.resolve([]);
      if (command === "start_address_run") return Promise.resolve(admitted());
      if (command === "load_comment_threads") return Promise.reject(new Error("read failed"));
      return Promise.resolve(undefined);
    });
    const first = render(threePanel());
    runBatch();
    await admittedRun();
    finish({ phase: "stopped", delivered: true });
    await waitFor(() => expect(runCard().textContent).toMatch(/couldn’t read what this run delivered/i));
    const saved = invokeMock.mock.calls
      .filter(([command]) => command === "append_transcript_event").map(([, args]) => args.event);
    first.unmount();
    sessionStorage.clear();
    // Once the run ended, `a`'s change was decided and `a` deleted: no thread read shows it now.
    invokeMock.mockReset();
    invokeMock.mockImplementation((command: string) => {
      if (command === "load_transcript") return Promise.resolve(saved);
      if (command === "load_comment_threads") return Promise.resolve([targeted("b"), targeted("c")]);
      if (command === "load_run_linked_comments") return Promise.resolve(["a"]);
      return Promise.resolve(undefined);
    });

    render(threePanel());

    await waitFor(() => expect(accounting()).toBe("Delivered: 1 comment · Not delivered: 2 comments"));
    expect(undelivered()).toEqual(["finding b", "finding c"]);
  });

  it("says it could not read what was delivered, and counts on retry", async () => {
    let readable = false;
    invokeMock.mockImplementation((command: string) => {
      if (command === "load_transcript") return Promise.resolve([]);
      if (command === "start_address_run") return Promise.resolve(admitted());
      if (command === "load_comment_threads")
        return readable ? Promise.resolve(linked) : Promise.reject(new Error("read failed"));
      if (command === "load_run_linked_comments") return Promise.resolve(runLinks());
      return Promise.resolve(undefined);
    });
    render(threePanel());
    runBatch();
    await admittedRun();

    finish({ phase: "stopped", delivered: false });

    await waitFor(() => expect(runCard().textContent).toMatch(/couldn’t read what this run delivered/i));
    expect(accounting()).toBeUndefined();
    readable = true;
    fireEvent.click(within(runCard()).getByRole("button", { name: "Try again" }));

    await waitFor(() => expect(accounting()).toBe("Delivered: 1 comment · Not delivered: 2 comments"));
    expect(runCard().textContent).not.toMatch(/couldn’t read/i);
  });

  it("accounts for a queued run the user cancels", async () => {
    linked = ids.map((id) => targeted(id));
    invokeMock.mockImplementation((command: string) => {
      if (command === "load_transcript") return Promise.resolve([]);
      if (command === "start_address_run")
        return Promise.resolve({ ...admitted(), run: { id: "run-1", queuedPosition: 1 } });
      if (command === "load_comment_threads") return Promise.resolve(linked);
      if (command === "load_run_linked_comments") return Promise.resolve(runLinks());
      if (command === "stop_run") return Promise.resolve("cancelled");
      return Promise.resolve(undefined);
    });
    render(threePanel());
    runBatch();
    await admittedRun();

    fireEvent.click(within(runCard()).getByRole("button", { name: "Cancel" }));

    await waitFor(() => expect(accounting()).toBe("Delivered: 0 comments · Not delivered: 3 comments"));
  });

  it("accounts for a run that ended before its admission was answered", async () => {
    let answer!: (value: unknown) => void;
    linked = [targeted("a", { linked_changes: [link("c1")] })];
    backend(new Promise((resolve) => { answer = resolve; }));
    render(threePanel());
    runBatch();
    await waitFor(() => expect(activityHandlers.length).toBeGreaterThan(0));

    finish({ phase: "failed", message: "the CLI exited" });
    await act(async () => answer(admitted({ addressed: ["a"], untouched: ["c"] })));

    await waitFor(() => expect(accounting()).toBe("Delivered: 1 comment · Not delivered: 1 comment"));
  });
});
