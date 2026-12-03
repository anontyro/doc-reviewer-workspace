import { useEffect, useState } from "react";
import {
  generateFeedback,
  message,
  previewExport,
  recordExport,
  savePackage,
  type Exclusion,
  type ExportPreview,
  type ExportScope,
} from "../api";
import { PreviewDetails, ScopeChooser, type ProjectExport } from "./ExportScope";

/**
 * Shows the exact prompt and copies it (F2 spec D25). The text shown is the string that is copied, so the preview and
 * the clipboard cannot differ. While open, it regenerates whenever `refreshKey` changes.
 *
 * Inside a project (`project` set) the user also chooses the scope and can leave single comments out, and a copy is
 * recorded afterwards (F4 spec D10 to D14). A Quick Open file keeps the plain single-document panel.
 */
export default function ExportPanel({
  refreshKey,
  project,
}: {
  refreshKey: unknown;
  project?: ProjectExport;
}) {
  const [open, setOpen] = useState(false);
  const [scope, setScope] = useState<ExportScope>("document");
  const [chosen, setChosen] = useState<string[]>([]);
  const [excluded, setExcluded] = useState<Exclusion[]>([]);
  const [preview, setPreview] = useState<ExportPreview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const [saved, setSaved] = useState(false);

  // Nothing to preview until at least one document is chosen.
  const idle = !!project && scope === "selected" && chosen.length === 0;
  const inProject = project !== undefined;

  useEffect(() => {
    if (!open || idle) return;
    let stale = false; // a slow earlier answer must not replace a newer one
    const answer = inProject
      ? previewExport(scope, scope === "selected" ? chosen : [], excluded)
      : generateFeedback().then((prompt) => ({ prompt }) as ExportPreview);
    answer.then(
      (p) => {
        if (stale) return;
        setPreview(p);
        setError(null);
        setCopied(false);
        setSaved(false);
      },
      (e: unknown) => {
        if (stale) return;
        setPreview(null);
        setError(message(e));
      },
    );
    return () => {
      stale = true;
    };
  }, [open, idle, inProject, scope, chosen, excluded, refreshKey]);

  const text = idle ? null : (preview?.prompt ?? null);

  const copy = async () => {
    if (!preview || text === null) return;
    try {
      await navigator.clipboard.writeText(text);
    } catch (e) {
      return setError(`Could not copy: ${message(e)}`);
    }
    setCopied(true);
    setError(null);
    if (!inProject) return;
    try {
      await recordExport(scope, scope === "selected" ? chosen : [], excluded, preview.export_id);
    } catch (e) {
      setError(`Copied, but the export could not be recorded: ${message(e)}`);
    }
  };

  /** Saves the previewed export as a package. A cancelled dialog says nothing. */
  const pack = async () => {
    if (!preview) return;
    try {
      const record = await savePackage(
        scope,
        scope === "selected" ? chosen : [],
        excluded,
        preview.export_id,
      );
      setSaved(record !== null);
      setError(null);
    } catch (e) {
      setSaved(false);
      setError(`Could not save the package: ${message(e)}`);
    }
  };

  return (
    <section className="export-panel" aria-label="Export feedback">
      <button type="button" onClick={() => setOpen(!open)}>
        {open ? "Hide feedback prompt" : "Export feedback"}
      </button>
      {open && (
        <>
          {project && (
            <ScopeChooser
              documents={project.documents}
              scope={scope}
              chosen={chosen}
              onScope={setScope}
              onChosen={setChosen}
            />
          )}
          {error && <p role="alert">{error}</p>}
          {idle && <p>Choose at least one document to export.</p>}
          {project && !idle && preview?.documents && (
            <PreviewDetails preview={preview} excluded={excluded} onExcluded={setExcluded} />
          )}
          <textarea readOnly aria-label="Feedback prompt" value={text ?? ""} rows={16} />
          <button type="button" disabled={text === null} onClick={() => void copy()}>
            Copy
          </button>
          {copied && <span role="status"> Copied</span>}
          {project && (
            <>
              {" "}
              <button type="button" disabled={text === null} onClick={() => void pack()}>
                Save package
              </button>
              {saved && <span role="status"> Package saved</span>}
            </>
          )}
        </>
      )}
    </section>
  );
}
