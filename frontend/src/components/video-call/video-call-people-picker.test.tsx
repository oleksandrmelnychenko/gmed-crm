import type { ComponentProps } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

import type { CallablePerson } from "@/lib/video-call/api";
import { videoCallStaffTexts } from "@/lib/video-call/texts";
import type { PickedPerson } from "@/pages/video-calls/model";

import { VideoCallPeoplePickerView } from "./video-call-people-picker";

/** Synthetic people only. */
const COLLEAGUES: CallablePerson[] = ["1", "2", "3", "4", "5", "6"].map((n) => ({
  id: `u-${n}`,
  name: `Kollegin ${n}`,
  role: "billing",
  is_staff: true,
}));
const FAMILY: CallablePerson = {
  id: "u-family",
  name: "Probe Elternteil",
  role: "patient",
  is_staff: false,
  shared_patients: [
    { id: "p-uuid-1", name: "Probe Kind Eins", patient_id: "P-0001" },
    { id: "p-uuid-2", name: "Probe Kind Zwei", patient_id: "P-0002" },
  ],
};
const SINGLE: CallablePerson = {
  id: "u-single",
  name: "Probe Patientin",
  role: "patient",
  is_staff: false,
  shared_patients: [{ id: "p-uuid-3", name: "Probe Patientin", patient_id: "P-0003" }],
};

const pick = (person: CallablePerson): PickedPerson => ({ userId: person.id, isPortal: !person.is_staff, patientId: null });

function render(overrides: Partial<ComponentProps<typeof VideoCallPeoplePickerView>> = {}) {
  return renderToStaticMarkup(
    <VideoCallPeoplePickerView
      mode="many"
      texts={videoCallStaffTexts("ru")}
      lang="ru"
      people={[...COLLEAGUES, FAMILY, SINGLE]}
      selected={[]}
      refused={[]}
      patientRequired={false}
      search=""
      submitLabel="Позвонить"
      busy={false}
      onSearch={vi.fn()}
      onToggle={vi.fn()}
      onPatient={vi.fn()}
      onSubmit={vi.fn()}
      {...overrides}
    />,
  );
}

/** The `<input type="checkbox">` of the row named `name`. */
function checkboxOf(html: string, name: string): string {
  const row = new RegExp(`<label[^>]*>(?:(?!</label>).)*?${name}(?:(?!</label>).)*</label>`, "s").exec(html)?.[0] ?? "";
  return /<input[^>]*type="checkbox"[^>]*>/.exec(row)?.[0] ?? "";
}

function submitButton(html: string, label: string): string {
  return new RegExp(`<button[^>]*>(?:(?!</button>).)*${label}(?:(?!</button>).)*</button>`, "s").exec(html)?.[0] ?? "";
}

describe("VideoCallPeoplePickerView", () => {
  it("a_portal_login_with_two_patients_asks_which_patient", () => {
    const unticked = render();
    expect(unticked).not.toContain('aria-label="Пациент"');

    const ticked = render({ selected: [pick(FAMILY)] });
    expect(ticked).toContain('aria-label="Пациент"');
    expect(ticked).not.toContain('aria-invalid="true"');

    const required = render({ selected: [pick(FAMILY)], patientRequired: true });
    expect(required).toContain('aria-invalid="true"');

    // One shared patient: nothing to choose.
    expect(render({ selected: [pick(SINGLE)] })).not.toContain('aria-label="Пациент"');
  });

  it("a_refused_person_is_marked_in_words", () => {
    const html = render({ selected: [pick(COLLEAGUES[0]!), pick(FAMILY)], refused: [FAMILY.id] });
    expect(html.match(/Нельзя позвонить/g)?.length).toBe(1);
    const row = new RegExp(`<label[^>]*>(?:(?!</label>).)*Probe Elternteil(?:(?!</label>).)*</label>`, "s").exec(html)?.[0] ?? "";
    expect(row).toContain("Нельзя позвонить");
    expect(render()).not.toContain("Нельзя позвонить");
  });

  it("the_sixth_person_cannot_be_ticked", () => {
    const html = render({ selected: COLLEAGUES.slice(0, 5).map(pick) });
    for (const person of COLLEAGUES.slice(0, 5)) {
      const box = checkboxOf(html, person.name);
      expect(box).toContain("checked");
      expect(box).not.toMatch(/\sdisabled=""/);
    }
    expect(checkboxOf(html, "Kollegin 6")).toMatch(/\sdisabled=""/);
    expect(checkboxOf(html, "Probe Elternteil")).toMatch(/\sdisabled=""/);
  });

  it("a_second_portal_login_cannot_be_ticked", () => {
    const html = render({ selected: [pick(SINGLE)] });
    expect(checkboxOf(html, "Probe Elternteil")).toMatch(/\sdisabled=""/);
    expect(checkboxOf(html, "Kollegin 1")).not.toMatch(/\sdisabled=""/);
    // Role words, not codes.
    expect(html).toContain("Бухгалтерия");
    expect(html).toContain("Поиск");
  });

  it("the_call_button_is_filled_and_disabled_without_a_choice", () => {
    const empty = submitButton(render(), "Позвонить");
    expect(empty).toContain('data-variant="default"');
    expect(empty).toMatch(/\sdisabled=""/);

    const chosen = submitButton(render({ selected: [pick(COLLEAGUES[0]!)] }), "Позвонить");
    expect(chosen).toContain('data-variant="default"');
    expect(chosen).not.toMatch(/\sdisabled=""/);

    const busy = submitButton(render({ selected: [pick(COLLEAGUES[0]!)], busy: true }), "Позвонить");
    expect(busy).toMatch(/\sdisabled=""/);
  });
});
