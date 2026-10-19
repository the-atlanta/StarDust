# Аудит v2: фронтенд лаунчера Stardust (`launcher/src`)

Источник: `/home/nika/stardust-ref/launcher/src`, срез master @ d7cb658.
Каждый из 35 файлов прочитан целиком; каждый дефект — с `file:line`.
Дополняет `docs/audit-stardust.md` (который покрывал в основном Rust-бэкенд);
этот документ — про 12 770 строк TS/TSX/CSS.

Итого: TS/TSX — 8 347 строк (34 файла), `styles.css` — 4 423 строки.

---

## 1. Инвентарь файлов

### Точка входа и каркас

| Файл | Строк | Что это | Импортирует | Кто импортирует |
|---|---|---|---|---|
| `main.tsx` | 21 | Bootstrap: глушит contextmenu, монтирует `MotionProvider > SkinProvider > App` в `React.StrictMode` | App, motion, skin, styles.css | — |
| `App.tsx` | 396 | Корневой оркестратор: view-роутер (5 экранов), переходы, клавиатура (Cmd/Ctrl+W, Escape), автологин, цикл проверки обновлений, опрос `gameRunning`, владелец состояний `profile/progress/running/update` | api, preferences, platform, skin, useDelayedUnmount, 9 компонентов | main.tsx |
| `types.ts` | 335 | Все DTO фронта; ручное зеркало `crates/protocol` + структур команд | — | почти все |
| `api.ts` | 807 | Обёртка над Tauri-командами (48 экспортов) + dev-фолбэки на localStorage/delay для браузерного `vite dev` | types, `@tauri-apps/api/{core,window,event}` (ленивые dynamic import) | почти все компоненты |
| `preferences.ts` | 68 | localStorage-преференсы (`launcher.animations`, `launcher.onboarded`) + `data-motion` на `<html>` + watch `prefers-reduced-motion`; сайд-эффект при импорте (строка 68) | — | App, motion.tsx, SkinViewer3D |
| `motion.tsx` | 55 | React-контекст анимаций (дублирует preferences в React-стейт) | preferences | main, Settings, Onboarding, SkinViewer3D |
| `skin.tsx` | 72 | React-контекст скина: кеш с диска мгновенно → сервер догружает; `reload`, `save` | api, types | main, App, MainScreen, SkinModal |
| `platform.ts` | 10 | `isMac()` (navigator.platform/userAgent), `isModKey()` | — | App |
| `format.ts` | 14 | `formatBytes` | — | MainScreen, ModsSection |
| `useDelayedUnmount.ts` | 53 | Хук exit-анимаций: `[visible, shouldRender]`, delay 200 мс | — | App (UpdateModal), MainScreen (CustomizeModal) |

### Экраны

| Файл | Строк | Что это |
|---|---|---|
| `components/OnboardingScreen.tsx` | 113 | Выбор папки данных + режим «Красиво/Экономно» с мгновенным превью |
| `components/LoginScreen.tsx` | 528 | Вход/регистрация + 4 подсостояния (2FA-код, ожидание кнопки TG, сброс пароля) |
| `components/MainScreen.tsx` | 668 | Главный: шапка аккаунта, hero со скином, бан-баннер, новостной баннер, статистика, карточка сервера, кнопка «Играть» с прогрессом, модалка игроков онлайн + `PlayerAvatar` (canvas-головы) |
| `components/NewsScreen.tsx` | 89 | Лента новостей + свой мини-парсер Markdown (заголовки/списки/инлайн) |
| `components/SettingsScreen.tsx` | 1 260 | Настройки: 7 секций, автосохранение с дебаунсом, Java-менеджер, перенос папки данных, обновления, логи |

### Секции настроек и модалки

| Файл | Строк | Что это |
|---|---|---|
| `components/AccountSection.tsx` | 415 | Аккаунт: инфо-карта, смена ника/пароля, Telegram 2FA (привязка с опросом 3 с), удаление аккаунта |
| `components/AdminSettingsSection.tsx` | 73 | Админское: skipBuildCheck (через автосохранение), бета-канал (отдельная команда, оптимистично с откатом) |
| `components/ModsSection.tsx` | 634 | Сборка: рейл профилей (radiogroup), disclosure описания, поиск, группы модов, тумблеры, конфликты, оптимистичные переключения с мьютексом |
| `components/UpdateModal.tsx` | 264 | Модалка обновления: changelog (свой notes→HTML), прогресс с фазами, авто-установка |
| `components/CustomizeModal.tsx` | 90 | Модалка-вкладки «Скин»/«Ник» (host для SkinModal + NickCustomizer) |
| `components/SkinModal.tsx` | 306 | Смена скина: файл (PNG ≤256 КБ, 64×64/64×32) или импорт с лицензии; 3D-превью |
| `components/NickCustomizer.tsx` | 165 | Бейджи/градиенты с превью; костыль нормализации snake_case/camelCase |
| `components/LogViewerModal.tsx` | 322 | Просмотр логов: вкладки, автообновление 3 с, follow-end, перенос строк, поиск с навигацией, копирование |
| `components/ConfirmDialog.tsx` | 136 | Замена `window.confirm` (сломан в WKWebView macOS — всегда false): alertdialog + фокус-трап + Escape в capture-фазе |

### Инфра-компоненты

| Файл | Строк | Что это |
|---|---|---|
| `components/TitleBar.tsx` | 39 | Кастомная шапка Windows/Linux (drag, свернуть, закрыть) |
| `components/Aurora.tsx` | 106 | Статичный звёздный фон: 149 «звёзд» box-shadow'ами на 1×1 точках, детерминированный PRNG mulberry32 |
| `components/FaceAvatar.tsx` | 99 | Canvas 2D голова из скина (база [8,8,8,8] + шляпа [40,8,8,8]) + нарисованный плейсхолдер |
| `components/SkinViewer3D.tsx` | 409 | WebGL2 3D-скин (@daidr/minecraft-skin-renderer): idle-паузы, фокус/visible-гейты, очередь загрузок, contextlost/restored, fallback-плашка |
| `components/MinecraftNickname.tsx` | 39 | Ник с бейджем/градиентом: тень-«как в игре» дублированным текстом, `background-clip: text` для градиента |
| `components/McEmoji.tsx` | 41 | Эмодзи → SVG-глиф Mojangles из public/emoji, фолбэк — текст |
| `components/PasswordInput.tsx` | 43 | Пароль с кнопкой показать/скрыть (●/○) |
| `components/ErrorBoundary.tsx` | 79 | Классовый boundary: инлайн-стили, кнопка «Перезапустить» = `location.reload()` |

### Утилиты текста/скина

| Файл | Строк | Что это |
|---|---|---|
| `emoji.ts` | 216 | Индекс 186 MC-эмодзи (char → SVG-файл, tier native/extra/text); `findMcEmoji` |
| `standardEmojiMap.ts` | 163 | Маппинг ~150 стандартных эмодзи → ближайший MC-глиф |
| `minecraftText.ts` | 10 | `normalizeMinecraftText`: срезает U+FE0F и модификаторы тона кожи |
| `skinNormalize.ts` | 208 | Canvas-нормализация скина: opaque-регионы внутреннего слоя, legacy 64×32→64×64 (зеркальное копирование граней), notch-hack; Map-кеш по data-URL |
| `vite-env.d.ts` | 1 | Типы vite |
| `styles.css` | 4 423 | Вся стилистика: токены, компоненты, экраны, анимации, `data-motion`-гейты |

### Связность — где спагетти

1. **App.tsx — божественный компонент-оркестратор**: владеет `profile`, `progress`, `running`, `update`, `view` и прокидывает их + 6 колбэков в MainScreen, 5 в SettingsScreen. MainScreen при этом мутирует родительские `progress/running` через пропсы (`onProgressChange`/`onRunningChange`) — состояние запуска живёт в App, а пишется из внука.
2. **MainScreen обходит api.ts**: `invoke("ping_minecraft_server")` напрямую с инлайн-типом результата (`MainScreen.tsx:145-154`), и слушает `onFocusChanged` Tauri-окна напрямую (`MainScreen.tsx:116-132`).
3. **SettingsScreen ↔ App через глобальное DOM-событие**: ручная проверка обновлений — `window.dispatchEvent(new CustomEvent("launcher://check-update"))` (`SettingsScreen.tsx:337`), слушатель в `App.tsx:255`. Имя события оформлено как Tauri-канал, но это чисто браузерный CustomEvent — третий класс «событий» рядом с Tauri-событиями и пропсами.
4. **Типы продублированы вручную**: `types.ts` зеркалит serde-структуры; рассинхрон уже пойман — `NickCustomizer.tsx:14-28` таскает `RawCustomization` с `available_badges` и нормализатором на случай snake_case. Результат `ping_minecraft_server` вообще типизирован только инлайн-кастом в MainScreen.
5. **Дубли форматирования**: `formatSpeed`/`formatEta` — в `SettingsScreen.tsx:52-64` и заново в `UpdateModal.tsx:18-29`; свой `formatEta` ещё и в `MainScreen.tsx:639-645` (третий, с другим выводом: без «~»). `formatBytes` вынесен в format.ts, но ETA/скорость — нет.

---

## 2. Карта состояний UI

### 2.1 Верхний уровень (App.tsx)

`View = onboarding | login | main | news | settings` — без роутера, условный рендер.
Переходы: exit/enter-пара экранов смонтирована одновременно 380 мс (`App.tsx:97-107`), направление из `VIEW_ORDER`, горизонтальный слайд только между main/news/settings (`App.tsx:90`). Гейт `navigatingRef` против повторного клика во время перехода. При `animationsEnabled()=false` — мгновенное переключение (`App.tsx:77-84`).

Стартовая последовательность (`App.tsx:190-209`): спиннер до `ready`; `getDataDirectoryInfo` → если `!isOnboarded() || selectionRequired` → onboarding; иначе `currentProfile()` → профиль → main + `reloadSkin()`; иначе остаётся login. Любая ошибка — `.catch(() => undefined)`: **при падении getDataDirectoryInfo пользователь получает экран логина молча**.

Клавиатура (`App.tsx:153-188`): Cmd/Ctrl+W (`e.code==="KeyW"` — раскладко-независимо) → `closeWindow`, но не во время игры; Escape: пропуск если `hasOpenOverlay()` (DOM-запрос `.modal-overlay, .update-overlay, [aria-modal="true"]` — `App.tsx:25-31`), в news → на main, в settings — игнор (обрабатывает SettingsScreen), на macOS — игнор, иначе closeWindow если не `running && !progress`.

### 2.2 Онбординг (OnboardingScreen)

Линейный: папка данных (нативный диалог, «рекомендуемая» ссылка) + выбор Красиво/Экономно (мгновенный `setAnimations` — превью) → «Продолжить» = `relocateDataDirectory(dataPath)` **всегда, даже если путь не менялся** → `setOnboarded()` + navigate("login"). Ошибка переноса — alert, кнопка снова доступна. Повторный клик заблокирован `selecting`. Edge: отмены нет (нельзя пропустить); если `selectionRequired` из-за невыбранной папки — единственный путь вперёд.

### 2.3 Логин (LoginScreen) — 5 подсостояний

Дискриминант — какой из стейтов не null (проверяются по очереди в рендере):

1. **Форма** (default): табы Вход/Регистрация. Вход: `login(user, pass)` → ok → `onAuthenticated`; `twoFactorRequired` + `buttonApproval` → (2); без buttonApproval → (3). Регистрация: клиентская проверка «Пароли не совпадают», `register` → сразу сессия. «Войти без пароля» → `passwordlessLogin` → (2) с kind=passwordless. «Забыли пароль?» → `passwordResetStart` → (4). Валидации ник/пароль только в dev-фолбэках api.ts и на сервере — **в Tauri-режиме пустая форма уходит на сервер как есть**.
2. **Ожидание кнопки TG** (`approval`): поллер 2 с (`LoginScreen.tsx:218-277`), защита от in-flight дубля, до 5 подряд сетевых ошибок — потом ошибка и выход из состояния. `approved+profile` → authenticated; `denied` → «Запрос отклонён в Telegram»; `expired` → «Срок подтверждения истёк». Параллельно показана форма ввода кода (ручной путь через `login2fa`). «Отмена» чистит. Edge: при `approved` без `profile` — **ничего не происходит** (poll молча продолжает до expired, `LoginScreen.tsx:253-258`).
3. **Ввод кода 2FA** (`twoFactor`): код → `login2fa` → authenticated. «Назад».
4. **Сброс: новый пароль** (`resetChallenge`): код + 2× новый пароль → `passwordResetConfirm` → возврат в форму входа с сохранённым ником, пароль очищен. **Кнопочный approve сброса (`passwordResetStatus`) из UI не опрашивается вовсе** — работает только путь с кодом, хотя бэкенд и api.ts его поддерживают (см. §5).
5. busy-затемнение всех инпутов/кнопок на время запроса; `switchMode` чистит всё transient-состояние.

Edge: переключение таба Вход↔Регистрация во время busy не заблокировано (просто сбросит состояния). Submit при пустых полях — на откуп серверу (см. §4).

### 2.4 Главный экран (MainScreen)

Подсостояния: скин (3D/FaceAvatar по `settings.show3dModel`), бан-баннер (из `accountInfo`, опрос 60 с), новостной баннер + unread-точка (`newsSeenAt` профиля ИЛИ localStorage `launcher.news.seen`), статистика (скелетон до загрузки), карточка сервера (null → «проверяем…», online → пинг цветной + игроки + кнопка «Список», offline), модалка «Игроки онлайн» (аватарки canvas, модульный кеш + дедуп in-flight), `CustomizeModal`.

**Флоу «Играть»** (`MainScreen.tsx:181-202` + App):
- Гард: `playLockRef || busy || ban`. При бане — ошибка в прогресс-слой.
- `playLockRef=true` → optimistic `{phase:"checking", label:"Готовим игру…"}` → `await playGame()` — **команда резолвится после спавна игры** → `running=true`, `{phase:"running"}`.
- Ошибка → `playLockRef=false`, `{phase:"error", label: message}` → кнопка становится «Повторить запуск», появляется блок «Запуск не завершился → Открыть логи».
- Прогресс приходит событием `launcher://progress` в App; фаза error там же сбрасывает `running` (`App.tsx:112-117`).
- Выход игры: опрос `gameRunning` каждые 1.5 с в App (`App.tsx:130-141`) → `running=false`, прогресс очищается **только если фаза ≠ error** (чтобы crash-лейбл пережил выход).
- Повторный клик: `playLockRef` + `busy` (busy = running || фазы checking/downloading/extracting/launching — дважды, в App:67-70 и MainScreen:182).
- Краш после выхода: Rust пишет error-фазу в канал → переживает сброс (выше).
- Edge: **если окно закрыли во время игры** — при рестарте `gameRunning()=true` на старте App → сразу running («Игра запущена»), `App.tsx:121-128`.
- Edge: ошибка из `playGame` до спавна оставляет `playLockRef=false`, но событие error из Rust придёт асинхронно и перезапишет optimistic-ошибку — обе ветки покрыты.

**Новости**: клик по баннеру → пишет `launcher.news.seen` в localStorage + `markNewsSeen` (сервер) + `onProfileChange` + navigate. Unread-логика в двух эффектах (MainScreen.tsx:76-88) — дублированная проверка при mount и при смене `newsSeenAt`.

### 2.5 Настройки (SettingsScreen)

7 секций: game / interface / account / mods / admin (только isAdmin) / logs / about. Навигация внутренняя (`section` стейт), `initialSection` от App.

- **Автосохранение**: `isDirty` по 8 полям (строки 234-245), дебаунс 450 мс → `saveSettings`. Индикатор в шапке (только секций game/interface/admin): «Сохраняем…/Ожидает сохранения/Сохранено/Не сохранено». **isDirty не сравнивает `betaUpdates`** (пишется отдельной командой — корректно) и **не сравнивает proxyType→? — сравнивает**; но при ошибке сохранения `initialSettings` не обновляется → dirty живёт вечно, таймер **не перезапускается** (один выстрел на изменение) → повторной попытки нет, только бейдж «Не сохранено».
- **Уход с несохранённым/идущими процессами**: кнопка «← Назад» и Escape (`SettingsScreen.tsx:266-317`, дублированная логика дважды — ручка и хоткей) → ConfirmDialog с разным текстом для javaDownloading / updateStatus=installing / relocating / dirty. Процессы при этом **продолжаются в фоне**, индикатор теряется (честно написано в тексте подтверждения).
- **Java**: список установок (быстрый поиск при входе в секцию), «Обновить список», «Глубокий поиск» (с подтверждением), 7 провайдеров radiogroup, custom-путь текстом, скачивание 4 вендоров с каналом `launcher://java-progress`. После скачивания провайдер переключается автоматически и список обновляется.
- **Перенос данных**: choose → confirm («папка должна быть пустой, не закрывайте») → `relocateDataDirectory` с каналом `launcher://data-directory-progress` (подписка на время операции). «Вернуть стандартную папку» — то же через `resetDataDirectory`.
- **Обновления (about)**: ручная проверка (диспатчит и глобальное событие в App, и локальную проверку), тумблер автообновления, карточка «доступна версия» → `handleInstallUpdate` (подписка `launcher://update-progress` на время установки), прогресс с процентом/скоростью/ETA.
- **Логи**: 3 карточки (лаунчер / Minecraft latest+debug / все вместе) + crash-reports (если существует) → `LogViewerModal` с вкладками; «Открыть папку».
- **Сброс настроек**: confirm danger → `resetSettings` → оба стейта = дефолты (принудительно `javaProvider ?? "temurin"`, `javaCustomPath: null`).

### 2.6 Модалки

| Модалка | Открытие | Закрытие | Особенности |
|---|---|---|---|
| UpdateModal | App при `update != null` (autoCheck 30 мин / manual) | «Позже» (запоминает версию в `dismissedUpdateVersion`), Escape (не при installing), клик по подложке (не при installing; протащенное выделение не закрывает — `e.target===e.currentTarget`) | autoInstall только если не manual, не busy, модалка ещё не показана; exit-анимация через `updateForExit`-ref (App.tsx:44-48,387-389); `installStarted`-ref против двойного запуска; ошибка → кнопка «Повторить» |
| CustomizeModal | MainScreen «Кастомизация» | ✕ / Escape / подложка; useDelayedUnmount exit | Вкладки Скин/Ник с ink-пилюлей |
| SkinModal (embedded) | вкладка CustomizeModal | «Отмена» (не при saving) | Автопереключение на вкладку «С лицензии», если скин импортированный (один раз, ref); валидация PNG/размера/лимита на клиенте; FileReader→Image→проверка 64×64/64×32; сброс `input.value` для повторного выбора того же файла |
| ConfirmDialog | askConfirm-промис в SettingsScreen | кнопки/Escape(capture)/подложка | Фокус-трап по кнопкам, автофокус на «Отмена», `busy` против двойного resolve |
| LogViewerModal | SettingsScreen логи | ✕ / Escape / подложка | НЕ блокирует закрытие при автообновлении; поиск с match-навигацией и scrollIntoView |
| PlayersModal | MainScreen «Список» | ✕ / Escape / подложка / `!serverOnline` | Без useDelayedUnmount (мгновенное закрытие) |

### 2.7 Флоу обновления лаунчера (App + UpdateModal + SettingsScreen)

1. Автопроверка при старте и каждые 30 мин (`App.tsx:211-261`), гейт `settings.autoUpdate` (перечитывается каждый раз; при ошибке чтения — считается включённым). Ручная — мимо гейта.
2. Найдено + версия ≠ dismissed → `setUpdate`; `autoInstall = !manual && !busyNow && !updateModal.visible`.
3. UpdateModal: autoInstall → `handleInstall()` сразу (эффект на `[autoInstall, update.version]`); подписка на прогресс на время установки; фазы из PHASE_LABELS; ошибка → status=error + «Повторить».
4. Успех signed-установки — Rust делает `request_restart` (процесс умирает, модалка не закрывается «красиво» — и не должна).
5. Параллельно своя карточка в SettingsScreen/about с независимым стейтом (`updateStatus`, `updateProgress`) — два UI одного механизма, синхронизации между ними нет.

### 2.8 Флоу скинов (skin.tsx + SkinModal + SkinViewer3D)

1. Старт: `loadSkinCache()` (диск, мгновенно) → `getSkin()` (сеть; ошибка глотается — кеш остаётся).
2. `save(dataUrl, model)` → set_skin на сервер → локальный стейт (capeUrl=null, source=null — плащ сбрасывается!).
3. Импорт с лицензии → `importSkinFromLicense` → `reload()` (полный перечит с сервера).
4. 3D-вьювер: idle-пауза (hero 900 мс / interactive 3 с), пауза при `document.hidden`/blur окна/`visible=false`, pixelRatio-капы, contextlost→stop, restored→resize+start, очередь `skinChainRef` против гонки быстрых смен скина, normalize→setSkin с фоллбэком на сырой и на DEFAULT_SKIN.

### 2.9 Фоновые циклы (сводка)

| Цикл | Период | Где | Условие жизни |
|---|---|---|---|
| `gameRunning` | 1.5 с | App.tsx:130-141 | пока `running` |
| проверка обновлений | 30 мин | App.tsx:252 | всегда (гейт autoUpdate внутри) |
| статус сервера (ping) | 60 с | MainScreen.tsx:142-164 | пока смонтирован main |
| account/бан | 60 с | MainScreen.tsx:94-105 | пока смонтирован main |
| TG-approve логина | 2 с | LoginScreen.tsx:270 | пока `approval` |
| TG-привязка (accountInfo) | 3 с | AccountSection.tsx:91-114 | пока показан код привязки |
| автообновление логов | 3 с | LogViewerModal.tsx:65-71 | пока включён чекбокс |
| stats-updated | (push, 15 мин из Rust) | MainScreen.tsx:135-139 | — |

---

## 3. Слой связи с бэкендом

### 3.1 api.ts — обёртка

48 экспортов. Все команды — по строковым именам через лениво кешируемый `invoke` (`getInvoke`, api.ts:39-50). Если Tauri нет (vite dev в браузере) — фолбэки: задержки 150–2000 мс, фейковый профиль `id:"0".repeat(32)`, настройки из константы `FALLBACK_SETTINGS`, скин в localStorage (`dev.skin.*`). Это делает UI кликабельным без бэкенда, но **маскирует отсутствие команд**: `getSettings` в браузере всегда «сохраняет» молча, `gameRunning` всегда false и т.д.

Имена команд — snake_case строки (`"login_2fa_status"`), типы возврата — generic у вызова; компилятор связь не проверяет: рассинхрон возможен в обе стороны (см. ping_minecraft_server ниже).

### 3.2 Пять Tauri-каналов событий

| Канал | Payload | Подписчик(и) | Время жизни подписки |
|---|---|---|---|
| `launcher://progress` | Progress | App.tsx:110-119 (единственный) | вся жизнь App |
| `launcher://java-progress` | Progress | SettingsScreen.tsx:377 | на время `downloadJava` |
| `launcher://update-progress` | UpdateProgress | UpdateModal.tsx:99, SettingsScreen.tsx:345 | на время установки (подписка после клика — события до неё потеряны) |
| `launcher://data-directory-progress` | DataDirectoryProgress | SettingsScreen.tsx:170,194 | на время переноса |
| `stats-updated` | PlayerStats | MainScreen.tsx:135-139 | жизнь MainScreen |

Плюс **шестой, не-Tauri канал**: `window` CustomEvent `launcher://check-update` (Settings→App) — замаскирован под Tauri-событие.

Плюс прямые обращения мимо api.ts:
- `MainScreen.tsx:122`: `win.onFocusChanged` (подписка на focus окна);
- `MainScreen.tsx:145-154`: `invoke("ping_minecraft_server", {host})` с инлайн-типом `{online, players, max, ping, sample}` — этого типа нет в types.ts, обёртки нет в api.ts. Комментарий обещает «fallback на fetch» — его нет: catch просто обнуляет в «проверяем…».

### 3.3 Расхождения типов

1. `NickCustomizer.tsx:14-28` — `RawCustomization` принимает и camelCase, и snake_case (`availableBadges ?? available_badges`): залатанный рассинхрон фронта и Rust.
2. `Progress.phase` типизирован как `LauncherPhase` (7 значений, types.ts:255-262), но Rust шлёт произвольные строки фаз (stringly-typed канал); busy-логика сопоставляет через `includes(["checking","downloading","extracting","launching"])` в двух местах (App.tsx:70, 240). Новая фаза из Rust молча не будет считаться «занято».
3. `UpdateProgress.phase` — просто `string` (types.ts:200) с ручным `PHASE_LABELS`-маппингом и фоллбэком «сырой строки» (UpdateModal.tsx:132).
4. `LoginOutcome`/`ChallengeOutcome` во types.ts используют camelCase-статусы (`twoFactorRequired`), а аудит бэкенда фиксирует snake_case внутри status-тегов (`two_factor_required`) — сериализация команд это где-то переводит, но типовой гарантии нет; работает «потому что так сериализует Rust».

---

## 4. Дефекты (все с file:line)

### 4.1 Потерянные/залипающие состояния и гонки

1. **`App.tsx:198-204` — автологин «только вверх»**. `currentProfile()` успех → `setProfile + setView("main")`; профиль `null` → остаётся дефолтный `view:"login"`. Но если `getDataDirectoryInfo()` прислал `selectionRequired=true` и onboarding уже пройден в этом же запуске — ок. Хуже: `reloadSkin()` (строка 202) вызывается без await одновременно с navigate — гонки нет, но **при ошибке currentProfile (сеть) фронт молча показывает login**, хотя Rust-сторона по контракту умеет оффлайн-фоллбэк: фронт не различает «нет сессии» и «ошибка».
2. **`App.tsx:211-261` — пересоздание update-цикла по `updateModal.visible`**. Каждое открытие/закрытие модалки обновлений пересоздаёт интервал 30 мин и слушатель `launcher://check-update`: таймер «проверки» сдвигается, а `runCheck()` при cleanup НЕ отменяет in-flight `checkUpdate` (только `cancelled`-флаг на запись результата) — результат проверки из прошлого цикла будет выброшен молча, а параллельный запуск задавлен флагом `checking` (который живёт в замыкании старого цикла — **новый цикл имеет свой `checking=false` и может запустить вторую проверку параллельно со старой**).
3. **`App.tsx:241-243` — гонка `updateModal.visible` в автоустановке**: `setAutoInstallUpdate(!manual && !busyNow && !updateModal.visible)` читает `updateModal.visible` из замыкания эффекта, который пересоздаётся при его смене — ок; но `dismissedUpdateVersion` сравнивается до `setUpdate`, а dismiss сбрасывает `update` → при следующем опросе версия уже dismissed — верно; однако **два разных обновления подряд (v1 dismissed, пришла v2) показываются корректно, а вот dismiss во время `checking=true` новой проверки потеряет результат** (cancelled-флаг).
4. **`MainScreen.tsx:182-187` — при бане и `busy` одновременно клик «Играть» молча игнорируется** (условие `if (ban && !busy)`); disabled-кнопка это и так не пропустит — но кнопка disabled (`MainScreen.tsx:382`), значит `handlePlay` при бане недостижим через UI; код мёртвый наполовину (остаётся путь через Enter на сфокусированной disabled-кнопке — не сработает). Небольшой мёртвый код.
5. **`MainScreen.tsx:108-113` — `getStats` при каждом `running=false`**, включая самый первый рендер (running изначально false) — дублирует загрузку в mount-эффекте (строка 73): **двойной запрос статистики при каждом показе главного экрана**.
6. **`MainScreen.tsx:76-88` — дублированная unread-логика**: эффект на mount читает `profile.newsSeenAt || localStorage` и эффект на `[profile.newsSeenAt, news]` делает то же. При mount с уже загруженным highlight первая проверка `seen !== latestUpdatedAt` и вторая `seen !== latestUpdatedAt` эквивалентны, но если `latestUpdatedAt` = null, первый эффект пишет `setNewsUnread(false)`, второй — нет (guard `if (news?.latestUpdatedAt)`) — **несогласованность при highlight без latestUpdatedAt: banner без точки, ок, но два источника истины про одно**.
7. **`MainScreen.tsx:559` — хрупкий инициализатор PlayerAvatar**: `useState<string | null>(() => skinCache.get(uuid) ?? undefined!)` — тип стейта `string | null`, а реально туда кладут `undefined` через `!`. Работает (undefined !== null), но это ложь типу: любой рефакторинг типа в `string | null | undefined` пройдёт молча, а обратный — сломается в рантайме (`src === undefined` ветка, строка 596).
8. **`MainScreen.tsx:530-550` — модульный кеш скинов бессрочный и не ограничен**: Map на весь uptime, без инвалидации; смена скина другим игроком во время сессии лаунчера не подхватится до перезапуска. (Осознанный trade-off, но не задокументирован.)
9. **`SettingsScreen.tsx:247-262` — автосохранение без retry и без отмены при unmount**: таймер 450 мс чистится при unmount — **изменение за последние 450 мс перед уходом молча теряется**, а `isDirty` при этом true → ConfirmDialog «есть несохранённые изменения» → «Покинуть» — пользователь подтверждает потерю, думая, что «Сохранено» уже было (бейдж показывал «Ожидает сохранения»). Тонкий UX-разрыв: нет flush-on-close.
10. **`SettingsScreen.tsx:146-155` — mount-загрузки без catch** (кроме accountInfo/getLogPaths): `getSettings`, `getAppInfo`, `getDataDirectoryInfo`, `getMemoryLimits`, `listJavaDownloadVendors` — **необработанный rejection** при сбое любого из них; экран при этом навсегда остаётся «Загрузка настроек…» (settings=null → ранний return строки 449-457) **без сообщения об ошибке и без кнопки повтора**.
11. **`SettingsScreen.tsx:336-339` — двойная проверка обновлений**: ручная кнопка диспатчит глобальное событие (App тоже запустит `runCheck(true)`) И локальный `handleCheckUpdate()` — два `check_update` в Rust одновременно. Безвредно по данным, но дублирует сетевой запрос и может дважды показать одну модалку (App) + карточку (settings).
12. **`UpdateModal.tsx:118-120` — эффект `[autoInstall, update.version]` вызывает `handleInstall`, не объявленный в зависимостях**; `handleInstall` читает `installStarted` — защита от дубля есть, но при смене `update.version` на новое обновление **после уже установленного** (installStarted=true) автоустановка новой версии молча не запустится до remount.
13. **`UpdateModal.tsx:99-106` + `SettingsScreen.tsx:345-351` — подписка на `launcher://update-progress` создаётся ПОСЛЕ клика «Обновить»** (`await onUpdateProgress(...)` до `installUpdate()` — тут порядок правильный), но **в UpdateModal подписка и установка живут в одном `handleInstall`, а `installStarted.current=false` при error-фазе из события — если error придёт, пока `installUpdate()` ещё висит, повторный клик «Повторить» создаст вторую подписку, первая отпишется только в finally первого**. Накопления нет (finally), но окно двойной подписки реально.
14. **`LogViewerModal.tsx:92-98` — эффект сброса `matchCursor` зависит от `matchIndexes.length`**, который пересчитывается каждый рендер (`lines.reduce` без useMemo, строки 83-88): новый массив каждый рендер — эффект сравнивает только `.length`, так что срабатывает редко, но **сам поиск по 2000 строк + построение нового массива — на каждый рендер компонента** (включая тики `loading`, `copyStatus`). Плюс `key={\`${index}-${line}\`}` (строка 294) — при автообновлении ключи сдвигаются и **весь список перемонтируется**: scrollIntoView и фокус теряются, дорого.
15. **`LogViewerModal.tsx:100-104` — второй эффект клампит курсор** через setState в эффекте → лишний рендер при каждом изменении `matchIndexes.length` (частый случай при автообновлении).
16. **`ModsSection.tsx:201-226` — оптимистичный пересчёт модов при смене профиля расходится с бэкенд-семантикой**: фронт для опциональных модов нового профиля лишь снимает `locked` и **не знает их enabledByDefault/mod-choices** — показывает stale `enabled` до refetch. Refetch идёт под блокировкой (корректно), но в окне между optimistic-UI и refetch счётчик «включено X из Y» врёт. Edge задокументирован в коде частично.
17. **`ModsSection.tsx:242` — при частичном сбое refetch (Promise.allSettled, один rejected) вызывается `void loadMods()`**, который ставит `loading=true` → экран «Загрузка списка модов…» — **мигание всей секции спиннером после успешного переключения профиля** при flaky-сети.
18. **`ModsSection.tsx:91-100` — замер `disclosureHeight` по `[selectedProfileKey, disclosureOpen]`**: при сворачивании (`disclosureOpen=false`) замер заново снимается и панель рендерится с `maxHeight` только если `disclosureOpen && height != null` — при закрытии inline-стиль снимается, переход к `max-height:0` идёт по CSS — ок; но **если контент изменился без смены профиля (например, refetch принёс другое описание), высота останется старой** — обрезанный текст до следующего open/close.
19. **`LoginScreen.tsx:253-258` — `approved` без `profile` игнорируется**: для login2fa/passwordless такого быть не должно по контракту, но если бэкенд пришлёт — поллер крутит до expired (2 мин молчания UI).
20. **`AccountSection.tsx:91-114` — поллер привязки TG без backoff и без лимита**: крутится, пока открыта панель кода; уход с секции чистит (unmount) — ок; но **ошибки глотаются бесконечно** (401 после смены пароля в другой вкладке — вечный молчаливый опрос).
21. **`skin.tsx:43-54` — при logout/login другого аккаунта `reload()` зовётся из App, но стейт скина прежнего пользователя виден между логином и ответом** (SkinProvider живёт выше App и не сбрасывается при logout): чужой скин мелькает на login→main нового пользователя. `handleLogout` зовёт `reloadSkin()` (App.tsx:288) — который для разлогиненного вернёт ошибку/пусто, но стейт не очищается явно.
22. **`skinNormalize.ts:35` — кеш Map по data-URL без лимита**: data-URL скина ~десятки КБ base64; смена скина N раз за сессию = N записей навсегда. Есть `clearSkinNormalizeCache()` (строка 206), **никем не вызывается** — мёртвый экспорт.

### 4.2 Утечки и жизненный цикл

23. **`SkinViewer3D.tsx:299` — эффект focus/blur/visibilitychange имеет зависимость `[interactive]`, но листенеры те же**; пересоздание не страшно. Реальная проблема: `focusedRef` инициализируется один раз (строка 78), а `document.hasFocus()` на момент mount может быть false в момент дев-перезагрузки — модель не крутится до первого blur/focus. Мелочь.
24. **`SkinViewer3D.tsx:192-214` — `registerAnimation({name:"float"})` при КАЖДОМ mount компонента** (эффект создания вьювера): глобальный реестр анимаций движка наполняется дублями при каждом открытии SkinModal/возврате на main. Библиотека может дедуплицировать по имени (не проверить из кода) — если нет, это утечка регистраций.
25. **`MainScreen.tsx:116-132` — `onFocusChanged` подписка через `unlistenFn`, записываемый асинхронно**: если компонент размонтируется до резолва `setup()`, unlisten попадёт в уже мёртвый ref и **подписка утечёт** (классический race async-subscribe/sync-cleanup). То же в App.tsx:110-119 (`onLauncherProgress`) и MainScreen.tsx:135-139 (`onStatsUpdated`): все подписки вида `promise.then(fn => unlisten = fn)` с cleanup `unlisten?.()` имеют это окно. При StrictMode-двойном mount в dev — гарантированная двойная подписка на первом рендере (вторая отпишется, первая — если успела до cleanup... на практике listen быстрый, но формально окно есть).
26. **`App.tsx:101-107` — `setTimeout` перехода без cleanup при unmount App** (теоретический; App живёт вечно). Но при быстром double-navigate `navigatingRef` защищает.
27. **`UpdateModal` в App**: `updateForExit.current` обнуляется через `setTimeout(200)` в onDismiss (App.tsx:387-389) — при новом update внутри этих 200 мс он перезапишется новым (строка 48: `if (update) updateForExit.current = update`) — ок, но **таймер из старого dismiss всё равно сработает и занулит НОВОЕ значение**, если новое обновление пришло в те же 200 мс: модалка нового апдейта размонтируется мгновенно (update ?? updateForExit.current — update не null, переживёт; реально: `updateModal.shouldRender` живёт от `update != null` — новый update держит shouldRender=true, так что переживает; но крайне хрупкая конструкция из трёх ref/стейтов на одну модалку).

### 4.3 Необработанные промисы / молчаливые ошибки

28. `SettingsScreen.tsx:146-155` — пять `.then` без `.catch` (см. №10).
29. `OnboardingScreen.tsx:33-44` — `finish()` ловит ошибки, ок; но `chooseFolder` ошибки диалога ловит; **`relocateDataDirectory` в onboarding идёт БЕЗ подписки на прогресс-канал** — большая папка в portable-режиме копируется молча (в Settings тот же перенос — с прогрессом). Несогласованность UX одной операции в двух местах.
30. `api.ts` — фолбэки молча «успешны»: `saveSettings` в браузере ничего не делает и не ошибается (api.ts:441-444); весь UI настроек в браузере «работает», но не персистит — для dev-вёрстки ок, для тестирования флоу — ловушка.
31. `MainScreen.tsx:284-287` — `markNewsSeen(...).catch(() => {})`: при оффлайне localStorage уже записан, профиль на сервере устарел — следующий логин на другом устройстве покажет точку снова. Приемлемо, но не задокументировано.
32. `NewsScreen.tsx:11` — ошибка любого рода сводится к «Не удалось загрузить новости. Проверьте подключение…» — сетевая и 500 неотличимы; retry есть. Ок для UX, но без логирования (`console.error` отсутствует) — слепая отладка.
33. `App.tsx:122-127` — `gameRunning().then(...)` без catch: rejection → unhandled. В Tauri команда не отвергается (возвращает bool), в браузере возвращает false — ок на практике.

### 4.4 Мёртвый код

34. **`styles.css:422-491` — `.aurora__blob--1/2/3`, `@keyframes drift1/2/3`, `.aurora__grain`** (~70 строк): Aurora.tsx рендерит только `aurora__nebula` + `aurora__stars`. Гейты `data-motion="off"` на них (строки 611-618) тоже мертвы.
35. **`styles.css:996-1013` — `.btn--play-retry`** (~18 строк): ни один TSX не использует (grep подтверждён). Комментарий «Кнопка „Попробовать снова"» — реализована иначе (play-recovery).
36. **`styles.css:2012-2019` — `.play-error`, `.play-error__msg` с `display:none`**: двойной мёртвец (классов нет в TSX, и сами спрятаны).
37. **`styles.css:1132-1134` `.onboarding__icon`, `1328-1331` `.login__logo`, `1382-1385` `.login__hint`, `1089-1099` `.range-row__number`(+spin-button), `2091-2097` `.progress__meta`, `1878` `.hero__stat-unit`, `2281-2294` `.mods-section__admin`, `3406-3418`? нет (btn--soft жив)**, `3420-3443` `.skin-sync*` (SkinModal использует toggle-row вместо skin-sync), `4158-4164` `.customize-wip`, `4350-4363` `.nick-display__badge/__name` (используется `.nick-display` + MinecraftNickname), `3484-3492` `.java-card` (есть только `java-card__head` и пр.), `3625-3629` `.java-card__actions`, `.glass`/` .lift`/`.slide-in-left`/`.float` (CSS-класс, не анимация движка) — **ни один не находится в TSX grep'ом**. Суммарно ~150-200 строк мёртвого CSS.
38. **`api.ts:502-505` — `downloadTemurinJava()`**: экспорт-ярлык, не импортируется нигде.
39. **`skinNormalize.ts:206-208` — `clearSkinNormalizeCache`**: не вызывается.
40. **`emoji.ts:211` — `MC_EMOJI_NATIVE`**, **`emoji.ts:208` — `MC_EMOJI_COUNT`**: не импортируются (только `findMcEmoji` жив).
41. **`types.ts:254-262` — `LauncherPhase` экспортируется**, но используется только внутри `Progress`; ок. А вот **`formatBytes` обрабатывает `value <= 0` как «0 Б»** (format.ts:5) — отрицательный размер молча станет «0 Б» — не баг, фича.
42. **`ConfirmDialog.tsx:30` — `busy` стейт**: `finish` ставит busy и зовёт `onResolve` синхронно; компонент сразу размонтируется родителем → `setBusy` на размонтированном? Нет — setConfirmReq(null) и resolve в одном тике, React 18 батчит — предупреждения нет, но busy-путь (дизейбл кнопок) **практически невидим** (диалог живёт до конца тика). Полумёртвый.

### 4.5 Лишние ре-рендеры / производительность

43. **`MainScreen.tsx` — один компонент = 15 стейтов, опрос 60 с ×2 обновляет весь экран**: `setServerOnline/...` раз в минуту ререндерит всё, включая `SkinViewer3D` (мемоизирован — ок, пропсы стабильны? `visible={windowFocused && !running}` — bool; `dataUrl/model/capeUrl` из контекста — стабильны между сменами скина; **но `FaceAvatar` в шапке и весь hero перерендериваются** — canvas-эффект FaceAvatar имеет зависимости [dataUrl, size], перерисовки нет — терпимо). Главный плюс: `memo` на FaceAvatar/SkinViewer3D/TitleBar расставлен осознанно.
44. **`MinecraftNickname` в `NickCustomizer`: на каждый рендер — до N бейджей × (McEmoji → findMcEmoji → Object.values(MC_EMOJI).find O(186))** (emoji.ts:214-216). Десятки линейных сканов на рендер; кеша по char нет. Мелочь по абсолютной цене, но O(n·m) на горячем пути превью.
45. **`NewsScreen.tsx:37-84` — Markdown-парсер без мемоизации**: `posts.map(<Markdown/>)` пересчитывает весь парсинг ленты при любом ререндере экрана (error/loading-смены).
46. **`styles.css` — `.stagger .stagger-item:nth-child(n)` задержки до 12**: на странице настроек с >12 stagger-item задержка клампится на 0.7s (строка 684-686) — все элементы после 12-го анимируются одновременно; на ModsSection с десятками модов это волна «пачками». Осознанно (см. комментарий), но визуально заметно.
47. **`App.tsx` — `progress` стейт в корне**: каждое событие прогресса (десятки в секунду при скачивании: fraction/bytes/speed) ререндерит **весь App** → весь MainScreen. Кнопка «Играть» — единственный потребитель большей части полей. Собственного батчинга/троттла нет (React 18 автобатчит микротаски, но события Tauri — отдельные макротаски).

### 4.6 Accessibility-пробелы

48. **`App.tsx:24-31` — `hasOpenOverlay()` читает DOM как источник истины о модалках** (`document.querySelector('.modal-overlay, .update-overlay, [aria-modal="true"]')`): DOM-as-state; модалка с нестандартной разметкой (новая) молча сломает Escape-семантику окна.
49. **Нет фокус-трапа и возврата фокуса ни в одной модалке, кроме ConfirmDialog**: UpdateModal/CustomizeModal/SkinModal/LogViewerModal/PlayersModal не ловят Tab (фокус уходит на контент под оверлеем), не фокусируются при открытии, не возвращают фокус триггеру. `role="dialog" aria-modal="true"` проставлен — скринридер скажет «модально», клавиатура — нет.
50. **Табы без `aria-controls`/панелей и без стрелочной навигации**: LoginScreen tabs (443-458), CustomizeModal tabs (44-67), SkinModal skin-tabs (144-169), LogViewerModal tabs (162-179) — `role="tablist"/"tab"` есть, `tabpanel`/`aria-controls` нет, стрелки не работают (в ModsSection radiogroup — работают, там полноценно: `ModsSection.tsx:106-127`).
51. **Прогресс-бары без `role="progressbar"`/`aria-valuenow`**: кнопка «Играть» (MainScreen.tsx:421-437), update-card (UpdateModal.tsx:193-201), relocation (SettingsScreen.tsx:975-977) — скринридер не услышит прогресс; текст рядом есть, но не связан (`aria-live` нет; `role="status"` есть только у ban-banner и play-recovery).
52. **`PasswordInput` — глаз `●/○` без визуального различия состояния для скринридера есть (`aria-pressed`), но сам символ одинаково круглый**: доступность формально есть, визуально слабо.
53. **Кастомные switch-кнопки в Settings/Admin/SkinModal: `role="switch" aria-checked` есть почти везде** (SettingsScreen:759-760, 914-915, 933-934; AdminSettingsSection:41-43,60-62; SkinModal:240-241; ModsSection:413-415) — но у тумблера анимаций в SettingsScreen (912-919) **нет `aria-label`** (текст рядом не связан: нет aria-labelledby); у autoUpdate-тумблера label есть. Несогласованность.
54. **Цветовые индикаторы без текстового дубля**: пинг цветной точкой+числом — число есть, ок; unread-точка новостей имеет `aria-label` (MainScreen.tsx:301) — ок. Бан-баннер `role="status"` — ок. В целом a11y «на троечку с плюсом»: фокус-видимость прописана глобально (styles.css:810-829), но модальная дисциплина — только у ConfirmDialog.
55. **`PlayersModal` и `SkinModal`/`UpdateModal` — `role="dialog"` без `aria-labelledby` на заголовок** (PlayersModal имеет `aria-label`, UpdateModal — нет: только `aria-modal`; h2 «Доступно обновление» не связан).

### 4.7 Разное

56. **`standardEmojiMap.ts:100` — ключ `" ❄️"` с ведущим пробелом** (рядом правильный `"❄️"`, строка 101): мусорная запись, никогда не совпадёт (ключи — нормализованные одиночные символы).
57. **`SkinViewer3D.tsx:308` — комментарий с китайским вкраплением** («после可能出现 display:none») — след склейки, в русскоязычном файле.
58. **`MainScreen.tsx:12` — `SERVER_HOST` захардкожен во фронте** (плюс `map.stardust-mc.xyz` строка 331), тогда как auth/admin URL — env-переменные бэкенда: третье место правды о хостах.
59. **`types.ts:94` — `JavaProvider` включает "auto"**, дефолт в коде Settings — `"temurin"` (SettingsScreen.tsx:76), а дефолт api-фоллбэка тоже `"temurin"` (api.ts:57); Rust-дефолт — отдельно: три места, где должен совпадать дефолт провайдера.
60. **`App.tsx:19` — `SettingsSection` не включает "mods"/"interface"/"about"**: `onOpenSettings(section?)` может открыть только game/account/admin/logs; MainScreen просит только "account"/"logs" — ок, но тип врёт о намерениях (ModsSection извне недостижим ссылкой).

---

## 5. Пробелы и недоделки

1. **Кнопочный флоу сброса пароля не подключён**: api.ts:238-247 экспортирует `passwordResetStatus` (опрос «Это я» для сброса), бэкенд возвращает `buttonApproval` и в `password_reset_start` — но `handleResetStart` (LoginScreen.tsx:157-175) игнорирует `buttonApproval` и всегда идёт в форму кода. Пользователь с кнопочным сбросом увидит форму «код из Telegram», хотя ему пришла кнопка. (В коде нет TODO — скрытая недоделка, видна по контрасту с login-флоу.)
2. **Комментарий-обещание «fallback на fetch» для статуса сервера** (MainScreen.tsx:141) — не реализован: в браузерном dev статус сервера всегда «проверяем…» (catch → null). Формально `serverOnline=null` вечно — бесшовно, но обещание врёт.
3. **`renderNotes` в UpdateModal (строки 47-65)** — третий мини-парсер разметки в проекте (после NewsScreen Markdown): поддерживает только `**bold**` и буллеты `•/-/*`; остальной markdown релиз-нот показывается сырым (`*курсив*`, ссылки `[t](url)` не рендерятся — в отличие от новостей). Использует `dangerouslySetInnerHTML` с ручным escapeHtml — экранирование корректное (сначала &, потом < >), XSS нет, но это единственный dangerouslySetInnerHTML во фронте.
4. **TODO/FIXME в коде нет вообще** (grep пуст) — все недоделки выше скрыты в поведении, не в маркерах.
5. **`PasswordInput` не пробрасывает `autoComplete`**: поля пароля логина/регистрации/смены без `autoComplete="current-password"/"new-password"` — менеджеры паролей и системная подстановка не срабатывают (в webview и так ограниченно, но для будущего браузерного пути — пробел). У 2FA-полей `autoComplete="one-time-code"` есть — несогласованно.
6. **Онбординг не показывает прогресс переноса** (см. №29) и не даёт отменить выбор папки до «Продолжить» — только сменить.
7. **Индикатор «Сохранено» показывается только в секциях game/interface/admin** (SettingsScreen.tsx:467) — в about (где живёт тумблер автообновления, пишущий через тот же автосейв) индикатора нет: пользователь меняет autoUpdate без подтверждения-сигнала.

---

## 6. Что сохранить при переписывании (UX-паттерны)

Эти решения — результат итераций по реальным инцидентам; потерять их — повторить боль.

### Тексты и формулировки (дословно ценны)

- Кнопка «Играть» состояниями: «Играть» → «Подготовка…» → «Игра запущена» → при ошибке «Повторить запуск» + отдельный блок «Запуск не завершился. <label>» с кнопкой «Открыть логи» (MainScreen.tsx:384-453).
- Hero-копия: «Всё готово к приключению. Нажми „Играть" — мы всё подготовим сами и запустим игру под твоим именем. Ничего настраивать не нужно.» (MainScreen.tsx:265-269) — обещание «нулевой настройки», тон «на ты».
- Бан: «Доступ к серверу ограничен» + «Бан до DD.MM.YYYY HH:MM»/«Бан навсегда» + причина или «Причина не указана.» (MainScreen.tsx:271-277, 621-637).
- 2FA: «Подтвердите вход: ожидаем ответ из Telegram…» + альтернатива «Или введите код из Telegram» (LoginScreen.tsx:293-315).
- Моды: «Дополнительные моды устанавливаются вместе со сборкой. Выключенные не загружаются игрой — включение применится при следующем запуске.» (ModsSection.tsx:446-449) — честно про момент применения.
- Пресеты: постфактум-заметка о потерях «N мода(ов), включённых руками, выключились: …» нейтральным тоном, не ошибкой (ModsSection.tsx:262-272) + русская плюрализация `pluralRu` (1 мод / 2 мода / 5 модов, ModsSection.tsx:11-16).
- Подтверждение ухода из настроек с честным «Загрузка Java продолжится в фоне, но индикатор пропадёт» (SettingsScreen.tsx:274-280).
- Ошибка логина отклонённой кнопки: «Запрос отклонён в Telegram» / «Срок подтверждения истёк, попробуйте снова».

### Поведенческие паттерны

1. **Прогресс «Играть» внутри самой кнопки**: процент справа, label шага, строка «123 МБ / 456 МБ · 2.1 МБ/с · осталось 1м 5с», тонкий бар внизу кнопки, indeterminate-полоса при `fraction=null` (MainScreen.tsx:396-437). Не отдельный экран загрузки — кнопка и есть прогресс.
2. **Оптимистичный UI с точным откатом и мьютексом** в ModsSection: снимок состояния → optimistic → подтверждение → refetch под блокировкой → откат к снимку при ошибке; взаимное блокирование тумблеров и профилей на время операции (ModsSection.tsx:170-252). Плюс refetch ДО снятия блокировки — защита от lost update.
3. **Опрос кнопки Telegram устойчив к сети**: до 5 подряд ошибок, без in-flight дублей, первый тик сразу (LoginScreen.tsx:218-277).
4. **Dismiss обновления запоминает версию** (не «больше не показывать», а «эту версию больше не показывать») — App.tsx:50-52.
5. **Автоустановка обновления только в спокойствии**: не во время игры/загрузки; ручная проверка никогда не автоустанавливает (App.tsx:231-243).
6. **Протащенное выделение не закрывает модалку**: `e.target === e.currentTarget` на подложке — во всех модалках (ConfirmDialog.tsx:85-89, UpdateModal.tsx:138-145, CustomizeModal.tsx:31-34, MainScreen.tsx:458).
7. **Escape-иерархия**: capture-фаза в ConfirmDialog; модалки сами; settings сам (с проверкой dirty); news → main; macOS Escape ≠ закрыть; Cmd/Ctrl+W по `e.code` (раскладко-независимо) и не во время игры (App.tsx:153-188).
8. **Скин: кеш с диска мгновенно, потом сеть догружает** (skin.tsx:43-54) — нулевая задержка аватарки; **3D засыпает**: idle-таймеры, пауза без фокуса/при игре, pixelRatio-капы, контекст-lost переживается (SkinViewer3D — весь файл этому).
9. **Exit-анимации через useDelayedUnmount + `--closing` классы**, с updateForExit-трюком для контента уходящей модалки (App.tsx:44-48).
10. **Переходы экранов с направлением** (вперёд/назад по VIEW_ORDER, горизонталь только main↔news↔settings) и заморозкой дочерних анимаций на exit (styles.css:573-586) — кнопка «Играть» не мерцала при сдвиге; `will-change` только на входящем (styles.css:525-527).
11. **Звёзды box-shadow'ом + детерминированный PRNG** — фон бесплатный и стабильный между кадрами (Aurora.tsx).
12. **Аватарки игроков: модульный кеш + дедуп in-flight промисов** (MainScreen.tsx:529-550) — паттерн для любого «список чужих скинов».
13. **Лог-вьювер: follow-end с автодетектом ручного скролла** (scroll внизу ≤2px → следуем; отскроллил — не дёргаем, LogViewerModal.tsx:280-283), курсор поиска не сбрасывается автообновлением (prevQueryRef), «Показан конец файла (обрезан для безопасности)».
14. **`window.confirm` запрещён** (WKWebView всегда false) — везде ConfirmDialog с автофокусом на безопасной кнопке (ConfirmDialog.tsx:17-21, 72-74).
15. **Автосохранение с бейджем состояния** («Сохраняем…/Ожидает/Сохранено/Не сохранено: …») и 450 мс дебаунс — но в новой версии добавить flush-on-close и retry.
16. **Новости: unread = `newsSeenAt` профиля ИЛИ localStorage** (двойной источник — переживает смену аккаунта/переустановку), запись seen — при клике на баннер, до открытия ленты.
17. **Гейт анимаций тройной**: `data-motion` на `<html>` до первого рендера (preferences.ts:66-68 — без вспышки), следование `prefers-reduced-motion` пока нет явного выбора, мгновенное превью выбора в онбординге.
18. **Значки статуса Java-провайдеров радиогруппой с описаниями** + «по умолчанию»-пилюля — выбор Java для пользователя как выбор «режима», не «пути».
19. **Форматирования**: `formatPlaytime` («12ч 34м»), `formatLastJoin` («05.03 18:22», год только если не текущий), `formatEta` («~1м 5с»), ping-цвета (<80 зелёный, <200 жёлтый, иначе красный) — MainScreen.tsx:18-24, 639-668.
20. **MC-эмодзи как SVG-глифы Mojangles с маппингом системных эмодзи → MC-эквиваленты** (McEmoji + standardEmojiMap): пользователь видит то, что реально будет в игре.

### Чего НЕ переносить (анти-паттерны)

- DOM-as-state для модалок (hasOpenOverlay) — в новом UI модальность должна быть частью графа состояний.
- Stringly-typed фазы прогресса + `includes([...])` в двух местах — типизированный enum фаз от машины.
- CustomEvent `launcher://check-update` по window как IPC внутри фронта — прямые вызовы/сигналы.
- Dev-фолбэки в api.ts — отдельный mock-бэкенд за тот же интерфейс, не if в каждом вызове.
- 5 поллеров setInterval — событийная модель из акторов (SPEC §2.12: idle = 0 wakeups — несовместимо с опросом 1.5 с даже во время игры; heartbeat игры должен жить в watcher-акторе, не в UI-тике).
- Дубли `formatSpeed/formatEta` в трёх файлах — одна библиотека форматирования.
- Подписки `promise.then(fn => unlisten = fn)` с cleanup-гонкой — синхронная подписка или явный токен.

---

## 7. Сводка: риски для переписывания

Самое хрупкое (порядок = где новый код легче всего расходится с ожиданиями пользователя):

1. **Семантика прогресса запуска**: stringly-фазы Rust (checking/downloading/extracting/launching/running/error) + произвольные label + байты/скорость/ETA опциональны; фронт сопоставляет busy через includes в двух местах. Новый типстейт Sync/Game (SPEC §2.4) должен порождать эти же UI-состояния без потери indeterminate-режима и error-переживания-выхода-игры (App.tsx:133-138).
2. **Кнопочный 2FA-поллер с устойчивостью к сети** и параллельным ручным вводом кода на том же экране — два пути завершения одного challenge, оба валидны одновременно.
3. **Оптимистичный ModsSection с мьютексом и снимками** — самый насыщенный гонками фронт-код; его логика (снапшот/откат/refetch-под-блокировкой/постфактум-заметка) — эталон для машины Sync-выборов.
4. **Escape/закрытие-семантика per-platform** (macOS: нативная шапка, Escape не закрывает, Cmd+W не во время игры) + dirty-настройки + идущие процессы — пересечение трёх независимых гейтов, сейчас размазанных по App/SettingsScreen/ConfirmDialog.
5. **Жизненный цикл WebGL-вьювера** (паузы по 4 независимым причинам: visible, focus, hidden, idle) — в нативном UI заменяется CPU-растером (SPEC §2.14), но «заморозка при игре» должна остаться инвариантом: renderer не должен будить цикл, пока игра работает.
6. **Каналы прогресса**: 4 Tauri-канала + 1 push + 1 CustomEvent — в новой архитектуре один типизированный поток событий акторов; миграционная карта: `launcher://progress`→Sync/Java-акторы, `java-progress`→Java, `update-progress`→Update, `data-directory-progress`→Ui/FS-операция, `stats-updated`→Net/Stats.
