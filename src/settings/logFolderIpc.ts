// ABOUTME: Thin IPC bridge to the backend's `commands::log_folder`, which shows Emend's log folder in
// ABOUTME: the computer's file manager. The call carries no argument, so it names no folder or file.
import { callBackend } from "../backend";

/** Mirrors Rust `commands::log_folder::LogFolderOutcome`. */
export interface LogFolderOutcome {
  kind: "shown" | "no_log_files";
}

/** Mirrors Rust `commands::log_folder::LogFolderError`, which `showLogFolder` rejects with. */
export interface LogFolderError {
  path: string;
  /** The failure's own text, empty where it has none. */
  message: string;
}

export async function showLogFolder(): Promise<LogFolderOutcome> {
  return callBackend<LogFolderOutcome>("show_log_folder", {});
}
