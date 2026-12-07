-- Optional extra address line (Adresszusatz: e.g. boarding school name, clinic
-- & department name, c/o) printed right before the street line across all
-- patient, representative, payer, lead, provider, doctor, order, invoice and
-- PDF document flows.

ALTER TABLE patients
    ADD COLUMN IF NOT EXISTS address_supplement TEXT;

ALTER TABLE patient_relations
    ADD COLUMN IF NOT EXISTS address_supplement TEXT;

ALTER TABLE leads
    ADD COLUMN IF NOT EXISTS address_supplement TEXT;

ALTER TABLE visitor_intakes
    ADD COLUMN IF NOT EXISTS address_supplement TEXT;

ALTER TABLE providers
    ADD COLUMN IF NOT EXISTS address_supplement TEXT;

ALTER TABLE provider_doctors
    ADD COLUMN IF NOT EXISTS address_supplement TEXT;

ALTER TABLE orders
    ADD COLUMN IF NOT EXISTS payer_address_supplement TEXT;

ALTER TABLE invoices
    ADD COLUMN IF NOT EXISTS payer_address_supplement TEXT;

ALTER TABLE lead_representatives
    ADD COLUMN IF NOT EXISTS address_supplement TEXT;

ALTER TABLE lead_representatives
    DROP CONSTRAINT IF EXISTS lead_representatives_address_supplement_check;

ALTER TABLE lead_representatives
    ADD CONSTRAINT lead_representatives_address_supplement_check CHECK (
        address_supplement IS NULL OR char_length(address_supplement) <= 200
    );

ALTER TABLE lead_payer_declarations
    ADD COLUMN IF NOT EXISTS address_supplement TEXT;

ALTER TABLE lead_payer_declarations
    DROP CONSTRAINT IF EXISTS lead_payer_declarations_address_supplement_check,
    DROP CONSTRAINT IF EXISTS lead_payer_declarations_representative_identity_check;

ALTER TABLE lead_payer_declarations
    ADD CONSTRAINT lead_payer_declarations_address_supplement_check CHECK (
        address_supplement IS NULL OR char_length(address_supplement) <= 200
    ),
    ADD CONSTRAINT lead_payer_declarations_representative_identity_check CHECK (
        payer_kind <> 'representative'
        OR (first_name IS NULL AND last_name IS NULL AND date_of_birth IS NULL
            AND place_of_birth IS NULL AND address_supplement IS NULL AND street IS NULL
            AND zip IS NULL AND city IS NULL AND country IS NULL
            AND email IS NULL AND phone IS NULL
            AND cardinality(citizenships) = 0)
    );

ALTER TABLE lead_payer_statements
    ADD COLUMN IF NOT EXISTS address_supplement TEXT;

ALTER TABLE lead_payer_statements
    DROP CONSTRAINT IF EXISTS lead_payer_statements_address_supplement_check;

ALTER TABLE lead_payer_statements
    ADD CONSTRAINT lead_payer_statements_address_supplement_check CHECK (
        address_supplement IS NULL OR char_length(address_supplement) <= 200
    );

ALTER TABLE lead_invoice_recipients
    ADD COLUMN IF NOT EXISTS address_supplement TEXT;

ALTER TABLE lead_invoice_recipients
    DROP CONSTRAINT IF EXISTS lead_invoice_recipients_address_supplement_check;

ALTER TABLE lead_invoice_recipients
    ADD CONSTRAINT lead_invoice_recipients_address_supplement_check CHECK (
        address_supplement IS NULL OR char_length(address_supplement) <= 200
    );

-- Drop the 9-argument overload before recreating with a defaulted 10th
-- parameter so existing 9-argument callers remain unambiguous.
DROP FUNCTION IF EXISTS invoice_recipient_resolve(
    UUID, UUID, UUID, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT
);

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
    p_address_supplement TEXT DEFAULT NULL
)
RETURNS JSONB
LANGUAGE plpgsql
STABLE
AS $$
DECLARE
    contact_name TEXT := NULLIF(btrim(p_contact_name), '');
    patient_name TEXT;
    patient_email TEXT;
    patient_address_supplement TEXT;
    patient_street TEXT;
    patient_zip TEXT;
    patient_city TEXT;
    patient_country TEXT;
    patient_residence TEXT;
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
    result_address_supplement TEXT;
    result_street TEXT;
    result_zip TEXT;
    result_city TEXT;
    result_country TEXT;
    result_residence TEXT;
BEGIN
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

    IF contact_name IS NULL AND p_payer_patient_id IS NULL AND p_payer_relation_id IS NULL THEN
        RETURN jsonb_build_object(
            'version', 1,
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
            'person_patient_id', NULL
        );
    END IF;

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
    ELSIF relation_found THEN
        person_id := relation_patient_id;
        recipient_kind := 'relation';
    ELSE
        recipient_kind := 'contact';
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

    IF COALESCE(NULLIF(btrim(p_address_supplement), ''), NULLIF(btrim(p_street), ''),
                NULLIF(btrim(p_zip), ''), NULLIF(btrim(p_city), ''),
                NULLIF(btrim(p_country), '')) IS NOT NULL THEN
        result_address_supplement := NULLIF(btrim(p_address_supplement), '');
        result_street := NULLIF(btrim(p_street), '');
        result_zip := NULLIF(btrim(p_zip), '');
        result_city := NULLIF(btrim(p_city), '');
        result_country := NULLIF(btrim(p_country), '');
    ELSIF COALESCE(relation_address_supplement, relation_street, relation_zip,
                   relation_city, relation_country) IS NOT NULL THEN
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

    RETURN jsonb_build_object(
        'version', 1,
        'kind', recipient_kind,
        'is_payer', true,
        'name', COALESCE(contact_name, person_name, relation_name, patient_name, ''),
        'address_supplement', result_address_supplement,
        'street', result_street,
        'zip', result_zip,
        'city', result_city,
        'country', result_country,
        'residence_country', result_residence,
        'email', COALESCE(NULLIF(btrim(p_contact_email), ''), relation_email, person_email),
        'payer_patient_id', p_payer_patient_id,
        'payer_patient_relation_id', CASE WHEN relation_found THEN p_payer_relation_id END,
        'person_patient_id', CASE WHEN person_found THEN person_id END
    );
END;
$$;

CREATE OR REPLACE FUNCTION invoices_release_recipient_snapshot()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    IF TG_OP = 'UPDATE' AND OLD.released_at IS NOT NULL THEN
        IF NEW.payer_patient_relation_id IS DISTINCT FROM OLD.payer_patient_relation_id
           OR NEW.payer_patient_id IS DISTINCT FROM OLD.payer_patient_id
           OR NEW.payer_contact_name IS DISTINCT FROM OLD.payer_contact_name
           OR NEW.payer_contact_email IS DISTINCT FROM OLD.payer_contact_email
           OR NEW.payer_address_supplement IS DISTINCT FROM OLD.payer_address_supplement
           OR NEW.payer_address_street IS DISTINCT FROM OLD.payer_address_street
           OR NEW.payer_address_zip IS DISTINCT FROM OLD.payer_address_zip
           OR NEW.payer_address_city IS DISTINCT FROM OLD.payer_address_city
           OR NEW.payer_address_country IS DISTINCT FROM OLD.payer_address_country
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
            NEW.payer_address_supplement
        ) || jsonb_build_object('captured', 'release', 'captured_at', now());
    END IF;

    RETURN NEW;
END;
$$;

CREATE OR REPLACE FUNCTION orders_record_payer_terms_change()
RETURNS TRIGGER AS $$
BEGIN
    IF (OLD.payer_role, OLD.payer_patient_id, OLD.payer_patient_relation_id,
        OLD.payer_contact_name, OLD.payer_contact_email, OLD.payer_contact_phone,
        OLD.payer_address_supplement, OLD.payer_address_street, OLD.payer_address_zip,
        OLD.payer_address_city, OLD.payer_address_country, OLD.payer_contact_is_organisation)
       IS DISTINCT FROM
       (NEW.payer_role, NEW.payer_patient_id, NEW.payer_patient_relation_id,
        NEW.payer_contact_name, NEW.payer_contact_email, NEW.payer_contact_phone,
        NEW.payer_address_supplement, NEW.payer_address_street, NEW.payer_address_zip,
        NEW.payer_address_city, NEW.payer_address_country, NEW.payer_contact_is_organisation)
    THEN
        NEW.payer_terms_changed_at := clock_timestamp();
    END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

CREATE OR REPLACE FUNCTION repeat_order_document_context(target UUID) RETURNS JSONB AS $$
    SELECT jsonb_build_object('kind','repeat-order-v2','order_id',o.id,
        'date_from',o.date_from,'date_to',o.date_to,'contract_id',o.contract_id,
        'needs_description',o.needs_description,'currency',o.currency,
        'total_estimated',o.total_estimated,'prepayment_required',o.prepayment_required,
        'prepayment_amount',o.prepayment_amount,'prepayment_due_at',o.prepayment_due_at,
        'specialties',l.requested_specialties,
        'specialty_names',COALESCE((
            SELECT jsonb_agg(COALESCE(s.name_de, selected.value) ORDER BY selected.ordinality)
            FROM jsonb_array_elements_text(COALESCE(l.requested_specialties, '[]'::jsonb))
                WITH ORDINALITY AS selected(value, ordinality)
            LEFT JOIN medical_specializations s
                ON s.code = selected.value AND s.deleted_at IS NULL
        ), '[]'::jsonb),
        'contract_effective_date',l.wizard_state->'contract_effective_date',
        'cost_threshold',l.wizard_state->'cost_threshold',
        'patient',jsonb_build_object('id',p.id,'first_name',p.first_name,'last_name',p.last_name,
            'birth_date',p.birth_date,'address_supplement',p.address_supplement,
            'address_street',p.address_street,'address_city',p.address_city,
            'address_zip',p.address_zip,'address_country',p.address_country,
            'insurance_provider',p.insurance_provider,'insurance_number',p.insurance_number),
        'lead',jsonb_build_object('first_name',l.first_name,'last_name',l.last_name,'date_of_birth',l.date_of_birth,
            'address_supplement',l.address_supplement,'street_address',l.street_address,
            'city',l.city,'zip_code',l.zip_code,'country',l.country,
            'insurance_provider',l.insurance_provider,'insurance_number',l.insurance_number),
        'services',COALESCE((SELECT jsonb_agg(jsonb_build_object('id',s.id,'description',s.description,
            'quantity',s.quantity::text,'unit_price',s.unit_price_snapshot::text,'vat_rate',s.vat_rate_snapshot::text,
            'agency_service_id',s.agency_service_id,'unit_label',s.agency_service_unit_label_snapshot,
            'note',s.agency_service_description_snapshot,'description_items',s.agency_service_description_items_snapshot)
            || CASE WHEN s.is_cost_passthrough THEN jsonb_build_object('is_cost_passthrough',true) ELSE '{}'::jsonb END
            || CASE WHEN s.discount_percent > 0 THEN jsonb_build_object('discount_percent',s.discount_percent::text) ELSE '{}'::jsonb END
            || CASE WHEN s.tax_profile_id IS NOT NULL THEN jsonb_build_object('tax_profile_id',s.tax_profile_id) ELSE '{}'::jsonb END
            ORDER BY s.id) FROM order_leistungen s WHERE s.order_id=o.id AND s.status <> 'cancelled'),'[]'::jsonb))
    FROM orders o JOIN leads l ON l.id=o.source_lead_id
    JOIN patients p ON p.id=COALESCE(l.repeat_patient_id,l.prospect_patient_id)
    WHERE o.id=target AND p.lifecycle_status IN ('active','inactive')
$$ LANGUAGE sql STABLE;

CREATE OR REPLACE FUNCTION invalidate_repeat_party_signatures() RETURNS trigger AS $$
DECLARE fields TEXT[]; before_facts JSONB; after_facts JSONB;
BEGIN
    fields := CASE WHEN TG_TABLE_NAME='leads' THEN
        ARRAY['first_name','last_name','date_of_birth','address_supplement','street_address','city','zip_code','country',
            'insurance_provider','insurance_number','requested_specialties']
        ELSE ARRAY['first_name','last_name','birth_date','address_supplement','address_street','address_city','address_zip',
            'address_country','insurance_provider','insurance_number'] END;
    SELECT jsonb_object_agg(key,value) INTO before_facts FROM jsonb_each(to_jsonb(OLD)) WHERE key=ANY(fields);
    SELECT jsonb_object_agg(key,value) INTO after_facts FROM jsonb_each(to_jsonb(NEW)) WHERE key=ANY(fields);
    IF before_facts IS DISTINCT FROM after_facts OR
        (TG_TABLE_NAME='leads' AND
          (to_jsonb(OLD)->'wizard_state'->'contract_effective_date',to_jsonb(OLD)->'wizard_state'->'cost_threshold') IS DISTINCT FROM
          (to_jsonb(NEW)->'wizard_state'->'contract_effective_date',to_jsonb(NEW)->'wizard_state'->'cost_threshold')) THEN
        UPDATE orders o SET signed_patient=false,signed_agency=false,signed_at=NULL,
            signed_patient_at=NULL,signed_agency_at=NULL
        WHERE o.intake_state='draft'
          AND CASE WHEN TG_TABLE_NAME='leads' THEN o.source_lead_id=NEW.id ELSE o.patient_id=NEW.id END
          AND EXISTS(SELECT 1 FROM leads l WHERE l.id=o.source_lead_id AND l.repeat_patient_id IS NOT NULL);
    END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;
