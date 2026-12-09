import { describe, expect, it } from "vitest";
import dayjs from "dayjs";

import { normalizeInputStep } from "./input";
import {
  formatPickerValue,
  getTimePickerReferenceDate,
  parseTimeValue,
  PICKER_ADAPTER_LOCALE,
  PICKER_LOCALE_TEXT,
  parsePickerValue,
  pickerValueFormat,
  pickerVisibleLabel,
  timePickerMinutesStep,
} from "./date-time-input";

describe("Input", () => {
  it("uses one-minute steps for time inputs by default", () => {
    expect(normalizeInputStep("time", undefined)).toBe(60);
  });

  it("preserves explicit time steps and unrelated input types", () => {
    expect(normalizeInputStep("time", 900)).toBe(900);
    expect(normalizeInputStep("number", undefined)).toBeUndefined();
  });

  it("maps native time step seconds to picker minute steps", () => {
    expect(timePickerMinutesStep(undefined)).toBe(1);
    expect(timePickerMinutesStep(60)).toBe(1);
    expect(timePickerMinutesStep(900)).toBe(15);
    expect(timePickerMinutesStep("1800")).toBe(30);
    expect(timePickerMinutesStep("any")).toBe(1);
  });

  it("hands the form date, date-time and time values in their input formats", () => {
    expect(pickerValueFormat("date")).toBe("YYYY-MM-DD");
    expect(pickerValueFormat("datetime-local")).toBe("YYYY-MM-DDTHH:mm");
    expect(pickerValueFormat("time")).toBe("HH:mm");
    expect(parsePickerValue("time", "08:30")?.format("HH:mm")).toBe("08:30");
    expect(parsePickerValue("date", "2026-10-20")?.format("DD.MM.YYYY")).toBe("20.10.2026");
    expect(parsePickerValue("datetime-local", "2026-10-20T14:05")?.format("DD.MM.YYYY HH:mm")).toBe(
      "20.10.2026 14:05",
    );
    expect(parsePickerValue("date", "")).toBeNull();
  });

  it("formats picker values without leaking invalid dates", () => {
    expect(formatPickerValue(dayjs().hour(9).minute(5), "HH:mm")).toBe("09:05");
    expect(formatPickerValue(dayjs("not-a-date"), "HH:mm")).toBe("");
    expect(formatPickerValue(null, "HH:mm")).toBe("");
  });

  it("starts empty time picker selections at exact hours", () => {
    const referenceDate = getTimePickerReferenceDate();

    expect(referenceDate.hour()).toBe(0);
    expect(referenceDate.minute()).toBe(0);
    expect(referenceDate.second()).toBe(0);
    expect(referenceDate.millisecond()).toBe(0);
  });

  it("parses time values on the stable picker reference day", () => {
    const parsed = parseTimeValue("22:20");

    expect(parsed?.format("YYYY-MM-DD HH:mm")).toBe("2000-01-01 22:20");
  });

  it("accepts evening picker values without clipping them to the current day", () => {
    expect(parseTimeValue("18:20")?.format("YYYY-MM-DD HH:mm")).toBe(
      "2000-01-01 18:20",
    );
    expect(parseTimeValue("23:59")?.format("YYYY-MM-DD HH:mm")).toBe(
      "2000-01-01 23:59",
    );
    expect(parseTimeValue("24:00")).toBeNull();
  });

  it("gives the pickers the UI language instead of English CANCEL/OK and DD.MM.YYYY", () => {
    expect(PICKER_LOCALE_TEXT.ru.cancelButtonLabel).toBe("Отмена");
    expect(PICKER_LOCALE_TEXT.de.cancelButtonLabel).toBe("Abbrechen");
    expect(PICKER_LOCALE_TEXT.ru.fieldDayPlaceholder?.({} as never)).toBe("ДД");
    expect(PICKER_LOCALE_TEXT.de.fieldDayPlaceholder?.({} as never)).toBe("TT");
    expect(PICKER_LOCALE_TEXT.ru.fieldYearPlaceholder?.({ digitAmount: 4 } as never)).toBe("ГГГГ");
  });

  it("gives a picker with its own language Ukrainian or English texts and calendar names", () => {
    expect(PICKER_LOCALE_TEXT.uk.fieldDayPlaceholder()).toBe("ДД");
    expect(PICKER_LOCALE_TEXT.uk.fieldYearPlaceholder({ digitAmount: 4 })).toBe("РРРР");
    expect(PICKER_LOCALE_TEXT.en.cancelButtonLabel).toBe("Cancel");
    // The month and weekday names come from the dayjs locale; English weeks start on Monday.
    expect(dayjs("2026-10-04").locale(PICKER_ADAPTER_LOCALE.uk).format("MMMM")).toBe("жовтень");
    expect(dayjs("2026-10-04").locale(PICKER_ADAPTER_LOCALE.en).format("MMMM")).toBe("October");
    expect(dayjs.Ls[PICKER_ADAPTER_LOCALE.en]?.weekStart).toBe(1);
  });

  it("names a date field by the text of its visible label, not by the field itself", () => {
    const labelText = "Срок выполнения";
    const field = { remove() {} };
    const clone = {
      querySelectorAll: () => [field],
      textContent: `  ${labelText}\n  `,
    };
    const label = { htmlFor: "", cloneNode: () => clone };
    const anchor = {
      closest: (selector: string) => (selector === "label" ? label : null),
      ownerDocument: { querySelectorAll: () => [] },
    };
    expect(pickerVisibleLabel(anchor as unknown as HTMLElement)).toBe(labelText);
    expect(pickerVisibleLabel(null)).toBeUndefined();
  });
});
