// ABOUTME: A case that must time out: its page asks for a script the server never answers (#364).
// ABOUTME: Not a suite test; only page-load-diagnostics.spec.mjs runs it, and reads its failure output.
import { test } from "../test.mjs";

test("a page whose load never fires", async ({ page }) => {
  await page.goto(process.env.EMEND_HELD_PAGE_URL);
});
