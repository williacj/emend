// ABOUTME: What a failed save check prints (#462): the file, the editor, focus, the unsaved mark, the
// ABOUTME: messages on screen, and each document read and save the page sent while the test typed.

const DOCUMENT_COMMANDS = ["open_document", "save_document"];

/** The command a POST to the test driver names, or `null` for any request not recorded here. */
function documentCommand(request) {
  if (request.method() !== "POST") return null;
  return DOCUMENT_COMMANDS.find((command) => request.url().endsWith(`/${command}`)) ?? null;
}

/**
 * Records the document requests `page` sends from this call on, and returns `describe`, which
 * reports them beside what the file and the page hold at the moment it is called.
 */
export function recordSaveEvidence(page, readFile) {
  const startedAt = Date.now();
  const requests = new Map();

  page.on("request", (request) => {
    const command = documentCommand(request);
    if (command) requests.set(request, { command, sentAt: Date.now(), outcome: "still waiting" });
  });
  page.on("response", (response) => {
    const entry = requests.get(response.request());
    if (!entry) return;
    if (response.ok()) {
      entry.outcome = "answered";
      return;
    }
    entry.outcome = `refused (HTTP ${response.status()})`;
    // The body says why. One that cannot be read leaves the status standing on its own.
    response.text().then((body) => { entry.outcome += ` ${body}`; }, () => {});
  });
  page.on("requestfailed", (request) => {
    const entry = requests.get(request);
    if (entry) entry.outcome = `refused (${request.failure()?.errorText ?? "request failed"})`;
  });

  return {
    async describe() {
      const file = readFile();
      const shown = await page.evaluate(() => {
        const visible = (element) => element.checkVisibility({ visibilityProperty: true });
        const name = (element) => {
          if (!element) return "none";
          const attributes = ["class", "role", "aria-label"]
            .filter((attribute) => element.hasAttribute(attribute))
            .map((attribute) => ` ${attribute}=${JSON.stringify(element.getAttribute(attribute))}`);
          return `<${element.tagName.toLowerCase()}${attributes.join("")}>`;
        };
        const content = [...document.querySelectorAll(".cm-content")].find(visible);
        const tab = document.querySelector('[role="tab"][aria-selected="true"]');
        // FR-ED-7's banner and the other integrity banners, the shell's message region, and
        // anything announced as an alert or opened over the editor.
        const messages = [...document.querySelectorAll(
          '.integrity-banner, .shell-status, [role="alert"], [role="alertdialog"], [role="dialog"]',
        )].filter(visible);
        return {
          editor: content?.cmTile?.root?.view?.state.doc.toString() ?? null,
          focus: name(document.activeElement),
          focusInEditor: Boolean(content?.contains(document.activeElement)),
          unsaved: tab?.getAttribute("data-dirty") ?? null,
          messages: messages.map((message) => `${name(message)} ${JSON.stringify(message.innerText)}`),
        };
      });
      const sent = [...requests.values()].map(({ command, sentAt, outcome }) =>
        `  ${new Date(sentAt).toISOString()} (+${sentAt - startedAt}ms) ${command}: ${outcome}`);
      const listed = (lines) => (lines.length > 0 ? `\n${lines.join("\n")}` : " none");
      return [
        `At ${new Date().toISOString()} (+${Date.now() - startedAt}ms after typing started):`,
        `File content: ${JSON.stringify(file)}`,
        `Editor content: ${JSON.stringify(shown.editor)}`,
        `Keyboard focus: ${shown.focus} (${shown.focusInEditor ? "in" : "outside"} the editor)`,
        `Active tab shows unsaved changes: ${shown.unsaved ?? "no active tab"}`,
        `Changed-on-disk or error messages on screen:${listed(shown.messages.map((line) => `  ${line}`))}`,
        `open_document and save_document requests since typing started:${listed(sent)}`,
      ].join("\n");
    },
  };
}
