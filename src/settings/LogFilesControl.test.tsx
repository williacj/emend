// @vitest-environment jsdom
// ABOUTME: Covers `Show log files` on the mounted Settings dialog: its place, the exact words for
// ABOUTME: each case, focus and announcement, and that it hands the backend nothing.
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { DEFAULT_SETTINGS } from "./ipc";

const callBackendMock = vi.fn();
const getSettingsMock = vi.fn();
const patchSettingsMock = vi.fn();
vi.mock("../backend", async (importActual) => ({
  ...(await importActual<typeof import("../backend")>()),
  callBackend: (...args: unknown[]) => callBackendMock(...args),
}));
vi.mock("./ipc", async (importActual) => ({
  ...(await importActual<typeof import("./ipc")>()),
  getSettings: () => getSettingsMock(),
  patchSettings: (...args: unknown[]) => patchSettingsMock(...args),
}));
vi.mock("../stores/driverEvents", () => ({
  listenForBackendEvent: () => Promise.resolve(() => {}),
}));
vi.mock("./VoiceSettingsSection", () => ({
  VoiceSettingsSection: () => <h2>Voice</h2>,
}));

const { SettingsDialog } = await import("./SettingsDialog");
const { resetSettingsStoreForTests } = await import("./store");

const SENTENCE =
  "Log files record what Emend has done on this computer, such as when an agent run started or failed. Check them before you send them to anyone.";
const NONE = "There are no log files yet.";
const CANNOT = "Emend couldn’t show the log folder. You can try opening it yourself:";
const PATH = "/Users/writer/Library/Application Support/com.emend.desktop/logs";

async function openDialog(platform: "win" | "mac" = "win") {
  const view = render(
    <SettingsDialog
      themeMode="system"
      onThemeModeChange={vi.fn()}
      platform={platform}
      onClose={vi.fn()}
    />,
  );
  await screen.findByRole("checkbox", { name: "Autosave" });
  return view;
}

const button = () => screen.getByRole("button", { name: "Show log files" });
const message = () => screen.getByTestId("log-files-message");

// A click that focuses nothing by itself, as a mouse click on a button is in macOS WebKit.
async function use() {
  await act(async () => {
    fireEvent.click(button());
  });
}

describe("settings/LogFilesControl", () => {
  beforeEach(() => {
    resetSettingsStoreForTests();
    callBackendMock.mockReset().mockResolvedValue({ kind: "shown" });
    getSettingsMock.mockReset().mockResolvedValue(DEFAULT_SETTINGS);
    patchSettingsMock.mockReset();
  });

  it("puts Show log files and its sentence after the last General row on both platforms", async () => {
    const follows = (first: Element, second: Element) =>
      Boolean(first.compareDocumentPosition(second) & Node.DOCUMENT_POSITION_FOLLOWING);
    for (const platform of ["win", "mac"] as const) {
      const view = await openDialog(platform);

      expect(button()).toHaveAccessibleDescription(SENTENCE);
      expect(screen.getByText(SENTENCE)).toBeVisible();
      expect(
        follows(screen.getByRole("checkbox", { name: "Reveal markup at cursor" }), button()),
      ).toBe(true);
      expect(follows(button(), screen.getByRole("heading", { name: "Voice" }))).toBe(true);
      view.unmount();
    }
  });

  it("asks the backend to show the log folder with no path, saves nothing, and says nothing", async () => {
    await openDialog();

    await use();

    expect(callBackendMock).toHaveBeenCalledExactlyOnceWith("show_log_folder", {});
    expect(patchSettingsMock).not.toHaveBeenCalled();
    expect(message()).toBeEmptyDOMElement();
    expect(button()).toHaveFocus();
    expect(screen.getByRole("dialog", { name: "Settings" })).toBeInTheDocument();
  });

  it("announces that there are no log files and keeps focus on the button", async () => {
    callBackendMock.mockResolvedValue({ kind: "no_log_files" });
    await openDialog();
    const region = message();
    expect(region).toHaveAttribute("aria-live", "polite");
    expect(region).toHaveAttribute("aria-atomic", "true");
    expect(region).toBeEmptyDOMElement();

    await use();

    expect(message()).toBe(region);
    expect(region.textContent).toBe(NONE);
    expect(button()).toHaveFocus();
    expect(screen.getByRole("dialog", { name: "Settings" })).toBeInTheDocument();
  });

  it("gives the full path on its own line and then the failure's own text, last and verbatim", async () => {
    callBackendMock.mockRejectedValue({ path: PATH, message: "  no file  manager\nhere \n" });
    await openDialog();

    await use();

    const lines = Array.from(message().children, (line) => line.textContent);
    expect(lines).toEqual([CANNOT, PATH, "  no file  manager\nhere \n"]);
    expect(button()).toHaveFocus();
    expect(screen.getByRole("dialog", { name: "Settings" })).toBeInTheDocument();
  });

  it("puts nothing after the path when the failure has no text of its own", async () => {
    callBackendMock.mockRejectedValue({ path: PATH, message: "" });
    await openDialog();

    await use();

    const lines = Array.from(message().children, (line) => line.textContent);
    expect(lines).toEqual([CANNOT, PATH]);
  });

  it("removes the message when the button is used again", async () => {
    callBackendMock.mockResolvedValueOnce({ kind: "no_log_files" });
    let answer: (value: unknown) => void = () => {};
    callBackendMock.mockImplementationOnce(() => new Promise((resolve) => (answer = resolve)));
    await openDialog();
    await use();

    await use();
    expect(message()).toBeEmptyDOMElement();
    await act(async () => answer({ kind: "no_log_files" }));

    expect(message().textContent).toBe(NONE);
  });

  it("removes the message when Settings closes", async () => {
    callBackendMock.mockResolvedValue({ kind: "no_log_files" });
    const first = await openDialog();
    await use();
    first.unmount();

    await openDialog();

    expect(message()).toBeEmptyDOMElement();
  });

  it("is a button the keyboard reaches and activates", async () => {
    await openDialog();
    const control = button();

    expect(control.tagName).toBe("BUTTON");
    expect(control).toHaveAttribute("type", "button");
    expect(control).toBeEnabled();
    expect(control).not.toHaveAttribute("tabindex");
    control.focus();
    // The browser turns Enter and Space on a button into its click unless a handler prevents it.
    expect(fireEvent.keyDown(control, { key: "Enter" })).toBe(true);
    expect(fireEvent.keyDown(control, { key: " " })).toBe(true);
    expect(fireEvent.keyUp(control, { key: " " })).toBe(true);
  });

  it("is usable while Settings cannot load its values", async () => {
    getSettingsMock.mockRejectedValue(new Error("unreadable"));
    render(<SettingsDialog themeMode="system" onThemeModeChange={vi.fn()} onClose={vi.fn()} />);
    await screen.findByRole("alert");

    await use();

    expect(callBackendMock).toHaveBeenCalledExactlyOnceWith("show_log_folder", {});
  });

  it("is usable after Settings fails to save a value", async () => {
    patchSettingsMock.mockRejectedValue(new Error("disk full"));
    await openDialog();
    fireEvent.click(screen.getByRole("checkbox", { name: "Reveal markup at cursor" }));
    await waitFor(() => expect(screen.getByRole("alert")).toHaveTextContent("disk full"));

    await use();

    expect(callBackendMock).toHaveBeenCalledExactlyOnceWith("show_log_folder", {});
  });
});
