// Fetches one image file and makes sure the viewer's library can read it.
//
// The library gives up on the whole picture when a text field in the header is unusual
// (two character sets, a set it does not know). The viewer shows none of those texts, so
// the character set is blanked, and a header that still cannot be read is reduced to the
// fields a picture needs.

type DicomParser = typeof import("dicom-parser");

const EXPLICIT_LITTLE_ENDIAN = "1.2.840.10008.1.2.1";
const BIG_ENDIAN = "1.2.840.10008.1.2.2";
const UNDEFINED_LENGTH = 0xffffffff;
const RETRY_PAUSES = [1_000, 2_000, 4_000, 8_000, 15_000];

/** Everything the viewer needs of a picture, with the type each field is written as. */
const PICTURE_FIELDS: Record<string, string> = {
  x00080016: "UI", x00080018: "UI", x00080020: "DA", x00080021: "DA", x00080022: "DA",
  x00080030: "TM", x00080031: "TM", x00080032: "TM", x00080060: "CS",
  x00180040: "IS", x00180050: "DS", x00181063: "DS", x00181110: "DS", x00181111: "DS",
  x00181114: "DS", x00181164: "DS",
  x0020000d: "UI", x0020000e: "UI", x00200011: "IS", x00200013: "IS", x00200032: "DS",
  x00200037: "DS", x00200052: "UI", x00201041: "DS",
  x00280002: "US", x00280004: "CS", x00280006: "US", x00280008: "IS", x00280010: "US",
  x00280011: "US", x00280030: "DS", x00280034: "IS", x00280100: "US", x00280101: "US",
  x00280102: "US", x00280103: "US", x00281050: "DS", x00281051: "DS", x00281052: "DS",
  x00281053: "DS", x00281056: "CS", x00281101: "US", x00281102: "US", x00281103: "US",
  x00281201: "OW", x00281202: "OW", x00281203: "OW",
};

/** The file with an empty character set: every value then reads as plain text. */
export function withoutCharacterSet(parser: DicomParser, bytes: Uint8Array): Uint8Array {
  try {
    const element = parser.parseDicom(bytes, { untilTag: "x00080005" }).elements.x00080005;
    if (!element || element.length <= 0) return bytes;
    const copy = bytes.slice();
    copy.fill(0x20, element.dataOffset, element.dataOffset + element.length);
    return copy;
  } catch {
    return bytes;
  }
}

function field(tag: string, vr: string, value: Uint8Array, length = value.length + (value.length % 2)) {
  const long = vr === "OB" || vr === "OW";
  const start = long ? 12 : 8;
  const out = new Uint8Array(start + value.length + (value.length % 2));
  const view = new DataView(out.buffer);
  view.setUint16(0, Number.parseInt(tag.slice(1, 5), 16), true);
  view.setUint16(2, Number.parseInt(tag.slice(5), 16), true);
  out.set([vr.charCodeAt(0), vr.charCodeAt(1)], 4);
  if (long) view.setUint32(8, length, true);
  else view.setUint16(6, length, true);
  out.set(value, start);
  return out;
}

function joined(parts: readonly Uint8Array[]) {
  const out = new Uint8Array(parts.reduce((sum, part) => sum + part.length, 0));
  let at = 0;
  for (const part of parts) {
    out.set(part, at);
    at += part.length;
  }
  return out;
}

/** The picture with nothing but the fields it needs; null when there is none to keep. */
export function pictureOnly(parser: DicomParser, bytes: Uint8Array): Uint8Array | null {
  const { elements, string } = (() => {
    const dataSet = parser.parseDicom(bytes);
    return { elements: dataSet.elements, string: (tag: string) => dataSet.string(tag)?.trim() };
  })();
  const pixels = elements.x7fe00010;
  const written = string("x00020010") ?? "1.2.840.10008.1.2";
  if (!pixels || written === BIG_ENDIAN) return null;
  const valueOf = (tag: string) => {
    const element = elements[tag];
    return bytes.subarray(element.dataOffset, element.dataOffset + element.length);
  };
  const ascii = (text: string) => new TextEncoder().encode(text.length % 2 ? `${text}\0` : text);
  const picture = Object.keys(PICTURE_FIELDS)
    .filter((tag) => elements[tag] && elements[tag].length > 0)
    .map((tag) => field(tag, PICTURE_FIELDS[tag], valueOf(tag)));
  // Compressed pictures lie in items; the end marker is written anew.
  const compressed = pixels.encapsulatedPixelData === true;
  if (compressed) {
    const pieces: Uint8Array[] = [];
    const item = (element: number, value: Uint8Array) => {
      const head = new Uint8Array(8);
      const view = new DataView(head.buffer);
      view.setUint16(0, 0xfffe, true);
      view.setUint16(2, element, true);
      view.setUint32(4, value.length, true);
      pieces.push(head, value);
    };
    // Without the table of offsets each frame starts at a fragment of its own.
    const offsets = new Uint8Array((pixels.basicOffsetTable?.length ?? 0) * 4);
    pixels.basicOffsetTable?.forEach((offset, index) => new DataView(offsets.buffer).setUint32(index * 4, offset, true));
    item(0xe000, offsets);
    for (const fragment of pixels.fragments ?? []) {
      item(0xe000, bytes.subarray(fragment.position, fragment.position + fragment.length));
    }
    item(0xe0dd, new Uint8Array(0));
    picture.push(field("x7fe00010", "OB", joined(pieces), UNDEFINED_LENGTH));
  } else {
    picture.push(field("x7fe00010", "OW", valueOf("x7fe00010")));
  }
  const meta = joined([
    field("x00020001", "OB", new Uint8Array([0, 1])),
    field("x00020002", "UI", ascii(string("x00080016") ?? "1.2.840.10008.5.1.4.1.1.7")),
    field("x00020003", "UI", ascii(string("x00080018") ?? "1.2")),
    field("x00020010", "UI", ascii(compressed ? written : EXPLICIT_LITTLE_ENDIAN)),
  ]);
  const start = new Uint8Array(132);
  start.set([0x44, 0x49, 0x43, 0x4d], 128);
  const metaLength = new Uint8Array(4);
  new DataView(metaLength.buffer).setUint32(0, meta.length, true);
  return joined([start, field("x00020000", "UL", metaLength), meta, ...picture]);
}

/** One file from the server. Opening a long study may run into the server's request limit. */
export async function fetchImageFile(
  url: string,
  headers: () => Promise<Record<string, string>> | Record<string, string>,
  pauses: readonly number[] = RETRY_PAUSES,
): Promise<Uint8Array> {
  for (let attempt = 0; ; attempt += 1) {
    let status = 0;
    try {
      const response = await fetch(url, { headers: await headers(), cache: "no-store" });
      if (response.ok) return new Uint8Array(await response.arrayBuffer());
      status = response.status;
    } catch (error) {
      if (attempt >= pauses.length) throw error;
    }
    const passing = status === 0 || status === 429 || status >= 500;
    if (!passing || attempt >= pauses.length) throw new Error(`Image request failed (${status})`);
    await new Promise((resolve) => globalThis.setTimeout(resolve, pauses[attempt]));
  }
}
