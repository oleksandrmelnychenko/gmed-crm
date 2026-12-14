import { ArrowLeft, Lock } from "lucide-react";
import { memo, useEffect, useMemo, useRef, useState } from "react";
import { useParams, useSearchParams } from "react-router-dom";

import { StaffLink } from "@/components/staff-link";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import {
  ORDER_WORKSPACE_SECTIONS,
  type OrderSectionGroup,
  type OrderSectionKey,
  orderSectionGroupLabel,
  orderSectionLabel,
  normalizeOrderSectionKey,
} from "@/pages/orders/sections";

export const ORDER_LOADED_EVENT = "gmed:order-loaded";
export const ORDER_NAV_REQUEST_EVENT = "gmed:order-nav-request";
export const ORDER_PHASE_CHANGED_EVENT = "gmed:order-phase-changed";

export type OrderLoadedDetail = {
  orderId: string;
  phase: string;
  partialRead: boolean;
};

const GROUP_ORDER: readonly OrderSectionGroup[] = [
  "context",
  "workflow",
  "commercial",
];

const ORDER_PHASE_ORDER = [
  "discovery",
  "intake",
  "execution",
  "closure",
  "followup",
] as const;

type OrderPhase = (typeof ORDER_PHASE_ORDER)[number];

const ORDER_PHASE_INDEX = new Map<string, number>(
  ORDER_PHASE_ORDER.map((phase, index) => [phase, index]),
);

const PHASE_LABEL_KEY: Record<OrderPhase, string> = {
  discovery: "orders_bedarfsklarung",
  intake: "orders_aufnahme",
  execution: "orders_durchfuhrung",
  closure: "orders_abschluss",
  followup: "orders_nachsorge",
};

const SECTION_PHASE: Partial<Record<OrderSectionKey, OrderPhase>> = {};

type GroupedOrderSection = {
  group: OrderSectionGroup;
  items: Array<(typeof ORDER_WORKSPACE_SECTIONS)[number]>;
};

function groupOrderSections(
  sections: ReadonlyArray<(typeof ORDER_WORKSPACE_SECTIONS)[number]>,
): GroupedOrderSection[] {
  const byGroup = new Map<OrderSectionGroup, Array<(typeof ORDER_WORKSPACE_SECTIONS)[number]>>();
  for (const item of sections) {
    const bucket = byGroup.get(item.group);
    if (bucket) bucket.push(item);
    else byGroup.set(item.group, [item]);
  }
  const grouped: GroupedOrderSection[] = [];
  for (const group of GROUP_ORDER) {
    const items = byGroup.get(group);
    if (items && items.length > 0) {
      grouped.push({ group, items });
    }
  }
  return grouped;
}

const GROUPED_ALL_SECTIONS = groupOrderSections(ORDER_WORKSPACE_SECTIONS);
const FLAT_ALL_SECTIONS = GROUPED_ALL_SECTIONS.flatMap((group) => group.items);
const GROUPED_PARTIAL_SECTIONS = groupOrderSections(
  ORDER_WORKSPACE_SECTIONS.filter((item) => item.key === "overview"),
);
const FLAT_PARTIAL_SECTIONS = GROUPED_PARTIAL_SECTIONS.flatMap((group) => group.items);

export type OrderWorkspaceNavContext = {
  patient?: string | null;
  provider?: string | null;
  doctor?: string | null;
  taxonomy?: string | null;
};

type OrderNavState = {
  orderId: string;
  phase: string | null;
  partialRead: boolean;
};

const EMPTY_ORDER_NAV_STATE: OrderNavState = {
  orderId: "",
  phase: null,
  partialRead: false,
};

export function OrderWorkspaceNav({ mobile = false }: { mobile?: boolean }) {
  const { orderId } = useParams<{ orderId: string }>();
  const [searchParams] = useSearchParams();
  const currentSection = normalizeOrderSectionKey(searchParams.get("section"));
  const patient = searchParams.get("patient");
  const provider = searchParams.get("provider");
  const doctor = searchParams.get("doctor");
  const taxonomy = searchParams.get("taxonomy");
  const [navState, setNavState] = useState<OrderNavState>(EMPTY_ORDER_NAV_STATE);

  useEffect(() => {
    if (!orderId) return;

    const handleLoaded = (event: Event) => {
      const detail = (event as CustomEvent<OrderLoadedDetail>).detail;
      if (detail?.orderId !== orderId) return;
      setNavState((current) =>
        current.orderId === orderId &&
        current.phase === detail.phase &&
        current.partialRead === detail.partialRead
          ? current
          : {
              orderId,
              phase: detail.phase,
              partialRead: detail.partialRead,
            },
      );
    };
    const handlePhaseChange = (event: Event) => {
      const detail = (event as CustomEvent<{ orderId?: string; phase?: string }>).detail;
      if (detail?.orderId === orderId && detail.phase) {
        const nextPhase = detail.phase;
        setNavState((current) =>
          current.orderId === orderId && current.phase === nextPhase
            ? current
            : {
                orderId,
                phase: nextPhase,
                partialRead: current.orderId === orderId ? current.partialRead : false,
              },
        );
      }
    };
    window.addEventListener(ORDER_LOADED_EVENT, handleLoaded);
    window.addEventListener(ORDER_PHASE_CHANGED_EVENT, handlePhaseChange);
    window.dispatchEvent(
      new CustomEvent(ORDER_NAV_REQUEST_EVENT, { detail: { orderId } }),
    );

    return () => {
      window.removeEventListener(ORDER_LOADED_EVENT, handleLoaded);
      window.removeEventListener(ORDER_PHASE_CHANGED_EVENT, handlePhaseChange);
    };
  }, [orderId]);

  const context = useMemo<OrderWorkspaceNavContext>(
    () => ({ patient, provider, doctor, taxonomy }),
    [doctor, patient, provider, taxonomy],
  );

  if (!orderId) return null;

  const orderPhase = navState.orderId === orderId ? navState.phase : null;
  const partialRead = navState.orderId === orderId ? navState.partialRead : false;

  return (
    <OrderWorkspaceNavView
      orderId={orderId}
      mobile={mobile}
      currentSection={currentSection}
      context={context}
      orderPhase={orderPhase}
      partialRead={partialRead}
    />
  );
}

export const OrderWorkspaceNavView = memo(function OrderWorkspaceNavView({
  orderId,
  mobile = false,
  currentSection,
  context,
  orderPhase,
  partialRead,
}: {
  orderId: string;
  mobile?: boolean;
  currentSection: OrderSectionKey;
  context: OrderWorkspaceNavContext;
  orderPhase: string | null;
  partialRead: boolean;
}) {
  const { t, lang } = useLang();
  const mobileStripRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!mobile) return;
    const strip = mobileStripRef.current;
    const chip = strip?.querySelector<HTMLElement>('a[aria-current="page"]');
    if (!strip || !chip) return;
    const reveal = () => {
      const stripRect = strip.getBoundingClientRect();
      const chipRect = chip.getBoundingClientRect();
      strip.scrollLeft +=
        chipRect.left - stripRect.left - (strip.clientWidth - chipRect.width) / 2;
    };
    reveal();
    let active = true;
    const revealIfActive = () => {
      if (active) reveal();
    };
    void document.fonts?.ready.then(revealIfActive);
    const timer = window.setTimeout(revealIfActive, 2000);
    const observer =
      typeof ResizeObserver === "undefined" ? null : new ResizeObserver(revealIfActive);
    observer?.observe(strip);
    strip.querySelectorAll("a").forEach((item) => observer?.observe(item));
    return () => {
      active = false;
      window.clearTimeout(timer);
      observer?.disconnect();
    };
  }, [mobile, currentSection]);

  const baseParams = useMemo(() => {
    const params = new URLSearchParams();
    if (context.patient) params.set("patient", context.patient);
    if (context.provider) params.set("provider", context.provider);
    if (context.doctor) params.set("doctor", context.doctor);
    if (context.taxonomy) params.set("taxonomy", context.taxonomy);
    return params.toString();
  }, [context.doctor, context.patient, context.provider, context.taxonomy]);

  function buildSectionLink(sectionKey: string) {
    if (sectionKey === "overview") {
      return baseParams ? `/orders/${orderId}?${baseParams}` : `/orders/${orderId}`;
    }
    const sectionParam = `section=${encodeURIComponent(sectionKey)}`;
    return baseParams
      ? `/orders/${orderId}?${baseParams}&${sectionParam}`
      : `/orders/${orderId}?${sectionParam}`;
  }

  const backHref = context.patient
    ? `/patients/${context.patient}?tab=orders`
    : "/orders";
  const backLabel = context.patient ? t.patients_col_patient : t.orders_title;

  const phaseIndex = orderPhase ? (ORDER_PHASE_INDEX.get(orderPhase) ?? -1) : -1;
  const phaseTitle = (phase: OrderPhase) => t.uiText[PHASE_LABEL_KEY[phase]] ?? phase;
  const notReachedPhase = (sectionKey: OrderSectionKey): OrderPhase | null => {
    const phase = SECTION_PHASE[sectionKey];
    if (!phase || phaseIndex < 0) return null;
    return phaseIndex >= (ORDER_PHASE_INDEX.get(phase) ?? -1) ? null : phase;
  };
  const notReachedTitle = (phase: OrderPhase) =>
    lang === "de"
      ? `Öffnet sich in der Phase „${phaseTitle(phase)}“`
      : `Откроется на этапе «${phaseTitle(phase)}»`;

  const groupedSections = partialRead ? GROUPED_PARTIAL_SECTIONS : GROUPED_ALL_SECTIONS;
  const flatSections = partialRead ? FLAT_PARTIAL_SECTIONS : FLAT_ALL_SECTIONS;

  if (mobile) {
    return (
      <nav aria-label={t.orders_title} data-workspace-rail="order-mobile" className="mb-3 min-w-0 rounded-lg border border-border/70 bg-card p-2 lg:hidden">
        <StaffLink to={backHref} className="mb-2 inline-flex min-h-9 items-center gap-1.5 rounded-md px-2 py-1 text-xs text-muted-foreground hover:text-foreground pointer-coarse:min-h-11">
          <ArrowLeft aria-hidden className="size-3.5" />{backLabel}
        </StaffLink>
        <div ref={mobileStripRef} className="flex gap-1 overflow-x-auto overscroll-x-contain [-webkit-overflow-scrolling:touch] pb-1">
          {flatSections.map(item => {
            const isActive = currentSection === item.key;
            const lockedPhase = notReachedPhase(item.key);
            const Icon = item.icon;
            return (
              <StaffLink
                key={item.key}
                replace
                to={buildSectionLink(item.key)}
                data-workspace-tab
                aria-current={isActive ? "page" : undefined}
                title={lockedPhase ? notReachedTitle(lockedPhase) : undefined}
                className={cn(
                  "inline-flex min-h-9 shrink-0 items-center gap-1 rounded-md px-3 text-xs font-medium pointer-coarse:min-h-11 sm:h-8 sm:min-h-0",
                  lockedPhase && !isActive && "opacity-60",
                )}
              >
                <Icon aria-hidden className="size-3.5" />
                {orderSectionLabel(item, lang)}
                {lockedPhase ? <Lock aria-hidden className="size-3" /> : null}
              </StaffLink>
            );
          })}
        </div>
      </nav>
    );
  }

  return (
    <aside
      data-workspace-rail="order"
      className="hidden lg:my-4 lg:ml-4 lg:mr-2 lg:flex lg:w-56 xl:w-64 2xl:w-72 min-h-0 shrink-0 flex-col overflow-hidden rounded-xl border border-border/70 bg-card shadow-[0_1px_2px_rgba(15,23,42,0.04)]"
    >
      <div className="px-5 pt-5">
        <StaffLink
          to={backHref}
          className="inline-flex items-center gap-1.5 text-xs font-medium text-muted-foreground transition-colors hover:text-foreground"
        >
          <ArrowLeft className="size-3.5" />
          {backLabel}
        </StaffLink>
      </div>

      <nav aria-label={t.orders_title} className="min-h-0 flex-1 overflow-y-auto px-2 py-3">
        {groupedSections.map(({ group, items }, groupIndex) => (
          <section key={group}>
            {groupIndex > 0 ? (
              <div className="mx-3 mb-2 h-px bg-border/60" aria-hidden />
            ) : null}
            <div className="px-3 pb-1.5">
              <span className="text-xs text-muted-foreground">
                {orderSectionGroupLabel(group, lang)}
              </span>
            </div>
            <div className="space-y-1">
              {items.map((item) => {
                const isActive = currentSection === item.key;
                const lockedPhase = notReachedPhase(item.key);
                const Icon = item.icon;
                const to = buildSectionLink(item.key);
                return (
                  <StaffLink
                    key={item.key}
                    replace
                    to={to}
                    data-workspace-tab
                    aria-current={isActive ? "page" : undefined}
                    title={lockedPhase ? notReachedTitle(lockedPhase) : undefined}
                    className={cn(
                      "group flex h-10 items-center gap-3 rounded-lg px-3 text-sm transition-colors",
                      lockedPhase && !isActive && "opacity-60",
                    )}
                  >
                    <Icon
                      className={cn(
                        "shrink-0 size-[18px] transition-colors",
                        isActive
                          ? "text-foreground"
                          : "text-muted-foreground group-hover:text-foreground",
                      )}
                      strokeWidth={isActive ? 1.85 : 1.7}
                    />
                    <span className="min-w-0 flex-1 truncate leading-5">
                      {orderSectionLabel(item, lang)}
                    </span>
                    {lockedPhase ? (
                      <Lock aria-hidden className="size-3.5 shrink-0 text-muted-foreground/70" />
                    ) : null}
                  </StaffLink>
                );
              })}
            </div>
          </section>
        ))}
      </nav>
    </aside>
  );
});
