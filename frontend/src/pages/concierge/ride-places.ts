export type RidePlaceKind = "airport" | "hotel" | "clinic";

export type RidePlace = {
  id: string;
  kind: RidePlaceKind;
  name: string;
  address_street?: string | null;
  address_zip?: string | null;
  address_city?: string | null;
};

export const RIDE_PLACE_KINDS: readonly RidePlaceKind[] = ["airport", "hotel", "clinic"];

/** Airports rarely stand in the partner list, and everybody flies through them. */
const GERMAN_AIRPORTS = [
  "Berlin Brandenburg (BER)", "Bremen (BRE)", "Dortmund (DTM)", "Dresden (DRS)", "Düsseldorf (DUS)",
  "Frankfurt am Main (FRA)", "Hamburg (HAM)", "Hannover (HAJ)", "Köln/Bonn (CGN)", "Leipzig/Halle (LEJ)",
  "München (MUC)", "Nürnberg (NUE)", "Stuttgart (STR)",
];

/** The partner list with the German airports in front of its own. */
export function withAirports(places: readonly RidePlace[]): RidePlace[] {
  return [
    ...GERMAN_AIRPORTS.map((name) => ({ id: `airport:${name}`, kind: "airport" as const, name: `Flughafen ${name}` })),
    ...places,
  ];
}

/** «Hotel Adlon, Unter den Linden 77, 10117 Berlin». */
export function ridePlaceText(place: Omit<RidePlace, "id" | "kind">): string {
  const town = [place.address_zip, place.address_city].map((part) => part?.trim()).filter(Boolean).join(" ");
  return [place.name.trim(), place.address_street?.trim(), town].filter(Boolean).join(", ").slice(0, 500);
}
