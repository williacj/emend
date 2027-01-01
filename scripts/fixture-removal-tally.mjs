// ABOUTME: Sums up the teardowns of the fixture removal repro (#443), keeping removals that passed
// ABOUTME: their time limit apart from teardowns that failed some other way.

/** How `cleanup` words a failure at its removal step, and that step's failure at its limit. */
const AT_REMOVAL = "fixture cleanup failed at directory removal ";
const PAST_LIMIT = "directory removal did not settle within ";

/**
 * @param {(Error | null)[]} outcomes each round's `cleanup` rejection, or `null` where it resolved
 * @param {number} limitMs the removal limit the rounds ran under
 * @returns {{ line: string, failed: boolean }}
 */
export function tallyRemovals(outcomes, limitMs) {
  const failures = outcomes.filter(Boolean);
  const atRemoval = failures.filter((error) => error.message.startsWith(AT_REMOVAL));
  const pastLimit = atRemoval.filter((error) => error.cause.message.startsWith(PAST_LIMIT)).length;
  const otherwise = atRemoval.length - pastLimit;
  const before = failures.length - atRemoval.length;

  const parts = [
    `${pastLimit} of ${outcomes.length - before} removals failed their ${limitMs}ms limit`,
  ];
  if (otherwise > 0) {
    parts.push(`${otherwise} removal${otherwise === 1 ? "" : "s"} failed with another error`);
  }
  if (before > 0) parts.push(`${before} of ${outcomes.length} rounds failed before the removal began`);
  return { line: parts.join("; "), failed: failures.length > 0 };
}
