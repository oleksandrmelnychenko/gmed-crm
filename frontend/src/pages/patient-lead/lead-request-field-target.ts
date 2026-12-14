import type { LeadRequest } from "./lead-request-api";
import { isBillingField } from "./lead-request-billing-model";
import { draftFromRecipient, flowOf, isRecipientField, recipientFieldOf } from "./lead-request-recipient-model";
import { isRepresentativePepPart, representativeSubmitPart } from "./lead-request-representation-model";
import { representativeAnswersLocked } from "./lead-request-representative-questions-model";
import { SECTION_ANCHORS, type SectionAnchor } from "./lead-request-steps";

export type CabinetTarget = { anchor?: SectionAnchor; field?: string };

export type FoundCabinetTarget = { element: HTMLElement; field: boolean };

const SAFE_KEY = /^[A-Za-z0-9_-]+$/;

export function representativeQuestionId(key: string): { id: string; person: string } | null {
  if (!key.startsWith("representative:")) return null;
  const [, person, field, ...rest] = key.split(":");
  if (!person || !field || rest.length > 0 || !SAFE_KEY.test(person) || !SAFE_KEY.test(field)) return null;
  return { id: `representative-${person}-${field}`, person };
}

export function keyLockedForViewer(
  request: Pick<LeadRequest, "access_kind" | "representation">,
  key: string,
): boolean {
  const colon = key.indexOf(":");
  const bare = colon >= 0 && !key.startsWith("representative:") ? key.slice(colon + 1) : key;
  const question = representativeQuestionId(bare);
  if (question) return representativeAnswersLocked(request, question.person);
  const part = representativeSubmitPart(bare);
  if (!part || !isRepresentativePepPart(part.part)) return false;
  const person = request.representation?.representatives.find((value) => value.slot === part.slot);
  return person ? representativeAnswersLocked(request, person.id) : false;
}

export function recipientKeyOfPayerKey(key: string): string | null {
  if (!key.startsWith("payer_")) return null;
  const field = key.slice("payer_".length);
  return recipientFieldOf(`recipient_${field}`) ? `recipient_${field}` : null;
}

export function recipientIsPayer(request: Pick<LeadRequest, "billing">): boolean {
  const flow = flowOf(draftFromRecipient(request.billing));
  return flow.recipient === "third_party" && flow.isPayer === "yes";
}

export function missingListKeys(keys: readonly string[], recipientPays: boolean): string[] {
  const seen = new Set<string>();
  const result: string[] = [];
  for (const key of keys) {
    const shown = (recipientPays ? recipientKeyOfPayerKey(key) : null) ?? key;
    if (!seen.has(shown)) {
      seen.add(shown);
      result.push(shown);
    }
  }
  return result;
}

export function missingFieldKeys(keys: readonly string[], recipientPays: boolean): Set<string> {
  const result = new Set<string>();
  for (const key of keys) {
    result.add(key);
    const twin = recipientPays ? recipientKeyOfPayerKey(key) : null;
    if (twin) result.add(twin);
  }
  return result;
}

const FOCUSABLE =
  'input:not([type="hidden"]):not([disabled]), select:not([disabled]), textarea:not([disabled]), button:not([disabled]), [tabindex]:not([tabindex="-1"])';

const RING = ["ring-2", "ring-amber-400", "ring-offset-2", "rounded-md"];

function byId(scope: ParentNode, id: string): HTMLElement | null {
  return scope.querySelector<HTMLElement>(`[id="${id}"]`);
}

function byTestId(scope: ParentNode, id: string): HTMLElement | null {
  return scope.querySelector<HTMLElement>(`[data-testid="${id}"]`);
}

function directFieldElement(scope: ParentNode, key: string): HTMLElement | null {
  const dashed = key.replace(/_/g, "-");
  const label = scope.querySelector<HTMLElement>(`label[for="lead-request-${key}"]`);
  const groupLabel = byId(scope, `lead-request-${key}-label`);
  return (
    byId(scope, `lead-request-${key}`) ??
    (label ? label.parentElement : null) ??
    (groupLabel ? groupLabel.parentElement : null) ??
    byTestId(scope, `lead-request-${key}`) ??
    byTestId(scope, `lead-request-${dashed}`) ??
    byId(scope, `lead-request-${dashed}`)
  );
}

const LATIN_NAME = /^[\p{Script=Latin}\s'’.-]*$/u;

function nonLatinNameInput(scope: ParentNode, prefix: string): HTMLElement | null {
  const inputs = ["first_name", "last_name", "middle_name"].map((field) => byId(scope, `${prefix}${field}`));
  return inputs.find((input) => input instanceof HTMLInputElement && !LATIN_NAME.test(input.value)) ?? inputs[0] ?? null;
}

export function fieldElement(scope: ParentNode, key: string): HTMLElement | null {
  const representativeQuestion = representativeQuestionId(key);
  if (representativeQuestion) {
    return byId(scope, representativeQuestion.id) ?? byTestId(scope, `lead-request-representative-questions-${representativeQuestion.person}`);
  }
  if (!SAFE_KEY.test(key)) return null;
  const direct = directFieldElement(scope, key);
  if (direct) return direct;
  if (key === "inquiry_consent") return byTestId(scope, "lead-request-inquiry-consent");
  if (key === "health_consent") return byTestId(scope, "lead-request-health-consent");
  if (key === "id_document_upload" || key.startsWith("id_")) return byTestId(scope, "lead-request-identity-upload");
  if (key === "request_reason") return byTestId(scope, "lead-request-reason");
  if (key === "funds_proof_upload") return byTestId(scope, "lead-request-funds-proof");
  const representative = representativeSubmitPart(key);
  if (representative) {
    const upload =
      representative.part === "id_upload"
        ? byTestId(scope, `lead-request-${representative.slot}-identity-upload`)
        : representative.part === "authority_upload"
          ? byTestId(scope, `lead-request-${representative.slot}-authority-upload`)
          : null;
    if (upload) return upload;
    const box = byTestId(scope, `lead-request-representative-${representative.slot}`);
    if (representative.part === "name_latin") {
      const name = nonLatinNameInput(scope, `lead-request-${representative.slot}_`);
      if (name) return name;
    }
    const question = box?.querySelector<HTMLElement>(`[id^="representative-"][id$="-${representative.part}"]`)
      ?? box?.querySelector<HTMLElement>('[data-testid^="lead-request-representative-pep-"], [data-testid^="lead-request-representative-questions-"]');
    return question ?? box ?? byId(scope, SECTION_ANCHORS.representatives);
  }
  if (key === "name_latin") return nonLatinNameInput(scope, "lead-request-");
  if (key === "has_insurance" || key.startsWith("insurance_")) return byTestId(scope, "lead-request-insurance");
  if (isRecipientField(key)) return byTestId(scope, "lead-request-invoice-recipient");
  const recipientTwin = recipientKeyOfPayerKey(key);
  const twinElement = recipientTwin ? directFieldElement(scope, recipientTwin) : null;
  if (twinElement) return twinElement;
  if (key.startsWith("payer_")) return byId(scope, SECTION_ANCHORS.payer) ?? byTestId(scope, "lead-request-payer");
  if (isBillingField(key)) return byTestId(scope, "lead-request-billing");
  return null;
}

export function findCabinetTarget(target: CabinetTarget, root: ParentNode = document): FoundCabinetTarget | null {
  const section = target.anchor ? byId(root, target.anchor) : null;
  if (target.field) {
    const colon = target.field.indexOf(":");
    const [block, key] = colon >= 0 ? [target.field.slice(0, colon), target.field.slice(colon + 1)] : [null, target.field];
    const blockElement = block && SAFE_KEY.test(block) ? byTestId(root, `lead-request-follow-up-${block}`) : null;
    const scope = blockElement ?? section ?? root;
    const field = fieldElement(scope, key) ?? (scope !== root ? fieldElement(root, key) : null);
    if (field) return { element: field, field: true };
    if (blockElement) return { element: blockElement, field: false };
  }
  return section ? { element: section, field: false } : null;
}

export function revealCabinetTarget({ element, field }: FoundCabinetTarget) {
  const reduced = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
  const control = field ? focusControlOf(element) : null;
  const hidden = !hasBox(element) || (element.matches("input, select, textarea") && !takesFocus(element));
  const shown = hidden ? control ?? fieldBoxOf(element) ?? element : element;
  const behavior: ScrollBehavior = reduced ? "auto" : "smooth";
  const scroll = () => {
    const main = shown.closest<HTMLElement>("#main-content");
    const stickyFooter = shown
      .closest(".patient-request-wizard")
      ?.querySelector<HTMLElement>("[data-cabinet-step-footer]");
    const vv = window.visualViewport;
    if (main && main.clientHeight > 0 && typeof shown.getBoundingClientRect === "function") {
      const mainRect = main.getBoundingClientRect();
      const targetRect = shown.getBoundingClientRect();
      const footerHeight = stickyFooter ? stickyFooter.getBoundingClientRect().height : 0;
      const visibleTop = Math.max(mainRect.top, vv?.offsetTop ?? 0) + 12;
      const visibleBottom =
        Math.min(mainRect.bottom, vv ? vv.offsetTop + vv.height : window.innerHeight) -
        footerHeight -
        16;
      if (field && visibleBottom > visibleTop) {
        if (targetRect.top < visibleTop) {
          main.scrollBy?.({ top: targetRect.top - visibleTop, behavior });
          return;
        }
        if (targetRect.bottom > visibleBottom) {
          main.scrollBy?.({ top: targetRect.bottom - visibleBottom, behavior });
          return;
        }
        return;
      }
    }
    shown.scrollIntoView?.({ block: field ? "nearest" : "start", behavior });
  };
  control?.focus({ preventScroll: true });
  scroll();
  if (!field) return;
  if (control) {
    const again = () => { if (shown.isConnected) scroll(); };
    document.addEventListener("focusin", again);
    window.visualViewport?.addEventListener("resize", again);
    window.setTimeout(() => {
      document.removeEventListener("focusin", again);
      window.visualViewport?.removeEventListener("resize", again);
    }, 500);
  }
  shown.classList.add(...RING);
  window.setTimeout(() => shown.classList.remove(...RING), 1600);
}

function hasBox(element: HTMLElement): boolean {
  const rect = element.getBoundingClientRect();
  return element.getClientRects().length > 0 && (rect.width > 1 || rect.height > 1);
}

function takesFocus(control: HTMLElement): boolean {
  return control.tabIndex >= 0 && control.getAttribute("aria-hidden") !== "true";
}

function fieldBoxOf(element: HTMLElement): HTMLElement | null {
  for (let box = element.parentElement; box; box = box.parentElement) {
    if (box.hasAttribute("data-cabinet-section")) return null;
    if (box.querySelector(":scope > label, :scope > div > label, :scope > [data-cabinet-field-label]") && hasBox(box)) return box;
  }
  return null;
}

export function focusControlOf(element: HTMLElement): HTMLElement | null {
  if (element.matches(FOCUSABLE) && takesFocus(element)) return element;
  const pick = (scope: HTMLElement) => {
    const controls = Array.from(scope.querySelectorAll<HTMLElement>(FOCUSABLE)).filter(takesFocus);
    return (
      controls.find((control) => !control.classList.contains("sr-only") && !(control instanceof HTMLInputElement && control.type === "file")) ??
      controls[0] ??
      null
    );
  };
  const inside = pick(element);
  if (inside) return inside;
  const box = fieldBoxOf(element);
  return box ? pick(box) : null;
}

export function firstCabinetTarget(fields: readonly string[], root: ParentNode = document): FoundCabinetTarget | null {
  let section: FoundCabinetTarget | null = null;
  for (const field of fields) {
    const found = findCabinetTarget({ field }, root);
    if (found?.field) return found;
    section ??= found;
  }
  return section;
}

export function firstProblemIn(root: ParentNode | null, requiredMessage = ""): FoundCabinetTarget | null {
  if (!root) return null;
  const marked = root.querySelector<HTMLElement>('[aria-invalid="true"], [data-cabinet-invalid="true"]');
  if (marked) return { element: marked, field: true };
  const message = Array.from(root.querySelectorAll<HTMLElement>('[role="alert"]')).find(
    (alert) => (alert.textContent ?? "").trim() !== requiredMessage,
  );
  return message ? { element: message, field: true } : null;
}

export type InvalidField = { label: string; element: HTMLElement };

function controlLabel(element: HTMLElement): string {
  const clean = (value: string | null | undefined) => (value ?? "").replace(/[⁠*]/g, "").replace(/\s+/g, " ").trim();
  const id = element.id;
  const byFor = id ? Array.from(element.ownerDocument.querySelectorAll("label")).find((label) => label.htmlFor === id) : undefined;
  if (byFor) return clean(byFor.textContent);
  const named = clean(element.getAttribute("aria-label"));
  if (named) return named;
  for (let box = element.parentElement; box; box = box.parentElement) {
    const label = box.querySelector<HTMLElement>("[data-cabinet-field-label], label");
    if (label) return clean(label.textContent);
    if (box.hasAttribute("data-cabinet-section")) break;
  }
  return "";
}

export function invalidFieldsIn(root: ParentNode | null): InvalidField[] {
  if (!root) return [];
  const seen = new Set<string>();
  const result: InvalidField[] = [];
  for (const element of root.querySelectorAll<HTMLElement>('[aria-invalid="true"], [data-cabinet-invalid="true"]')) {
    const label = controlLabel(element);
    if (!label || seen.has(label)) continue;
    seen.add(label);
    result.push({ label, element });
  }
  return result;
}
