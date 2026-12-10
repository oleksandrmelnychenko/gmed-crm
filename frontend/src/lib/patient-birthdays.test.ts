import { describe, expect, it } from "vitest";

import { notificationCopyFromFacts } from "./notification-copy";
import { birthdayAgeOn, msUntilNextBerlinDay } from "./patient-birthdays";

describe("birthdayAgeOn", () => {
  it("matches month and day and gives the new age", () => {
    expect(birthdayAgeOn("1980-12-10", "2026-12-10")).toBe(46);
    expect(birthdayAgeOn("2020-12-10", "2026-12-10")).toBe(6);
    expect(birthdayAgeOn("1980-12-11", "2026-12-10")).toBeNull();
    expect(birthdayAgeOn("1980-11-10", "2026-12-10")).toBeNull();
  });

  it("is no birthday on the day of birth or without a full date", () => {
    expect(birthdayAgeOn("2026-12-10", "2026-12-10")).toBeNull();
    expect(birthdayAgeOn(null, "2026-12-10")).toBeNull();
    expect(birthdayAgeOn("1980-12", "2026-12-10")).toBeNull();
    expect(birthdayAgeOn("1980-12-10T00:00:00Z", "2026-12-10")).toBeNull();
  });

  it("shows 29 February on 28 February in years without it", () => {
    expect(birthdayAgeOn("2024-02-29", "2027-02-28")).toBe(3);
    expect(birthdayAgeOn("2024-02-29", "2027-03-01")).toBeNull();
    expect(birthdayAgeOn("2024-02-29", "2028-02-28")).toBeNull();
    expect(birthdayAgeOn("2024-02-29", "2028-02-29")).toBe(4);
  });
});

describe("msUntilNextBerlinDay", () => {
  it("waits until just after Berlin midnight", () => {
    // 10.12.2026 23:59:00 Berlin (UTC+1).
    expect(msUntilNextBerlinDay(new Date("2026-12-10T22:59:00Z"))).toBe(63_000);
    // 27.03.2027 23:00 Berlin (UTC+1); midnight is still winter time.
    expect(msUntilNextBerlinDay(new Date("2027-03-27T22:00:00Z"))).toBe(3_603_000);
  });
});

describe("birthday notice", () => {
  it("names the patient and the age in RU and DE", () => {
    const item = {
      kind: "patient_birthday",
      title: "Birthday: Anna Muster (46)",
      body: null,
      params: { patient_name: "Anna Muster", age: 46, birth_date: "1980-12-10" },
    };
    expect(notificationCopyFromFacts(item, "ru")?.title).toBe("День рождения: Anna Muster (46)");
    expect(notificationCopyFromFacts(item, "de")?.title).toBe("Geburtstag: Anna Muster (46)");
  });
});
