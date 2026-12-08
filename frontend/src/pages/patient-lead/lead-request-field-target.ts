import type { LeadRequest } from "./lead-request-api";
import { isBillingField } from "./lead-request-billing-model";
import { draftFromRecipient, flowOf, isRecipientField, recipientFieldOf } from "./lead-request-recipient-model";
import { isRepresentativePepPart, representativeSubmitPart } from "./lead-request-representation-model";
import { representativeAnswersLocked } from "./lead-request-representative-questions-model";
import { SECTION_ANCHORS, type SectionAnchor } from "./lead-request-steps";

// The way from a missing item ("still missing: …", the summary, "please add in
// the section …") straight to its field (owner report 2026-10-21: every such
// link opens the right step and the field, not the neighbouring step).

/** Where a link of the cabinet points inside a step: a section, a field (a missing key), or both. */
export type CabinetTarget = { anchor?: SectionAnchor; field?: string };

/** What a link found on screen: the field itself, or only its section (or follow-up block). */
export type FoundCabinetTarget = { element: HTMLElement; field: boolean };

/** Keys are form keys (`first_name`, `rep1_last_name`) or follow-up keys `<block>:<key>`. */
const SAFE_KEY = /^[A-Za-z0-9_-]+$/;

/**
 * Block R names a representative's answer as `representative:<id>:<field>`;
 * the input of that answer has the id `representative-<id>-<field>`
 * (`RepresentativeQuestionsBlock`). Null for any other key.
 */
export function representativeQuestionId(key: string): { id: string; person: string } | null {
  if (!key.startsWith("representative:")) return null;
  const [, person, field, ...rest] = key.split(":");
  if (!person || !field || rest.length > 0 || !SAFE_KEY.test(person) || !SAFE_KEY.test(field)) return null;
  return { id: `representative-${person}-${field}`, person };
}

/**
 * Whether the login on screen cannot answer a missing key: the other parent's own answers about
 * public office and sanctions (`<slot>_pep_self`, block R's `representative:<id>:<field>`, also as
 * a follow-up key `<block>:…`) are locked for this parent. Such a key stays in the step's list, its
 * badge and the send step, but holds no "Next" (QA 2026-12-08, T9-01).
 */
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

/**
 * The recipient's field that answers a payer key when the invoice recipient
 * is the payer: the server lists `payer_email`, the form shows the recipient's
 * e-mail (`recipient_email`); null for a key the recipient has no field for.
 */
export function recipientKeyOfPayerKey(key: string): string | null {
  if (!key.startsWith("payer_")) return null;
  const field = key.slice("payer_".length);
  return recipientFieldOf(`recipient_${field}`) ? `recipient_${field}` : null;
}

/** Whether the invoice recipient of the request is a third party who pays (step 3). */
export function recipientIsPayer(request: Pick<LeadRequest, "billing">): boolean {
  const flow = flowOf(draftFromRecipient(request.billing));
  return flow.recipient === "third_party" && flow.isPayer === "yes";
}

/**
 * The keys a step's missing list shows, in order: when the recipient pays, a
 * payer key the recipient's field answers (`payer_country`) is shown as that
 * field (`recipient_country`) and only once, next to the recipient's own keys
 * (QA 2026-10-24, C-1). The server's list itself stays as it is.
 */
export function missingListKeys(keys: readonly string[], recipientPays: boolean): string[] {
  const result: string[] = [];
  for (const key of keys) {
    const shown = (recipientPays ? recipientKeyOfPayerKey(key) : null) ?? key;
    if (!result.includes(shown)) result.push(shown);
  }
  return result;
}

/**
 * The keys a step's missing list marks at the fields: each key itself and,
 * when the recipient pays, the recipient's field for a payer key.
 */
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

/** The element with the id, label or test id the cabinet gives the field of `key` (a safe key). */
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

/** A name is written in Latin letters (accents included), spaces, hyphens, apostrophes and dots. */
const LATIN_NAME = /^[\p{Script=Latin}\s'’.-]*$/u;

/** The first of the name fields `<prefix>first_name / last_name / middle_name` that holds other letters; else the first name. */
function nonLatinNameInput(scope: ParentNode, prefix: string): HTMLElement | null {
  const inputs = ["first_name", "last_name", "middle_name"].map((field) => byId(scope, `${prefix}${field}`));
  return inputs.find((input) => input instanceof HTMLInputElement && !LATIN_NAME.test(input.value)) ?? inputs[0] ?? null;
}

/** The element that answers one form key, searched by the ids and labels the cabinet gives its fields. */
export function fieldElement(scope: ParentNode, key: string): HTMLElement | null {
  // Block R: a representative's answer, else the person's box.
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
  // The proof of the source of funds (extra step): its upload, not only its block.
  if (key === "funds_proof_upload") return byTestId(scope, "lead-request-funds-proof");
  const representative = representativeSubmitPart(key);
  if (representative) {
    // An upload of a person: its own button (a parent's identity copy is on step "Document").
    const upload =
      representative.part === "id_upload"
        ? byTestId(scope, `lead-request-${representative.slot}-identity-upload`)
        : representative.part === "authority_upload"
          ? byTestId(scope, `lead-request-${representative.slot}-authority-upload`)
          : null;
    if (upload) return upload;
    const box = byTestId(scope, `lead-request-representative-${representative.slot}`);
    // The person's name in Latin letters: the name field that is not (else the first name).
    if (representative.part === "name_latin") {
      const name = nonLatinNameInput(scope, `lead-request-${representative.slot}_`);
      if (name) return name;
    }
    // A question about the person (public office, sanctions): its own list, else the block of
    // the questions — never the person's box, whose first control is "remove" (release QA 2026-11-11).
    const question = box?.querySelector<HTMLElement>(`[id^="representative-"][id$="-${representative.part}"]`)
      ?? box?.querySelector<HTMLElement>('[data-testid^="lead-request-representative-pep-"], [data-testid^="lead-request-representative-questions-"]');
    return question ?? box ?? byId(scope, SECTION_ANCHORS.representatives);
  }
  // "The name in Latin letters, as in the passport": the name field that holds other letters.
  if (key === "name_latin") return nonLatinNameInput(scope, "lead-request-");
  if (key === "has_insurance" || key.startsWith("insurance_")) return byTestId(scope, "lead-request-insurance");
  if (isRecipientField(key)) return byTestId(scope, "lead-request-invoice-recipient");
  // The recipient who pays answers the payer's e-mail, phone or residence in the recipient's
  // fields; a field without an input id of its own (the country select) is found by its label.
  const recipientTwin = recipientKeyOfPayerKey(key);
  const twinElement = recipientTwin ? directFieldElement(scope, recipientTwin) : null;
  if (twinElement) return twinElement;
  if (key.startsWith("payer_")) return byId(scope, SECTION_ANCHORS.payer) ?? byTestId(scope, "lead-request-payer");
  if (isBillingField(key)) return byTestId(scope, "lead-request-billing");
  return null;
}

/**
 * The element a link points to: the field (inside the section when one is
 * named; a follow-up key `<block>:<key>` inside its block), else the section
 * or block. `null` while the step has not rendered it yet.
 */
export function findCabinetTarget(target: CabinetTarget, root: ParentNode = document): FoundCabinetTarget | null {
  const section = target.anchor ? byId(root, target.anchor) : null;
  if (target.field) {
    // Only the first colon separates the block: block R's keys carry colons of their own.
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

/**
 * Brings the element into view. A field also gets the cursor in its first
 * control, so the person can type at once, and a short ring shows where the
 * link led; a section starts at the top of the screen.
 */
export function revealCabinetTarget({ element, field }: FoundCabinetTarget) {
  const reduced = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
  const control = field ? focusControlOf(element) : null;
  // An element without a box of its own (the hidden input of a date field, a `contents`
  // wrapper) cannot be scrolled to: its control, or the field around it, is.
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
  // A date field that takes the focus hands it on to its day a moment later, and that stops a
  // scroll under way (the field then stayed where it was): the scroll starts again then, and also
  // re-adjusts if a mobile virtual keyboard resizes visualViewport right after focus.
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

/** Whether the element is laid out (not `display: contents` or `none`, not a hidden input without size). */
function hasBox(element: HTMLElement): boolean {
  const rect = element.getBoundingClientRect();
  return element.getClientRects().length > 0 && (rect.width > 1 || rect.height > 1);
}

/** Whether the cursor can be put into the control: not hidden from the keyboard or from assistive technology. */
function takesFocus(control: HTMLElement): boolean {
  return control.tabIndex >= 0 && control.getAttribute("aria-hidden") !== "true";
}

/** The box of the field an element belongs to: the label's parent, as `LabeledField` builds it. */
function fieldBoxOf(element: HTMLElement): HTMLElement | null {
  for (let box = element.parentElement; box; box = box.parentElement) {
    if (box.hasAttribute("data-cabinet-section")) return null;
    if (box.querySelector(":scope > label, :scope > div > label, :scope > [data-cabinet-field-label]") && hasBox(box)) return box;
  }
  return null;
}

/**
 * The control of a field that takes the cursor: the field itself, else its first control on
 * screen — the day of a date field (its input is hidden), the button of a select or of an
 * upload (the file input hides behind it, QA 2026-10-24, A-5), the box of a consent.
 */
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
  // The element is the hidden part of a control (a date field's input) or a message below it.
  const box = fieldBoxOf(element);
  return box ? pick(box) : null;
}

/** The first of the keys whose field (or section) is on screen, in the order given. */
export function firstCabinetTarget(fields: readonly string[], root: ParentNode = document): FoundCabinetTarget | null {
  let section: FoundCabinetTarget | null = null;
  for (const field of fields) {
    const found = findCabinetTarget({ field }, root);
    if (found?.field) return found;
    section ??= found;
  }
  return section;
}

/**
 * What holds a step whose entry could not be saved: the first field marked as not taken, else
 * the first message of a field (other than "required", which holds nobody). Null when the step
 * marks nothing (the connection failed).
 */
export function firstProblemIn(root: ParentNode | null, requiredMessage = ""): FoundCabinetTarget | null {
  if (!root) return null;
  const marked = root.querySelector<HTMLElement>('[aria-invalid="true"], [data-cabinet-invalid="true"]');
  if (marked) return { element: marked, field: true };
  const message = Array.from(root.querySelectorAll<HTMLElement>('[role="alert"]')).find(
    (alert) => (alert.textContent ?? "").trim() !== requiredMessage,
  );
  return message ? { element: message, field: true } : null;
}

/** A field of the step whose entry was not taken, with the name its label gives it. */
export type InvalidField = { label: string; element: HTMLElement };

/** The visible name of a control: its `<label for>`, its accessible name, or the label of the field around it. */
function controlLabel(element: HTMLElement): string {
  // Without the mark of a required field (a word joiner and an asterisk).
  const clean = (value: string | null | undefined) => (value ?? "").replace(/[⁠*]/g, "").replace(/\s+/g, " ").trim();
  const id = element.id;
  const byFor = id ? Array.from(element.ownerDocument.querySelectorAll("label")).find((label) => label.htmlFor === id) : undefined;
  if (byFor) return clean(byFor.textContent);
  const named = clean(element.getAttribute("aria-label"));
  if (named) return named;
  // The field's own box: the nearest ancestor that holds a label (a date field has no control with an id).
  for (let box = element.parentElement; box; box = box.parentElement) {
    const label = box.querySelector<HTMLElement>("[data-cabinet-field-label], label");
    if (label) return clean(label.textContent);
    if (box.hasAttribute("data-cabinet-section")) break;
  }
  return "";
}

/**
 * The fields of a step that are marked as not taken (`aria-invalid`, or a date the field
 * refused), each once, in the order of the form: what "check the marked fields" means, in
 * words (QA 2026-11-10, findings 8 and 23: the step named no field, or not the invalid one).
 */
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
