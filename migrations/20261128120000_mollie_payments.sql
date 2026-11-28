-- Online payment of issued invoices through Mollie (owner 2026-11-28,
-- docs/superpowers/specs/2026-11-28-mollie-payments-design.md).
--
-- * mollie_provider_connection: the Mollie API key entered on the API
--   connections page, encrypted with the server key registry like
--   mail_provider_connection; never returned by an endpoint.
-- * mollie_payments: every Mollie payment GMED created for an invoice. The
--   webhook re-reads the payment from Mollie and books it once
--   (payment_transaction_id is unique).
-- * invoice_pay_links: the token behind the QR code on an issued invoice PDF;
--   only its SHA-256 is kept.

CREATE TABLE mollie_provider_connection (
    singleton BOOLEAN PRIMARY KEY DEFAULT true CHECK (singleton),
    revision UUID NOT NULL,
    enabled BOOLEAN NOT NULL,
    mode TEXT CHECK (mode IS NULL OR mode IN ('test', 'live')),
    ciphertext BYTEA,
    nonce BYTEA,
    key_id TEXT,
    updated_by UUID NOT NULL REFERENCES users(id),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (NOT enabled OR (mode IS NOT NULL AND ciphertext IS NOT NULL
        AND nonce IS NOT NULL AND key_id IS NOT NULL))
);

ALTER TABLE invoice_payment_transactions
    DROP CONSTRAINT IF EXISTS invoice_payment_transactions_payment_method_check;
ALTER TABLE invoice_payment_transactions
    ADD CONSTRAINT invoice_payment_transactions_payment_method_check CHECK (
        payment_method IN (
            'bank_transfer',
            'card',
            'cash',
            'direct_debit',
            'cheque',
            'other',
            'legacy_import',
            'credit_transfer',
            'mollie'
        )
    );

CREATE TABLE mollie_payments (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    invoice_id UUID NOT NULL REFERENCES invoices(id) ON DELETE RESTRICT,
    mollie_id TEXT NOT NULL UNIQUE,
    amount_gross NUMERIC(12, 2) NOT NULL CHECK (amount_gross > 0),
    currency TEXT NOT NULL,
    status TEXT NOT NULL,
    mode TEXT NOT NULL CHECK (mode IN ('test', 'live')),
    checkout_url TEXT,
    source TEXT NOT NULL CHECK (source IN ('portal', 'pay_link')),
    created_by UUID REFERENCES users(id) ON DELETE RESTRICT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    paid_at TIMESTAMPTZ,
    payment_transaction_id UUID UNIQUE
        REFERENCES invoice_payment_transactions(id) ON DELETE RESTRICT,
    -- Why a payment Mollie reports is not (yet) on the invoice, for billing:
    -- invoice_closed (cancelled meanwhile), currency_mismatch,
    -- test_on_production (a test payment never books on PROD), unverified
    -- (the saved key cannot read it any more; Mollie keeps retrying).
    booking_problem TEXT CHECK (booking_problem IS NULL OR booking_problem IN (
        'invoice_closed', 'currency_mismatch', 'test_on_production', 'unverified'))
);

CREATE INDEX idx_mollie_payments_invoice ON mollie_payments(invoice_id, created_at DESC);

CREATE TABLE invoice_pay_links (
    invoice_id UUID PRIMARY KEY REFERENCES invoices(id) ON DELETE RESTRICT,
    token_hash BYTEA NOT NULL UNIQUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
