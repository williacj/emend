// ABOUTME: A `page.goto` that times out must say what never loaded (#364).
// ABOUTME: Drives a real browser, in a child Playwright run, against a server that holds one request.
import { spawn } from "node:child_process";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import { expect, test } from "./support/test.mjs";

const playwrightCli = createRequire(import.meta.url).resolve("@playwright/test/cli");
const childConfig = fileURLToPath(new URL("./support/heldRequest/playwright.config.mjs", import.meta.url));

/** Runs the child case and resolves with its exit code and everything it printed. */
function runHeldRequestCase(pageURL, outputDir) {
  return new Promise((resolve, reject) => {
    const child = spawn(
      process.execPath,
      [playwrightCli, "test", "--config", childConfig, "--output", outputDir],
      { env: { ...process.env, EMEND_HELD_PAGE_URL: pageURL, FORCE_COLOR: "0" } },
    );
    let output = "";
    child.stdout.on("data", (chunk) => (output += chunk));
    child.stderr.on("data", (chunk) => (output += chunk));
    child.on("error", reject);
    child.on("close", (code) => resolve({ code, output }));
  });
}

test("a page.goto timeout names the path of the request that was never answered (#364)", async ({}, testInfo) => {
  // The child run spends its whole test timeout waiting, on top of starting Playwright and Chromium.
  test.setTimeout(60_000);
  const requested = [];
  const server = createServer((request, response) => {
    requested.push(request.url);
    if (request.url === "/held/never-answered.js") return; // Held open, so `load` never fires.
    response.setHeader("content-type", "text/html");
    response.end('<!doctype html><link rel="icon" href="data:,"><script src="/held/never-answered.js"></script>');
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  try {
    const pageURL = `http://127.0.0.1:${server.address().port}/`;
    const { code, output } = await runHeldRequestCase(pageURL, testInfo.outputPath("child"));

    expect(requested, output).toContain("/held/never-answered.js");
    expect(code, output).toBe(1);
    expect(output).toContain("page.goto");
    expect(output).toContain("/held/never-answered.js");
  } finally {
    server.closeAllConnections();
    await new Promise((resolve) => server.close(resolve));
  }
});
