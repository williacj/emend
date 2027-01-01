// ABOUTME: This repository's Rigger config: the board it works, the roles it dispatches, the
// ABOUTME: kinds of work it binds, and the steps that provision a card.

// This file is L4, the consumer's own layer, so it is the repository's rather than the engine's.
// It declares the extension points Rigger's architecture marks as the consumer's, in the spelling
// that document's published config shape gives them, and Rigger refuses any declaration it does
// not offer. The board is Emend's Projects board, number 13; run `rigger doctor` after any change
// here.
export default {
  repo: 'williacj/emend',
  board: { project: 13, columns: { ready: 'Ready', coding: 'Coding', review: 'Review', owner: 'Owner', done: 'Done' }, priority: { field: 'Priority', options: ['High', 'Normal', 'Low'] } },
  // One card at a time: two cards' suites at once stall the engine host's disk, and browser tests
  // then run out of time.
  concurrency: 1,
  // The engine's workspaces live apart from the hand worktrees in ../emend-worktrees (the default
  // root), so the engine and a person never share one.
  worktrees: { root: '../emend-engine-worktrees', topic: 'rigger-{number}' },
  roles: {
    engineer: { agent: '.claude/agents/engineer.md', provider: 'claude', tier: 'standard' },
    reviewer: { agent: '.claude/agents/reviewer.md', provider: 'claude', tier: 'high' },
    pm: { agent: '.claude/agents/pm.md', provider: 'claude', tier: 'high' },
    pmReviewer: { agent: '.claude/agents/pm-reviewer.md', provider: 'claude', tier: 'high' },
    architect: { agent: '.claude/agents/architect.md', provider: 'claude', tier: 'high' },
  },
  // Every agent judge runs on the other provider from its kind's maker, so a second model reads
  // the work (#77). Each judge's `provider` maps the maker's provider to the judge's, as Rigger's
  // ARCHITECTURE.md, "Extension points", gives the rule. The owner has no provider.
  kinds: {
    // One judge. `rounds` omitted, so the default of three applies (`R-LOOP-9`).
    change: {
      select: { labels: ['type:change'] },
      maker: 'engineer',
      judges: [{ role: 'reviewer', provider: { claude: 'codex', codex: 'claude' } }],
      provisioning: ['npm-ci', 'e2e-browser', 'cargo-build'],
    },
    // A requirements proposal: the PM makes it, a panel of agent judges rules concurrently, and
    // the owner rules last. The PM reviewer reads it as product requirements (#17).
    spec: {
      select: { labels: ['type:spec'] },
      maker: 'pm',
      judges: [
        { role: 'reviewer', provider: { claude: 'codex', codex: 'claude' } },
        { role: 'pmReviewer', provider: { claude: 'codex', codex: 'claude' } },
        { role: 'engineer', provider: { claude: 'codex', codex: 'claude' } },
        { role: 'architect', provider: { claude: 'codex', codex: 'claude' } },
        'owner',
      ],
      rounds: 2,
      // A proposal changes documents, so its workspaces skip the Rust build.
      provisioning: ['npm-ci'],
    },
    // A change to docs/tech-design.md: the architect makes it, the reviewer judges it, and the
    // owner rules last (#16). It changes documents, so its workspaces skip the Rust build.
    'tech-design': {
      select: { labels: ['type:tech-design'] },
      maker: 'architect',
      judges: [{ role: 'reviewer', provider: { claude: 'codex', codex: 'claude' } }, 'owner'],
      provisioning: ['npm-ci'],
    },
  },
  // A card carrying this label is an epic: no kind selects it, whatever else it carries, so Rigger
  // never pulls it (`R-SCHED-11`). No kind may select this label itself.
  epicLabel: 'type:epic',
  // Rigger never starts a maker on a card carrying this label: a person does the work, such as a
  // change under .claude/, which a headless maker cannot write. Its judges still run.
  handLabels: ['hand-work'],
  provisioning: {
    'npm-ci': { run: 'npm ci', required: true },
    // The browser suite's Chromium, at the version package-lock.json asks for. Workspaces share one
    // download. It is not required, so a failed download never closes admission.
    'e2e-browser': { run: 'npx playwright install chromium', timeout: 600000 },
    // The Cargo workspace lives in src-tauri/, so the build runs there. It is not required: a
    // judge provisions the pull request's head, and a head that does not compile is the work's
    // failure for the judge to rule on, not an environment failure that closes admission.
    // 45 minutes: three concurrent cold builds took up to 11.7 minutes here, and a cold whisper.cpp
    // build reached 30 minutes on a loaded host (#14), the default step timeout.
    'cargo-build': { run: 'cargo build --workspace', cwd: 'src-tauri', timeout: 2700000 },
  },
  escalate: { 'recorded-decision': 'owner', critical: 'owner', ambiguous: 'owner' },
  // Rigger copies its event stream to refs/rigger/events in this repository (M8 step 5; #15).
  telemetry: { push: true },
};
