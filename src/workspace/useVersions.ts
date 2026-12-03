import { useCallback, useEffect, useState } from "react";
import { listVersions, message, type OpenedDocument, type VersionsView } from "../api";

/**
 * The version history of `doc`, a project document. Pass null for a Quick Open file, which has none. Loads when the
 * document changes, and `reload` reads it again after a save or an import. The answer for a document that has since
 * been replaced is dropped, so one document's history is never shown under another (F3 stale-activation rule).
 */
export function useVersions(doc: OpenedDocument | null) {
  const [view, setView] = useState<VersionsView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [tick, setTick] = useState(0);
  const reload = useCallback(() => setTick((n) => n + 1), []);

  useEffect(() => {
    let current = true;
    if (!doc) return;
    listVersions(doc.document_id).then(
      (v) => {
        if (!current) return;
        setView(v);
        setError(null);
      },
      (e) => {
        if (!current) return;
        setView(null); // never leave the previous document's history showing
        setError(message(e));
      },
    );
    return () => {
      current = false;
    };
  }, [doc, tick]);

  return { view: doc ? view : null, error: doc ? error : null, reload };
}
