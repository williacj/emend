// ABOUTME: Claude Code's PreToolUse gate on Bash. Refuses reserved git and gh spellings and
// literal pushes to the default branch, whose name it reads from the local remote HEAD, and holds a
// `gh pr edit` to the body of the session's own pull request, which it looks up with `gh pr view`. It
// refuses a `gh api` request that edits a pull request.
// Reads the hook payload on stdin; prints a deny decision, or nothing when it has no objection.

import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { posix } from 'node:path';

const EVENT = 'PreToolUse';

// A permission rule is a lexical prefix, so it can say "this command" and "anything starting with
// this text", and cannot say "this command with any argument except these". That is the control
// AGENTS.md asks for, so it is made here instead.

// Two refusals, because either alone can be lost. The decision carries the reason; exit 2 blocks
// even where the decision is not read, and an exit code Claude Code does not recognise lets the
// command through.
function refuse(reason) {
  process.stdout.write(
    JSON.stringify({
      hookSpecificOutput: {
        hookEventName: EVENT,
        permissionDecision: 'deny',
        permissionDecisionReason: reason,
      },
    }),
  );
  process.stderr.write(`${reason}\n`);
  process.exit(2);
}

/** No objection. The permission rules and the prompt decide from here. */
function stepAside() {
  process.exit(0);
}

class Unreadable extends Error {}

const OPERATORS = ['&&', '||', ';', '|', '&', '\n'];

/**
 * Bash's two-character redirection operators whose second character is also the spelling of a
 * control operator. Read as one token, or the operator list above claims the second character and
 * divides a command where bash divides none.
 */
const REDIRECTION_OPERATOR = new Set(['<&', '>&', '>|', '>>', '<>']);

// A `<` or `>` that was quoted, or that belongs to an expansion, is text rather than a redirection.
// The tokens carry no quoting, so the lexer writes such a one as a character Unicode reserves from
// text, and every `<` or `>` left in a token is an operator. The characters that begin an expansion
// are written the same way where quoting makes them text, so one left in a token is one bash
// expands. A command that holds a reserved character itself is unreadable.
const SHELL_CHARACTERS = '<>$`*?[{';
const RESERVED_FROM_TEXT = /[\uFDD0-\uFDEF]/;
const literal = (ch) => String.fromCharCode(0xfdd0 + SHELL_CHARACTERS.indexOf(ch));
/** A `$` before a variable's name inside double quotes, whose value stays part of the one word. */
const QUOTED_VARIABLE = '\uFDDF';
/**
 * What begins a substitution inside double quotes, `$(` or a backtick. Its output stays part
 * of the one word too, and the rest of it is written as quoted text.
 */
const QUOTED_SUBSTITUTION = { $: '\uFDDE', '`': '\uFDDD' };
/** Text of an expansion: its `<` and `>` are no redirection, and bash still expands the rest. */
const asText = (read) => read.replace(/[<>]/g, literal);
/** Quoted text, which bash neither redirects nor expands. */
const asLiteral = (read) => read.replace(/[<>$`*?[{]/g, literal);
/** A token as it was written but for its quoting, for a token that is itself read as shell text. */
const asWritten = (token) =>
  token.replace(/[\uFDD0-\uFDEF]/g, (ch) =>
    ch === QUOTED_VARIABLE || ch === QUOTED_SUBSTITUTION.$
      ? '$'
      : ch === QUOTED_SUBSTITUTION['`']
        ? '`'
        : SHELL_CHARACTERS[ch.charCodeAt(0) - 0xfdd0],
  );
/**
 * Whether bash may make several words of this token, or words this gate does not see: it holds an
 * unquoted expansion, a `$@`, a command substitution or a process substitution.
 */
const mayBecomeOtherWords = (token) => /[$`*?[{\uFDDD\uFDDE]|[\uFDD0\uFDD1]\(/.test(token);

/**
 * The part of a word that may come before a redirection operator and belong to it: a descriptor's
 * number, or a name in braces. zsh takes only one digit as a number and passes longer ones to the
 * program, so digits too many to be a descriptor, as in an object id, are read as a word.
 */
const DESCRIPTOR = /^(\d{0,9}|\{[A-Za-z_][A-Za-z0-9_]*\})$/;

// Bash owns what a here-document is. This is a copy of the part of that rule the gate needs, so
// this is where the copy can disagree with bash, and what it does about each disagreement.
//
// A `<<` opens a here-document only where bash reads a command's words, and only where a
// redirection may begin. Skipping a body is the gate choosing not to read text, so a `<<` this
// lexer honours and bash ignores skips commands bash goes on to run — which is why the notion of
// where one can open must not exceed bash's. Bash reads no command word inside a quoted string,
// a comment, an arithmetic expression, a parameter expansion or a backtick substitution. The
// first, second, third and fifth the lexer takes whole. The fourth is taken whole in only one of the
// two readings `commandsIn` makes, and `$[ ]` in neither: instead this gate honours a `<<` only where the word being read is empty or is the
// file descriptor it redirects, which places a `<<` inside any word-internal construct out of
// reach without modelling any of them. That list was taken from bash by running it, and `[[ ]]`
// and a `case` pattern are absent from it because bash rejects a `<<` in either.
//
// That placement rule is narrower than bash's, which is a cost rather than a claim about bash:
// bash ends a word at `<` and `>`, so it begins a redirection straight after another
// redirection's target, and `cat >out<<EOF` is a here-document to bash and unreadable here. It is
// kept narrow deliberately. Honouring a `<<` because its word began with a redirection would
// honour `echo >${x:-<<W}` too, where bash reads no redirection at all and runs what follows —
// measured, and the reason the rule is not widened to the target.
//
// Where the copy still disagrees, it refuses:
//   - A body bash would end at end of input. Bash warns and runs the command; a permission
//     decision has no warning to give, and the alternative is skipping to the end of the text.
//   - A `<<` this gate cannot place: inside a word, as in `cat foo<<EOF`, `a=1<<EOF` and
//     `let x=1<<EOF`, and directly after a redirection, as in `cat >out<<EOF` and `cat <<A<<B`.
//     Bash makes every one of those a here-document. The gate cannot tell them apart from a `<<`
//     inside a construct of that word, so all of them are unreadable here.
//   - `$( (subshell) )`, whose first `)` the reading that divides expansions pairs with the `$(`.
//     Nothing is skipped.
//
// And one disagreement it does not settle by refusing, because it never did: the gate reads
// inside no command substitution and no subshell as commands, so `$(git push --force)`, its
// backtick spelling, and `( git push --force )` are all permitted and all run. That predates this
// lexer, is card #84, and nothing here widens or narrows it.

/** Where bash ends an unquoted word: a blank, or one of the characters that begin an operator. */
const METACHARACTER = /[ \t\n|&;()<>]/;

/**
 * Read the delimiter word of a here-document, from the first character after `<<` or `<<-`.
 *
 * Bash ends that word at an unquoted metacharacter and removes its quoting to get the delimiter,
 * so `<<'EOF'`, `<<"EOF"` and `<<\EOF` all close on a line reading `EOF`. Blanks may separate the
 * word from the operator.
 */
function delimiterAt(text, start) {
  let i = start;
  while (text[i] === ' ' || text[i] === '\t') i++;
  let delimiter = '';

  for (; i < text.length; i++) {
    const ch = text[i];
    if (ch === "'" || ch === '"') {
      const close = text.indexOf(ch, i + 1);
      if (close === -1) throw new Unreadable('the command has an unbalanced quote');
      delimiter += text.slice(i + 1, close);
      i = close;
      continue;
    }
    if (ch === '\\' && i + 1 < text.length) {
      delimiter += text[++i];
      continue;
    }
    if (METACHARACTER.test(ch)) break;
    delimiter += ch;
  }

  if (!delimiter) throw new Unreadable('a here-document names no delimiter');
  return { delimiter, end: i };
}

/**
 * A line with its ending removed. A line feed ends a line, and *every* carriage return before that
 * line feed belongs to the ending rather than to the text: bash closes a body named `W` on a line
 * reading `W`, `W\r`, `W\r\r` and so on without limit, so the rule is a run of them and not one.
 * Measured on this machine to a depth of six.
 *
 * A run of carriage returns only. A trailing space or tab closes no body, measured the same way,
 * so this takes carriage returns rather than trailing whitespace — trimming whitespace would close
 * bodies bash leaves open.
 *
 * Reading any of that run as text is how a body comes to be read as continuing past the line bash
 * ended it at, with the commands after it skipped. Stripping the whole run can only end a body
 * earlier, which surfaces more text as commands and can hide none.
 */
const withoutEnding = (line) => line.replace(/\r+$/, '');

/**
 * Skip the bodies the here-documents on the line just ended will be fed. A body is data on
 * standard input: it ends at a line that is exactly the delimiter, nothing in it is ever run, and
 * so nothing in it is read as shell text. `<<-` strips leading tabs from the body lines and from
 * that closing line.
 *
 * A body with no closing line is unreadable rather than skipped. Bash ends such a body at end of
 * input and runs the command anyway; refusing instead is the safe half of that disagreement,
 * because a `<<` this gate reads and bash does not cannot then swallow the commands after it.
 */
function skipBodies(text, start, pending) {
  let i = start;
  for (const { delimiter, stripTabs } of pending) {
    const closing = withoutEnding(delimiter);
    for (;;) {
      if (i >= text.length) throw new Unreadable('a here-document has no closing delimiter');
      const breakAt = text.indexOf('\n', i);
      const end = breakAt === -1 ? text.length : breakAt;
      const read = withoutEnding(text.slice(i, end));
      const line = stripTabs ? read.replace(/^\t+/, '') : read;
      i = breakAt === -1 ? end : breakAt + 1;
      if (line === closing) break;
      if (breakAt === -1) throw new Unreadable('a here-document has no closing delimiter');
    }
  }
  return i;
}

/**
 * The index of the parenthesis that closes an arithmetic expression, given the index of the first
 * of the two that open it — `$((` and `((` alike.
 *
 * `<<` inside either is bash's left shift rather than a redirection, so the expression is taken
 * whole and nothing in it is lexed. One that never closes is unreadable.
 */
function arithmeticEnd(text, firstParen) {
  let depth = 0;
  for (let i = firstParen; i < text.length; i++) {
    if (text[i] === '(') depth++;
    else if (text[i] === ')' && --depth === 0) return i;
  }
  throw new Unreadable('the command has an unclosed arithmetic expression');
}

const ANSI_C_LETTERS = {
  a: '\x07', b: '\b', e: '\x1b', E: '\x1b', f: '\f', n: '\n', r: '\r', t: '\t', v: '\v',
  '\\': '\\', "'": "'", '"': '"', '?': '?',
};
const ANSI_C_CODE =
  /\\(?:x\{([0-9A-Fa-f]+)\}|x([0-9A-Fa-f]{1,2})|u([0-9A-Fa-f]{1,4})|U([0-9A-Fa-f]{1,8})|([0-7]{1,3}))/y;

/**
 * Decode a `$'…'` string, from the first character inside it. Returns its text and the index of the
 * quote that closes it. Bash ends the text, though not the string, at a null character.
 */
function ansiQuotedAt(text, start) {
  let decoded = '';
  for (let i = start; i < text.length; i++) {
    if (text[i] === "'") return { decoded: decoded.split('\0')[0], end: i };
    if (text[i] !== '\\') {
      decoded += text[i];
      continue;
    }
    ANSI_C_CODE.lastIndex = i;
    const code = ANSI_C_CODE.exec(text);
    if (code) {
      const [written, braced, byte, short, long, octal] = code;
      const point = octal ? parseInt(octal, 8) & 0xff : parseInt(braced ?? byte ?? short ?? long, 16);
      if (point > 0x10ffff) throw new Unreadable('an escape names no character');
      decoded += String.fromCodePoint(point);
      i += written.length - 1;
      continue;
    }
    i++;
    if (text[i] === 'c' && i + 1 < text.length) {
      decoded += String.fromCharCode(text.charCodeAt(++i) & 0x1f);
    } else decoded += ANSI_C_LETTERS[text[i]] ?? `\\${text[i] ?? ''}`;
  }
  throw new Unreadable('the command has an unbalanced quote');
}

/** The index of the backtick that closes a substitution, or -1. One behind a backslash is inside it. */
function closingBacktick(text, start) {
  for (let i = start; i < text.length; i++) {
    if (text[i] === '\\') i++;
    else if (text[i] === '`') return i;
  }
  return -1;
}

/** Refuse text that holds a character the lexer gives a meaning of its own. */
function requireUnreserved(text) {
  if (RESERVED_FROM_TEXT.test(text)) {
    throw new Unreadable('the command holds a character reserved from text');
  }
}

/**
 * Split a command line into the separate commands it runs, each as a token list, honouring quotes
 * and backslash escapes. An unbalanced quote is unreadable rather than a guess.
 *
 * `wholeExpansions` says how an unquoted expansion is read. When true, `$( )`, `${ }`, backticks and
 * `<( )` are part of the word they stand in, blanks and operators included, which is how bash finds
 * the words around one. When false, the blanks and operators inside an unquoted one divide words and
 * commands, which reaches a command inside a substitution once an operator has come before it.
 */
function commandsIn(text, wholeExpansions) {
  requireUnreserved(text);
  const commands = [];
  let tokens = [];
  let token = '';
  let open = false; // a token is open even when it lexed to the empty string, as "" does
  let quote = null;
  let word = ''; // the word being read, which is what says whether a redirection may begin here
  const pending = []; // the here-documents opened on the line being read, in the order bash feeds them
  // Each open expansion: the character that closes it, and the quote it interrupted, restored then.
  const suspended = [];
  let quotedSubst = 0; // how many of those quotes were real, so the text is inside one after all
  const insideAWord = () => (wholeExpansions ? suspended.length > 0 : quotedSubst > 0);

  // A token is what the rules are read against; a word is bash's grammar. They differ, because
  // quoting leaves the token and never the word: `""` lexes to an empty token and a real word.
  const add = (read) => {
    token += read;
    word += read;
    open = true;
  };
  const endToken = () => {
    if (open) tokens.push(token);
    token = '';
    word = '';
    open = false;
  };
  // An unquoted `<` or `>` ends the word before it, unless that is the descriptor it redirects.
  // `word` is kept, because it also says where a here-document may open, and that rule stays narrow.
  // Inside a substitution the operator belongs to another command, and the token is left whole.
  const beginRedirection = () => {
    if (!open || suspended.length || DESCRIPTOR.test(word)) return;
    tokens.push(token);
    token = '';
  };
  const openExpansion = (opening, close) => {
    suspended.push({ quote, close, start: token.length });
    if (quote !== null) quotedSubst++;
    quote = null;
    add(opening);
  };
  const closeExpansion = () => {
    const { quote: interrupted, close, start } = suspended.pop();
    quote = interrupted;
    if (quote !== null) quotedSubst--;
    add(close);
    if (quote === '"' && close === ')' && !quotedSubst) {
      token = token.slice(0, start) + QUOTED_SUBSTITUTION.$ + asLiteral(token.slice(start + 1));
    }
  };
  const endCommand = () => {
    endToken();
    if (tokens.length) commands.push(tokens);
    tokens = [];
  };

  for (let i = 0; i < text.length; i++) {
    const ch = text[i];
    // Inside `${ }` bash reads quoting and expansions, and no comment, operator or redirection.
    const inParameter = quote === null && suspended.at(-1)?.close === '}';

    // Arithmetic, in the `$(( ))` expansion form and in the `((  ))` command form. Read before the
    // quote state, because an expansion is inside double quotes as often as outside them, and is
    // not shell text in either place. The command form only begins where a command may.
    if ((quote === null || quote === '"') && text.startsWith('$((', i)) {
      const end = arithmeticEnd(text, i + 1);
      const arithmetic = text.slice(i, end + 1);
      add(quote ? QUOTED_SUBSTITUTION.$ + asLiteral(arithmetic.slice(1)) : asText(arithmetic));
      i = end;
      continue;
    }
    if (quote === null && !inParameter && word === '' && text.startsWith('((', i)) {
      const end = arithmeticEnd(text, i);
      add(asText(text.slice(i, end + 1)));
      i = end;
      continue;
    }
    // A comment runs to the end of the line and bash reads no word in any of it. The line feed is
    // left to the loop, because a here-document opened earlier on this line takes its body after
    // it — `cat <<EOF # a note` is one here-document and one comment.
    if (quote === null && !inParameter && word === '' && ch === '#') {
      const breakAt = text.indexOf('\n', i);
      i = (breakAt === -1 ? text.length : breakAt) - 1;
      continue;
    }
    // A backtick substitution looks for its own here-document bodies inside itself, so a `<<` in
    // one takes nothing from the lines after it. Taken whole, as `$( )`'s contents already are.
    if (ch === '`' && (quote === null || (wholeExpansions && quote === '"'))) {
      // The other reading ends at any backtick, so the text after a nested one is still ruled on.
      const close = wholeExpansions ? closingBacktick(text, i + 1) : text.indexOf('`', i + 1);
      if (close === -1) throw new Unreadable('the command has an unclosed backtick substitution');
      const substitution = text.slice(i, close + 1);
      add(quote ? QUOTED_SUBSTITUTION['`'] + asLiteral(substitution.slice(1)) : asText(substitution));
      i = close;
      continue;
    }

    // `$( )` is a command in its own right, and stays one inside double quotes, so a `<<` in it
    // opens a real here-document. Its text is still collected into the word being built, because
    // the words around a substitution belong to the command that wrote it.
    if ((quote === null || quote === '"') && ch === '$' && text[i + 1] === '(') {
      openExpansion('$(', ')');
      i++;
      continue;
    }
    if (quote === '"' && ch === '$') {
      const [variable] = /^\$(?:[A-Za-z0-9_#?!$*-]|\{[A-Za-z_][A-Za-z0-9_]*\})/.exec(text.slice(i, i + 256)) ?? [];
      if (variable) {
        add(QUOTED_VARIABLE + asLiteral(variable.slice(1)));
        i += variable.length - 1;
        continue;
      }
    }
    if (wholeExpansions && (quote === null || quote === '"') && ch === '$' && text[i + 1] === '{') {
      openExpansion('${', '}');
      i++;
      continue;
    }
    if (quote === null && ch === '$' && text[i + 1] === "'") {
      const { decoded, end } = ansiQuotedAt(text, i + 2);
      requireUnreserved(decoded);
      word += "'";
      add(asLiteral(decoded));
      i = end;
      continue;
    }
    // `$"…"` is a double-quoted string that bash may translate, so only the `$` is dropped.
    if (quote === null && ch === '$' && text[i + 1] === '"') continue;

    // Bash removes a backslash and the line feed after it, except inside single quotes.
    if (ch === '\\' && text[i + 1] === '\n' && quote !== "'") {
      i++;
      continue;
    }
    if (quote) {
      if (ch === '\\' && quote === '"' && i + 1 < text.length) add(asLiteral(text[++i]));
      else if (ch === quote) {
        quote = null;
        open = true;
      } else if (quote === '"' && ch === '`') add(QUOTED_SUBSTITUTION['`']);
      // What begins no expansion is text, as the `$` of `"$ 5"` is.
      else if (quote === '"' && ch === '$' && /[@{[(]/.test(text[i + 1])) add(ch);
      else add(asLiteral(ch));
      continue;
    }

    if (suspended.length && ch === suspended.at(-1).close) {
      closeExpansion();
      continue;
    }
    if (ch === "'" || ch === '"') {
      quote = ch;
      // The quoting marks the word without entering the token, which is where it is stripped.
      word += ch;
      open = true;
      continue;
    }
    if (ch === '\\' && i + 1 < text.length) {
      // The backslash marks the word as quoted, as a quote does above.
      word += ch;
      add(asLiteral(text[++i]));
      continue;
    }
    if (inParameter) {
      add(asText(ch));
      continue;
    }
    // A parenthesis inside a substitution closes before the substitution does.
    if (wholeExpansions && ch === '(' && suspended.length) {
      openExpansion('(', ')');
      continue;
    }
    // A process substitution, `<(…)` or `>(…)`, stands for a file's name and is part of a word.
    if ((ch === '<' || ch === '>') && text[i + 1] === '(') {
      if (wholeExpansions) {
        openExpansion(`${asText(ch)}(`, ')');
        i++;
        continue;
      }
      add(asText(ch));
      continue;
    }
    // `<&`, `>&` and `>|` are single redirection operators to bash, so the `&` or `|` in one is no
    // control operator and divides no commands. Read here, before the operator list below can
    // split `2>&1` into `2>` and `1`, or `>| out` into `>` and `out`, and leave the program of
    // `2>&1 git push --force` in a command of its own behind a bare descriptor. `>>` and `<>` hold no
    // control operator, and are read here so that the second character begins no redirection.
    //
    // This narrows what counts as an operator, so text that was two commands becomes one and the
    // words of the second become trailing words of the first. That can hide nothing: a command's
    // program is its first word, and none of these operators had a program after it in any
    // spelling — measured, and the pull request reports what bash ran for each. The one other
    // effect is that such a word is no longer empty where a `<<` follows it, so `2>&1<<EOF` turns
    // from a here-document this gate honours into one it cannot place and refuses. That is the
    // direction that skips no text.
    if (REDIRECTION_OPERATOR.has(text.slice(i, i + 2))) {
      beginRedirection();
      add(text.slice(i, i + 2));
      i++;
      continue;
    }
    if (ch === '<' && text[i + 1] === '<') {
      // A here-string carries its data on this line, so it opens no body and skips nothing.
      if (text[i + 2] === '<') {
        beginRedirection();
        add('<<<');
        i += 2;
        continue;
      }
      // Bash begins a redirection at the start of a word, or straight after the file descriptor
      // it redirects, and nowhere else. A `<<` further into a word is inside some construct of
      // that word — `${x:-<<W}`, `$[1<<W]` — and a `<<` this gate cannot place is one it must not
      // skip a body for, because the text it skipped would be commands bash goes on to run.
      if (word !== '' && !/^\d+$/.test(word)) {
        throw new Unreadable('a `<<` appears where a here-document cannot be placed');
      }
      const stripTabs = text[i + 2] === '-';
      const { delimiter, end } = delimiterAt(text, i + (stripTabs ? 3 : 2));
      pending.push({ delimiter, stripTabs });
      // The redirection stays in the token list rather than being dropped, because a word removed
      // here is a word an option that takes a value would swallow from further along the command.
      add((stripTabs ? '<<-' : '<<') + delimiter);
      i = end - 1;
      continue;
    }
    if (ch === '\n' && pending.length) {
      i = skipBodies(text, i + 1, pending) - 1;
      pending.length = 0;
      word = '';
      if (!insideAWord()) endCommand();
      continue;
    }
    if (insideAWord()) {
      token += ch;
      open = true;
      // A substitution that stands inside a word is part of it, so its blanks and its operators
      // divide no commands. They still divide its words, which is what places a `<<`.
      if (ch === ' ' || ch === '\t' || ch === '\n' || OPERATORS.includes(ch)) word = '';
      else word += ch;
      continue;
    }
    if (ch === ' ' || ch === '\t' || ch === '\r') {
      endToken();
      continue;
    }
    if (OPERATORS.includes(text.slice(i, i + 2))) {
      endCommand();
      i++;
      continue;
    }
    if (OPERATORS.includes(ch)) {
      endCommand();
      continue;
    }

    if (ch === '<' || ch === '>') beginRedirection();
    add(ch);
  }

  if (quote) throw new Unreadable('the command has an unbalanced quote');
  if (suspended.length) throw new Unreadable('the command has an unclosed expansion');
  if (pending.length) throw new Unreadable('a here-document has no closing delimiter');
  endCommand();
  return commands;
}

const basename = (word) => word.split(/[\\/]/).pop();

/** Git's options that sit before the subcommand and swallow the word after them. */
const GIT_GLOBALS_TAKING_A_VALUE = new Set([
  '-c',
  '-C',
  '--attr-source',
  '--config-env',
  '--exec-path',
  '--git-dir',
  '--namespace',
  '--work-tree',
]);

/**
 * Each subcommand's options that swallow the word after them, so a value is never read as a flag. A
 * gh command is keyed by its whole path, `gh pr merge`, and a git one by its subcommand.
 * `attached` holds the short options whose value is optional, and so is only ever in the same word.
 */
const VALUE_OPTIONS = {
  commit: {
    long: new Set([
      '--author',
      '--cleanup',
      '--date',
      '--file',
      '--fixup',
      '--message',
      '--pathspec-from-file',
      '--reedit-message',
      '--reuse-message',
      '--squash',
      '--template',
      '--trailer',
    ]),
    short: new Set(['m', 'F', 'C', 'c', 't']),
    attached: new Set(['S', 'u']),
  },
  push: {
    long: new Set(['--exec', '--push-option', '--receive-pack', '--repo']),
    short: new Set(['o']),
  },
  branch: {
    long: new Set([
      '--contains',
      '--format',
      '--merged',
      '--no-contains',
      '--no-merged',
      '--points-at',
      '--set-upstream-to',
      '--sort',
    ]),
    short: new Set(['u']),
    attached: new Set(['t']),
  },
  config: {
    long: new Set(['--blob', '--comment', '--default', '--file', '--type', '--url', '--value']),
    short: new Set(['f', 't']),
  },
  'update-ref': {
    long: new Set(),
    short: new Set(['m']),
  },
  'gh api': {
    long: new Set([
      '--cache',
      '--field',
      '--header',
      '--hostname',
      '--input',
      '--jq',
      '--method',
      '--preview',
      '--raw-field',
      '--template',
    ]),
    short: new Set(['F', 'H', 'X', 'f', 'p', 'q', 't']),
  },
  'gh pr close': {
    long: new Set(['--comment', '--repo']),
    short: new Set(['c', 'R']),
  },
  // Any option but the body file's is refused, so no other option's value has to be stepped over.
  'gh pr edit': {
    long: new Set(['--body-file']),
    short: new Set(['F']),
  },
  'gh pr merge': {
    long: new Set([
      '--author-email',
      '--body',
      '--body-file',
      '--match-head-commit',
      '--repo',
      '--subject',
    ]),
    short: new Set(['A', 'b', 'F', 'R', 't']),
  },
  'gh pr update-branch': {
    long: new Set(['--repo']),
    short: new Set(['R']),
  },
};

const isCluster = (token) => /^-[A-Za-z]+$/.test(token);
const longName = (token) => token.split('=')[0];

/**
 * Whether a written option is this long one. Git resolves an unambiguous prefix of a long option to
 * that option, so `--mir` is `--mirror`. A prefix git rejects as ambiguous matches here too, which
 * refuses only a command git would not have run.
 */
const spells = (option, name) => option.startsWith('--') && name.startsWith(option);

/**
 * Walk one git or gh invocation, handing each option and each operand to the caller. Options after a
 * bare `--` are operands, as is every word after the first operand of `config`, and a value is
 * never offered as an option. The caller is given the option's name, its word, and its value as gh
 * reads it.
 */
function walkArguments(words, subcommand, onOption, onOperand) {
  const values = VALUE_OPTIONS[subcommand] ?? { long: new Set(), short: new Set() };
  let operandsOnly = false;

  for (let i = 0; i < words.length; i++) {
    const word = words[i];

    if (operandsOnly || word === '-' || !word.startsWith('-')) {
      onOperand(word);
      // Git stops reading options at `config`'s first operand: `config <key> --get` sets the key.
      if (subcommand === 'config') operandsOnly = true;
      continue;
    }
    if (word === '--') {
      operandsOnly = true;
      continue;
    }

    if (word.startsWith('--')) {
      const name = longName(word);
      onOption(name, word, word === name ? words[i + 1] : word.slice(name.length + 1));
      // Only `config` is ruled on by which operand is which, so only there must an abbreviated
      // option's value be skipped. Skipping it never hides an option, because git may reject the
      // abbreviation as ambiguous where this list holds only one name it could be.
      const abbreviates =
        subcommand === 'config' &&
        !words[i + 1]?.startsWith('-') &&
        [...values.long].some((name) => spells(word, name));
      if (values.long.has(word) || abbreviates) i++;
      continue;
    }

    const letters = word.slice(1);
    for (let n = 0; n < letters.length; n++) {
      // gh reads what follows an `=` as the value of the letter before it, as in `-m=true`.
      if (letters[n] === '=') break;
      onOption(`-${letters[n]}`, word, letters.slice(n + 1).replace(/^=/, '') || words[i + 1]);
      if (values.attached?.has(letters[n])) break;
      if (!values.short.has(letters[n])) continue;
      // Everything after an option that takes a value is that value rather than more flags.
      // `-m"a message"` lexes to one token, and the letters of the message are not options.
      // Where the option is the last letter, the value is the word after it instead.
      if (n === letters.length - 1) i++;
      break;
    }
  }
}

/** Where AGENTS.md states how a pull request may be edited. */
const PULL_REQUEST_EDIT_RULE = '"Git operations reserved to the owner"';

const deletesTheHeadBranch = (option) =>
  option === '--delete-branch' || option === '-d'
    ? 'deleting a pull request\'s head branch (--delete-branch)'
    : null;

const RESERVED = {
  commit: (option) =>
    // -n is git's own short spelling of --no-verify on commit. On push it means --dry-run, which is
    // why this rule is bound to the subcommand rather than to the flag.
    spells(option, '--no-verify') || option === '-n'
      ? 'a commit that skips the hooks (--no-verify)'
      : null,
  push: (option) =>
    spells(option, '--no-verify')
      ? 'a push that skips the hooks (--no-verify)'
      : spells(option, '--force-with-lease') || spells(option, '--force-if-includes') || option === '-f'
        ? 'a force push'
        : spells(option, '--mirror')
          ? 'a force push of every ref (--mirror)'
          : spells(option, '--delete') || option === '-d'
            ? 'deleting a remote branch'
            : spells(option, '--prune')
              ? 'deleting remote branches (--prune)'
              : null,
  branch: (option) =>
    spells(option, '--delete') || option === '-d' || option === '-D'
      ? 'deleting a branch'
      : null,
  'update-ref': (option) =>
    spells(option, '--delete') || option === '-d'
      ? 'deleting a ref (update-ref -d)'
      : null,
  'gh pr close': deletesTheHeadBranch,
  'gh pr edit': (option) =>
    option === '--body-file' || option === '-F'
      ? null
      : `editing more of a pull request than its body, or selecting its repository (${PULL_REQUEST_EDIT_RULE})`,
  'gh pr merge': deletesTheHeadBranch,
  'gh pr update-branch': (option) =>
    option === '--rebase' ? 'a force push (update-branch --rebase)' : null,
};

const PUSH_RESERVED_OPERAND = (word) =>
  word.startsWith('+')
    ? 'a force push (the +refspec form)'
    : word.startsWith(':') && word.length > 1
      ? 'deleting a remote branch (the :branch form)'
      : null;

/** The words the program receives: bash takes each redirection, and its target, out of them. */
function withoutRedirections(given) {
  const words = [];
  for (let i = 0; i < given.length; i++) {
    const redirection = REDIRECTION.exec(given[i]);
    if (!redirection) words.push(given[i]);
    else if (redirection[0].length === given[i].length) i++;
  }
  return words;
}

const CONFIG_SUBCOMMANDS = new Set([
  'edit',
  'get',
  'list',
  'remove-section',
  'rename-section',
  'set',
  'unset',
]);

/**
 * The gh command these words run, as `gh pr merge`: gh's group and the command in it.
 *
 * gh accepts a command's options ahead of the command itself, and finds the command by skipping
 * them. An option it does not know there takes the word after it, unless it holds an `=` or is a
 * cluster of letters. So `gh pr -b view merge 5` is a merge whose body is `view`. An empty word is
 * skipped too, so `gh pr "" merge` is a merge.
 */
function ghCommand(words) {
  const path = ['gh'];
  for (let i = 0; i < words.length && path.length < 3; i++) {
    const word = words[i];
    if (word === '') continue;
    if (!word.startsWith('-')) path.push(word);
    else if (!word.includes('=') && (word.startsWith('--') || word.length === 2)) i++;
  }
  return path.join(' ');
}

/**
 * Refuse a `git config` that changes or removes `core.hooksPath`, or the `core` section that holds
 * it. The action is a subcommand in the first word, or else an option, or else the operand count:
 * `config <key>` reads and `config <key> <value>` sets.
 */
function configObjection(given) {
  // The operands are counted, so a redirection must not be one: `config core.hooksPath 2>/dev/null`
  // is a read.
  const words = withoutRedirections(given);
  const subcommand = CONFIG_SUBCOMMANDS.has(words[0]) ? words.shift() : null;
  const options = [];
  const operands = [];
  walkArguments(
    words,
    'config',
    (option) => options.push(option),
    // Git reads section names and keys without regard to case.
    (operand) => operands.push(operand.toLowerCase()),
  );
  const acts = (action) =>
    subcommand ? subcommand === action : options.some((option) => spells(option, `--${action}`));

  if (acts('remove-section') || acts('rename-section')) {
    return operands.includes('core')
      ? 'removing or renaming the config section that holds core.hooksPath'
      : null;
  }
  if (operands[0] !== 'core.hookspath') return null;
  if (acts('unset') || acts('unset-all')) return 'unsetting core.hooksPath';
  const sets = subcommand
    ? subcommand === 'set'
    : operands.length > 1 && !options.some((option) => option.startsWith('--get'));
  return sets ? 'changing core.hooksPath' : null;
}

/** Refuse a refspec that spells the local remote's default branch as its destination. */
function literalDefaultPush(words, cwd) {
  let remote = null;
  const operands = [];
  walkArguments(
    words,
    'push',
    (option, raw) => {
      if (option === '--repo' && raw.startsWith('--repo=')) remote = raw.slice('--repo='.length);
    },
    (operand) => operands.push(operand),
  );
  remote ??= operands.shift();
  if (!remote) return null;

  const named = spawnSync('git', ['symbolic-ref', '-q', `refs/remotes/${remote}/HEAD`], {
    cwd, encoding: 'utf8',
  });
  const prefix = `refs/remotes/${remote}/`;
  const answer = named.stdout?.trim();
  if (named.status !== 0 || !answer?.startsWith(prefix)) return null;
  const branch = answer.slice(prefix.length);
  if (!branch) return null;

  for (const refspec of operands) {
    const colon = refspec.lastIndexOf(':');
    const destination = colon === -1 ? refspec : refspec.slice(colon + 1);
    if (destination === branch || destination === `refs/heads/${branch}`) {
      return `a push to the default branch ${branch}`;
    }
  }
  return null;
}

/** The repository whose pull requests a session may edit, by the rule in AGENTS.md. */
const REPOSITORY = 'williacj/emend';

/**
 * Why a command that may edit a pull request could not be ruled on, once one could not. It is kept
 * rather than thrown, so a reserved command found later in the same text is still the reason given.
 */
let uncheckable = null;
function couldNotCheck(why, what = 'this pull request edit') {
  uncheckable ??= `${what}, so it refused: ${why}`;
  return null;
}

// Claude Code lets the call go on when this hook outlasts the timeout .claude/settings.json gives
// it, so what these limits add up to stays well inside that timeout.
const GIT_TIMEOUT_MS = 1_500;
const GH_TIMEOUT_MS = 5_000;

/** The one line a git command printed in that checkout, or null when it failed. */
function gitLine(args, cwd) {
  const { status, stdout } = spawnSync('git', args, {
    cwd, encoding: 'utf8', timeout: GIT_TIMEOUT_MS, windowsHide: true,
  });
  return status === 0 ? stdout.trim() : null;
}

/** What a gh command that prints JSON answered, or undefined once the reason it gave none is kept. */
function askGh(name, args, { cwd, what }) {
  const { status, stdout, error } = spawnSync('gh', args, {
    cwd,
    encoding: 'utf8',
    env: { ...process.env, GH_PROMPT_DISABLED: '1' },
    stdio: ['ignore', 'pipe', 'ignore'],
    timeout: GH_TIMEOUT_MS,
    windowsHide: true,
  });
  let why;
  if (error?.code === 'ETIMEDOUT') why = `\`${name}\` did not answer in time`;
  else if (status !== 0) why = `\`${name}\` found nothing, or could not run`;
  else {
    try {
      return JSON.parse(stdout);
    } catch {
      why = `\`${name}\` gave an answer this hook cannot read`;
    }
  }
  couldNotCheck(why, what);
  return undefined;
}

/** Each lookup's ruling, because one command is read more than once. */
const lookups = new Map();

/** The ruling of a lookup. There is time for one only, so `why` is the reason a second is refused. */
function lookUp(key, ask, why, what) {
  if (!lookups.has(key)) {
    if (lookups.size) return couldNotCheck(why, what);
    lookups.set(key, ask());
  }
  return lookups.get(key);
}

/**
 * Whether this selector names the session's own pull request: the one in REPOSITORY whose head is
 * the branch the checkout is on, in REPOSITORY. Returns the reason to refuse, or null.
 *
 * `gh pr view` finds a pull request by the same rules as `gh pr edit`, so it is asked with the
 * selector as given, an empty one included, and nothing here decides what a selector means. No text
 * it returns is repeated in a reason, because anyone may name a branch on a fork.
 */
function otherPullRequest(selector, cwd) {
  const head = gitLine(['symbolic-ref', '-q', 'HEAD'], cwd);
  if (!head?.startsWith('refs/heads/')) return couldNotCheck('the session is on no branch of a git checkout');
  const branch = head.slice('refs/heads/'.length);
  const origin = gitLine(['remote', 'get-url', 'origin'], cwd);
  if (!/^(?:https:\/\/(?:[^/@]+@)?|ssh:\/\/git@|git@)github\.com[:/]williacj\/emend(?:\.git)?\/?$/i.test(origin ?? '')) {
    return couldNotCheck(`the session's checkout has no origin that is ${REPOSITORY}`);
  }

  const found = askGh(
    'gh pr view',
    ['pr', 'view', '--json', 'url,headRefName,headRepository,headRepositoryOwner', ...(selector ? ['--', selector] : [])],
    { cwd },
  );
  if (found === undefined) return null;
  const base = /^https:\/\/github\.com\/([^/]+\/[^/]+)\/pull\/\d+$/.exec(found?.url)?.[1];
  const owner = found?.headRepositoryOwner?.login;
  const name = found?.headRepository?.name;
  if (!base || !owner || !name || !found.headRefName) {
    return couldNotCheck('`gh pr view` did not say which repository and branch the pull request is from');
  }

  const other = (why) =>
    `editing a pull request that is not the session's own: ${why} (${PULL_REQUEST_EDIT_RULE})`;
  if (base.toLowerCase() !== REPOSITORY) return other(`it is not in ${REPOSITORY}`);
  if (`${owner}/${name}`.toLowerCase() !== REPOSITORY) return other(`its head is not in ${REPOSITORY}`);
  if (found.headRefName !== branch) return other(`its head is not ${branch}, the branch this session is on`);
  return null;
}

/**
 * Rule on a `gh pr edit`, given the words after `gh` and the session it runs in. AGENTS.md excepts
 * one edit from its rule: the body-file option alone, on the session's own pull request.
 */
function pullRequestEditObjection(given, session) {
  if (session.repositorySelected || process.env.GH_REPO) {
    return `selecting the repository of a pull request edit with GH_REPO (${PULL_REQUEST_EDIT_RULE})`;
  }
  const words = withoutRedirections(given);
  const operands = [];
  let objection = null;
  let carriesABody = false;
  walkArguments(
    words,
    'gh pr edit',
    (option) => {
      carriesABody = true;
      objection ??= RESERVED['gh pr edit'](option);
    },
    (operand) => operands.push(operand),
  );
  if (objection) return objection;
  if (!carriesABody) {
    return `editing a pull request with no body-file option (${PULL_REQUEST_EDIT_RULE})`;
  }

  if (session.unknown) return couldNotCheck(session.unknown);
  if (!session.isOnlyCommand()) {
    return couldNotCheck('it could not tell which checkout the edit runs in, because the line holds another command');
  }
  // The command's own two words are operands too, wherever gh accepted them.
  for (const word of ['pr', 'edit']) operands.splice(operands.indexOf(word), 1);
  if (given.some(mayBecomeOtherWords) || operands.some((operand) => operand.includes(QUOTED_VARIABLE))) {
    return couldNotCheck('the shell works out some of its words, so write each one out');
  }
  if (operands.length > 1) return couldNotCheck('it names more than one pull request');

  const selector = asWritten(operands[0] ?? '');
  // gh asks the host a URL names, so a URL for anywhere else is refused before anything is asked.
  if (/^https?:/i.test(selector) && !/^https?:\/\/(?:www\.)?github\.com\/williacj\/emend\/pull\/\d/i.test(selector)) {
    return `editing a pull request outside ${REPOSITORY} (${PULL_REQUEST_EDIT_RULE})`;
  }
  return lookUp(
    `gh pr view ${selector}`,
    () => otherPullRequest(selector, session.cwd),
    'shells may read it as naming more than one pull request',
  );
}

const API_EDIT = `editing a pull request with \`gh api\` (${PULL_REQUEST_EDIT_RULE})`;
const couldNotCheckRequest = (why) => couldNotCheck(why, 'whether this `gh api` request edits a pull request');
const WRITE_IT_OUT = 'the shell works out some of its words, so quote each value and write the rest out';

/** What bash puts into a word while leaving it one word, as the lexer marks it. */
const EXPANDED_IN_QUOTES = /[\uFDDD-\uFDDF]/;
/**
 * This word without what bash leaves alone in it: `{}`, a `{owner}` that gh fills in, and the `[]`
 * that ends a field's name.
 */
const withoutPlaceholders = (word) =>
  word.replace(/\{[a-z]*\}/g, '').replace(/^([^[\]]*)\[\]([^[\]]*)$/, '$1$2');
/** Whether bash may make several words of this one. */
const maySplit = (word) => /[$`*?[{]/.test(withoutPlaceholders(word));
/**
 * Whether it may make several with nothing written ahead of the first, so that any of them may be an
 * option, or is a list of words by design, as `"$@"` is. An expansion further into a word is read as
 * completing the endpoint or the value the word began.
 */
const mayBeOptions = (word) => /^[$`*?[{]|\$@|\$\{[^}]*@/.test(withoutPlaceholders(word));
const isExpanded = (word) => EXPANDED_IN_QUOTES.test(word) || maySplit(word);
/** The same for this shell or an outer one, which leaves its `$` here as text, where gh has no use for one. */
const isExpandedByAnyShell = (word) => isExpanded(word) || /[$`]/.test(asWritten(word));

// The GraphQL mutations that change what `gh pr edit` can change, by what their input names.
const MUTATIONS_OF_A_PULL_REQUEST = new Set([
  'requestCopilotCodeReview',
  'requestReviews',
  'requestReviewsByLogin',
  'rerequestReviews',
  'updatePullRequest',
]);
const MUTATIONS_OF_AN_ISSUE_OR_PULL_REQUEST = new Set([
  'addAssigneesToAssignable',
  'addLabelsToLabelable',
  'addProjectCard',
  'addProjectV2ItemById',
  'clearLabelsFromLabelable',
  'removeAssigneesFromAssignable',
  'removeLabelsFromLabelable',
  'replaceActorsForAssignable',
]);
/** These name an item on a project board, whose id does not say what the item is. */
const MUTATIONS_OF_A_PROJECT_ITEM = new Set(['deleteProjectCard', 'deleteProjectV2Item']);
// A node id begins with its type. The older form is the same in base64: `011:PullRequest`, `05:Issue`.
const PULL_REQUEST_ID = /^(?:PR_|MDExOlB1bGxSZXF1ZXN0)/;
const ISSUE_ID = /^(?:I_|MDU6SXNzdW)/;
const QUERY_BEGINNINGS = new Set(['{', 'fragment', 'query', 'subscription']);
// A comment ends as GitHub ends it, at a line feed. A block string takes in every quote that closes it.
const GRAPHQL_TOKEN = /"""(?:\\"""|[^])*?"{3,}|"(?:\\.|[^"\\\n])*"|#[^\n]*|[A-Za-z_][A-Za-z0-9_]*|[^\s]/g;

/**
 * Whether the shell adds to this query outside all its braces, where another operation may stand. A
 * `$` of GraphQL's own stands there only inside parentheses, so any other was an outer shell's.
 */
function expandsBetweenOperations(value) {
  const marked = value.replace(/[$`]/g, QUOTED_VARIABLE).replace(/[\uFDD0-\uFDD7]/g, asWritten);
  let braces = 0;
  let parentheses = 0;
  for (const token of marked.match(GRAPHQL_TOKEN) ?? []) {
    if (token === '{') braces++;
    else if (token === '}') braces--;
    else if (token === '(') parentheses++;
    else if (token === ')') parentheses--;
    else if (braces <= 0 && (EXPANDED_IN_QUOTES.test(token) || (token === '$' && parentheses <= 0))) return true;
  }
  return false;
}

/**
 * Whether GitHub may end this token elsewhere: a comment or string with a carriage return inside it,
 * a block string closed, or escaped with a backslash, by more than three quotes, or a lone quote.
 */
const mayEndElsewhere = (token) =>
  token === '"' ||
  (/^(?:#|"(?!""))/.test(token) && /\r(?!$)/.test(token)) ||
  (token.startsWith('"""') && /\\"{4}|""""$/.test(token.slice(3)));

/** This query's tokens, without the commas and comments that GraphQL ignores. */
const graphqlTokens = (value) =>
  (asWritten(value).match(GRAPHQL_TOKEN) ?? []).filter((token) => token !== ',' && !token.startsWith('#'));

/**
 * Whether these tokens hold a mutation operation, the names they select as fields, and whether
 * `mutation` stands anywhere else but as an alias or a variable. An alias, an argument, a variable,
 * a directive and the name of an operation or fragment are not fields.
 */
function operationsAndFields(tokens) {
  let braces = 0;
  let parentheses = 0;
  let mutates = false;
  let namesMutation = false;
  const fields = [];
  tokens.forEach((token, at) => {
    const before = tokens[at - 1];
    const beginsDefinition =
      braces === 0 && parentheses === 0 && (before === undefined || before === '}' || before.startsWith('"'));
    // A variable's name also takes in the word written against it, as `Xmutation` in `"$X"'mutation'`.
    const isWritten = before === '$' ? /.mutation$/.test(token) : token === 'mutation';
    if (isWritten && !beginsDefinition && tokens[at + 1] !== ':') namesMutation = true;
    if (token === '{') braces++;
    else if (token === '}') braces--;
    else if (token === '(') parentheses++;
    else if (token === ')') parentheses--;
    else if (parentheses > 0) return;
    else if (braces > 0) {
      // `.` ends the `...` of a fragment spread, and a name before `:` is an alias.
      if (before !== '.' && before !== '@' && tokens[at + 1] !== ':') fields.push(token);
    } else if (token === 'mutation' && beginsDefinition) mutates = true;
  });
  return { mutates, fields, namesMutation };
}

/**
 * Whether a mutation written in this query may stand where GitHub runs it, though it is read here as
 * standing inside something else. GitHub may divide the text otherwise, and what a shell puts in may
 * end the braces or the string around it. `outerShell` is whether a shell around this one may fill in
 * a `$` or a backtick that is text here.
 */
function mayHideAMutation(value, outerShell) {
  const written = asWritten(value);
  if (!written.includes('mutation')) return false;
  const tokens = written.match(GRAPHQL_TOKEN) ?? [];
  if (isExpanded(value) || (outerShell && /[$`]/.test(written))) {
    return (
      operationsAndFields(graphqlTokens(value)).namesMutation ||
      tokens.some((token) => mayEndElsewhere(token) || (/^["#]/.test(token) && token.includes('mutation')))
    );
  }
  const edits = [
    ...MUTATIONS_OF_A_PULL_REQUEST,
    ...MUTATIONS_OF_AN_ISSUE_OR_PULL_REQUEST,
    ...MUTATIONS_OF_A_PROJECT_ITEM,
  ];
  return tokens.some(mayEndElsewhere) && edits.some((name) => written.includes(name));
}

/** Rule on the GraphQL a request sends, given its fields. Only what is written on the line is known. */
function graphqlObjection({ fields, input, unresolved, outerShell }) {
  if (input) return couldNotCheckRequest('its GraphQL query is in a file or on standard input');
  const queries = fields.filter(({ name }) => name === 'query');
  if (!queries.length) return couldNotCheckRequest('its GraphQL query is not on the command line');
  if (queries.some(({ fromFile }) => fromFile)) {
    return couldNotCheckRequest('its GraphQL query is in a file or on standard input');
  }

  const documents = queries.map(({ value }) => graphqlTokens(value));
  const tokens = documents.flat();
  const operations = documents.map(operationsAndFields);
  const names = new Set(operations.flatMap(({ fields: selected }) => selected));
  const mutates = operations.some((operation) => operation.mutates);
  const some = (mutations) => mutates && [...mutations].some((name) => names.has(name));
  if (some(MUTATIONS_OF_A_PULL_REQUEST)) return API_EDIT;
  const mayNameAPullRequest = some(MUTATIONS_OF_AN_ISSUE_OR_PULL_REQUEST);
  const variables = fields.filter(({ name }) => name !== 'query');
  const ids = [
    ...tokens.filter((token) => token.startsWith('"')).map((token) => token.replace(/^"+\s*|\s*"+$/g, '')),
    ...variables.map(({ value }) => value),
  ];
  if (mayNameAPullRequest && ids.some((id) => PULL_REQUEST_ID.test(id))) return API_EDIT;

  if (queries.some(({ value }) => mayHideAMutation(value, outerShell))) {
    return couldNotCheckRequest('its GraphQL query may be read in more than one way, so write it out more simply');
  }
  const [begins] = tokens;
  const mayMutate = ({ value }) => (mutates ? isExpanded(value) : expandsBetweenOperations(value));
  if (queries.some(mayMutate) || (!mutates && !QUERY_BEGINNINGS.has(begins))) {
    return couldNotCheckRequest('the shell works out some of its GraphQL query, so write the query out');
  }
  if (!mutates) return null;
  if (unresolved) return couldNotCheckRequest(unresolved);
  if (some(MUTATIONS_OF_A_PROJECT_ITEM)) {
    return couldNotCheckRequest('a project item may be an issue or a pull request');
  }
  const idsAreWritten =
    ids.some((id) => ISSUE_ID.test(id)) &&
    !ids.some((id) => id.includes('\\u')) &&
    !variables.some(({ value, fromFile }) => fromFile || isExpanded(value));
  return mayNameAPullRequest && !idsAreWritten
    ? couldNotCheckRequest('no issue id or pull request id is written in it')
    : null;
}

/**
 * The path an endpoint names, as the API reads it, or null. gh takes a path with or without its
 * leading slash, or a whole URL. `api` and `api/v3` begin a path on GitHub Enterprise Server.
 */
function endpointPath(endpoint) {
  try {
    const { pathname } = new URL(
      endpoint.includes('://') ? endpoint : `https://api.github.com/${endpoint.replace(/^\//, '')}`,
    );
    return posix.normalize(decodeURIComponent(pathname)).replace(/^\/(?:api\/(?:v3\/)?)?|\/$/g, '');
  } catch {
    return null;
  }
}

/** Rule on a write to a REST path. */
function restWriteObjection(path, request, session) {
  const segments = path.split('/');
  const names = segments.map((segment) => segment.toLowerCase());
  const projectItems = names.indexOf('projectsv2') + 2;
  if (projectItems > 1 && names[projectItems] === 'items' && request.method !== 'PATCH') {
    const type = request.fields.find(({ name }) => name === 'type')?.value.toLowerCase();
    if (type === 'pullrequest') return API_EDIT;
    if (type !== 'issue') return couldNotCheckRequest('a project item may be an issue or a pull request');
  }

  const repositoryEnds = { repos: 3, repositories: 2 }[names[0]];
  const [collection, number, part] = names.slice(repositoryEnds);
  if (!repositoryEnds || !number) return null;
  if (collection === 'pulls' && (!part || part === 'requested_reviewers')) return API_EDIT;
  if (collection !== 'issues' || (part && part !== 'labels' && part !== 'assignees')) return null;

  // GitHub numbers issues and pull requests together, and serves both under `issues`.
  if (request.unresolved) return couldNotCheckRequest(request.unresolved);
  if (!/^\d+$/.test(number)) return couldNotCheckRequest('it names an issue by something other than a number');
  if (session.unknown) return couldNotCheckRequest(session.unknown);
  // A variable set for this command alone is `unknown` above. Another command may export one.
  if (session.mentionsHost && !session.isOnlyCommand()) {
    return couldNotCheckRequest('GH_HOST may send it to another host');
  }
  const { hostname } = request;
  if (hostname && hostname !== 'github.com') return couldNotCheckRequest('it is not sent to github.com');
  const repository = segments.slice(0, repositoryEnds).join('/');
  // gh fills a placeholder in from the checkout the request runs in, or from GH_REPO.
  const filledIn = /[{:]/.test(repository);
  if (filledIn && (session.repositorySelected || !session.isOnlyCommand())) {
    return couldNotCheckRequest('it could not tell which repository gh fills in, so write the repository out');
  }
  const issue = `${repository}/issues/${number}`;
  return lookUp(
    `gh api ${issue}`,
    () => {
      const what = 'whether this `gh api` request edits a pull request';
      const found = askGh('gh api', ['api', issue], { cwd: filledIn ? session.cwd : undefined, what });
      if (found === undefined) return null;
      if (typeof found?.number !== 'number') {
        return couldNotCheckRequest('`gh api` did not say whether the number is a pull request');
      }
      return found.pull_request ? API_EDIT : null;
    },
    'there is time to look up one issue only, so run one request at a time',
    'whether this `gh api` request edits a pull request',
  );
}

/**
 * Rule on a `gh api` request, given the words after `gh`. AGENTS.md reserves editing a pull request
 * by any route but `gh pr edit`, in any repository. A request that only reads is never looked up.
 */
function apiObjection(given, session) {
  let words = withoutRedirections(given);
  // The reading that divides expansions runs a substitution's own words into the request's. What
  // comes before the substitution is certain, and the other reading rules on the whole.
  if (!session.wholeExpansions) {
    const divided = words.findIndex((word) => /\$\(|`/.test(word));
    if (divided !== -1) words = words.slice(0, divided + 1);
    words = words.map((word) => word.replace(/\)+$/, ''));
  }

  const operands = [];
  const fields = [];
  let method = null;
  let hostname = null;
  let input = false;
  let sendsFields = false;
  let overridden = false;
  let unresolved = words.some(maySplit) ? WRITE_IT_OUT : null;
  let optionsUnknown = false;
  let endsInAnOption = false;
  walkArguments(
    words,
    'gh api',
    (option, _word, given) => {
      const value = given ?? '';
      const { long, short } = VALUE_OPTIONS['gh api'];
      endsInAnOption ||= given === undefined && (long.has(option) || short.has(option.slice(1)));
      if (option === '-X' || option === '--method') method = value;
      else if (option === '--hostname') hostname = value.toLowerCase();
      else if (option === '--input') input = value !== '';
      else if (option === '-H' || option === '--header') {
        overridden ||= /^\s*x-http-method(?:-override)?\s*:/i.test(value);
      } else if (['-f', '--raw-field', '-F', '--field'].includes(option)) {
        sendsFields = true;
        const [name] = value.split('=');
        const text = value.slice(name.length + 1);
        fields.push({
          name: asWritten(name),
          value: text,
          fromFile: text.startsWith('@') && (option === '-F' || option === '--field'),
        });
      } else if (isExpandedByAnyShell(option)) optionsUnknown = true;
    },
    (operand) => operands.push(operand),
  );
  operands.splice(operands.indexOf('api'), 1);

  // gh takes one endpoint, so an expansion beside it can only be an option, quoted or not.
  if (optionsUnknown || (operands.length > 1 && operands.some(isExpandedByAnyShell))) {
    return couldNotCheckRequest(WRITE_IT_OUT);
  }
  method = method === null ? (sendsFields || input ? 'POST' : 'GET') : method.toUpperCase();
  if (['', 'GET', 'HEAD'].includes(method) && !overridden) {
    // A word this hook has not read makes a write of a read only where it may be an option.
    if (words.some(mayBeOptions)) return couldNotCheckRequest(WRITE_IT_OUT);
    if (session.appendsWords && (operands.length || endsInAnOption)) {
      return couldNotCheckRequest(session.appendsWords);
    }
    return null;
  }
  unresolved ??= session.addsWords ?? session.appendsWords;
  if (!operands.length) return couldNotCheckRequest('it writes, and names no endpoint');

  for (const endpoint of operands) {
    const path = endpointPath(asWritten(endpoint));
    if (path?.toLowerCase() === 'graphql') {
      const objection = graphqlObjection({ fields, input, unresolved, outerShell: Boolean(session.addsWords) });
      if (objection) return objection;
      continue;
    }
    if (isExpanded(endpoint) || /\{branch\}|:branch\b/.test(endpoint) || path === null) {
      couldNotCheckRequest('its endpoint is not written out');
      continue;
    }
    const url = endpoint.includes('://') ? new URL(asWritten(endpoint)).hostname : null;
    const request = {
      method,
      fields,
      unresolved,
      hostname: url === 'api.github.com' ? null : (url ?? hostname),
    };
    if (isExpanded(method)) couldNotCheckRequest('its method is not written out');
    else {
      const objection = restWriteObjection(path, request, session);
      if (objection) return objection;
    }
    if (unresolved) couldNotCheckRequest(unresolved);
  }
  return null;
}

const SHELLS = new Set(['sh', 'bash', 'zsh', 'dash', 'ksh']);

const ASSIGNMENT = /^[A-Za-z_][A-Za-z0-9_]*\+?=/;

// A shell keyword is a word, not an operator, so `commandsIn` leaves it as the first word of the
// command bash goes on to run and puts the program in the word after it. `{ git push --force; }`
// is one command whose words are `{`, `git`, `push`, `--force`, and a rule reading word one reads
// the brace. So the words below are stepped over to reach the program, the same way an
// environment assignment already is.
//
// Stepping over a word can only surface a program this gate was not reading, so it adds refusals
// and takes none away. The cost is the other direction: a word stepped over where bash reads no
// command is a refusal bash would not have earned, which is why the list is bash's reserved words
// rather than a guess, and why each entry was run under bash with `git` shadowed by a marker
// before it was added.

/**
 * Bash's reserved words a command may follow directly. Absent, and why: `esac`, `fi`, `done` and
 * `}` end a construct, so a command after one needs an operator first and is already word one;
 * `for` and `select` are followed by a name rather than a command, and `for x in git push --force`
 * is a word list bash runs no git from; `[[` opens a conditional bash runs no command inside. Each
 * of those was measured rather than reasoned about, and the pull request reports what bash ran.
 *
 * `time` is absent for a different reason: it is also the name of a program, so it sits in
 * `PREFIX_PROGRAMS` below, which reaches every spelling this list would — `time -p`, `time --` and
 * `time { … }` alike — and also `/usr/bin/time`, which this list cannot, because it matches a whole
 * word where the prefix list matches a basename. Holding it in both left one of them dead.
 */
const KEYWORDS_A_COMMAND_MAY_FOLLOW = new Set([
  '!',
  '{',
  'coproc',
  'do',
  'elif',
  'else',
  'function',
  'if',
  'in',
  'then',
  'until',
  'while',
]);

/**
 * A redirection where bash reads a command's words. Bash reads one before the program as freely as
 * after it, so `>out git push --force` runs git and the program sits after the redirection. The
 * descriptor is a number or, in bash, a name in braces; the target is in this word or the next one,
 * which is what says how many words to step over.
 *
 * The operators are ordered longest first. A two-character one read as its first character would
 * take `>| out` for a redirection whose target is already in this word and stop before `out`.
 *
 * `<<` and `<<-` are absent because only their length could matter here and neither can reach it:
 * the lexer above never leaves a bare `<<` or `<<-` token, since it reads the delimiter into the
 * same word and refuses a here-document that names none. A `<<EOF` word is matched by `<` and
 * stepped over as a word carrying its own target, which is what it is.
 */
const REDIRECTION = /^(\{[A-Za-z_][A-Za-z0-9_]*\}|\d*)(<<<|<&|>&|<>|>>|>\||<|>)/;

/**
 * Step over the words bash's grammar puts between the start of a command and the program it runs:
 * assignments, reserved words, redirections, and the `case` pattern or `NAME()` header that
 * introduces a body. Returns the words from the program on, which may be none.
 *
 * Everything here is bash's grammar. A program that runs another program named in its arguments is
 * not — `env`, `nohup` and the rest are handled where the program is read, because each has its
 * own option grammar and none of them is the shell's.
 */
function programWords(given) {
  let words = given;
  for (;;) {
    let start = 0;
    while (start < words.length && ASSIGNMENT.test(words[start])) start++;
    words = words.slice(start);
    if (!words.length) return words;
    const first = words[0];

    if (KEYWORDS_A_COMMAND_MAY_FOLLOW.has(first)) {
      words = words.slice(1);
      // `coproc NAME compound` and `function NAME compound` name the thing before its body, so
      // the body's first command is a word further on. Bash reads a NAME only before a compound
      // command: in `coproc c git push --force` the `c` is the program, and bash runs `c`.
      if ((first === 'coproc' || first === 'function') && words[1] === '{') words = words.slice(1);
      continue;
    }
    // `case WORD in` is a header that runs nothing, and a pattern ends at the `)` that introduces
    // its body — on the same line as the body's first command, because `)` is no operator here.
    // The scan runs to the first word ending in `)` rather than testing one word, because the
    // pattern may be several words and may itself hold a `)`.
    if (first === 'case') {
      const pattern = words.findIndex((word, at) => at > 0 && word.endsWith(')'));
      if (pattern === -1) return [];
      words = words.slice(pattern + 1);
      continue;
    }
    // A word ending in `)` where a command may begin is a later `case` branch's pattern, or the
    // `NAME()` header of a function definition. Only the first word is tested: a scan further
    // along would step over `git push --force '--x)'` and reach nothing.
    if (first.endsWith(')')) {
      words = words.slice(1);
      continue;
    }
    // The same pattern with the `)` set off by a blank, which lexes as its own word. Only the
    // second word is read, so a `)` further along a command is not a pattern: `echo ')' hello`,
    // `grep ')'` and `sed 's/x/)/'` are all left alone. The cost is `echo ')' git push --force`,
    // where the second word lexes to exactly `)` once its quoting is removed and this steps over
    // both — a refusal of text bash runs `echo` for, and the only one this rule costs.
    if (words[1] === ')') {
      words = words.slice(2);
      continue;
    }
    // A redirection, which may be written before the program as freely as after it. Written
    // `>out` the target is in this word; written `> out` it is the next one.
    const redirection = REDIRECTION.exec(first);
    if (redirection) {
      words = words.slice(redirection[0].length === first.length ? 2 : 1);
      continue;
    }
    return words;
  }
}

/**
 * Programs that run a command named in their arguments. Stepping over one is not enough, because
 * each has its own options and some take an operand before the command — `timeout 5 git …`,
 * `nice -n 10 git …`, `env -u FOO git …`. Rather than carry an option grammar per program, every
 * word after the prefix is read as a possible start of a command.
 *
 * That reads more words than bash runs, which can only add a refusal: it objects only where the
 * words from one of them on spell a reserved command, so `nohup echo git status` and
 * `command -v git` are untouched while `nohup git push --force` is refused. What it costs is a
 * command whose arguments spell a reserved git command that bash passes to something else, as
 * `nohup echo git push --force` does.
 *
 * `env` was the one name here before this list, and stepping over it was defeated by its own
 * options. These are programs rather than shell grammar, so which of them exists is a fact about
 * the host: a name absent from the host runs nothing, and the pull request records which were
 * watched running git here and which bash reported absent.
 *
 * **This is an enumeration, so a prefix program not named here is fail-open**: the gate reads its
 * first word, finds a name it does not know, and steps aside while bash goes on to run the git
 * command in its arguments. Nothing in the rule closes the family — the names close themselves.
 * A name that belongs here is added here, and no host's list of such programs is knowable from
 * this file.
 */
const PREFIX_PROGRAMS = new Set([
  'chrt',
  'command',
  'doas',
  'env',
  'exec',
  'flock',
  'ionice',
  'nice',
  'nohup',
  'setsid',
  'stdbuf',
  'sudo',
  'taskset',
  'time',
  'timeout',
  'unbuffer',
  'xargs',
]);

/**
 * The programs on `PREFIX_PROGRAMS` that may give a command another directory, environment, user or
 * argument, so that what it does cannot be read from the session and the words written here.
 */
const PREFIX_THAT_CHANGES_THE_COMMAND = new Set(['doas', 'env', 'sudo', 'xargs']);

/**
 * Options of programs on `PREFIX_PROGRAMS` that carry a **whole command inside one word**. The
 * prefix scan reads every word after the prefix looking for a program, so a command written inside
 * one of those words is a word that is no program and the scan reaches nothing. `env -S` splits the
 * word itself; `flock -c` and `sudo -s` / `-i` hand it to a shell, which is what `sudo`'s manual
 * says of both its flags: if a command is specified, it is passed to the shell for execution via
 * the shell's `-c` option.
 *
 * `letter` matches the short option, allowing for the flags it may sit behind in a cluster; `name`
 * is the long one without its dashes. A program with more than one such option is read once per
 * option, because the options are independent.
 */
const COMMANDS_CARRIED_IN_A_WORD = new Map([
  ['env', [{ letter: /^-[A-Za-z0-9]*S/, name: 'split-string' }]],
  ['flock', [{ letter: /^-[A-Za-z0-9]*c/, name: 'command' }]],
  ['sudo', [
    { letter: /^-[A-Za-z0-9]*s/, name: 'shell' },
    { letter: /^-[A-Za-z0-9]*i/, name: 'login' },
  ]],
]);

/**
 * Every text that option can carry, in the order the words give them.
 *
 * The text may be written in the option's own word — `-S…` and `--split-string=…` — and it may be
 * a word after it: `-S …` and `--split-string …` put it in the next one, and `sudo`'s flags take no
 * argument at all, so the command is an operand and which operand depends on the options between
 * the flag and it. **So every word after the option is read, and every match is read rather than
 * the first.** That reads more words than any of these programs runs, which can only add a
 * refusal — it objects only where the words from one of them on spell a reserved command — and it
 * buys the one thing this host cannot check: nothing here has to know where a program stops
 * parsing options, or which of two `-c` words it would take. `env` takes the first `-S`, which is
 * measured; what `flock` takes is not, and the pull request says which is which.
 *
 * **A long option is matched by any non-empty prefix of its name**, because these programs parse
 * with `getopt_long`, which resolves an unambiguous abbreviation to the option it abbreviates. So
 * `--s=` is `env`'s `--split-string=`, `split-string` being its only long option beginning with
 * `s`, and `--com=` is `flock`'s `--command=`. Which abbreviations are *unambiguous* is the
 * program's own question and is not asked here: a prefix the program would reject as ambiguous is
 * read as this option anyway, which can only add a refusal, and only to text that spells a
 * reserved git command. So can a cluster whose earlier letter takes a value — `-uS` unsets a
 * variable named `S` — for the same reason.
 *
 * The name must be non-empty, because every name begins with the empty string: match a bare `--`
 * and a real option further along goes unread, which is a narrowing rather than a widening.
 */
function commandsCarriedInAWord(words, option) {
  const texts = [];
  for (let at = 1; at < words.length; at++) {
    const word = words[at];
    let inTheWord;
    if (word.startsWith('--')) {
      const equals = word.indexOf('=');
      const written = equals === -1 ? word.slice(2) : word.slice(2, equals);
      if (written.length && option.name.startsWith(written)) {
        inTheWord = equals === -1 ? '' : word.slice(equals + 1);
      }
    }
    if (inTheWord === undefined) {
      const short = option.letter.exec(word);
      if (short) inTheWord = word.slice(short[0].length);
    }
    if (inTheWord === undefined) continue;
    if (inTheWord !== '') texts.push(inTheWord);
    texts.push(...words.slice(at + 1));
  }
  return texts;
}

const XARGS_LONG_OPTIONS_TAKING_A_VALUE = [
  'arg-file', 'delimiter', 'max-args', 'max-chars', 'max-procs', 'process-slot-var',
];

/**
 * How this `xargs` gives its command the words it reads: at the end, or in place of a string that
 * `-I`, `-i` or `--replace` names. The later of those and a limit on words, `-n` or `-L`, wins. An
 * option not known here leaves the answer that they go at the end, which allows less.
 */
function xargsPlacement(words) {
  let replaced = null;
  let appends = true;
  for (let i = 1; i < words.length && /^-./.test(words[i]) && words[i] !== '--'; i++) {
    const word = words[i];
    if (word.startsWith('--')) {
      const name = longName(word).slice(2);
      const value = word.slice(name.length + 3);
      if ('replace'.startsWith(name)) {
        replaced = value || '{}';
        appends = false;
      } else if (/^max-[al]/.test(name)) appends = true;
      if (!word.includes('=') && XARGS_LONG_OPTIONS_TAKING_A_VALUE.some((long) => long.startsWith(name))) i++;
      continue;
    }
    const [, letter, rest] = /^-[0-9oprtx]*(.?)([^]*)$/.exec(word);
    const takesTheNextWord = 'adEILnPsJRS'.includes(letter) && letter !== '' && rest === '';
    if (letter === 'I' || letter === 'i') {
      replaced = rest || (letter === 'I' ? (words[i + 1] ?? null) : '{}');
      appends = false;
    } else if ('nLlJ'.includes(letter) && letter !== '') appends = true;
    if (takesTheNextWord) i++;
  }
  return { replaced, appends: appends || !replaced || isExpanded(replaced) };
}

/** These words with each `replaced`, however it was quoted, as what the lexer makes of `"$X"`. */
function withUnknownFor(replaced, words) {
  const spelled = asWritten(replaced).split('').map((ch) => {
    const either = SHELL_CHARACTERS.includes(ch) ? ch + literal(ch) : ch;
    return `[${either.replace(/[\]\\^-]/g, '\\$&')}]`;
  });
  return words.map((word) => word.replace(new RegExp(spelled.join(''), 'g'), `${QUOTED_VARIABLE}X`));
}

/** This word quoted, so that shell text holding it gives the word back. */
const quoted = (word) => `'${asWritten(word).replaceAll("'", "'\\''")}'`;

/**
 * Inspect shell text under every reading of it, and return the first reason to refuse, or null. No
 * one reading reaches every command, and a reading can only add a refusal.
 *
 * Bash and zsh read `&>` as one redirection, and dash reads it as `&` and then `>`. The lexer reads
 * it as dash does, so the text is also read with each one written as a plain `>`.
 *
 * `session` is what the text runs in, which a pull request edit is ruled on by: the session's
 * directory as `cwd`, `unknown` as the reason an edit here could not be checked, `repositorySelected` when
 * GH_REPO is set, and `mentionsHost` when GH_HOST is written anywhere in the command. `addsWords` is
 * the reason the words here may not be the ones a command gets, `appendsWords` the reason it may get
 * more after them, and `isOnlyCommand` whether nothing else runs beside it. `wholeExpansions` is the
 * reading.
 */
function objectionToText(text, depth, cwd, outer) {
  const bashReading = text.replaceAll('&>', '>');
  const session = {
    ...outer,
    isOnlyCommand: () => outer.isOnlyCommand() && commandsIn(bashReading, true).length === 1,
  };
  for (const wholeExpansions of [true, false]) {
    session.wholeExpansions = wholeExpansions;
    for (const reading of new Set([text, bashReading])) {
      const commands = commandsIn(reading, wholeExpansions);
      for (const words of commands) {
        const objection = objectionTo(words, depth, commands.length === 1 ? cwd : null, session);
        if (objection) return objection;
      }
    }
  }
  return null;
}

/** Inspect one command. Returns the reason to refuse, or null. */
function objectionTo(given, depth, cwd, outer) {
  // A command may carry environment assignments and shell keywords before the program it runs:
  // `GIT_AUTHOR_DATE=… git commit …` and `{ git push --force; }` both run git, and neither has it
  // as word one.
  const words = programWords(given);
  if (!words.length) return null;

  const session = { ...outer };
  for (const word of given.slice(0, given.length - words.length)) {
    if (!ASSIGNMENT.test(word)) continue;
    if (/^GH_REPO\+?=/.test(word)) session.repositorySelected = true;
    else session.unknown ??= 'a variable set for it may change the checkout or the repository it uses';
  }

  // Read the words the program receives as well as the words as written. The first reading reaches
  // an option or a subcommand behind a redirection. The second is kept because the reading that
  // divides expansions takes the `>` in `${x:-a > b}` for a redirection, where it is text.
  const received = withoutRedirections(given);
  if (received.length < given.length) {
    const objection = objectionTo(received, depth, cwd, outer);
    if (objection) return objection;
  }

  const program = basename(words[0]);
  if (PREFIX_THAT_CHANGES_THE_COMMAND.has(program)) {
    session.unknown ??= `${program} may change where the edit runs, or what it is given`;
  }
  const placement = program === 'xargs' ? xargsPlacement(words) : null;
  if (placement?.appends) session.appendsWords = 'xargs gives it words this hook cannot read';
  // Text carried in a word is not fully known when the shell around it expands part of that word.
  const carried = (text) =>
    mayBecomeOtherWords(text) || text.includes(QUOTED_VARIABLE)
      ? {
          ...session,
          unknown: session.unknown ?? 'the shell works out some of its words, so write each one out',
          addsWords: WRITE_IT_OUT,
        }
      : session;

  // A shell asked to run a command string is that command string; look inside it once.
  if (SHELLS.has(program) && depth < 2) {
    // -c may be written in a cluster, as `bash -lc "…"`.
    const flag = words.findIndex((word) => word === '-c' || (isCluster(word) && word.includes('c')));
    const script = flag === -1 ? undefined : words[flag + 1];
    if (script !== undefined) {
      // Words added after the script are the shell's own parameters, which the script must name.
      const within = { ...carried(script), appendsWords: null };
      return objectionToText(asWritten(script), depth + 1, undefined, within);
    }
    return null;
  }

  // `eval` joins its arguments with a blank and runs the result as shell text, so no one word is
  // the command it runs and the text is re-read the way a shell's `-c` argument is.
  if (program === 'eval' && depth < 2) {
    const text = words.slice(1).join(' ');
    return objectionToText(asWritten(text), depth + 1, undefined, carried(text));
  }

  // `env -S`, `flock -c` and `sudo -s` / `-i` carry the whole command inside one word, so the scan
  // below reads a word that is no program. Each such word's text is re-read instead, the way a
  // shell's `-c` argument and `eval`'s joined arguments already are. The depth is passed on
  // unchanged for the reason the prefix scan below passes it on: none of the three is a shell, and
  // `env -S'bash -c "…"'` has to reach the script. There is no early return, because all three are
  // also ordinary prefixes and `env -u FOO git push --force` is reached by the scan.
  for (const option of COMMANDS_CARRIED_IN_A_WORD.get(program) ?? []) {
    for (const text of commandsCarriedInAWord(words, option)) {
      const objection = objectionToText(asWritten(text), depth, undefined, carried(text));
      if (objection) return objection;
    }
  }
  // `env` splits the word and runs the words after it as more arguments of the same command.
  if (program === 'env') {
    for (const [at, word] of words.entries()) {
      const [, attached] = /^(?:-[A-Za-z0-9]*?S|--s[a-z-]*(?:=|$))([^]*)$/.exec(word) ?? [];
      if (attached === undefined) continue;
      const [text = '', ...rest] = attached ? [attached, ...words.slice(at + 1)] : words.slice(at + 1);
      if (!rest.length) continue;
      const whole = [asWritten(text), ...rest.map(quoted)].join(' ');
      const objection = objectionToText(whole, depth, undefined, carried([text, ...rest].join(' ')));
      if (objection) return objection;
    }
  }
  // The shell that `sudo -s` or `-i` runs expands a `$` this one left as text.
  if (
    program === 'sudo' &&
    COMMANDS_CARRIED_IN_A_WORD.get(program).some((option) => commandsCarriedInAWord(words, option).length) &&
    words.some((word) => /[$`]/.test(asWritten(word)))
  ) {
    session.addsWords = WRITE_IT_OUT;
  }

  // A program that runs a command named in its arguments. Every word after it is read as a
  // possible command, and each read is of a strictly shorter list, so a chain of prefixes ends.
  // The depth is passed on unchanged, because a prefix is not a shell and must not spend the
  // budget for looking inside one: `sudo bash -c '…'` has to reach the script.
  if (PREFIX_PROGRAMS.has(program)) {
    const readings = [words];
    if (placement?.replaced) readings.push(withUnknownFor(placement.replaced, words));
    for (const reading of readings) {
      for (let at = 1; at < reading.length; at++) {
        const objection = objectionTo(reading.slice(at), depth, undefined, session);
        if (objection) return objection;
      }
    }
    return null;
  }

  if (program === 'gh' || program === 'gh.exe') {
    const command = ghCommand(words.slice(1));
    if (/^gh api(?: |$)/.test(command)) return apiObjection(words.slice(1), session);
    const rule = RESERVED[command];
    if (!rule) return null;
    if (command === 'gh pr edit') return pullRequestEditObjection(words.slice(1), session);

    let objection = null;
    walkArguments(
      words.slice(1),
      command,
      (option) => {
        objection ??= rule(option);
      },
      () => {},
    );
    return objection;
  }

  if (program !== 'git' && program !== 'git.exe') return null;

  // Step over git's own options to reach the subcommand, and read the config it sets on the way.
  let i = 1;
  let subcommand = null;
  let literalCwd = given[0] === words[0] ? cwd : null;
  for (; i < words.length; i++) {
    const word = words[i];
    if (!word.startsWith('-')) {
      subcommand = word;
      i++;
      break;
    }
    literalCwd = null;
    if (word === '-c' || word === '--config-env') {
      const setting = words[i + 1] ?? '';
      if (/^core\.hooksPath\s*=/i.test(setting)) return 'turning the repository hooks off (core.hooksPath)';
      i++;
      continue;
    }
    // git documents --config-env=<name>=<envvar>, so the setting is inside this one word.
    if (word.startsWith('--config-env=')) {
      if (/^core\.hooksPath\s*=/i.test(word.slice('--config-env='.length))) {
        return 'turning the repository hooks off (core.hooksPath)';
      }
      continue;
    }
    if (/^--git-dir=|^--work-tree=|^--namespace=|^--exec-path=/.test(word)) continue;
    if (GIT_GLOBALS_TAKING_A_VALUE.has(word)) i++;
  }

  if (subcommand === null) return null;
  if (subcommand === 'config') return configObjection(words.slice(i));
  const rule = RESERVED[subcommand];
  if (!rule) return null;

  let objection = null;
  const operands = [];
  walkArguments(
    words.slice(i),
    subcommand,
    (option) => {
      objection ??= rule(option);
    },
    (operand) => {
      operands.push(operand);
      if (subcommand === 'push') objection ??= PUSH_RESERVED_OPERAND(operand);
    },
  );
  // `update-ref <ref> <new> [<old>]` deletes the ref where the new value is the null object id. A
  // null old value only asserts that the ref does not exist yet.
  if (subcommand === 'update-ref' && /^0{40,}$/.test(operands[1])) {
    objection ??= 'deleting a ref (update-ref to the null object id)';
  }
  if (!objection && subcommand === 'push' && literalCwd) {
    objection = literalDefaultPush(words.slice(i), literalCwd);
  }
  return objection;
}

function main() {
  let payload;
  try {
    payload = JSON.parse(readFileSync(0, 'utf8'));
  } catch {
    refuse('This hook could not read what it was asked to rule on, so it refused.');
  }

  if (payload.tool_name !== 'Bash') stepAside();

  const command = payload?.tool_input?.command;
  if (typeof command !== 'string') {
    refuse('This hook could not find the command to rule on, so it refused.');
  }

  let objection;
  try {
    objection = objectionToText(command, 0, payload.cwd, {
      cwd: payload.cwd,
      unknown: typeof payload.cwd === 'string' ? null : 'the session gave no directory',
      repositorySelected: false,
      mentionsHost: /\bGH_HOST\b/.test(command),
      addsWords: null,
      appendsWords: null,
      isOnlyCommand: () => true,
    });
  } catch (error) {
    if (!(error instanceof Unreadable)) throw error;
    refuse(`This hook could not read the command (${error.message}), so it refused.`);
  }
  if (objection) {
    refuse(
      `AGENTS.md reserves this to the owner: ${objection}. Ask, rather than working around it.`,
    );
  }

  if (uncheckable) refuse(`This hook could not check ${uncheckable}.`);

  stepAside();
}

try {
  main();
} catch (error) {
  refuse(`This hook failed (${error?.message ?? error}), so it refused rather than let the command run.`);
}
