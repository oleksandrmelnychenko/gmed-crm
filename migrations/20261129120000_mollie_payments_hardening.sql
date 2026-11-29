-- Mollie payments hardening (2026-11-29):
-- * Allow manual refund entries with payment_method = 'mollie' (matching
--   invoice_payment_transactions).
-- * Track Mollie checkout expiry (expires_at), external refund/chargeback
--   totals reported by Mollie webhooks, and last_synced_at for reconciliation.
-- * Add booking_problem = 'authorized_capture_required' when an authorized
--   payment cannot be auto-captured and needs billing review.

ALTER TABLE invoice_refund_transactions
    DROP CONSTRAINT IF EXISTS invoice_refund_transactions_payment_method_check;
ALTER TABLE invoice_refund_transactions
    ADD CONSTRAINT invoice_refund_transactions_payment_method_check CHECK (
        payment_method IN (
            'bank_transfer',
            'card',
            'cash',
            'direct_debit',
            'cheque',
            'other',
            'credit_transfer',
            'mollie'
        )
    );

ALTER TABLE mollie_payments
    ADD COLUMN IF NOT EXISTS expires_at TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS amount_refunded NUMERIC(12, 2) NOT NULL DEFAULT 0
        CHECK (amount_refunded >= 0),
    ADD COLUMN IF NOT EXISTS amount_charged_back NUMERIC(12, 2) NOT NULL DEFAULT 0
        CHECK (amount_charged_back >= 0),
    ADD COLUMN IF NOT EXISTS last_synced_at TIMESTAMPTZ;

ALTER TABLE mollie_payments
    DROP CONSTRAINT IF EXISTS mollie_payments_booking_problem_check;
ALTER TABLE mollie_payments
    ADD CONSTRAINT mollie_payments_booking_problem_check CHECK (
        booking_problem IS NULL OR booking_problem IN (
            'invoice_closed',
            'currency_mismatch',
            'test_on_production',
            'unverified',
            'authorized_capture_required'
        )
    );

CREATE INDEX IF NOT EXISTS idx_mollie_payments_reconcile
    ON mollie_payments(updated_at ASC)
    WHERE payment_transaction_id IS NULL
      AND status IN ('open', 'pending', 'authorized', 'paid')
      AND (booking_problem IS NULL OR booking_problem IN ('unverified', 'authorized_capture_required'));
