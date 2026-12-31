// @vitest-environment jsdom
// ABOUTME: J7's run-level accounting (#333): a stopped or failed run's card lists what landed and
// ABOUTME: offers [Review what landed]. The backend half is `tests/stopped_run_accounting.rs`.
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { thread } from "../comments/threadFixture";
import type { LandedWork, RunStatus } from "./agentActivity";
import {
  createAgentWorkingCard,
  createChangeSetCard,
  createChatMessageCard,
  type TimelineCard,
} from "./types";
import { sizeContainer } from "./virtualListTestUtils";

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

const STOPPED: RunStatus["phase"] = { phase: "stopped", delivered: true };
const FAILED: RunStatus["phase"] = { phase: "failed", message: "Claude Code stopped early." };

const changes = (count: number, doc = "doc.md", changeSetId = "cs-1"): LandedWork =>
  ({ kind: "changes", doc, changeSetId, count });
const comment = (threadId: string, doc = "doc.md"): LandedWork => ({ kind: "comment", doc, threadId });
const reply = (threadId: string): LandedWork => ({ kind: "reply", doc: "doc.md", threadId });

function status(phase: RunStatus["phase"], landed?: LandedWork[], id = "run-1"): RunStatus {
  return { id, phase, activity: [], elapsedSecs: 3, landed };
}

function push(value: RunStatus) {
  const calls = listenMock.mock.calls;
  const handler = calls[calls.length - 1][1] as (event: { payload: RunStatus }) => void;
  act(() => handler({ payload: value }));
}

const completedLine = () => screen.queryByText(/^Completed:/);
const reviewButton = () => screen.queryByRole("button", { name: "Review what landed" });

async function renderPanel(props: Partial<Parameters<typeof TimelinePanel>[0]> = {}) {
  const view = render(<TimelinePanel {...props} />);
  await waitFor(() => expect(listenMock).toHaveBeenCalled());
  return view;
}

describe("timeline/TimelinePanel — what landed on a stopped or failed run (#333)", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockImplementation((command: string) =>
      Promise.resolve(command === "load_transcript" ? [] : undefined));
    listenMock.mockReset();
    listenMock.mockResolvedValue(() => {});
  });

  async function expectEveryKindListed(phase: RunStatus["phase"]) {
    await renderPanel();

    push(status(phase, [
      changes(2),
      changes(3, "other.md", "cs-2"),
      comment("a"),
      reply("b"),
      reply("c"),
      { kind: "document", path: "drafts/new.md" },
      { kind: "file", path: "notes.md" },
      { kind: "file", path: "notes.md" },
    ]));

    expect(completedLine()).toHaveTextContent(
      "Completed: 5 changes, 1 comment, 2 replies, created drafts/new.md, wrote notes.md",
    );
    expect(reviewButton()).toBeInTheDocument();
  }

  it("lists every kind of landed work on a stopped run's card", () => expectEveryKindListed(STOPPED));

  it("lists every kind of landed work on a failed run's card", () => expectEveryKindListed(FAILED));

  it("keeps the failure reason beside the Completed line", async () => {
    await renderPanel();

    push(status(FAILED, [changes(1)]));

    expect(screen.getByRole("heading", { name: /Claude Code stopped early\./ })).toBeInTheDocument();
    expect(completedLine()).toHaveTextContent("Completed: 1 change");
  });

  async function expectNoAccount(phase: RunStatus["phase"]) {
    await renderPanel();

    push({ ...status(phase), activity: [{ verb: "Running", detail: "touch a.md" }] });

    expect(completedLine()).toBeNull();
    expect(reviewButton()).toBeNull();
    expect(screen.queryByText(/No files/i)).toBeNull();
  }

  it("offers neither the line nor the button on a stopped run that landed nothing", () =>
    expectNoAccount({ phase: "stopped", delivered: false }));

  it("offers neither the line nor the button on a failed run that landed nothing", () =>
    expectNoAccount(FAILED));

  async function expectNamedWithoutButton(phase: RunStatus["phase"], landed: LandedWork[], line: string) {
    await renderPanel();

    push(status(phase, landed));

    expect(completedLine()).toHaveTextContent(line);
    expect(reviewButton()).toBeNull();
  }

  it("names a written file Emend cannot open on a stopped run and offers no button", () =>
    expectNamedWithoutButton(STOPPED, [{ kind: "file", path: "run.py" }], "Completed: wrote run.py"));

  it("names a created file Emend cannot open on a failed run and offers no button", () =>
    expectNamedWithoutButton(FAILED, [{ kind: "document", path: "run.py" }], "Completed: created run.py"));

  it("offers the button when a delivered comment accompanies a file Emend cannot open", async () => {
    await renderPanel();

    push(status(STOPPED, [{ kind: "file", path: "run.py" }, comment("a")]));

    expect(reviewButton()).toBeInTheDocument();
  });

  it("leaves a completed run's one-line summary as it was", async () => {
    await renderPanel();

    push(status({ phase: "completed", reply: null }, [changes(1)]));

    expect(screen.getByRole("button", { name: /Expand/ })).toHaveTextContent("Completed 0:03");
    expect(completedLine()).toBeNull();
    expect(reviewButton()).toBeNull();
  });

  it("adds the lines without moving focus", async () => {
    await renderPanel();
    push(status({ phase: "running" }));
    const composer = screen.getByRole("textbox");
    composer.focus();

    push(status(STOPPED, [changes(1)]));

    expect(completedLine()).toBeInTheDocument();
    expect(composer).toHaveFocus();
  });

  it("offers [Review what landed] as a button in the Tab order", async () => {
    await renderPanel();
    push(status(STOPPED, [changes(1)]));

    const button = reviewButton()!;
    button.focus();

    expect(button.tagName).toBe("BUTTON");
    expect(button).toHaveAttribute("type", "button");
    expect(button).not.toHaveAttribute("tabindex", "-1");
    expect(button).toHaveFocus();
  });

  it("stores the line's counts with the run and shows them after a reopen", async () => {
    await renderPanel({ root: "/project" });
    const landed = [changes(2), reply("a")];

    push(status(STOPPED, landed));

    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("append_transcript_event", {
      root: "/project",
      event: expect.objectContaining({ kind: "agent-working", landed }),
    }));
  });

  it("shows a stored run's line from the transcript", async () => {
    const stored: TimelineCard = createAgentWorkingCard(status(STOPPED, [changes(2), reply("a")]));
    invokeMock.mockImplementation((command: string) => Promise.resolve(
      command === "load_transcript" ? [{ schema_version: 1, ...stored }] : undefined));

    await renderPanel({ root: "/project" });

    expect(await screen.findByText("Completed: 2 changes, 1 reply")).toBeInTheDocument();
    expect(reviewButton()).toBeInTheDocument();
  });

  it("brings the delivered change-set card into view", async () => {
    const delivered = createChangeSetCard("cs-1", "Tightened the hook", [], { id: "delivered" });
    const filler = Array.from({ length: 40 }, (_, index) =>
      createChatMessageCard("user", `message ${index}`, { id: `filler-${index}` }));
    const onOpenDocument = vi.fn();
    const { container } = await renderPanel({
      initialCards: [delivered, ...filler], onOpenDocument,
    });
    sizeContainer(container, 600);
    const list = screen.getByTestId("virtual-list");
    push(status(STOPPED, [changes(1)]));
    fireEvent.scroll(list, { target: { scrollTop: 100_000 } });
    expect(screen.queryByText("Tightened the hook")).toBeNull();

    fireEvent.click(reviewButton()!);

    expect(await screen.findByText("Tightened the hook")).toBeInTheDocument();
    expect(onOpenDocument).not.toHaveBeenCalled();
  });

  it("opens the delivered document and brings its new comment's card into view", async () => {
    const filler = Array.from({ length: 40 }, (_, index) =>
      createChatMessageCard("user", `message ${index}`, { id: `filler-${index}` }));
    const onOpenDocument = vi.fn();
    const view = await renderPanel({ root: "/project", initialCards: filler, onOpenDocument });
    sizeContainer(view.container, 600);
    push(status(STOPPED, [comment("a")]));
    fireEvent.scroll(screen.getByTestId("virtual-list"), { target: { scrollTop: 100_000 } });

    fireEvent.click(reviewButton()!);
    expect(onOpenDocument).toHaveBeenCalledWith("doc.md");
    // The document's threads arrive once it is open.
    view.rerender(<TimelinePanel root="/project" initialCards={filler} onOpenDocument={onOpenDocument}
      commentPath="doc.md" commentThreads={[thread("a", { body: "Check this claim." })]} />);

    expect(await screen.findByText("Check this claim.")).toBeInTheDocument();
  });

  async function expectReviewOpens(landed: LandedWork[], path: string) {
    const onOpenDocument = vi.fn();
    await renderPanel({ onOpenDocument });
    push(status(FAILED, landed));

    fireEvent.click(reviewButton()!);

    expect(onOpenDocument).toHaveBeenCalledExactlyOnceWith(path);
  }

  it("opens a created document", () =>
    expectReviewOpens([{ kind: "document", path: "drafts/new.md" }], "drafts/new.md"));

  it("opens a written document", () =>
    expectReviewOpens([{ kind: "file", path: "notes.md" }], "notes.md"));

  it("opens the changed document when the change set has no card", () =>
    expectReviewOpens([changes(1, "other.md", "cs-9")], "other.md"));

  it("opens a written document in preference to a file Emend cannot open", () =>
    expectReviewOpens([{ kind: "file", path: "run.py" }, { kind: "file", path: "notes.md" }], "notes.md"));
});
