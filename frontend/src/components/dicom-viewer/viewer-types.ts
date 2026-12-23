export interface DicomViewerSeries {
  id: string;
  label: string;
  detail?: string;
  imageIds: string[];
  modality?: string | null;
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
  compare: string;
  windows: string;
  linked: string;
  fullscreen: string;
  seriesShort: string;
  position: string;
  rulerNoScale: string;
  removeLine: string;
  millimetres: string;
  locale: string;
}

export type PrimaryTool = "brightness" | "pan" | "zoom" | "ruler" | "angle";
