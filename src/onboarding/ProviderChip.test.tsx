// @vitest-environment jsdom
// ABOUTME: Covers `ProviderChip` — the three FR-X-7 auth states render visibly and textually
// ABOUTME: distinct remediation, and the sign-in helper reveals the CLI's own command to run.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ProviderChip } from "./ProviderChip";
import { PROVIDER_META } from "./providerMeta";
import { beginAppStatusRequest, getAppStatus, setUserAppStatus } from "../stores/appStatus";
import type { ProviderStatusEntry } from "./types";

const callBackendMock = vi.fn();
vi.mock("../backend", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../backend")>()),
  callBackend: (...args: unknown[]) => callBackendMock(...args),
}));

const INSTALL_LINKS = [
  ["claude_code", "Get Claude Code", "https://code.claude.com/docs/en/quickstart"],
  ["copilot", "Get Copilot CLI", "https://docs.github.com/copilot/how-tos/copilot-cli"],
] as const;

function renderNotInstalled(provider: ProviderStatusEntry["provider"]) {
  return render(
    <ul>
      <ProviderChip entry={{ provider, state: "not_installed" }} />
    </ul>,
  );
}

describe("ProviderChip install links", () => {
  beforeEach(() => {
    callBackendMock.mockReset();
    callBackendMock.mockResolvedValue(null);
    beginAppStatusRequest();
  });

  it("the install addresses are exactly the backend's fixed list", () => {
    const source = readFileSync(
      join(process.cwd(), "src-tauri/src/commands/external_link.rs"),
      "utf8",
    );
    const list = /pub const ALLOWED_ADDRESSES[^=]*=\s*\[([^\]]*)\]/.exec(source)?.[1] ?? "";
    const allowed = [...list.matchAll(/"([^"]+)"/g)].map((match) => match[1]);

    expect(allowed.sort()).toEqual(
      Object.values(PROVIDER_META)
        .map((meta) => meta.installUrl)
        .sort(),
    );
  });

  it("choosing Get Claude Code asks the backend to open the Claude Code install address", () => {
    renderNotInstalled("claude_code");

    fireEvent.click(screen.getByRole("button", { name: "Get Claude Code" }));

    expect(callBackendMock).toHaveBeenCalledExactlyOnceWith("open_external_link", {
      url: "https://code.claude.com/docs/en/quickstart",
    });
  });

  it("choosing Get Copilot CLI asks the backend to open the Copilot CLI install address", () => {
    renderNotInstalled("copilot");

    fireEvent.click(screen.getByRole("button", { name: "Get Copilot CLI" }));

    expect(callBackendMock).toHaveBeenCalledExactlyOnceWith("open_external_link", {
      url: "https://docs.github.com/copilot/how-tos/copilot-cli",
    });
  });

  it("both install links are focusable native buttons that cannot navigate the page", () => {
    for (const [provider, name] of INSTALL_LINKS) {
      const { container, unmount } = renderNotInstalled(provider);
      const control = screen.getByRole("button", { name });

      control.focus();

      expect(control).toHaveFocus();
      expect(control.tagName).toBe("BUTTON");
      expect(control).toHaveAttribute("type", "button");
      expect(container.querySelector("a, [href], form")).toBeNull();
      unmount();
    }
  });

  it("publishes the install address to the shared status when the browser cannot be opened", async () => {
    for (const [provider, name, url] of INSTALL_LINKS) {
      callBackendMock.mockRejectedValueOnce({ kind: "open_failed", message: "no browser" });
      const { unmount } = renderNotInstalled(provider);

      fireEvent.click(screen.getByRole("button", { name }));

      await waitFor(() =>
        expect(getAppStatus()?.authorMessage).toBe(
          `Emend couldn’t complete the requested action. ${url}`,
        ),
      );
      expect(screen.queryByRole("alert")).not.toBeInTheDocument();
      unmount();
    }
  });

  it("choosing an install link clears the prior status and reports that a request started", () => {
    const onClaimStatusRegion = vi.fn();
    setUserAppStatus("An older requested-action status.");
    render(
      <ul>
        <ProviderChip
          entry={{ provider: "claude_code", state: "not_installed" }}
          onClaimStatusRegion={onClaimStatusRegion}
        />
      </ul>,
    );

    fireEvent.click(screen.getByRole("button", { name: "Get Claude Code" }));

    expect(getAppStatus()).toBeNull();
    expect(onClaimStatusRegion).toHaveBeenCalledOnce();
  });
});

describe("ProviderChip", () => {
  it("not_installed shows a distinct label and a Get-it install control", () => {
    const entry: ProviderStatusEntry = { provider: "claude_code", state: "not_installed" };
    render(
      <ul>
        <ProviderChip entry={entry} />
      </ul>,
    );

    expect(screen.getByText("Claude Code — not installed")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Get Claude Code" })).toBeInTheDocument();
  });

  it("installed_signed_out is visibly and textually distinct from not_installed", () => {
    const entry: ProviderStatusEntry = { provider: "copilot", state: "installed_signed_out" };
    render(
      <ul>
        <ProviderChip entry={entry} />
      </ul>,
    );

    expect(screen.getByText("Copilot CLI — installed, not signed in")).toBeInTheDocument();
    expect(screen.queryByText(/not installed/)).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Guide me through sign-in" })).toBeInTheDocument();
  });

  it("signed_in shows the account and a checkmark", () => {
    const entry: ProviderStatusEntry = {
      provider: "claude_code",
      state: "signed_in",
      account: "cj@example.com",
    };
    render(
      <ul>
        <ProviderChip entry={entry} />
      </ul>,
    );

    expect(screen.getByText("Claude Code — signed in as cj@example.com")).toBeInTheDocument();
    expect(screen.getByText("✓")).toBeInTheDocument();
  });

  it("signed_in with no reported account still reads as signed in", () => {
    const entry: ProviderStatusEntry = { provider: "copilot", state: "signed_in", account: null };
    render(
      <ul>
        <ProviderChip entry={entry} />
      </ul>,
    );

    expect(screen.getByText("Copilot CLI — signed in")).toBeInTheDocument();
  });

  it("Guide me through sign-in reveals the exact CLI command — never spawning anything itself", () => {
    const entry: ProviderStatusEntry = { provider: "claude_code", state: "installed_signed_out" };
    render(
      <ul>
        <ProviderChip entry={entry} />
      </ul>,
    );

    expect(screen.queryByText("claude auth login")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Guide me through sign-in" }));

    expect(screen.getByText("claude auth login")).toBeInTheDocument();
  });

  it("Copy command writes the CLI's own login command to the clipboard", async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.assign(navigator, { clipboard: { writeText } });
    const entry: ProviderStatusEntry = { provider: "copilot", state: "installed_signed_out" };
    render(
      <ul>
        <ProviderChip entry={entry} />
      </ul>,
    );

    fireEvent.click(screen.getByRole("button", { name: "Guide me through sign-in" }));
    fireEvent.click(screen.getByRole("button", { name: "Copy command" }));

    expect(writeText).toHaveBeenCalledWith("copilot login");
    await screen.findByRole("button", { name: "Copied" });
  });
});
