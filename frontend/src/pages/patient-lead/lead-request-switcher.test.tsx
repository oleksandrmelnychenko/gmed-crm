import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

import type { LeadRequest } from "./lead-request-api";
import {
  LeadRequestSwitcher,
  flushAndSwitchRequest,
  requestPersonName,
  requestRoleLabel,
  requestSwitcherHeading,
} from "./lead-request-switcher";
import { LEAD_CABINET_LANGS, leadRequestText } from "./lead-request-text";

function makeRequest(options: {
  id: string;
  firstName: string;
  lastName: string;
  accessKind: "self" | "guardian";
  minor: boolean;
  custody?: "joint" | "sole_parent" | "guardian" | null;
  submittedAt?: string | null;
}): LeadRequest {
  return {
    lead_id: options.id,
    access_kind: options.accessKind,
    minor: options.minor,
    personal_data: {
      first_name: options.firstName,
      last_name: options.lastName,
    },
    representation: options.custody ? { custody: options.custody, representatives: [] } : undefined,
    submitted_at: options.submittedAt ?? null,
  } as unknown as LeadRequest;
}

const parentRequest = makeRequest({
  id: "lead-parent",
  firstName: "Synthetic",
  lastName: "Parent",
  accessKind: "self",
  minor: false,
});

const childRequest = makeRequest({
  id: "lead-child",
  firstName: "Synthetic",
  lastName: "Child",
  accessKind: "guardian",
  minor: true,
  custody: "joint",
});

describe("LeadRequestSwitcher", () => {
  it("renders nothing when only one request exists", () => {
    const html = renderToStaticMarkup(
      <LeadRequestSwitcher
        requests={[parentRequest]}
        selectedLeadId="lead-parent"
        text={leadRequestText("ru")}
        onSelect={() => undefined}
      />,
    );
    expect(html).toBe("");
  });

  it("renders clear 1-click parent and child cards while keeping exact tab aria-labels for E2E selectors", () => {
    const html = renderToStaticMarkup(
      <LeadRequestSwitcher
        requests={[parentRequest, childRequest]}
        selectedLeadId="lead-child"
        text={leadRequestText("ru")}
        onSelect={() => undefined}
      />,
    );

    expect(html).toContain('data-testid="lead-request-switcher"');
    expect(html).toContain("Переключить заявку: вы или ребёнок");
    expect(html).toContain('role="tablist"');
    expect(html).toContain('aria-label="Заявка для"');
    // Exact accessible tab names preserve Playwright `getByRole("tab", { name: "...", exact: true })`.
    expect(html).toContain('role="tab" aria-selected="false" aria-label="Synthetic Parent"');
    expect(html).toContain('role="tab" aria-selected="true" aria-label="Synthetic Child"');
    expect(html).toContain("Ваша заявка");
    expect(html).toContain("Ваш ребёнок");
    expect(html).toContain("Открыть");
  });

  it("uses appropriate headings and role badges for every cabinet language and guardianship kind", () => {
    const vormundChild = makeRequest({
      id: "lead-vormund",
      firstName: "Mia",
      lastName: "Muster",
      accessKind: "guardian",
      minor: true,
      custody: "guardian",
    });
    const representedAdult = makeRequest({
      id: "lead-adult",
      firstName: "Max",
      lastName: "Muster",
      accessKind: "guardian",
      minor: false,
    });
    const secondChild = makeRequest({
      id: "lead-child-2",
      firstName: "Leo",
      lastName: "Muster",
      accessKind: "guardian",
      minor: true,
      custody: "joint",
      submittedAt: "2026-12-01T10:00:00Z",
    });

    for (const { value } of LEAD_CABINET_LANGS) {
      const text = leadRequestText(value);
      expect(requestRoleLabel(parentRequest, text), value).toBe(text.requestSwitcher.roleOwn);
      expect(requestRoleLabel(childRequest, text), value).toBe(text.requestSwitcher.roleChild);
      expect(requestRoleLabel(vormundChild, text), value).toBe(text.requestSwitcher.roleVormundChild);
      expect(requestRoleLabel(representedAdult, text), value).toBe(text.requestSwitcher.roleRepresented);
      expect(requestSwitcherHeading([parentRequest, childRequest], text), value).toBe(
        text.requestSwitcher.headingSelfAndChild,
      );
      expect(requestSwitcherHeading([childRequest, secondChild], text), value).toBe(
        text.requestSwitcher.headingChildren,
      );
      expect(requestSwitcherHeading([vormundChild, representedAdult], text), value).toBe(
        text.requestSwitcher.headingGeneric,
      );
    }

    const html = renderToStaticMarkup(
      <LeadRequestSwitcher
        requests={[childRequest, secondChild]}
        selectedLeadId="lead-child"
        text={leadRequestText("de")}
        onSelect={() => undefined}
      />,
    );
    expect(html).toContain("Anfrage für Ihr Kind wählen");
    expect(html).toContain("Gesendet");
    expect(html).toContain("Öffnen");
    expect(requestPersonName(secondChild)).toBe("Leo Muster");
  });
});

describe("flushAndSwitchRequest", () => {
  it("flushes valid changes before switching requests", async () => {
    const events: string[] = [];
    const switched = await flushAndSwitchRequest({
      fromLeadId: "lead-child",
      toLeadId: "lead-parent",
      flushers: [
        {
          save: async () => {
            events.push("flushed");
            return true;
          },
        },
      ],
      isCurrent: () => true,
      onSwitch: (target) => events.push(`switch:${target}`),
    });
    expect(switched).toBe(true);
    expect(events).toEqual(["flushed", "switch:lead-parent"]);
  });

  it("still switches when a flusher returns false (incomplete/held/refused draft) or throws", async () => {
    const onSwitch = vi.fn();
    const switched = await flushAndSwitchRequest({
      fromLeadId: "lead-child",
      toLeadId: "lead-parent",
      flushers: [
        { save: async () => false },
        { save: async () => { throw new Error("network"); } },
      ],
      isCurrent: () => true,
      onSwitch,
    });
    expect(switched).toBe(true);
    expect(onSwitch).toHaveBeenCalledExactlyOnceWith("lead-parent");
  });

  it("does nothing when clicking the already-selected request", async () => {
    const save = vi.fn(async () => true);
    const onSwitch = vi.fn();
    const switched = await flushAndSwitchRequest({
      fromLeadId: "lead-child",
      toLeadId: "lead-child",
      flushers: [{ save }],
      isCurrent: () => true,
      onSwitch,
    });
    expect(switched).toBe(false);
    expect(save).not.toHaveBeenCalled();
    expect(onSwitch).not.toHaveBeenCalled();
  });

  it("cancels an older switch when a newer click supersedes it", async () => {
    let resolveFirst!: () => void;
    const firstSave = new Promise<boolean>((resolve) => {
      resolveFirst = () => resolve(true);
    });
    let currentToken = 1;
    const onSwitch = vi.fn();
    const pending = flushAndSwitchRequest({
      fromLeadId: "lead-a",
      toLeadId: "lead-b",
      flushers: [{ save: () => firstSave }],
      isCurrent: () => currentToken === 1,
      onSwitch,
    });
    // A newer click arrives before the first flush settles.
    currentToken = 2;
    resolveFirst();
    expect(await pending).toBe(false);
    expect(onSwitch).not.toHaveBeenCalled();
  });
});
