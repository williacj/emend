// ABOUTME: The `test` every e2e spec imports: Playwright's, plus diagnostics on the `page` fixture.
// ABOUTME: A `page.goto` that fails names the URL paths of the requests still unanswered (#364).
import { expect, test as base } from "@playwright/test";

export { expect };

export const test = base.extend({
  page: async ({ page }, use) => {
    const unanswered = new Set();
    page.on("request", (request) => unanswered.add(request));
    page.on("requestfinished", (request) => unanswered.delete(request));
    page.on("requestfailed", (request) => unanswered.delete(request));

    // Playwright's own timeout error names only the URL navigated to, not what `load` waits on.
    const goto = page.goto.bind(page);
    page.goto = async (...args) => {
      try {
        return await goto(...args);
      } catch (error) {
        // Paths only: a query string can be long and is not needed to say what never loaded.
        const paths = [...unanswered].map((request) => new URL(request.url()).pathname);
        if (paths.length > 0) error.message += `\nRequests still unanswered: ${paths.join(", ")}`;
        throw error;
      }
    };

    await use(page);
  },
});
