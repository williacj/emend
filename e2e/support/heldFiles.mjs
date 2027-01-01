// ABOUTME: Holds a tree's files open across its removal, so removing a name never waits for the disk
// ABOUTME: to finish writing that file: the wait moves to the close, which nothing waits for (#443).
import { open, readdir } from "node:fs/promises";
import path from "node:path";

/** A fixture holds a handful of files. This only keeps an outsized tree from using up descriptors. */
const MOST_HELD = 256;

// One close at a time across every tree: a close that is waiting for the disk occupies one of
// libuv's few threads, and the removals after it need the rest.
let releasing = Promise.resolve();

/** The regular files under `dir`. Links and pipes are left alone: opening one could hang. */
async function filesUnder(dir) {
  // Whatever cannot be read here is the removal's to fail on.
  const entries = await readdir(dir, { withFileTypes: true }).catch(() => []);
  const found = await Promise.all(
    entries.map((entry) => {
      const full = path.join(dir, entry.name);
      if (entry.isDirectory()) return filesUnder(full);
      return entry.isFile() ? [full] : [];
    }),
  );
  return found.flat();
}

/**
 * Opens the files under `root` and returns the function that lets them go. On ext4, an `unlink`
 * that drops the last reference to a file waits for any writeback of it already under way, and on a
 * busy disk that has outlasted the removal limit. With a handle held, `unlink` only drops the name.
 *
 * Linux only: that is where the wait was seen, and Windows refuses to remove a directory while a
 * file in it is open.
 *
 * @param {string} root
 * @returns {Promise<() => void>}
 */
export async function holdFiles(root) {
  if (process.platform !== "linux") return () => {};
  const files = (await filesUnder(root)).slice(0, MOST_HELD);
  // A file that cannot be opened is removed unheld.
  const handles = (await Promise.all(files.map((file) => open(file, "r").catch(() => null)))).filter(
    Boolean,
  );
  return () => {
    for (const handle of handles) {
      releasing = releasing.then(() => handle.close()).catch((error) => {
        console.warn(`fixture cleanup: could not close a removed file [root ${root}]: ${error.message}`);
      });
    }
  };
}
