// ABOUTME: Coverage for the e2e Chromium launch options: Windows port randomization (#72), Linux desktop variables (#360).
// ABOUTME: Reads what Playwright really passes a browser, by launching a stand-in executable that exits at once.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { chmodSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { chromium } from "@playwright/test";
import { chromiumLaunchOptions } from "../e2e/support/chromiumLaunchOptions.mjs";

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

/**
 * The argv Playwright passes to the browser for these launch options. The executable is Node, which
 * rejects Chromium's switches and exits, so the launch fails at once and its error carries
 * Playwright's own `<launching>` log line. No browser needs to be installed.
 */
async function playwrightLaunchArgv(launchOptions = {}) {
  let message;
  try {
    const browser = await chromium.launch({
      ...launchOptions,
      executablePath: process.execPath,
      timeout: 30_000,
    });
    await browser.close();
  } catch (error) {
    message = error.message;
  }
  const line = message?.split("\n").find((l) => l.startsWith("<launching> "));
  assert.ok(line, `no <launching> line in the launch error:\n${message}`);
  // Chromium's switches contain no spaces. The per-launch profile directory differs on each run and
  // may contain spaces (a spaced temporary directory), so it is cut out up to the next switch.
  return line
    .slice("<launching> ".length + process.execPath.length + 1)
    .replace(/--user-data-dir=.*?(?= --|$)/, "")
    .split(" ")
    .filter((arg) => arg !== "");
}

function disableFeaturesSwitches(argv) {
  return argv.filter((arg) => arg.startsWith("--disable-features="));
}

function namesOf(featureSwitch) {
  return featureSwitch.slice("--disable-features=".length).split(",");
}

/**
 * The resolved Playwright config's chromium launch options, with `process.platform` forced. `args` are
 * added to the runner's command line, and `startedWith` is the environment the config load sees.
 * `marked` is the environment the load leaves behind, which Playwright's workers inherit.
 */
function loadConfig(platform, { args = [], startedWith = process.env } = {}) {
  const env = { ...startedWith };
  delete env.EMEND_E2E_VITE_PORT;
  delete env.EMEND_E2E_TEST_DRIVER_PORT;
  delete env.EMEND_E2E_TEST_DRIVER_URL;
  const result = spawnSync(
    process.execPath,
    [
      "--input-type=module",
      "--eval",
      `Object.defineProperty(process, "platform", { value: ${JSON.stringify(platform)} });
       process.argv.push(...${JSON.stringify(args)});
       const config = (await import("./playwright.config.mjs")).default;
       const project = config.projects.find((p) => p.name === "chromium");
       const launchOptions = project.use.launchOptions ?? {};
       process.stdout.write(JSON.stringify({ launchOptions, marked: process.env }));`,
    ],
    { cwd: repoRoot, encoding: "utf8", env },
  );
  assert.equal(result.status, 0, result.stderr);
  return JSON.parse(result.stdout);
}

function configLaunchOptions(platform) {
  return loadConfig(platform).launchOptions;
}

test("on Windows the e2e Chromium gets one disable-features switch holding Playwright's list and TcpPortRandomizationWin (#72)", async () => {
  const [playwrightSwitch] = disableFeaturesSwitches(await playwrightLaunchArgv());
  assert.ok(playwrightSwitch, "Playwright passes its own --disable-features by default");

  const argv = await playwrightLaunchArgv(configLaunchOptions("win32"));
  const switches = disableFeaturesSwitches(argv);

  assert.equal(switches.length, 1, switches.join("\n"));
  assert.deepEqual(
    new Set(namesOf(switches[0])),
    new Set([...namesOf(playwrightSwitch), "TcpPortRandomizationWin"]),
  );
});

test("on macOS and Linux the e2e Chromium launches with Playwright's default switches unchanged (#72)", async () => {
  const defaults = await playwrightLaunchArgv();
  for (const platform of ["darwin", "linux"]) {
    assert.deepEqual(await playwrightLaunchArgv(configLaunchOptions(platform)), defaults, platform);
  }
});

test("the argv read holds when the temporary directory has spaces in its path (#72)", async () => {
  const spaced = mkdtempSync(path.join(os.tmpdir(), "emend spaced tmp "));
  const saved = { TMPDIR: process.env.TMPDIR, TEMP: process.env.TEMP, TMP: process.env.TMP };
  const defaults = await playwrightLaunchArgv();
  try {
    Object.assign(process.env, { TMPDIR: spaced, TEMP: spaced, TMP: spaced });
    assert.deepEqual(await playwrightLaunchArgv(), defaults);
  } finally {
    for (const [key, value] of Object.entries(saved)) {
      if (value === undefined) delete process.env[key];
      else process.env[key] = value;
    }
    rmSync(spaced, { recursive: true, force: true });
  }
});

test("off Windows the launch options never read Playwright's source (#72)", () => {
  const unreadable = () => {
    throw new Error("read off Windows");
  };
  assert.deepEqual(chromiumLaunchOptions({ platform: "darwin", readPlaywrightSource: unreadable }), {});
  const linux = chromiumLaunchOptions({ platform: "linux", readPlaywrightSource: unreadable });
  assert.deepEqual(Object.keys(linux), ["env"]);
});

const WITHHELD = ["DISPLAY", "WAYLAND_DISPLAY", "PULSE_SERVER"];

/** A small environment holding the three withheld variables and others the browser must still get. */
function startedEnvironment(extra = {}) {
  return {
    PATH: process.env.PATH,
    HOME: os.homedir(),
    DISPLAY: ":0",
    WAYLAND_DISPLAY: "wayland-0",
    PULSE_SERVER: "unix:/mnt/wslg/PulseServer",
    XDG_RUNTIME_DIR: "/run/user/1000",
    EMEND_PROBE: "kept, with spaces = and equals",
    EMEND_PROBE_EMPTY: "",
    ...extra,
  };
}

/** The environment of the process Playwright starts as the browser: a script that records its own. */
async function browserProcessEnvironment(launchOptions) {
  const directory = mkdtempSync(path.join(os.tmpdir(), "emend-browser-env-"));
  try {
    const executable = path.join(directory, "browser.sh");
    const record = path.join(directory, "environment");
    writeFileSync(executable, `#!/bin/sh\nenv > '${record}'\n`);
    chmodSync(executable, 0o755);
    await assert.rejects(chromium.launch({ ...launchOptions, executablePath: executable, timeout: 30_000 }));
    const lines = readFileSync(record, "utf8").split("\n").filter(Boolean);
    return Object.fromEntries(
      lines.map((line) => [line.slice(0, line.indexOf("=")), line.slice(line.indexOf("=") + 1)]),
    );
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
}

test(
  "on Linux the headless browser gets every variable but the three desktop server ones (#360)",
  { skip: process.platform === "win32" && "the stand-in browser is a shell script" },
  async () => {
    const startedWith = startedEnvironment();
    const { launchOptions } = loadConfig("linux", { startedWith });

    const received = await browserProcessEnvironment(launchOptions);

    for (const [name, value] of Object.entries(startedWith)) {
      assert.equal(received[name], WITHHELD.includes(name) ? undefined : value, name);
    }
  },
);

// The variables the config itself sets for the run, which the browser inherits with the rest.
const RUN_VARIABLES = ["EMEND_E2E_TEST_DRIVER_PORT", "EMEND_E2E_TEST_DRIVER_URL", "EMEND_E2E_VITE_PORT"];

test("on macOS and Windows the e2e Chromium inherits the runner's environment headed or not (#360)", () => {
  for (const platform of ["darwin", "win32"]) {
    for (const args of [[], ["--headed"]]) {
      const label = `${platform} ${args.join(" ")}`;
      const startedWith = startedEnvironment();
      const { launchOptions, marked } = loadConfig(platform, { args, startedWith });
      // With no `env` of its own, the browser inherits what the config load leaves in `process.env`.
      assert.equal("env" in launchOptions, false, label);
      for (const [name, value] of Object.entries(startedWith)) assert.equal(marked[name], value, `${label} ${name}`);
      const added = Object.keys(marked).filter((name) => name.startsWith("EMEND_") && !(name in startedWith));
      assert.deepEqual(added.sort(), RUN_VARIABLES, label);
    }
  }
});

test("on Linux a visible browser keeps the variables it needs to open a window (#360)", () => {
  const headedRunner = loadConfig("linux", { args: ["--headed"], startedWith: startedEnvironment() });
  assert.equal("env" in headedRunner.launchOptions, false, "--headed, in the runner");
  // A worker loads the config again, without the runner's command line.
  const headedWorker = loadConfig("linux", { startedWith: headedRunner.marked });
  assert.equal("env" in headedWorker.launchOptions, false, "--headed, in a worker");

  // PWDEBUG opens the Inspector beside a visible browser, and `--debug` sets it before the config loads.
  const inspected = loadConfig("linux", { startedWith: startedEnvironment({ PWDEBUG: "1" }) });
  assert.equal("env" in inspected.launchOptions, false, "PWDEBUG=1");
  for (const PWDEBUG of ["0", "false", "console"]) {
    const headless = loadConfig("linux", { startedWith: startedEnvironment({ PWDEBUG }) });
    assert.equal("env" in headless.launchOptions, true, `PWDEBUG=${PWDEBUG} stays headless`);
  }
});

const listSource = (entries) => `
    disabledFeatures = [
      ${entries}
    ].filter(Boolean);
    chromiumSwitches = (options) => [
      "--disable-features=" + disabledFeatures.join(","),
    ];`;

const unreadableSources = [
  [
    "a missing Playwright bundle",
    () => {
      throw Object.assign(new Error("ENOENT: no such file, open 'coreBundle.js'"), { code: "ENOENT" });
    },
    /coreBundle\.js/,
  ],
  ["a bundle without the disabledFeatures list", () => "var unrelated = [];", /disabledFeatures/],
  ["an empty disabledFeatures list", () => listSource("// nothing"), /empty/],
  [
    "a list entry that is not a plain string",
    () => listSource(`"Translate",\n      process.platform === "win32" ? "Other" : ""`),
    /not a plain string/,
  ],
  [
    "a bundle that builds its switch another way",
    () => listSource(`"Translate"`).replace('"--disable-features=" + disabledFeatures.join(",")', "x"),
    /switch/,
  ],
];

test("on Windows an unreadable or empty Playwright list fails loudly instead of being dropped (#72)", () => {
  for (const [label, readPlaywrightSource, cause] of unreadableSources) {
    assert.throws(
      () => chromiumLaunchOptions({ platform: "win32", readPlaywrightSource }),
      (error) => /#72/.test(error.message) && cause.test(error.message),
      label,
    );
  }
});
