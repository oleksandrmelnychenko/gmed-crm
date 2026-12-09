import type { DocumentStatus, DocumentVisibility } from "./detail-tab-types";

export type PatientDocumentPortalMeta = {
  visibility?: DocumentVisibility | string | null;
  status?: DocumentStatus | string | null;
  has_active_portal_release?: boolean;
  has_active_patient_portal_user?: boolean;
};

export type PortalReleaseStatusKind =
  | "released"
  | "draft_not_in_portal"
  | "ready_not_released"
  | "internal_only";

export type PortalStatusBadgeInfo = {
  kind: Exclude<PortalReleaseStatusKind, "internal_only">;
  label: string;
  tooltip: string;
  tone: "success" | "warning";
};

function tx(lang: string, ru: string, de: string) {
  return lang === "de" ? de : ru;
}

/**
 * Classifies how a patient document actually appears in the patient portal.
 *
 * `GET /me/documents` requires BOTH `visibility = 'patient_visible'` AND an
 * active `document_shares` row (`has_active_portal_release`), and `POST
 * /documents/{id}/portal-release` refuses `draft`/`archived` documents.
 */
export function resolveDocumentPortalStatus(
  doc: PatientDocumentPortalMeta,
): PortalReleaseStatusKind {
  if (doc.has_active_portal_release && doc.status !== "archived") {
    return "released";
  }
  if (doc.visibility === "patient_visible") {
    if (doc.status === "draft") return "draft_not_in_portal";
    if (doc.status !== "archived") return "ready_not_released";
  }
  return "internal_only";
}

export function documentPortalStatusBadge(
  doc: PatientDocumentPortalMeta,
  lang: string,
): PortalStatusBadgeInfo | null {
  const kind = resolveDocumentPortalStatus(doc);
  switch (kind) {
    case "released":
      return {
        kind,
        tone: "success",
        label: tx(lang, "В портале", "Im Portal"),
        tooltip: tx(
          lang,
          "Документ опубликован в портале пациента.",
          "Das Dokument ist im Patientenportal freigegeben.",
        ),
      };
    case "draft_not_in_portal":
      return {
        kind,
        tone: "warning",
        label: tx(lang, "Черновик — не в портале", "Entwurf – nicht im Portal"),
        tooltip: tx(
          lang,
          "Черновик не виден пациенту. Переведите документ в статус «Активный» и выпустите его в портал.",
          "Ein Entwurf ist im Portal nicht sichtbar. Setzen Sie den Status auf «Aktiv» und geben Sie das Dokument danach im Portal frei.",
        ),
      };
    case "ready_not_released":
      return {
        kind,
        tone: "warning",
        label: tx(lang, "Не передан в портал", "Nicht im Portal"),
        tooltip: tx(
          lang,
          "Видимость разрешает выпуск, но документ ещё не передан в портал пациента. Нажмите «Передать клиенту».",
          "Die Sichtbarkeit erlaubt eine Freigabe, das Dokument wurde aber noch nicht ins Patientenportal übergeben. Klicken Sie auf «An den Kunden übergeben».",
        ),
      };
    case "internal_only":
      return null;
  }
}

export function canOfferImmediatePortalRelease(
  meta: PatientDocumentPortalMeta,
): boolean {
  return (
    meta.visibility === "patient_visible" &&
    meta.status === "active" &&
    !meta.has_active_portal_release &&
    meta.has_active_patient_portal_user !== false
  );
}

export type PortalVisibilityHint = {
  tone: "success" | "warning" | "info";
  text: string;
};

/**
 * Helper explanation shown next to the `visibility` selector in Upload / Edit
 * when `patient_visible` is selected, preventing the 2-step confusion where
 * staff sets visibility alone and expects the file to appear in the portal.
 */
export function portalVisibilityHint(
  meta: PatientDocumentPortalMeta,
  lang: string,
  options?: { canRelease?: boolean },
): PortalVisibilityHint | null {
  if (meta.visibility !== "patient_visible") return null;

  if (meta.has_active_portal_release && meta.status !== "archived") {
    return {
      tone: "success",
      text: tx(
        lang,
        "Документ уже опубликован в портале пациента.",
        "Das Dokument ist bereits im Patientenportal freigegeben.",
      ),
    };
  }

  if (meta.status === "draft") {
    return {
      tone: "warning",
      text: tx(
        lang,
        "Черновик не появляется в портале пациента даже при видимости «Можно выпустить пациенту». Сначала переведите статус в «Активный», затем выпустите документ в портал.",
        "Ein Entwurf erscheint im Patientenportal nicht – auch bei «Zur Patientenfreigabe bereit». Ändern Sie den Status zuerst auf «Aktiv» und geben Sie das Dokument anschließend im Portal frei.",
      ),
    };
  }

  if (meta.status === "archived") {
    return {
      tone: "warning",
      text: tx(
        lang,
        "Архивный документ нельзя выпустить в портал пациента.",
        "Ein archiviertes Dokument kann nicht im Patientenportal freigegeben werden.",
      ),
    };
  }

  if (meta.has_active_patient_portal_user === false) {
    return {
      tone: "warning",
      text: tx(
        lang,
        "Эта видимость лишь помечает документ как готовый, но не публикует его в портале. У пациента сейчас нет активного доступа в портал — после его активации передайте документ кнопкой «Передать клиенту».",
        "Diese Sichtbarkeit markiert das Dokument nur als bereit, veröffentlicht es aber noch nicht im Portal. Der Patient hat derzeit keinen aktiven Portalzugang – übergeben Sie das Dokument nach der Aktivierung per «An den Kunden übergeben».",
      ),
    };
  }

  if (options?.canRelease === false) {
    return {
      tone: "info",
      text: tx(
        lang,
        "Выбор этой видимости лишь помечает документ как готовый — в портале пациента он появится только после выпуска менеджером пациентов или генеральным директором.",
        "Diese Sichtbarkeit markiert das Dokument nur als bereit – im Patientenportal erscheint es erst nach der Freigabe durch Patientenmanagement oder Geschäftsführung.",
      ),
    };
  }

  return {
    tone: "info",
    text: tx(
      lang,
      "Выбор этой видимости лишь помечает документ как готовый — в портале пациента он появится только после выпуска. Включите галочку ниже, чтобы сразу передать документ в портал.",
      "Diese Sichtbarkeit markiert das Dokument nur als bereit – im Patientenportal erscheint es erst nach der Freigabe. Aktivieren Sie die Option unten, um das Dokument sofort im Portal freizugeben.",
    ),
  };
}

export function immediatePortalReleaseLabel(lang: string): string {
  return tx(lang, "Сразу выпустить в портал", "Sofort im Portal freigeben");
}

/**
 * Formats a refusal from `POST /documents/{id}/portal-release` as a non-fatal
 * warning after the document itself has already been uploaded or saved.
 */
export function formatPortalReleaseWarning(error: unknown, lang: string): string {
  const raw = error instanceof Error ? error.message.trim() : "";
  const lower = raw.toLowerCase();

  let reason: string;
  if (lower.includes("no active patient portal user")) {
    reason = tx(
      lang,
      "у пациента нет активного доступа в портал.",
      "der Patient hat keinen aktiven Portalzugang.",
    );
  } else if (lower.includes("draft documents cannot be released")) {
    reason = tx(
      lang,
      "черновик нельзя выпустить в портал — переведите статус в «Активный».",
      "ein Entwurf kann nicht im Portal freigegeben werden – ändern Sie den Status auf «Aktiv».",
    );
  } else if (lower.includes("archived document")) {
    reason = tx(
      lang,
      "архивную версию нельзя выпустить в портал.",
      "eine archivierte Version kann nicht im Portal freigegeben werden.",
    );
  } else if (lower.includes("without a stored file")) {
    reason = tx(
      lang,
      "у документа отсутствует сохранённый файл.",
      "für das Dokument ist keine Datei gespeichert.",
    );
  } else if (lower.includes("insufficient permissions") || lower.includes("forbidden")) {
    reason = tx(
      lang,
      "недостаточно прав для выпуска в портал.",
      "fehlende Berechtigung für die Portalfreigabe.",
    );
  } else if (raw && !/^[A-Za-z0-9\s.,:;!?'’"()-]+$/.test(raw)) {
    reason = raw;
  } else {
    reason = tx(
      lang,
      "попробуйте передать документ в портал вручную через «Передать клиенту».",
      "bitte geben Sie das Dokument manuell über «An den Kunden übergeben» frei.",
    );
  }

  return tx(
    lang,
    `Документ сохранён, но не выпущен в портал: ${reason}`,
    `Dokument gespeichert, aber nicht im Portal freigegeben: ${reason}`,
  );
}
