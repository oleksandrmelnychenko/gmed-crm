-- Outgoing invoices to clinics/providers, doctors, and any counterparty/entity
-- in the system (Task D).
--
-- 1. Relaxes `invoices.patient_id NOT NULL` and introduces `invoice_scope`
--    ('patient' | 'counterparty') so invoices can be issued directly to
--    providers, provider doctors, other CRM entities, or custom counterparties
--    without requiring a patient or order record.
-- 2. Adds B2B & EN 16931 recipient fields (`payer_vat_id` / BT-48,
--    `payer_tax_number`, `payer_buyer_reference` / BT-10), explicit
--    `recipient_language`, and `request_id` idempotency.
-- 3. Extends `invoice_recipient_resolve`, `invoice_recipient_identity`, and
--    `invoices_release_recipient_snapshot` (GoBD freeze) for counterparty
--    recipients.
-- 4. Fixes NULL comparison traps in invoice validation triggers
--    (`validate_patient_invoice_context`, `validate_invoice_credit_transfer`,
--    `validate_external_patient_invoice_allocation`).

ALTER TABLE invoices
    ALTER COLUMN patient_id DROP NOT NULL;

ALTER TABLE invoices
    ADD COLUMN IF NOT EXISTS invoice_scope TEXT NOT NULL DEFAULT 'patient',
    ADD COLUMN IF NOT EXISTS recipient_provider_id UUID REFERENCES providers(id) ON DELETE RESTRICT,
    ADD COLUMN IF NOT EXISTS recipient_provider_doctor_id UUID REFERENCES provider_doctors(id) ON DELETE RESTRICT,
    ADD COLUMN IF NOT EXISTS recipient_entity_type TEXT,
    ADD COLUMN IF NOT EXISTS recipient_entity_id UUID,
    ADD COLUMN IF NOT EXISTS payer_vat_id TEXT,
    ADD COLUMN IF NOT EXISTS payer_tax_number TEXT,
    ADD COLUMN IF NOT EXISTS payer_buyer_reference TEXT,
    ADD COLUMN IF NOT EXISTS recipient_language TEXT,
    ADD COLUMN IF NOT EXISTS request_id UUID;

ALTER TABLE invoices
    DROP CONSTRAINT IF EXISTS invoices_invoice_scope_chk,
    ADD CONSTRAINT invoices_invoice_scope_chk
        CHECK (invoice_scope IN ('patient', 'counterparty'));

ALTER TABLE invoices
    DROP CONSTRAINT IF EXISTS invoices_recipient_entity_type_chk,
    ADD CONSTRAINT invoices_recipient_entity_type_chk
        CHECK (
            recipient_entity_type IS NULL
            OR recipient_entity_type IN (
                'provider',
                'provider_doctor',
                'provider_staff',
                'lead',
                'interpreter',
                'insurance_provider',
                'patient',
                'custom'
            )
        );

ALTER TABLE invoices
    DROP CONSTRAINT IF EXISTS invoices_recipient_language_chk,
    ADD CONSTRAINT invoices_recipient_language_chk
        CHECK (
            recipient_language IS NULL
            OR recipient_language IN ('de', 'en', 'ru', 'uk')
        );

ALTER TABLE invoices
    DROP CONSTRAINT IF EXISTS invoices_scope_context_chk,
    ADD CONSTRAINT invoices_scope_context_chk
        CHECK (
            (invoice_scope = 'patient' AND patient_id IS NOT NULL)
            OR (
                invoice_scope = 'counterparty'
                AND patient_id IS NULL
                AND order_id IS NULL
                AND quote_id IS NULL
                AND payer_patient_relation_id IS NULL
                AND portal_visible = false
            )
        );

ALTER TABLE invoices
    DROP CONSTRAINT IF EXISTS invoices_payer_single_record_chk,
    ADD CONSTRAINT invoices_payer_single_record_chk
        CHECK (
            num_nonnulls(
                payer_patient_id,
                payer_patient_relation_id,
                recipient_provider_id,
                recipient_provider_doctor_id
            ) <= 1
        );

ALTER TABLE invoices
    DROP CONSTRAINT IF EXISTS invoices_counterparty_recipient_chk,
    ADD CONSTRAINT invoices_counterparty_recipient_chk
        CHECK (
            invoice_scope <> 'counterparty'
            OR num_nonnulls(
                payer_patient_id,
                recipient_provider_id,
                recipient_provider_doctor_id,
                NULLIF(btrim(payer_contact_name), '')
            ) >= 1
        );

ALTER TABLE invoices
    DROP CONSTRAINT IF EXISTS invoices_payer_patient_not_self_chk,
    ADD CONSTRAINT invoices_payer_patient_not_self_chk
        CHECK (payer_patient_id IS NULL OR payer_patient_id IS DISTINCT FROM patient_id);

CREATE INDEX IF NOT EXISTS idx_invoices_scope
    ON invoices(invoice_scope);

CREATE INDEX IF NOT EXISTS idx_invoices_recipient_provider
    ON invoices(recipient_provider_id)
    WHERE recipient_provider_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS idx_invoices_recipient_provider_doctor
    ON invoices(recipient_provider_doctor_id)
    WHERE recipient_provider_doctor_id IS NOT NULL;

CREATE UNIQUE INDEX IF NOT EXISTS uq_invoices_request_id
    ON invoices(request_id)
    WHERE request_id IS NOT NULL;

-- Replace the 9- and 10-argument functions with a 17-argument function whose
-- trailing arguments default to NULL so existing 9- and 10-argument callers
-- remain unambiguous and backward-compatible.
DROP FUNCTION IF EXISTS invoice_recipient_resolve(UUID, UUID, UUID, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT);
DROP FUNCTION IF EXISTS invoice_recipient_resolve(UUID, UUID, UUID, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT);

CREATE OR REPLACE FUNCTION invoice_recipient_resolve(
    p_patient_id UUID,
    p_payer_patient_id UUID,
    p_payer_relation_id UUID,
    p_contact_name TEXT,
    p_contact_email TEXT,
    p_street TEXT,
    p_zip TEXT,
    p_city TEXT,
    p_country TEXT,
    p_address_supplement TEXT DEFAULT NULL,
    p_recipient_provider_id UUID DEFAULT NULL,
    p_recipient_provider_doctor_id UUID DEFAULT NULL,
    p_recipient_entity_type TEXT DEFAULT NULL,
    p_recipient_entity_id UUID DEFAULT NULL,
    p_payer_vat_id TEXT DEFAULT NULL,
    p_payer_tax_number TEXT DEFAULT NULL,
    p_payer_buyer_reference TEXT DEFAULT NULL
)
RETURNS JSONB
LANGUAGE plpgsql
STABLE
AS $$
DECLARE
    contact_name TEXT := NULLIF(btrim(p_contact_name), '');
    contact_email TEXT := NULLIF(btrim(p_contact_email), '');
    explicit_address_supplement TEXT := NULLIF(btrim(p_address_supplement), '');
    explicit_street TEXT := NULLIF(btrim(p_street), '');
    explicit_zip TEXT := NULLIF(btrim(p_zip), '');
    explicit_city TEXT := NULLIF(btrim(p_city), '');
    explicit_country TEXT := NULLIF(btrim(p_country), '');
    explicit_vat_id TEXT := NULLIF(btrim(p_payer_vat_id), '');
    explicit_tax_number TEXT := NULLIF(btrim(p_payer_tax_number), '');
    buyer_reference TEXT := NULLIF(btrim(p_payer_buyer_reference), '');
    entity_type TEXT := NULLIF(btrim(p_recipient_entity_type), '');
    patient_name TEXT;
    patient_email TEXT;
    patient_address_supplement TEXT;
    patient_street TEXT;
    patient_zip TEXT;
    patient_city TEXT;
    patient_country TEXT;
    patient_residence TEXT;
    provider_name TEXT;
    provider_email TEXT;
    provider_address_supplement TEXT;
    provider_street TEXT;
    provider_zip TEXT;
    provider_city TEXT;
    provider_country TEXT;
    provider_tax_id TEXT;
    doctor_provider_id UUID;
    doctor_name TEXT;
    doctor_title TEXT;
    doctor_email TEXT;
    doctor_address_supplement TEXT;
    relation_found BOOLEAN := false;
    relation_name TEXT;
    relation_patient_id UUID;
    relation_email TEXT;
    relation_address_supplement TEXT;
    relation_street TEXT;
    relation_zip TEXT;
    relation_city TEXT;
    relation_country TEXT;
    person_id UUID;
    person_found BOOLEAN := false;
    person_name TEXT;
    person_email TEXT;
    person_address_supplement TEXT;
    person_street TEXT;
    person_zip TEXT;
    person_city TEXT;
    person_country TEXT;
    person_residence TEXT;
    recipient_kind TEXT;
    result_name TEXT;
    result_address_supplement TEXT;
    result_street TEXT;
    result_zip TEXT;
    result_city TEXT;
    result_country TEXT;
    result_residence TEXT;
    result_email TEXT;
    result_vat_id TEXT := explicit_vat_id;
    result_tax_number TEXT := explicit_tax_number;
    resolved_provider_id UUID := NULL;
    resolved_doctor_id UUID := NULL;
    resolved_entity_type TEXT := entity_type;
    resolved_entity_id UUID := p_recipient_entity_id;
    is_third_party BOOLEAN := (p_patient_id IS NOT NULL);
BEGIN
    IF p_patient_id IS NOT NULL THEN
        SELECT gmed_person_display_name(title, first_name, last_name),
               NULLIF(btrim(email), ''),
               NULLIF(btrim(address_supplement), ''),
               NULLIF(btrim(address_street), ''), NULLIF(btrim(address_zip), ''),
               NULLIF(btrim(address_city), ''), NULLIF(btrim(address_country), ''),
               NULLIF(btrim(residence_country), '')
          INTO patient_name, patient_email, patient_address_supplement, patient_street,
               patient_zip, patient_city, patient_country, patient_residence
          FROM patients
         WHERE id = p_patient_id;
    END IF;

    -- 1. Clinic / provider recipient.
    IF p_recipient_provider_id IS NOT NULL THEN
        SELECT COALESCE(NULLIF(btrim(legal_name), ''), NULLIF(btrim(name), '')),
               NULLIF(btrim(email), ''),
               NULLIF(btrim(address_supplement), ''),
               NULLIF(btrim(address_street), ''), NULLIF(btrim(address_zip), ''),
               NULLIF(btrim(address_city), ''), NULLIF(btrim(address_country), ''),
               NULLIF(btrim(tax_id), '')
          INTO provider_name, provider_email, provider_address_supplement, provider_street,
               provider_zip, provider_city, provider_country, provider_tax_id
          FROM providers
         WHERE id = p_recipient_provider_id;

        IF COALESCE(explicit_address_supplement, explicit_street, explicit_zip, explicit_city, explicit_country) IS NOT NULL THEN
            result_address_supplement := explicit_address_supplement;
            result_street := explicit_street;
            result_zip := explicit_zip;
            result_city := explicit_city;
            result_country := explicit_country;
        ELSE
            result_address_supplement := provider_address_supplement;
            result_street := provider_street;
            result_zip := provider_zip;
            result_city := provider_city;
            result_country := provider_country;
        END IF;

        IF result_vat_id IS NULL AND provider_tax_id IS NOT NULL
           AND provider_tax_id ~* '^[a-z]{2}[a-z0-9.\- ]{2,}$' THEN
            result_vat_id := provider_tax_id;
        ELSIF result_tax_number IS NULL AND provider_tax_id IS NOT NULL
              AND result_vat_id IS DISTINCT FROM provider_tax_id THEN
            result_tax_number := provider_tax_id;
        END IF;

        RETURN jsonb_build_object(
            'version', 2,
            'kind', 'provider',
            'is_payer', is_third_party,
            'name', COALESCE(contact_name, provider_name, ''),
            'address_supplement', result_address_supplement,
            'street', result_street,
            'zip', result_zip,
            'city', result_city,
            'country', result_country,
            'residence_country', NULL,
            'email', COALESCE(contact_email, provider_email),
            'payer_patient_id', NULL,
            'payer_patient_relation_id', NULL,
            'person_patient_id', NULL,
            'provider_id', p_recipient_provider_id,
            'provider_doctor_id', NULL,
            'entity_type', COALESCE(resolved_entity_type, 'provider'),
            'entity_id', COALESCE(resolved_entity_id, p_recipient_provider_id),
            'vat_id', result_vat_id,
            'tax_number', result_tax_number,
            'buyer_reference', buyer_reference
        );
    END IF;

    -- 2. Provider doctor recipient.
    IF p_recipient_provider_doctor_id IS NOT NULL THEN
        SELECT pd.provider_id,
               COALESCE(NULLIF(btrim(pd.display_name), ''), NULLIF(btrim(pd.name), '')),
               NULLIF(btrim(pd.title), ''),
               NULLIF(btrim(pd.email), ''),
               NULLIF(btrim(pd.address_supplement), ''),
               NULLIF(btrim(pr.email), ''),
               NULLIF(btrim(pr.address_supplement), ''),
               NULLIF(btrim(pr.address_street), ''), NULLIF(btrim(pr.address_zip), ''),
               NULLIF(btrim(pr.address_city), ''), NULLIF(btrim(pr.address_country), '')
          INTO doctor_provider_id, doctor_name, doctor_title, doctor_email, doctor_address_supplement,
               provider_email, provider_address_supplement, provider_street, provider_zip,
               provider_city, provider_country
          FROM provider_doctors pd
          LEFT JOIN providers pr ON pr.id = pd.provider_id
         WHERE pd.id = p_recipient_provider_doctor_id;

        IF doctor_title IS NOT NULL AND doctor_name IS NOT NULL
           AND lower(doctor_name) NOT LIKE lower(doctor_title) || '%' THEN
            doctor_name := doctor_title || ' ' || doctor_name;
        END IF;

        IF COALESCE(explicit_address_supplement, explicit_street, explicit_zip, explicit_city, explicit_country) IS NOT NULL THEN
            result_address_supplement := explicit_address_supplement;
            result_street := explicit_street;
            result_zip := explicit_zip;
            result_city := explicit_city;
            result_country := explicit_country;
        ELSE
            result_address_supplement := COALESCE(doctor_address_supplement, provider_address_supplement);
            result_street := provider_street;
            result_zip := provider_zip;
            result_city := provider_city;
            result_country := provider_country;
        END IF;

        RETURN jsonb_build_object(
            'version', 2,
            'kind', 'provider_doctor',
            'is_payer', is_third_party,
            'name', COALESCE(contact_name, doctor_name, ''),
            'address_supplement', result_address_supplement,
            'street', result_street,
            'zip', result_zip,
            'city', result_city,
            'country', result_country,
            'residence_country', NULL,
            'email', COALESCE(contact_email, doctor_email, provider_email),
            'payer_patient_id', NULL,
            'payer_patient_relation_id', NULL,
            'person_patient_id', NULL,
            'provider_id', doctor_provider_id,
            'provider_doctor_id', p_recipient_provider_doctor_id,
            'entity_type', COALESCE(resolved_entity_type, 'provider_doctor'),
            'entity_id', COALESCE(resolved_entity_id, p_recipient_provider_doctor_id),
            'vat_id', result_vat_id,
            'tax_number', result_tax_number,
            'buyer_reference', buyer_reference
        );
    END IF;

    -- 3. Default patient recipient (patient-scoped invoice without payer override).
    IF p_patient_id IS NOT NULL
       AND contact_name IS NULL
       AND p_payer_patient_id IS NULL
       AND p_payer_relation_id IS NULL THEN
        RETURN jsonb_build_object(
            'version', 2,
            'kind', 'patient',
            'is_payer', false,
            'name', COALESCE(patient_name, ''),
            'address_supplement', patient_address_supplement,
            'street', patient_street,
            'zip', patient_zip,
            'city', patient_city,
            'country', patient_country,
            'residence_country', patient_residence,
            'email', patient_email,
            'payer_patient_id', NULL,
            'payer_patient_relation_id', NULL,
            'person_patient_id', NULL,
            'provider_id', NULL,
            'provider_doctor_id', NULL,
            'entity_type', COALESCE(resolved_entity_type, 'patient'),
            'entity_id', COALESCE(resolved_entity_id, p_patient_id),
            'vat_id', result_vat_id,
            'tax_number', result_tax_number,
            'buyer_reference', buyer_reference
        );
    END IF;

    -- 4. Payer patient, patient relation, or free-text/CRM contact (for both
    --    patient-scoped invoices and standalone counterparty invoices).
    IF p_payer_relation_id IS NOT NULL THEN
        SELECT NULLIF(btrim(related_name), ''), related_patient_id,
               NULLIF(btrim(email), ''),
               NULLIF(btrim(address_supplement), ''),
               NULLIF(btrim(address_street), ''), NULLIF(btrim(address_zip), ''),
               NULLIF(btrim(address_city), ''), NULLIF(btrim(address_country), '')
          INTO relation_name, relation_patient_id, relation_email, relation_address_supplement,
               relation_street, relation_zip, relation_city, relation_country
          FROM patient_relations
         WHERE id = p_payer_relation_id;
        relation_found := FOUND;
    END IF;

    IF p_payer_patient_id IS NOT NULL THEN
        person_id := p_payer_patient_id;
        recipient_kind := 'payer_patient';
        resolved_entity_type := COALESCE(resolved_entity_type, 'patient');
        resolved_entity_id := COALESCE(resolved_entity_id, p_payer_patient_id);
    ELSIF relation_found THEN
        person_id := relation_patient_id;
        recipient_kind := 'relation';
    ELSE
        recipient_kind := 'contact';
        resolved_entity_type := COALESCE(resolved_entity_type, 'custom');
    END IF;

    IF person_id IS NOT NULL THEN
        SELECT gmed_person_display_name(title, first_name, last_name),
               NULLIF(btrim(email), ''),
               NULLIF(btrim(address_supplement), ''),
               NULLIF(btrim(address_street), ''), NULLIF(btrim(address_zip), ''),
               NULLIF(btrim(address_city), ''), NULLIF(btrim(address_country), ''),
               NULLIF(btrim(residence_country), '')
          INTO person_name, person_email, person_address_supplement, person_street,
               person_zip, person_city, person_country, person_residence
          FROM patients
         WHERE id = person_id;
        person_found := FOUND;
    END IF;

    IF COALESCE(explicit_address_supplement, explicit_street, explicit_zip, explicit_city, explicit_country) IS NOT NULL THEN
        result_address_supplement := explicit_address_supplement;
        result_street := explicit_street;
        result_zip := explicit_zip;
        result_city := explicit_city;
        result_country := explicit_country;
    ELSIF COALESCE(relation_address_supplement, relation_street, relation_zip, relation_city, relation_country) IS NOT NULL THEN
        result_address_supplement := relation_address_supplement;
        result_street := relation_street;
        result_zip := relation_zip;
        result_city := relation_city;
        result_country := relation_country;
    ELSIF person_found THEN
        result_address_supplement := person_address_supplement;
        result_street := person_street;
        result_zip := person_zip;
        result_city := person_city;
        result_country := person_country;
        result_residence := person_residence;
    END IF;

    result_name := COALESCE(contact_name, person_name, relation_name, patient_name, '');
    result_email := COALESCE(contact_email, relation_email, person_email);

    RETURN jsonb_build_object(
        'version', 2,
        'kind', recipient_kind,
        'is_payer', is_third_party,
        'name', result_name,
        'address_supplement', result_address_supplement,
        'street', result_street,
        'zip', result_zip,
        'city', result_city,
        'country', result_country,
        'residence_country', result_residence,
        'email', result_email,
        'payer_patient_id', p_payer_patient_id,
        'payer_patient_relation_id', CASE WHEN relation_found THEN p_payer_relation_id END,
        'person_patient_id', CASE WHEN person_found THEN person_id END,
        'provider_id', resolved_provider_id,
        'provider_doctor_id', resolved_doctor_id,
        'entity_type', resolved_entity_type,
        'entity_id', resolved_entity_id,
        'vat_id', result_vat_id,
        'tax_number', result_tax_number,
        'buyer_reference', buyer_reference
    );
END;
$$;

-- Who a recipient is, for comparing invoices (deducting advances, moving
-- credit balances, and reporting available credit on reminders).
CREATE OR REPLACE FUNCTION invoice_recipient_identity(p_recipient JSONB)
RETURNS TEXT
LANGUAGE sql
IMMUTABLE
AS $$
    SELECT CASE
        WHEN p_recipient IS NULL THEN NULL
        WHEN COALESCE(p_recipient ->> 'kind', 'patient') = 'patient' THEN 'patient'
        WHEN p_recipient ->> 'provider_doctor_id' IS NOT NULL
            THEN 'provider_doctor:' || (p_recipient ->> 'provider_doctor_id')
        WHEN p_recipient ->> 'provider_id' IS NOT NULL
            THEN 'provider:' || (p_recipient ->> 'provider_id')
        WHEN p_recipient ->> 'person_patient_id' IS NOT NULL
            THEN 'person:' || (p_recipient ->> 'person_patient_id')
        WHEN p_recipient ->> 'payer_patient_relation_id' IS NOT NULL
            THEN 'relation:' || (p_recipient ->> 'payer_patient_relation_id')
        WHEN NULLIF(btrim(COALESCE(p_recipient ->> 'entity_type', '')), '') IS NOT NULL
             AND NULLIF(btrim(COALESCE(p_recipient ->> 'entity_id', '')), '') IS NOT NULL
            THEN 'entity:' || (p_recipient ->> 'entity_type') || ':' || (p_recipient ->> 'entity_id')
        WHEN NULLIF(btrim(COALESCE(p_recipient ->> 'name', '')), '') IS NOT NULL
            THEN 'name:' || lower(regexp_replace(btrim(p_recipient ->> 'name'), '\s+', ' ', 'g'))
        ELSE NULL
    END
$$;

-- Freeze all recipient and B2B fields once an invoice is released (GoBD / § 14 UStG),
-- and capture the recipient snapshot on release when not explicitly provided.
CREATE OR REPLACE FUNCTION invoices_release_recipient_snapshot()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    IF TG_OP = 'UPDATE' AND OLD.released_at IS NOT NULL THEN
        IF NEW.invoice_scope IS DISTINCT FROM OLD.invoice_scope
           OR NEW.payer_patient_relation_id IS DISTINCT FROM OLD.payer_patient_relation_id
           OR NEW.payer_patient_id IS DISTINCT FROM OLD.payer_patient_id
           OR NEW.recipient_provider_id IS DISTINCT FROM OLD.recipient_provider_id
           OR NEW.recipient_provider_doctor_id IS DISTINCT FROM OLD.recipient_provider_doctor_id
           OR NEW.recipient_entity_type IS DISTINCT FROM OLD.recipient_entity_type
           OR NEW.recipient_entity_id IS DISTINCT FROM OLD.recipient_entity_id
           OR NEW.payer_contact_name IS DISTINCT FROM OLD.payer_contact_name
           OR NEW.payer_contact_email IS DISTINCT FROM OLD.payer_contact_email
           OR NEW.payer_address_supplement IS DISTINCT FROM OLD.payer_address_supplement
           OR NEW.payer_address_street IS DISTINCT FROM OLD.payer_address_street
           OR NEW.payer_address_zip IS DISTINCT FROM OLD.payer_address_zip
           OR NEW.payer_address_city IS DISTINCT FROM OLD.payer_address_city
           OR NEW.payer_address_country IS DISTINCT FROM OLD.payer_address_country
           OR NEW.payer_vat_id IS DISTINCT FROM OLD.payer_vat_id
           OR NEW.payer_tax_number IS DISTINCT FROM OLD.payer_tax_number
           OR NEW.payer_buyer_reference IS DISTINCT FROM OLD.payer_buyer_reference
           OR NEW.recipient_language IS DISTINCT FROM OLD.recipient_language
           OR NEW.patient_id IS DISTINCT FROM OLD.patient_id
           OR NEW.payer_role IS DISTINCT FROM OLD.payer_role
           OR (OLD.recipient_snapshot IS NOT NULL
               AND NEW.recipient_snapshot IS DISTINCT FROM OLD.recipient_snapshot)
        THEN
            RAISE EXCEPTION 'The recipient of a released invoice cannot change'
                USING ERRCODE = 'P0001', CONSTRAINT = 'invoice_recipient_frozen';
        END IF;
    END IF;

    IF NEW.released_at IS NOT NULL AND NEW.recipient_snapshot IS NULL THEN
        NEW.recipient_snapshot := invoice_recipient_resolve(
            NEW.patient_id, NEW.payer_patient_id, NEW.payer_patient_relation_id,
            NEW.payer_contact_name, NEW.payer_contact_email,
            NEW.payer_address_street, NEW.payer_address_zip,
            NEW.payer_address_city, NEW.payer_address_country,
            NEW.payer_address_supplement,
            NEW.recipient_provider_id, NEW.recipient_provider_doctor_id,
            NEW.recipient_entity_type, NEW.recipient_entity_id,
            NEW.payer_vat_id, NEW.payer_tax_number, NEW.payer_buyer_reference
        ) || jsonb_build_object('captured', 'release', 'captured_at', now());
    END IF;

    RETURN NEW;
END;
$$;

-- Enforce patient vs. counterparty invoice context invariants.
CREATE OR REPLACE FUNCTION validate_patient_invoice_context()
RETURNS trigger
LANGUAGE plpgsql
AS $$
DECLARE
    linked_patient_id UUID;
    linked_currency TEXT;
    linked_quote_order_id UUID;
BEGIN
    IF NEW.invoice_scope = 'counterparty' THEN
        IF NEW.patient_id IS NOT NULL THEN
            RAISE EXCEPTION 'counterparty invoice cannot reference a patient_id';
        END IF;
        IF NEW.order_id IS NOT NULL THEN
            RAISE EXCEPTION 'counterparty invoice cannot reference an order';
        END IF;
        IF NEW.quote_id IS NOT NULL THEN
            RAISE EXCEPTION 'counterparty invoice cannot reference a quote';
        END IF;
        IF NEW.payer_patient_relation_id IS NOT NULL THEN
            RAISE EXCEPTION 'counterparty invoice cannot reference a patient relation';
        END IF;
        IF NEW.portal_visible THEN
            RAISE EXCEPTION 'counterparty invoice cannot be visible in the patient portal';
        END IF;
        IF NEW.invoice_type = 'advance' THEN
            RAISE EXCEPTION 'counterparty invoice cannot be an advance invoice';
        END IF;
        NEW.currency := UPPER(BTRIM(NEW.currency));
        IF NEW.currency !~ '^[A-Z]{3}$' THEN
            RAISE EXCEPTION 'invoice currency must be a three-letter code';
        END IF;
        RETURN NEW;
    END IF;

    IF NEW.patient_id IS NULL THEN
        RAISE EXCEPTION 'patient invoice requires patient_id';
    END IF;

    IF NEW.order_id IS NULL THEN
        IF NEW.quote_id IS NOT NULL THEN
            RAISE EXCEPTION 'invoice without order cannot reference a quote';
        END IF;
        IF NEW.invoice_type = 'advance' THEN
            RAISE EXCEPTION 'invoice without order cannot be an advance invoice';
        END IF;
        NEW.currency := UPPER(BTRIM(NEW.currency));
        IF NEW.currency !~ '^[A-Z]{3}$' THEN
            RAISE EXCEPTION 'invoice currency must be a three-letter code';
        END IF;
        RETURN NEW;
    END IF;

    SELECT patient_id, UPPER(BTRIM(currency))
    INTO linked_patient_id, linked_currency
    FROM orders
    WHERE id = NEW.order_id
    FOR SHARE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'invoice order not found';
    END IF;
    IF NEW.patient_id IS DISTINCT FROM linked_patient_id THEN
        RAISE EXCEPTION 'invoice patient must match order patient';
    END IF;
    IF NEW.quote_id IS NOT NULL THEN
        SELECT order_id INTO linked_quote_order_id
        FROM quotes
        WHERE id = NEW.quote_id
        FOR SHARE;
        IF linked_quote_order_id IS DISTINCT FROM NEW.order_id THEN
            RAISE EXCEPTION 'invoice quote must belong to invoice order';
        END IF;
    END IF;
    NEW.currency := linked_currency;
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS validate_patient_invoice_context_trigger ON invoices;
CREATE TRIGGER validate_patient_invoice_context_trigger
    BEFORE INSERT OR UPDATE OF order_id, patient_id, quote_id, invoice_type, currency,
        invoice_scope, portal_visible, payer_patient_relation_id
    ON invoices
    FOR EACH ROW EXECUTE FUNCTION validate_patient_invoice_context();

-- Fix NULL comparison trap in credit transfer validation and enforce same
-- non-empty recipient identity when both invoices are counterparty invoices.
CREATE OR REPLACE FUNCTION validate_invoice_credit_transfer()
RETURNS trigger
LANGUAGE plpgsql
AS $$
DECLARE
    source_row invoices%ROWTYPE;
    target_row invoices%ROWTYPE;
    refund_leg invoice_refund_transactions%ROWTYPE;
    payment_leg invoice_payment_transactions%ROWTYPE;
    source_identity TEXT;
    target_identity TEXT;
BEGIN
    SELECT * INTO source_row FROM invoices WHERE id = NEW.source_invoice_id;
    SELECT * INTO target_row FROM invoices WHERE id = NEW.target_invoice_id;
    IF source_row.id IS NULL OR target_row.id IS NULL THEN
        RAISE EXCEPTION 'credit transfer invoices do not exist';
    END IF;
    IF source_row.patient_id IS DISTINCT FROM target_row.patient_id
        OR UPPER(source_row.currency) IS DISTINCT FROM UPPER(target_row.currency)
        OR UPPER(NEW.currency) IS DISTINCT FROM UPPER(source_row.currency)
    THEN
        RAISE EXCEPTION 'credit transfers stay within one patient and currency';
    END IF;
    IF source_row.patient_id IS NULL THEN
        source_identity := NULLIF(btrim(COALESCE(invoice_recipient_identity(source_row.recipient_snapshot), '')), '');
        target_identity := NULLIF(btrim(COALESCE(invoice_recipient_identity(target_row.recipient_snapshot), '')), '');
        IF source_identity IS NULL OR source_identity IS DISTINCT FROM target_identity THEN
            RAISE EXCEPTION 'credit transfers between counterparty invoices require the same recipient';
        END IF;
    END IF;
    IF target_row.status IN ('draft', 'cancelled') OR source_row.status IN ('draft', 'cancelled') THEN
        RAISE EXCEPTION 'credit transfers require released invoices';
    END IF;

    SELECT * INTO refund_leg
    FROM invoice_refund_transactions
    WHERE id = NEW.source_refund_transaction_id;
    SELECT * INTO payment_leg
    FROM invoice_payment_transactions
    WHERE id = NEW.target_payment_transaction_id;
    IF refund_leg.id IS NULL
        OR refund_leg.invoice_id <> NEW.source_invoice_id
        OR refund_leg.transaction_type <> 'refund'
        OR refund_leg.payment_method <> 'credit_transfer'
        OR refund_leg.amount_gross <> NEW.amount_gross
        OR payment_leg.id IS NULL
        OR payment_leg.invoice_id <> NEW.target_invoice_id
        OR payment_leg.transaction_type <> 'payment'
        OR payment_leg.payment_method <> 'credit_transfer'
        OR payment_leg.amount_gross <> NEW.amount_gross
    THEN
        RAISE EXCEPTION 'credit transfer legs must match the transfer';
    END IF;
    RETURN NEW;
END;
$$;

-- Fix NULL comparison trap when allocating an external invoice to a patient
-- invoice: both must belong to the same non-null patient.
CREATE OR REPLACE FUNCTION validate_external_patient_invoice_allocation()
RETURNS trigger
LANGUAGE plpgsql
AS $$
DECLARE
    external_patient_id UUID;
    external_currency TEXT;
    external_status TEXT;
    external_receivable NUMERIC(12, 2);
    invoice_patient_id UUID;
    invoice_currency TEXT;
    invoice_status TEXT;
    invoice_type TEXT;
    invoice_total NUMERIC(12, 2);
    external_allocated NUMERIC(12, 2);
    invoice_allocated NUMERIC(12, 2);
BEGIN
    IF TG_OP = 'INSERT' AND NEW.reversed_at IS NOT NULL THEN
        RAISE EXCEPTION 'allocation cannot be created as reversed';
    END IF;
    IF TG_OP = 'UPDATE' THEN
        IF OLD.external_invoice_id IS DISTINCT FROM NEW.external_invoice_id
            OR OLD.patient_invoice_id IS DISTINCT FROM NEW.patient_invoice_id
            OR OLD.amount_gross IS DISTINCT FROM NEW.amount_gross
            OR OLD.created_by IS DISTINCT FROM NEW.created_by
            OR OLD.created_at IS DISTINCT FROM NEW.created_at THEN
            RAISE EXCEPTION 'allocation financial fields are immutable';
        END IF;
        IF OLD.reversed_at IS NOT NULL AND (
            OLD.reversed_at IS DISTINCT FROM NEW.reversed_at
            OR OLD.reversed_by IS DISTINCT FROM NEW.reversed_by
            OR OLD.reversal_note IS DISTINCT FROM NEW.reversal_note
        ) THEN
            RAISE EXCEPTION 'reversed allocation is immutable';
        END IF;
    END IF;
    IF NEW.reversed_at IS NOT NULL THEN
        RETURN NEW;
    END IF;

    SELECT external.patient_id, UPPER(external.currency), external.status,
           external.patient_receivable_gross
    INTO external_patient_id, external_currency, external_status, external_receivable
    FROM external_invoices external
    WHERE external.id = NEW.external_invoice_id
    FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'external invoice not found';
    END IF;

    SELECT invoice.patient_id, UPPER(invoice.currency), invoice.status,
           invoice.invoice_type, invoice.total_gross - invoice.credited_amount
    INTO invoice_patient_id, invoice_currency, invoice_status, invoice_type, invoice_total
    FROM invoices invoice
    WHERE invoice.id = NEW.patient_invoice_id
    FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'patient invoice not found';
    END IF;

    IF external_patient_id IS NULL
       OR invoice_patient_id IS NULL
       OR external_patient_id IS DISTINCT FROM invoice_patient_id
       OR external_currency IS DISTINCT FROM invoice_currency THEN
        RAISE EXCEPTION 'external and patient invoices must share patient and currency';
    END IF;
    IF external_status = 'cancelled' OR external_receivable <= 0 THEN
        RAISE EXCEPTION 'external invoice has no allocatable patient receivable';
    END IF;
    IF invoice_status = 'cancelled' OR invoice_type = 'advance' THEN
        RAISE EXCEPTION 'patient invoice is not eligible for receivable allocation';
    END IF;

    SELECT COALESCE(SUM(allocation.amount_gross), 0)
    INTO external_allocated
    FROM external_invoice_patient_invoice_allocations allocation
    JOIN invoices linked_invoice ON linked_invoice.id = allocation.patient_invoice_id
    WHERE allocation.external_invoice_id = NEW.external_invoice_id
      AND allocation.id <> NEW.id
      AND allocation.reversed_at IS NULL
      AND linked_invoice.status <> 'cancelled';
    IF external_allocated + NEW.amount_gross > external_receivable THEN
        RAISE EXCEPTION 'allocation exceeds external patient receivable';
    END IF;

    SELECT COALESCE(SUM(allocation.amount_gross), 0)
    INTO invoice_allocated
    FROM external_invoice_patient_invoice_allocations allocation
    JOIN external_invoices linked_external ON linked_external.id = allocation.external_invoice_id
    WHERE allocation.patient_invoice_id = NEW.patient_invoice_id
      AND allocation.id <> NEW.id
      AND allocation.reversed_at IS NULL
      AND linked_external.status <> 'cancelled';
    IF invoice_allocated + NEW.amount_gross > invoice_total THEN
        RAISE EXCEPTION 'external allocation exceeds adjusted patient invoice total';
    END IF;
    RETURN NEW;
END;
$$;

COMMENT ON COLUMN invoices.invoice_scope IS
    'patient: patient-scoped invoice (patient_id NOT NULL); counterparty: outgoing invoice to a clinic/provider, doctor, or any counterparty/entity (patient_id IS NULL).';
COMMENT ON COLUMN invoices.payer_vat_id IS
    'Recipient VAT identification number (USt-IdNr., EN 16931 BT-48).';
COMMENT ON COLUMN invoices.payer_tax_number IS
    'Recipient tax number (Steuernummer).';
COMMENT ON COLUMN invoices.payer_buyer_reference IS
    'Buyer reference / Leitweg-ID / purchase order reference (EN 16931 BT-10).';
COMMENT ON COLUMN invoices.recipient_language IS
    'Explicit document language for counterparty invoices (de, en, ru, uk); defaults to de.';
