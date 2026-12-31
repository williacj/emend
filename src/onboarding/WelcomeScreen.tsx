// ABOUTME: J8 Screen 1 — "a door, not a wizard" (ux-design.md J8). Folder open action, the Recent
// ABOUTME: list, and the Writing partners panel. The GitHub row stays in its deferred stub state
// ABOUTME: (D12) — first mention here, first *demand* only at J5; Clone-from-GitHub is out of scope.
import { RecentProjects } from "./RecentProjects";
import type { ProviderStatuses } from "./types";
import { WritingPartnersPanel, WritingPartnersPanelView } from "./WritingPartnersPanel";

export function WelcomeScreen({
  onOpenFolder,
  onOpenRecent,
  onClaimStatusRegion,
  providerStatuses,
  platform = "win",
  now = Date.now,
}: {
  onOpenFolder: () => void;
  onOpenRecent?: (root: string) => void;
  onClaimStatusRegion?: () => void;
  /** When supplied, reuse the app shell's live provider probe instead of starting a second one. */
  providerStatuses?: ProviderStatuses;
  platform?: "win" | "mac";
  /** The clock the Recent list's `Today` and `Yesterday` are read against. */
  now?: () => number;
}) {
  return (
    <div className="welcome-screen" data-platform={platform}>
      <h1>Welcome to Emend</h1>
      <button type="button" className="welcome-screen__open-folder" onClick={onOpenFolder}>
        Open a folder…
      </button>
      <div className="welcome-screen__content">
        <RecentProjects onOpen={onOpenRecent} now={now} />
        {providerStatuses === undefined ? (
          <WritingPartnersPanel />
        ) : (
          <WritingPartnersPanelView
            entries={providerStatuses}
            onClaimStatusRegion={onClaimStatusRegion}
          />
        )}
        <section aria-label="GitHub" className="welcome-screen__github">
          <p>GitHub: not connected — needed only when you share or review.</p>
          <button type="button" disabled aria-disabled="true" title="Coming soon">
            Connect now
          </button>
        </section>
      </div>
    </div>
  );
}
