// ABOUTME: Drives the real .claude/hooks/refuse-reserved-git-commands.mjs with PreToolUse payloads on stdin.
// ABOUTME: Proves it refuses the git and gh spellings AGENTS.md reserves to the owner and lets ordinary ones through.
import test from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const HOOK = join(
  dirname(fileURLToPath(import.meta.url)), "..", ".claude", "hooks", "refuse-reserved-git-commands.mjs",
);
const SHA = "1".repeat(40);
const ZERO = "0".repeat(40);

// The commands below are only ever text in a payload: the hook rules on them and nothing runs them.

const MIRROR_PUSHES = [
  "git push --mirror",
  "git push --mirror origin",
  "git push origin --mirror",
  "git push --mirror https://example.invalid/repo.git",
  "git push --repo=origin --mirror",
  "git push --mir origin",
  "git push --mirror>/dev/null origin",
  "git -C ../elsewhere push --mirror origin",
  "git --attr-source HEAD push --mirror origin",
  "cd ../elsewhere && git push --mirror origin",
  "FOO=1 git push --mirror origin",
  "bash -c 'git push --mirror origin'",
  "sudo -n git push --mirror origin",
  "eval git push --mirror origin",
  "git push>/dev/null --mirror origin",
  "git push &>/dev/null --mirror origin",
  "git >/dev/null push --mirror origin",
  "bash -c >/dev/null 'git push --mirror origin'",
  // Bash removes a backslash and the line feed after it.
  "git \\\n  push --mirror origin",
  "git push --mir\\\nror origin",
  "git -C $(git rev-parse --show-toplevel) push --mirror origin",
  "git push $'--mirror' origin",
];

const PRUNING_PUSHES = [
  "git push --prune",
  "git push --prune origin",
  "git push origin --prune 'refs/heads/*:refs/heads/*'",
  "git push --pru origin",
  "git -C ../elsewhere push -u --prune origin",
  "bash -lc 'git push --prune origin'",
];

const REF_DELETIONS = [
  "git update-ref -d refs/heads/x",
  "git update-ref --delete refs/heads/x",
  `git update-ref -d refs/heads/x ${SHA}`,
  "git update-ref --no-deref -d refs/heads/x",
  "git update-ref -m 'a reason' -d refs/heads/x",
  "git update-ref -0d refs/heads/x",
  "git update-ref -d refs/remotes/origin/x",
  "git update-ref -m '> quoted' -d refs/heads/x",
  "git update-ref $'-d' refs/heads/x",
  `git update-ref $(echo refs/heads/x) ${ZERO}`,
  `git update-ref -m \${WHY:-a reason} refs/heads/x ${ZERO}`,
  // Git deletes a ref whose new value is the null object id.
  `git update-ref refs/heads/x ${ZERO}`,
  `git update-ref -m 'a reason' refs/heads/x ${ZERO} ${SHA}`,
  `git update-ref refs/heads/x '${ZERO}'>/dev/null`,
  `git update-ref refs/heads/x ${ZERO}>/dev/null`,
  `git update-ref 2>/dev/null refs/heads/x ${ZERO}`,
  `git update-ref refs/heads/x 2> /dev/null ${ZERO}`,
  `git update-ref -m '> quoted' refs/heads/x ${ZERO}`,
  `git update-ref>/dev/null refs/heads/x ${ZERO}`,
  "git -C ../elsewhere update-ref -d refs/heads/x",
  "env -u FOO git update-ref -d refs/heads/x",
];

const HOOKS_PATH_SETTINGS = [
  "git config core.hooksPath x",
  "git config --local core.hooksPath x",
  "git config --global core.hooksPath x",
  "git config --system core.hooksPath x",
  "git config --worktree core.hooksPath x",
  "git config core.hooksPath ''",
  "git config CORE.HOOKSPATH x",
  "git config --add core.hooksPath x",
  "git config --replace-all core.hooksPath x",
  "git config --file .git/config core.hooksPath x",
  "git config --fil .git/config core.hooksPath x",
  "git config --file=.git/config core.hooksPath x",
  "git config -f .git/config core.hooksPath x",
  "git config --type path core.hooksPath x",
  // Once git has read the key, the next word is the value however it is spelled.
  "git config core.hooksPath --get",
  "git config >/dev/null core.hooksPath x",
  "git config core.hooksPath x 2>/dev/null",
  "git config set core.hooksPath x",
  "git config set --global core.hooksPath x",
  "git config set --comment why --all core.hooksPath x",
  "git -C ../elsewhere config core.hooksPath x",
  "bash -c 'git config core.hooksPath x'",
  // A quoted or escaped `<` or `>` is text, so each of these passes a value.
  ...["", "--local ", "--global ", "--system ", "--worktree "].flatMap((scope) =>
    ["'<x'", "'>x'", '"<x"', '">x"', "\\<x", "\\>x", "'>'", "'2>x'", "''>/dev/null"].map(
      (value) => `git config ${scope}core.hooksPath ${value}`,
    ),
  ),
  "git config --add core.hooksPath '2>x'",
  "git config --comment '>why' core.hooksPath x",
  "git config set --comment '>why' core.hooksPath '>x'",
  "bash -c \"git config core.hooksPath '<x'\"",
  "bash -c 'git config core.hooksPath \"<x\"'",
  "bash -c 'git config core.hooksPath \\<x'",
  "env -S \"git config core.hooksPath '<x'\"",
  "env -u FOO git config core.hooksPath '<x'",
  "eval \"git config core.hooksPath '<x'\"",
  // Bash ends a word at a redirection, and only unquoted digits before one are its descriptor.
  "git config core.hooksPath x>/dev/null",
  "git config core.hooksPath '2'>/dev/null",
  "git config core.hooksPath \\2>/dev/null",
  "git config core.hooksPath <(echo x)",
  "git config>/dev/null core.hooksPath x",
  "git config --file>/dev/null .git/config core.hooksPath x",
  "git 2>/dev/null config core.hooksPath x",
  "git config \\\n  core.hooksPath x",
  // An expansion is part of the word it stands in, whatever blanks, quotes and operators it holds.
  "git config --file $(git rev-parse --git-dir)/config core.hooksPath x",
  "git config --file `git rev-parse --git-dir`/config core.hooksPath x",
  "git config --file `echo \\`echo a b\\``/config core.hooksPath x",
  "git config --file $(cd a && pwd)/config core.hooksPath x",
  "git config --file $( (cd a; pwd) )/config core.hooksPath x",
  "git config --file $(dirname \"$(echo 'a )')\")/config core.hooksPath x",
  "git config --file $(cat 2>/dev/null <in.txt)/config core.hooksPath x",
  "git config --file $((1 + 2)) core.hooksPath x",
  "git config --file ${DIR:-a b}/config core.hooksPath x",
  "git config --file ${DIR:-'a }' \"b\" $(echo c d)} core.hooksPath x",
  "git config --file \"${DIR:-\"a b\"}/config\" core.hooksPath x",
  "git config --file <(echo a b) core.hooksPath x",
  "git -C $(git rev-parse --show-toplevel) config core.hooksPath x",
  "bash -c 'git config --file $(git rev-parse --git-dir)/config core.hooksPath x'",
  "git config $'core.hooksPath' x",
  "git config $'core.\\x68ooksPath' x",
  "git config core.$\"hooksPath\" x",
  "git config core.hooksPath $'<x'",
];

const HOOKS_PATH_REMOVALS = [
  "git config --unset core.hooksPath",
  "git config --unset-all core.hooksPath",
  "git config --global --unset core.hooksPath",
  "git config --unset --global core.hooksPath",
  "git config --unset-a core.hooksPath",
  "git config --unset core.hooksPath '^x$'",
  "git config --unset core.hooksPath>/dev/null",
  "git config --unset core.hooksPath '>x'",
  "git config --remove-section core>/dev/null",
  "git config unset core.hooksPath",
  "git config unset --all --global core.hooksPath",
  "git config unset --value x core.hooksPath",
  "git config --remove-section core",
  "git config --remove-sec core",
  "git config --global --remove-section CORE",
  "git config remove-section core",
  "git config remove-section --local core",
  "git config --rename-section core other",
  "git config rename-section core other",
  "git config rename-section other core",
  "git -C ../elsewhere config --unset core.hooksPath",
];

const ORDINARY_COMMANDS = [
  "git push origin rigger-123",
  "git push -u origin rigger-123",
  "git push --progress origin rigger-123",
  "git push --no-prune origin rigger-123",
  "git push -o --mirror origin rigger-123",
  `git update-ref refs/heads/x ${SHA}`,
  // A null old value asserts that the ref does not exist yet, so this only creates.
  `git update-ref refs/heads/x ${SHA} ${ZERO}`,
  `git update-ref -m -d refs/heads/x ${SHA}`,
  `git update-ref --no-deref refs/heads/x ${SHA}`,
  "git config user.email x",
  "git config --global user.email x",
  "git config set user.email x",
  "git config --unset user.email",
  "git config unset user.email",
  "git config user.name core.hooksPath",
  "git config --remove-section branch.x",
  "git config rename-section branch.x branch.y",
  "git config --list",
  "git commit -m 'refuse --mirror, --prune and core.hooksPath'",
  "git commit -am message",
  "git commit -m '-n > -n'",
  "git commit -m $'it\\'s done'",
  "git commit -m $'a subject\\n\\n--no-verify is reserved'",
  "git commit -m $\"--no-verify is reserved\"",
  "git commit -m \"$(cat <<'EOF'\nit's -n > x (or --no-verify\nEOF\n)\"",
  "git push origin $(git branch --show-current)",
  "git push origin ${BRANCH:-a b}",
  "git branch $'topic' $(git rev-parse HEAD)",
  "git -C $(git rev-parse --show-toplevel) config user.name core.hooksPath",
  "awk \"{ print \\$1 }\" in.txt",
  "git commit -m'> -n' -a",
  "git commit -m \\>-n",
  "git commit '--author=n <n@example.com>' -m x",
  `git update-ref -m '> x' refs/heads/x ${SHA}`,
  "git push origin rigger-123>/dev/null",
  "git push origin rigger-123 &>/dev/null",
  "git push \\\n  origin rigger-123",
  "git branch --list",
  // Bash ends a word at `<` or `>`, so a file's name holds none of git's option letters.
  "git push -q>/dev/null origin x",
  "git push -u>/dev/null origin x",
  "git branch -r>/dev/null",
  "git branch -vv>branches-old.txt",
  "git commit -q>/dev/null -m x",
  "git commit -m x -v>notes.txt",
  // Commit's `-S` and `-u` and branch's `-t` take an optional value, which is only ever attached.
  "git branch -tdirect>/dev/null x origin/x",
  "git commit -Sjane -m x",
  "git commit -Sjane@example.com -m x",
  "git commit -S'Jane Doe' -m x",
  "git commit -uno -m x",
  "echo git push --mirror",
];

const HOOKS_PATH_READS = [
  "git config core.hooksPath",
  "git config core.hooksPath 2>/dev/null",
  "git config core.hooksPath 2> /dev/null || true",
  "git config core.hooksPath>/dev/null",
  "git config core.hooksPath 2>&1",
  "git config core.hooksPath &>/dev/null",
  "git config core.hooksPath >'/dev/null'",
  'git config core.hooksPath 2>"$(mktemp -u x)"',
  'git config core.hooksPath >"$(echo a b)"',
  "env -u FOO git config core.hooksPath >x",
  "git config core.hooksPath \\\n  2>/dev/null",
  // `eval` drops the quotes and reads its argument again, so there the `<` is a redirection.
  "eval git config core.hooksPath '<x'",
  "git config --file $(git rev-parse --git-dir)/config core.hooksPath",
  "git -C $(git rev-parse --show-toplevel) config core.hooksPath 2>/dev/null",
  "HOOKS=$(git config core.hooksPath)",
  "git config --get $'core.hooksPath'",
  "git config --global core.hooksPath",
  "git config --type=path core.hooksPath",
  "git config --default x core.hooksPath",
  "git config --get core.hooksPath",
  "git config --get core.hooksPath '^x$'",
  "git config --get-all --show-origin core.hooksPath",
  "git config --get-regexp core.hooksPath x",
  "git config get core.hooksPath",
  "git config get --all --show-origin core.hooksPath",
];

const OTHER_RESERVED_COMMANDS = [
  "git push --force",
  "git push -f origin x",
  "git push -uf origin x",
  "git push --force-with-lease origin x",
  "git push --force-with-lease=x origin x",
  "git push --force-if-includes origin x",
  "git push origin +x",
  "git push --no-verify origin x",
  "git push --delete origin x",
  "git push -d origin x",
  "git push origin :x",
  "git push origin main",
  "git push origin HEAD:refs/heads/main",
  "git push origin main>/dev/null",
  "git push >/dev/null origin main",
  "git branch -d x",
  "git branch -D x",
  "git branch --delete x",
  "git commit -n",
  "git commit -nm message",
  "git commit --no-verify -m message",
  "git -c core.hooksPath=x commit",
  "git -c core.hookspath= commit",
  "git --config-env core.hooksPath=X commit",
  "git --config-env=core.hooksPath=X commit",
  "{ git push --force; }",
  "nohup git push --force",
  "bash -c 'git branch -D x'",
];

const OTHER_RESERVED_RESPELLINGS = [
  "git push --force-w origin x",
  "git push --no-veri origin x",
  "git push --del origin x",
  "git push -4f origin x",
  "git push --force>/dev/null origin x",
  "git push -d>/dev/null origin x",
  "git branch -D>/dev/null x",
  "git commit -m'> quoted' -n",
  "git commit -S -n -m x",
  "git commit -nSjane -m x",
  // An abbreviation git may reject as ambiguous hides nothing that follows it.
  "git branch --no -D x",
  "git push --re --force origin x",
  // Bash decodes the escapes in `$'…'`, and ends its text at a null character.
  "git push $'--force' origin x",
  "git push $'\\x2d-force' origin x",
  "git push $'\\x{2d}-force' origin x",
  "git push $'\\55-force' origin x",
  "git push $'\\u002d-force' origin x",
  "git push $'\\U0000002d-force' origin x",
  "git push $'--force\\0 ignored' origin x",
  "git push $\"--force\" origin x",
  "git push origin $'+x'",
  "git branch $'-D' x",
  "git commit -m $'it\\'s done' $'--no-verify'",
  "bash -c $'git push \\'--force\\' origin x'",
  "git push origin $(git branch --show-current):main",
  "git push origin ${BRANCH:-a b}:main",
  "git push -o $(echo a b) --force origin x",
  "git branch -u $(git remote show -n) -D x",
  // A command after an operator inside a substitution is read as a command too.
  "echo $(true; git push -f origin x)",
  "git push --re origin +x",
  "git config --f --unset core.hooksPath",
  "git branch --del x",
  "git commit --no-veri",
  "git commit -nm'two words'",
];

const GH_BRANCH_DELETIONS = [
  "gh pr merge 5 --delete-branch",
  "gh pr merge 5 -d",
  "gh pr merge --delete-branch 5",
  "gh pr merge -d 5 --merge",
  "gh pr merge --merge --delete-branch",
  "gh pr merge 5 --delete-branch=true",
  "gh pr merge 5 -d=true",
  "gh pr merge 5 -md",
  "gh pr merge 5 -dm",
  // `--auto` begins the name of `--author-email`, which takes a value, and takes none itself.
  "gh pr merge 5 --auto -d",
  // The `t` is the value of `-m`, not the `-t` that takes the next word.
  "gh pr merge 5 -m=t -d",
  "gh pr merge 5 --body '> a quote' -d",
  "gh pr merge 5 -R williacj/emend -d",
  "gh pr merge 5 --repo=williacj/emend -d",
  // gh accepts a command's options ahead of the command itself.
  "gh pr -R williacj/emend merge 5 -d",
  "gh -R williacj/emend pr merge 5 -d",
  "gh pr --repo williacj/emend merge 5 --delete-branch",
  "gh pr --delete-branch=true merge 5",
  "gh pr -b view merge 5 -d",
  "gh pr merge 5 2>/dev/null -d",
  "gh 2>/dev/null pr merge 5 -d",
  "gh pr merge 5 --delete-branch>/dev/null",
  "gh pr close 5 --delete-branch",
  "gh pr close 5 -c 'a comment' -d",
  "gh.exe pr merge 5 -d",
  "/opt/homebrew/bin/gh pr merge 5 -d",
  "'/c/Program Files/GitHub CLI/gh.exe' pr merge 5 -d",
  "GH_REPO=williacj/emend gh pr merge 5 -d",
  "cd ../elsewhere && gh pr merge 5 -d",
  "bash -c 'gh pr merge 5 -d'",
  "env -u FOO gh pr merge 5 -d",
  "eval gh pr merge 5 -d",
  "{ gh pr merge 5 -d; }",
  // gh skips an empty word when it looks for the command.
  "gh '' pr merge -d",
  'gh pr "" merge -d',
  "gh pr -b '' merge 5 -d",
  "gh pr merge 5 -b '' -d",
  "gh pr merge 5 --body '' --delete-branch",
  // A quoted `<` or `>` is text, so each of these is the value of the option before it.
  "gh pr -b '>x' merge 5 -d",
  "gh pr -b '>' merge 5 -d",
  "gh pr -b \\<x merge 5 -d",
  "gh pr merge 5 -b '>' -d",
  "gh pr merge 5 -b'>x' -d",
  "bash -c \"gh pr -b '>x' merge 5 -d\"",
  "gh pr merge>/dev/null 5 -d",
  "gh pr>/dev/null merge 5 -d",
  "gh pr merge 5 -d>/dev/null",
  "gh pr merge 5 &>/dev/null -d",
  "gh pr merge 5 \\\n  -d",
  "gh \\\n  pr merge 5 -d",
  // An expansion is part of the word it stands in, and bash decodes `$'…'`.
  "gh pr merge $(gh pr view --json number -q .number) -d",
  "gh -R $(git config remote.origin.url) pr merge 5 -d",
  "gh pr -R $(git config remote.origin.url) merge 5 -d",
  "gh pr -b `echo a b` merge 5 -d",
  "gh pr -b ${BODY:-a b} merge 5 -d",
  "gh pr merge 5 -b $(echo a b) -d",
  "gh pr merge 5 $'-d'",
  "gh pr merge 5 $'\\x2d-delete-branch'",
  "gh pr $'merge' 5 $\"--delete-branch\"",
];

const GH_REBASE_UPDATES = [
  "gh pr update-branch --rebase",
  "gh pr update-branch 5 --rebase",
  "gh pr update-branch --rebase 5",
  "gh pr update-branch 5 --rebase=true",
  "gh pr update-branch 5 -R williacj/emend --rebase",
  "gh pr -R williacj/emend update-branch 5 --rebase",
  "gh pr --rebase=true update-branch 5",
  "/opt/homebrew/bin/gh pr update-branch 5 --rebase",
  "bash -c 'gh pr update-branch 5 --rebase'",
  "gh pr '' update-branch --rebase",
  "gh pr update-branch>/dev/null 5 --rebase",
  "gh pr update-branch 5 --rebase>/dev/null",
  "gh pr -R $(git config remote.origin.url) update-branch 5 --rebase",
  "gh pr update-branch 5 $'--rebase'",
];

const ORDINARY_GH_COMMANDS = [
  "gh pr merge 5 --merge",
  "gh pr merge 5 -m",
  "gh pr merge 5 --merge --auto",
  "gh pr merge 5 --rebase",
  "gh pr merge 5 --merge --match-head-commit abcdef",
  "gh pr merge 5 --merge --body '--delete-branch'",
  "gh pr merge 5 --merge --body 'do not pass --delete-branch or -d'",
  "gh pr merge 5 --merge --body=--delete-branch",
  "gh pr merge 5 --merge -b -d",
  "gh pr merge 5 --merge -bdelete",
  "gh pr merge 5 --merge -t -d",
  "gh pr merge 5 --merge --body '> -d'",
  "gh pr merge 5 --merge -b'> -d'",
  "gh pr merge 5 --merge>/dev/null",
  "gh pr merge $(gh pr view --json number -q .number) --merge",
  "gh pr merge 5 --merge --body $'it\\'s merged\\n\\n--delete-branch'",
  "gh pr merge 5 --merge --body \"$(echo '-d')\"",
  "gh pr -R $(git config remote.origin.url) view 5",
  "gh pr merge 5 --merge &>merged-delete.txt",
  "gh pr update-branch 5>/dev/null",
  "gh pr merge 5 --merge -R williacj/emend",
  "gh pr update-branch",
  "gh pr update-branch 5",
  "gh pr update-branch 5 --repo williacj/emend",
  "gh pr checks 5 --watch",
  "gh pr view 5",
  "gh pr view 5 --json state -q .state",
  "gh pr diff 5",
  "gh pr close 5",
  "gh pr close 5 --comment '--delete-branch'",
  "gh pr create -d --title x --body-file f",
  "gh pr comment 5 --body 'gh pr merge 5 --delete-branch'",
  "gh issue view 124",
  "gh run list -R williacj/emend --workflow rigger-gate.yml",
  "echo gh pr merge 5 --delete-branch",
];

/** A repository whose `origin` names `main` as its default branch, which the push rule reads. */
function createRepository(t) {
  const cwd = mkdtempSync(join(tmpdir(), "emend-reserved-git-"));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  // An inherited GIT_DIR, set while a Git hook runs, would point git at another repository.
  const env = Object.fromEntries(Object.entries(process.env).filter(([name]) => !/^GIT_/i.test(name)));
  for (const args of [
    ["init", "-q"],
    ["symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/main"],
  ]) {
    const result = spawnSync("git", args, { cwd, env, encoding: "utf8" });
    assert.equal(result.status, 0, `git ${args.join(" ")}: ${result.error ?? result.stderr}`);
  }
  return { cwd, env };
}

/** What the hook decided: `refused`, `allowed`, or the raw result when it did neither cleanly. */
function ruling(command, { cwd, env }) {
  const input = JSON.stringify({
    hook_event_name: "PreToolUse", tool_name: "Bash", tool_input: { command }, cwd,
  });
  const { status, stdout, stderr } = spawnSync(process.execPath, [HOOK], { cwd, env, input, encoding: "utf8" });
  if (status === 0 && stdout === "") return "allowed";
  if (status === 2) {
    const decision = JSON.parse(stdout).hookSpecificOutput;
    // The hook also denies what it cannot read, which would not show that it recognised the command.
    if (
      decision.hookEventName === "PreToolUse" &&
      decision.permissionDecision === "deny" &&
      decision.permissionDecisionReason.startsWith("AGENTS.md reserves this to the owner: ")
    ) return "refused";
  }
  return `exit ${status}: ${stdout}${stderr}`;
}

/** Rules on every command before failing, so one run lists each command that got the wrong ruling. */
function assertRulings(t, commands, expected) {
  const repository = createRepository(t);
  const wrong = commands
    .map((command) => ({ command, ruling: ruling(command, repository) }))
    .filter((result) => result.ruling !== expected);
  assert.deepEqual(wrong, [], `every command should be ${expected}`);
}

test("the reserved-git hook refuses a mirror push", (t) => {
  assertRulings(t, MIRROR_PUSHES, "refused");
});

test("the reserved-git hook refuses a pruning push", (t) => {
  assertRulings(t, PRUNING_PUSHES, "refused");
});

test("the reserved-git hook refuses an update-ref that deletes", (t) => {
  assertRulings(t, REF_DELETIONS, "refused");
});

test("the reserved-git hook refuses git config setting core.hooksPath", (t) => {
  assertRulings(t, HOOKS_PATH_SETTINGS, "refused");
});

test("the reserved-git hook refuses git config removing core.hooksPath", (t) => {
  assertRulings(t, HOOKS_PATH_REMOVALS, "refused");
});

test("the reserved-git hook allows ordinary git commands", (t) => {
  assertRulings(t, ORDINARY_COMMANDS, "allowed");
});

test("the reserved-git hook allows reading core.hooksPath", (t) => {
  assertRulings(t, HOOKS_PATH_READS, "allowed");
});

test("the reserved-git hook refuses force pushes, branch deletions, default-branch pushes and hook skips", (t) => {
  assertRulings(t, OTHER_RESERVED_COMMANDS, "refused");
});

test("the reserved-git hook refuses abbreviated and clustered spellings of the other reserved options", (t) => {
  assertRulings(t, OTHER_RESERVED_RESPELLINGS, "refused");
});

test("the reserved-git hook refuses a gh pull request command that deletes the branch", (t) => {
  assertRulings(t, GH_BRANCH_DELETIONS, "refused");
});

test("the reserved-git hook refuses gh pr update-branch --rebase", (t) => {
  assertRulings(t, GH_REBASE_UPDATES, "refused");
});

test("the reserved-git hook allows ordinary gh commands", (t) => {
  assertRulings(t, ORDINARY_GH_COMMANDS, "allowed");
});
