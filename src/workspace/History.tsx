import { useRef, useState } from "react";
import {
  message,
  readVersion,
  type OpenedDocument,
  type VersionRow,
  type VersionView,
} from "../api";
import ImportVersion from "./ImportVersion";
import { useVersions } from "./useVersions";

const ORIGIN: Record<VersionRow["origin"], string> = {
  added: "Added",
  imported: "Imported",
  pinned: "Pinned before export",
};

const day = (iso: string) => iso.slice(0, 10);

/** "Round 2" for the n-th round of the document. */
const roundNumber = (rounds: { id: string }[], id: string) =>
  rounds.findIndex((r) => r.id === id) + 1;

/**
 * The versions of the open project document, newest first (F4 spec D7, D9). Choosing one asks Rust for its text and
 * its round's comments and hands them to `onView`, which drops them if the document is no longer the one it was opened from. Nothing here writes, and the active document is not changed.
 * A Quick Open file (`doc` null) has no history.
 */
export default function History({
  doc,
  relativePath,
  dirty,
  viewed,
  onView,
  onImported,
}: {
  doc: OpenedDocument | null;
  /** The open document's file name in its project. Null for Quick Open, which has no versions. */
  relativePath: string | null;
  /** The open tab has unsaved text, so an import must wait. */
  dirty: boolean;
  onImported: () => void;
  viewed: VersionView | null;
  onView: (v: VersionView) => void;
}) {
  const { view, error } = useVersions(doc);
  const [failed, setFailed] = useState<string | null>(null);
  const latest = useRef(0); // the newest click, so a slow answer for an earlier one is dropped

  if (!doc)
    return (
      <section aria-label="History" className="history">
        <p>No history. Versions belong to documents in a project.</p>
      </section>
    );

  const open = (v: VersionRow) => {
    const mine = ++latest.current;
    readVersion(doc.document_id, v.id).then(
      (answer) => {
        if (mine !== latest.current) return;
        setFailed(null);
        onView(answer);
      },
      (e) => {
        if (mine === latest.current) setFailed(message(e));
      },
    );
  };

  return (
    <section aria-label="History" className="history">
      <h2>History</h2>
      {relativePath && (
        <ImportVersion
          doc={doc}
          relativePath={relativePath}
          dirty={dirty}
          onImported={onImported}
        />
      )}
      {(error ?? failed) && <p role="alert">{error ?? failed}</p>}
      {view?.working_differs && (
        <p role="status">
          The file on disk differs from the current version. It becomes a version when you export or
          import.
        </p>
      )}
      <ul>
        {view?.versions
          .slice()
          .reverse()
          .map((v) => (
            <li key={v.id}>
              <button
                type="button"
                aria-current={viewed?.version.id === v.id ? "true" : undefined}
                onClick={() => open(v)}
              >
                Version {v.version_number} · {ORIGIN[v.origin]} · {day(v.created_at)} · Round{" "}
                {roundNumber(view.rounds, v.round_id)} · {v.comments}{" "}
                {v.comments === 1 ? "comment" : "comments"}
                {v.id === view.active_version_id ? " · Current" : ""}
              </button>
            </li>
          ))}
      </ul>
      {viewed && (
        <>
          <h3>Comments in round {viewed.round.id.replace(/^rnd_0*/, "")}</h3>
          {viewed.annotations.length === 0 && <p>No comments in this round.</p>}
          <ul className="history-comments">
            {viewed.annotations.map((a) => (
              <li key={a.annotation.id}>
                <q className="comment-quote">{a.annotation.anchor.exact}</q>
                <p className="comment-text">{a.annotation.text}</p>
              </li>
            ))}
          </ul>
        </>
      )}
    </section>
  );
}

/** Above an older version: what it is, how to copy its text, and the way back. There is no revert (D9). */
export function VersionBanner({ view, onBack }: { view: VersionView; onBack: () => void }) {
  const [note, setNote] = useState<string | null>(null);
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(view.doc.source);
      setNote("Copied");
    } catch (e) {
      setNote(`Could not copy: ${message(e)}`);
    }
  };
  return (
    <p role="status" className="banner">
      Version {view.version.version_number} of {view.doc.name}, {day(view.version.created_at)}. Read
      only: this is the text as it was, and nothing here can be changed.{" "}
      <button type="button" onClick={() => void copy()}>
        Copy text
      </button>{" "}
      <button type="button" onClick={onBack}>
        Back to the current text
      </button>
      {note && <span> {note}</span>}
    </p>
  );
}
