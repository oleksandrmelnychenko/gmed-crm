import type { ImagingStudyDetail } from "./imaging-api";
import type { DicomViewerSeries } from "./viewer-types";

/** A report as PDF that the clinic put on the disc among the images. */
export const DOCUMENT_MODALITY = "DOC";

const MAX_FRAMES = 20_000;

export interface SeriesNames {
  series: string;
  images: string;
  film: string;
  report: string;
}

/**
 * What the viewer offers of a study. A film (one file, many pictures) and a report
 * stand on their own; everything else of a series stays one stack.
 */
export function seriesOfStudy(
  study: ImagingStudyDetail,
  names: SeriesNames,
  urlOf: (instanceId: string) => string,
): DicomViewerSeries[] {
  return study.series.flatMap((item, index): DicomViewerSeries[] => {
    const label = item.description?.trim() || `${names.series} ${item.series_number ?? index + 1}`;
    if (item.modality === DOCUMENT_MODALITY) {
      return item.instance_ids.map((id, at) => ({
        id: `${item.id}:${id}`,
        label: item.description?.trim() || names.report,
        detail: item.instance_ids.length > 1 ? `${names.report} ${at + 1}` : names.report,
        modality: item.modality,
        imageIds: [],
        documentUrl: urlOf(id),
      }));
    }
    const imageId = (id: string) => `wadouri:${urlOf(id)}`;
    const facts = [item.modality, item.body_part].filter(Boolean);
    const frames = item.instance_ids.map((_, at) => Math.min(MAX_FRAMES, Math.max(1, item.frame_counts?.[at] ?? 1)));
    const stills = item.instance_ids.filter((_, at) => frames[at] === 1);
    const films = item.instance_ids.flatMap((id, at) => (frames[at] > 1 ? [{ id, count: frames[at] }] : []));
    return [
      ...(stills.length > 0
        ? [{
            id: item.id,
            label,
            detail: [...facts, `${names.images}: ${stills.length}`].join(" · "),
            modality: item.modality,
            imageIds: stills.map(imageId),
          }]
        : []),
      ...films.map(({ id, count }, at) => ({
        id: `${item.id}:${id}`,
        label: films.length > 1 ? `${label} · ${at + 1}` : label,
        detail: [...facts, `${names.film}: ${count}`].join(" · "),
        modality: item.modality,
        imageIds: Array.from({ length: count }, (_, frame) => `${imageId(id)}?frame=${frame + 1}`),
        film: true,
      })),
    ];
  });
}
