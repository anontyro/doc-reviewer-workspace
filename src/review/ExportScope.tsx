import type { Exclusion, ExportPreview, ExportScope, ProjectView } from "../api";

export interface ProjectExport {
  documents: ProjectView["documents"];
  /** The relative path of the open document, or null. */
  active: string | null;
}

const SCOPES: { value: ExportScope; label: string }[] = [
  { value: "document", label: "This document" },
  { value: "selected", label: "Chosen documents" },
  { value: "project", label: "Whole project" },
];

/** What to export: the open document, chosen documents, or the whole project (F4 spec D10). */
export function ScopeChooser({
  documents,
  scope,
  chosen,
  onScope,
  onChosen,
}: {
  documents: ProjectView["documents"];
  scope: ExportScope;
  chosen: string[];
  onScope: (s: ExportScope) => void;
  onChosen: (ids: string[]) => void;
}) {
  return (
    <>
      <div role="radiogroup" aria-label="Export scope">
        {SCOPES.map((s) => (
          <label key={s.value}>
            <input
              type="radio"
              name="export-scope"
              checked={scope === s.value}
              onChange={() => onScope(s.value)}
            />{" "}
            {s.label}
          </label>
        ))}
      </div>
      {scope === "selected" && (
        <fieldset>
          <legend>Documents to export</legend>
          {documents.map((d) => (
            <label key={d.document_id}>
              <input
                type="checkbox"
                checked={chosen.includes(d.document_id)}
                onChange={(e) =>
                  onChosen(
                    e.target.checked
                      ? [...chosen, d.document_id]
                      : chosen.filter((id) => id !== d.document_id),
                  )
                }
              />{" "}
              {d.name}
            </label>
          ))}
        </fieldset>
      )}
    </>
  );
}

/** The documents in the export, their warnings and size, and a tick box for every comment (D10, D13). */
export function PreviewDetails({
  preview,
  excluded,
  onExcluded,
}: {
  preview: ExportPreview;
  excluded: Exclusion[];
  onExcluded: (e: Exclusion[]) => void;
}) {
  const toggle = (document_id: string, annotation_id: string, include: boolean) =>
    onExcluded(
      include
        ? excluded.filter(
            (x) => !(x.document_id === document_id && x.annotation_id === annotation_id),
          )
        : [...excluded, { document_id, annotation_id }],
    );
  return (
    <>
      <p>
        {preview.action_count} {preview.action_count === 1 ? "comment" : "comments"} in{" "}
        {preview.documents.length} {preview.documents.length === 1 ? "document" : "documents"} ·{" "}
        {preview.bytes} bytes · about {preview.token_estimate} tokens (an estimate)
      </p>
      {preview.warnings.length > 0 && (
        <ul aria-label="Warnings" className="export-warnings">
          {preview.warnings.map((w) => (
            <li key={w}>{w}</li>
          ))}
        </ul>
      )}
      {preview.documents.map((d) => (
        <fieldset key={d.document_id}>
          <legend>
            {d.name} · version {d.version_number} · {d.comments}{" "}
            {d.comments === 1 ? "comment" : "comments"}
          </legend>
          {d.candidates.map((c) => (
            <label key={c.annotation_id}>
              <input
                type="checkbox"
                checked={c.included}
                onChange={(e) => toggle(d.document_id, c.annotation_id, e.target.checked)}
              />{" "}
              <q>{c.quote}</q> {c.text}
            </label>
          ))}
        </fieldset>
      ))}
    </>
  );
}
