import { Suspense, lazy } from "react";
import { useDetachedDocument } from "./detached-document-store";

const LazyDetachedDocumentViewer = lazy(
  () => import("./detached-document-viewer"),
);

export function DetachedDocumentHost() {
  const current = useDetachedDocument();
  if (!current) return null;
  return (
    <Suspense fallback={null}>
      <LazyDetachedDocumentViewer current={current} />
    </Suspense>
  );
}
