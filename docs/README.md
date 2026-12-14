# Documentation Map

Ця папка містить фінальну узгоджену документацію для продукту медичного агентства. Оригінальні джерела клієнта (PDF, Excel) лежать тут саме поруч із канонічними перекладами в `requirements/` та `backlog/`.

Для роботи з продуктовими вимогами або розбіжностями між джерелами дивись ієрархію та таблицю відповідності у [`00_source-of-truth_ua.md`](./00_source-of-truth_ua.md). Для технічної зміни обирай документи відповідного розділу нижче.

## Скрипти синхронізації з Excel

У корені репозиторію (`scripts/`):

- `generate_product_backlog_from_excel.py` — оновлює `requirements/03_product-backlog_ua.md` з аркуша `User Stories`.
- `audit_excel_vs_backlog.py` — оновлює `testing/user-stories-excel-backlog-audit_ua.md` (перевірка 1:1).

## Структура

Документація організована у 3 практичні блоки:

1. `requirements/` - канонічні узгоджені вимоги до продукту.
2. `backlog/` - delivery-документи для планування реалізації.
3. `architecture/` - цільова архітектура рішення.
4. `testing/` - regression matrices, аудити трасованості Excel і current-state gap-аудити.

## Канонічні документи

### Requirements

- `00_source-of-truth_ua.md` - **ядро:** PDF + Excel як авторитет і мапа на UA-документи.
- `requirements/01_process-mapping_ua.md` - канонічний опис бізнес-процесу.
- `requirements/02_anamnese-flow_ua.md` - канонічні вимоги до анамнези і клінічного intake.
- `requirements/03_product-backlog_ua.md` - канонічний каталог функціонального scope.
- `requirements/04_non-functional-requirements_ua.md` - канонічні нефункціональні вимоги.

### Backlog

- `backlog/01_mvp-backlog_ua.md`
- `backlog/02_rbac-matrix_ua.md`
- `backlog/03_kpi-catalog_ua.md`
- `backlog/04_implementation-tasks_ua.md`

### Architecture

- `architecture/01_target-architecture_ua.md`
- `architecture/03_frontend-workspace-refactor-plan_ua.md` - канонічний tracker frontend-рефактора `app-shell -> record-workspace -> appointments split`
- `architecture/04_frontend-patients-workspace-refactor-plan_ua.md` - канонічний tracker наступного frontend-рефактора `record-workspace -> patients split`
- `architecture/05_frontend-dashboard-refactor-plan_ua.md` - канонічний tracker dashboard route/staff dashboard refactor і route-level perf split
- `architecture/06_frontend-feature-pages-refactor-plan_ua.md` - канонічний tracker наступної хвилі міграції root feature pages до патерну `appointments` / `patients`
- `architecture/appointment-first-planning-plan_ua.md` - чернетка плану спрощення: планування замовлення від прийому (відгук клієнта), етапи й питання власнику; макет етапу 3: `architecture/appointment-first-planning-mockup.html`.
- `architecture/invoice-line-comments_ua.md` - примітка до позиції рахунку: де вводиться, де друкується, коли фіксується.
- `architecture/aml-enhanced-due-diligence_ua.md` - формуляр § 15 GwG і докази походження коштів: де зберігаються файли, що перевіряє сервер, що друкується.
- `architecture/gwg-identification-sheet_ua.md` - Dokumentationsbogen natürliche Personen (GwG): звідки сервер бере дані ліда й платника, де кнопки, чого ще немає.
- `architecture/identity-document-recognition_ua.md` - розпізнавання документа особи зі скану (MRZ, ICAO 9303) всередині бекенду: що читається, маршрути, доступ, аудит, межі
- `architecture/gwg-staff-training_ua.md` - GwG-Unterweisung співробітників (§ 6 Abs. 2 GwG) у «SOP и обучение»: запис інструктажу й перевірки надійності, лист у фірмовому оформленні в особовій справі, підписаний скан, строк 12 місяців, права.
- `architecture/lead-patient-portal_ua.md` - кабінет ліда в порталі пацієнта: режими `lead`/`patient`, крок 1 і документи від пацієнта, згоди (ст. 9 і обробка заявки), доступ батьків неповнолітнього, вхід на e-mail
- `architecture/email-provider_ua.md` - вихідні листи через eusend (Resend-сумісний API): факти API, налаштування акаунта, DNS домену, змінні середовища, перехід зі старого провайдера, AVV, що лишається на сервері
- `architecture/mollie-payments_ua.md` - онлайн-оплата рахунків через Mollie: кнопка в кабінеті пацієнта, QR-код на рахунку, webhook і зарахування, ключ на сторінці API-підключень
- `architecture/company-finance-figures_ua.md` - одне визначення дебіторки пацієнтів (баланс компанії, дашборди CEO і Billing), заліки без руху грошей, залишки рахунків GMED (каса ≥ 0, банк у мінус лише з підтвердженням), випуск рахунку лише з Steuernummer/USt-IdNr. GMED, ПДВ транзитних позицій і податкових профілів
- `architecture/invoice-payer-model_ua.md` - рахунок платнику замість пацієнта: сторона договору (неповнолітні), платник, зафіксований отримувач рахунку (§ 14 UStG, GoBD), перевірки при випуску, список для перевірки юристом
- `architecture/lead-payer-declaration_ua.md` - «Кто платит»: декларація платника ліда (GwG), кілька громадянств (ISO), Kostenübernahmeerklärung як Schuldbeitritt, GMED підписує після клієнта й платника, список для перевірки юристом
- `architecture/sanctions-screening_ua.md` - санкційний скринінг ЄС (список FSF на нашому сервері, збіги, рішення CEO, FiSaLis вручну) і політика заблокованих країн; блокування кваліфікації, підпису агентства і роботи за замовленнями; юридичні застереження
- `architecture/video-calls_ua.md` - відеодзвінки між акаунтами GMED на власному LiveKit: хто кому може подзвонити, частини системи, життя дзвінка і звірка присутності, ліміти, дані й видалення, налаштування, локальна проба і що ще не перевірено на DEV
- `architecture/statuses/README_ua.md` - довідники моделей статусів (значення RU/DE, переходи, ролі, автоматичні переходи) для тестувальників

### Engineering

- `engineering/01_repo-hygiene_ua.md`
- `engineering/02_audit-migration-policy_ua.md`
- `engineering/03_lead-retention-policy_ua.md`
- `engineering/04_medication-ai-worker-runbook_ua.md`
- `engineering/05_scan-station_ua.md` - станція сканування: агент `gmed-scan` для мережевих сканерів
- `engineering/06_time-zone-policy_ua.md` - система працює лише за часом Europe/Berlin: сервер, база даних і фронтенд
- `personnel-files-plan-2026-09-30_ua.md` - план цифрових особових справ співробітників (Personalakte / Entgeltunterlagen) до 01.01.2027: незмінний архів, назви файлів, права, експорт для перевірки

### Testing

- `testing/user-stories-excel-backlog-audit_ua.md` - аудит 1:1 між Excel `User Stories` і `requirements/03_product-backlog_ua.md`
- `testing/customer-source-test-traceability_ua.md` - актуальна звірка трьох клієнтських source-файлів з automated proof і явними gaps
- `testing/full-docs-backlog-reconciliation_ua.md` - повна звірка `requirements/`, `backlog/`, `architecture/`, planning docs і current-state коду
- `testing/backlog-proof-matrix_ua.md` - канонічна матриця `MVP backlog -> Rust proof -> live browser proof`
- `testing/04_rbac-e2e-test-plan_ua.md` - current-state RBAC / browser verification plan і правила coverage
- `testing/source-workspace-regression-matrix.md` - regression coverage по workspace slices
- `testing/source-billing-regression-matrix.md` - regression coverage по billing slice
- `testing/source-documents-regression-matrix.md` - regression coverage по documents slice
- `testing/current-state-gap-audit_ua.md` - робочий зріз того, що вже є в коді, а що ще лишається gap відносно source scope
- `testing/worktree-stabilization-inventory_ua.md` - інвентаризація незведеного worktree перед фінальним stabilization pass
- `testing/ui-rbac-route-guard-plan_ua.md` - план доведення staff shell і route guards до single source of truth

### Історичний Release Status — 2026-06-05

Це зафіксований зріз, а не підтвердження стану поточного релізу. Для актуального стану перевіряйте код, результати CI та потрібне середовище.

Станом на `2026-06-05` current-state зріз підтверджений release gate pass:

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets --locked -- -D warnings`
- `cargo test --workspace --locked` (`581` tests)
- `frontend npm audit --audit-level=high --omit=dev` (`0` vulnerabilities)
- `frontend npm run test` (`398` tests)
- `frontend npm run release:check` (`lint` + production `build`)
- browser E2E suites remain the next explicit smoke pass when a release candidate is deployed

Детальний status і незакриті інтеграційні/engineering tails дивись у `testing/full-docs-backlog-reconciliation_ua.md` і `testing/current-state-gap-audit_ua.md`.
Для normalization / commit slicing / canonical test infra дивись `testing/worktree-stabilization-inventory_ua.md`.

Коротко по residual current-state на цьому зрізі:

- внутрішній core product уже практично закритий;
- реальний незакритий in-scope slice зараз переважно `AI / pseudonymization -> AI handoff`;
- решта великих незакритих пунктів це вже зовнішні інтеграції (`DATEV`, `E-Rechnung`, payment provider, `eIDAS/QES`) або engineering/stabilization tails.

## Як читати документацію

Якщо треба зафіксувати, **що є джерелом правди** і як PDF/Excel пов’язані з `.md`:

- почни з `00_source-of-truth_ua.md`

Якщо треба побачити **повну current-state звірку** між `docs/` і реальним кодом:

- почни з `testing/customer-source-test-traceability_ua.md`, якщо питання саме про три клієнтські source-файли
- почни з `testing/full-docs-backlog-reconciliation_ua.md`
- якщо треба побачити саме `backlog -> proof` по MVP epic-ах:
  `testing/backlog-proof-matrix_ua.md`

Якщо треба зрозуміти узгоджені вимоги до продукту:

- працюй з `requirements/`

Якщо треба планувати реалізацію:

- працюй з `backlog/`

Якщо треба проєктувати систему:

- працюй з `architecture/`

## Джерела (оригінали)

У каталозі `docs/`:

| Файл | Зміст |
|------|--------|
| `1 (Update 2) User Story Salesforce.xlsx` | Аркуші **User Stories** (~184 рядки), **RBAC Matrix**, **KPIs** |
| `Process Mapping (Kundenjourney allg.)(in Bearbeitung).pdf` | Процесна карта клієнтського шляху (1 стор., flowchart) |
| `Allgemeine Anamnese (in Bearbeitung).pdf` | Flow анамнезу / маски кейсу (1 стор.) |

Повна мапа «оригінал → похідний документ», правила при конфліктах і таблиця EPIC 1–24 — у `00_source-of-truth_ua.md`.
