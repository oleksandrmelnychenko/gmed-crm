# Станція сканування `gmed-scan`

Консольна програма (Rust, Windows / macOS / Linux), яка сканує на мережевому сканері з eSCL (AirScan, «AirPrint scan»), наприклад **Epson DS-790WN**, складає сторінки в один PDF і кладе його в GMED у розділ **Документи → черга «на розбір»**.

Код: [`crates/scan-agent`](../../crates/scan-agent). Збірки під усі платформи: workflow [Scan Agent](../../.github/workflows/scan-agent.yml).

З версії 0.3.0 агент також працює як **локальний міст** для вебконсолі: кнопка «Сканировать» у вікні завантаження вхідних документів просить агента на цьому комп'ютері відсканувати, і PDF потрапляє в той самий список, що й перетягнуті файли (див. [Міст для кнопки «Сканировать»](#міст-для-кнопки-сканировать-gmed-scan-serve)).

## Що відбувається з документом

1. `gmed-scan scan` запускає скан через eSCL: `ScannerCapabilities` → `ScannerStatus` → `POST ScanJobs` → `NextDocument` до кінця сторінок. Сторінки приходять як JPEG і вкладаються в PDF без перекодування.
2. PDF завантажується через `POST /api/v1/documents/upload` з `manual_intake=true`. Це той самий шлях, що й пакетне drag-and-drop завантаження «на розбір» у вебінтерфейсі.
3. Сервер сам ставить тимчасовий початковий стан: `status = draft` («Черновик»), `ursprung = manual_intake`, без пацієнта/замовлення, `visibility = internal`, `is_medical = false`, категорія порожня.
4. Документ з'являється в черзі `GET /api/v1/documents/intake-queue`. Його бачать **CEO** і **Patient manager, який його завантажив** (див. [RBAC](../backlog/02_rbac-matrix_ua.md)). Під час перегляду співробітник обов'язково прив'язує пацієнта, тип і категорію. Після прив'язки доступ визначає звичайне правило «власні пацієнти», а до неї документ не видно в картці пацієнта.

У нотатки документа записується лише технічне походження (модель сканера, кількість сторінок, dpi, режим) і, за бажанням, текст з `--note`. Дані пацієнта туди не потрапляють.

## Вимоги

- **Роль у GMED: CEO або Patient manager.** Серверне правило `manual_intake` інших ролей не пускає. `gmed-scan whoami` попереджає про це, а `scan` перевіряє роль до того, як папір піде через сканер.
- Сканер і комп'ютер в одній мережі. У Web Config сканера має бути ввімкнено **Network → AirPrint Setup → Enable AirPrint** (вмикає Bonjour і сервіс сканування) та **Network Security → Protocol → Bonjour**.
- macOS 15+: при першому зверненні до сканера система може спитати дозвіл «Local Network» для Terminal, його треба дозволити. Якщо дозвіл відхилили, сканер не знаходиться й не відповідає; увімкнути: System Settings → Privacy & Security → Local Network → Terminal. Станція показує цю підказку, коли сканер недоступний.
- Windows: MSI сам додає правило брандмауера «GMED Scan - scanner discovery (Bonjour)» (UDP 5353, лише локальна підмережа), без нього Windows відкидає відповіді сканерів на пошук.
- Сканеру варто закріпити IP на роутері (DHCP reservation). Якщо адреса все ж зміниться, станція сама знайде той самий сканер через Bonjour за його ідентифікатором (UUID) і збереже нову адресу.
- Якщо в GMED увімкнено IP whitelist, IP станції має бути в списку, інакше логін буде відхилено.

## Встановлення

Інсталятори беруться з GitHub release `scan-agent-v<версія>` (стабільне посилання, разом із `SHA256SUMS.txt`) або з артефактів останнього успішного запуску workflow **Scan Agent** (зберігаються 90 днів):

| Платформа | Файл | Що ставить |
|---|---|---|
| Windows 10/11 x64 | `gmed-scan-<версія>-windows-x64.msi` | `C:\Program Files\GMED Scan\gmed-scan.exe` і `gmed-scan-bridge.exe` (запуск мосту без вікна), автозапуск мосту при вході (`HKLM\...\CurrentVersion\Run`, значення «GMED Scan Bridge»), запис у системний PATH, правило брандмауера для пошуку сканера, ярлики «GMED Scan» у меню Пуск і на робочому столі |
| macOS 11+ (Apple silicon та Intel) | `gmed-scan-<версія>-macos-universal.pkg` | `/Applications/GMED Scan.app` (усередині універсальний `gmed-scan`), посилання `/usr/local/bin/gmed-scan` на нього, LaunchAgent мосту `/Library/LaunchAgents/com.gmed.scan-bridge.plist` |
| Linux x86_64 | `gmed-scan-<версія>-linux-x86_64.tar.gz` | лише бінарник (міст запускати вручну або своїм systemd user unit) |

Кожен інсталятор CI перед публікацією справді встановлює на своєму раннері: MSI — встановлення, автозапуск і відповідь мосту, заміна перезбіркою тієї самої версії, видалення (файли, автозапуск, процеси мосту, PATH, правило брандмауера); PKG — встановлення, запуск станції з `station.command`, plist мосту, повторне встановлення. На всіх трьох платформах CI запускає `serve` і перевіряє CORS/Origin ([`check-bridge.sh`](../../crates/scan-agent/packaging/check-bridge.sh)).

Інсталятори поки **не підписані**, тому система попередить при першому запуску:

- Windows: SmartScreen «Windows protected your PC» → «More info» → «Run anyway». MSI ставиться для всіх користувачів і просить права адміністратора. Visual C++ Redistributable не потрібен (runtime зашитий у `gmed-scan.exe`). Новий MSI, зокрема перезбірка тієї самої версії, замінює встановлений; видалення через «Apps & features».
- macOS 15+: «Apple could not verify…» → System Settings → Privacy & Security → «Open Anyway» (на старіших версіях: правий клік по `.pkg` → Open). Новий `.pkg` просто встановлюється поверх. Видалення: `launchctl bootout gui/$(id -u)/com.gmed.scan-bridge; sudo rm -rf "/Applications/GMED Scan.app" /usr/local/bin/gmed-scan /Library/LaunchAgents/com.gmed.scan-bridge.plist && sudo pkgutil --forget com.gmedhealth.scan`.

Підпис (Apple Developer ID з нотаризацією, Windows Authenticode) прибере ці попередження. Для нього потрібні сертифікати організації.

Змінна репозиторію `GMED_SCAN_DEFAULT_SERVER` (Settings → Secrets and variables → Actions → Variables, зараз `https://console.gmed-health.com`) вшивається в збірку. Станція пропонує цю адресу при першому вході, і персоналу не треба її вводити; інша адреса вводиться замість неї.

## Станція (ярлик «GMED Scan»)

Ярлик (Windows) або застосунок у Launchpad (macOS) відкриває вікно терміналу з інтерактивною станцією. Те саме робить `gmed-scan` без аргументів. На macOS `GMED Scan.app` — нативний універсальний застосунок (без запиту на Rosetta), який відкриває Terminal зі станцією.

1. Якщо ще немає входу: адреса GMED (за замовчуванням вшита), e-mail, пароль, код з автентифікатора.
2. Якщо сканер ще не вибрано: пошук через Bonjour. Єдиний знайдений сканер зберігається сам, з кількох треба вибрати номер. Якщо нічого не знайдено, можна ввести IP сканера або натиснути Enter для нового пошуку.
3. Далі кожна клавіша запускає скан: `Enter` — з ADF, одна сторона; `d` — дуплекс; `f` — зі скла; `g` — колір/сірий; `s` — інший сканер; `l` — інший обліковий запис; `q` — вихід.
4. Перед кожним сканом станція перевіряє сесію і сканер, щоб папір не пройшов через сканер даремно. Якщо сканер не відповідає за збереженою адресою, станція шукає його в мережі за ідентифікатором. Якщо upload не вдався, скан лишається в `outbox`, і станція пропонує `u`, щоб відправити його пізніше. Файл, який GMED відхилив (формат, вміст), `u` переносить в `outbox/refused/` разом із причиною: такий документ треба відсканувати заново, а файл видалити.
5. Скан понад 25 МБ (ліміт GMED на документ) станція ділить на кілька PDF по сторінках і відправляє кожен окремим документом: `Scan_<дата>_part-1-of-3.pdf` тощо, у нотатках «part 1/3 (pages 1-20)». Під час розбору ці частини прив'язуються до того самого пацієнта.

## Командний рядок

```bash
gmed-scan login --server https://<адреса GMED>
gmed-scan scanners --save 1
gmed-scan scan --duplex
```

- `login`: e-mail і пароль, далі код з автентифікатора (TOTP) або очікування підтвердження адміністратором, якщо акаунт цього вимагає. Сесія зберігається й оновлюється сама. Refresh-токен діє 30 днів і згорає після 7 днів бездіяльності (налаштування `refresh_token_days` / `session_idle_days`).
- `scanners`: пошук через Bonjour (`_uscans._tcp`, `_uscan._tcp`); `--save N` запам'ятовує сканер разом з його ідентифікатором, тож `scan` знаходить його і після зміни IP. Без Bonjour адресу можна задати вручну: `--scanner 192.168.1.20` (тоді пошуку за ідентифікатором немає).
- `scan`: за замовчуванням ADF, одна сторона, колір, 300 dpi, A4, як в Epson Scan 2 на скріншоті клієнта. Опції: `--duplex`, `--source flatbed`, `--color gray`, `--dpi 200`, `--paper a5|letter|legal|max`, `--title "..."`, `--note "..."`, `--no-upload`, `--keep`.
- Після підтвердженого завантаження локальний PDF видаляється (`--keep` залишає). Якщо завантаження не вдалося, PDF лишається в `outbox` і програма друкує готову команду `gmed-scan upload "<шлях>"`.
- Ліміт GMED: 25 МБ на документ. Кольоровий A4 на 300 dpi займає приблизно 0,5–1,5 МБ на сторінку, тому товста пачка автоматично ділиться на кілька PDF до 25 МБ (див. станцію, п. 5); `--title` отримує суфікс ` (1/3)`. Щоб документів було менше, підійде `--color gray` або `--dpi 200`. `watch` і `upload` файли не ділять: файл понад 25 МБ відхиляється.

## Режим теки (`watch`)

Коли скан роблять іншим інструментом (Epson Scan 2, кнопка «Scan to Network Folder» на панелі сканера), `gmed-scan` стежить за текою і відправляє кожен готовий файл:

```bash
gmed-scan watch ~/Documents/GMED-Scans --after-upload delete
```

- Приймаються PDF, JPEG, PNG, TIFF. Файл відправляється, коли два опитування бачать той самий розмір і час зміни і він не змінювався `--settle` секунд (за замовчуванням 5), тож недописані файли не чіпаються.
- Успіх: файл переноситься в `gmed-uploaded/` (за замовчуванням) або видаляється (`--after-upload delete`). Для станції рекомендовано `delete`, щоб медичні скани не накопичувались на диску.
- Файл, який GMED відхилив (формат, розмір, вміст): переноситься в `gmed-failed/` разом з `<файл>.error.txt` з причиною.
- Мережа, закінчена сесія, роль: файл лишається на місці, повтор із наростаючою паузою до 5 хвилин.
- `--once` обробляє те, що є зараз, і завершується (зручно для планувальника).

Для Epson Scan 2 у полі «Ordner» варто вибрати окрему теку (наприклад `GMED-Scans`), а не загальну «Dokumente»: `watch` відправляє **всі** PDF/JPEG/PNG/TIFF у теці.

## Режим особових справ (`--personnel`)

Кадрові папери (табелі, розрахункові листки, договори, лікарняні) сканують у чергу особових справ, а не в загальну чергу документів:

```bash
gmed-scan --personnel station
gmed-scan --personnel scan --duplex
gmed-scan --personnel watch ~/Documents/GMED-Personal --after-upload delete
```

- Перемикач `--personnel` (або змінна `GMED_SCAN_PERSONNEL=true`, наприклад в окремому ярлику) діє для `station`, `scan`, `upload` і `watch`. Файли йдуть на `POST /api/v1/personnel/intake` з `source=scan`; назва, нотатки й сканер туди не передаються.
- Обліковий запис станції (CEO або Patient manager) може лише здати скан. Переглядати чергу, розподіляти скани по працівниках і категоріях може тільки CEO у розділі «Особові справи → Черга сканів». Там файл отримує архівну назву за правилами (`Stundenzettel_2026_05_Mustermann_Gabriele.pdf`), а час надходження скану зберігається як `received_at` для перевірки своєчасності.
- Для `watch` використовуйте окрему теку (`GMED-Personal`), щоб кадрові й медичні скани не змішувались.

## Міст для кнопки «Сканировать» (`gmed-scan serve`)

Браузер не може звернутися до сканера сам: сканер говорить plain HTTP у локальній мережі, консоль працює по HTTPS, а CORS сканер не знає. Тому агент на робочому комп'ютері слухає **лише `http://127.0.0.1:47913`** (ніколи не `0.0.0.0`) і сканує на прохання сторінки.

Як це виглядає для співробітника:

1. **Документи → «Загрузить входящие документы»**. Кнопка «Сканировать» / «Scannen» стоїть поруч із «Выбрать файлы». Коли міст відповідає і знає сканер, кнопка зелена; інакше контурна, але натиснути її можна, і тоді з'являється причина.
2. Натискання: сторінка питає `GET /v1/status`, потім `POST /v1/scan` (ADF, одна сторона, колір, 300 dpi, A4, як у станції). Поки сканер працює, на кнопці «Сканирование…».
3. PDF приходить на сторінку і стає в той самий список, що й перетягнуті файли (`scan-РРРРММДД-ГГХХСС.pdf`). Далі звичайне «Загрузить», з сесією самого співробітника і з тими самими правами (CEO, Patient manager).

Міст **не входить у GMED** і не бачить жодного токена: сторінка звертається до нього звичайним `fetch` без cookies і без `Authorization`. Скан не ділиться на частини до 25 МБ: файл понад 25 МБ список одразу позначає помилкою, тоді треба сканувати пачку частинами або в сірому.

Сканер: той, що збережений станцією або `gmed-scan scanners --save N`; якщо змінилась IP-адреса, міст знаходить його через Bonjour за UUID. Якщо нічого не збережено і в мережі рівно один сканер, міст бере його й зберігає. Якщо сканерів кілька, треба один раз вибрати: `gmed-scan scanners --save N`.

| Запит | Відповідь |
|---|---|
| `GET /v1/status` | `{version, scanner: {name, uuid, reachable} \| null, busy}`; відповідає одразу з кешу, сканер перевіряється у фоні (раз на хвилину і на запит, якщо дані старші за 15 с) |
| `GET /v1/scanners` | знайдені через Bonjour сканери (`uuid`, `name`, `model`, `urls`) |
| `POST /v1/scanner` `{uuid}` | зберегти вибір |
| `POST /v1/scan` `{source: "adf"\|"flatbed", duplex, color: "color"\|"grayscale"\|"bw", resolution}` | `application/pdf`, `Content-Disposition: attachment; filename="scan-….pdf"`; помилки JSON `{error, message}` |

Коди помилок: `busy` (409, вже йде скан), `adf_empty` (422, у лотку немає аркушів), `unsupported` (422, сканер не вміє, наприклад дуплекс або ч/б на склі), `no_scanner` / `scanner_not_chosen` (503), `scanner_unreachable` / `scan_failed` (502), `bad_request` (400), `forbidden_origin` / `forbidden_host` / `origin_required` (403).

### Автозапуск

- **Windows (MSI)**: `gmed-scan-bridge.exe` — маленька програма без вікна (GUI subsystem), яка запускає `gmed-scan.exe serve` з `CREATE_NO_WINDOW`, тож консольне вікно не з'являється. Запускається значенням «GMED Scan Bridge» у `HKLM\Software\Microsoft\Windows\CurrentVersion\Run` при вході кожного користувача, а також одразу після встановлення для того, хто встановлює. Сама робота (і пошук сканера через Bonjour) лишається в `gmed-scan.exe`, тому наявне правило брандмауера діє й для мосту; на loopback брандмауер не питає. Якщо `serve` завершився, лаунчер запускає його знову з паузою до 60 с; якщо порт зайнятий (міст уже працює), після 5 спроб лаунчер виходить. `serve` читає stdin від лаунчера і завершується разом із ним. Перед оновленням і видаленням MSI зупиняє всі `gmed-scan-bridge.exe` (`util:CloseApplication`), видалення прибирає і значення `Run`.
- **macOS (PKG)**: `postinstall` пише `/Library/LaunchAgents/com.gmed.scan-bridge.plist` (`RunAtLoad`, `KeepAlive`, лише сесія Aqua), який запускає `/Applications/GMED Scan.app/Contents/MacOS/gmed-scan serve` при кожному вході. Для користувача, що зараз за екраном, агент одразу (пере)завантажується: `launchctl bootout` старого, `launchctl bootstrap gui/<uid>` (запасний варіант `launchctl asuser … load -w`).
- **Linux**: без автозапуску; `gmed-scan serve` вручну або власним systemd user unit.

### Налаштування

- Порт: `--port` або `GMED_SCAN_BRIDGE_PORT` (за замовчуванням 47913). Сторінка завжди звертається до `http://127.0.0.1:47913` (`frontend/src/pages/documents/data/scan-bridge.ts`), а CSP консолі дозволяє саме цю адресу (`connect-src` у [`Caddyfile`](../../Caddyfile)), тож інший порт лише для тестів.
- Дозволені Origin: `https://console.gmed-health.com`, `https://console-dev.gmed-health.com`, збережена адреса GMED з `gmed-scan login` (і вшита `GMED_SCAN_DEFAULT_SERVER`), а для розробки `http(s)://localhost:<будь-який порт>`, `*.localhost` і `127.0.0.1`. Додаткові: `--allow-origin https://… ` (можна кілька) або `GMED_SCAN_BRIDGE_ORIGINS` через кому (на Windows — системна змінна середовища, лаунчер її передає).
- Лог: `bridge.log` у теці `gmed-scan` (`%APPDATA%\gmed-scan`, `~/Library/Application Support/gmed-scan`, `~/.config/gmed-scan`), понад 1 МБ при старті переходить у `bridge.log.1`. Лише метод, шлях, Origin, статус, кількість сторінок і байтів, без вмісту.

### Захист

Будь-яка відкрита в браузері сторінка може слати запити на loopback-порт, тому кожен запит перевіряється:

- `Host` має бути `127.0.0.1:<порт>` або `localhost:<порт>` (захист від DNS rebinding), інакше 403.
- `Origin`, якщо є, має точно збігатися з дозволеним (розбір URL, без префіксного порівняння: `https://console.gmed-health.com.evil.tld`, `…@evil.tld`, `null` відхиляються). Чужий Origin отримує 403 **без** CORS-заголовків.
- `POST` лише з дозволеним Origin і `Content-Type: application/json` (такий запит браузер шле тільки після CORS preflight). Без Origin (curl) відповідає лише `GET /v1/status`: браузер не шле Origin і для `<img src>`, тож пошук сканерів чи скан чужа сторінка так не запустить.
- Preflight `OPTIONS`: `Access-Control-Allow-Origin: <origin>`, `Vary: Origin`, `Access-Control-Allow-Methods: GET, POST, OPTIONS`, `Access-Control-Allow-Headers: Content-Type`, `Access-Control-Max-Age: 600`, а на `Access-Control-Request-Private-Network: true` (Chrome Private Network Access) — `Access-Control-Allow-Private-Network: true`. Відповіді відкривають `Content-Disposition` через `Access-Control-Expose-Headers`.
- Заголовки й тіло до 16 КБ, тайм-аути сокетів, до 16 одночасних з'єднань, один скан водночас (другий отримує 409 `busy`).

### Якщо не працює

- **«Сканер не подключен: запустите GMED Scan на этом компьютере»** — сторінка не дістала міст. Перевірка: `curl http://127.0.0.1:47913/v1/status`. Windows: у Диспетчері задач мають бути `gmed-scan-bridge.exe` і `gmed-scan.exe`; запустити вручну `"C:\Program Files\GMED Scan\gmed-scan-bridge.exe"` або вийти й увійти. macOS: `launchctl print gui/$(id -u)/com.gmed.scan-bridge`, перезапуск `launchctl kickstart -k gui/$(id -u)/com.gmed.scan-bridge`. Якщо порт зайнятий, у `bridge.log` буде «already in use» (код виходу 3). На Windows з кількома одночасними сесіями (RDP, швидке перемикання) порт спільний: міст працює лише для першого користувача.
- **Браузер**: Chrome/Edge при першому зверненні можуть спитати дозвіл на доступ до пристроїв у локальній мережі (Local Network Access) — треба дозволити; якщо відхилили: налаштування сайту консолі → «Local network access». У консолі браузера помилка CSP означає, що `connect-src` у Caddyfile не містить `http://127.0.0.1:47913`.
- **Safari не підтримується.** Він не пропускає запит сторінки HTTPS до `http://127.0.0.1`, тому міст його не отримує, навіть коли працює (перевірено 13.12.2026 на Mac клініки: `curl` до мосту відповідає, Chrome сканує, Safari ні). Це поведінка WebKit, а не помилка мосту: [WebKit bug 171934](https://bugs.webkit.org/show_bug.cgi?id=171934) відкритий з 2017 року. Сторінка в Safari показує «Safari блокирует связь с GMED Scan: откройте консоль в Chrome, Edge или Firefox». Консоль для сканування відкривати в Chrome, Edge або Firefox.
- У `bridge.log` `403` з `origin=…` — консоль відкрита під іншою адресою: додати її через `--allow-origin` / `GMED_SCAN_BRIDGE_ORIGINS`.
- **«Сканер не найден в сети»** — те саме, що для станції: Bonjour/AirPrint на сканері, та сама мережа, за потреби `gmed-scan scanners --save 1`. На macOS 15+ процес `gmed-scan`, запущений launchd, може потребувати дозволу Local Network (System Settings → Privacy & Security → Local Network); для непідписаної збірки це ще не перевірено.
- **«В лотке нет листов»** — покласти аркуші в ADF. **«Сканер занят»** — міст ще виконує попередній скан.

## Безпека

- Сесія лежить у теці користувача: `%APPDATA%\gmed-scan` (Windows), `~/Library/Application Support/gmed-scan` (macOS), `~/.config/gmed-scan` (Linux); інше місце задає `GMED_SCAN_HOME`. На Unix файл має права `0600`.
- GMED ротує refresh-токен і вважає повторне використання старого крадіжкою: відкликає **всі** сесії користувача. Тому всі оновлення токена йдуть під файловим локом із перечитуванням сесії, і кілька запущених `gmed-scan` (наприклад `watch` і `scan`) не конфліктують.
- До GMED тільки HTTPS (plain HTTP лише для loopback: `localhost`, `127.0.0.1`, `::1`, `*.localhost`).
- До сканера eSCL іде по HTTP або HTTPS із самопідписаним сертифікатом, який неможливо перевірити. `scanners --save` зберігає HTTPS-адресу (`_uscans`), якщо сканер її оголошує і вона відповідає: шифрування без автентифікації сканера. Якщо TLS сканера несумісний, зберігається HTTP-адреса з попередженням. Сканер має бути в довіреній мережі.
- Сесію станції видно в GMED у списку сесій користувача (User-Agent `gmed-scan/<версія>`), її можна відкликати. `gmed-scan logout` завершує її і з самої станції.

## Обмеження та що не перевірено

- Перевірено автотестами з імітацією eSCL-сканера та GMED API. 13.12.2026 версія 0.3.0 запущена на Mac клініки з фізичним EPSON DS-790WN: станція в Terminal сканує, міст відповідає (`/v1/status`: сканер `reachable`), кнопка «Сканировать» у Chrome сканує після дозволу на доступ до локальної мережі. Чи міст запустив LaunchAgent, чи його запустили вручну (`gmed-scan serve`), не з'ясовано. Перший запуск на новому місці: `gmed-scan scanners`, потім `gmed-scan scan --no-upload` і відкрити PDF.
- Міст перевірено автотестами (повний `POST /v1/scan` з імітацією сканера, 409, Origin/Host, preflight) і `curl` проти справжнього `serve`. Не перевірено: запуск мосту від LaunchAgent після входу і дозвіл Local Network для такого процесу на справжньому Mac (CI лише перевіряє plist), Edge і Firefox на `console.gmed-health.com`, MSI і міст на справжньому ПК з Windows. Safari не працює (див. [Якщо не працює](#якщо-не-працює)).
- Область скану задається розміром паперу (A4 за замовчуванням). Автовизначення розміру з Epson Scan 2 через eSCL не використовується, тому менші документи будуть з полями.
- Немає пропуску порожніх сторінок і скасування скану по Ctrl+C (завдання на сканері завершиться саме).
- Потрібен звичайний обліковий запис CEO або Patient manager. Окремий «пристроєвий» токен, обмежений лише чергою «на розбір», — можливе продовження.

## Розробка

```bash
cargo test -p gmed-scan --locked
cargo clippy -p gmed-scan --all-targets --locked -- -D warnings
bash crates/scan-agent/packaging/check-bridge.sh target/debug/gmed-scan 47999   # міст: CORS/Origin/Host
```

Crate входить у Cargo workspace, тому Linux clippy/тести йдуть і в CI-job `rust`. Windows/macOS-збірку, тести та встановлення інсталяторів перевіряє workflow Scan Agent. Серверну частину crate не змінює.

Пакування: [`packaging/windows/gmed-scan.wxs`](../../crates/scan-agent/packaging/windows/gmed-scan.wxs) (WiX 5 з `WixToolset.Firewall.wixext` і `WixToolset.Util.wixext`; лаунчер мосту — [`src/bridge_launcher.rs`](../../crates/scan-agent/src/bridge_launcher.rs)), [`packaging/macos/build-pkg.sh`](../../crates/scan-agent/packaging/macos/build-pkg.sh) з нативним лаунчером [`launcher.c`](../../crates/scan-agent/packaging/macos/launcher.c) і [`postinstall`](../../crates/scan-agent/packaging/macos/postinstall). Windows-бінарник збирається зі статичним CRT (`+crt-static`), CI перевіряє, що він не імпортує `VCRUNTIME140.dll`.

Випуск для клінік: підняти `version` у `crates/scan-agent/Cargo.toml`, злити в `main`, поставити тег `scan-agent-v<версія>` на цей коміт і запушити його. Workflow збере й перевірить інсталятори та опублікує GitHub release (не позначається як «Latest», тег продукту `v*` не зачіпається).
