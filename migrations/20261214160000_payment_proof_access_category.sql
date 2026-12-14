-- One payment proof on PROD was left with the access category "medical" although it is not
-- medical (data check G04; the edit form let the pair apart until 2026-12-14). It takes the
-- category of its type. Any other environment has no such row.
WITH fixed AS (
    UPDATE documents
    SET access_category = 'financial', updated_at = now()
    WHERE id = 'aa21549d-40e0-42eb-bca2-3596bf67f85f'
      AND NOT is_medical
      AND access_category = 'medical'
      AND art = 'finance_payment_proof'
    RETURNING id
)
INSERT INTO audit_log (user_id, action, entity_type, entity_id, old_value, new_value, context)
SELECT NULL, 'repair_document_access_category', 'document', id,
       '{"access_category":"medical"}'::jsonb, '{"access_category":"financial"}'::jsonb,
       '{"source":"migration 20261214160000","check":"G04"}'::jsonb
FROM fixed;
