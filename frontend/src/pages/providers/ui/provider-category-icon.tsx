import { createElement } from "react";
import {
  Ambulance,
  Building2,
  Car,
  Coffee,
  Dumbbell,
  Hotel,
  Landmark,
  Plane,
  Sparkles,
  Stethoscope,
  Truck,
  Utensils,
  Wine,
  type LucideIcon,
} from "lucide-react";

export function providerCategoryIcon(
  providerType: string | null | undefined,
  categoryKey: string | null | undefined,
): LucideIcon {
  if (providerType === "medical") return Stethoscope;

  const key = (categoryKey ?? "").toLowerCase();
  const has = (...needles: string[]) => needles.some((needle) => key.includes(needle));

  if (has("hotel", "lodging")) return Hotel;
  if (has("cafe", "kaffee", "кафе", "кафе́")) return Coffee;
  if (has("restaurant", "catering", "gastronomy", "nutrition")) return Utensils;
  if (has("aviation", "airport", "flight")) return Plane;
  if (has("medical_ground", "ambulance")) return Ambulance;
  if (has("chauffeur", "car_rental", "ground_transport", "transport", "vehicle")) return Car;
  if (has("logistics")) return Truck;
  if (has("spa", "wellness")) return Sparkles;
  if (has("sport")) return Dumbbell;
  if (has("nightclub", "adult", "entertainment")) return Wine;
  if (has("culture")) return Landmark;
  return Building2;
}

export function ProviderCategoryIcon({
  providerType,
  categoryKey,
  className,
}: {
  providerType?: string | null;
  categoryKey?: string | null;
  className?: string;
}) {
  return createElement(providerCategoryIcon(providerType, categoryKey), { className });
}
