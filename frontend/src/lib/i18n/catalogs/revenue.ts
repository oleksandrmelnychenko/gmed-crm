import { pluralWord, type PluralWords } from "../plural";

export interface RevenueTranslations {
  finance_catalog_title: string;
  finance_catalog_description: string;
  finance_catalog_refresh: string;
  finance_catalog_active_tax_profiles: string;
  finance_catalog_total_count: string;
  finance_catalog_default_vat: string;
  finance_catalog_no_default_profile: string;
  finance_catalog_active_packages: string;
  finance_catalog_catalog_services: string;
  finance_catalog_vat_mapping_rows: string;
  finance_catalog_tax_profiles: string;
  finance_catalog_tax_profile_identity: string;
  finance_catalog_tax_profile_rules: string;
  finance_catalog_tax_profile_notes: string;
  finance_catalog_new_tax_profile: string;
  finance_catalog_profile_key: string;
  finance_catalog_name: string;
  finance_catalog_vat_rate: string;
  finance_catalog_vat_category: string;
  finance_catalog_description_label: string;
  finance_catalog_valid_from: string;
  finance_catalog_valid_to: string;
  finance_catalog_default_profile: string;
  finance_catalog_active: string;
  finance_catalog_create: string;
  finance_catalog_save_vat_profile: string;
  finance_catalog_edit_tax_profile: string;
  finance_catalog_vat_effective_hint: string;
  finance_catalog_loading_tax_profiles: string;
  finance_catalog_empty_tax_profiles: string;
  finance_catalog_default_badge: string;
  finance_catalog_edit: string;
  finance_catalog_reorder: string;
  finance_catalog_reorder_error: string;
  finance_catalog_service_package_catalog: string;
  finance_catalog_new_package: string;
  finance_catalog_package_basics: string;
  finance_catalog_package_pricing: string;
  finance_catalog_package_validity: string;
  finance_catalog_add_price_version: string;
  finance_catalog_edit_price_version: string;
  finance_catalog_price_name: string;
  finance_catalog_price_name_placeholder: string;
  finance_catalog_price_period: string;
  finance_catalog_price_versions_count: string;
  finance_catalog_prices_column: string;
  finance_catalog_open_ended: string;
  finance_catalog_price_current: string;
  finance_catalog_price_active: string;
  finance_catalog_price_future: string;
  finance_catalog_price_past: string;
  finance_catalog_confirm_delete_price_version: string;
  finance_catalog_delete_price_version_title: string;
  finance_catalog_error_price_period: string;
  finance_catalog_error_price_version_required: string;
  finance_catalog_error_save_price_version: string;
  finance_catalog_error_delete_price_version: string;
  finance_catalog_package_notes: string;
  finance_catalog_package_total: string;
  finance_catalog_package_key: string;
  finance_catalog_base_net_price: string;
  finance_catalog_package_vat_profile: string;
  finance_catalog_no_vat_profile: string;
  finance_catalog_currency: string;
  finance_catalog_included_items: string;
  finance_catalog_add_item: string;
  finance_catalog_add_existing_item: string;
  finance_catalog_service_key: string;
  finance_catalog_included_quantity: string;
  finance_catalog_unit_label: string;
  finance_catalog_unit_default: string;
  finance_catalog_overage_net_price: string;
  finance_catalog_package_item_pricing_mode: string;
  finance_catalog_package_item_pricing_automatic: string;
  finance_catalog_package_item_pricing_specific: string;
  finance_catalog_package_item_pricing_manual: string;
  finance_catalog_package_item_specific_price: string;
  finance_catalog_package_item_choose_price: string;
  finance_catalog_package_item_recommended: string;
  finance_catalog_error_specific_price_required: string;
  finance_catalog_item_vat_profile: string;
  finance_catalog_use_package_default_vat: string;
  finance_catalog_approval_required: string;
  finance_catalog_save_package: string;
  finance_catalog_edit_package: string;
  /** A catalog entry no longer offered for new use (QA round 14: «В архиве», not «Неактивен»). */
  finance_catalog_status_archived: string;
  finance_catalog_create_package: string;
  finance_catalog_loading_packages: string;
  finance_catalog_empty_packages: string;
  finance_catalog_net_label: string;
  finance_catalog_vat_label: string;
  finance_catalog_tax_profile_prefix: string;
  finance_catalog_approval_suffix: string;
  finance_catalog_more_items: string;
  finance_catalog_packages_column: string;
  finance_catalog_more_packages: string;
  finance_catalog_empty_included_items: string;
  finance_catalog_agency_service_vat_mapping: string;
  finance_catalog_loading_mapping: string;
  finance_catalog_empty_mapping: string;
  finance_catalog_service: string;
  finance_catalog_source: string;
  finance_catalog_error_load: string;
  finance_catalog_error_create_tax_profile: string;
  finance_catalog_error_update_tax_profile: string;
  finance_catalog_error_save_agency_service: string;
  finance_catalog_error_save_package: string;
  finance_catalog_error_profile_required: string;
  finance_catalog_error_agency_service_required: string;
  finance_catalog_error_agency_service_unit_price: string;
  finance_catalog_error_agency_service_vat_rate: string;
  finance_catalog_remove_agency_service_title: string;
  finance_catalog_delete_agency_service_message: string;
  finance_catalog_archive_agency_service_message: string;
  finance_catalog_remove_tax_profile_title: string;
  finance_catalog_delete_tax_profile_message: string;
  finance_catalog_archive_tax_profile_message: string;
  finance_catalog_tax_profile_locked_hint: string;
  finance_catalog_remove_package_title: string;
  finance_catalog_delete_package_message: string;
  finance_catalog_archive_package_message: string;
  finance_catalog_error_remove: string;
  finance_catalog_error_vat_rate: string;
  finance_catalog_error_package_required: string;
  finance_catalog_error_package_item_description: string;
  finance_catalog_error_base_price_numeric: string;
  finance_catalog_error_item_numbers: string;
  finance_catalog_vat_category_standard: string;
  finance_catalog_vat_category_zero_rated: string;
  finance_catalog_vat_category_exempt: string;
  finance_catalog_vat_category_reverse_charge: string;
  finance_catalog_vat_category_pass_through: string;
  finance_catalog_vat_category_custom: string;
  finance_catalog_vat_source_catalog: string;
  finance_catalog_vat_source_tax_profile: string;
  finance_catalog_vat_source_manual: string;
  finance_catalog_vat_source_legacy: string;
  finance_catalog_vat_source_pass_through: string;

  revenue_table_group_identity: string;
  revenue_table_group_context: string;
  revenue_table_group_status: string;
  revenue_table_group_finance: string;
  revenue_table_group_audit: string;
  revenue_table_group_accounting: string;
  revenue_common_quantity: string;
  revenue_common_net: string;
  revenue_common_gross: string;
  revenue_common_patient_id: string;
  revenue_common_updated_at: string;
  revenue_common_basic_data: string;
  revenue_common_validity_period: string;
  revenue_unit_default: string;
  revenue_unit_package: string;
  revenue_unit_hour: string;
  revenue_unit_ride: string;
  revenue_unit_day: string;
  revenue_unit_appointment: string;
  revenue_unit_item: string;
  revenue_filter_all_patients: string;
  revenue_filter_all_orders: string;

  revenue_contracts_access_denied: string;
  revenue_contracts_workspace_title: string;
  revenue_contracts_refresh: string;
  revenue_contracts_new_contract: string;
  revenue_contracts_new_quote: string;
  revenue_contracts_new_quote_accepted_kept: string;
  revenue_contracts_tab_contracts: string;
  revenue_contracts_tab_quotes: string;
  revenue_contracts_stats_signed_sent: string;
  revenue_contracts_stats_accepted: string;
  revenue_agency_service_title: string;
  revenue_agency_service_description: string;
  revenue_agency_service_search_placeholder: string;
  revenue_agency_service_active_only: string;
  revenue_agency_service_all_statuses: string;
  revenue_agency_service_inactive_only: string;
  revenue_agency_service_catalog_items: string;
  revenue_agency_service_active_metric: string;
  revenue_agency_service_priced_metric: string;
  revenue_agency_service_empty_title: string;
  revenue_agency_service_empty_description: string;
  revenue_agency_service_active_state: string;
  revenue_agency_service_inactive_state: string;
  revenue_agency_service_unit_price: string;
  revenue_agency_service_unit: string;
  revenue_agency_service_updated: string;
  revenue_agency_service_edit_title: string;
  revenue_agency_service_new_title: string;
  revenue_agency_service_help: string;
  revenue_agency_service_service_key: string;
  revenue_agency_service_service_name: string;
  revenue_agency_service_catalog_treatment_organization: string;
  revenue_agency_service_catalog_treatment_organization_description: string;
  revenue_agency_service_catalog_interpreter_hours: string;
  revenue_agency_service_catalog_interpreter_hours_description: string;
  revenue_agency_service_catalog_airport_transfer: string;
  revenue_agency_service_catalog_airport_transfer_description: string;
  revenue_agency_service_catalog_concierge_companion: string;
  revenue_agency_service_catalog_concierge_companion_description: string;
  revenue_agency_service_unit_label: string;
  revenue_agency_service_currency: string;
  revenue_agency_service_vat_percent: string;
  revenue_agency_service_description_label: string;
  revenue_agency_service_description_status: string;
  revenue_agency_service_active_hint: string;
  revenue_agency_service_save: string;
  revenue_agency_service_create: string;
  revenue_contracts_section_patient_status: string;
  revenue_contracts_section_contract_dates: string;
  contracts_valid_from: string;
  revenue_contracts_section_conditions: string;
  revenue_contracts_linked_patient_card_description: string;
  revenue_contracts_linked_orders_card_description: string;
  revenue_contracts_linked_documents_card_description: string;
  revenue_contracts_create_description: string;
  revenue_contracts_select_patient: string;
  revenue_contracts_create: string;
  revenue_quotes_section_order: string;
  revenue_quotes_section_notes: string;
  revenue_quotes_linked_patient_card_description: string;
  revenue_quotes_linked_order_card_description: string;
  revenue_quotes_linked_invoices_card_description: string;
  revenue_quotes_linked_documents_card_description: string;
  revenue_quotes_create_description: string;
  revenue_quotes_loading_orders: string;
  revenue_quotes_select_order: string;
  revenue_quotes_choose_order: string;
  revenue_quotes_create: string;
  revenue_contracts_sheet_description: string;
  revenue_contracts_overview_description: string;
  revenue_contracts_linked_description: string;
  revenue_contracts_orders: string;
  revenue_contracts_documents: string;
  revenue_contracts_save: string;
  revenue_quotes_sheet_description: string;
  revenue_quotes_overview_description: string;
  revenue_quotes_vat_total: string;
  revenue_quotes_gross_total: string;
  revenue_quotes_snapshot_version: string;
  revenue_quotes_linked_description: string;
  revenue_quotes_order: string;
  revenue_quotes_invoices: string;
  revenue_quotes_lifecycle: string;
  revenue_quotes_lifecycle_description: string;
  revenue_quotes_save: string;
  revenue_quotes_line_items: string;
  revenue_quotes_line_items_description: string;
  revenue_quotes_empty_line_items: string;
  revenue_quotes_empty_line_items_description: string;
  revenue_quotes_version_history: string;
  revenue_quotes_version_history_description: string;
  revenue_quotes_empty_versions: string;
  revenue_quotes_empty_versions_description: string;
  revenue_quotes_version: string;
  revenue_quotes_version_snapshot: string;
  revenue_quotes_version_status_update: string;
  revenue_quotes_version_superseded: string;
  revenue_quotes_version_order_cancelled: string;
  revenue_quotes_line_items_count: string;
  revenue_contract_status_draft: string;
  revenue_contract_status_sent: string;
  revenue_contract_status_signed: string;
  revenue_contract_status_expired: string;
  revenue_contract_status_terminated: string;
  revenue_quote_status_draft: string;
  revenue_quote_status_sent: string;
  revenue_quote_status_accepted: string;
  revenue_quote_status_rejected: string;
  revenue_quote_status_expired: string;
  revenue_quote_status_superseded: string;

  revenue_invoices_create_description: string;
  revenue_invoices_section_quote: string;
  revenue_invoices_section_invoice_settings: string;
  revenue_invoices_pdf_fallback_filename: string;
  revenue_invoices_ledger_date: string;
  revenue_invoices_ledger_direction: string;
  revenue_invoices_ledger_entry: string;
  revenue_invoices_ledger_category: string;
  revenue_invoices_ledger_period: string;
  revenue_invoices_vat_source: string;
  revenue_invoices_visibility_title: string;
  revenue_invoices_visibility_description: string;
  revenue_invoices_patient_preview: string;
  revenue_invoices_preview_portal: string;
  revenue_invoices_preview_amounts: string;
  revenue_invoices_preview_lines: string;
  revenue_invoices_preview_pdf: string;
  revenue_invoices_visible: string;
  revenue_invoices_hidden_from_patient: string;
  revenue_invoices_line_count_visible: string;
  revenue_invoices_pdf_available: string;
  revenue_invoices_pdf_blocked: string;
  revenue_invoices_portal_visible: string;
  revenue_invoices_hide_amounts: string;
  revenue_invoices_patient_sees_lines: string;
  revenue_invoices_patient_pdf_available: string;
  revenue_invoices_visibility_note: string;
  revenue_invoices_save_visibility: string;
  revenue_invoices_current_payer: string;
  revenue_invoices_payer_relation: string;
  revenue_invoices_payer_relation_none: string;
  revenue_invoices_contact_name: string;
  revenue_invoices_email: string;
  revenue_invoices_phone: string;
  revenue_invoices_relationship: string;
  revenue_invoices_payer_notes: string;
  revenue_invoices_payer_address_supplement: string;
  revenue_invoices_payer_address_street: string;
  revenue_invoices_payer_address_zip: string;
  revenue_invoices_payer_address_city: string;
  revenue_invoices_payer_address_country: string;
  revenue_invoices_recipient_payer: string;
  revenue_invoices_recipient_patient: string;
  revenue_invoices_recipient_address_missing: string;
  revenue_invoices_draft_number: string;
  revenue_invoices_draft_preview_pdf: string;
  revenue_invoices_release_hint: string;
  revenue_invoices_due_date_before_invoice_date: string;
  revenue_invoices_due_date_locked: string;
  revenue_invoices_notes_locked: string;
  revenue_invoices_notes_locked_credit_note: string;
  revenue_invoices_open_credit_note: string;
  revenue_invoices_storno_action: string;
  revenue_invoices_document_draft_preview: string;
  revenue_invoices_document_archived: string;
  revenue_invoices_dunning_new_deadline: string;
  revenue_invoices_dunning_letter: string;
  revenue_invoices_dunning_letter_download: string;
  revenue_invoices_save_payer: string;
  revenue_invoices_redaction_invoice_hidden: string;
  revenue_invoices_redaction_amounts_hidden: string;
  revenue_invoices_redaction_line_items_hidden: string;
  revenue_invoice_status_draft: string;
  revenue_invoice_status_sent: string;
  revenue_invoice_status_partially_paid: string;
  revenue_invoice_status_paid: string;
  revenue_invoice_status_overdue: string;
  revenue_invoice_status_cancelled: string;
  revenue_invoice_status_credited: string;
  revenue_invoice_status_advance_covered: string;
  revenue_invoice_status_advance_set_off: string;
  revenue_estimated_outlays: string;
  revenue_invoices_storno_title: string;
  revenue_invoices_storno_download: string;
  revenue_invoices_status_reason: string;
  revenue_invoices_reason_required: string;
  revenue_invoices_dunning_block: string;
  revenue_invoices_dunning_block_active: string;
  revenue_invoices_dunning_block_set: string;
  revenue_invoices_dunning_block_clear: string;
  revenue_invoices_dunning_block_reason: string;
  revenue_invoices_dunning_block_clear_reason: string;
  revenue_invoices_dunning_blocked: string;
  revenue_termination_to_credit: string;
  revenue_invoice_type_advance: string;
  revenue_invoice_type_interim: string;
  revenue_invoice_type_final: string;
  revenue_dunning_level_first: string;
  revenue_dunning_level_second: string;
  revenue_dunning_level_collections: string;
  revenue_accounting_direction_income: string;
  revenue_accounting_direction_expense: string;
  revenue_accounting_category_service_revenue: string;
  revenue_accounting_category_cost_passthrough_revenue: string;
  revenue_accounting_category_provider_expense: string;
}

/** "1 страна / 2 страны / 5 стран", "1 Lead-Land / 2 Lead-Länder" (QA E3-06). */
const LEAD_COUNTRY_WORDS: PluralWords = {
  ru: ["страна", "страны", "стран"],
  de: ["Lead-Land", "Lead-Länder"],
};

// The counted phrases of the reports page follow their count (verification
// 2026-11-10: «23 отслеживаемых счетов», «42 предложений», «4 клиник / 54 приёмов»).
const TRACKED_INVOICE_WORDS: PluralWords = {
  ru: ["отслеживаемый счёт", "отслеживаемых счёта", "отслеживаемых счетов"],
  de: ["erfasste Rechnung", "erfasste Rechnungen"],
};
const QUOTE_WORDS: PluralWords = {
  ru: ["предложение", "предложения", "предложений"],
  de: ["Angebot", "Angebote"],
};
const CLINIC_WORDS: PluralWords = {
  ru: ["клиника", "клиники", "клиник"],
  de: ["Klinik", "Kliniken"],
};
const APPOINTMENT_WORDS: PluralWords = {
  ru: ["приём", "приёма", "приёмов"],
  de: ["Termin", "Termine"],
};
const DOCTOR_WORDS: PluralWords = {
  ru: ["врач", "врача", "врачей"],
  de: ["Arzt", "Ärzte"],
};
const LINKED_LETTER_WORDS: PluralWords = {
  ru: ["связанное врачебное письмо", "связанных врачебных письма", "связанных врачебных писем"],
  de: ["verknüpfter Arztbrief", "verknüpfte Arztbriefe"],
};

const revenueReportsTextDe = {
        accessTitle: "Berichte",
        accessDescription:
          "Dieser Arbeitsbereich steht nur für Geschäftsleitung, Assistenz, Patientenmanagement, Abrechnung und Sales zur Verfügung.",
        loadingWorkspace: "Berichtsarbeitsbereich wird geladen...",
        analytics: "Analytik",
        workspaceTitle: "Berichtsarbeitsbereich",
        workspaceDescription:
          "Strukturierte Auswertungen nach Kliniken, Ärzten, Patientengeografien und Leistungsarten mit rollenabhängiger Finanzsicht und CSV-Export.",
        refresh: "Aktualisieren",
        loadError: "Berichtsarbeitsbereich konnte nicht geladen werden.",
        exportError: "Bericht konnte nicht exportiert werden.",
        exportCsv: "Als CSV exportieren",
        countsOnly: "Nur Mengen",
        roleScoped: "Rollenabhängig",
        notRated: "Noch nicht bewertet",
        noBaseline: "Keine Vergleichsbasis",
        noResponses: "Keine Antworten",
        locationNotSet: "Ort nicht angegeben",
        noRecentActivity: "Keine aktuelle Aktivität",
        unknown: "Unbekannt",
        weightedHidden: "Gewichtung ausgeblendet",
        clearDrillDown: "Drill-down zurücksetzen",
        drillIntoDoctors: "Ärzte anzeigen",
        openProvider: "Anbieter öffnen",
        financialMetricsVisible: "Finanzkennzahlen sichtbar",
        countsOnlyMode: "Nur Mengenmodus",
        sectionLabels: {
          clinics: "Klinikbericht",
          countries: "Länderbericht",
          service_types: "Bericht nach Leistungsarten",
          medical_providers: "Medizinische Leistungserbringer",
          provider_costs: "Kostenentwicklung Anbieter",
          billing_kpis: "Abrechnungs-KPIs",
          doctors: "Arzt-Drill-down",
          non_medical_providers: "Nicht-medizinische Anbieter",
          sales_kpis: "Vertriebs-KPIs",
        },
        serviceTypes: {
          medical: "Medizinisch",
          non_medical: "Nicht medizinisch",
          cost_passthrough: "Durchlaufkosten",
        },
        summary: {
          activePatients: "Aktive Patienten",
          activeOrders: "Aktive Aufträge",
          activeClinics: "Aktive Kliniken",
          deliveredServiceItems: "Erbrachte Leistungspositionen",
          deliveredServiceVolume: "Erbrachtes Leistungsvolumen",
        },
        billing: {
          title: "Abrechnungs-KPI-Scorecard",
          description:
            "Rechnungsdurchsatz, Inkassodisziplin und Zahlerstruktur aus dem aktuellen Abrechnungsmodell.",
          trackedInvoices: (count: number) => `${count} ${pluralWord("de", count, TRACKED_INVOICE_WORDS)}`,
          invoices30d: "Rechnungen / 30 T.",
          openReceivables: "Offene Forderungen",
          paid14d: "Bezahlt innerhalb von 14 T.",
          dunningShare: "Mahnquote",
          avgServiceToInvoice: "Ø Leistung bis Rechnung",
          selfPayShare: "Selbstzahleranteil",
          averageInvoiceGross: "Ø Rechnungsbrutto",
          overdueInvoices: "Überfällige Rechnungen",
          costPassthroughShare: "Anteil Durchlaufkosten",
        },
        sales: {
          title: "Vertriebs-KPI-Übersicht",
          description:
            "Lead-Dynamik, Konversionsdruck und Wachstum neuer Kliniken aus der CRM-Schicht.",
          leadCountries: (count: number) =>
            `${count} ${pluralWord("de", count, LEAD_COUNTRY_WORDS)}`,
          newLeads30d: "Neue Leads / 30 T.",
          qualified30d: "Qualifiziert / 30 T.",
          converted30d: "Konvertiert / 30 T.",
          leadToPatient: "Lead → Patient",
          newPartnerClinicsQuarter: "Neue Partnerkliniken / Quartal",
          topLeadCountries90d: "Top-Lead-Länder / 90 T.",
          noLeadGeographyYet: "Noch keine Lead-Geografie vorhanden.",
          countryNotSpecified: "Nicht angegeben",
        },
        forecast: {
          openQuotes: "Offene Angebote",
          pipelineGross: "Angebotsvolumen brutto",
          milestones30d: "Meilensteine / 30 T.",
          appointments30d: "Termine / 30 T.",
          pipelineTitle: "Prognose-Pipeline",
          pipelineDescription:
            "Offenes Angebotsvolumen mit einfacher Gewichtung nach Reifegrad und nahem Ablaufdruck.",
          quotes: (count: number) => `${count} ${pluralWord("de", count, QUOTE_WORDS)}`,
          expiring14d: "Läuft aus / 14 T.",
          grossPipeline: "Angebotsvolumen brutto",
          weighted: "Gewichtet",
          readModel: "Statusgewichtung",
          readModelLegend: "Entwurf 25 % / Gesendet 60 % / Angenommen 100 %",
          quoteStatuses: {
            draft: "Entwurf",
            sent: "Gesendet",
            accepted: "Angenommen",
            rejected: "Abgelehnt",
            expired: "Abgelaufen",
          },
          statusSummary: (quotes: number, expiring: number) =>
            `${quotes} Angebote · ${expiring} laufen in 14 Tagen aus`,
          weightedValue: (value: string) => `${value} gewichtet`,
          collectionsTitle: "Forderungsprognose",
          collectionsDescription:
            "Was bald fällig ist, bereits überfällig ist oder noch im Forderungsmanagement liegt.",
          due14d: "Fällig / 14 T.",
          overdue: "Überfällig",
          debtWorkflows: "Debt-Workflows",
          escalationSplit: "Eskaltionsmix",
          workflowOpenReview: (open: number, review: number) =>
            `${open} offen / ${review} Review innerhalb von 7 T.`,
          escalationSplitValue: (plans: number, escalated: number) =>
            `${plans} Zahlungspläne / ${escalated} eskaliert`,
          followupTitle: "Nachsorge-Prognose",
          followupDescription:
            "Meilensteine, die in den nächsten 30 Tagen auf Basis des aktuellen Nachsorgestatus fällig werden.",
          activeFollowupOrders: "Aktive Nachsorge-Aufträge",
          oneWeekOneMonthSixMonth: "1 Woche / 1 Monat / 6 Monate",
          doctorPackageResults: "Arzt / Paketende / Ergebnisse",
          clinicCapacityTitle: "Klinikauslastung nächste 30 Tage",
          clinicCapacityDescription:
            "Vorausschauende Kliniklast aus geplanten/bestätigten Terminen und Nachsorgebedarf.",
          clinicCapacityBadge: (clinics: number, appointments: number) =>
            `${clinics} ${pluralWord("de", clinics, CLINIC_WORDS)} / ${appointments} ${pluralWord("de", appointments, APPOINTMENT_WORDS)}`,
          doctors: (count: number) => `${count} ${pluralWord("de", count, DOCTOR_WORDS)}`,
          followup30d: "Nachsorge / 30 T.",
          patients30d: "Patienten / 30 T.",
          orders30d: "Aufträge / 30 T.",
        },
        clinicReport: {
          title: "Klinikbericht",
          description:
            "Medizinische Partnerkliniken nach jüngster Aktivität, erbrachten Leistungen, Antwortgeschwindigkeit und Qualitätsindikatoren aus Feedback und Nachsorgeabschluss.",
          empty: "Noch keine Daten für den Klinikbericht verfügbar.",
        },
        serviceTypeReport: {
          title: "Bericht nach Leistungsarten",
          description:
            "Erbrachtes medizinisches, nicht-medizinisches und durchlaufendes Leistungsvolumen nach Serviceklasse.",
          empty: "Noch keine Daten zum Bericht nach Leistungsarten verfügbar.",
        },
        medicalProviders: {
          title: "Leistung medizinischer Anbieter",
          description:
            "Partnerorientierte Klinikaktivität und Umsatzsicht für Leistungsmix, Patientengeografie und Sales-Vergleiche ohne Patientendetail.",
          empty: "Noch keine Daten zur Leistung medizinischer Anbieter verfügbar.",
        },
        providerCosts: {
          title: "Kostenentwicklung Anbieter",
          description:
            "Historische Entwicklung der Stückkosten nach Klinik und erbrachter Leistung zur Unterstützung von Kalkulationen und Marktvergleichen.",
          empty: "Noch keine Daten zur Kostenentwicklung verfügbar.",
        },
        nonMedicalProviders: {
          title: "Bericht nicht-medizinische Anbieter",
          description:
            "Concierge-orientiertes Partnervolumen über Serviceportfolio, aktuelle Anfragelast, Patientenreichweite und Feedback.",
          empty: "Noch keine Daten zu nicht-medizinischen Anbietern verfügbar.",
        },
        countries: {
          title: "Länderbericht",
          description:
            "Patientengeografie gruppiert nach aktiven Profilen und aktueller Auftragsnachfrage.",
          empty: "Noch keine Daten für den Länderbericht verfügbar.",
          summary: (patients: number, orders: number) =>
            `${patients} aktive Patienten · ${orders} aktive Aufträge`,
        },
        doctors: {
          title: "Arzt-Drill-down",
          description:
            "Arztbezogene Aktivität, Patientenreichweite, Antwortgeschwindigkeit und Qualitätssignale aus direktem Feedback und Nachsorgeausführung. Klinik-Drill-down grenzt auf einen Anbieter ein.",
          empty: "Für den gewählten Scope sind noch keine Arzt-Drill-down-Daten verfügbar.",
        },
        visibility: {
          title: "Sichtbarkeit",
          description:
            "Bereiche und Finanzkennzahlen werden nach aktueller Rolle beschnitten. Diese Seite nutzt bewusst das Backend-Read-Model statt rein clientseitiger Filterung.",
        },
        common: {
          appointments90d: "Termine / 90 T.",
          patients90d: "Patienten / 90 T.",
          deliveredItems: "Erbrachte Positionen",
          doctors: "Ärzte",
          feedback: "Feedback",
          feedbackCount: "Anzahl Feedbacks",
          treatmentScore: "Behandlungsscore",
          doctorCommunication: "Arztkommunikation",
          clinicResponseTime: "Klinik-Reaktionszeit",
          doctorResponseTime: "Arzt-Reaktionszeit",
          writtenFindings: "Schriftliche Befunde",
          followupCompletion: "Nachsorgeabschluss",
          clinicalOutcome: "Klinisches Ergebnis",
          experienceBundle: "Erlebnisbündel",
          answeredOpen: (answered: number, open: number) =>
            `${answered} beantwortet · ${open} offen`,
          linkedArztbrief: (count: number) => `${count} ${pluralWord("de", count, LINKED_LETTER_WORDS)}`,
          followupOrders: (done: number, total: number) => `${done}/${total} Aufträge`,
          yes: "ja",
          partial: "teilweise",
          complications: "Komplikationen",
          org: "Organisation",
          service: "Service",
          ambience: "Umfeld",
          value: "Preis-Leistung",
          itemsOrdersPatients: (items: number, orders: number, patients: number) =>
            `${items} Positionen · ${orders} Aufträge · ${patients} Patienten`,
          ordersDelivered: "Aufträge / erbracht",
          doctorNetwork: "Ärztenetzwerk",
          lastActivity: (date: string) => `Letzte Aktivität ${date}`,
          specialties: "Fachgebiete",
          serviceMix: "Leistungsmix",
          patientCountryMix: "Patientenländer",
          noSpecialtyData: "Keine Fachgebietsdaten",
          unknownSpecialty: "Ohne Fachgebiet",
          noDeliveredServicesYet: "Noch keine erbrachten Leistungen",
          unnamedService: "Unbenannte Leistung",
          noCountryData: "Keine Länderdaten",
          samples: "Stichproben",
          latestVsFirst: "Aktuell vs. zuerst",
          average: "Durchschnitt",
          observedRange: "Beobachtungszeitraum",
          latest: "zuletzt",
          min: "Min.",
          max: "Max.",
          services: "Leistungen",
          location: "Standort",
          category: "Kategorie",
          internalRating: "Interne Bewertung",
          conciergeRequests90d: "Concierge-Anfragen / 90 T.",
          openRequests: "Offene Anfragen",
          completed90d: "Abgeschlossen / 90 T.",
          conciergeScore: "Concierge-Score",
          feedbackVendors: (feedback: number, vendors: number) =>
            `${feedback} Feedbacks / ${vendors} Anbieter`,
        },
      }
;

export type RevenueReportsText = typeof revenueReportsTextDe;

const revenueReportsTextRu: RevenueReportsText = {
        accessTitle: "Отчёты",
        accessDescription:
          "Это рабочее пространство доступно только руководству, ассистенту CEO, менеджерам пациентов, бухгалтерии и отделу продаж.",
        loadingWorkspace: "Загрузка рабочего пространства отчётов...",
        analytics: "Аналитика",
        workspaceTitle: "Рабочее пространство отчётов",
        workspaceDescription:
          "Структурированные отчёты по клиникам, врачам, географии пациентов и типам услуг с ролевой видимостью финансов и экспортом CSV.",
        refresh: "Обновить",
        loadError: "Не удалось загрузить рабочее пространство отчётов.",
        exportError: "Не удалось экспортировать отчёт.",
        exportCsv: "Экспорт в CSV",
        countsOnly: "Только количества",
        roleScoped: "По роли",
        notRated: "Пока без оценки",
        noBaseline: "Нет базы сравнения",
        noResponses: "Нет ответов",
        locationNotSet: "Локация не указана",
        noRecentActivity: "Недавней активности нет",
        unknown: "Неизвестно",
        weightedHidden: "Взвешенная сумма скрыта",
        clearDrillDown: "Сбросить детализацию",
        drillIntoDoctors: "Показать врачей",
        openProvider: "Открыть провайдера",
        financialMetricsVisible: "Финансовые метрики видимы",
        countsOnlyMode: "Режим только количеств",
        sectionLabels: {
          clinics: "Отчёт по клиникам",
          countries: "Отчёт по странам",
          service_types: "Отчёт по типам услуг",
          medical_providers: "Медицинские провайдеры",
          provider_costs: "Динамика стоимости провайдеров",
          billing_kpis: "KPI бухгалтерии",
          doctors: "Детализация по врачам",
          non_medical_providers: "Немедицинские провайдеры",
          sales_kpis: "KPI продаж",
        },
        serviceTypes: {
          medical: "Медицинские",
          non_medical: "Немедицинские",
          cost_passthrough: "Проходные расходы",
        },
        summary: {
          activePatients: "Активные пациенты",
          activeOrders: "Активные заказы",
          activeClinics: "Активные клиники",
          deliveredServiceItems: "Оказанные позиции услуг",
          deliveredServiceVolume: "Объём оказанных услуг",
        },
        billing: {
          title: "Сводка KPI бухгалтерии",
          description:
            "Пропускная способность счетов, платёжная дисциплина и структура плательщиков из текущей модели расчётов.",
          trackedInvoices: (count: number) => `${count} ${pluralWord("ru", count, TRACKED_INVOICE_WORDS)}`,
          invoices30d: "Счета / 30 дн.",
          openReceivables: "Открытая дебиторка",
          paid14d: "Оплачено за 14 дн.",
          dunningShare: "Доля претензий",
          avgServiceToInvoice: "Среднее от услуги до счёта",
          selfPayShare: "Доля самооплаты",
          averageInvoiceGross: "Средний счёт брутто",
          overdueInvoices: "Просроченные счета",
          costPassthroughShare: "Доля проходных расходов",
        },
        sales: {
          title: "Сводка KPI продаж",
          description:
            "Динамика лидов, давление по конверсии и рост новых клиник из CRM-слоя.",
          leadCountries: (count: number) =>
            `${count} ${pluralWord("ru", count, LEAD_COUNTRY_WORDS)} по лидам`,
          newLeads30d: "Новые лиды / 30 дн.",
          qualified30d: "Квалифицировано / 30 дн.",
          converted30d: "Конвертировано / 30 дн.",
          leadToPatient: "Лид → пациент",
          newPartnerClinicsQuarter: "Новые партнёрские клиники / квартал",
          topLeadCountries90d: "Топ стран по лидам / 90 дн.",
          noLeadGeographyYet: "География лидов пока отсутствует.",
          countryNotSpecified: "Не указана",
        },
        forecast: {
          openQuotes: "Открытые предложения",
          pipelineGross: "Объём предложений брутто",
          milestones30d: "Вехи / 30 дн.",
          appointments30d: "Приёмы / 30 дн.",
          pipelineTitle: "Прогноз воронки",
          pipelineDescription:
            "Объём открытых предложений с простой взвешенной оценкой по зрелости и ближайшему сроку истечения.",
          quotes: (count: number) => `${count} ${pluralWord("ru", count, QUOTE_WORDS)}`,
          expiring14d: "Истекает / 14 дн.",
          grossPipeline: "Объём предложений брутто",
          weighted: "Взвешено",
          readModel: "Вес по статусу",
          readModelLegend: "Черновик 25 % / Отправлено 60 % / Принято 100 %",
          quoteStatuses: {
            draft: "Черновик",
            sent: "Отправлено",
            accepted: "Принято",
            rejected: "Отклонено",
            expired: "Истекло",
          },
          statusSummary: (quotes: number, expiring: number) =>
            `${quotes} предложений · ${expiring} истекают в ближайшие 14 дней`,
          weightedValue: (value: string) => `${value} взвешено`,
          collectionsTitle: "Прогноз по взысканиям",
          collectionsDescription:
            "Что скоро станет к оплате, уже просрочено или всё ещё находится в работе с долгами.",
          due14d: "К оплате / 14 дн.",
          overdue: "Просрочено",
          debtWorkflows: "Сценарии взыскания",
          escalationSplit: "Структура эскалаций",
          workflowOpenReview: (open: number, review: number) =>
            `${open} открыто / ${review} на проверке в течение 7 дн.`,
          escalationSplitValue: (plans: number, escalated: number) =>
            `${plans} платёжных планов / ${escalated} эскалировано`,
          followupTitle: "Прогноз сопровождения",
          followupDescription:
            "Вехи, которые должны наступить в ближайшие 30 дней на основе текущего состояния сопровождения по заказам.",
          activeFollowupOrders: "Активные заказы сопровождения",
          oneWeekOneMonthSixMonth: "1 неделя / 1 месяц / 6 месяцев",
          doctorPackageResults: "Врач / окончание пакета / результаты",
          clinicCapacityTitle: "Загрузка клиник на ближайшие 30 дней",
          clinicCapacityDescription:
            "Прогноз нагрузки на клиники по запланированным и подтверждённым приёмам, а также спросу на сопровождение.",
          clinicCapacityBadge: (clinics: number, appointments: number) =>
            `${clinics} ${pluralWord("ru", clinics, CLINIC_WORDS)} / ${appointments} ${pluralWord("ru", appointments, APPOINTMENT_WORDS)}`,
          doctors: (count: number) => `${count} ${pluralWord("ru", count, DOCTOR_WORDS)}`,
          followup30d: "Сопровождение / 30 дн.",
          patients30d: "Пациенты / 30 дн.",
          orders30d: "Заказы / 30 дн.",
        },
        clinicReport: {
          title: "Отчёт по клиникам",
          description:
            "Медицинские партнёрские клиники, ранжированные по недавней активности, оказанным позициям, скорости ответа и качественным сигналам из отзывов и завершения сопровождения.",
          empty: "Данных для отчёта по клиникам пока нет.",
        },
        serviceTypeReport: {
          title: "Отчёт по типам услуг",
          description:
            "Объём оказанных медицинских, немедицинских и проходных услуг по классам сервисов.",
          empty: "Данных для отчёта по типам услуг пока нет.",
        },
        medicalProviders: {
          title: "Эффективность медицинских провайдеров",
          description:
            "Партнёрский обзор активности клиник и выручки по структуре услуг, географии пациентов и сравнениям продаж без детализации по пациентам.",
          empty: "Данных по медицинским провайдерам пока нет.",
        },
        providerCosts: {
          title: "Динамика стоимости провайдеров",
          description:
            "Историческое движение стоимости за единицу по клиникам и оказанным услугам для оценки цен и рыночных сравнений.",
          empty: "Данных по динамике стоимости пока нет.",
        },
        nonMedicalProviders: {
          title: "Отчёт по немедицинским провайдерам",
          description:
            "Консьерж-ориентированный объём партнёров по портфелю услуг, текущей нагрузке запросов, охвату пациентов и отзывам.",
          empty: "Данных по немедицинским провайдерам пока нет.",
        },
        countries: {
          title: "Отчёт по странам",
          description:
            "География пациентов, сгруппированная по активным профилям и текущему спросу на заказы.",
          empty: "Данных для отчёта по странам пока нет.",
          summary: (patients: number, orders: number) =>
            `${patients} активных пациентов · ${orders} активных заказов`,
        },
        doctors: {
          title: "Детализация по врачам",
          description:
            "Активность врачей, охват пациентов, скорость ответа и качественные сигналы на основе прямых отзывов и выполнения сопровождения. Детализация по клинике сужает выборку до одного провайдера.",
          empty: "Для выбранной области данных по врачам пока нет.",
        },
        visibility: {
          title: "Видимость",
          description:
            "Разделы и финансовые метрики урезаются текущей ролью. Эта страница намеренно использует backend read model, а не только клиентскую фильтрацию.",
        },
        common: {
          appointments90d: "Приёмы / 90 дн.",
          patients90d: "Пациенты / 90 дн.",
          deliveredItems: "Оказанные позиции",
          doctors: "Врачи",
          feedback: "Отзывы",
          feedbackCount: "Количество отзывов",
          treatmentScore: "Оценка лечения",
          doctorCommunication: "Коммуникация врача",
          clinicResponseTime: "Скорость ответа клиники",
          doctorResponseTime: "Скорость ответа врача",
          writtenFindings: "Письменные заключения",
          followupCompletion: "Завершение сопровождения",
          clinicalOutcome: "Клинический результат",
          experienceBundle: "Комплекс впечатлений",
          answeredOpen: (answered: number, open: number) =>
            `${answered} отвечено · ${open} открыто`,
          linkedArztbrief: (count: number) => `${count} ${pluralWord("ru", count, LINKED_LETTER_WORDS)}`,
          followupOrders: (done: number, total: number) => `${done}/${total} заказов`,
          yes: "да",
          partial: "частично",
          complications: "осложнения",
          org: "Организация",
          service: "Сервис",
          ambience: "Атмосфера",
          value: "Цена-качество",
          itemsOrdersPatients: (items: number, orders: number, patients: number) =>
            `${items} позиций · ${orders} заказов · ${patients} пациентов`,
          ordersDelivered: "Заказы / оказано",
          doctorNetwork: "Сеть врачей",
          lastActivity: (date: string) => `Последняя активность ${date}`,
          specialties: "Специализации",
          serviceMix: "Микс услуг",
          patientCountryMix: "Страны пациентов",
          noSpecialtyData: "Нет данных по специализациям",
          unknownSpecialty: "Без специализации",
          noDeliveredServicesYet: "Оказанных услуг пока нет",
          unnamedService: "Услуга без названия",
          noCountryData: "Нет данных по странам",
          samples: "Выборки",
          latestVsFirst: "Последнее vs первое",
          average: "Среднее",
          observedRange: "Период наблюдения",
          latest: "последнее",
          min: "Мин.",
          max: "Макс.",
          services: "Услуги",
          location: "Локация",
          category: "Категория",
          internalRating: "Внутр. оценка",
          conciergeRequests90d: "Консьерж-запросы / 90 дн.",
          openRequests: "Открытые запросы",
          completed90d: "Завершено / 90 дн.",
          conciergeScore: "Оценка консьержа",
          feedbackVendors: (feedback: number, vendors: number) =>
            `${feedback} отзывов / ${vendors} поставщиков`,
        },
      }
;

const revenueReportsText: Record<"de" | "ru", RevenueReportsText> = {
  de: revenueReportsTextDe,
  ru: revenueReportsTextRu,
};

export function getRevenueReportsText(lang: "de" | "ru"): RevenueReportsText {
  return revenueReportsText[lang];
}

export { revenueRu } from "./revenue.ru";
export { revenueDe } from "./revenue.de";
