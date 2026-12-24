import * as parser from "dicom-parser";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fetchImageFile, pictureOnly, withoutCharacterSet } from "./image-source";

const text = (value: string) => new TextEncoder().encode(value.length % 2 ? `${value} ` : value);
const short = (...values: number[]) => new Uint8Array(new Uint16Array(values).buffer);

function element(group: number, id: number, vr: string, value: Uint8Array, undefinedLength = false) {
  const long = ["OB", "OW", "SQ", "UN"].includes(vr);
  const out = new Uint8Array((long ? 12 : 8) + value.length);
  const view = new DataView(out.buffer);
  view.setUint16(0, group, true);
  view.setUint16(2, id, true);
  out.set(text(vr), 4);
  if (long) view.setUint32(8, undefinedLength ? 0xffffffff : value.length, true);
  else view.setUint16(6, value.length, true);
  out.set(value, long ? 12 : 8);
  return out;
}

const concat = (...parts: Uint8Array[]) => new Uint8Array(parts.flatMap((part) => [...part]));

function file(characterSet: string, pixels: Uint8Array, syntax = "1.2.840.10008.1.2.1") {
  const start = new Uint8Array(132);
  start.set(text("DICM"), 128);
  const meta = element(2, 0x10, "UI", text(syntax));
  return concat(
    start, element(2, 0, "UL", new Uint8Array(new Uint32Array([meta.length]).buffer)), meta,
    element(8, 5, "CS", text(characterSet)),
    element(8, 0x18, "UI", text("1.2.3.44")),
    element(8, 0x60, "CS", text("MR")),
    element(0x10, 0x10, "PN", text("TEST^Synthetic")),
    element(0x28, 0x10, "US", short(2)),
    element(0x28, 0x11, "US", short(2)),
    element(0x28, 0x1053, "DS", text("1.58")),
    element(0x2005, 0x10, "LO", text("PRIVATE")),
    pixels,
  );
}

const plain = element(0x7fe0, 0x10, "OW", short(1, 2, 3, 4));

describe("image files", () => {
  it("blanks the character set and nothing else", () => {
    const source = file("ISO_IR 100\\ISO 2022 IR 144", plain);
    const clean = parser.parseDicom(withoutCharacterSet(parser, source));
    expect(clean.string("x00080005") ?? "").toBe("");
    expect(clean.string("x00100010")).toBe("TEST^Synthetic");
    expect(clean.elements.x7fe00010.length).toBe(8);
    expect(parser.parseDicom(source).string("x00080005", 1)).toBe("ISO 2022 IR 144");
  });

  it("keeps only what a picture needs", () => {
    const picture = parser.parseDicom(pictureOnly(parser, file("CP1251", plain))!);
    expect(picture.uint16("x00280010")).toBe(2);
    expect(picture.string("x00281053")).toBe("1.58");
    expect(picture.string("x00020010")).toBe("1.2.840.10008.1.2.1");
    expect(picture.elements.x00100010).toBeUndefined();
    expect(picture.elements.x20050010).toBeUndefined();
    const { dataOffset, length } = picture.elements.x7fe00010;
    expect([...picture.byteArray.slice(dataOffset, dataOffset + length)]).toEqual([1, 0, 2, 0, 3, 0, 4, 0]);
  });

  it("keeps a compressed picture in its items", () => {
    const item = (id: number, value: Uint8Array) => {
      const out = new Uint8Array(8 + value.length);
      const view = new DataView(out.buffer);
      view.setUint16(0, 0xfffe, true);
      view.setUint16(2, id, true);
      view.setUint32(4, value.length, true);
      out.set(value, 8);
      return out;
    };
    const syntax = "1.2.840.10008.1.2.4.70";
    const data = new Uint8Array([255, 216, 7, 7, 255, 217]);
    const pixels = element(0x7fe0, 0x10, "OB", concat(item(0xe000, new Uint8Array(0)), item(0xe000, data), item(0xe0dd, new Uint8Array(0))), true);
    const picture = parser.parseDicom(pictureOnly(parser, file("CP1251", pixels, syntax))!);
    expect(picture.string("x00020010")).toBe(syntax);
    expect([...parser.readEncapsulatedPixelDataFromFragments(picture, picture.elements.x7fe00010, 0)]).toEqual([...data]);
  });
});

describe("fetching", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("waits when the server asks to slow down", async () => {
    const answers = [new Response(null, { status: 429 }), new Response(null, { status: 503 }), new Response(new Uint8Array([1, 2]))];
    const request = vi.fn(async () => answers.shift()!);
    vi.stubGlobal("fetch", request);
    expect([...(await fetchImageFile("/x", () => ({}), [0, 0, 0]))]).toEqual([1, 2]);
    expect(request).toHaveBeenCalledTimes(3);
  });

  it("does not repeat a refused request", async () => {
    const request = vi.fn(async () => new Response(null, { status: 403 }));
    vi.stubGlobal("fetch", request);
    await expect(fetchImageFile("/x", () => ({}), [0, 0])).rejects.toThrow("403");
    expect(request).toHaveBeenCalledTimes(1);
  });
});
