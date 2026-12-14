import {
  localizeTimelineItemCategory,
  localizeTimelineSource,
  localizeTimelineStatus,
  localizeTimelineTitle,
} from "@/lib/timeline-labels";

import { darreichungsformLabel } from "../data/medication-options";
import { allergySeverityLabel } from "./allergy-severity";
import type { PatientTimelineItem } from "./detail-model";

type L = (key: string) => string;

const MEDICATION_FORM_CODE_RE = /^[A-Z]{2,6}$/;

function localizeMedicationTitle(title: string, l: L, lang: "ru" | "de"): string {
  const parts = title.split(" · ");
  if (parts[0] === "Medication") parts[0] = localizeTimelineTitle("Medication", l);
  if (parts.length >= 2) {
    const last = parts[parts.length - 1];
    if (MEDICATION_FORM_CODE_RE.test(last.trim())) {
      parts[parts.length - 1] = darreichungsformLabel(last, lang);
    }
  }
  return parts.join(" · ");
}

export function patientTimelineItemLabels(
  item: Pick<PatientTimelineItem, "entity_type" | "title" | "category" | "status" | "source_label">,
  l: L,
  statusLabel: (status: string) => string,
  lang: "ru" | "de" = "de",
) {
  const title =
    item.entity_type === "clinical" && item.category === "medication" && item.title
      ? localizeMedicationTitle(item.title, l, lang)
      : localizeTimelineTitle(item.title, l);
  const allergySeverity =
    item.entity_type === "clinical" && item.category === "allergy" && item.status && item.status !== "active"
      ? allergySeverityLabel(item.status, lang)
      : "";
  return {
    title,
    status: allergySeverity || localizeTimelineStatus(item.status, l) || statusLabel(item.status),
    category: localizeTimelineItemCategory(item.entity_type, item.category, l),
    source: item.source_label ? localizeTimelineSource(item.source_label, l) : "",
  };
}
