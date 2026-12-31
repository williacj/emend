// @vitest-environment jsdom
// ABOUTME: Covers `WelcomeScreen` (J8 Screen 1) — the folder-open action, the Recent list, and the
// ABOUTME: deferred-stub GitHub row (D12: shown, but inert — Clone-from-GitHub and sign-in are out
// ABOUTME: of scope for this unit).
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("./ipc", () => ({ detectProviders: vi.fn().mockReturnValue(new Promise(() => {})) }));
const listRecentProjects = vi.fn();
vi.mock("../stores/project", () => ({ listRecentProjects: () => listRecentProjects() }));

const { WelcomeScreen } = await import("./WelcomeScreen");

const NOW = new Date(2026, 11, 31, 9, 0).getTime();
const at = (year: number, month: number, day: number, hour = 12) =>
  new Date(year, month - 1, day, hour).getTime();

function entry(root: string, openedAtMs = NOW) {
  return { root, location: root, openedAtMs };
}

async function recentRows() {
  const recent = screen.getByRole("region", { name: "Recent projects" });
  return within(recent).findAllByRole("button");
}

const parts = (row: HTMLElement) => Array.from(row.children, (part) => part.textContent);

describe("WelcomeScreen", () => {
  beforeEach(() => {
    listRecentProjects.mockReset().mockResolvedValue([]);
  });

  it("shows the Open a folder action, the empty Recent line and the Writing partners panel", async () => {
    render(<WelcomeScreen onOpenFolder={() => {}} />);

    expect(screen.getByRole("button", { name: "Open a folder…" })).toBeInTheDocument();
    expect(
      await screen.findByText("Projects you open appear here, newest first."),
    ).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Recent" })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Writing partners" })).toBeInTheDocument();
  });

  it("lists each recent project by folder name, location and last-opened date, in order", async () => {
    listRecentProjects.mockResolvedValue([
      { root: "/home/sam/work/product-comms", location: "~/work/product-comms", openedAtMs: NOW },
      entry("C:\\writing\\sermon-notes", at(2026, 12, 30, 23)),
      entry("/w/launch-plan", at(2026, 12, 22)),
      entry("/w/essays", at(2025, 12, 22)),
    ]);
    render(<WelcomeScreen onOpenFolder={() => {}} now={() => NOW} />);

    expect((await recentRows()).map(parts)).toEqual([
      ["product-comms", "~/work/product-comms", "Today"],
      ["sermon-notes", "C:\\writing\\sermon-notes", "Yesterday"],
      ["launch-plan", "/w/launch-plan", "Dec 22"],
      ["essays", "/w/essays", "Dec 22, 2025"],
    ]);
    expect(screen.queryByText(/Projects you open appear here/)).not.toBeInTheDocument();
  });

  it("adds the parent folder only to rows that share a folder name", async () => {
    listRecentProjects.mockResolvedValue([
      entry("/home/sam/clients/notes"),
      entry("C:\\Work\\notes"),
      entry("/home/sam/work/launch-plan"),
    ]);
    render(<WelcomeScreen onOpenFolder={() => {}} now={() => NOW} />);

    expect((await recentRows()).map(parts)).toEqual([
      ["notes", "· clients", "/home/sam/clients/notes", "Today"],
      ["notes", "· Work", "C:\\Work\\notes", "Today"],
      ["launch-plan", "/home/sam/work/launch-plan", "Today"],
    ]);
  });

  it("moves focus between Recent rows with Up and Down, stopping at each end", async () => {
    listRecentProjects.mockResolvedValue([entry("/w/a"), entry("/w/b"), entry("/w/c")]);
    render(<WelcomeScreen onOpenFolder={() => {}} now={() => NOW} />);
    const [first, second, third] = await recentRows();
    act(() => first.focus());

    const press = (key: string) => fireEvent.keyDown(document.activeElement!, { key });
    expect(press("ArrowDown")).toBe(false);
    expect(second).toHaveFocus();
    press("ArrowDown");
    press("ArrowDown");
    expect(third).toHaveFocus();
    press("ArrowUp");
    expect(second).toHaveFocus();
    press("ArrowUp");
    press("ArrowUp");
    expect(first).toHaveFocus();
  });

  it("choosing a recent entry asks for that project's folder", async () => {
    listRecentProjects.mockResolvedValue([entry("/work/launch-plan")]);
    const onOpenRecent = vi.fn();
    render(<WelcomeScreen onOpenFolder={() => {}} onOpenRecent={onOpenRecent} />);

    fireEvent.click(await screen.findByRole("button", { name: /launch-plan/ }));

    expect(onOpenRecent).toHaveBeenCalledWith("/work/launch-plan");
  });

  it("an unreadable list leaves the screen usable and does not claim nothing was opened", async () => {
    listRecentProjects.mockRejectedValue({ kind: "RecentUnavailable", message: "torn" });
    const onOpenFolder = vi.fn();
    render(<WelcomeScreen onOpenFolder={onOpenFolder} />);
    await act(async () => {});

    fireEvent.click(screen.getByRole("button", { name: "Open a folder…" }));

    expect(onOpenFolder).toHaveBeenCalledTimes(1);
    expect(screen.getByRole("heading", { name: "Recent" })).toBeInTheDocument();
    expect(screen.queryByText(/Projects you open appear here/)).not.toBeInTheDocument();
  });

  it("clicking Open a folder calls the provided handler", () => {
    const onOpenFolder = vi.fn();
    render(<WelcomeScreen onOpenFolder={onOpenFolder} />);

    fireEvent.click(screen.getByRole("button", { name: "Open a folder…" }));

    expect(onOpenFolder).toHaveBeenCalledTimes(1);
  });

  it("shows the GitHub row in its deferred stub state — present but inert (D12)", () => {
    render(<WelcomeScreen onOpenFolder={() => {}} />);

    expect(screen.getByText(/GitHub: not connected/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Connect now" })).toBeDisabled();
  });
});
