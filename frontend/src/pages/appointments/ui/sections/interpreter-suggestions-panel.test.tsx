import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import { InterpreterSuggestionsPanel } from "./interpreter-suggestions-panel";

describe("InterpreterSuggestionsPanel", () => {
  it("renders history, feedback, and language unknown without blocking", () => {
    const html = renderToStaticMarkup(
      <InterpreterSuggestionsPanel
        suggestions={[
          {
            interpreter_id: "int-1",
            interpreter_name: "Iryna Interpreter",
            role: "interpreter",
            preference: "preferred",
            language_status: "language unknown",
            languages: [],
            previous_appointment_count: 4,
            completed_appointment_count: 3,
            approved_report_count: 2,
            total_report_hours: "6.5",
            average_feedback_score: 4.9,
            last_worked_at: "2026-04-20",
            score: 188,
            reasons: ["preferred for this patient", "worked before", "high feedback"],
          },
        ]}
      />,
    );

    expect(html).toContain("Iryna Interpreter");
    expect(html).toContain("Работал ранее");
    expect(html).toContain("Высокая оценка");
    expect(html).toContain("Язык неизвестен");
  });

  it("never recommends an interpreter who is busy at that time", () => {
    const base = {
      role: "interpreter",
      preference: "neutral" as const,
      language_status: "language listed",
      languages: [],
      previous_appointment_count: 0,
      completed_appointment_count: 0,
      approved_report_count: 0,
      total_report_hours: "0",
      average_feedback_score: null,
      last_worked_at: null,
      reasons: ["available interpreter"],
    };
    const html = renderToStaticMarkup(
      <InterpreterSuggestionsPanel
        suggestions={[
          { ...base, interpreter_id: "busy", interpreter_name: "Busy Interpreter", score: 70, is_busy: true },
          { ...base, interpreter_id: "free", interpreter_name: "Free Interpreter", score: 10 },
        ]}
        history={[
          {
            interpreter_id: "free",
            interpreter_name: "Free Interpreter",
            role: "interpreter",
            preference: "neutral",
            appointment_count: 1,
            completed_appointment_count: 1,
            approved_report_count: 0,
            total_report_hours: "0",
            average_feedback_score: null,
            feedback_count: 0,
            last_appointment_date: "2027-04-28",
          },
        ]}
      />,
    );

    expect(html).toContain("Рекомендуется сейчас: Free Interpreter");
    expect(html).toContain("Занят в это время");
    expect(html).toContain("Языка пациента нет в списке");
    expect(html).not.toContain("Неизвестное значение");
    expect(html).toContain("28.04.2027");
    expect(html).not.toContain("2027-04-28");
  });

  it("never recommends an interpreter who declined this appointment (QA T2-05)", () => {
    const base = {
      role: "interpreter",
      preference: "neutral" as const,
      language_status: "language listed",
      languages: [],
      previous_appointment_count: 0,
      completed_appointment_count: 0,
      approved_report_count: 0,
      total_report_hours: "0",
      average_feedback_score: null,
      last_worked_at: null,
      reasons: ["available interpreter"],
    };
    const html = renderToStaticMarkup(
      <InterpreterSuggestionsPanel
        suggestions={[
          { ...base, interpreter_id: "no", interpreter_name: "Declining Interpreter", score: 90, declined: true },
          { ...base, interpreter_id: "yes", interpreter_name: "Other Interpreter", score: 5 },
        ]}
      />,
    );

    expect(html).toContain("Рекомендуется сейчас: Other Interpreter");
    expect(html).toContain("Отказался от приёма");
  });

  it("renders preference controls and patient interpreter history", () => {
    const html = renderToStaticMarkup(
      <InterpreterSuggestionsPanel
        suggestions={[]}
        history={[
          {
            interpreter_id: "int-1",
            interpreter_name: "Iryna Interpreter",
            role: "interpreter",
            preference: "avoid",
            preference_note: "Patient requested a different interpreter",
            appointment_count: 2,
            completed_appointment_count: 1,
            approved_report_count: 1,
            total_report_hours: "3",
            average_feedback_score: null,
            feedback_count: 0,
            last_appointment_date: "2026-04-10",
          },
        ]}
        onSetPreference={() => undefined}
      />,
    );

    expect(html).toContain("История переводчиков для этого пациента");
    expect(html).toContain("Избегать");
    expect(html).toContain("Patient requested a different interpreter");
  });
});
