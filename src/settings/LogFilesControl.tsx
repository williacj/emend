// ABOUTME: The `Show log files` button in General Settings (ux-design §2, Log files control), with
// ABOUTME: its sentence and the message for a log folder that is empty or cannot be shown.
import { useId, useRef, useState } from "react";
import { errorMessage } from "../backend";
import { showLogFolder, type LogFolderError } from "./logFolderIpc";

type Message = { kind: "none" } | { kind: "failed"; path: string; detail: string };

export function LogFilesControl() {
  const [message, setMessage] = useState<Message | null>(null);
  const pending = useRef(false);
  const sentenceId = useId();

  const show = async () => {
    if (pending.current) return;
    pending.current = true;
    setMessage(null);
    try {
      const outcome = await showLogFolder();
      if (outcome.kind === "no_log_files") setMessage({ kind: "none" });
    } catch (error) {
      setMessage({
        kind: "failed",
        path: (error as LogFolderError).path,
        detail: errorMessage(error) ?? "",
      });
    } finally {
      pending.current = false;
    }
  };

  return (
    <div className="log-files">
      <div className="settings-dialog__row">
        <button
          type="button"
          className="log-files__button"
          aria-describedby={sentenceId}
          onClick={(event) => {
            // macOS WebKit leaves a clicked button unfocused, and focus must stay on this one.
            event.currentTarget.focus();
            void show();
          }}
        >
          Show log files
        </button>
        <span id={sentenceId} className="settings-dialog__secondary log-files__sentence">
          Log files record what Emend has done on this computer, such as when an agent run started
          or failed. Check them before you send them to anyone.
        </span>
      </div>
      {/* Always mounted, so that what appears in it is announced. */}
      <div
        aria-live="polite"
        aria-atomic="true"
        className={`log-files__message${message?.kind === "failed" ? " log-files__message--failed" : ""}`}
        data-testid="log-files-message"
      >
        {message?.kind === "none" && "There are no log files yet."}
        {message?.kind === "failed" && (
          <>
            <span>Emend couldn’t show the log folder. You can try opening it yourself:</span>
            <span className="log-files__path">{message.path}</span>
            {message.detail && <span className="log-files__detail">{message.detail}</span>}
          </>
        )}
      </div>
    </div>
  );
}
