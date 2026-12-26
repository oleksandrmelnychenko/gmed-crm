export interface DicomViewerSeries {
  id: string;
  label: string;
  detail?: string;
  imageIds: string[];
  modality?: string | null;
  /** One recording: it plays at the speed it was taken. */
  film?: boolean;
  /** A report as PDF instead of images. */
  documentUrl?: string;
}

export interface DicomViewerText {
  notForDiagnosis: string;
  loading: string;
  failed: string;
  imageFailed: string;
  series: string;
  image: string;
  brightness: string;
  pan: string;
  zoom: string;
  invert: string;
  reset: string;
  zoomIn: string;
  zoomOut: string;
  fit: string;
  rotate: string;
  flip: string;
  play: string;
  pause: string;
  loaded: string;
  window: string;
  windowFile: string;
  windowSoft: string;
  windowLung: string;
  windowBone: string;
  windowBrain: string;
  ruler: string;
  angle: string;
  point: string;
  savePicture: string;
  otherStudy: string;
  otherStudyFailed: string;
  documentFailed: string;
  compare: string;
  windows: string;
  linked: string;
  fullscreen: string;
  seriesShort: string;
  position: string;
  rulerNoScale: string;
  removeLine: string;
  removePoint: string;
  millimetres: string;
  locale: string;
}

export type PrimaryTool = "brightness" | "pan" | "zoom" | "ruler" | "angle" | "point";

/** What one window has on the screen. */
export interface ShownImage {
  seriesId: string;
  imageId: string;
}

/** Another examination of the same patient that can be put beside this one. */
export interface DicomViewerStudy {
  id: string;
  label: string;
}
