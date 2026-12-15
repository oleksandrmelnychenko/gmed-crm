import { useCallback, useContext, useEffect, useLayoutEffect, useRef, useState, type FocusEvent, type ReactNode } from "react";

import { appDateKey } from "@/lib/app-time-zone";

import { AutosaveFlushContext, StepRefusedEntryContext, type AutosaveFlush } from "./lead-request-parts";

type DateRefusalText = {
  invalid: string;
  future: string;
  past: string;
  after: (date: string) => string;
  before: (date: string) => string;
};

const TEXT: Record<"de" | "ru" | "uk" | "en", DateRefusalText> = {
  de: {
    invalid: "Dieses Datum gibt es nicht oder es ist unvollständig. Bitte prüfen Sie Tag, Monat und Jahr.",
    future: "Das Datum darf nicht in der Zukunft liegen.",
    past: "Das Datum darf nicht in der Vergangenheit liegen.",
    after: (date) => `Das Datum darf nicht nach dem ${date} liegen.`,
    before: (date) => `Das Datum darf nicht vor dem ${date} liegen.`,
  },
  ru: {
    invalid: "Такой даты нет, или дата введена не полностью. Проверьте день, месяц и год.",
    future: "Дата не может быть в будущем.",
    past: "Дата не может быть в прошлом.",
    after: (date) => `Дата не может быть позже ${date}.`,
    before: (date) => `Дата не может быть раньше ${date}.`,
  },
  uk: {
    invalid: "Такої дати немає, або дату введено не повністю. Перевірте день, місяць і рік.",
    future: "Дата не може бути в майбутньому.",
    past: "Дата не може бути в минулому.",
    after: (date) => `Дата не може бути пізніше ніж ${date}.`,
    before: (date) => `Дата не може бути раніше ніж ${date}.`,
  },
  en: {
    invalid: "This date does not exist or is incomplete. Please check the day, month and year.",
    future: "The date cannot be in the future.",
    past: "The date cannot be in the past.",
    after: (date) => `The date cannot be later than ${date}.`,
    before: (date) => `The date cannot be earlier than ${date}.`,
  },
};

function textOf(lang: string): DateRefusalText {
  return lang === "de" || lang === "uk" || lang === "en" ? TEXT[lang] : TEXT.ru;
}

function shown(dateKey: string): string {
  const [year, month, day] = dateKey.split("-");
  return year && month && day ? `${day}.${month}.${year}` : dateKey;
}

export type DateLimits = { min?: string; max?: string };

const EMPTY_LIMITS: DateLimits = {};
const ISO_DATE_RE = /^\d{4}-\d{2}-\d{2}$/;
const DATE_SECTIONS = '[role="spinbutton"], [data-slot="picker-sections"]';

export function dateRefusalMessage(lang: string, reason: string, limits: DateLimits = EMPTY_LIMITS, today: string = appDateKey()): string {
  const text = textOf(lang);
  if (reason === "maxDate" || reason === "disableFuture") {
    return !limits.max || limits.max === today ? text.future : text.after(shown(limits.max));
  }
  if (reason === "minDate" || reason === "disablePast") {
    return !limits.min || limits.min === today ? text.past : text.before(shown(limits.min));
  }
  return text.invalid;
}

export function dateRangeMessage(lang: string, value: string, limits: DateLimits, today: string = appDateKey()): string | undefined {
  if (!ISO_DATE_RE.test(value)) return undefined;
  if (limits.max && value > limits.max) return dateRefusalMessage(lang, "maxDate", limits, today);
  if (limits.min && value < limits.min) return dateRefusalMessage(lang, "minDate", limits, today);
  return undefined;
}

export function DateRefusal({
  lang,
  value,
  limits,
  children,
}: {
  lang: string;
  value: string;
  limits?: DateLimits;
  children: (refusal: ReturnType<typeof useDateRefusal>) => ReactNode;
}) {
  return <>{children(useDateRefusal(lang, value, limits))}</>;
}

export function useDateRefusal(lang: string, value: string, limits?: DateLimits) {
  const resolvedLimits = limits ?? EMPTY_LIMITS;
  const resetKey = `${lang}\0${value}`;
  const [state, setState] = useState<{ key: string; reason: string | null; left: boolean }>(() => ({
    key: resetKey,
    reason: null,
    left: false,
  }));
  const reason = state.key === resetKey ? state.reason : null;
  const left = state.key === resetKey ? state.left : false;
  const reasonRef = useRef<string | null>(reason);
  useLayoutEffect(() => {
    reasonRef.current = reason;
  }, [reason]);
  const flushers = useContext(AutosaveFlushContext);
  useEffect(() => {
    const flush: AutosaveFlush = {
      save: () => {
        if (reasonRef.current !== null) {
          setState((current) => ({ ...current, left: true }));
        }
        return Promise.resolve(reasonRef.current === null);
      },
      version: () => undefined,
    };
    flushers?.add(flush);
    return () => { flushers?.delete(flush); };
  }, [flushers]);
  const message = reason !== null && left ? dateRefusalMessage(lang, reason, resolvedLimits) : undefined;
  const reportRefused = useContext(StepRefusedEntryContext);
  const refusalKey = useRef({});
  const refusalShown = message !== undefined;
  useEffect(() => {
    if (!reportRefused) return;
    const key = refusalKey.current;
    reportRefused(key, refusalShown);
    return () => reportRefused(key, false);
  }, [reportRefused, refusalShown]);
  const onBlur = useCallback((event: FocusEvent<HTMLElement>) => {
    const next = event.relatedTarget;
    const typing = next instanceof Element && event.currentTarget.contains(next) && next.closest(DATE_SECTIONS) !== null;
    if (typing) return;
    setState((current) => (
      current.key === resetKey
        ? (current.left ? current : { ...current, left: true })
        : { key: resetKey, reason: null, left: true }
    ));
  }, [resetKey]);
  const onPickerValidation = useCallback((next: string | null) => {
    reasonRef.current = next;
    setState((current) => ({
      key: resetKey,
      reason: next,
      left: next === null ? false : (current.key === resetKey ? current.left : false),
    }));
  }, [resetKey]);
  return {
    message,
    onPickerValidation,
    wrap: (input: ReactNode) => (
      <span className="contents" data-cabinet-invalid={message ? "true" : undefined} onBlur={onBlur}>
        {input}
      </span>
    ),
  };
}
