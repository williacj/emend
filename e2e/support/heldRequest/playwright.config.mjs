// ABOUTME: Config for the one-case child run that page-load-diagnostics.spec.mjs drives (#364).
// ABOUTME: Its short test timeout is that run's own; the suite's is in the root playwright.config.mjs.
import { defineConfig, devices } from "@playwright/test";
import { chromiumLaunchOptions } from "../chromiumLaunchOptions.mjs";

export default defineConfig({
  testDir: ".",
  testMatch: "heldRequest.case.mjs",
  timeout: 10_000,
  workers: 1,
  retries: 0,
  reporter: "list",
  use: { ...devices["Desktop Chrome"], launchOptions: chromiumLaunchOptions() },
});
