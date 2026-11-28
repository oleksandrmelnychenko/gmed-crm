# Онлайн-оплата рахунків через Mollie

Рішення власника від 28.11.2026. Дизайн:
[2026-11-28-mollie-payments-design.md](../superpowers/specs/2026-11-28-mollie-payments-design.md).

## Що бачать люди

- **Пацієнт**, «Мои счета»: кнопка «Оплатить онлайн» / «Online bezahlen» у рядку і в деталях
  рахунку. Вона з'являється, коли Mollie підключено, рахунок — борг самого пацієнта (не третьої
  особи, не другого з батьків) і є сума до оплати. Після оплати Mollie повертає пацієнта на
  `/invoices?invoice=…&mollie=…`, сторінка кілька разів перепитує статус і показує результат.
- **PDF рахунку** (випуск, `TRIGGER_RELEASE`): QR-код 25 мм і посилання `/pay/<токен>` під
  платіжними реквізитами, якщо в момент випуску Mollie підключено і є сума до оплати. Рахунки,
  чий PDF створено при першому завантаженні (старі), QR не мають.
- **`/pay/<токен>`** без входу: номер рахунку, сума до оплати, валюта, кнопка. Мова за браузером
  (de/en/ru/uk, інакше de).
- **CEO / IT-адмін**: `/admin/api-connections?tab=payments` — ключ `test_…` або `live_…`,
  перевірка (список способів оплати), відключення.

## Як працює

| Крок | Де |
| --- | --- |
| Ключ, шифрування, кеш клієнта | `crates/server/src/payments/mollie_connection.rs`, таблиця `mollie_provider_connection` |
| HTTP до Mollie (`/payments`, `/methods`) | `payments/mollie_client.rs` |
| Старт платежу, webhook, статус | `payments/mollie_payments.rs`, таблиця `mollie_payments` |
| Зарахування в рахунок | `routes/invoices/online_payment.rs` → `record_invoice_payment_tx` |
| Посилання для QR | `payments/pay_link.rs`, таблиця `invoice_pay_links` (лише SHA-256 токена) |

- Сума завжди серверна: `invoice_amount_to_pay`. Відкритий платіж на ту саму суму
  використовується повторно 30 хвилин.
- Webhook `POST /api/v1/public/mollie/webhook` отримує лише `id`; сервер сам читає платіж із
  Mollie своїм ключем. Невідомий id → 200 без змін. Помилка → 503, Mollie повторить.
- Оплата записується один раз: `mollie_payments.payment_transaction_id` унікальний, рядок
  блокується `FOR UPDATE`; `request_id` журналу = id рядка `mollie_payments`.
- `payment_method = 'mollie'`, `payment_reference = tr_…`, дата = `paidAt` за Europe/Berlin.
  Більше за відкриту суму → переплата, як у ручної оплати.
- Автор запису: пацієнт (кнопка в кабінеті) або автор рахунку (посилання без входу).
- Оплата скасованого рахунку не записується: аудит `mollie_payment_not_booked`, гроші розбирає
  бухгалтерія.
- Аудит: `mollie_connection_saved/checked/disconnected`, `mollie_payment_started`, звичайні
  записи оплати.

## Середовища

- `GMED_CONSOLE_URL` дає адресу повернення і webhook. Для `localhost`, `*.localhost`, `*.test`,
  `*.local` webhook не передається (Mollie туди не достукається); статус підтягує сторінка
  повернення.
- `GMED_MOLLIE_API_URL` — лише для тестів (підставний API).
- DEV — тільки `test_…` ключ.

## Не зроблено

Оплата частинами, оплата за посиланням платника, посилання в листах, повернення через Mollie,
облік комісій Mollie, звірка виплат Mollie.
