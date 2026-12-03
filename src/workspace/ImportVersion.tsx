import { useState } from "react";
import {
  confirmImport,
  message,
  pickImport,
  type ImportCandidate,
  type OpenedDocument,
} from "../api";

/**
 * Brings an LLM's revised file in as a new version of the open document (F4 spec D19 to D21). Choosing the file shows
 * what will happen, with Cancel as the default, and importing needs a second, different press. Rust holds the file, so
 * nothing here knows its path. `onImported` runs after Rust has written the new version.
 */
export default function ImportVersion({
  doc,
  relativePath,
  dirty,
  onImported,
}: {
  doc: OpenedDocument;
  relativePath: string;
  /** The tab has text that is not saved. */
  dirty: boolean;
  onImported: () => void;
}) {
  const [candidate, setCandidate] = useState<ImportCandidate | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);

  const pick = async () => {
    setError(null);
    setNote(null);
    try {
      const found = await pickImport(relativePath);
      if (!found) return setCandidate(null); // cancelled: nothing is pending
      if (found.same_as_active)
        return setNote(`${found.name} is the same as the current version. Nothing to import.`);
      setCandidate(found);
    } catch (e) {
      setCandidate(null);
      setError(message(e));
    }
  };

  const confirm = async () => {
    if (!candidate) return;
    const picked = candidate;
    setCandidate(null);
    try {
      await confirmImport(relativePath, picked.hash, doc.source_hash);
      setNote(`Imported ${picked.name} as a new version.`);
      onImported();
    } catch (e) {
      setError(message(e));
    }
  };

  return (
    <div className="import-version">
      <button type="button" disabled={dirty} onClick={() => void pick()}>
        Import as new version
      </button>
      {dirty && <p role="status">Save or discard your unsaved edits to {doc.name} first.</p>}
      {error && <p role="alert">{error}</p>}
      {note && <p role="status">{note}</p>}
      {candidate && (
        <div role="alertdialog" aria-label="Import as new version" className="confirm">
          <p>
            Make <strong>{candidate.name}</strong> ({candidate.bytes} bytes) the new version of{" "}
            {doc.name}? The current text stays in History as an older version, and {doc.name} is
            backed up before it is replaced. A new review round starts with no comments.
          </p>
          <button type="button" autoFocus onClick={() => setCandidate(null)}>
            Cancel
          </button>
          <button type="button" onClick={() => void confirm()}>
            Yes, import it
          </button>
        </div>
      )}
    </div>
  );
}
