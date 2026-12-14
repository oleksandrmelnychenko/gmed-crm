import { AdapterDayjs } from "@mui/x-date-pickers/AdapterDayjs";
import type { DateBuilderReturnType, PickersTimezone } from "@mui/x-date-pickers/models";

import { berlinNowNaive } from "@/lib/app-time-zone";

export class AppAdapterDayjs extends AdapterDayjs {
  constructor(...args: ConstructorParameters<typeof AdapterDayjs>) {
    super(...args);
    const baseDate = this.date;
    this.date = <T extends string | null | undefined>(
      value?: T,
      timezone: PickersTimezone = "default",
    ): DateBuilderReturnType<T> =>
      value === undefined && (timezone === "default" || timezone === "system")
        ? (baseDate(berlinNowNaive(), timezone) as DateBuilderReturnType<T>)
        : baseDate(value, timezone);
  }
}
