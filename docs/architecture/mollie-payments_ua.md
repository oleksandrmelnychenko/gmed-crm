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

- Сума завжди серверна: `invoice_amount_to_pay` (включно з `pay_link_for_pdf` при випуску PDF,
  щоб проміжний рахунок із покриваючим авансом не отримував порожній QR). Перед створенням нового
  платежу сервер синкає останній незакритий платіж цього рахунку (по всіх каналах): `pending` /
  `authorized` блокують дубль (`409 mollie_payment_in_progress`), відкритий платіж на ту саму суму
  перевикористовується лише після підтвердження в Mollie та з запасом до `expiresAt` (або 15 хв без
  `expiresAt`).
- Webhook `POST /api/v1/public/mollie/webhook` отримує лише `id`; сервер сам читає платіж із
  Mollie своїм ключем. Невідомий id → 200 без змін. Помилка → 503, Mollie повторить. Окремі
  rate-limit бакети для `/public/pay/{token}` і `/public/mollie/webhook` + ліміт тіла 8 КБ.
- Оплата записується один раз в одній транзакції зі зміною `status = 'paid'`:
  `mollie_payments.payment_transaction_id` унікальний, рядок блокується `FOR UPDATE`; `request_id`
  журналу = id рядка `mollie_payments`. Редагування автоматичного платежу `mollie` заборонене
  (лише сторнування); для ручного обліку повернень із Mollie Dashboard доступний метод `mollie`.
- `payment_method = 'mollie'`, `payment_reference = tr_…`, дата = `paidAt` за Europe/Berlin.
  Більше за відкриту суму → переплата, як у ручної оплати.
- Статус `authorized` (наприклад Klarna / manual capture): сервер пробує виконати `POST /captures`;
  якщо платіж лишається `authorized`, позначається `authorized_capture_required`, пишеться аудит і
  сповіщення для CEO/Billing.
- Пост-оплатні webhook'и (chargeback або ручне повернення в Mollie): сервер перечитує платіж,
  фіксує `amount_charged_back` / `amount_refunded`, пише транзакційний аудит і сповіщає CEO/Billing;
  усі проблемні платежі (`mollie_issues`) показуються банером у деталях рахунку персоналу.
- Фоновий reconciler (`spawn_reconciler`, кожні 5 хв) досинкує незакриті платежі до 30 днів на
  випадок пропущеного webhook'а чи повільного SEPA-переказу.
- Ротація `MESSAGE_ENCRYPTION_KEYS` (`key_rotation.rs`) автоматично перешифровує збережений ключ
  `mollie_provider_connection`.
- Автор запису: пацієнт (кнопка в кабінеті) або автор рахунку (посилання без входу).
- Оплата скасованого рахунку не записується: транзакційний аудит `mollie_payment_not_booked`,
  сповіщення для CEO/Billing (`mollie_payment_attention`), банер у рахунку; пацієнту показується
  попередження замість хибного «Оплату отримано».
- Аудит: `mollie_connection_saved/checked/disconnected`, `mollie_payment_started`,
  `mollie_payment_not_booked`, `mollie_payment_chargeback`, `mollie_payment_refunded_externally`,
  звичайні записи оплати.

## Середовища

- `GMED_CONSOLE_URL` дає адресу повернення і webhook. Для `localhost`, `*.localhost`, `*.test`,
  `*.local` webhook не передається (Mollie туди не достукається); статус підтягує сторінка
  повернення (і портал, і `/pay/:token?done=1` роблять короткий поллінг).
- `GMED_MOLLIE_API_URL` — лише для тестів (підставний API).
- PROD — тільки `live_…` ключ; DEV / не-PROD — тільки `test_…` ключ (`mollie_live_key_on_non_production`).

## Не зроблено

Оплата частинами, оплата за посиланням платника, посилання в листах, повернення через Mollie,
облік комісій Mollie, звірка виплат Mollie.
