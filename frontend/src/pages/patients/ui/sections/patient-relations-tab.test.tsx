import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";

import { Tabs } from "@/components/ui/tabs";

import { PatientRelationsTab, localizeRelationNotes, relationDeleteConfirmText } from "./patient-relations-tab";

const authState = vi.hoisted(() => ({ role: null as string | null }));

vi.mock("@/lib/auth", () => ({
  useAuth: () => ({ user: authState.role ? { id: "u-1", role: authState.role } : null }),
  useOptionalAuthUser: () => (authState.role ? { id: "u-1", role: authState.role } : null),
}));

afterEach(() => {
  authState.role = null;
});

const noop = () => undefined;

function renderEmpty(canManageRelations: boolean) {
  return renderToStaticMarkup(
    <Tabs value="relations">
      <PatientRelationsTab
        canManageRelations={canManageRelations}
        formatDateTime={(value) => value ?? ""}
        l={(key) => key}
        onCreateRelation={noop}
        onDeleteRelation={noop}
        onEditRelation={noop}
        onOpenPatient={noop}
        relationTypeLabel={(value) => value}
        relations={[]}
        tabLoading={false}
      />
    </Tabs>,
  );
}

const relation = (overrides: Partial<Parameters<typeof PatientRelationsTab>[0]["relations"][number]> = {}) => ({
  id: "relation-1",
  related_patient_id: null,
  related_name: "Anna Muster",
  relation_type: "mother",
  is_emergency_contact: false,
  created_at: "2026-10-01T08:00:00Z",
  ...overrides,
});

function renderRows(
  relations: ReturnType<typeof relation>[],
  onNewRequestForPerson?: () => void,
  onLinkRelation?: () => void,
) {
  return renderToStaticMarkup(
    <Tabs value="relations">
      <PatientRelationsTab
        canManageRelations
        formatDateTime={(value) => value ?? ""}
        l={(key) => key}
        onCreateRelation={noop}
        onDeleteRelation={noop}
        onEditRelation={noop}
        onLinkRelation={onLinkRelation}
        onNewRequestForPerson={onNewRequestForPerson}
        onOpenPatient={noop}
        relationTypeLabel={(value) => value}
        relations={relations}
        tabLoading={false}
      />
    </Tabs>,
  );
}

function renderRowsAs(role: string, relations: ReturnType<typeof relation>[]) {
  authState.role = role;
  return renderRows(relations);
}

describe("new request for a relation", () => {
  it("offers the new request for a relation without an own record, and the patient for a linked one", () => {
    const html = renderRows([relation(), relation({ id: "relation-2", related_name: "Ben Muster", related_patient_id: "patient-2" })], noop);
    expect(html).toContain("Новая заявка для этого человека: Anna Muster");
    expect(html).not.toContain("Новая заявка для этого человека: Ben Muster");
    expect(html).toContain("patients_open_patient");
  });

  it("stays silent without the right to create leads", () => {
    const html = renderRows([relation()]);
    expect(html).not.toContain("Новая заявка для этого человека");
  });
});

describe("link suggestion (owner decision 2026-10-28)", () => {
  const suggested = relation({ link_suggestion: { patient_id: "patient-9", patient_pid: "P-20261028-0033", name: "Anna Muster" } });

  it("offers staff the patient with the same name and date of birth", () => {
    const html = renderRows([suggested], undefined, noop);
    expect(html).toContain("relation-link-suggestion");
    expect(html).toContain("P-20261028-0033 · Привязать");
  });

  it("offers nothing without the right to manage relations", () => {
    expect(renderRows([suggested])).not.toContain("relation-link-suggestion");
  });
});

describe("contact-only readers (owner decision 2026-12-19)", () => {
  const full = relation({
    related_patient_pid: "P-20261219-0007",
    phone: "+49 30 5550100",
    birth_date: "1980-05-02",
    citizenships: ["DE"],
    notes: "Zahlt bar",
  });
  const hidden = ["P-20261219-0007", "02.05.1980", "Zahlt bar"];

  it.each(["concierge", "interpreter", "teamlead_interpreter"])(
    "shows %s no PID, birth date, citizenship or notes column",
    (role) => {
      authState.role = role;
      const html = renderRows([full]);
      expect(html).toContain("Anna Muster");
      expect(html).toContain("+49 30 5550100");
      for (const text of hidden) expect(html).not.toContain(text);
    },
  );

  it("keeps every column for the other staff", () => {
    const html = renderRowsAs("patient_manager", [full]);
    for (const text of hidden) expect(html).toContain(text);
  });
});

describe("PatientRelationsTab", () => {
  it("offers the first relation from the empty state", () => {
    const html = renderEmpty(true);
    expect(html).toContain("patients_not_recorded_yet");
    expect(html).toMatch(/<button[^>]*>.*patients_new_relation<\/button>/);
  });

  it("keeps the empty state read-only without the manage permission", () => {
    const html = renderEmpty(false);
    expect(html).toContain("patients_not_recorded_yet");
    expect(html).not.toContain("patients_new_relation");
  });
});

describe("localizeRelationNotes", () => {
  it("translates the conversion labels and prints dates as DD.MM.YYYY (QA 2026-10-25, M F-1)", () => {
    const notes = ["Email: m@example.test", "Geburtsdatum: 1985-05-02", "Adresse: Hauptstr. 1"].join(String.fromCharCode(10));
    expect(localizeRelationNotes(notes, "ru")).toBe(
      ["Электронная почта: m@example.test", "Дата рождения: 02.05.1985", "Адрес: Hauptstr. 1"].join(String.fromCharCode(10)),
    );
    expect(localizeRelationNotes(notes, "de")).toContain("Geburtsdatum: 02.05.1985");
    expect(localizeRelationNotes(null, "ru")).toBe("");
  });
});

describe("relationDeleteConfirmText (QA T6-20)", () => {
  it("names the person and warns when it is the payer", () => {
    const payer = relation({ related_display_name: "Max Payer", is_default_payer: true });
    expect(relationDeleteConfirmText(payer, "ru")).toEqual({
      title: "Удалить связь с «Max Payer»?",
      message: "«Max Payer» — плательщик. Без этой связи счета будут выставляться самому пациенту.",
    });
    expect(relationDeleteConfirmText(payer, "de").message).toContain("Rechnungen an den Patienten selbst");
  });

  it("asks plainly for anyone else", () => {
    const text = relationDeleteConfirmText(relation(), "de");
    expect(text.title).toBe("Verbindung zu «Anna Muster» löschen?");
    expect(text.message).not.toContain("Zahler");
  });
});
