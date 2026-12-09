import { SectionHeading } from "@/components/ui/section-heading";
import {
  useCallback,
  useDeferredValue,
  useEffect,
  useMemo,
  useState,
  type FormEvent,
  type ReactNode,
} from "react";
import {
  BadgeCheck,
  CalendarClock,
  ChartNoAxesCombined,
  ContactRound,
  Files,
  GraduationCap,
  Languages,
  ListChecks,
  Phone,
  ReceiptText,
  Scale,
  Settings2,
  UserRoundPlus,
  UsersRound,
  Wallet,
  type LucideIcon,
  RefreshCcw,
  Search,
  Plus,
  Trash2,
  X,
} from "lucide-react";
import { useParams } from "react-router-dom";

import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import {
  CitizenshipMultiSelect,
  citizenshipFieldLabel,
  normalizeCitizenships,
} from "@/components/ui/citizenship-multi-select";
import {
  DataTablePager,
  useDataTablePagination,
} from "@/components/data-table/data-table-pager";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import { ToolbarField } from "@/components/data-table/toolbar-field";
import type { ColumnDef } from "@/components/data-table/types";
import {
  AdminSheetScaffold,
  SheetActionsFooter,
  SheetFormFooter,
} from "@/components/admin-page-patterns";
import { ReadOnlyScope } from "@/components/read-only-scope";
import { FilePicker } from "@/components/ui/file-picker";
import { Input } from "@/components/ui/input";
import { MoneyInput } from "@/components/ui/money-input";
import { moneyInputText, parseMoneyInput } from "@/lib/money";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import {
  Banner,
  Field,
  PageHeader,
  Section,
  StatusBadge,
  checkboxClass,
  inputClass as shellInputClass,
  selectClass as shellSelectClass,
  textareaClass,
} from "@/components/ui-shell";
import { ApiRequestError, apiFetch, downloadApiFile } from "@/lib/api";
import { isValidEmailAddress } from "@/lib/contact-validation";
import { useAuth } from "@/lib/auth";
import { formatAppDate } from "@/lib/app-time-zone";
import { useLang, type Translations } from "@/lib/i18n";
import { formatCount, type PluralWords } from "@/lib/i18n/plural";
import { hasCapability } from "@/lib/permissions";
import { formatRoleLabel } from "@/lib/role-labels";
import { cn } from "@/lib/utils";

const inputClass = cn(
  shellInputClass,
  "text-base lg:text-sm pointer-coarse:h-11 pointer-coarse:text-base",
);
const selectClass = cn(
  shellSelectClass,
  "pointer-coarse:h-11",
);
import { useAppointmentLabels } from "@/pages/appointments/model/labels";
import {
  buildInterpreterLanguagesPath,
  buildInterpreterListPath,
  buildInterpreterProfileDocumentDownloadPath,
  buildInterpreterProfileDocumentsPath,
  canCreateInterpreterUserAccount,
  canEditInterpreterProfiles,
  emptyInterpreterLanguage,
  interpreterLanguageRecordToForm,
  interpreterLanguagesToPayload,
  nextInterpreterFormKey,
  normalizeInterpreterAccountDraft,
  resolveInterpreterAssignmentEligibility,
  type InterpreterAssignmentEligibilityCode,
  type InterpreterLanguageForm,
  type InterpreterLanguageRecord,
} from "./interpreters.model";

type InterpreterRecord = {
  id: string;
  name: string;
  email: string;
  role: string;
  is_active: boolean;
  profile_source?: "user" | "standalone";
  profile: InterpreterProfile;
  profile_updated_at: string | null;
};

type InterpreterProfile = Record<string, unknown>;

type CreatedInterpreterUser = {
  id: string;
  name: string;
  email: string;
  role: string;
  is_active: boolean;
};

type InterpreterOperations = {
  summary: Record<string, unknown>;
  patients: Record<string, unknown>[];
  upcoming_appointments: Record<string, unknown>[];
  active_tasks: Record<string, unknown>[];
  recent_reports: Record<string, unknown>[];
  billing_lines: Record<string, unknown>[];
};

type UploadedProfileDocument = {
  id: string;
  original_filename: string;
  mime_type: string;
  file_size: number;
};

type CredentialForm = {
  formKey: string;
  credentialType: string;
  title: string;
  issuer: string;
  issuedAt: string;
  expiresAt: string;
  documentUrl: string;
  documentId: string;
  documentName: string;
  notes: string;
};

type InterpreterProfileForm = {
  gender: string;
  birthDate: string;
  /** ISO codes; several citizenships (client decision 2026-11-02). */
  citizenships: string[];
  status: string;
  contractType: string;
  contractStartDate: string;
  contractEndDate: string;
  employmentKind: string;
  phone: string;
  emailSecure: boolean;
  address: string;
  emergencyContact: string;
  workCountries: string;
  workLocations: string;
  languageProfile: string;
  certificates: string;
  credentials: CredentialForm[];
  medicalKnowledge: string;
  trainingHistory: string;
  confidentialityStatus: string;
  confidentialitySignedAt: string;
  confidentialityDocumentUrl: string;
  confidentialityDocumentId: string;
  confidentialityDocumentName: string;
  avvStatus: string;
  avvSignedAt: string;
  avvDocumentUrl: string;
  avvDocumentId: string;
  avvDocumentName: string;
  gdprTrainingAt: string;
  workPermitValidUntil: string;
  hourlyRate: string;
  salaryClass: string;
  bankDetails: string;
  taxNumber: string;
  ustIdnr: string;
  billingStatus: string;
  weeklyCapacityHours: string;
  accessLevel: string;
  autoBlockPolicy: string;
  internalNotes: string;
  equipment: string;
  retentionDeleteAt: string;
  erasureRequestStatus: string;
};

type CreateInterpreterAccountForm = {
  name: string;
  email: string;
  password: string;
  role: "interpreter" | "teamlead_interpreter";
  status: string;
  contractType: string;
  employmentKind: string;
  createUserAccount: boolean;
};


function asProfile(value: unknown): InterpreterProfile {
  return value && typeof value === "object" && !Array.isArray(value)
    ? (value as InterpreterProfile)
    : {};
}

function nested(profile: InterpreterProfile, key: string) {
  return asProfile(profile[key]);
}

function text(value: unknown) {
  return typeof value === "string" || typeof value === "number"
    ? String(value)
    : "";
}

function bool(value: unknown) {
  return value === true;
}

function listText(value: unknown) {
  return Array.isArray(value)
    ? value.filter((item) => typeof item === "string").join(", ")
    : text(value);
}

function parseList(value: string) {
  return value
    .split(",")
    .map((item) => item.trim())
    .filter(Boolean);
}

function displayValue(value: unknown, fallback = "-") {
  if (typeof value === "number") return Number.isInteger(value) ? String(value) : value.toFixed(2);
  if (typeof value === "string" && value.trim()) return value;
  return fallback;
}

/**
 * State of an order line in words: the staff sheet printed the stored code
 * («бухгалтерия approved», release QA D R-08). Same words as on the order.
 */
function billingLineStatusLabel(value: unknown, lang: string): string {
  const de = lang === "de";
  switch (value) {
    case "planned":
      return de ? "Geplant" : "Запланировано";
    case "delivered":
      return de ? "Erbracht" : "Оказано";
    case "approved":
      return de ? "Freigegeben" : "Утверждено";
    case "invoiced":
      return de ? "Abgerechnet" : "Выставлен счёт";
    case "cancelled":
      return de ? "Storniert" : "Отменено";
    default:
      return displayValue(value);
  }
}

function taskPriorityLabel(value: unknown, lang: string): string {
  const de = lang === "de";
  switch (value) {
    case "urgent":
      return de ? "Dringend" : "Срочно";
    case "high":
      return de ? "Hoch" : "Высокий";
    case "normal":
      return de ? "Normal" : "Обычный";
    case "low":
      return de ? "Niedrig" : "Низкий";
    default:
      return displayValue(value);
  }
}

function displayNumber(value: unknown, suffix = "") {
  // "1.25" from the server reads "1,25" in both interface languages.
  const rawValue = displayValue(value, "0");
  const textValue = /^-?\d+\.\d+$/.test(rawValue) ? rawValue.replace(".", ",") : rawValue;
  return suffix ? `${textValue}${suffix}` : textValue;
}

type StaffPageCopy = ReturnType<typeof staffPageCopy>;

/**
 * A load failure in the user's language: network and timeout errors are
 * already translated by the API client; a server answer ("Failed to load
 * interpreter profiles") is replaced by the page's own text (QA E-34).
 */
function translatedLoadError(error: unknown, fallback: string) {
  if (
    error instanceof ApiRequestError &&
    (error.code === "network" || error.code === "timeout")
  ) {
    return error.message;
  }
  return fallback;
}

function staffPageCopy(lang: "de" | "ru") {
  if (lang === "de") {
    return {
      title: "Mitarbeitende",
      subtitle: "Verträge, Compliance, Verfügbarkeit und interne Mitarbeiterdaten.",
      newInternalEmployee: "Neue Mitarbeitende",
      newExternalInterpreter: "Neuer externer Dolmetscher",
      refresh: "Aktualisieren",
      createAccountTitle: "Mitarbeiterkonto erstellen",
      createExternalProfileTitle: "Externes Dolmetscherprofil erstellen",
      createAccountDescription:
        "Interne Mitarbeitende können ein Benutzerkonto erhalten. Externe Auftragnehmer bleiben außerhalb der Benutzerverwaltung.",
      createExternalProfileDescription:
        "Erstellen Sie ein externes Dolmetscherprofil ohne Benutzerkonto.",
      createAccountInUsers: "Konto in Benutzer erstellen",
      externalAccountBlocked: "Externe Auftragnehmer können nicht als Benutzerkonto erstellt werden.",
      userAccountPermissionRequired:
        "Benutzerkonten werden von der Benutzerverwaltung (CEO / IT-Admin) erstellt.",
      selfPayEditHint:
        "Vergütungs- und Finanzdaten des eigenen Profils können nur von einer anderen Führungskraft geändert werden.",
      financeEditForbiddenHint:
        "Finanzdaten von Dolmetschern dürfen nur vom Teamlead Dolmetscher oder vom CEO geändert werden.",
      createAccount: "Konto erstellen",
      createStaffProfile: "Profil erstellen",
      creating: "Wird erstellt...",
      employees: "Mitarbeitende",
      search: "Suchen",
      allStatuses: "Alle Status",
      allContractTypes: "Alle Vertragsarten",
      clearFilters: "Filter zurücksetzen",
      noEmployees: "Keine Mitarbeitenden gefunden.",
      save: "Speichern",
      saving: "Speichert...",
      coreData: "A. Kerndaten",
      status: "Status",
      assignmentEligibility: "AVV / Einsatzbereit",
      contractType: "Vertragsart",
      employmentKind: "Intern / extern",
      userAccount: "Benutzerkonto",
      existsInUsers: "Existiert in Benutzer",
      noUserAccount: "Kein Benutzerkonto",
      noStatus: "kein Status",
      notSet: "Nicht gesetzt",
      name: "Name",
      email: "E-Mail",
      temporaryPassword: "Temporäres Passwort",
      role: "Rolle",
      loadFailed: "Laden fehlgeschlagen",
      listLoadFailed: "Die Mitarbeiterliste konnte nicht geladen werden. Bitte laden Sie die Seite neu.",
      saveFailed: "Speichern fehlgeschlagen",
      uploadSavedNotice: "Dokument hochgeladen. Speichern Sie das Profil, um den Link zu behalten.",
      uploadFailed: "Hochladen fehlgeschlagen",
      downloadFailed: "Herunterladen fehlgeschlagen",
      profileSaved: "Profil gespeichert",
      internalOnlyError: "Nur interne Mitarbeitende können als Benutzerkonto erstellt werden.",
      nameRequired: "Name ist erforderlich.",
      nameEmailRequired: "Name und E-Mail sind für Benutzerkonten erforderlich.",
      emailInvalid: "Die E-Mail-Adresse ist ungültig. Beispiel: name@example.de.",
      passwordLengthError: "Das Passwort muss mindestens 8 Zeichen enthalten.",
      accountCreated: "Mitarbeiterkonto erstellt",
      staffProfileCreated: "Mitarbeiterprofil erstellt",
      createAccountFailed: "Mitarbeiterkonto konnte nicht erstellt werden",
      createStaffProfileFailed: "Mitarbeiterprofil konnte nicht erstellt werden",
      roles: {
        interpreter: "Dolmetscher",
        teamlead_interpreter: "Teamlead Dolmetscher",
        external_staff: "Externe Mitarbeitende",
        standalone_staff: "Mitarbeiterprofil",
      },
      statuses: {
        active: "Aktiv",
        vacation: "Urlaub",
        sick: "Krank",
        training: "Training",
        blocked: "Gesperrt",
        terminated: "Beendet",
      },
      contractTypes: {
        employee: "Mitarbeiter",
        freelancer: "Freelancer",
        hourly: "Stundenbasis",
      },
      employmentKinds: {
        internal: "Intern",
        external: "Extern",
      },
      eligibility: {
        blocked: "Gesperrt",
        avvMissing: "AVV fehlt",
        standaloneOnly: "Nur Profil",
        eligible: "Einsatzbereit",
      },
      profile: {
        gender: "Geschlecht",
        birthDate: "Geburtsdatum",
        contractDates: "Vertragsbeginn / -ende",
        contactAvailability: "B. Kontakt und Verfügbarkeit",
        phone: "Telefon",
        emailSecurity: "E-Mail-Sicherheit",
        secureEmailVerified: "Sichere E-Mail bestätigt",
        address: "Adresse",
        emergencyContact: "Notfallkontakt",
        workCountries: "Einsatzländer",
        workLocations: "Einsatzorte",
        qualificationLanguages: "C. Qualifikation und Sprachen",
        structuredLanguages: "Strukturierte Sprachen",
        addLanguage: "Sprache hinzufügen",
        loadingLanguages: "Sprachen werden geladen...",
        languageCode: "Code",
        languageLabel: "Bezeichnung",
        cefr: "GER",
        notSet: "Nicht gesetzt",
        proficiency: "Niveau",
        native: "Muttersprache",
        fluent: "Fließend",
        working: "Arbeitssicher",
        basic: "Basis",
        unknown: "Unbekannt",
        specialization: "Spezialisierung",
        remove: "Entfernen",
        noLanguages: "Noch keine strukturierten Sprachen.",
        certificates: "Zertifikate",
        medicalKnowledge: "Medizinisches Wissen",
        trainingHistory: "Schulungshistorie",
        structuredCredentials: "Strukturierte Nachweise",
        addCredential: "Nachweis hinzufügen",
        type: "Typ",
        certificate: "Zertifikat",
        swornInterpreter: "Vereidigter Dolmetscher",
        medicalTranslation: "Medizinische Übersetzung",
        training: "Schulung",
        title: "Titel",
        issuer: "Aussteller",
        validDates: "Gültigkeitsdaten",
        document: "Dokument",
        downloadDocument: "Dokument herunterladen",
        notes: "Notizen",
        noCredentials: "Noch keine strukturierten Nachweise.",
        legalCompliance: "D. Rechtliches und Compliance",
        confidentiality: "Vertraulichkeit",
        signedAt: "Unterzeichnet am",
        signed: "Unterzeichnet",
        missing: "Fehlt",
        avvWorkContract: "AVV / Arbeitsvertrag",
        pending: "Ausstehend",
        avvSignedAt: "AVV unterzeichnet am",
        avvDocument: "AVV-Dokument",
        gdprTraining: "DSGVO-Schulung",
        workPermitValidUntil: "Arbeitserlaubnis gültig bis",
        financeAccess: "E. Finanzen und Zugriff",
        hourlyRate: "Stundensatz",
        salaryClass: "Gehaltsklasse",
        billingStatus: "Abrechnungsstatus",
        unpaid: "Offen",
        paid: "Bezahlt",
        overdue: "Überfällig",
        bankDetails: "Bankdaten",
        taxNumber: "Steuernummer",
        ustIdnr: "USt-IdNr.",
        accessLevel: "Zugriffsstufe",
        appointmentOnly: "Nur Termine",
        medicalDataShared: "Medizinische Daten freigegeben",
        fullAccess: "Voller Zugriff",
        autoBlockPolicy: "Automatische Sperre",
        immediate: "Sofort",
        afterOneHour: "Nach einer Stunde",
        performanceWorkload: "F. Leistung und Live-Auslastung",
        weeklyCapacityHours: "Wochenkapazität (Stunden)",
        bookedThisWeek: "Diese Woche gebucht",
        capacity: "Kapazität",
        utilization: "Auslastung",
        averageScore: "Durchschnittsbewertung",
        feedback: "Feedback",
        next30Days: "Nächste 30 Tage",
        activeTasks: "Aktive Aufgaben",
        noActiveTasks: "Keine aktiven Aufgaben",
        overdueTasks: "Überfällige Aufgaben",
        loadingWorkload: "Auslastung wird geladen...",
        assignedPatients: "Zugewiesene Patienten",
        noAssignedPatients: "Keine zugewiesenen Patienten",
        hoursSuffix: " Std.",
        next: "nächster",
        upcomingAppointments: "Kommende Termine",
        noUpcomingAppointments: "Keine kommenden Termine",
        due: "fällig",
        recentReports: "Aktuelle Berichte",
        noReports: "Keine Berichte",
        billing: "Abrechnung",
        billingLines: "Abrechnungspositionen",
        noBillingLines: "Keine synchronisierten Abrechnungspositionen",
        internalManagement: "I. Internes Management",
        internalNotes: "Interne Notizen",
        equipment: "Ausstattung",
        retentionDeleteAt: "Löschdatum",
        erasureRequestStatus: "Löschanfrage-Status",
        loadingProfiles: "Mitarbeiterprofile werden geladen...",
      },
    };
  }

  return {
    title: "Сотрудники",
    subtitle: "Договоры, комплаенс, доступность и данные внутренних сотрудников.",
    newInternalEmployee: "Новый сотрудник",
    newExternalInterpreter: "Новый внешний переводчик",
    refresh: "Обновить",
    createAccountTitle: "Создать аккаунт сотрудника",
    createExternalProfileTitle: "Создать профиль внешнего переводчика",
    createAccountDescription:
      "Внутренним сотрудникам можно создать аккаунт пользователя. Внешние подрядчики остаются вне Users.",
    createExternalProfileDescription:
      "Создайте профиль внешнего переводчика без аккаунта пользователя.",
    createAccountInUsers: "Создать аккаунт в Users",
    externalAccountBlocked: "Внешних подрядчиков нельзя создавать как аккаунты пользователей.",
    userAccountPermissionRequired:
      "Аккаунты пользователей создаются в управлении пользователями (CEO / IT-администратор).",
    selfPayEditHint:
      "Финансовые данные собственного профиля может изменять только другой руководитель (CEO или другой тимлид).",
    financeEditForbiddenHint:
      "Изменять финансовые данные переводчиков может только тимлид переводчиков или CEO.",
    createAccount: "Создать аккаунт",
    createStaffProfile: "Создать профиль",
    creating: "Создаётся...",
    employees: "Сотрудники",
    search: "Поиск",
    allStatuses: "Все статусы",
    allContractTypes: "Все типы договора",
    clearFilters: "Сбросить фильтры",
    noEmployees: "Сотрудники не найдены.",
    save: "Сохранить",
    saving: "Сохранение...",
    coreData: "A. Основные данные",
    status: "Статус",
    assignmentEligibility: "Допуск к приёмам",
    contractType: "Тип договора",
    employmentKind: "Внутренний / внешний",
    userAccount: "Аккаунт пользователя",
    existsInUsers: "Есть в пользователях",
    noUserAccount: "Без аккаунта пользователя",
    noStatus: "нет статуса",
    notSet: "Не указано",
    name: "Имя",
    email: "Электронная почта",
    temporaryPassword: "Временный пароль",
    role: "Роль",
    loadFailed: "Не удалось загрузить",
    listLoadFailed: "Не удалось загрузить список сотрудников. Обновите страницу.",
    saveFailed: "Не удалось сохранить",
    uploadSavedNotice: "Документ загружен. Сохраните профиль, чтобы закрепить ссылку.",
    uploadFailed: "Не удалось загрузить документ",
    downloadFailed: "Не удалось скачать документ",
    profileSaved: "Профиль сохранён",
    internalOnlyError: "Только внутренним сотрудникам можно создать аккаунт пользователя.",
    nameRequired: "Имя обязательно.",
    nameEmailRequired: "Имя и электронная почта обязательны для аккаунта пользователя.",
    emailInvalid: "Электронная почта указана неверно. Пример: name@example.de.",
    passwordLengthError: "Пароль должен содержать минимум 8 символов.",
    accountCreated: "Аккаунт сотрудника создан",
    staffProfileCreated: "Профиль сотрудника создан",
    createAccountFailed: "Не удалось создать аккаунт сотрудника",
    createStaffProfileFailed: "Не удалось создать профиль сотрудника",
    roles: {
      interpreter: "Переводчик",
      teamlead_interpreter: "Тимлид переводчиков",
      external_staff: "Внешний сотрудник",
      standalone_staff: "Профиль сотрудника",
    },
    statuses: {
      active: "Активен",
      vacation: "Отпуск",
      sick: "Больничный",
      training: "Обучение",
      blocked: "Заблокирован",
      terminated: "Уволен",
    },
    contractTypes: {
      employee: "Сотрудник",
      freelancer: "Фрилансер",
      hourly: "Почасовой",
    },
    employmentKinds: {
      internal: "Внутренний",
      external: "Внешний",
    },
    eligibility: {
      blocked: "Не допускается",
      avvMissing: "Нет AVV",
      standaloneOnly: "Только профиль",
      eligible: "Допущен",
    },
    profile: {
      gender: "Пол",
      birthDate: "Дата рождения",
      contractDates: "Начало / конец договора",
      contactAvailability: "B. Контакты и доступность",
      phone: "Телефон",
      emailSecurity: "Безопасность электронной почты",
      secureEmailVerified: "Защищённая электронная почта подтверждена",
      address: "Адрес",
      emergencyContact: "Экстренный контакт",
      workCountries: "Страны работы",
      workLocations: "Локации работы",
      qualificationLanguages: "C. Квалификация и языки",
      structuredLanguages: "Структурированные языки",
      addLanguage: "Добавить язык",
      loadingLanguages: "Языки загружаются...",
      languageCode: "Код",
      languageLabel: "Название",
      cefr: "CEFR",
      notSet: "Не указано",
      proficiency: "Уровень",
      native: "Родной",
      fluent: "Свободно",
      working: "Рабочий",
      basic: "Базовый",
      unknown: "Неизвестно",
      specialization: "Специализация",
      remove: "Удалить",
      noLanguages: "Структурированные языки ещё не добавлены.",
      certificates: "Сертификаты",
      medicalKnowledge: "Медицинские знания",
      trainingHistory: "История обучения",
      structuredCredentials: "Структурированные документы",
      addCredential: "Добавить документ",
      type: "Тип",
      certificate: "Сертификат",
      swornInterpreter: "Присяжный переводчик",
      medicalTranslation: "Медицинский перевод",
      training: "Обучение",
      title: "Название",
      issuer: "Кем выдано",
      validDates: "Даты действия",
      document: "Документ",
      downloadDocument: "Скачать документ",
      notes: "Заметки",
      noCredentials: "Структурированные документы ещё не добавлены.",
      legalCompliance: "D. Юридические данные и комплаенс",
      confidentiality: "Конфиденциальность",
      signedAt: "Подписано",
      signed: "Подписано",
      missing: "Отсутствует",
      avvWorkContract: "AVV / трудовой договор",
      pending: "Ожидает",
      avvSignedAt: "AVV подписан",
      avvDocument: "Документ AVV",
      gdprTraining: "Обучение GDPR",
      workPermitValidUntil: "Разрешение на работу до",
      financeAccess: "E. Финансы и доступ",
      hourlyRate: "Почасовая ставка",
      salaryClass: "Класс оплаты",
      billingStatus: "Статус оплаты",
      unpaid: "Не оплачено",
      paid: "Оплачено",
      overdue: "Просрочено",
      bankDetails: "Банковские данные",
      taxNumber: "Налоговый номер",
      ustIdnr: "USt-IdNr.",
      accessLevel: "Уровень доступа",
      appointmentOnly: "Только приёмы",
      medicalDataShared: "Медицинские данные доступны",
      fullAccess: "Полный доступ",
      autoBlockPolicy: "Автоблокировка",
      immediate: "Сразу",
      afterOneHour: "Через час",
      performanceWorkload: "F. Производительность и текущая нагрузка",
      weeklyCapacityHours: "Недельная ёмкость (часы)",
      bookedThisWeek: "Забронировано на этой неделе",
      capacity: "Ёмкость",
      utilization: "Загрузка",
      averageScore: "Средняя оценка",
      feedback: "Отзывы",
      next30Days: "Следующие 30 дней",
      activeTasks: "Активные задачи",
      noActiveTasks: "Нет активных задач",
      overdueTasks: "Просроченные задачи",
      loadingWorkload: "Нагрузка загружается...",
      assignedPatients: "Привязанные пациенты",
      noAssignedPatients: "Нет привязанных пациентов",
      hoursSuffix: " ч",
      next: "следующий",
      upcomingAppointments: "Ближайшие приёмы",
      noUpcomingAppointments: "Нет ближайших приёмов",
      due: "срок",
      recentReports: "Последние отчёты",
      noReports: "Нет отчётов",
      billing: "бухгалтерия",
      billingLines: "Строки расчёта",
      noBillingLines: "Нет синхронизированных строк расчёта",
      internalManagement: "I. Внутреннее управление",
      internalNotes: "Внутренние заметки",
      equipment: "Оборудование",
      retentionDeleteAt: "Дата удаления",
      erasureRequestStatus: "Статус запроса на удаление",
      loadingProfiles: "Профили сотрудников загружаются...",
    },
  };
}

function staffRoleBadgeClass(role: string) {
  switch (role) {
    case "teamlead_interpreter":
      return "border-violet-200 bg-violet-50 text-violet-700";
    case "interpreter":
      return "border-sky-200 bg-sky-50 text-sky-700";
    case "external_staff":
      return "border-amber-200 bg-amber-50 text-amber-700";
    default:
      return "border-border bg-muted/40 text-foreground";
  }
}

function staffRoleLabel(role: string, copy: StaffPageCopy, translations: Translations) {
  switch (role) {
    case "external_staff":
      return copy.roles.external_staff;
    case "standalone_staff":
      return copy.roles.standalone_staff;
    default:
      return formatRoleLabel(role, translations);
  }
}

function staffStatusLabel(status: string, copy: StaffPageCopy) {
  return copy.statuses[status as keyof typeof copy.statuses] ?? (status || copy.noStatus);
}

function staffContractTypeLabel(contractType: string, copy: StaffPageCopy) {
  return (
    copy.contractTypes[contractType as keyof typeof copy.contractTypes] ??
    (contractType || copy.notSet)
  );
}

function staffEmploymentKindLabel(employmentKind: string, copy: StaffPageCopy) {
  return (
    copy.employmentKinds[employmentKind as keyof typeof copy.employmentKinds] ??
    (employmentKind || copy.notSet)
  );
}

function assignmentEligibilityLabel(
  code: InterpreterAssignmentEligibilityCode,
  copy: StaffPageCopy,
) {
  switch (code) {
    case "blocked":
      return copy.eligibility.blocked;
    case "avv_missing":
      return copy.eligibility.avvMissing;
    case "standalone_only":
      return copy.eligibility.standaloneOnly;
    case "eligible":
      return copy.eligibility.eligible;
  }
}

function assignmentEligibilityTone(
  code: InterpreterAssignmentEligibilityCode,
): "error" | "warning" | "neutral" | "success" {
  switch (code) {
    case "blocked":
      return "error";
    case "avv_missing":
      return "warning";
    case "standalone_only":
      return "neutral";
    case "eligible":
      return "success";
  }
}

/** A date of the workload block as DD.MM.YYYY (the rule of the whole UI). */
function compactDate(value: unknown) {
  return typeof value === "string" && value ? formatAppDate(value) || value : "-";
}

const WORKLOAD_APPOINTMENT_WORDS: PluralWords = {
  ru: ["приём", "приёма", "приёмов"],
  de: ["Termin", "Termine"],
};

function emptyCredential(): CredentialForm {
  return {
    formKey: nextInterpreterFormKey(),
    credentialType: "certificate",
    title: "",
    issuer: "",
    issuedAt: "",
    expiresAt: "",
    documentUrl: "",
    documentId: "",
    documentName: "",
    notes: "",
  };
}

function emptyCreateInterpreterAccountForm(): CreateInterpreterAccountForm {
  return {
    name: "",
    email: "",
    password: "",
    role: "interpreter",
    status: "active",
    contractType: "employee",
    employmentKind: "internal",
    createUserAccount: true,
  };
}

function credentialsToForm(value: unknown): CredentialForm[] {
  return Array.isArray(value)
    ? value
        .map((item) => asProfile(item))
        .map((item) => ({
          formKey: nextInterpreterFormKey(),
          credentialType: text(item.credentialType) || "certificate",
          title: text(item.title),
          issuer: text(item.issuer),
          issuedAt: text(item.issuedAt),
          expiresAt: text(item.expiresAt),
          documentUrl: text(item.documentUrl),
          documentId: text(item.documentId),
          documentName: text(item.documentName),
          notes: text(item.notes),
        }))
        .filter(
          (item) =>
            item.title || item.issuer || item.documentUrl || item.documentId,
        )
    : [];
}

function credentialsToProfile(credentials: CredentialForm[]) {
  return credentials
    .filter((credential) => credential.title.trim())
    .map((credential) => ({
      credentialType: credential.credentialType || "certificate",
      title: credential.title.trim(),
      issuer: credential.issuer.trim(),
      issuedAt: credential.issuedAt,
      expiresAt: credential.expiresAt,
      documentUrl: credential.documentUrl.trim(),
      documentId: credential.documentId,
      notes: credential.notes.trim(),
    }));
}

function profileToForm(profile: InterpreterProfile): InterpreterProfileForm {
  const contact = nested(profile, "contact");
  const compliance = nested(profile, "compliance");
  const finance = nested(profile, "finance");
  const access = nested(profile, "access");

  return {
    gender: text(profile.gender),
    birthDate: text(profile.birthDate),
    citizenships: Array.isArray(profile.citizenships)
      ? normalizeCitizenships(profile.citizenships.filter((code): code is string => typeof code === "string"))
      : [],
    status: text(profile.status) || "active",
    contractType: text(profile.contractType),
    contractStartDate: text(profile.contractStartDate),
    contractEndDate: text(profile.contractEndDate),
    employmentKind: text(profile.employmentKind),
    phone: text(profile.phone) || text(contact.phone),
    emailSecure: bool(profile.emailSecure ?? contact.emailSecure),
    address: text(profile.address) || text(contact.address),
    emergencyContact:
      text(profile.emergencyContact) || text(contact.emergencyContact),
    workCountries: listText(profile.workCountries),
    workLocations: listText(profile.workLocations),
    languageProfile: text(profile.languageProfile),
    certificates: text(profile.certificates),
    credentials: credentialsToForm(profile.credentials),
    medicalKnowledge: text(profile.medicalKnowledge),
    trainingHistory: text(profile.trainingHistory),
    confidentialityStatus:
      text(profile.confidentialityStatus) ||
      text(compliance.confidentialityStatus),
    confidentialitySignedAt:
      text(profile.confidentialitySignedAt) ||
      text(compliance.confidentialitySignedAt),
    confidentialityDocumentUrl:
      text(profile.confidentialityDocumentUrl) ||
      text(compliance.confidentialityDocumentUrl),
    confidentialityDocumentId:
      text(profile.confidentialityDocumentId) ||
      text(compliance.confidentialityDocumentId),
    confidentialityDocumentName:
      text(profile.confidentialityDocumentName) ||
      text(compliance.confidentialityDocumentName),
    avvStatus: text(profile.avvStatus) || text(compliance.avvStatus),
    avvSignedAt: text(profile.avvSignedAt) || text(compliance.avvSignedAt),
    avvDocumentUrl:
      text(profile.avvDocumentUrl) || text(compliance.avvDocumentUrl),
    avvDocumentId: text(profile.avvDocumentId) || text(compliance.avvDocumentId),
    avvDocumentName:
      text(profile.avvDocumentName) || text(compliance.avvDocumentName),
    gdprTrainingAt:
      text(profile.gdprTrainingAt) || text(compliance.gdprTrainingAt),
    workPermitValidUntil: text(profile.workPermitValidUntil),
    hourlyRate: moneyInputText(text(profile.hourlyRate) || text(finance.hourlyRate)),
    salaryClass: text(profile.salaryClass) || text(finance.salaryClass),
    bankDetails: text(profile.bankDetails) || text(finance.bankDetails),
    taxNumber: text(profile.taxNumber) || text(finance.taxNumber),
    ustIdnr: text(profile.ustIdnr) || text(finance.ustIdnr),
    billingStatus: text(profile.billingStatus) || text(finance.billingStatus),
    weeklyCapacityHours: text(profile.weeklyCapacityHours),
    accessLevel: text(profile.accessLevel) || text(access.level),
    autoBlockPolicy:
      text(profile.autoBlockPolicy) || text(access.autoBlockPolicy),
    internalNotes: text(profile.internalNotes),
    equipment: listText(profile.equipment),
    retentionDeleteAt: text(profile.retentionDeleteAt),
    erasureRequestStatus: text(profile.erasureRequestStatus),
  };
}

function formToProfile(form: InterpreterProfileForm) {
  return {
    gender: form.gender,
    birthDate: form.birthDate,
    citizenships: normalizeCitizenships(form.citizenships),
    status: form.status,
    contractType: form.contractType,
    contractStartDate: form.contractStartDate,
    contractEndDate: form.contractEndDate,
    employmentKind: form.employmentKind,
    phone: form.phone,
    emailSecure: form.emailSecure,
    address: form.address,
    emergencyContact: form.emergencyContact,
    workCountries: parseList(form.workCountries),
    workLocations: parseList(form.workLocations),
    languageProfile: form.languageProfile,
    certificates: form.certificates,
    credentials: credentialsToProfile(form.credentials),
    medicalKnowledge: form.medicalKnowledge,
    trainingHistory: form.trainingHistory,
    compliance: {
      confidentialityStatus: form.confidentialityStatus,
      confidentialitySignedAt: form.confidentialitySignedAt,
      confidentialityDocumentUrl: form.confidentialityDocumentUrl,
      confidentialityDocumentId: form.confidentialityDocumentId,
      avvStatus: form.avvStatus,
      avvSignedAt: form.avvSignedAt,
      avvDocumentUrl: form.avvDocumentUrl,
      avvDocumentId: form.avvDocumentId,
      gdprTrainingAt: form.gdprTrainingAt,
    },
    workPermitValidUntil: form.workPermitValidUntil,
    finance: {
      hourlyRate: form.hourlyRate.trim() ? parseMoneyInput(form.hourlyRate) : null,
      salaryClass: form.salaryClass,
      bankDetails: form.bankDetails,
      taxNumber: form.taxNumber,
      ustIdnr: form.ustIdnr,
      billingStatus: form.billingStatus,
    },
    weeklyCapacityHours: form.weeklyCapacityHours
      ? Number(form.weeklyCapacityHours)
      : null,
    access: {
      level: form.accessLevel,
      autoBlockPolicy: form.autoBlockPolicy,
    },
    internalNotes: form.internalNotes,
    equipment: parseList(form.equipment),
    retentionDeleteAt: form.retentionDeleteAt,
    erasureRequestStatus: form.erasureRequestStatus,
  };
}

function Metric({
  label,
  value,
}: {
  label: string;
  value: ReactNode;
}) {
  return (
    <div className="rounded-lg border border-border bg-background px-3 py-2">
      <span className="block text-[11px] font-medium text-muted-foreground">
        {label}
      </span>
      <span className="mt-1 block text-base font-semibold text-foreground">
        {value}
      </span>
    </div>
  );
}

function translateInterpreterSaveError(error: unknown, copy: StaffPageCopy) {
  const message = error instanceof Error ? error.message : "";
  if (message.includes("Pay data of your own profile is changed by another manager")) {
    return copy.selfPayEditHint;
  }
  if (message.includes("Only the interpreter team lead or the CEO can change pay data")) {
    return copy.financeEditForbiddenHint;
  }
  return message || copy.saveFailed;
}

function OperationsList({
  icon,
  title,
  items,
  empty,
  renderItem,
}: {
  icon: LucideIcon;
  title: string;
  items: Record<string, unknown>[];
  empty: string;
  renderItem: (item: Record<string, unknown>) => ReactNode;
}) {
  const visibleItems = items.slice(0, 4);
  const hiddenCount = Math.max(items.length - visibleItems.length, 0);
  return (
    <div className="rounded-lg border border-border bg-background p-3">
      <h3><SectionHeading icon={icon}>{title}</SectionHeading></h3>
      <div className="mt-2 space-y-2">
        {visibleItems.length > 0 ? (
          <>
            {visibleItems.map((item, index) => (
              <div
                key={text(item.id) || `${title}-${index}`}
                className="rounded-md bg-muted/35 px-3 py-2 text-xs text-foreground"
              >
                {renderItem(item)}
              </div>
            ))}
            {hiddenCount > 0 ? (
              <p className="pt-0.5 text-[11px] font-medium text-muted-foreground">
                +{hiddenCount}
              </p>
            ) : null}
          </>
        ) : (
          <p className="text-xs text-muted-foreground">{empty}</p>
        )}
      </div>
    </div>
  );
}

export function InterpretersPage() {
  const { reportApprovalLabel } = useAppointmentLabels();
  const { lang, t } = useLang();
  const copy = useMemo(() => staffPageCopy(lang), [lang]);
  const profileCopy = copy.profile;
  const { interpreterId } = useParams();
  const [items, setItems] = useState<InterpreterRecord[]>([]);
  const [selectedId, setSelectedId] = useState("");
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [sheetError, setSheetError] = useState("");
  const [sheetNotice, setSheetNotice] = useState("");
  const [operations, setOperations] = useState<InterpreterOperations | null>(
    null,
  );
  const [operationsLoading, setOperationsLoading] = useState(false);
  const [languages, setLanguages] = useState<InterpreterLanguageForm[]>([]);
  const [languagesLoading, setLanguagesLoading] = useState(false);
  const [uploadingDocumentKey, setUploadingDocumentKey] = useState("");
  const [search, setSearch] = useState("");
  const [statusFilter, setStatusFilter] = useState("");
  const [contractFilter, setContractFilter] = useState("");
  const [createAccountOpen, setCreateAccountOpen] = useState(false);
  const { user } = useAuth();
  const canEditProfiles = canEditInterpreterProfiles(user?.role);
  const canCreateUserAccounts = hasCapability(user, "users.manage");
  const canCreateProfiles =
    canCreateUserAccounts || hasCapability(user, "interpreters.manage");
  const canManageFinance =
    user?.role === "ceo" || hasCapability(user, "interpreters.manage");
  const [createAccountSaving, setCreateAccountSaving] = useState(false);
  const [createAccountError, setCreateAccountError] = useState("");
  const buildEmptyCreateForm = useCallback(
    (): CreateInterpreterAccountForm =>
      canCreateUserAccounts
        ? emptyCreateInterpreterAccountForm()
        : {
            ...emptyCreateInterpreterAccountForm(),
            employmentKind: "external",
            createUserAccount: false,
          },
    [canCreateUserAccounts],
  );
  const [createAccountForm, setCreateAccountForm] =
    useState<CreateInterpreterAccountForm>(() => buildEmptyCreateForm());
  const deferredSearch = useDeferredValue(search);
  const filtersActive =
    search.trim() !== "" || statusFilter !== "" || contractFilter !== "";
  const createUserAccountAllowed =
    canCreateUserAccounts && canCreateInterpreterUserAccount(createAccountForm);

  const selected = useMemo(
    () => items.find((item) => item.id === selectedId) ?? null,
    [items, selectedId],
  );
  const selectedRecordId = selected?.id ?? "";
  const isEditingOwnProfile = Boolean(
    selected && user?.id && selected.id === user.id,
  );
  const financeFieldsDisabled =
    !canEditProfiles || !canManageFinance || isEditingOwnProfile;
  const employeesPagination = useDataTablePagination(
    items,
    `${deferredSearch}\u0000${statusFilter}\u0000${contractFilter}`,
  );
  const [form, setForm] = useState<InterpreterProfileForm>(() =>
    profileToForm({}),
  );

  const loadItems = useCallback(async () => {
    setLoading(true);
    setError("");
    try {
      const data = await apiFetch<InterpreterRecord[]>(
        buildInterpreterListPath({
          search: deferredSearch,
          status: statusFilter,
          contractType: contractFilter,
        }),
      );
      setItems(data);
      setSelectedId((current) => {
        if (interpreterId && data.some((item) => item.id === interpreterId)) {
          return interpreterId;
        }
        if (data.some((item) => item.id === current)) {
          return current;
        }
        return "";
      });
    } catch (loadError) {
      setItems([]);
      setError(translatedLoadError(loadError, copy.listLoadFailed));
    } finally {
      setLoading(false);
    }
  }, [contractFilter, copy.listLoadFailed, deferredSearch, interpreterId, statusFilter]);

  const loadOperations = useCallback(async (id: string) => {
    setOperationsLoading(true);
    try {
      const data = await apiFetch<InterpreterOperations>(
        `/interpreters/${id}/profile/operations`,
      );
      setOperations(data);
    } catch (loadError) {
      setSheetError(translatedLoadError(loadError, copy.loadFailed));
    } finally {
      setOperationsLoading(false);
    }
  }, [copy.loadFailed]);

  const loadLanguages = useCallback(async (id: string) => {
    setLanguagesLoading(true);
    try {
      const data = await apiFetch<InterpreterLanguageRecord[]>(
        buildInterpreterLanguagesPath(id),
      );
      setLanguages(
        data
          .filter((item) => item.is_active)
          .map(interpreterLanguageRecordToForm),
      );
    } catch (loadError) {
      setSheetError(translatedLoadError(loadError, copy.loadFailed));
      setLanguages([]);
    } finally {
      setLanguagesLoading(false);
    }
  }, [copy.loadFailed]);

  useEffect(() => {
    void loadItems();
  }, [loadItems]);

  useEffect(() => {
    if (selectedRecordId && selected) {
      setForm(profileToForm(selected.profile));
      setSheetError("");
      setSheetNotice("");
      void loadOperations(selectedRecordId);
      void loadLanguages(selectedRecordId);
    } else {
      setOperations(null);
      setLanguages([]);
      setSheetError("");
      setSheetNotice("");
    }
  }, [loadLanguages, loadOperations, selectedRecordId]);

  function patchForm(patch: Partial<InterpreterProfileForm>) {
    setForm((current) => ({ ...current, ...patch }));
  }

  function patchCreateAccountForm(patch: Partial<CreateInterpreterAccountForm>) {
    setCreateAccountForm((current) => {
      const normalized = normalizeInterpreterAccountDraft({ ...current, ...patch });
      return canCreateUserAccounts
        ? normalized
        : { ...normalized, createUserAccount: false };
    });
  }

  function openCreateAccountForm() {
    setCreateAccountError("");
    setCreateAccountForm(buildEmptyCreateForm());
    setCreateAccountOpen(true);
  }

  function closeCreateAccountForm() {
    setCreateAccountOpen(false);
    setCreateAccountError("");
    setCreateAccountForm(buildEmptyCreateForm());
  }

  function patchCredential(index: number, patch: Partial<CredentialForm>) {
    setForm((current) => ({
      ...current,
      credentials: current.credentials.map((credential, itemIndex) =>
        itemIndex === index ? { ...credential, ...patch } : credential,
      ),
    }));
  }

  function addCredential() {
    setForm((current) => ({
      ...current,
      credentials: [...current.credentials, emptyCredential()],
    }));
  }

  function removeCredential(index: number) {
    setForm((current) => ({
      ...current,
      credentials: current.credentials.filter((_, itemIndex) => itemIndex !== index),
    }));
  }

  function patchLanguage(index: number, patch: Partial<InterpreterLanguageForm>) {
    setLanguages((current) =>
      current.map((language, itemIndex) =>
        itemIndex === index ? { ...language, ...patch } : language,
      ),
    );
  }

  function addLanguage() {
    setLanguages((current) => [...current, emptyInterpreterLanguage()]);
  }

  function removeLanguage(index: number) {
    setLanguages((current) =>
      current.filter((_, itemIndex) => itemIndex !== index),
    );
  }

  async function uploadProfileDocument(
    documentKind: string,
    file: File | null | undefined,
    onUploaded: (document: UploadedProfileDocument) => void,
    uploadKey: string,
  ) {
    if (!selected || !file || !canEditProfiles) return;
    setUploadingDocumentKey(uploadKey);
    setSheetError("");
    setSheetNotice("");
    try {
      const formData = new FormData();
      formData.append("documentKind", documentKind);
      formData.append("file", file);
      const document = await apiFetch<UploadedProfileDocument>(
        buildInterpreterProfileDocumentsPath(selected.id),
        {
          method: "POST",
          body: formData,
          timeoutMs: 60_000,
        },
      );
      onUploaded(document);
      setSheetNotice(copy.uploadSavedNotice);
    } catch (uploadError) {
      setSheetError(
        uploadError instanceof Error ? uploadError.message : copy.uploadFailed,
      );
    } finally {
      setUploadingDocumentKey("");
    }
  }

  async function downloadProfileDocument(documentId: string, fallbackName: string) {
    if (!selected || !documentId) return;
    setSheetError("");
    try {
      await downloadApiFile(
        buildInterpreterProfileDocumentDownloadPath(selected.id, documentId),
        fallbackName || "interpreter-profile-document",
        { timeoutMs: 60_000 },
      );
    } catch (downloadError) {
      setSheetError(
        downloadError instanceof Error ? downloadError.message : copy.downloadFailed,
      );
    }
  }

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!selected || !canEditProfiles) return;
    setSaving(true);
    setSheetError("");
    setSheetNotice("");
    try {
      const result = await apiFetch<{ profile: InterpreterProfile }>(
        `/interpreters/${selected.id}/profile`,
        {
          method: "PUT",
          body: JSON.stringify(formToProfile(form)),
        },
      );
      await apiFetch(buildInterpreterLanguagesPath(selected.id), {
        method: "POST",
        body: JSON.stringify({
          languages: interpreterLanguagesToPayload(languages),
        }),
      });
      setItems((current) =>
        current.map((item) =>
          item.id === selected.id ? { ...item, profile: result.profile } : item,
        ),
      );
      setForm(profileToForm(result.profile));
      await Promise.all([loadLanguages(selected.id), loadOperations(selected.id)]);
      setSheetNotice(copy.profileSaved);
    } catch (saveError) {
      setSheetError(translateInterpreterSaveError(saveError, copy));
    } finally {
      setSaving(false);
    }
  }

  async function handleCreateInterpreterAccount(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const accountDraft = normalizeInterpreterAccountDraft(createAccountForm);
    const shouldCreateUserAccount =
      canCreateUserAccounts &&
      accountDraft.createUserAccount &&
      canCreateInterpreterUserAccount(accountDraft);
    if (!accountDraft.name.trim()) {
      setCreateAccountError(copy.nameRequired);
      return;
    }
    if (shouldCreateUserAccount && !accountDraft.email.trim()) {
      setCreateAccountError(copy.nameEmailRequired);
      return;
    }
    if (accountDraft.email.trim() && !isValidEmailAddress(accountDraft.email)) {
      setCreateAccountError(copy.emailInvalid);
      return;
    }
    if (shouldCreateUserAccount && accountDraft.password.length < 8) {
      setCreateAccountError(copy.passwordLengthError);
      return;
    }

    setCreateAccountSaving(true);
    setCreateAccountError("");
    setError("");
    setNotice("");
    try {
      const profile = {
        status: accountDraft.status,
        contractType: accountDraft.contractType || "employee",
        employmentKind: accountDraft.employmentKind,
        access: {
          level: "appointment_only",
          autoBlockPolicy: "immediate",
        },
      };

      if (!shouldCreateUserAccount) {
        const created = await apiFetch<InterpreterRecord>("/interpreters", {
          method: "POST",
          body: JSON.stringify({
            name: accountDraft.name.trim(),
            email: accountDraft.email.trim() || null,
            profile,
          }),
        });
        setItems((current) => [
          created,
          ...current.filter((item) => item.id !== created.id),
        ]);
        setSelectedId(created.id);
        closeCreateAccountForm();
        setNotice(copy.staffProfileCreated);
        return;
      }

      const created = await apiFetch<CreatedInterpreterUser>("/users", {
        method: "POST",
        body: JSON.stringify({
          name: accountDraft.name.trim(),
          email: accountDraft.email.trim(),
          password: accountDraft.password,
          role: accountDraft.role,
        }),
      });
      const result = await apiFetch<{ profile: InterpreterProfile }>(
        `/interpreters/${created.id}/profile`,
        {
          method: "PUT",
          body: JSON.stringify(profile),
        },
      );
      setItems((current) => [
        {
          id: created.id,
          name: created.name,
          email: created.email,
          role: created.role,
          is_active: created.is_active,
          profile_source: "user",
          profile: result.profile,
          profile_updated_at: null,
        },
        ...current.filter((item) => item.id !== created.id),
      ]);
      setSelectedId(created.id);
      closeCreateAccountForm();
      setNotice(copy.accountCreated);
    } catch (createError) {
      setCreateAccountError(
        createError instanceof Error
          ? createError.message
          : shouldCreateUserAccount
            ? copy.createAccountFailed
            : copy.createStaffProfileFailed,
      );
    } finally {
      setCreateAccountSaving(false);
    }
  }

  const employeeColumns = useMemo<ColumnDef<InterpreterRecord>[]>(
    () => [
      {
        id: "name",
        label: copy.name,
        accessor: (employee) => employee.name,
        sortable: true,
        width: 260,
        render: (employee) => (
          <span className="block truncate font-mono text-xs text-foreground">
            {employee.name}
          </span>
        ),
      },
      {
        id: "email",
        label: copy.email,
        accessor: (employee) => employee.email,
        sortable: true,
        width: 240,
        render: (employee) =>
          employee.email ? (
            <span className="inline-flex max-w-full truncate rounded-md border border-border/60 bg-muted/40 px-1.5 py-0.5 font-mono text-[11px] font-medium text-foreground">
              {employee.email}
            </span>
          ) : (
            <span className="truncate text-xs text-foreground">{copy.notSet}</span>
          ),
      },
      {
        id: "role",
        label: copy.role,
        accessor: (employee) => staffRoleLabel(employee.role, copy, t),
        sortable: true,
        width: 190,
        render: (employee) => (
          <Badge
            variant="outline"
            className={cn(
              "rounded-full font-mono text-[10px] font-medium",
              staffRoleBadgeClass(employee.role),
            )}
          >
            {staffRoleLabel(employee.role, copy, t)}
          </Badge>
        ),
      },
      {
        id: "status",
        label: copy.status,
        accessor: (employee) => text(employee.profile.status),
        sortable: true,
        width: 150,
        render: (employee) => {
          const status = text(employee.profile.status);
          return (
            <Badge
              variant="outline"
              className={cn(
                "rounded-full font-mono text-[10px] font-medium",
                status === "active"
                  ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                  : "border-border bg-muted/40 text-foreground",
              )}
            >
              {staffStatusLabel(status, copy)}
            </Badge>
          );
        },
      },
      {
        id: "assignment_eligibility",
        label: copy.assignmentEligibility,
        accessor: (employee) => {
          const eligibility = resolveInterpreterAssignmentEligibility(
            employee.profile,
            employee.profile_source,
          );
          return assignmentEligibilityLabel(eligibility.code, copy);
        },
        sortable: true,
        width: 210,
        render: (employee) => {
          const eligibility = resolveInterpreterAssignmentEligibility(
            employee.profile,
            employee.profile_source,
          );
          return (
            <div className="flex items-center gap-1">
              <StatusBadge tone={assignmentEligibilityTone(eligibility.code)}>
                {assignmentEligibilityLabel(eligibility.code, copy)}
              </StatusBadge>
              {eligibility.isStandalone && eligibility.code === "avv_missing" ? (
                <StatusBadge tone="neutral">
                  {copy.eligibility.standaloneOnly}
                </StatusBadge>
              ) : null}
            </div>
          );
        },
      },
      {
        id: "contract_type",
        label: copy.contractType,
        accessor: (employee) => text(employee.profile.contractType),
        sortable: true,
        width: 170,
        render: (employee) => (
          <span className="text-xs text-foreground">
            {staffContractTypeLabel(text(employee.profile.contractType), copy)}
          </span>
        ),
      },
      {
        id: "employment_kind",
        label: copy.employmentKind,
        accessor: (employee) => text(employee.profile.employmentKind),
        sortable: true,
        width: 180,
        render: (employee) => (
          <span className="text-xs text-foreground">
            {staffEmploymentKindLabel(text(employee.profile.employmentKind), copy)}
          </span>
        ),
      },
      {
        id: "account",
        label: copy.userAccount,
        accessor: (employee) => employee.profile_source ?? "user",
        sortable: true,
        width: 180,
        render: (employee) => (
          <span className="text-xs text-foreground">
            {employee.profile_source === "standalone"
              ? copy.noUserAccount
              : copy.existsInUsers}
          </span>
        ),
      },
    ],
    [copy, t],
  );

  return (
    <div className="space-y-4">
      <div className="flex w-full flex-col gap-4">
        <PageHeader
          title={copy.title}
          description={copy.subtitle}
          actions={
            <>
              {/* `POST /users` needs `users.manage`, while `POST /interpreters`
                  lets `interpreters.manage` create external interpreter profiles. */}
              {canCreateProfiles ? (
                <Button
                  type="button"
                  className="h-9 rounded-lg gap-1.5 px-3.5"
                  onClick={openCreateAccountForm}
                >
                  <Plus className="size-4" />
                  {canCreateUserAccounts
                    ? copy.newInternalEmployee
                    : copy.newExternalInterpreter}
                </Button>
              ) : null}
              <Button
                type="button"
                variant="outline"
                className="h-9 rounded-lg gap-1.5 bg-card px-3.5"
                onClick={() => void loadItems()}
                disabled={loading}
              >
                <RefreshCcw className="size-4" />
                {copy.refresh}
              </Button>
            </>
          }
        />

        {error ? (
          <Banner tone="error" withIcon>
            {error}
          </Banner>
        ) : null}
        {notice ? (
          <div className="rounded-lg border border-emerald-300 bg-emerald-50 px-4 py-3 text-sm text-emerald-700">
            {notice}
          </div>
        ) : null}

        <Sheet
          open={createAccountOpen}
          onOpenChange={(open) => {
            if (open) openCreateAccountForm();
            else closeCreateAccountForm();
          }}
        >
          <SheetContent
            side="right"
            className="w-full max-h-[var(--vvh,100dvh)] border-l border-border p-0 data-[side=right]:sm:max-w-[min(94vw,720px)] data-[side=right]:lg:max-w-[720px]"
          >
            {createAccountOpen ? (
              <form
                onSubmit={handleCreateInterpreterAccount}
                className="flex min-h-0 flex-1 flex-col"
              >
                <AdminSheetScaffold
                  icon={UserRoundPlus}
                  title={
                    canCreateUserAccounts
                      ? copy.createAccountTitle
                      : copy.createExternalProfileTitle
                  }
                  description={
                    canCreateUserAccounts
                      ? copy.createAccountDescription
                      : copy.createExternalProfileDescription
                  }
                  footer={(
                    <SheetFormFooter
                      cancelLabel={t.common_cancel}
                      submitLabel={
                        canCreateUserAccounts && createAccountForm.createUserAccount
                          ? copy.createAccount
                          : copy.createStaffProfile
                      }
                      submittingLabel={copy.creating}
                      submitting={createAccountSaving}
                      onCancel={closeCreateAccountForm}
                    />
                  )}
                >
                  <div className="space-y-4">
            {createAccountError ? (
              <Banner tone="error" withIcon>
                {createAccountError}
              </Banner>
            ) : null}
            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3">
	              <Field label={copy.name}>
                <Input
                  className={inputClass}
                  value={createAccountForm.name}
                  onChange={(event) =>
                    patchCreateAccountForm({ name: event.target.value })
                  }
                  required
                />
              </Field>
	              <Field label={copy.email}>
                <Input
                  type="email"
                  className={inputClass}
                  value={createAccountForm.email}
                  onChange={(event) =>
                    patchCreateAccountForm({ email: event.target.value })
                  }
                  required={canCreateUserAccounts && createAccountForm.createUserAccount}
                />
              </Field>
              {canCreateUserAccounts ? (
                <>
	              <Field label={copy.temporaryPassword}>
                <Input
                  type="password"
                  className={inputClass}
                  value={createAccountForm.password}
                  disabled={!createAccountForm.createUserAccount}
                  onChange={(event) =>
                    patchCreateAccountForm({ password: event.target.value })
                  }
                  required={createAccountForm.createUserAccount}
                />
              </Field>
	              <Field label={copy.role}>
                <NativeComboboxSelect
                  className={selectClass}
                  value={createAccountForm.role}
                  disabled={!createAccountForm.createUserAccount}
                  onChange={(event) =>
                    patchCreateAccountForm({
                      role: event.target.value as CreateInterpreterAccountForm["role"],
                    })
                  }
                >
	                  <option value="interpreter">{copy.roles.interpreter}</option>
	                  <option value="teamlead_interpreter">{copy.roles.teamlead_interpreter}</option>
	                </NativeComboboxSelect>
	              </Field>
                </>
              ) : null}
	              <Field label={copy.contractType}>
                <NativeComboboxSelect
                  className={selectClass}
                  value={createAccountForm.contractType}
                  onChange={(event) =>
                    patchCreateAccountForm({ contractType: event.target.value })
                  }
                >
	                  <option value="employee">{copy.contractTypes.employee}</option>
	                  <option value="freelancer">{copy.contractTypes.freelancer}</option>
	                  <option value="hourly">{copy.contractTypes.hourly}</option>
	                </NativeComboboxSelect>
	              </Field>
	              <Field label={copy.employmentKind}>
                <NativeComboboxSelect
                  className={selectClass}
                  value={createAccountForm.employmentKind}
                  onChange={(event) =>
                    patchCreateAccountForm({
                      employmentKind: event.target.value,
                    })
                  }
                >
	                  <option value="internal">{copy.employmentKinds.internal}</option>
	                  <option value="external">{copy.employmentKinds.external}</option>
	                </NativeComboboxSelect>
	              </Field>
            </div>
            <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-border/60 bg-muted/20 px-3 py-2.5">
              <label className="flex items-center gap-2 text-sm text-foreground">
                <input
                  type="checkbox"
                  className={checkboxClass}
                  checked={canCreateUserAccounts && createAccountForm.createUserAccount}
                  disabled={!createUserAccountAllowed}
                  onChange={(event) =>
                    patchCreateAccountForm({
                      createUserAccount: event.target.checked,
                    })
                  }
                />
	                {copy.createAccountInUsers}
	              </label>
	              {!canCreateUserAccounts ? (
	                <p className="text-xs text-muted-foreground">
	                  {copy.userAccountPermissionRequired}
	                </p>
	              ) : !createUserAccountAllowed ? (
	                <p className="text-xs text-amber-700">
	                  {copy.externalAccountBlocked}
	                </p>
	              ) : null}
            </div>
                  </div>
                </AdminSheetScaffold>
              </form>
            ) : null}
          </SheetContent>
        </Sheet>

        <DataTableSurface
          rows={employeesPagination.pagedRows}
          columns={employeeColumns}
          rowId={(employee) => employee.id}
          defaultDensity="compact"
          dictionary={t as unknown as Record<string, string>}
          activeRowId={selectedId || undefined}
          onRowClick={(employee) => setSelectedId(employee.id)}
          loading={loading}
          tableClassName="min-h-[440px]"
          toolbarClassName="flex-wrap"
          toolbarStart={(
            <>
              <ToolbarField label={copy.search} className="w-full min-w-[200px] flex-1 sm:max-w-sm">
                <div className="relative">
                  <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
                  <Input
                    className="h-10 w-full rounded-md bg-field pl-8 text-base lg:h-8 lg:text-xs pointer-coarse:h-11 pointer-coarse:text-base"
                    value={search}
                    onChange={(event) => setSearch(event.target.value)}
                    placeholder={copy.search}
                  />
                </div>
              </ToolbarField>
              <ToolbarField label={copy.status} className="w-full sm:w-auto">
                <NativeComboboxSelect
                  className="h-10 w-full rounded-md bg-field text-base sm:w-[220px] lg:h-8 lg:text-xs pointer-coarse:h-11 pointer-coarse:text-base"
                  value={statusFilter || "__all__"}
                  onChange={(event) =>
                    setStatusFilter(
                      event.target.value === "__all__" ? "" : event.target.value,
                    )
                  }
                >
                  <option value="__all__">{copy.allStatuses}</option>
                  <option value="active">{copy.statuses.active}</option>
                  <option value="vacation">{copy.statuses.vacation}</option>
                  <option value="sick">{copy.statuses.sick}</option>
                  <option value="training">{copy.statuses.training}</option>
                  <option value="blocked">{copy.statuses.blocked}</option>
                  <option value="terminated">{copy.statuses.terminated}</option>
                </NativeComboboxSelect>
              </ToolbarField>
              <ToolbarField label={copy.contractType} className="w-full sm:w-auto">
                <NativeComboboxSelect
                  className="h-10 w-full rounded-md bg-field text-base sm:w-[220px] lg:h-8 lg:text-xs pointer-coarse:h-11 pointer-coarse:text-base"
                  value={contractFilter || "__all__"}
                  onChange={(event) =>
                    setContractFilter(
                      event.target.value === "__all__" ? "" : event.target.value,
                    )
                  }
                >
                  <option value="__all__">{copy.allContractTypes}</option>
                  <option value="employee">{copy.contractTypes.employee}</option>
                  <option value="freelancer">{copy.contractTypes.freelancer}</option>
                  <option value="hourly">{copy.contractTypes.hourly}</option>
                </NativeComboboxSelect>
              </ToolbarField>
              {filtersActive ? (
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  className="min-h-10 rounded-lg gap-1 text-[12.5px] text-muted-foreground pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                  onClick={() => {
                    setSearch("");
                    setStatusFilter("");
                    setContractFilter("");
                  }}
                >
                  <X className="size-3.5" />
                  {copy.clearFilters}
                </Button>
              ) : null}
            </>
          )}
          toolbarAfter={(
            <DataTablePager
              pageIndex={employeesPagination.pageIndex}
              pageSize={employeesPagination.pageSize}
              totalPages={employeesPagination.totalPages}
              totalRows={employeesPagination.totalRows}
              previousLabel={t.pagination_previous}
              nextLabel={t.pagination_next}
              onPageChange={employeesPagination.onPageChange}
            />
          )}
          emptyState={(
            <div className="px-4 py-8 text-center text-sm text-muted-foreground">
              {copy.noEmployees}
            </div>
          )}
        />

        <Sheet
          open={Boolean(selected)}
          onOpenChange={(open) => {
            if (!open) setSelectedId("");
          }}
        >
          <SheetContent
            side="right"
            className="w-full max-h-[var(--vvh,100dvh)] border-l border-border p-0 data-[side=right]:sm:max-w-[min(94vw,920px)] data-[side=right]:md:max-w-[min(92vw,920px)] data-[side=right]:lg:max-w-[min(90vw,920px)]"
          >
            {selected ? (
              <form
                onSubmit={handleSubmit}
                className="flex min-h-0 flex-1 flex-col"
              >
                <AdminSheetScaffold
                  icon={Languages}
                  title={selected.name}
                  description={`${selected.email || copy.notSet} · ${staffRoleLabel(selected.role, copy, t)}`}
                  footer={
                    canEditProfiles ? (
                      <SheetFormFooter
                        cancelLabel={t.common_cancel}
                        submitLabel={copy.save}
                        submittingLabel={copy.saving}
                        submitting={saving}
                        onCancel={() => setSelectedId("")}
                      />
                    ) : (
                      <SheetActionsFooter>
                        <Button
                          type="button"
                          variant="outline"
                          className="min-h-10 rounded-lg pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                          onClick={() => setSelectedId("")}
                        >
                          {t.common_close}
                        </Button>
                      </SheetActionsFooter>
                    )
                  }
                >
                  <ReadOnlyScope active={!canEditProfiles}>
                  {sheetError ? (
                    <Banner tone="error" withIcon>
                      {sheetError}
                    </Banner>
                  ) : null}
                  {sheetNotice ? (
                    <div className="rounded-lg border border-emerald-300 bg-emerald-50 px-4 py-3 text-sm text-emerald-700">
                      {sheetNotice}
                    </div>
                  ) : null}
                  <div className="space-y-6">

	              <Section icon={ContactRound} title={copy.coreData}>
	                <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3">
	                  <Field label={copy.status}>
                    <NativeComboboxSelect
                      className={selectClass}
                      value={form.status}
                      onChange={(event) => patchForm({ status: event.target.value })}
                    >
	                      <option value="active">{copy.statuses.active}</option>
	                      <option value="vacation">{copy.statuses.vacation}</option>
	                      <option value="sick">{copy.statuses.sick}</option>
	                      <option value="training">{copy.statuses.training}</option>
	                      <option value="blocked">{copy.statuses.blocked}</option>
	                      <option value="terminated">{copy.statuses.terminated}</option>
	                    </NativeComboboxSelect>
	                  </Field>
	                  <Field label={copy.contractType}>
                    <NativeComboboxSelect
                      className={selectClass}
                      value={form.contractType}
                      onChange={(event) =>
                        patchForm({ contractType: event.target.value })
                      }
                    >
	                      <option value="">{copy.notSet}</option>
	                      <option value="employee">{copy.contractTypes.employee}</option>
	                      <option value="freelancer">{copy.contractTypes.freelancer}</option>
	                      <option value="hourly">{copy.contractTypes.hourly}</option>
	                    </NativeComboboxSelect>
	                  </Field>
	                  <Field label={copy.employmentKind}>
                    <NativeComboboxSelect
                      className={selectClass}
                      value={form.employmentKind}
                      onChange={(event) =>
                        patchForm({ employmentKind: event.target.value })
                      }
                    >
	                      <option value="">{copy.notSet}</option>
	                      <option value="internal">{copy.employmentKinds.internal}</option>
	                      <option value="external">{copy.employmentKinds.external}</option>
	                    </NativeComboboxSelect>
	                  </Field>
	                  <Field label={copy.userAccount}>
                    <div className="flex min-h-9 flex-col justify-center gap-1 rounded-lg border border-border bg-muted/30 px-3 py-2">
                      <label className="flex items-center gap-2 text-sm text-foreground">
                        <input
                          type="checkbox"
                          className={checkboxClass}
                          checked={selected.profile_source !== "standalone"}
                          readOnly
                          disabled
                        />
	                        {selected.profile_source !== "standalone"
                          ? copy.existsInUsers
                          : form.employmentKind === "external"
                            ? copy.externalAccountBlocked
                            : copy.noUserAccount}
	                      </label>
	                      {form.employmentKind === "external" &&
                        selected.profile_source !== "standalone" ? (
	                        <span className="text-xs text-amber-700">
	                          {copy.externalAccountBlocked}
	                        </span>
	                      ) : null}
                    </div>
                  </Field>
                  <Field label={profileCopy.gender}>
                    <Input
                      className={inputClass}
                      value={form.gender}
                      onChange={(event) => patchForm({ gender: event.target.value })}
                    />
                  </Field>
                  <Field label={profileCopy.birthDate}>
                    <Input
                      type="date"
                      className={inputClass}
                      value={form.birthDate}
                      onChange={(event) =>
                        patchForm({ birthDate: event.target.value })
                      }
                    />
                  </Field>
                  <Field label={citizenshipFieldLabel(lang)}>
                    <CitizenshipMultiSelect
                      className={inputClass}
                      value={form.citizenships}
                      lang={lang}
                      disabled={!canEditProfiles}
                      onChange={(citizenships) => patchForm({ citizenships })}
                    />
                  </Field>
                  <Field label={profileCopy.contractDates}>
                    <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                      <Input
                        type="date"
                        className={inputClass}
                        value={form.contractStartDate}
                        onChange={(event) =>
                          patchForm({ contractStartDate: event.target.value })
                        }
                      />
                      <Input
                        type="date"
                        className={inputClass}
                        value={form.contractEndDate}
                        onChange={(event) =>
                          patchForm({ contractEndDate: event.target.value })
                        }
                      />
                    </div>
                  </Field>
                </div>
              </Section>

              <Section icon={Phone} title={profileCopy.contactAvailability}>
                <div className="grid gap-3 md:grid-cols-2">
                  <Field label={profileCopy.phone}>
                    <Input
                      className={inputClass}
                      value={form.phone}
                      onChange={(event) => patchForm({ phone: event.target.value })}
                    />
                  </Field>
                  <Field label={profileCopy.emailSecurity}>
                    <label className="flex h-9 items-center gap-2 text-sm">
                      <input
                        type="checkbox"
                        className={checkboxClass}
                        checked={form.emailSecure}
                        disabled={!canEditProfiles}
                        onChange={(event) =>
                          patchForm({ emailSecure: event.target.checked })
                        }
                      />
                      {profileCopy.secureEmailVerified}
                    </label>
                  </Field>
                  <Field label={profileCopy.address}>
                    <Input
                      className={inputClass}
                      value={form.address}
                      onChange={(event) => patchForm({ address: event.target.value })}
                    />
                  </Field>
                  <Field label={profileCopy.emergencyContact}>
                    <Input
                      className={inputClass}
                      value={form.emergencyContact}
                      onChange={(event) =>
                        patchForm({ emergencyContact: event.target.value })
                      }
                    />
                  </Field>
                  <Field label={profileCopy.workCountries}>
                    <Input
                      className={inputClass}
                      value={form.workCountries}
                      onChange={(event) =>
                        patchForm({ workCountries: event.target.value })
                      }
                    />
                  </Field>
                  <Field label={profileCopy.workLocations}>
                    <Input
                      className={inputClass}
                      value={form.workLocations}
                      onChange={(event) =>
                        patchForm({ workLocations: event.target.value })
                      }
                    />
                  </Field>
                </div>
              </Section>

              <Section icon={GraduationCap} title={profileCopy.qualificationLanguages}>
                <div className="space-y-3">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <h4><SectionHeading icon={Languages}>{profileCopy.structuredLanguages}</SectionHeading></h4>
                    {canEditProfiles ? (
                      <Button
                        type="button"
                        variant="outline"
                        className="min-h-10 px-3 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0 lg:pointer-fine:px-2"
                        onClick={addLanguage}
                      >
                        <Plus className="size-3.5" />
                        {profileCopy.addLanguage}
                      </Button>
                    ) : null}
                  </div>
                  {languagesLoading ? (
                    <p className="border-t border-border pt-3 text-xs text-muted-foreground">
                      {profileCopy.loadingLanguages}
                    </p>
                  ) : languages.length > 0 ? (
                    languages.map((language, index) => (
                      <div
                        key={language.formKey}
                        className="grid gap-3 border-t border-border pt-3 md:grid-cols-2 xl:grid-cols-[minmax(80px,0.7fr)_minmax(0,1.1fr)_minmax(90px,0.7fr)_minmax(120px,0.9fr)_minmax(0,1.2fr)_auto]"
                      >
                        <Field label={profileCopy.languageCode}>
                          <Input
                            className={inputClass}
                            value={language.languageCode}
                            placeholder="de, ru, en, uk..."
                            onChange={(event) =>
                              patchLanguage(index, {
                                languageCode: event.target.value,
                              })
                            }
                          />
                        </Field>
                        <Field label={profileCopy.languageLabel}>
                          <Input
                            className={inputClass}
                            value={language.languageLabel}
                            onChange={(event) =>
                              patchLanguage(index, {
                                languageLabel: event.target.value,
                              })
                            }
                          />
                        </Field>
                        <Field label={profileCopy.cefr}>
                          <NativeComboboxSelect
                            className={selectClass}
                            value={language.cefrLevel}
                            onChange={(event) =>
                              patchLanguage(index, {
                                cefrLevel: event.target.value,
                              })
                            }
                          >
                            <option value="">{profileCopy.notSet}</option>
                            <option value="A1">A1</option>
                            <option value="A2">A2</option>
                            <option value="B1">B1</option>
                            <option value="B2">B2</option>
                            <option value="C1">C1</option>
                            <option value="C2">C2</option>
                          </NativeComboboxSelect>
                        </Field>
                        <Field label={profileCopy.proficiency}>
                          <NativeComboboxSelect
                            className={selectClass}
                            value={language.proficiency}
                            onChange={(event) =>
                              patchLanguage(index, {
                                proficiency: event.target.value,
                              })
                            }
                          >
                            <option value="native">{profileCopy.native}</option>
                            <option value="fluent">{profileCopy.fluent}</option>
                            <option value="working">{profileCopy.working}</option>
                            <option value="basic">{profileCopy.basic}</option>
                            <option value="unknown">{profileCopy.unknown}</option>
                          </NativeComboboxSelect>
                        </Field>
                        <Field label={profileCopy.specialization}>
                          <Input
                            className={inputClass}
                            value={language.specialization}
                            onChange={(event) =>
                              patchLanguage(index, {
                                specialization: event.target.value,
                              })
                            }
                          />
                        </Field>
                        {canEditProfiles ? (
                          <div className="flex items-end">
                            <Button
                              type="button"
                              variant="ghost"
                              className="min-h-10 px-3 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-9 lg:pointer-fine:min-h-0 lg:pointer-fine:px-2"
                              onClick={() => removeLanguage(index)}
                            >
                              <Trash2 className="size-3.5" />
                              {profileCopy.remove}
                            </Button>
                          </div>
                        ) : null}
                      </div>
                    ))
                  ) : (
                    <p className="border-t border-border pt-3 text-xs text-muted-foreground">
                      {profileCopy.noLanguages}
                    </p>
                  )}
                </div>

                <div className="grid gap-3 md:grid-cols-2">
                  <Field label={profileCopy.certificates}>
                    <textarea
                      className={cn(
                        textareaClass,
                        "disabled:cursor-not-allowed disabled:bg-muted disabled:opacity-50",
                      )}
                      disabled={!canEditProfiles}
                      value={form.certificates}
                      onChange={(event) =>
                        patchForm({ certificates: event.target.value })
                      }
                    />
                  </Field>
                  <Field label={profileCopy.medicalKnowledge}>
                    <Input
                      className={inputClass}
                      value={form.medicalKnowledge}
                      onChange={(event) =>
                        patchForm({ medicalKnowledge: event.target.value })
                      }
                    />
                  </Field>
                  <Field label={profileCopy.trainingHistory}>
                    <Input
                      className={inputClass}
                      value={form.trainingHistory}
                      onChange={(event) =>
                        patchForm({ trainingHistory: event.target.value })
                      }
                    />
                  </Field>
                </div>

                <div className="space-y-3">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <h4><SectionHeading icon={BadgeCheck}>{profileCopy.structuredCredentials}</SectionHeading></h4>
                    {canEditProfiles ? (
                      <Button
                        type="button"
                        variant="outline"
                        className="min-h-10 px-3 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0 lg:pointer-fine:px-2"
                        onClick={addCredential}
                      >
                        <Plus className="size-3.5" />
                        {profileCopy.addCredential}
                      </Button>
                    ) : null}
                  </div>
                  {form.credentials.length > 0 ? (
                    form.credentials.map((credential, index) => (
                      <div
                        key={credential.formKey}
                        className="grid grid-cols-1 gap-3 border-t border-border pt-3 sm:grid-cols-2 lg:grid-cols-4"
                      >
                        <Field label={profileCopy.type}>
                          <NativeComboboxSelect
                            className={selectClass}
                            value={credential.credentialType}
                            onChange={(event) =>
                              patchCredential(index, {
                                credentialType: event.target.value,
                              })
                            }
                          >
                            <option value="certificate">{profileCopy.certificate}</option>
                            <option value="sworn_interpreter">
                              {profileCopy.swornInterpreter}
                            </option>
                            <option value="medical_translation">
                              {profileCopy.medicalTranslation}
                            </option>
                            <option value="training">{profileCopy.training}</option>
                          </NativeComboboxSelect>
                        </Field>
                        <Field label={profileCopy.title}>
                          <Input
                            className={inputClass}
                            value={credential.title}
                            onChange={(event) =>
                              patchCredential(index, {
                                title: event.target.value,
                              })
                            }
                          />
                        </Field>
                        <Field label={profileCopy.issuer}>
                          <Input
                            className={inputClass}
                            value={credential.issuer}
                            onChange={(event) =>
                              patchCredential(index, {
                                issuer: event.target.value,
                              })
                            }
                          />
                        </Field>
                        <Field label={profileCopy.validDates}>
                          <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                            <Input
                              type="date"
                              className={inputClass}
                              value={credential.issuedAt}
                              onChange={(event) =>
                                patchCredential(index, {
                                  issuedAt: event.target.value,
                                })
                              }
                            />
                            <Input
                              type="date"
                              className={inputClass}
                              value={credential.expiresAt}
                              onChange={(event) =>
                                patchCredential(index, {
                                  expiresAt: event.target.value,
                                })
                              }
                            />
                          </div>
                        </Field>
                        <Field label={profileCopy.document}>
                          <div className="grid gap-2">
                            {credential.documentId ? (
                              <Button
                                type="button"
                                variant="outline"
                                className="min-h-10 justify-start px-3 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-9 lg:pointer-fine:min-h-0 lg:pointer-fine:px-2"
                                onClick={() =>
                                  void downloadProfileDocument(
                                    credential.documentId,
                                    credential.documentName || credential.title,
                                  )
                                }
                              >
                                {credential.documentName || profileCopy.downloadDocument}
                              </Button>
                            ) : !canEditProfiles ? (
                              <span className="flex h-9 items-center text-xs text-muted-foreground">
                                {copy.notSet}
                              </span>
                            ) : null}
                            {canEditProfiles ? (
                              <FilePicker
                                aria-label={profileCopy.document}
                                showSelection={false}
                                disabled={
                                  uploadingDocumentKey === `credential-${index}`
                                }
                                onChange={(event) => {
                                  const file = event.currentTarget.files?.[0];
                                  event.currentTarget.value = "";
                                  void uploadProfileDocument(
                                    "credential",
                                    file,
                                    (document) =>
                                      patchCredential(index, {
                                        documentId: document.id,
                                        documentName: document.original_filename,
                                      }),
                                    `credential-${index}`,
                                  );
                                }}
                              />
                            ) : null}
                          </div>
                        </Field>
                        <Field label={profileCopy.notes}>
                          <Input
                            className={inputClass}
                            value={credential.notes}
                            onChange={(event) =>
                              patchCredential(index, {
                                notes: event.target.value,
                              })
                            }
                          />
                        </Field>
                        {canEditProfiles ? (
                          <div className="flex items-end">
                            <Button
                              type="button"
                              variant="ghost"
                              className="min-h-10 px-3 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-9 lg:pointer-fine:min-h-0 lg:pointer-fine:px-2"
                              onClick={() => removeCredential(index)}
                            >
                              <Trash2 className="size-3.5" />
                              {profileCopy.remove}
                            </Button>
                          </div>
                        ) : null}
                      </div>
                    ))
                  ) : (
                    <p className="border-t border-border pt-3 text-xs text-muted-foreground">
                      {profileCopy.noCredentials}
                    </p>
                  )}
                </div>
              </Section>

              <Section icon={Scale} title={profileCopy.legalCompliance}>
                <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3">
                  <Field label={profileCopy.confidentiality}>
                    <NativeComboboxSelect
                      className={selectClass}
                      value={form.confidentialityStatus}
                      onChange={(event) =>
                        patchForm({ confidentialityStatus: event.target.value })
                      }
                    >
                      <option value="">{profileCopy.notSet}</option>
                      <option value="signed">{profileCopy.signed}</option>
                      <option value="missing">{profileCopy.missing}</option>
                    </NativeComboboxSelect>
                  </Field>
                  <Field label={profileCopy.signedAt}>
                    <Input
                      type="date"
                      className={inputClass}
                      value={form.confidentialitySignedAt}
                      onChange={(event) =>
                        patchForm({ confidentialitySignedAt: event.target.value })
                      }
                    />
                  </Field>
                  <Field label={profileCopy.document}>
                    <div className="grid gap-2">
                      {form.confidentialityDocumentId ? (
                        <Button
                          type="button"
                          variant="outline"
                          className="min-h-10 justify-start px-3 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-9 lg:pointer-fine:min-h-0 lg:pointer-fine:px-2"
                          onClick={() =>
                            void downloadProfileDocument(
                              form.confidentialityDocumentId,
                              form.confidentialityDocumentName ||
                                "confidentiality-document",
                            )
                          }
                        >
                          {form.confidentialityDocumentName ||
                            profileCopy.downloadDocument}
                        </Button>
                      ) : !canEditProfiles ? (
                        <span className="flex h-9 items-center text-xs text-muted-foreground">
                          {copy.notSet}
                        </span>
                      ) : null}
                      {canEditProfiles ? (
                        <FilePicker
                          aria-label={profileCopy.document}
                          showSelection={false}
                          disabled={
                            uploadingDocumentKey === "confidentiality-document"
                          }
                          onChange={(event) => {
                            const file = event.currentTarget.files?.[0];
                            event.currentTarget.value = "";
                            void uploadProfileDocument(
                              "confidentiality",
                              file,
                              (document) =>
                                patchForm({
                                  confidentialityDocumentId: document.id,
                                  confidentialityDocumentName:
                                    document.original_filename,
                                }),
                              "confidentiality-document",
                            );
                          }}
                        />
                      ) : null}
                    </div>
                  </Field>
                  <Field label={profileCopy.avvWorkContract}>
                    <NativeComboboxSelect
                      className={selectClass}
                      value={form.avvStatus}
                      onChange={(event) =>
                        patchForm({ avvStatus: event.target.value })
                      }
                    >
                      <option value="">{profileCopy.notSet}</option>
                      <option value="signed">{profileCopy.signed}</option>
                      <option value="pending">{profileCopy.pending}</option>
                    </NativeComboboxSelect>
                  </Field>
                  <Field label={profileCopy.avvSignedAt}>
                    <Input
                      type="date"
                      className={inputClass}
                      value={form.avvSignedAt}
                      onChange={(event) =>
                        patchForm({ avvSignedAt: event.target.value })
                      }
                    />
                  </Field>
                  <Field label={profileCopy.avvDocument}>
                    <div className="grid gap-2">
                      {form.avvDocumentId ? (
                        <Button
                          type="button"
                          variant="outline"
                          className="min-h-10 justify-start px-3 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-9 lg:pointer-fine:min-h-0 lg:pointer-fine:px-2"
                          onClick={() =>
                            void downloadProfileDocument(
                              form.avvDocumentId,
                              form.avvDocumentName || "avv-document",
                            )
                          }
                        >
                          {form.avvDocumentName || profileCopy.downloadDocument}
                        </Button>
                      ) : !canEditProfiles ? (
                        <span className="flex h-9 items-center text-xs text-muted-foreground">
                          {copy.notSet}
                        </span>
                      ) : null}
                      {canEditProfiles ? (
                        <FilePicker
                          aria-label={profileCopy.avvDocument}
                          showSelection={false}
                          disabled={uploadingDocumentKey === "avv-document"}
                          onChange={(event) => {
                            const file = event.currentTarget.files?.[0];
                            event.currentTarget.value = "";
                            void uploadProfileDocument(
                              "avv",
                              file,
                              (document) =>
                                patchForm({
                                  avvDocumentId: document.id,
                                  avvDocumentName: document.original_filename,
                                }),
                              "avv-document",
                            );
                          }}
                        />
                      ) : null}
                    </div>
                  </Field>
                  <Field label={profileCopy.gdprTraining}>
                    <Input
                      type="date"
                      className={inputClass}
                      value={form.gdprTrainingAt}
                      onChange={(event) =>
                        patchForm({ gdprTrainingAt: event.target.value })
                      }
                    />
                  </Field>
                  <Field label={profileCopy.workPermitValidUntil}>
                    <Input
                      type="date"
                      className={inputClass}
                      value={form.workPermitValidUntil}
                      onChange={(event) =>
                        patchForm({ workPermitValidUntil: event.target.value })
                      }
                    />
                  </Field>
                </div>
              </Section>

              <Section icon={Wallet} title={profileCopy.financeAccess}>
                {canEditProfiles && financeFieldsDisabled ? (
                  <p className="rounded-lg border border-amber-200/80 bg-amber-50/70 px-3 py-2 text-xs text-amber-900">
                    {isEditingOwnProfile
                      ? copy.selfPayEditHint
                      : copy.financeEditForbiddenHint}
                  </p>
                ) : null}
                <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3">
                  <Field label={profileCopy.hourlyRate}>
                    <MoneyInput
                      allowZero
                      disabled={financeFieldsDisabled}
                      className={inputClass}
                      value={form.hourlyRate}
                      onChange={(event) =>
                        patchForm({ hourlyRate: event.target.value })
                      }
                    />
                  </Field>
                  <Field label={profileCopy.salaryClass}>
                    <Input
                      disabled={financeFieldsDisabled}
                      className={inputClass}
                      value={form.salaryClass}
                      onChange={(event) =>
                        patchForm({ salaryClass: event.target.value })
                      }
                    />
                  </Field>
                  <Field label={profileCopy.billingStatus}>
                    <NativeComboboxSelect
                      disabled={financeFieldsDisabled}
                      className={selectClass}
                      value={form.billingStatus}
                      onChange={(event) =>
                        patchForm({ billingStatus: event.target.value })
                      }
                    >
                      <option value="">{profileCopy.notSet}</option>
                      <option value="unpaid">{profileCopy.unpaid}</option>
                      <option value="paid">{profileCopy.paid}</option>
                      <option value="overdue">{profileCopy.overdue}</option>
                    </NativeComboboxSelect>
                  </Field>
                  <Field label={profileCopy.bankDetails}>
                    <Input
                      disabled={financeFieldsDisabled}
                      className={inputClass}
                      value={form.bankDetails}
                      onChange={(event) =>
                        patchForm({ bankDetails: event.target.value })
                      }
                    />
                  </Field>
                  <Field label={profileCopy.taxNumber}>
                    <Input
                      disabled={financeFieldsDisabled}
                      className={inputClass}
                      value={form.taxNumber}
                      onChange={(event) =>
                        patchForm({ taxNumber: event.target.value })
                      }
                    />
                  </Field>
                  <Field label={profileCopy.ustIdnr}>
                    <Input
                      disabled={financeFieldsDisabled}
                      className={inputClass}
                      value={form.ustIdnr}
                      onChange={(event) => patchForm({ ustIdnr: event.target.value })}
                    />
                  </Field>
                  <Field label={profileCopy.accessLevel}>
                    <NativeComboboxSelect
                      className={selectClass}
                      value={form.accessLevel}
                      onChange={(event) =>
                        patchForm({ accessLevel: event.target.value })
                      }
                    >
                      <option value="">{profileCopy.notSet}</option>
                      <option value="appointment_only">{profileCopy.appointmentOnly}</option>
                      <option value="medical_shared">{profileCopy.medicalDataShared}</option>
                      <option value="full">{profileCopy.fullAccess}</option>
                    </NativeComboboxSelect>
                  </Field>
                  <Field label={profileCopy.autoBlockPolicy}>
                    <NativeComboboxSelect
                      className={selectClass}
                      value={form.autoBlockPolicy}
                      onChange={(event) =>
                        patchForm({ autoBlockPolicy: event.target.value })
                      }
                    >
                      <option value="">{profileCopy.notSet}</option>
                      <option value="immediate">{profileCopy.immediate}</option>
                      <option value="after_one_hour">{profileCopy.afterOneHour}</option>
                    </NativeComboboxSelect>
                  </Field>
                </div>
              </Section>

              <Section icon={ChartNoAxesCombined} title={profileCopy.performanceWorkload}>
                <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-4">
                  <Field label={profileCopy.weeklyCapacityHours}>
                    <Input
                      type="number"
                      className={inputClass}
                      value={form.weeklyCapacityHours}
                      onChange={(event) =>
                        patchForm({ weeklyCapacityHours: event.target.value })
                      }
                    />
                  </Field>
                  <Metric
                    label={profileCopy.bookedThisWeek}
                    value={displayNumber(
                      operations?.summary.booked_hours_week,
                      profileCopy.hoursSuffix,
                    )}
                  />
                  <Metric
                    label={profileCopy.capacity}
                    value={displayNumber(
                      operations?.summary.capacity_hours_week,
                      profileCopy.hoursSuffix,
                    )}
                  />
                  <Metric
                    label={profileCopy.utilization}
                    value={displayNumber(
                      operations?.summary.utilization_percent,
                      "%",
                    )}
                  />
                  <Metric
                    label={profileCopy.averageScore}
                    value={
                      operations?.summary.average_feedback_score == null
                        ? "—"
                        : `${displayNumber(operations.summary.average_feedback_score)}/5`
                    }
                  />
                  <Metric
                    label={profileCopy.feedback}
                    value={displayNumber(operations?.summary.feedback_count)}
                  />
                  <Metric
                    label={profileCopy.next30Days}
                    value={displayNumber(
                      operations?.summary.appointments_next_30_days,
                    )}
                  />
                  <Metric
                    label={profileCopy.activeTasks}
                    value={displayNumber(operations?.summary.active_tasks)}
                  />
                  <Metric
                    label={profileCopy.overdueTasks}
                    value={displayNumber(operations?.summary.overdue_tasks)}
                  />
                </div>

                {operationsLoading ? (
                  <div className="rounded-lg border border-border bg-background px-4 py-3 text-sm text-muted-foreground">
                    {profileCopy.loadingWorkload}
                  </div>
                ) : operations ? (
                  <div className="grid gap-3 xl:grid-cols-2">
                    <OperationsList icon={UsersRound}
                      title={profileCopy.assignedPatients}
                      items={operations.patients}
                      empty={profileCopy.noAssignedPatients}
                      renderItem={(item) => (
                        <div>
                          <span className="font-medium">
                            {displayValue(item.patient_code)} ·{" "}
                            {displayValue(item.patient_name)}
                          </span>
                          <span className="mt-1 block text-muted-foreground">
                            {formatCount(
                              lang === "de" ? "de" : "ru",
                              Number(item.appointment_count) || 0,
                              WORKLOAD_APPOINTMENT_WORDS,
                            )}{" "}
                            · {profileCopy.next} {compactDate(item.next_appointment_date)}
                          </span>
                        </div>
                      )}
                    />
                    <OperationsList icon={CalendarClock}
                      title={profileCopy.upcomingAppointments}
                      items={operations.upcoming_appointments}
                      empty={profileCopy.noUpcomingAppointments}
                      renderItem={(item) => (
                        <div>
                          <span className="font-medium">
                            {compactDate(item.date)} ·{" "}
                            {displayValue(item.time_start)}-
                            {/* A visit over several days ends on its last day. */}
                            {typeof item.end_date === "string" &&
                            typeof item.date === "string" &&
                            item.end_date > item.date
                              ? `${compactDate(item.end_date)} `
                              : ""}
                            {displayValue(item.time_end)}
                          </span>
                          <span className="mt-1 block text-muted-foreground">
                            {displayValue(item.patient_code)} ·{" "}
                            {displayValue(item.title)}
                          </span>
                        </div>
                      )}
                    />
                    <OperationsList icon={ListChecks}
                      title={profileCopy.activeTasks}
                      items={operations.active_tasks}
                      empty={profileCopy.noActiveTasks}
                      renderItem={(item) => (
                        <div>
                          <span className="font-medium">
                            {taskPriorityLabel(item.priority, lang)} ·{" "}
                            {displayValue(item.title)}
                          </span>
                          <span className="mt-1 block text-muted-foreground">
                            {profileCopy.due} {compactDate(item.due_date)} ·{" "}
                            {displayValue(item.order_number)}
                          </span>
                        </div>
                      )}
                    />
                    <OperationsList icon={Files}
                      title={profileCopy.recentReports}
                      items={operations.recent_reports}
                      empty={profileCopy.noReports}
                      renderItem={(item) => (
                        <div>
                          <span className="font-medium">
                            {displayNumber(item.hours, profileCopy.hoursSuffix)} ·{" "}
                            {reportApprovalLabel(String(item.approval_status ?? ""))}
                          </span>
                          <span className="mt-1 block text-muted-foreground">
                            {compactDate(item.appointment_date)} ·{" "}
                            {displayValue(item.patient_code)}
                            {/* Nothing to say about billing yet: no «бухгалтерия -». */}
                            {item.billing_status
                              ? ` · ${profileCopy.billing}: ${billingLineStatusLabel(item.billing_status, lang).toLowerCase()}`
                              : null}
                          </span>
                        </div>
                      )}
                    />
                    <OperationsList icon={ReceiptText}
                      title={profileCopy.billingLines}
                      items={operations.billing_lines}
                      empty={profileCopy.noBillingLines}
                      renderItem={(item) => (
                        <div>
                          <span className="font-medium">
                            {displayValue(item.order_number)} ·{" "}
                            {billingLineStatusLabel(item.status, lang)}
                          </span>
                          <span className="mt-1 block text-muted-foreground">
                            {displayValue(item.description)}
                            {/* A role without the finance right gets no price (null). */}
                            {item.unit_price == null
                              ? null
                              : ` · ${displayNumber(item.unit_price)} ${displayValue(item.currency)}`}
                          </span>
                        </div>
                      )}
                    />
                  </div>
                ) : null}
              </Section>

              <Section icon={Settings2} title={profileCopy.internalManagement}>
                <div className="grid gap-3 md:grid-cols-2">
                  <Field label={profileCopy.internalNotes}>
                    <textarea
                      className={cn(
                        textareaClass,
                        "disabled:cursor-not-allowed disabled:bg-muted disabled:opacity-50",
                      )}
                      disabled={!canEditProfiles}
                      value={form.internalNotes}
                      onChange={(event) =>
                        patchForm({ internalNotes: event.target.value })
                      }
                    />
                  </Field>
                  <Field label={profileCopy.equipment}>
                    <Input
                      className={inputClass}
                      value={form.equipment}
                      onChange={(event) => patchForm({ equipment: event.target.value })}
                    />
                  </Field>
                  <Field label={profileCopy.retentionDeleteAt}>
                    <Input
                      type="date"
                      className={inputClass}
                      value={form.retentionDeleteAt}
                      onChange={(event) =>
                        patchForm({ retentionDeleteAt: event.target.value })
                      }
                    />
                  </Field>
                  <Field label={profileCopy.erasureRequestStatus}>
                    <Input
                      className={inputClass}
                      value={form.erasureRequestStatus}
                      onChange={(event) =>
                        patchForm({ erasureRequestStatus: event.target.value })
                      }
                    />
                  </Field>
                </div>
              </Section>
                  </div>
                  </ReadOnlyScope>
                </AdminSheetScaffold>
              </form>
            ) : null}
          </SheetContent>
        </Sheet>
      </div>
    </div>
  );
}
