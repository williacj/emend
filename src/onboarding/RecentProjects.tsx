// ABOUTME: The welcome screen's Recent list (J8 Screen 1; `specs/welcome-recent.md`, mocks 23a–23c):
// ABOUTME: one button per project with its folder name, location and last-opened date.
import { useEffect, useState, type KeyboardEvent } from "react";
import { listRecentProjects, type RecentProject } from "../stores/project";

/** `null` while the list is being read and when it cannot be: only a list that was read may say
 * that nothing has been opened. */
function useRecentProjects(): RecentProject[] | null {
  const [recent, setRecent] = useState<RecentProject[] | null>(null);
  useEffect(() => {
    let cancelled = false;
    listRecentProjects().then(
      (projects) => {
        if (!cancelled) setRecent(projects);
      },
      // The backend logs why; `Open a folder…` needs nothing from this list (FR-X-5).
      () => {},
    );
    return () => {
      cancelled = true;
    };
  }, []);
  return recent;
}

function folderNames(root: string): { name: string; parent: string | undefined } {
  const segments = root.split(/[\\/]/).filter(Boolean);
  return { name: segments[segments.length - 1] ?? root, parent: segments[segments.length - 2] };
}

/** `Today`, `Yesterday`, then the month and day, with the year once it is not this one. Days are
 * the computer's local calendar days. */
function openedDate(openedAtMs: number, nowMs: number): string {
  const opened = new Date(openedAtMs);
  const now = new Date(nowMs);
  const day = opened.toDateString();
  if (day === now.toDateString()) return "Today";
  if (day === new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1).toDateString()) {
    return "Yesterday";
  }
  return new Intl.DateTimeFormat(undefined, {
    month: "short",
    day: "numeric",
    year: opened.getFullYear() === now.getFullYear() ? undefined : "numeric",
  }).format(opened);
}

function moveBetweenRows(event: KeyboardEvent<HTMLUListElement>) {
  const step = event.key === "ArrowDown" ? 1 : event.key === "ArrowUp" ? -1 : 0;
  if (step === 0) return;
  // The arrows belong to the list here, not to the welcome screen's scrolling.
  event.preventDefault();
  const rows = Array.from(event.currentTarget.querySelectorAll("button"));
  rows[rows.indexOf(event.target as HTMLButtonElement) + step]?.focus();
}

export function RecentProjects({
  onOpen,
  now,
}: {
  onOpen?: (root: string) => void;
  now: () => number;
}) {
  const recent = useRecentProjects();
  const rows = (recent ?? []).map((project) => ({ ...project, ...folderNames(project.root) }));
  const sharedName = (name: string) => rows.filter((row) => row.name === name).length > 1;
  const nowMs = now();

  return (
    <section aria-label="Recent projects" className="welcome-screen__recent">
      <h2>Recent</h2>
      {recent?.length === 0 && (
        <p className="welcome-screen__recent-empty">
          Projects you open appear here, newest first.
        </p>
      )}
      {rows.length > 0 && (
        <ul className="welcome-screen__recent-list" onKeyDown={moveBetweenRows}>
          {rows.map(({ root, location, openedAtMs, name, parent }) => (
            <li key={root}>
              <button type="button" onClick={() => onOpen?.(root)}>
                <span className="welcome-screen__recent-name">{name}</span>
                {parent !== undefined && sharedName(name) && (
                  <span className="welcome-screen__recent-parent">· {parent}</span>
                )}
                <span className="welcome-screen__recent-location">{location}</span>
                <span className="welcome-screen__recent-date">{openedDate(openedAtMs, nowMs)}</span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
