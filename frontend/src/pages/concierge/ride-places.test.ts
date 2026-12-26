import { describe, expect, it } from "vitest";

import { ridePlaceText, withAirports } from "./ride-places";

describe("places of a ride", () => {
  it("writes the name with the address it has", () => {
    expect(ridePlaceText({ name: "Hotel Adlon", address_street: "Unter den Linden 77", address_zip: "10117", address_city: "Berlin" }))
      .toBe("Hotel Adlon, Unter den Linden 77, 10117 Berlin");
    expect(ridePlaceText({ name: "Pension", address_street: null, address_city: "Berlin" })).toBe("Pension, Berlin");
  });

  it("always offers the airports", () => {
    const places = withAirports([{ id: "h", kind: "hotel", name: "Adlon" }]);
    expect(places.some((place) => place.kind === "airport" && ridePlaceText(place) === "Flughafen Berlin Brandenburg (BER)")).toBe(true);
    expect(places.at(-1)?.id).toBe("h");
  });
});
