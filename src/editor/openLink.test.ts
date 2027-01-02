// ABOUTME: What each kind of link address does (ux-design §2 "Links", #492): the browser, a tab, or
// ABOUTME: a sentence in the status region, and which backend command each one reaches.
import { beforeEach, describe, expect, it, vi } from "vitest";
import { getAppStatus, setUserAppStatus } from "../stores/appStatus";
import { openDocumentLink } from "./openLink";

const callBackendMock = vi.fn();
vi.mock("../backend", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../backend")>()),
  callBackend: (...args: unknown[]) => callBackendMock(...args),
}));

const openDocument = vi.fn();
const ONLY = "Emend opens only web links and documents in this project.";
const OUTSIDE =
  "That file is outside the open project. Open its folder as a project to edit it in Emend.";

const follow = (address: string, documentPath: string | null = "notes/a.md") =>
  openDocumentLink({ root: "/p", documentPath, address, openDocument, isCurrent: () => true });

const status = () => getAppStatus()?.authorMessage ?? null;

beforeEach(() => {
  callBackendMock.mockReset();
  openDocument.mockReset();
  setUserAppStatus(null);
});

describe("editor/openLink (#492)", () => {
  it("a web link goes to the browser and opens no tab", async () => {
    for (const url of ["http://a.example", "HTTPS://a.example/b#c"]) {
      callBackendMock.mockClear();
      await follow(url);
      expect(callBackendMock).toHaveBeenCalledExactlyOnceWith("open_web_link", { url });
      expect(openDocument).not.toHaveBeenCalled();
      expect(status()).toBeNull();
    }
  });

  async function expectOnlyWebAndDocuments(addresses: string[]) {
    for (const address of addresses) {
      setUserAppStatus(null);
      await follow(address);
      expect({ address, status: status() }).toEqual({ address, status: ONLY });
    }
    expect(callBackendMock).not.toHaveBeenCalled();
    expect(openDocument).not.toHaveBeenCalled();
  }

  it("a mailto, file or heading-only link opens nothing and says what Emend opens", () =>
    expectOnlyWebAndDocuments([
      "mailto:a@b.example", "file:///etc/hosts", "ftp://a.example", "data:text/plain,x",
      "#heading", "//a.example/x", "",
    ]));

  it("a file address that names a project document is refused", () =>
    expectOnlyWebAndDocuments(["file:///p/a.md", "FILE:a.md"]));

  async function expectResolved(address: string, path: string) {
    callBackendMock.mockReset().mockResolvedValue({ kind: "document", path: "resolved.md" });
    openDocument.mockReset();
    await follow(address);
    expect(callBackendMock).toHaveBeenCalledExactlyOnceWith("resolve_document_link", {
      root: "/p",
      document: "notes/a.md",
      address: path,
    });
    expect(openDocument).toHaveBeenCalledExactlyOnceWith("resolved.md");
    expect(status()).toBeNull();
  }

  it("a link to a project document asks the backend where its path leads and opens that", async () => {
    await expectResolved("b.md", "b.md");
    await expectResolved("my%20notes.md", "my notes.md");
    await expectResolved("100%.md", "100%.md");
    await expectResolved("C:\\docs\\b.md", "C:\\docs\\b.md");
  });

  it("a link that also names a heading opens the document", () =>
    expectResolved("../other.md#a-heading", "../other.md"));

  async function expectRefused(target: object, message: string) {
    callBackendMock.mockResolvedValue(target);
    await follow("x.md");
    expect(status()).toBe(message);
    expect(openDocument).not.toHaveBeenCalled();
  }

  it("a link to a missing project document says it could not be found and opens no tab", () =>
    expectRefused(
      { kind: "missing", path: "notes/gone.md" },
      "Emend couldn’t find notes/gone.md in this project.",
    ));

  it("a link to a project file that is not a document is refused with the reason", () =>
    expectRefused(
      { kind: "not_document", reason: "why." },
      "Emend couldn’t complete the requested action. why.",
    ));

  it("a link to a file outside the project says to open its folder as a project", () =>
    expectRefused({ kind: "outside" }, OUTSIDE));

  it("a browser that cannot be opened is stated in the status region", async () => {
    callBackendMock.mockRejectedValue({ kind: "open_failed" });
    await follow("https://a.example");
    expect(status()).toBe("Emend couldn’t complete the requested action. Try again.");
  });

  it("drops an answer that arrives after the project changed", async () => {
    callBackendMock.mockResolvedValue({ kind: "document", path: "b.md" });
    await openDocumentLink({
      root: "/p", documentPath: null, address: "b.md", openDocument, isCurrent: () => false,
    });
    expect(openDocument).not.toHaveBeenCalled();
  });

  it("clears an earlier message when the next link opens", async () => {
    setUserAppStatus("old");
    await follow("https://a.example");
    expect(status()).toBeNull();
  });
});
