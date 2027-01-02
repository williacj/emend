// ABOUTME: Opens what a link's address names (ux-design §2 "Links"): the browser for a web address,
// ABOUTME: a tab for a project document, and otherwise a sentence in the shell's status region.
import { errorDetail, formatActionFailure } from "../backend";
import { beginAppStatusRequest, setUserAppStatus } from "../stores/appStatus";
import { openWebLink, resolveDocumentLink } from "./ipc";

const NOT_OPENED = "Emend opens only web links and documents in this project.";
const OUTSIDE =
  "That file is outside the open project. Open its folder as a project to edit it in Emend.";

/** A URL scheme. One letter is a Windows drive, not a scheme. */
const SCHEME = /^([a-z][a-z0-9+.-]+):/i;

export interface LinkRequest {
  root: string;
  /** The linking document's project-relative path; `null` while it is untitled. */
  documentPath: string | null;
  address: string;
  openDocument(path: string): void;
  /** Whether `root` is still the open project when the backend answers. */
  isCurrent(): boolean;
}

/** The file path a relative or absolute address names, without the heading it may also name. */
function filePath(address: string): string {
  return address.split("#", 1)[0].replace(/(?:%[0-9a-f]{2})+/gi, (encoded) => {
    try {
      return decodeURIComponent(encoded);
    } catch {
      return encoded;
    }
  });
}

export async function openDocumentLink(request: LinkRequest): Promise<void> {
  const { root, documentPath, address } = request;
  beginAppStatusRequest();
  const scheme = SCHEME.exec(address)?.[1].toLowerCase();
  const web = scheme === "http" || scheme === "https";
  // `//host/…` borrows the page's scheme: it is a network address, not a path.
  const path = scheme || address.startsWith("//") ? "" : filePath(address);
  if (!web && path === "") {
    setUserAppStatus(NOT_OPENED);
    return;
  }
  try {
    if (web) {
      await openWebLink(address);
      return;
    }
    const target = await resolveDocumentLink(root, documentPath, path);
    if (!request.isCurrent()) return;
    switch (target.kind) {
      case "document":
        request.openDocument(target.path);
        return;
      case "missing":
        setUserAppStatus(`Emend couldn’t find ${target.path} in this project.`);
        return;
      case "not_document":
        setUserAppStatus(formatActionFailure(target.reason));
        return;
      case "outside":
        setUserAppStatus(OUTSIDE);
    }
  } catch (error) {
    setUserAppStatus(formatActionFailure(errorDetail(error)));
  }
}
