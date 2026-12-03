import { useEffect, useRef, useState, type RefObject } from "react";
import { createPortal } from "react-dom";
import type { AnnotationView, OpenedDocument } from "../api";
import ExportPanel from "../review/ExportPanel";
import type { ProjectExport } from "../review/ExportScope";
import FloatingMenu from "../review/FloatingMenu";
import CommentPanel from "../review/CommentPanel";
import { findRange, findRanges, paintHighlights } from "../review/highlight";
import { useAnnotations } from "../review/useAnnotations";
import { useSelection } from "../review/useSelection";
import "../review/review.css";

/** Paints the comments that Rust still resolves to one place. Anything else gets no highlight. */
function useHighlights(
  article: RefObject<HTMLElement | null>,
  views: AnnotationView[],
  doc: OpenedDocument,
) {
  useEffect(() => {
    const root = article.current;
    const ranges = root
      ? views.flatMap((v) =>
          v.current.confidence === "resolved" ? findRanges(root, v.annotation.anchor) : [],
        )
      : [];
    paintHighlights(ranges);
    return () => paintHighlights([]);
  }, [article, views, doc]);
}

// Links in a document must never navigate the app window (no network, no losing the UI).
const blockLinks = (e: React.MouseEvent) => {
  if ((e.target as Element).closest("a")) e.preventDefault();
};

/**
 * An older version of a document, for reading only: its rendered text with its round's comments highlighted. There is
 * no selection, no comment menu and no export, so nothing can be written from here (F4 spec D9).
 */
export function VersionReader({ doc, views }: { doc: OpenedDocument; views: AnnotationView[] }) {
  const article = useRef<HTMLElement>(null);
  useHighlights(article, views, doc);
  return (
    <article
      ref={article}
      className="reader"
      aria-label={`Version of ${doc.name}`}
      tabIndex={-1}
      onClick={blockLinks}
      dangerouslySetInnerHTML={{ __html: doc.html }}
    />
  );
}

/**
 * Shows a rendered Markdown document with its comments. The file is read-only here: no editing, no source toggle
 * (F2 spec D7). With `sidebar`, the comment and export panels are drawn into that element instead of beside the text
 * (F3 spec D13, D16).
 */
export default function Reader({
  doc,
  sidebar,
  commentsLocked,
  exportProject,
}: {
  doc: OpenedDocument;
  /** The project's documents, which turns on the export scope choice (F4 spec D10). Not set for Quick Open. */
  exportProject?: ProjectExport;
  sidebar?: HTMLElement | null;
  /** Why commenting is off right now (unsaved edits), shown beside a disabled Comment button (F3 spec D22). */
  commentsLocked?: string;
}) {
  const [locked, setLocked] = useState(false);
  const article = useRef<HTMLElement>(null);
  const { selected, restore } = useSelection(article, locked, doc);
  const { views, error: commentError, add, edit, remove } = useAnnotations(doc);

  useHighlights(article, views, doc);

  const jump = (v: AnnotationView) => {
    const root = article.current;
    const range = root && findRange(root, v.annotation.anchor);
    if (!range) return; // no highlight for an ambiguous or missing quote; the panel still shows it
    (range.startContainer.parentElement as HTMLElement | null)?.scrollIntoView?.({
      block: "center",
    });
    restore(range);
  };

  const comments = (
    <CommentPanel
      views={views}
      error={commentError}
      onSelect={jump}
      onEdit={(id, text) => void edit(id, text)}
      onDelete={(id) => void remove(id)}
    />
  );
  const exporter = <ExportPanel refreshKey={views} project={exportProject} />;

  return (
    <section>
      <div className={sidebar ? undefined : "layout"}>
        {/* Only the Rust-rendered, comrak-sanitised html is injected, never the source (F2 spec D7). */}
        <article
          ref={article}
          className="reader"
          tabIndex={-1}
          onClick={blockLinks}
          dangerouslySetInnerHTML={{ __html: doc.html }}
        />
        {!sidebar && comments}
        {commentsLocked && selected.kind !== "none" && (
          <div className="floating" role="status">
            <button type="button" disabled>
              Comment
            </button>{" "}
            {commentsLocked}
          </div>
        )}
        <FloatingMenu
          selected={commentsLocked ? { kind: "none" } : selected}
          onLock={setLocked}
          onClose={restore}
          onSave={(c, text) => void add(c, text)}
        />
      </div>
      {sidebar
        ? createPortal(
            <>
              {comments}
              {exporter}
            </>,
            sidebar,
          )
        : exporter}
    </section>
  );
}
