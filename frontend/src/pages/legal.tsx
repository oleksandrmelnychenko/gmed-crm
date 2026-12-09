import { SectionHeading } from "@/components/ui/section-heading";
import { useEffect, useState } from "react";
import { useLocation } from "react-router-dom";
import { ArrowLeft, Scale, ShieldCheck } from "lucide-react";

import { buttonVariants } from "@/components/ui/button";
import { buildApiUrl } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { t as translationsFor, useLang } from "@/lib/i18n";
import { isLeadPortalUser } from "@/lib/staff-route-access";
import { useLeadCabinetLang } from "./patient-lead/lead-cabinet-language";
import { offeredLeadCabinetLang } from "./patient-lead/lead-request-text";
import { FormPrivacyNotice } from "./form-privacy-notice";

type LegalNotice = Partial<Record<
  | "agency_name"
  | "agency_care_of"
  | "agency_address"
  | "agency_country_code"
  | "agency_phone"
  | "agency_email"
  | "agency_website"
  | "agency_vat_id"
  | "agency_privacy_email"
  | "agency_data_system_name"
  | "agency_data_processor_notice"
  | "agency_data_controller_statement",
  string
>>;

const cardClass = "space-y-3 rounded-xl border border-border/50 bg-card p-3.5 sm:p-4";
const headingClass = "flex items-center gap-2 text-[13px] font-semibold tracking-tight text-foreground";
const contactLinkClass =
  "inline-flex max-w-full min-h-11 items-center py-1 underline underline-offset-2 hover:text-primary lg:inline lg:min-h-0 lg:py-0 pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:py-1";

function telHref(phone: string): string {
  const digits = phone.replace(/[^\d+]/g, "");
  return `tel:${digits || phone}`;
}

function safeWebsiteHref(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
  if (/^https?:\/\//i.test(trimmed)) return trimmed;
  if (/^[a-z0-9.-]+\.[a-z]{2,}(\/|$)/i.test(trimmed)) return `https://${trimmed}`;
  return null;
}

/**
 * Impressum and Datenschutzerklärung, reachable without signing in (Art. 13
 * DSGVO, § 5 TMG). The controller details come from the agency settings so the
 * page never drifts from the contracts. A signed-in patient or lead sees the
 * same page inside the portal (see `LegalNoticeRoute`).
 */
export function LegalNoticePage() {
  const { t, lang } = useLang();
  const { user } = useAuth();
  const { hash, search } = useLocation();
  // A lead reads the page in the cabinet language, not in the staff UI language of the browser
  // (QA round 14: the cabinet nav link opened in German); a `?lang=` of a link wins.
  const cabinetLang = useLeadCabinetLang(user, lang);
  const noticeLang = offeredLeadCabinetLang(new URLSearchParams(search).get("lang"))
    ?? (isLeadPortalUser(user) ? cabinetLang : lang);
  const localizedLabels: Partial<Record<string, string>> = noticeLang === "en" ? {
    legal_imprint_title: "Legal notice", legal_privacy_title: "Privacy notice",
    legal_load_error: "The agency contact details could not be loaded.",
    legal_phone: "Telephone", legal_email: "Email", legal_vat_id: "VAT ID", legal_back: "Back to sign in", legal_back_app: "Back to GMED",
  } : noticeLang === "uk" ? {
    legal_imprint_title: "Правова інформація", legal_privacy_title: "Декларація про захист даних",
    legal_load_error: "Не вдалося завантажити контактні дані агентства.",
    legal_phone: "Телефон", legal_email: "Електронна пошта", legal_vat_id: "Номер ПДВ", legal_back: "Назад до входу", legal_back_app: "Назад до GMED",
  } : {};
  const noticeUi = noticeLang === "de" || noticeLang === "ru" ? translationsFor(noticeLang).uiText : t.uiText;
  const l = (key: string) => localizedLabels[key] ?? noticeUi[key] ?? key;
  const signedInBack = { de: "Zurück", en: "Back", uk: "Назад", ru: "Назад" }[noticeLang] ?? "Назад";
  const [notice, setNotice] = useState<LegalNotice | null>(null);
  const [failed, setFailed] = useState(false);
  const inPortal = user?.role === "patient" && !user.password_change_required;
  // A parent can also have their own patient record. A link from the child's
  // inquiry must still show the inquiry notice, regardless of the account's
  // current/default patient context.
  const formNotice = new URLSearchParams(search).get("notice") === "form" || !inPortal || isLeadPortalUser(user);

  useEffect(() => {
    let cancelled = false;
    fetch(buildApiUrl("/public/legal"))
      .then((response) => (response.ok ? response.json() : Promise.reject(new Error(String(response.status)))))
      .then((payload: LegalNotice) => {
        if (!cancelled) setNotice(payload);
      })
      .catch(() => {
        if (!cancelled) setFailed(true);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  // A link to "/legal#privacy" (the consent in the lead cabinet) opens at the privacy notice;
  // "#form-privacy-section-9" (the deadline in the health consent) at its retention section.
  useEffect(() => {
    const target = hash.startsWith("#") ? hash.slice(1) : "";
    if ((target === "privacy" || target.startsWith("form-privacy-section-")) && (notice || failed)) {
      document.getElementById(target)?.scrollIntoView({ block: "start" });
    }
  }, [hash, notice, failed]);

  const name = notice?.agency_name || "GMED";
  const privacyEmail = notice?.agency_privacy_email || notice?.agency_email || "";
  const paragraphs = (key: string) => l(key).split("\n\n");
  const title = { de: "Impressum & Datenschutz", en: "Legal notice & data protection", uk: "Правова інформація та захист даних", ru: "Правовая информация и защита данных" }[noticeLang];

  const websiteHref = notice?.agency_website ? safeWebsiteHref(notice.agency_website) : null;

  const content = (
    <>
      <section className={cardClass} data-testid="legal-imprint">
        <h2 className={headingClass}><SectionHeading icon={Scale}>{l("legal_imprint_title")}</SectionHeading></h2>
        {failed ? <p className="text-red-700 dark:text-red-400">{l("legal_load_error")}</p> : null}
        <address className="[overflow-wrap:anywhere] not-italic leading-7">
          <strong>{name}</strong>
          {notice?.agency_care_of ? <><br />{notice.agency_care_of}</> : null}
          {notice?.agency_address ? <><br />{notice.agency_address}</> : null}
          {notice?.agency_phone ? (
            <>
              <br />
              {l("legal_phone")}:{" "}
              <a href={telHref(notice.agency_phone)} className={contactLinkClass}>
                {notice.agency_phone}
              </a>
            </>
          ) : null}
          {notice?.agency_email ? (
            <>
              <br />
              {l("legal_email")}:{" "}
              <a href={`mailto:${notice.agency_email}`} className={contactLinkClass}>
                {notice.agency_email}
              </a>
            </>
          ) : null}
          {notice?.agency_website ? (
            <>
              <br />
              {websiteHref ? (
                <a href={websiteHref} target="_blank" rel="noopener noreferrer" className={contactLinkClass}>
                  {notice.agency_website}
                </a>
              ) : (
                notice.agency_website
              )}
            </>
          ) : null}
          {notice?.agency_vat_id ? <><br />{l("legal_vat_id")}: {notice.agency_vat_id}</> : null}
        </address>
      </section>

      <section id="privacy" className={`${cardClass} scroll-mt-4 [overflow-wrap:anywhere] leading-relaxed`} data-testid="legal-privacy">
        <h2 className={headingClass}><SectionHeading icon={ShieldCheck}>{l("legal_privacy_title")}</SectionHeading></h2>
        {/* In the reader's language (QA 2026-11-10, finding 21: English and Ukrainian read German below translated headings). */}
        {formNotice ? <FormPrivacyNotice lang={noticeLang} agency={notice} /> : <>
        <p>
          <strong>{l("legal_privacy_controller")}:</strong> {name}
          {notice?.agency_address ? `, ${notice.agency_address}` : ""}
          {privacyEmail ? ` · ${l("legal_email")}: ${privacyEmail}` : ""}
        </p>
        {notice?.agency_data_controller_statement ? <p>{notice.agency_data_controller_statement}</p> : null}
        {paragraphs("legal_privacy_body").map((paragraph, index) => (
          <p key={index}>{paragraph.replace("{system}", notice?.agency_data_system_name || "GMED-CRM-System")}</p>
        ))}
        {notice?.agency_data_processor_notice ? <p>{notice.agency_data_processor_notice}</p> : null}
        <h3 className="pt-1 font-semibold">{l("legal_rights_title")}</h3>
        <p>{l("legal_rights_body")}</p>
        <p className="rounded-lg border border-amber-300 bg-amber-50 p-3 font-medium text-amber-900 dark:border-amber-900/50 dark:bg-amber-950/40 dark:text-amber-200">
          {l("legal_objection_notice")}
        </p>
        <p>{l("legal_complaint_body")}</p>
        </>}
      </section>
    </>
  );

  // Inside the portal the shell already provides <main> and the way back.
  if (inPortal) {
    return (
      <div className="mx-auto w-full min-w-0 max-w-5xl space-y-3 pb-4 text-sm text-foreground" data-testid="legal-notice">
        <h1 className="text-lg font-semibold tracking-tight">{title}</h1>
        {content}
      </div>
    );
  }
  return (
    <main className="h-dvh overflow-x-clip overflow-y-auto overscroll-y-contain [-webkit-overflow-scrolling:touch] outline-none" tabIndex={0} data-testid="legal-public-scroll">
      <div className="mx-auto w-full max-w-4xl space-y-3 pt-[max(1rem,var(--safe-area-top))] pb-[max(1.5rem,var(--safe-area-bottom))] pl-[max(1rem,var(--safe-area-left))] pr-[max(1rem,var(--safe-area-right))] text-[13px] text-foreground sm:pl-[max(1.5rem,var(--safe-area-left))] sm:pr-[max(1.5rem,var(--safe-area-right))]" data-testid="legal-notice">
      <header className="space-y-3 pb-1">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <img src="/gmed-logo.png" alt="GMED" className="h-8 w-auto object-contain" />
          {/* A signed-in user goes back to where they were, not to the sign-in page
              (QA 2026-11-12, B S3-10: «Назад ко входу» bounced through /login). */}
          <a
            href={user ? "/" : "/login"}
            onClick={user ? (event) => {
              if (window.history.length <= 1) return;
              event.preventDefault();
              window.history.back();
            } : undefined}
            className={`${buttonVariants({ variant: "outline", size: "sm" })} min-h-11 rounded-lg bg-field px-3.5 text-sm lg:h-8 lg:min-h-0 lg:px-2.5 lg:text-xs pointer-coarse:h-auto pointer-coarse:min-h-11`}
          >
            <ArrowLeft aria-hidden="true" className="size-4 lg:size-3.5" />{user ? signedInBack : l("legal_back")}
          </a>
        </div>
        <h1 className="text-xl font-semibold tracking-tight">{title}</h1>
      </header>
      {content}
      </div>
    </main>
  );
}
