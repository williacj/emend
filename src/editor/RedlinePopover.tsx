// ABOUTME: The accept/reject popover (P2a-5, J1 Phase C wireframe `1e`) — shows a pending change's
// ABOUTME: author, kind, old→new text and any note, with Accept/Reject buttons that route through the
// ABOUTME: same single decision path as toolbar clicks and Cmd/Ctrl+Enter / Cmd/Ctrl+Backspace triage.
import type { CSSProperties, KeyboardEvent } from "react";
import type { ChangeKind } from "./trackedChanges";

/** The resolved text a popover renders — both sides of the change (either may be empty), its stored
 * author and optional note. Computed by the caller from the *current* document (so a user edit inside the
 * pending change shows through), not stored snapshot text. */
export interface RedlinePopoverChange {
  kind: ChangeKind;
  /** The removed / original side (a deletion's or substitution's `old`); empty for an insertion. */
  oldText: string;
  /** The added / replacement side (an insertion's or substitution's `new`); empty for a deletion. */
  newText: string;
  /** The stored record's author; absent where no record names one. */
  author?: string;
  /** Optional agent note from the delivery metadata. */
  note?: string;
}

export interface RedlinePopoverProps {
  change: RedlinePopoverChange;
  /** Absolute positioning next to the redline (from `EditorView.coordsAtPos`); omitted in tests. */
  style?: CSSProperties;
  onAccept: () => void;
  onReject: () => void;
  onClose: () => void;
}

/** The `author` every agent-made record carries — mirrors Rust `store::changes::AGENT_AUTHOR`. */
export const AGENT_AUTHOR = "agent";

export function RedlinePopover({ change, style, onAccept, onReject, onClose }: RedlinePopoverProps) {
  // Escape dismisses without deciding — the popover is a transient overlay, not a mode (J1: "no
  // mode required"), so it must never trap the reviewer.
  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === "Escape") {
      event.preventDefault();
      onClose();
    }
  };

  const byAgent = change.author === AGENT_AUTHOR;
  const author = byAgent ? "Agent" : (change.author ?? "no author recorded");
  const attribution = `${author} · ${change.kind}`;

  return (
    <div
      role="dialog"
      aria-label={`${attribution}: review change`}
      className="redline-popover"
      style={style}
      onKeyDown={handleKeyDown}
    >
      <h2 className="redline-popover__heading">
        {byAgent && <span aria-hidden="true">⬒ </span>}
        {attribution}
      </h2>
      <div className="redline-popover__diff">
        {change.oldText && (
          <span className="redline-popover__old" aria-label="Removed text">
            {change.oldText}
          </span>
        )}
        {change.oldText && change.newText && <span aria-hidden="true"> → </span>}
        {change.newText && (
          <span className="redline-popover__new" aria-label="Added text">
            {change.newText}
          </span>
        )}
      </div>
      {change.note?.trim() && <p className="redline-popover__note">why: "{change.note}"</p>}
      <div className="redline-popover__actions">
        <button type="button" className="redline-popover__accept" onClick={onAccept}>
          ✓ Accept
        </button>
        <button type="button" className="redline-popover__reject" onClick={onReject}>
          ✗ Reject
        </button>
      </div>
    </div>
  );
}
