// ABOUTME: Drives the real .claude/hooks/refuse-reserved-git-commands.mjs with PreToolUse payloads on stdin.
// ABOUTME: Proves it refuses the git and gh spellings AGENTS.md reserves to the owner and lets ordinary ones through.
import test, { after } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  copyFileSync, existsSync, linkSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, dirname, join } from "node:path";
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

// Below, a command's own options decide some rulings and the pull request it names decides the rest.
// That lookup runs `gh pr view`, so these tests put a stand-in `gh` first on PATH. It answers from
// PULLS, and logs each call. The hook, git and the checkout are real.

const SECTION = '"Git operations reserved to the owner"';
const TOPIC = "topic";
const pull = (number, head = {}, base = "williacj/emend") => ({
  number,
  url: `https://github.com/${base}/pull/${number}`,
  headRefName: TOPIC,
  headRepository: { name: "emend" },
  headRepositoryOwner: { login: "williacj" },
  ...head,
});
const OWN = pull(5);
const OTHER = pull(7, { headRefName: "elsewhere" });
const FORK = pull(8, { headRepositoryOwner: { login: "mallory" } });
const RENAMED_FORK = pull(9, { headRepository: { name: "emend-fork" } });
const ISSUE = (number, repository = "repos/williacj/emend") => `api ${repository}/issues/${number}`;
const PULLS = {
  "": OWN,
  5: OWN,
  "#5": OWN,
  [TOPIC]: OWN,
  "williacj:topic": OWN,
  "https://github.com/williacj/emend/pull/5": OWN,
  "https://github.com/williacj/emend/pull/5/": OWN,
  "https://github.com/williacj/emend/pull/5/files": OWN,
  "https://GitHub.com/Williacj/Emend/pull/5": OWN,
  "http://www.github.com/williacj/emend/pull/5#issuecomment-1": OWN,
  7: OTHER,
  "--web": OTHER,
  elsewhere: OTHER,
  "https://github.com/williacj/emend/pull/7": OTHER,
  // gh reads a selector that is a number as a pull request's number, whatever branches exist.
  228: pull(228, { headRefName: "elsewhere" }),
  8: FORK,
  "mallory:topic": FORK,
  9: RENAMED_FORK,
  10: pull(10, {}, "mallory/emend"),
  11: pull(11, { headRefName: "Topic" }),
  "https://github.com/mallory/emend/pull/5": pull(5, {}, "mallory/emend"),
  // gh reports no head repository once a fork is deleted.
  20: pull(20, { headRepository: null, headRepositoryOwner: null }),
  21: pull(21, { headRefName: undefined }),
  22: "not JSON",
  23: { answer: "nothing" },
  // The words as written, so that only refusing to guess what the shell makes of them passes.
  "$PR": OWN,
  // GitHub gives an issue that is a pull request a `pull_request` member.
  [ISSUE(5)]: { number: 5, pull_request: { url: "x" } },
  [ISSUE(5, "repos/{owner}/{repo}")]: { number: 5, pull_request: { url: "x" } },
  [ISSUE(9)]: { number: 9 },
  [ISSUE(9, "repos/{owner}/{repo}")]: { number: 9 },
  [ISSUE(12)]: { number: 12 },
  [ISSUE(22)]: "not JSON",
  [ISSUE(23)]: { message: "nothing" },
};

const GH_STUB = `
const { appendFileSync, existsSync, readFileSync } = require("node:fs");
const { basename, dirname, join } = require("node:path");
const windows = process.platform === "win32";
// On Windows this file is preloaded into every node, and only the one named gh.exe is the stand-in.
if (!windows || basename(process.execPath).toLowerCase() === "gh.exe") {
  const args = [...(windows ? [basename(process.argv[1])] : [process.argv[2]]), ...process.argv.slice(windows ? 2 : 3)];
  appendFileSync(join(__dirname, "calls.log"), JSON.stringify(args) + "\\n");
  const options = args.slice(2);
  const json = options.indexOf("--json");
  if (json !== -1) options.splice(json, 2);
  if (options[0] === "--") options.shift();
  else if (options[0]?.startsWith("-")) options.push("not a selector");
  const asked = args[0] === "api" ? args.join(" ") : options[0] ?? "";
  const answer = JSON.parse(readFileSync(join(__dirname, "pulls.json"), "utf8"))[asked];
  // gh fills a placeholder in from the checkout it runs in.
  const known = (args[0] === "api" && (existsSync(".git") || !asked.includes("{"))) || (args[0] === "pr" && args[1] === "view" && options.length <= 1);
  if (!known || answer === undefined) {
    process.stderr.write("no pull requests found\\n");
    process.exit(1);
  }
  if (answer === "hang") Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0);
  process.stdout.write(typeof answer === "string" ? answer : JSON.stringify(answer));
  process.exit(0);
}
`;

// Windows can hold an .exe for a moment after it exits, so removing one is retried.
const REMOVE_EXECUTABLE = { recursive: true, force: true, maxRetries: 10, retryDelay: 100 };

let standIn;
after(() => {
  if (standIn) rmSync(dirname(standIn), REMOVE_EXECUTABLE);
});

/**
 * The node.exe each stand-in `gh.exe` links to. It is a copy, because Node 20 cannot delete a link to
 * the node.exe running these tests. It is one copy, already run once, because Windows may take seconds
 * to start an .exe it has not seen, and the hook gives `gh` only a few.
 */
function standInExecutable() {
  if (!standIn) {
    standIn = join(mkdtempSync(join(tmpdir(), "emend-gh-copy-")), "node.exe");
    copyFileSync(process.execPath, standIn);
    assert.equal(spawnSync(standIn, ["--version"]).status, 0);
  }
  return standIn;
}

/** Puts a stand-in `gh` first on PATH. Windows runs only an .exe by name, so there it is node itself. */
function installGh(t, env, pulls) {
  const directory = mkdtempSync(join(tmpdir(), "emend-gh-stub-"));
  t.after(() => rmSync(directory, REMOVE_EXECUTABLE));
  writeFileSync(join(directory, "pulls.json"), JSON.stringify(pulls));
  const pathName = Object.keys(env).find((name) => name.toUpperCase() === "PATH") ?? "PATH";
  const stubbed = { ...env, [pathName]: `${directory}${delimiter}${env[pathName]}` };
  if (process.platform === "win32") {
    const preload = join(directory, "stub.cjs");
    writeFileSync(preload, GH_STUB);
    linkSync(standInExecutable(), join(directory, "gh.exe"));
    stubbed.NODE_OPTIONS = `--require "${preload.replaceAll("\\", "/")}"`;
  } else {
    writeFileSync(join(directory, "gh"), `#!${process.execPath}\n${GH_STUB}`, { mode: 0o755 });
  }
  const log = join(directory, "calls.log");
  return { env: stubbed, calls: () => (existsSync(log) ? readFileSync(log, "utf8").trim().split("\n") : []) };
}

/** A checkout on `topic` whose origin is williacj/emend, with the stand-in gh. */
function createTopicCheckout(t, { pulls = PULLS, head = TOPIC, origin = "https://github.com/williacj/emend.git", gh = true } = {}) {
  const repository = createRepository(t);
  const git = (...args) => {
    const result = spawnSync("git", args, { ...repository, encoding: "utf8" });
    assert.equal(result.status, 0, `git ${args.join(" ")}: ${result.error ?? result.stderr}`);
  };
  git("symbolic-ref", "HEAD", `refs/heads/${head}`);
  if (origin) git("remote", "add", "origin", origin);
  const { GH_REPO, ...env } = repository.env;
  const stub = gh ? installGh(t, env, pulls) : { env, calls: () => [] };
  return { cwd: repository.cwd, env: stub.env, calls: stub.calls, git };
}

/**
 * What the hook decided on a pull request edit: `allowed`, `reserved` with a reason that names the
 * rule in AGENTS.md, or `unchecked` with a reason that does not claim any rule reserves it.
 */
function editRuling(command, { cwd, env }) {
  const input = JSON.stringify({
    hook_event_name: "PreToolUse", tool_name: "Bash", tool_input: { command }, cwd,
  });
  const { status, stdout, stderr } = spawnSync(process.execPath, [HOOK], { cwd: tmpdir(), env, input, encoding: "utf8" });
  if (status === 0 && stdout === "") return { ruling: "allowed", reason: "" };
  if (status === 2) {
    const { permissionDecision, permissionDecisionReason: reason } = JSON.parse(stdout).hookSpecificOutput;
    if (permissionDecision === "deny") {
      if (reason.startsWith("AGENTS.md reserves this to the owner: ") && reason.includes(SECTION)) {
        return { ruling: "reserved", reason };
      }
      if (reason.startsWith("This hook could not check") && !reason.includes("AGENTS.md")) {
        return { ruling: "unchecked", reason };
      }
    }
  }
  return { ruling: `exit ${status}`, reason: `${stdout}${stderr}` };
}

function assertEditRulings(checkout, commands, expected, reasonPattern = /(?:)/) {
  const wrong = commands
    .map((command) => ({ command, ...editRuling(command, checkout) }))
    .filter(({ ruling: got, reason }) => got !== expected || !reasonPattern.test(reason));
  assert.deepEqual(wrong, [], `every command should be ${expected}, with a reason matching ${reasonPattern}`);
}

/** Asserts the hook's answer where `gh` never gives one. */
function assertAnswersInTime(checkout, commands) {
  const started = process.hrtime.bigint();
  assertEditRulings(checkout, commands, "unchecked", /in time/);
  // Claude Code stops waiting for the hook at the timeout in .claude/settings.json, and lets the call go on.
  const settings = JSON.parse(readFileSync(join(dirname(HOOK), "..", "settings.json"), "utf8"));
  const allowance = settings.hooks.PreToolUse[0].hooks[0].timeout;
  assert.ok(Number(process.hrtime.bigint() - started) / 1e9 < allowance, "the hook must answer before its timeout");
}

const EDITS_WITH_ANOTHER_OPTION = [
  "gh pr edit 5 --title x --body-file f",
  "gh pr edit 5 --title=x --body-file f",
  "gh pr edit 5 -t x --body-file f",
  "gh pr edit 5 -tx --body-file f",
  "gh pr edit 5 -t=x --body-file f",
  "gh pr edit 5 --body-file f --title x",
  "gh pr edit --title x 5 --body-file f",
  "gh pr edit 5 --body-file f --add-label=x",
  "gh pr edit 5 --body-file f --add-label x",
  "gh pr edit 5 --body-file f --remove-label x",
  "gh pr edit 5 --body-file f --repo=o/r",
  "gh pr edit 5 --body-file f --repo williacj/emend",
  "gh pr edit 5 --body-file f -R o/r",
  "gh pr edit 5 --body-file f -Ro/r",
  "gh pr -R williacj/emend edit 5 --body-file f",
  "gh -R williacj/emend pr edit 5 --body-file f",
  "gh --title=x pr edit 5 --body-file f",
  "gh pr -t edit edit 5 --body-file f",
  "gh pr edit 5 --body x",
  "gh pr edit 5 --body=x",
  "gh pr edit 5 -bx",
  "gh pr edit 5 --body-file f --base main",
  "gh pr edit 5 --body-file f -Bmain",
  "gh pr edit 5 --body-file f --milestone x",
  "gh pr edit 5 --body-file f -m x",
  "gh pr edit 5 --body-file f --remove-milestone",
  "gh pr edit 5 --body-file f --remove-milestone=true",
  "gh pr edit 5 --body-file f --add-reviewer x",
  "gh pr edit 5 --body-file f --remove-reviewer=x",
  "gh pr edit 5 --body-file f --add-assignee @me",
  "gh pr edit 5 --body-file f --remove-assignee @me",
  "gh pr edit 5 --body-file f --add-project x",
  "gh pr edit 5 --body-file f --remove-project x",
  "gh pr edit 5 --body-file f --attach x.png",
  "gh pr edit 5 -F f -F g --title x",
  "gh pr edit 5 -Ff -tx",
  "gh pr edit 5 -F '' --title x",
  "gh pr edit 5 -F '>x' --title x",
  "gh pr edit 5 -F f>/dev/null --title x",
  "gh pr edit 5 $'--title' x -F f",
  "gh pr '' edit 5 --title x -F f",
  "gh pr edit 5 --title \"$T\" --body-file f",
  "gh pr edit 5 --body-file f \"--$OPTION\"",
  "cd x && gh pr edit 5 --title x --body-file f",
  // With no body-file option, the edit is not the one the rule excepts.
  "gh pr edit 5",
  "gh pr edit",
  "gh pr edit -- 5 --body-file f",
];

const EDITS_WITH_THE_REPOSITORY_SET = [
  "GH_REPO=o/r gh pr edit 5 --body-file f",
  "GH_REPO=williacj/emend gh pr edit 5 --body-file f",
  "GH_REPO=williacj/emend gh pr edit --body-file f",
  "GH_REPO='o/r' gh pr edit 5 -F f",
  "GH_REPO+=o/r gh pr edit 5 -F f",
  "X=1 GH_REPO=o/r gh pr edit 5 -F f",
  "env GH_REPO=o/r gh pr edit 5 --body-file f",
  "env GH_REPO=williacj/emend gh pr edit 5 --body-file f",
  "env -u FOO GH_REPO=o/r gh pr edit 5 --body-file f",
  "env -i X=1 GH_REPO=o/r gh pr edit 5 --body-file f",
  "env 'GH_REPO=o/r' gh pr edit 5 --body-file f",
  "env -S 'GH_REPO=o/r gh pr edit 5 --body-file f'",
  "GH_REPO=o/r bash -c 'gh pr edit 5 --body-file f'",
  "GH_REPO=o/r timeout 5 gh pr edit 5 --body-file f",
  "bash -c 'GH_REPO=o/r gh pr edit 5 --body-file f'",
  "GH_REPO=o/r >/dev/null gh pr edit 5 --body-file f",
];

const OWN_BODY_EDITS = [
  "gh pr edit 5 --body-file f",
  "gh pr edit 5 --body-file=f",
  "gh pr edit 5 -F f",
  "gh pr edit 5 -Ff",
  "gh pr edit 5 -F=f",
  "gh pr edit --body-file f 5",
  "gh pr edit -F f -- 5",
  "gh pr edit 5 -F f -F g",
  "gh pr edit 5 -F -f",
  "gh pr edit 5 --body-file --title",
  "gh pr --body-file f edit 5",
  "gh pr edit '#5' -F f",
  "gh pr edit topic --body-file f",
  "gh pr edit williacj:topic --body-file f",
  "gh pr edit https://github.com/williacj/emend/pull/5 --body-file f",
  "gh pr edit https://github.com/williacj/emend/pull/5/ --body-file f",
  "gh pr edit https://github.com/williacj/emend/pull/5/files --body-file f",
  "gh pr edit https://GitHub.com/Williacj/Emend/pull/5 --body-file f",
  "gh pr edit 'http://www.github.com/williacj/emend/pull/5#issuecomment-1' --body-file f",
  // With no pull request named, gh takes the current branch's.
  "gh pr edit --body-file f",
  "gh pr edit -Ff",
  "gh pr edit -F 7",
  "gh pr edit '' -F f",
  "gh pr edit 5 --body-file f 2>&1",
  "gh pr edit 5 --body-file f &>/dev/null",
  "gh pr edit 5 --body-file f >\"$LOG\"",
  "gh pr edit 5 --body-file \"$TMPDIR/body.md\"",
  "gh pr edit 5 --body-file \"${TMPDIR}/body.md\"",
  "gh pr edit 5 --body-file '$x *{a,b}.md'",
  "gh pr edit 5 --body-file a\\ body.md",
  "gh pr edit 5 --body-file ~/body.md",
  "gh pr edit 5 --body-file - <<'EOF'\nA `body` with $x; and gh pr edit 7 --title x\nEOF",
  "gh pr edit 5 \\\n  --body-file f",
  "gh pr edit 5 --body-file - <<'EOF'\nSet GH_HOST=x and GH_REPO=o/r, or export GH_HOST.\nEOF",
  "gh pr edit 5 --body-file GH_HOST.md",
  "gh pr edit 5 --body-file f # the description",
  "/opt/homebrew/bin/gh pr edit 5 --body-file f",
  "bash -c 'gh pr edit 5 --body-file f'",
  "timeout 60 gh pr edit 5 --body-file f",
];

const OTHER_PULL_REQUEST_EDITS = [
  "gh pr edit 7 --body-file f",
  "gh pr edit 7 --body-file=f",
  "gh pr edit 7 -Ff",
  "gh pr edit elsewhere --body-file f",
  "gh pr edit --body-file f -- --web",
  "gh pr edit https://github.com/williacj/emend/pull/7 --body-file f",
  "gh pr edit 228 --body-file f",
  // A fork's branch, or another repository's pull request, may share the branch's name.
  "gh pr edit 8 --body-file f",
  "gh pr edit mallory:topic --body-file f",
  "gh pr edit 9 --body-file f",
  "gh pr edit 10 --body-file f",
  "gh pr edit 11 --body-file f",
  "gh pr edit https://github.com/mallory/emend/pull/5 --body-file f",
  "gh pr edit https://github.com/williacj/rigger/pull/5 --body-file f",
  "gh pr edit HTTPS://example.invalid/williacj/emend/pull/5 --body-file f",
  "gh pr edit https://github.com.example.invalid/williacj/emend/pull/5 --body-file f",
  "gh pr edit https://github.com@example.invalid/williacj/emend/pull/5 --body-file f",
  "bash -c 'gh pr edit 7 --body-file f'",
  "timeout 60 gh pr edit 7 --body-file f",
];

const UNRESOLVED_EDITS = [
  "gh pr edit 404 --body-file f",
  "gh pr edit missing --body-file f",
  "gh pr edit 20 --body-file f",
  "gh pr edit 21 --body-file f",
  "gh pr edit 22 --body-file f",
  "gh pr edit 23 --body-file f",
  // The shell decides these words, and an unquoted one may become several, options among them.
  "gh pr edit $PR --body-file f",
  "gh pr edit \"$PR\" --body-file f",
  "gh pr edit 5 --body-file $F",
  "gh pr edit 5 --body-file \"$@\"",
  "gh pr edit 5 --body-file $(cat names)",
  "gh pr edit 5 --body-file `cat names`",
  "gh pr edit 5 --body-file \"$(cd x; pwd)/f\"",
  "gh pr edit 5 --body-file <(echo a body)",
  "gh pr edit 5 --body-file *.md",
  "gh pr edit 5 -F {f,--title=x}",
  "gh pr edit {5,--title=x} -F f",
  "gh pr edit 5 7 --body-file f",
  "gh pr edit -F f -- 5 --body-file g",
  "bash -c 'gh pr edit 5 -F \"$1\" $2' _ f --title=x",
  "bash -c \"gh pr edit 5 -F '$F'\"",
  // These may give gh another checkout, another configuration or more arguments.
  "GIT_DIR=../elsewhere/.git gh pr edit --body-file f",
  "GH_HOST=example.invalid gh pr edit 5 --body-file f",
  "env GH_HOST=example.invalid gh pr edit 5 --body-file f",
  "bash -c 'GH_HOST=example.invalid gh pr edit 5 --body-file f'",
  "GH_HOST=example.invalid bash -c 'gh pr edit 5 --body-file f'",
  "export GH_HOST=example.invalid; gh pr edit 5 --body-file f",
  "env -C ../elsewhere gh pr edit --body-file f",
  "sudo gh pr edit 5 --body-file f",
  "xargs gh pr edit --body-file f <numbers",
];

const COMPOUND_EDITS = [
  "cd x && gh pr edit 5 --body-file f",
  "git switch x && gh pr edit --body-file f",
  "cd x; gh pr edit 5 --body-file f",
  "cd x\ngh pr edit 5 --body-file f",
  "gh pr edit 5 --body-file f && echo done",
  "gh pr edit 5 --body-file f || true",
  "cat f | gh pr edit 5 --body-file -",
  "true & gh pr edit 5 --body-file f",
  "{ cd x; gh pr edit 5 --body-file f; }",
  "if cd x; then gh pr edit 5 --body-file f; fi",
  "bash -c 'cd x && gh pr edit 5 --body-file f'",
  "cd x && bash -c 'gh pr edit 5 --body-file f'",
  "cd x && timeout 60 gh pr edit 5 --body-file f",
  "eval 'cd x; gh pr edit 5 --body-file f'",
  "export GH_REPO=o/r; gh pr edit 5 --body-file f",
];

/** Every way of wrapping a command, or of writing its program, that the hook sees through. */
const WRAPPED = [
  ...["env", "nohup", "nice -n 10", "timeout 5", "sudo", "sudo -u x", "doas", "exec", "command", "time", "time -p",
    "setsid", "stdbuf -oL", "ionice -c 3", "chrt 1", "taskset 1", "flock l", "unbuffer", "xargs", "env -u FOO", "env A=1"],
].map((prefix) => (command) => `${prefix} ${command}`).concat([
  (command) => `FOO=1 ${command}`,
  (command) => `>/dev/null ${command}`,
  (command) => `2>&1 ${command}`,
  (command) => `! ${command}`,
  (command) => `{ ${command}; }`,
  (command) => `if ${command}; then true; fi`,
  (command) => `if true; then ${command}; fi`,
  (command) => `if false; then true; else ${command}; fi`,
  (command) => `while ${command}; do true; done`,
  (command) => `until true; do ${command}; done`,
  (command) => `case x in x) ${command};; esac`,
  (command) => `f() { ${command}; }`,
  (command) => `function f { ${command}; }`,
  (command) => `coproc ${command}`,
  (command) => `cd x && ${command}`,
  (command) => `true\n${command}`,
  (command) => `echo $(true; ${command} )`,
  ...["sh", "bash", "zsh", "dash", "ksh", "/bin/sh"].map((shell) => (command) => `${shell} -c '${command}'`),
  (command) => `bash -lc "${command}"`,
  (command) => `bash -c "bash -c '${command}'"`,
  (command) => `bash -c >/dev/null '${command}'`,
  (command) => `eval ${command}`,
  (command) => `eval '${command}'`,
  (command) => `env -S '${command}'`,
  (command) => `env --split-string='${command}'`,
  (command) => `flock l -c '${command}'`,
  (command) => `sudo -s '${command}'`,
  (command) => `sudo -i '${command}'`,
  (command) => `sudo bash -c '${command}'`,
  (command) => command.replace(" ", ".exe "),
  (command) => `/opt/homebrew/bin/${command}`,
  (command) => `../bin/${command}`,
  (command) => `'/c/Program Files/x/${command.replace(" ", "' ")}`,
  (command) => command.replace(" ", " \\\n "),
  (command) => command.replace(" ", ">/dev/null "),
]);

test("the reserved-git hook refuses a gh pr edit that carries any option but the body file", (t) => {
  assertEditRulings(createTopicCheckout(t), EDITS_WITH_ANOTHER_OPTION, "reserved");
});

test("the reserved-git hook refuses a gh pr edit that has its repository selected by GH_REPO", (t) => {
  const checkout = createTopicCheckout(t);
  assertEditRulings(checkout, EDITS_WITH_THE_REPOSITORY_SET, "reserved", /GH_REPO/);
  const inherited = { ...checkout, env: { ...checkout.env, GH_REPO: "williacj/emend" } };
  assertEditRulings(inherited, ["gh pr edit 5 --body-file f"], "reserved", /GH_REPO/);
});

test("the reserved-git hook allows a gh pr edit of the body of the session's own pull request", (t) => {
  assertEditRulings(createTopicCheckout(t), OWN_BODY_EDITS, "allowed");
});

test("the reserved-git hook reads the session's branch and origin however the checkout spells them", (t) => {
  for (const origin of [
    "https://github.com/williacj/emend",
    "git@github.com:williacj/emend.git",
    "ssh://git@github.com/williacj/emend.git",
    "https://x-access-token@github.com/Williacj/Emend.git/",
  ]) {
    assertEditRulings(createTopicCheckout(t, { origin }), ["gh pr edit 5 --body-file f"], "allowed");
  }
  const numbered = createTopicCheckout(t, { head: "5", pulls: { 5: OWN, "": pull(6, { headRefName: "5" }) } });
  assertEditRulings(numbered, ["gh pr edit --body-file f"], "allowed");
  assertEditRulings(numbered, ["gh pr edit 5 --body-file f"], "reserved", /branch/);
});

test("the reserved-git hook refuses a gh pr edit that names any other pull request, and says why", (t) => {
  assertEditRulings(
    createTopicCheckout(t), OTHER_PULL_REQUEST_EDITS, "reserved", /not the session's own|outside williacj\/emend/,
  );
});

test("the reserved-git hook says it could not check a gh pr edit whose pull request it cannot find out", (t) => {
  assertEditRulings(createTopicCheckout(t), UNRESOLVED_EDITS, "unchecked");
});

test("the reserved-git hook says it could not check a gh pr edit when gh is missing or does not answer", (t) => {
  const edit = ["gh pr edit 5 --body-file f"];
  const missing = createTopicCheckout(t, { gh: false });
  const pathName = Object.keys(missing.env).find((name) => name.toUpperCase() === "PATH");
  const git = spawnSync(process.platform === "win32" ? "where" : "which", ["git"], { encoding: "utf8" }).stdout;
  const directory = mkdtempSync(join(tmpdir(), "emend-no-gh-"));
  t.after(() => rmSync(directory, { recursive: true, force: true }));
  let withoutGh = git.split(/\r?\n/)[0].replace(/[\\/][^\\/]*$/, "");
  if (process.platform !== "win32") {
    symlinkSync(git.trim(), join(directory, "git"));
    withoutGh = directory;
  }
  assertEditRulings({ ...missing, env: { ...missing.env, [pathName]: withoutGh } }, edit, "unchecked", /gh pr view/);

  // bash and dash read `5&>f` as different pull requests, and one lookup is all there is time for.
  const read = createTopicCheckout(t);
  assertEditRulings(read, ["gh pr edit -F f 5&>log"], "unchecked", /more than one pull request/);
  assert.equal(read.calls().length, 1);

  assertAnswersInTime(createTopicCheckout(t, { pulls: { 5: "hang" } }), edit);
});

test("the reserved-git hook says it could not check a gh pr edit from no branch of williacj/emend", (t) => {
  const edits = ["gh pr edit 5 --body-file f", "gh pr edit --body-file f"];
  const detached = createTopicCheckout(t);
  detached.git("-c", "user.name=x", "-c", "user.email=x@example.invalid", "commit", "-q", "--allow-empty", "-m", "x");
  detached.git("checkout", "-q", "--detach");
  assertEditRulings(detached, edits, "unchecked", /branch/);

  const outside = mkdtempSync(join(tmpdir(), "emend-no-checkout-"));
  t.after(() => rmSync(outside, { recursive: true, force: true }));
  assertEditRulings({ ...detached, cwd: outside }, edits, "unchecked");
  assertEditRulings({ ...detached, cwd: join(outside, "missing") }, edits, "unchecked");
  assertEditRulings({ ...detached, cwd: undefined }, edits, "unchecked");

  assertEditRulings(createTopicCheckout(t, { origin: "https://github.com/mallory/emend.git" }), edits, "unchecked", /origin/);
  assertEditRulings(createTopicCheckout(t, { origin: null }), edits, "unchecked", /origin/);
});

test("the reserved-git hook says it could not tell which checkout a gh pr edit in a compound line runs in", (t) => {
  assertEditRulings(createTopicCheckout(t), COMPOUND_EDITS, "unchecked", /could not tell which checkout/);
});

test("the reserved-git hook sees through each wrapper to a gh pr edit as it does to a force push", (t) => {
  const checkout = createTopicCheckout(t);
  const wrap = (command) => WRAPPED.map((wrapper) => wrapper(command));
  const missed = wrap("git push --force origin x").filter((command) => ruling(command, checkout) !== "refused");
  assert.deepEqual(missed, [], "every wrapper should be one the force-push rule sees through");
  assertEditRulings(checkout, wrap("gh pr edit 5 --title x --body-file f"), "reserved");
});

test("the reserved-git hook looks a pull request up only for a gh pr edit that its options allow", (t) => {
  const checkout = createTopicCheckout(t);
  assertEditRulings(checkout, [
    "gh pr view 5",
    "gh pr checks 5 --watch",
    "gh pr comment 5 --body-file f",
    "gh pr create --title x --body-file f",
    "gh issue edit 5 --title x",
    "echo gh pr edit 7 --body-file f",
    "git commit -m 'gh pr edit 7 --title x'",
    "git status",
  ], "allowed");
  assertEditRulings(checkout, ["gh pr edit 5 --title x --body-file f"], "reserved");
  assertEditRulings(checkout, ["cd x && gh pr edit 5 --body-file f"], "unchecked");
  assert.deepEqual(checkout.calls(), []);
  assertEditRulings(checkout, ["gh pr edit 5 --body-file f"], "allowed");
  assert.equal(checkout.calls().length, 1, "one edit should cost one lookup");
});

// Below, `gh api` requests. A number under `issues` may be a pull request's, so the hook asks
// `gh api` for the issue, and the stand-in answers from the ISSUE entries of PULLS.

const API_EDITS = [
  "gh api -X PATCH repos/williacj/emend/pulls/5 -f title=x",
  "gh api repos/williacj/emend/pulls/5/requested_reviewers -f 'reviewers[]=x'",
  "gh api -X DELETE repos/williacj/emend/pulls/5/requested_reviewers -f reviewers[]=x",
  "gh api -X PATCH repos/williacj/emend/issues/5 -f title=x",
  "gh api -X POST repos/williacj/emend/issues/5/labels -f 'labels[]=x'",
  "gh api -X PUT repos/williacj/emend/issues/5/labels --input labels.json",
  "gh api -X DELETE repos/williacj/emend/issues/5/labels/bug",
  "gh api repos/williacj/emend/issues/5/assignees -f 'assignees[]=x'",
  "cd x && gh api -X PATCH repos/williacj/emend/issues/5 -f title=x",
  // The spellings of the method.
  "gh api -XPATCH repos/williacj/emend/pulls/5 -f title=x",
  "gh api -X=PATCH repos/williacj/emend/pulls/5 -f title=x",
  "gh api -iXPATCH repos/williacj/emend/pulls/5 -f title=x",
  "gh api -iX PATCH repos/williacj/emend/pulls/5 -f title=x",
  "gh api --method PATCH repos/williacj/emend/pulls/5 -f title=x",
  "gh api --method=PATCH repos/williacj/emend/pulls/5 -f title=x",
  "gh api repos/williacj/emend/pulls/5 -f title=x -X patch",
  "gh api -X GET repos/williacj/emend/pulls/5 -f title=x -X PATCH",
  "gh -X PATCH api repos/williacj/emend/pulls/5 -f title=x",
  "gh api -H 'X-HTTP-Method-Override: PATCH' repos/williacj/emend/pulls/5",
  // With a field or an input file and no method, gh sends POST.
  "gh api repos/williacj/emend/pulls/5 -f title=x",
  "gh api repos/williacj/emend/pulls/5 -ftitle=x",
  "gh api repos/williacj/emend/pulls/5 -F title=x",
  "gh api repos/williacj/emend/pulls/5 --raw-field title=x",
  "gh api repos/williacj/emend/pulls/5 --field=title=x",
  "gh api repos/williacj/emend/pulls/5 --input body.json",
  "gh api repos/williacj/emend/pulls/5 --input=- <<<'{\"title\":\"x\"}'",
  // The spellings of the endpoint. The rule holds for every repository.
  "gh api -X PATCH /repos/williacj/emend/pulls/5 -f title=x",
  "gh api -X PATCH repos/williacj/emend/pulls/5/ -f title=x",
  "gh api -X PATCH 'repos/williacj/emend/pulls/5?x=1' -f title=x",
  "gh api -X PATCH https://api.github.com/repos/williacj/emend/pulls/5 -f title=x",
  "gh api -X PATCH https://ghe.example.invalid/api/v3/repos/o/r/pulls/5 -f title=x",
  "gh api -X PATCH repos/{owner}/{repo}/pulls/5 -f title=x",
  "gh api -X PATCH 'repos/{owner}/{repo}/pulls/5' -f title=x",
  "gh api -X PATCH repos/:owner/:repo/pulls/5 -f title=x",
  "gh api -X PATCH repos/{owner}/{repo}/issues/5 -f title=x",
  "gh api -X PATCH repos/o/r/pulls/7 -f title=x",
  "gh api -X PATCH repositories/1/pulls/5 -f title=x",
  "gh api -X PATCH repos/williacj/emend/p%75lls/5 -f title=x",
  "gh api -X PATCH repos/williacj/emend/pulls%2F5 -f title=x",
  "gh api -X PATCH repos/williacj/emend/issues/../pulls/5 -f title=x",
  "gh api -X PATCH repos/williacj/emend//pulls/5 -f title=x",
  "gh api -X PATCH -- repos/williacj/emend/pulls/5",
  "gh api -X PATCH repos/williacj/emend/pulls/5 -f title=$T",
  "gh api -X PATCH repos/williacj/emend/pulls/5 -f title=\"$(cat title)\"",
  "gh api -X PATCH repos/williacj/emend/pulls/5 --jq '.title' >/dev/null",
  "GH_REPO=o/r gh api -X PATCH repos/williacj/emend/pulls/5 -f title=x",
  "env -S 'gh api repos/williacj/emend/pulls/5' -X PATCH -f title=x",
  "env -S 'gh api' -X PATCH repos/williacj/emend/pulls/5 -f 'title=it is'",
  "xargs -I{} gh api -X PATCH repos/williacj/emend/pulls/5 -f title={}",
  "xargs gh api repos/williacj/emend/pulls/5 -f title=x",
  "echo $(true; gh api -X DELETE repos/williacj/emend/issues/5/labels)",
  "gh api -X POST orgs/o/projectsV2/1/items -f type=PullRequest -F id=5",
];

const GRAPHQL_EDITS = [
  "gh api graphql -f query='mutation { updatePullRequest(input: {pullRequestId: \"PR_x\", title: \"x\"}) { clientMutationId } }'",
  "gh api graphql -f query='mutation($id: ID!) { updatePullRequest(input: {pullRequestId: $id, title: \"x\"}) { clientMutationId } }' -f id=\"$ID\"",
  "gh api graphql -F query='mutation{requestReviews(input:{pullRequestId:\"PR_x\"}){clientMutationId}}'",
  "gh api graphql --raw-field query='mutation { requestReviewsByLogin(input: {}) { clientMutationId } }'",
  "gh api graphql -f query='query Q { viewer { login } } mutation M { a: updatePullRequest(input: {}) { clientMutationId } }' -f operationName=M",
  "gh api /graphql -f query='mutation { updatePullRequest(input: {}) { clientMutationId } }'",
  "gh api https://api.github.com/graphql -f query='mutation { updatePullRequest(input: {}) { clientMutationId } }'",
  "gh api graphql -f query=\"mutation { updatePullRequest(input: {pullRequestId: \\\"$ID\\\"}) { clientMutationId } }\"",
  "gh api graphql -f query='mutation {\n  # a comment\n  addComment(input: {body: \"#\"}) { clientMutationId }\n  updatePullRequest(input: {}) { clientMutationId }\n}'",
  // These take an issue's id or a pull request's.
  "gh api graphql -f query='mutation { addLabelsToLabelable(input: {labelableId: \"PR_x\", labelIds: [\"LA_x\"]}) { clientMutationId } }'",
  "gh api graphql -f query='mutation($id: ID!) { addAssigneesToAssignable(input: {assignableId: $id, assigneeIds: []}) { clientMutationId } }' -f id=PR_x",
  "gh api graphql -f query='mutation { addProjectV2ItemById(input: {projectId: \"PVT_x\", contentId: \"MDExOlB1bGxSZXF1ZXN0MQ==\"}) { clientMutationId } }'",
  "gh api graphql -f query='mutation { clearLabelsFromLabelable(input: {labelableId: \"\"\" PR_x \"\"\"}) { clientMutationId } }'",
  // An alias, a fragment, a description or a comment does not hide the field or the operation.
  "gh api graphql -f query='mutation { addComment: updatePullRequest(input: {}) { clientMutationId } }'",
  "gh api graphql -f query='mutation { a , # c\n: , updatePullRequest(input: {}) { clientMutationId } }'",
  "gh api graphql -f query='mutation { ...on } fragment on on Mutation { updatePullRequest(input: {}) { clientMutationId } }'",
  "gh api graphql -f query='mutation { ... on Mutation { updatePullRequest(input: {}) { clientMutationId } } }'",
  "gh api graphql -f query='mutation { ... @include(if: true) { updatePullRequest(input: {}) { clientMutationId } } }'",
  "gh api graphql -f query='\"d\" mutation { updatePullRequest(input: {}) { clientMutationId } }'",
  // GitHub ends a comment at a line feed only, and a lone quote ends nothing.
  "gh api graphql -f query=$'#\\r{\\nmutation M { updatePullRequest(input: {}) { clientMutationId } }'",
  "gh api graphql -f query=$'query A { a } #\\r\"\"\"\\nmutation M { updatePullRequest(input: {}) { clientMutationId } } #\"\"\"' -f operationName=M",
  "gh api graphql -f query=\"query Q { a(b: \\\"$X) { c } } mutation M { updatePullRequest(input: {}) { clientMutationId } }\" -f operationName=M",
];

const API_READS = [
  "gh api repos/williacj/emend/pulls/5",
  "gh api /repos/williacj/emend/pulls/5",
  "gh api https://api.github.com/repos/williacj/emend/pulls/5",
  "gh api repos/{owner}/{repo}/pulls/5/files --paginate --jq '.[].filename'",
  "gh api -H 'Accept: application/vnd.github.v3.diff' repos/williacj/emend/pulls/5",
  "gh api repos/williacj/emend/issues/5/labels -q .[].name",
  "gh api repos/williacj/emend/pulls/$PR",
  "gh api \"repos/$REPO/pulls/$PR\" --jq .title",
  "gh api \"$URL\"",
  "gh api repos/$(git config --get x.y -f z)/pulls/5",
  "gh api repos/williacj/emend/pulls?state=all",
  "gh api -X GET repos/williacj/emend/pulls -f state=all -F per_page=100",
  "gh api --method=get repos/williacj/emend/issues/5 -f x=1",
  "gh api -X HEAD repos/williacj/emend/pulls/5",
  "gh api -X PATCH -X GET repos/williacj/emend/pulls/5",
  "gh api repos/williacj/emend/pulls/5 --input ''",
  "gh api repos/williacj/emend/pulls/5 -t '-X PATCH'",
  "gh api -p PATCH repos/williacj/emend/pulls/5 -q '-f title=x'",
  "gh api graphql -f query='query { viewer { login } }'",
  "gh api graphql -f query='{ updatePullRequest: viewer { login } }'",
  // Text that GitHub may divide otherwise, or that the shell fills in, holds no mutation here.
  "gh api graphql -f query='query mutation($n: Int!) { updatePullRequest: a(n: $n) { b } }' -F n=5",
  "gh api graphql -f query='query($n: Int!) { updatePullRequest: a(n: $n) { ...mutation } } fragment mutation on User { login }' -F n=5",
  "gh api graphql -f query='query($n: Int!) { updatePullRequest: a(n: $n, kind: mutation) { b } }' -F n=5",
  "gh api graphql -f query=$'# a\\r\\nquery { viewer { login } }'",
  "gh api graphql -f query='query { search(query: \"\"\"a \"b\" \\d\"\"\", type: ISSUE, first: 1) { issueCount } }'",
  "gh api graphql -f query=\"query { mutation: node(id: \\\"$ID\\\") { id } }\"",
  "gh api graphql -F n=5 -f query='query($n: Int!) { search(query: \"mutation updatePullRequest\", type: ISSUE, first: $n) { issueCount } }'",
  // Aliases, operation names, variables and directives are not operation types or invoked fields.
  "gh api graphql -f query='query { mutation: viewer { login } updatePullRequest: viewer { login } }'",
  "gh api graphql -f query='query mutation { updatePullRequest: viewer { login } }'",
  "gh api graphql -f query='query Q($mutation: Int) @mutation { viewer { ...mutation } } fragment mutation on User { login }'",
  "gh api graphql -F n=$PR -f owner=\"$OWNER\" -f query='query($n: Int!, $owner: String!) { repository(owner: $owner, name: \"emend\") { pullRequest(number: $n) { title } } }'",
  "gh api graphql -f query=\"query { repository(owner: \\\"$OWNER\\\", name: \\\"emend\\\") { id } }\"",
  "gh api graphql -f query='query { search(query: \"mutation updatePullRequest\", type: ISSUE, first: 1) { issueCount } }'",
  "gh api graphql -f query='# mutation\nquery { viewer { login } }' --paginate",
  "gh api graphql -f query='fragment F on User { login } query { viewer { ...F } }'",
  "bash -c \"gh api 'repos/williacj/emend/pulls/$PR'\"",
  "gh api graphql -f query=\"query { a(b: \\\"$X\\\", c: $N, d: \\\"$(cat f)\\\") { e } }\"",
  "gh api rate_limit; gh api user",
  "xargs -I{} gh api repos/williacj/emend/pulls/{}",
  "echo repos/williacj/emend/pulls/5 | xargs gh api",
  "xargs -n1 gh api --paginate --jq .title <urls",
  "xargs -I{} gh api {}",
  "xargs -d '\\n' -I{} gh api repos/williacj/emend/pulls/{}",
  "xargs --arg-file f -I{} gh api repos/williacj/emend/pulls/{}",
  "env -S 'gh api repos/williacj/emend/pulls/5' --jq '.title -X PATCH'",
  "xargs -n1 -I % gh api repos/williacj/emend/pulls/% --jq .title",
  "xargs -I{} gh api graphql -F n={} -f query='query($n: Int!) { viewer { login } }'",
  "xargs bash -c 'gh api repos/williacj/emend/pulls/\"$1\"' _",
  "xargs -I{} bash -c 'gh api repos/williacj/emend/pulls/{}'",
  "env -S 'gh api repos/williacj/emend/pulls/5' --jq '.title | \"it is\"'",
  "sudo -s gh api repos/williacj/emend/pulls/5",
  "gh api repos/williacj/emend/pulls/5 --jq \"$X\"",
];

const OTHER_API_WRITES = [
  "gh api repos/williacj/emend/issues/5/comments -f body=x",
  "gh api -X POST repos/williacj/emend/issues/5/comments -f body='updatePullRequest, $5 and `code` <(x)'",
  "gh api -X POST repos/{owner}/{repo}/issues/5/comments -f body=\"$BODY\"",
  "gh api -X POST repos/williacj/emend/issues/5/comments -f body=\"$(cat \"$F\" *.md)\"",
  "gh api -X POST repos/williacj/emend/issues/5/comments -f body=\"`cat f`: $1 costs $ 5\"",
  "gh api -X POST repos/williacj/emend/issues/5/comments -f body=\"$((N + 1)) of $((M * 2))\"",
  "gh api -X POST repos/williacj/emend/issues/5/comments -F body=@body.md",
  "gh api repos/williacj/emend/issues/5/comments --input - <<'EOF'\n{\"body\": \"gh api -X PATCH $x\"}\nEOF",
  "GH_TOKEN=x gh api repos/williacj/emend/issues/5/comments -f body=x",
  "gh api -X PATCH repos/williacj/emend/issues/comments/5 -f body=x",
  "xargs -I{} gh api repos/williacj/emend/issues/5/comments -f body={}",
  "gh api -X PATCH repos/williacj/emend/pulls/comments/5 -f body=x",
  "gh api repos/williacj/emend/pulls/5/comments/6/replies -f body=x",
  "gh api repos/williacj/emend/pulls/5/reviews -f event=COMMENT -f body=x",
  "gh api -X PUT repos/williacj/emend/pulls/5/merge",
  "gh api repos/williacj/emend/issues -f title=x -f 'labels[]=x'",
  "gh api repos/williacj/emend/pulls -f title=x -f head=x -f base=main",
  "gh api -X PATCH repos/williacj/pulls -f description=x",
  "gh api -X POST repos/o/pulls/dispatches -f event_type=x",
  "gh api -X POST orgs/o/projectsV2/1/items -f type=Issue -F id=5",
  "gh api -X PATCH orgs/o/projectsV2/1/items/5 --input f",
  "gh api graphql -f query='mutation { addComment(input: {subjectId: \"PR_x\", body: \"updatePullRequest\"}) { clientMutationId } }'",
  "gh api graphql -f query='mutation { addComment(input: {subjectId: \"PR_x\", body: \"\"\"a \" updatePullRequest\"\"\"}) { clientMutationId } }'",
  "gh api graphql -f query='mutation($b: String!) { addComment(input: {subjectId: \"PR_x\", body: $b}) { clientMutationId } }' -f b=\"$(cat f)\"",
  "gh api graphql -f query='mutation { updateProjectV2ItemFieldValue(input: {itemId: \"PVTI_x\"}) { clientMutationId } }'",
  "gh api graphql -f query='mutation { addLabelsToLabelable(input: {labelableId: \"I_x\", labelIds: [\"LA_x\"]}) { clientMutationId } }'",
  "gh api graphql -f query='mutation($id: ID!) { addProjectV2ItemById(input: {projectId: \"PVT_x\", contentId: $id}) { clientMutationId } }' -f id=I_x",
  // The names of editing mutations where they are not the field a mutation invokes.
  "gh api graphql -f query='mutation { addComment(input: {subjectId: \"PR_x\", body: \"\"\"\\\"\"\"hi\\\"\"\" to updatePullRequest\"\"\"}) { clientMutationId } }'",
  "gh api graphql -f query='mutation { addComment(input: {subjectId: \"PR_x\", body: \"the hook refuses a `updatePullRequest` mutation\"}) { clientMutationId } }'",
  "gh api graphql -f query='mutation { addComment(input: {subjectId: \"PR_x\", body: \"a mutation like updatePullRequest costs $5\"}) { clientMutationId } }'",
  "gh api graphql -f query='mutation { addComment(input: {subjectId: \"PR_x\", body: \"\"\"say \\\"hi\\\" to updatePullRequest\"\"\"}) { clientMutationId } }'",
  "gh api graphql -f query='mutation { updatePullRequest: addComment(input: {subjectId: \"PR_x\", body: \"x\"}) { clientMutationId } }'",
  "gh api graphql -f query='mutation updatePullRequest($requestReviews: String!) { addLabelsToLabelable: addComment(input: {subjectId: \"PR_x\", body: $requestReviews}) { deleteProjectCard: clientMutationId } }' -f requestReviews=x",
  "gh api graphql -f query='mutation { ...updatePullRequest } fragment updatePullRequest on Mutation { addComment(input: {subjectId: \"PR_x\", body: \"x\"}) { clientMutationId } }'",
];

// 9 is an issue in the stand-in's answers.
const ISSUE_EDITS = [
  "gh api -X PATCH repos/williacj/emend/issues/9 -f title=x",
  "gh api -X POST repos/williacj/emend/issues/9/labels -f 'labels[]=x'",
  "gh api -X POST repos/williacj/emend/issues/9/labels -f labels[]=x",
  "gh api -X PATCH 'https://api.github.com/repos/williacj/emend/issues/9?x=1' -f title=\"$T\"",
  "gh api -X PATCH repos/{owner}/{repo}/issues/9 -f title=x",
  "gh api -X PATCH repos/williacj/emend/issues/9 -f body='GH_HOST is unset'",
  "cd x && gh api -X PATCH repos/williacj/emend/issues/9 -f title=x",
];

const UNRESOLVED_API_WRITES = [
  // GitHub ends a comment at a line feed only, and a block string at the last quotes of a run.
  "gh api graphql -f query='# c\rmutation { updatePullRequest(input: {}) { clientMutationId } }'",
  "gh api graphql -f query='query A { nodes(ids: [\"\"\"x\"\"\"\"\"\" y\"]) { id } } mutation M { updatePullRequest(input: {}) { clientMutationId } } #\"\"\"' -f operationName=M",
  "gh api graphql -f query='query A { nodes(ids: [\"\"\"x\\\"\"\"\" y\"]) { id } } mutation M { updatePullRequest(input: {}) { clientMutationId } } #\"\"\"' -f operationName=M",
  "gh api graphql -f query='query A { nodes(ids: [\"\"\"x\\\"\"\" y\\\"\"\"\" z\"]) { id } } mutation M { updatePullRequest(input: {}) { clientMutationId } } #\"\"\"' -f operationName=M",
  "gh api graphql -f query='query A { nodes(ids: [\"\"\"x\\\\\"\"\"\" y\"]) { id } } mutation M { updatePullRequest(input: {}) { clientMutationId } } #\"\"\"' -f operationName=M",
  "gh api graphql -f query='query A { nodes(ids: [\"\"\"x\\\"\"\"\"\" \"y\"]) { id } } mutation M { updatePullRequest(input: {}) { clientMutationId } } #\"\"\"' -f operationName=M",
  // What the shell puts in may end the braces, the parentheses or the string that a mutation stands in.
  "gh api graphql -f query='query Q { a { b '\"$X\"'mutation M { updatePullRequest(input: {}) { clientMutationId } }' -f operationName=M",
  "gh api graphql -f query='query Q { a { b '$X'mutation M { updatePullRequest(input: {}) { clientMutationId } }' -f operationName=M",
  "gh api graphql -f query=\"query Q { a { b $X\"\"mutation M { updatePullRequest(input: {}) { clientMutationId } }\" -f operationName=M",
  "bash -c \"gh api graphql -f query='query Q { a(b: \\\"$X\\\") { c(d: \\\") { e } } mutation M { updatePullRequest(input: {}) { clientMutationId } } #\\\") } }'\"",
  "gh api graphql -f query=\"query Q { a { b $X } mutation M { updatePullRequest(input: {}) { clientMutationId } }\" -f operationName=M",
  "gh api graphql -f query=\"query Q { a { b $(c) } mutation M { updatePullRequest(input: {}) { clientMutationId } }\" -f operationName=M",
  "gh api graphql -f query=\"query Q { a { b `c` } mutation M { updatePullRequest(input: {}) { clientMutationId } }\" -f operationName=M",
  "gh api graphql -f query=\"query Q { a { b ${X} } mutation M { updatePullRequest(input: {}) { clientMutationId } }\" -f operationName=M",
  "gh api graphql -f query=\"query Q { a(b: $X { c } } mutation M { updatePullRequest(input: {}) { clientMutationId } }\" -f operationName=M",
  "gh api graphql -f query=\"query Q { a(b: \\\"$X) { c } } mutation M { updatePullRequest(input: {}) { clientMutationId } } #\\\") { c } }\" -f operationName=M",
  "gh api graphql -f query=\"query Q { a } #$X mutation M { updatePullRequest(input: {}) { clientMutationId } }\" -f operationName=M",
  "bash -c \"gh api graphql -f query='query Q { a { b $X } mutation M { updatePullRequest(input: {}) { clientMutationId } }' -f operationName=M\"",
  // The lookup fails, or gives an answer that is no issue.
  "gh api -X PATCH repos/williacj/emend/issues/404 -f title=x",
  "gh api -X PATCH repos/williacj/emend/issues/22 -f title=x",
  "gh api -X PATCH repos/williacj/emend/issues/23 -f title=x",
  "gh api -X PATCH repos/williacj/emend/issues/x -f title=x",
  // The lookup would not ask what the command asks.
  "GH_HOST=example.invalid gh api -X PATCH repos/williacj/emend/issues/9 -f title=x",
  "export GH_HOST=example.invalid; gh api -X PATCH repos/williacj/emend/issues/9 -f title=x",
  "env GH_HOST=example.invalid gh api -X PATCH repos/williacj/emend/issues/9 -f title=x",
  "bash -c 'export GH_HOST=example.invalid; gh api -X PATCH repos/williacj/emend/issues/9 -f title=x'",
  "eval 'export GH_HOST=example.invalid'; gh api -X PATCH repos/williacj/emend/issues/9 -f title=x",
  "read GH_HOST <f; gh api -X PATCH repos/williacj/emend/issues/9 -f title=x",
  ". /dev/stdin <<EOF\nexport GH_HOST=example.invalid\nEOF\ngh api -X PATCH repos/williacj/emend/issues/9 -f title=x",
  "gh api --hostname example.invalid -X PATCH repos/williacj/emend/issues/9 -f title=x",
  "gh api -X PATCH https://example.invalid/repos/williacj/emend/issues/9 -f title=x",
  "cd x && gh api -X PATCH repos/{owner}/{repo}/issues/9 -f title=x",
  "GH_REPO=o/r gh api -X PATCH repos/{owner}/{repo}/issues/9 -f title=x",
  "gh api -X PATCH repos/williacj/emend/issues/9 -f title=x; gh api -X PATCH repos/williacj/emend/issues/12 -f title=x",
  // The shell, xargs or gh decides the endpoint, the method or an option.
  "gh api -X PATCH repos/williacj/emend/issues/$N -f title=x",
  "gh api -X PATCH \"repos/williacj/emend/pulls/$N\" -f title=x",
  "gh api -X POST \"$URL\" -f title=x",
  "gh api -X PATCH repos/williacj/emend/{branch} -f title=x",
  "gh api -X \"$METHOD\" repos/williacj/emend/pulls/5",
  "gh api -X POST repos/williacj/emend/issues/5/comments -f body=$BODY",
  "gh api -X POST repos/williacj/emend/issues/5/{comments,labels} -f body=x",
  "xargs gh api -X POST repos/williacj/emend/issues/5/comments <args",
  "gh api repos/williacj/emend/pulls/5 $OPTIONS",
  "gh api repos/williacj/emend/pulls/5 \"$@\"",
  "gh api repos/williacj/emend/pulls/5 \"--$OPTION\" PATCH",
  // A quoted expansion is one word, and that word may be `--input=body.json`.
  "gh api repos/williacj/emend/pulls/5 \"$X\"",
  "gh api repos/williacj/emend/pulls/5 \"${X}\"",
  "gh api \"$X\" repos/williacj/emend/pulls/5",
  "gh api repos/williacj/emend/pulls/5 \"$(echo --input=b.json)\"",
  "gh api repos/williacj/emend/pulls/5 \"`echo --input=b.json`\"",
  "gh api repos/williacj/emend/issues/5 \"$X\"",
  "gh api graphql \"$X\"",
  "bash -c \"gh api repos/williacj/emend/pulls/5 '$X'\"",
  "bash -c \"gh api repos/williacj/emend/pulls/5 '--$X'\"",
  // The outer shell expands these before the inner one reads its quotes.
  "bash -c \"gh api -X PATCH 'repos/williacj/emend/$KIND/5' -f title=x\"",
  "bash -c \"gh api graphql -f query='$QUERY'\"",
  // xargs adds words at the end, or puts them where its replacement string stands.
  "echo repos/williacj/emend/pulls/5 | xargs gh api -X PATCH -f title=x",
  "echo repos/williacj/emend/pulls/5 | xargs -n1 gh api --method PATCH -f title=x",
  "xargs gh api --input b.json <urls",
  "echo \"-X PATCH -f title=x\" | xargs gh api repos/williacj/emend/pulls/5",
  "echo --input=b.json | xargs gh api repos/williacj/emend/pulls/5",
  "xargs gh api graphql <args",
  "xargs -I{} gh api repos/williacj/emend/pulls/5 \"{}\"",
  "xargs -I{} gh api repos/williacj/emend/pulls/5 {}",
  "xargs -I % gh api repos/williacj/emend/pulls/5 %",
  "xargs -i gh api repos/williacj/emend/pulls/5 {}",
  "xargs -0tI% gh api repos/williacj/emend/pulls/5 --%",
  "xargs --replace=% gh api repos/williacj/emend/pulls/5 %",
  "xargs --replace gh api repos/williacj/emend/pulls/5 {}",
  "xargs --repl=GET gh api -X GET repos/williacj/emend/pulls/5",
  "xargs -J % gh api repos/williacj/emend/pulls/5 %",
  "xargs -I{} gh api graphql -f query={}",
  "xargs -I{} gh api graphql -f 'query=query { a } {}'",
  "xargs -I{} gh api -X PATCH {} -f title=x",
  "xargs -I{} gh api -X PATCH repos/williacj/emend/{}/5 -f title=x",
  "xargs -I{} -n2 gh api repos/williacj/emend/pulls/5",
  "xargs -I{} --max-args 2 gh api repos/williacj/emend/pulls/5",
  "xargs -a args -d '\\n' -P 4 gh api repos/williacj/emend/pulls/5",
  "xargs --arg-file args gh api repos/williacj/emend/pulls/5",
  "xargs gh api -X <args",
  "xargs timeout 5 gh api repos/williacj/emend/pulls/5",
  "xargs env -S 'gh api repos/williacj/emend/pulls/5'",
  "xargs -I{} bash -c 'gh api repos/williacj/emend/pulls/5 {}'",
  "xargs -I{} bash -c \"gh api repos/williacj/emend/pulls/5 '{}'\"",
  "xargs bash -c 'gh api repos/williacj/emend/pulls/5 \"$@\"' _",
  "xargs sh -c 'gh api repos/williacj/emend/pulls/5 \"$0\"'",
  // env adds the words after a split string to it, and sudo gives a shell the words it is given.
  "env -S 'gh api repos/williacj/emend/pulls/5' \"$X\"",
  "env -S'gh api' repos/williacj/emend/pulls/5 \"$X\"",
  "env --split-string='gh api repos/williacj/emend/pulls/5' $X",
  "sudo -s gh api repos/williacj/emend/pulls/5 '$X'",
  "sudo -s gh api -X PATCH 'repos/williacj/emend/$KIND/5'",
  "sudo -i gh api graphql -f 'query=mutation { $FIELDS }'",
  // A word that an unquoted expansion begins may be several words, wherever it stands.
  "gh api repos/williacj/emend/pulls/5 --jq $X",
  "gh api -H $HEADER repos/williacj/emend/pulls/5",
  "gh api repos/williacj/emend/pulls/5 -q \".$@\"",
  "gh api {repos/williacj/emend/pulls/5,--input=b.json}",
  "gh api repos/williacj/emend/pulls/5 -q *",
  "eval gh api repos/williacj/emend/pulls/5 \"$X\"",
  "eval \"gh api repos/williacj/emend/pulls/5 $X\"",
  "bash -c 'gh api repos/williacj/emend/pulls/5 \"$1\"' _ --input=b.json",
  // A write that names no endpoint.
  "gh api -X PATCH -f title=x",
  "gh api --input b.json",
  "gh api -X DELETE",
  "gh api $ARGUMENTS",
  "gh api \"${ARGUMENTS[@]}\"",
  "gh api -X PATCH repos/williacj/emend/%zz/5 -f title=x",
  // The query is not on the command line, or not all of it is.
  "gh api graphql -F query=@mutation.graphql",
  "gh api graphql --field=query=@- <query.graphql",
  "gh api graphql --input query.json",
  "gh api graphql -f query=\"$(cat query.graphql)\"",
  "gh api graphql -f query=\"$QUERY\"",
  "gh api graphql -f query=\"query Q { a } $M\"",
  "gh api graphql -f query=\"query Q { a(b: \\\"}\\\") { c } } $(cat m)\"",
  "gh api graphql -f query=\"query Q $M { a }\"",
  "bash -c \"gh api graphql -f query='query Q { a } $M'\"",
  "gh api graphql -f query=$QUERY",
  "gh api graphql -f \"$FIELD\"",
  "gh api -X POST graphql",
  "gh api graphql -f query=\"mutation { $FIELDS }\"",
  "gh api graphql -f query=\"mutation { a(b: \\\"$(cat \"f\")\\\") { c } }\"",
  // Nothing shows whether these reach an issue or a pull request.
  "gh api graphql -f query='mutation($id: ID!) { addLabelsToLabelable(input: {labelableId: $id, labelIds: []}) { clientMutationId } }' -f id=\"$ID\"",
  "gh api graphql -f query='mutation($id: ID!) { a: addLabelsToLabelable(input: {labelableId: \"I_x\"}) { clientMutationId } b: clearLabelsFromLabelable(input: {labelableId: $id}) { clientMutationId } }' -F id=@f",
  "gh api graphql -f query='mutation { addLabelsToLabelable(input: {labelableId: \"I_x\"}) { clientMutationId } clearLabelsFromLabelable(input: {labelableId: \"\\u0050R_x\"}) { clientMutationId } }'",
  "gh api graphql -f query='mutation { deleteProjectV2Item(input: {projectId: \"PVT_x\", itemId: \"PVTI_x\"}) { clientMutationId } }'",
  "gh api -X DELETE orgs/o/projectsV2/1/items/5",
  "gh api -X POST orgs/o/projectsV2/1/items --input f",
];

test("the reserved-git hook refuses a gh api request that edits a pull request", (t) => {
  assertEditRulings(createTopicCheckout(t), API_EDITS, "reserved", /gh api/);
});

test("the reserved-git hook refuses a gh api graphql mutation that edits a pull request", (t) => {
  assertEditRulings(createTopicCheckout(t), GRAPHQL_EDITS, "reserved", /gh api/);
});

test("the reserved-git hook allows a gh api request that only reads, and looks nothing up for it", (t) => {
  const checkout = createTopicCheckout(t);
  assertEditRulings(checkout, API_READS, "allowed");
  assert.deepEqual(checkout.calls(), []);
});

test("the reserved-git hook allows a gh api request that writes something other than a pull request edit", (t) => {
  const checkout = createTopicCheckout(t);
  assertEditRulings(checkout, OTHER_API_WRITES, "allowed");
  assert.deepEqual(checkout.calls(), []);
  assertEditRulings(checkout, ISSUE_EDITS, "allowed");
  assert.equal(checkout.calls().length, ISSUE_EDITS.length, "each edit of an issue should cost one lookup");
});

test("the reserved-git hook says it could not check a gh api write that may edit a pull request", (t) => {
  assertEditRulings(createTopicCheckout(t), UNRESOLVED_API_WRITES, "unchecked", /gh api/);
  const hanging = createTopicCheckout(t, { pulls: { [ISSUE(9)]: "hang" } });
  assertAnswersInTime(hanging, ["gh api -X PATCH repos/williacj/emend/issues/9 -f title=x"]);
});

test("the reserved-git hook sees through each wrapper to a gh api edit as it does to a force push", (t) => {
  const edits = WRAPPED.map((wrapper) => wrapper("gh api -X PATCH repos/williacj/emend/pulls/5 -f title=x"));
  assertEditRulings(createTopicCheckout(t), edits, "reserved");
});

test("the settings grant a gh pr edit of the body only, and still deny every other option", () => {
  const { allow, deny } = JSON.parse(readFileSync(join(dirname(HOOK), "..", "settings.json"), "utf8")).permissions;
  assert.deepEqual(allow.filter((rule) => rule.includes("pr edit")), ["Bash(gh pr edit * --body-file *)"]);
  const denied = ["--base", "-B", "--title", "-t", "--body", "-b", "--milestone", "-m", "--remove-milestone",
    "--add-label", "--remove-label", "--add-reviewer", "--remove-reviewer", "--add-assignee", "--remove-assignee",
    "--add-project", "--remove-project", "--attach", "--repo", "-R"];
  assert.deepEqual(
    deny.filter((rule) => rule.includes("pr edit")),
    denied.map((option) =>
      option === "--remove-milestone" ? `Bash(*pr edit*${option}*)` : `Bash(*pr edit* ${option} *)`),
  );
});
