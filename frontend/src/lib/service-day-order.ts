/**
 * Positions by the day they were rendered, the earliest first, whatever the
 * service; those without a day stay at the end in their given order. The
 * printed invoice follows the same rule (`printed_order` in `line_dates.rs`).
 */
export function byServiceDay<T>(
  rows: readonly T[],
  dayOf: (row: T) => { service_date?: string | null; service_date_to?: string | null } | null | undefined,
): T[] {
  return rows
    .map((row) => {
      const days = dayOf(row);
      const day = days?.service_date || null;
      return { row, key: day === null ? null : `${day} ${days?.service_date_to ?? ""}` };
    })
    .sort((left, right) => {
      if (left.key === right.key) return 0;
      if (left.key === null) return 1;
      if (right.key === null) return -1;
      return left.key < right.key ? -1 : 1;
    })
    .map(({ row }) => row);
}
