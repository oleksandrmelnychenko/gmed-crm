import type { Tx } from "./lead-payer";
import {
  WIZARD_ANCHOR_IDS,
  readinessReasonOrderSubtab,
  readinessReasonWizardStep,
  type OrderDocsSubtab,
  type WizardStepId,
} from "./lead-wizard-steps";

/**
 * Visual status for each of the 5 steps in the redesigned stepper:
 * - `done`:        All required items in this step are satisfied (green check)
 * - `attention`:   Staff must fix or complete required items (amber/red badge with count)
 * - `waiting`:     Waiting on an external party (client in portal, third-party payer, Skribble) — NOT an error (blue clock)
 * - `optional`:    Optional step with no content yet (neutral, never looks broken)
 * - `in_progress`: Partially started without hard blockers yet
 * - `pending`:     Not started yet (e.g. before lead creation)
 */
export type WizardStepStatusKind =
  | "done"
  | "attention"
  | "waiting"
  | "optional"
  | "in_progress"
  | "pending";

export type WizardStepStatus = {
  kind: WizardStepStatusKind;
  count?: number;
  srLabel: string;
};

export type LeadNextAction = {
  tone: "brand" | "info" | "warning" | "error" | "success";
  actor: "staff" | "client" | "payer" | "reviewer" | "done";
  actorLabel: string;
  message: string;
  ctaLabel?: string;
  targetStep?: WizardStepId;
  targetSubtab?: OrderDocsSubtab;
  targetFieldId?: string;
};

export type WizardStatusInput = {
  leadId: string | null;
  leadConverted: boolean;
  isRepeatIntake: boolean;
  isMinor: boolean;
  /** Number of invalid/missing master fields on Step 1. */
  masterErrorCount: number;
  /** True when step1 fill_mode === "patient", form not submitted yet, and DOB/sex still empty. */
  waitingForPatientData: boolean;
  /** True when the client portal intake form was submitted. */
  portalSubmitted: boolean;
  /** True when Step 2 (request) has concern, clinical data, medical docs, specialties, or service wishes. */
  requestHasContent: boolean;
  /** True when at least one specialty is selected. */
  hasSpecialties: boolean;
  /** True when risk assessment is rejected or waiting for a staff decision. */
  riskHeld: boolean;
  /** Risk level (1..3) when loaded. */
  riskLevel: number | null;
  /** Risk assessment status string when loaded. */
  riskStatus: string | null;
  /** True when a third-party payer link is prepared/sent/opened/verified and not yet submitted. */
  payerLinkWaiting: boolean;
  /** True when enhanced §15 AML check is required and not yet signed. */
  amlPending: boolean;
  /** True when order service lines are unsaved locally. */
  orderLinesUnsaved: boolean;
  /** Period issues on Step 4A (from/to pair or order). */
  periodIssueCount: number;
  /** Quote & prepayment readiness check. */
  quoteAndPrepaymentReady: boolean;
  /** All open blocking reasons from server readiness (already excluding auto-qualification). */
  openBlockingReasons: readonly string[];
  /** Whether lead can be converted right now. */
  conversionReady: boolean;
  /** Whether a Skribble signing request is currently pending external signatures. */
  signingPendingExternal?: boolean;
};

function countBlockersForStep(
  reasons: readonly string[],
  step: WizardStepId,
): string[] {
  return reasons.filter((reason) => readinessReasonWizardStep(reason) === step);
}

/**
 * Pure state machine computing the semantic status of every step in the 5-step
 * wizard. Never treats external waiting or empty optional steps as errors.
 */
export function computeWizardStepStatuses(
  input: WizardStatusInput,
  tx: Tx,
): Record<WizardStepId, WizardStepStatus> {
  if (input.leadConverted) {
    return {
      client: { kind: "done", srLabel: tx("выполнено", "erledigt") },
      request: input.requestHasContent
        ? { kind: "done", srLabel: tx("выполнено", "erledigt") }
        : { kind: "optional", srLabel: tx("необязательно, не заполнено", "optional, nicht ausgefüllt") },
      payer_compliance: { kind: "done", srLabel: tx("выполнено", "erledigt") },
      order_docs: { kind: "done", srLabel: tx("выполнено", "erledigt") },
      signing_release: { kind: "done", srLabel: tx("выполнено", "erledigt") },
    };
  }

  if (!input.leadId) {
    return {
      client: input.masterErrorCount > 0
        ? { kind: "in_progress", srLabel: tx("в работе", "in Bearbeitung") }
        : { kind: "done", srLabel: tx("готово к созданию", "bereit zur Anlage") },
      request: { kind: "pending", srLabel: tx("не начато", "nicht begonnen") },
      payer_compliance: { kind: "pending", srLabel: tx("не начато", "nicht begonnen") },
      order_docs: { kind: "pending", srLabel: tx("не начато", "nicht begonnen") },
      signing_release: { kind: "pending", srLabel: tx("не начато", "nicht begonnen") },
    };
  }

  const clientBlockers = countBlockersForStep(input.openBlockingReasons, "client");
  const requestBlockers = countBlockersForStep(input.openBlockingReasons, "request");
  const payerBlockers = countBlockersForStep(input.openBlockingReasons, "payer_compliance");
  const orderDocsBlockers = countBlockersForStep(input.openBlockingReasons, "order_docs");
  const signingBlockers = countBlockersForStep(input.openBlockingReasons, "signing_release");

  // Step 1: Client
  const clientIssueCount = Math.max(input.masterErrorCount, clientBlockers.length);
  let clientStatus: WizardStepStatus;
  if (input.waitingForPatientData && input.masterErrorCount === 0 && clientBlockers.every((r) => r === "Birth date is missing" || r === "Legal sex is missing")) {
    clientStatus = { kind: "waiting", srLabel: tx("ожидаем данные клиента", "warten auf Kundendaten") };
  } else if (clientIssueCount > 0) {
    clientStatus = { kind: "attention", count: clientIssueCount, srLabel: tx("требует внимания", "erfordert Aufmerksamkeit") };
  } else {
    clientStatus = { kind: "done", srLabel: tx("выполнено", "erledigt") };
  }

  // Step 2: Request
  let requestStatus: WizardStepStatus;
  if (!input.hasSpecialties || requestBlockers.length > 0) {
    requestStatus = {
      kind: "attention",
      count: Math.max(requestBlockers.length, input.hasSpecialties ? 0 : 1),
      srLabel: tx("требует внимания", "erfordert Aufmerksamkeit"),
    };
  } else if (input.requestHasContent) {
    requestStatus = { kind: "done", srLabel: tx("выполнено", "erledigt") };
  } else {
    requestStatus = { kind: "optional", srLabel: tx("необязательно", "optional") };
  }

  // Step 3: Payer & Compliance
  // Distinguish external waiting (awaiting payer link or awaiting risk follow-up answers)
  // from staff action needed (risk review_required, missing AML, missing payer fields).
  const payerWaitingOnly = (
    (input.payerLinkWaiting && payerBlockers.every((reason) => reason === "Third-party payer is not identified"))
    || (input.riskStatus === "awaiting_answers" && payerBlockers.every((reason) => reason === "Risk assessment waits for a staff decision"))
  ) && !input.amlPending;

  let payerStatus: WizardStepStatus;
  if (payerBlockers.length === 0 && !input.riskHeld && !input.amlPending) {
    payerStatus = input.payerLinkWaiting
      ? { kind: "waiting", srLabel: tx("ожидаем плательщика", "warten auf Zahler") }
      : { kind: "done", srLabel: tx("выполнено", "erledigt") };
  } else if (payerWaitingOnly) {
    payerStatus = { kind: "waiting", srLabel: tx("ожидаем ответ", "warten auf Antwort") };
  } else {
    const count = Math.max(payerBlockers.length, (input.riskHeld ? 1 : 0) + (input.amlPending ? 1 : 0));
    payerStatus = { kind: "attention", count, srLabel: tx("требует внимания", "erfordert Aufmerksamkeit") };
  }

  // Step 4: Order & Documents
  const quoteExtra = !input.quoteAndPrepaymentReady
    && !orderDocsBlockers.some((r) => r === "Quote is not accepted" || r === "Required prepayment is not complete")
    ? 1
    : 0;
  const orderCount = orderDocsBlockers.length + input.periodIssueCount + quoteExtra + (input.orderLinesUnsaved ? 1 : 0);
  const orderStatus: WizardStepStatus = orderCount > 0
    ? { kind: "attention", count: orderCount, srLabel: tx("требует внимания", "erfordert Aufmerksamkeit") }
    : { kind: "done", srLabel: tx("выполнено", "erledigt") };

  // Step 5: Signing & Release
  let signingStatus: WizardStepStatus;
  if (input.conversionReady) {
    signingStatus = { kind: "done", srLabel: tx("готово к завершению", "bereit zum Abschluss") };
  } else if (input.signingPendingExternal && signingBlockers.length > 0 && orderCount === 0) {
    signingStatus = { kind: "waiting", srLabel: tx("ожидаем подпись", "warten auf Unterschrift") };
  } else if (signingBlockers.length > 0) {
    signingStatus = { kind: "attention", count: signingBlockers.length, srLabel: tx("требует внимания", "erfordert Aufmerksamkeit") };
  } else {
    signingStatus = { kind: "pending", srLabel: tx("не начато", "nicht begonnen") };
  }

  return {
    client: clientStatus,
    request: requestStatus,
    payer_compliance: payerStatus,
    order_docs: orderStatus,
    signing_release: signingStatus,
  };
}

/**
 * Pure guidance engine: computes the single highest-priority Next Action for
 * the top bar so staff always know who acts next and what can be done right now.
 */
export function computeLeadNextAction(
  input: WizardStatusInput,
  tx: Tx,
): LeadNextAction {
  if (input.leadConverted) {
    return {
      tone: "success",
      actor: "done",
      actorLabel: tx("Завершено", "Abgeschlossen"),
      message: tx(
        "Пациент создан — обращение доступно только для чтения.",
        "Patient angelegt – die Anfrage ist schreibgeschützt.",
      ),
    };
  }

  if (!input.leadId) {
    return {
      tone: "brand",
      actor: "staff",
      actorLabel: tx("Сотруднику", "Mitarbeitende"),
      message: input.isMinor
        ? tx(
            "Заполните данные ребёнка и добавьте родителя или опекуна, затем нажмите «Далее».",
            "Daten des Kindes und Elternteil oder Vormund erfassen, dann auf „Weiter“ klicken.",
          )
        : tx(
            "Заполните основные данные клиента и нажмите «Далее», чтобы создать обращение.",
            "Basisdaten des Kunden ausfüllen und auf „Weiter“ klicken, um die Anfrage anzulegen.",
          ),
      targetStep: "client",
    };
  }

  if (input.conversionReady) {
    return {
      tone: "success",
      actor: "done",
      actorLabel: tx("Готово", "Bereit"),
      message: input.isRepeatIntake
        ? tx(
            "Все обязательные условия выполнены — можно завершить повторное обращение.",
            "Alle Pflichtbedingungen erfüllt – die erneute Anfrage kann abgeschlossen werden.",
          )
        : tx(
            "Все обязательные условия выполнены — можно создать карточку пациента.",
            "Alle Pflichtbedingungen erfüllt – der Patient kann angelegt werden.",
          ),
      ctaLabel: tx("К завершению", "Zum Abschluss"),
      targetStep: "signing_release",
    };
  }

  // 1. Critical risk gate / rejection
  if (input.riskStatus === "rejected") {
    return {
      tone: "error",
      actor: "reviewer",
      actorLabel: tx("Оценка риска", "Risikobewertung"),
      message: tx(
        "Обращение отклонено по оценке риска — дальнейшее подписание и создание пациента заблокированы.",
        "Anfrage laut Risikobewertung abgelehnt – Unterschrift und Patientenanlage sind gesperrt.",
      ),
      ctaLabel: tx("Открыть оценку", "Bewertung öffnen"),
      targetStep: "payer_compliance",
      targetFieldId: WIZARD_ANCHOR_IDS.riskAssessmentSection,
    };
  }
  if (input.riskHeld && input.riskStatus !== "awaiting_answers") {
    return {
      tone: "error",
      actor: "reviewer",
      actorLabel: tx("Нужно решение", "Entscheidung nötig"),
      message: input.riskLevel && input.riskLevel >= 2
        ? tx(
            `Оценка риска (уровень ${input.riskLevel}) ожидает решения уполномоченного сотрудника.`,
            `Risikobewertung (Stufe ${input.riskLevel}) wartet auf Entscheidung.`,
          )
        : tx(
            "Оценка риска ожидает решения сотрудника перед подписанием и завершением.",
            "Die Risikobewertung wartet vor Unterschrift und Abschluss auf eine Entscheidung.",
          ),
      ctaLabel: tx("К оценке риска", "Zur Risikobewertung"),
      targetStep: "payer_compliance",
      targetFieldId: WIZARD_ANCHOR_IDS.riskAssessmentSection,
    };
  }

  // 2. Waiting on patient in portal (do NOT treat as error; suggest parallel work)
  if (input.waitingForPatientData && input.masterErrorCount === 0) {
    return {
      tone: "info",
      actor: "client",
      actorLabel: tx("Ожидаем клиента", "Warten auf Kunden"),
      message: tx(
        "Клиент заполняет данные в портале. Пока ждём — можно выбрать специализацию или подготовить услуги.",
        "Der Kunde füllt die Daten im Portal aus. Währenddessen können Fachrichtung und Leistungen vorbereitet werden.",
      ),
      ctaLabel: input.hasSpecialties ? tx("К услугам", "Zu den Leistungen") : tx("К обращению", "Zum Anliegen"),
      targetStep: input.hasSpecialties ? "order_docs" : "request",
      targetSubtab: input.hasSpecialties ? "services" : undefined,
    };
  }

  // 3. Step 1 client data / identity / representatives
  const clientBlockers = countBlockersForStep(input.openBlockingReasons, "client");
  if (input.masterErrorCount > 0 || clientBlockers.length > 0) {
    const first = clientBlockers[0];
    const message = first === "Identity document is not verified"
      ? input.isMinor
        ? tx("Подтвердите документы, удостоверяющие личность родителей или опекуна.", "Ausweisdokumente der Eltern bzw. des Vormunds bestätigen.")
        : tx("Загрузите и подтвердите документ, удостоверяющий личность клиента.", "Ausweisdokument des Kunden hochladen und bestätigen.")
      : first === "Contract details of the representatives are missing"
        ? tx("Дополните реквизиты законных представителей для договора.", "Angaben der gesetzlichen Vertreter für den Vertrag vervollständigen.")
        : tx("Дозаполните обязательные данные клиента на шаге «Клиент».", "Pflichtangaben des Kunden im Schritt „Kunde“ vervollständigen.");
    return {
      tone: "brand",
      actor: "staff",
      actorLabel: tx("Сотруднику", "Mitarbeitende"),
      message,
      ctaLabel: tx("К шагу «Клиент»", "Zum Schritt „Kunde“"),
      targetStep: "client",
      targetFieldId: first === "Identity document is not verified" || first === "Contract details of the representatives are missing"
        ? WIZARD_ANCHOR_IDS.identityDocument
        : undefined,
    };
  }

  // 4. Step 2 specialty
  if (!input.hasSpecialties) {
    return {
      tone: "brand",
      actor: "staff",
      actorLabel: tx("Сотруднику", "Mitarbeitende"),
      message: tx(
        "Выберите хотя бы одну специализацию — от неё зависят медицинские виды работ и смета.",
        "Mindestens eine Fachrichtung wählen – davon hängen Leistungsarten und Kostenvoranschlag ab.",
      ),
      ctaLabel: tx("Выбрать специализацию", "Fachrichtung wählen"),
      targetStep: "request",
      targetFieldId: WIZARD_ANCHOR_IDS.serviceSpecialties,
    };
  }

  // 5. Step 3 payer / AML / waiting on payer
  const payerBlockers = countBlockersForStep(input.openBlockingReasons, "payer_compliance");
  if (input.amlPending) {
    return {
      tone: "brand",
      actor: "staff",
      actorLabel: tx("Сотруднику", "Mitarbeitende"),
      message: tx(
        "Требуется усиленная AML-проверка (§ 15 GwG): заполните форму и подпишите документ.",
        "Verstärkte AML-Prüfung (§ 15 GwG) erforderlich: Formular ausfüllen und unterschreiben.",
      ),
      ctaLabel: tx("К AML-проверке", "Zur AML-Prüfung"),
      targetStep: "payer_compliance",
      targetFieldId: WIZARD_ANCHOR_IDS.enhancedCheckSection,
    };
  }
  if (input.payerLinkWaiting) {
    return {
      tone: "info",
      actor: "payer",
      actorLabel: tx("Ожидаем плательщика", "Warten auf Zahler"),
      message: tx(
        "Ссылка отправлена плательщику. Пока ждём анкету — можно оформить услуги и смету на шаге 4.",
        "Der Link wurde an den Zahler gesendet. Währenddessen können Leistungen und Angebot in Schritt 4 vorbereitet werden.",
      ),
      ctaLabel: tx("К заказу и смете", "Zu Auftrag & Angebot"),
      targetStep: "order_docs",
      targetSubtab: "services",
    };
  }
  if (input.riskStatus === "awaiting_answers") {
    return {
      tone: "info",
      actor: "client",
      actorLabel: tx("Ожидаем уточнения", "Warten auf Rückmeldung"),
      message: tx(
        "Запрошены дополнительные сведения по оценке риска. Пока ждём — можно готовить услуги заказа.",
        "Zusätzliche Angaben zur Risikobewertung angefordert. Währenddessen können Leistungen vorbereitet werden.",
      ),
      ctaLabel: tx("К проверке риска", "Zur Risikobewertung"),
      targetStep: "payer_compliance",
      targetFieldId: WIZARD_ANCHOR_IDS.riskAssessmentSection,
    };
  }
  if (payerBlockers.length > 0) {
    return {
      tone: "brand",
      actor: "staff",
      actorLabel: tx("Сотруднику", "Mitarbeitende"),
      message: tx(
        "Заполните раздел «Оплата и проверки» (получатель счёта, плательщик, согласия).",
        "Bereich „Zahlung & Prüfung“ vervollständigen (Rechnungsempfänger, Zahler, Einwilligungen).",
      ),
      ctaLabel: tx("К оплате и проверкам", "Zu Zahlung & Prüfung"),
      targetStep: "payer_compliance",
      targetFieldId: WIZARD_ANCHOR_IDS.payerSection,
    };
  }

  // 6. Step 4A services / period / quote
  if (input.orderLinesUnsaved) {
    return {
      tone: "warning",
      actor: "staff",
      actorLabel: tx("Сотруднику", "Mitarbeitende"),
      message: tx(
        "Позиции заказа изменены — сохраните договор и заказ, чтобы обновить документы и смету.",
        "Auftragspositionen wurden geändert – Vertrag und Auftrag speichern, um Dokumente und Angebot zu aktualisieren.",
      ),
      ctaLabel: tx("К позициям заказа", "Zu den Positionen"),
      targetStep: "order_docs",
      targetSubtab: "services",
      targetFieldId: WIZARD_ANCHOR_IDS.orderServiceSelect,
    };
  }

  const orderBlockers = countBlockersForStep(input.openBlockingReasons, "order_docs");
  const serviceBlocker = orderBlockers.find((reason) => readinessReasonOrderSubtab(reason) === "services");
  if (input.periodIssueCount > 0 || serviceBlocker || !input.quoteAndPrepaymentReady) {
    return {
      tone: "brand",
      actor: "staff",
      actorLabel: tx("Сотруднику", "Mitarbeitende"),
      message: input.periodIssueCount > 0
        ? tx("Укажите корректный период заказа (начало и окончание).", "Gültigen Auftragszeitraum (Beginn und Ende) angeben.")
        : tx(
            "Подберите услуги, медицинские виды работ и подтвердите смету на шаге 4.",
            "Leistungen und medizinische Leistungsarten festlegen und Kostenvoranschlag in Schritt 4 bestätigen.",
          ),
      ctaLabel: tx("К услугам и смете", "Zu Leistungen & Angebot"),
      targetStep: "order_docs",
      targetSubtab: "services",
      targetFieldId: input.periodIssueCount > 0
        ? WIZARD_ANCHOR_IDS.orderDateFrom
        : serviceBlocker === "Quote is not accepted" || !input.quoteAndPrepaymentReady
          ? WIZARD_ANCHOR_IDS.quoteSection
          : WIZARD_ANCHOR_IDS.orderServiceSelect,
    };
  }

  // 7. Step 4B consents & documents pack
  if (orderBlockers.length > 0) {
    return {
      tone: "brand",
      actor: "staff",
      actorLabel: tx("Сотруднику", "Mitarbeitende"),
      message: tx(
        `Подготовьте комплект документов и согласий (осталось пунктов: ${orderBlockers.length}).`,
        `Dokumentenpaket und Einwilligungen vorbereiten (noch offen: ${orderBlockers.length}).`,
      ),
      ctaLabel: tx("К комплекту документов", "Zum Dokumentenpaket"),
      targetStep: "order_docs",
      targetSubtab: "docs",
    };
  }

  // 8. Step 5 signing & release
  if (input.signingPendingExternal) {
    return {
      tone: "info",
      actor: "client",
      actorLabel: tx("Ожидаем подпись", "Warten auf Unterschrift"),
      message: tx(
        "Документы отправлены на электронную подпись — отслеживайте статус сторон на шаге 5.",
        "Dokumente zur elektronischen Unterschrift gesendet – Status der Parteien in Schritt 5 verfolgen.",
      ),
      ctaLabel: tx("К подписанию", "Zur Unterschrift"),
      targetStep: "signing_release",
      targetFieldId: WIZARD_ANCHOR_IDS.signingPackage,
    };
  }

  return {
    tone: "brand",
    actor: "staff",
    actorLabel: tx("Сотруднику", "Mitarbeitende"),
    message: tx(
      "Документы подготовлены — отправьте пакет на подпись и подтвердите заказ со стороны GMED.",
      "Dokumente sind bereit – Paket zur Unterschrift senden und Auftrag seitens GMED bestätigen.",
    ),
    ctaLabel: tx("К подписанию", "Zur Unterschrift"),
    targetStep: "signing_release",
    targetFieldId: WIZARD_ANCHOR_IDS.signingPackage,
  };
}
