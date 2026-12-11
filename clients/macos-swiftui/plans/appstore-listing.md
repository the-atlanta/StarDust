# Stardust: пути дистрибуции macOS (App Store vs прямая нотаризация)

Статус: план и подготовка метаданных. Регистрация/сабмит в App Store Connect
не выполнялись (нет аккаунта и доступа) — это документ для решения, а не обещание прохождения ревью.

## Факт по Prism Launcher (прецедент)

- В Mac App Store Prism Launcher **нет**: поиск iTunes Search API
  (`itunes.apple.com/search?term=Prism%20Launcher&entity=macSoftware&country=us`, 2026-12-09)
  возвращает 36 результатов, среди которых Prism Launcher отсутствует
  (единственное совпадение по подстроке — несвязанная игра PRISMFALL).
- Распространяется напрямую: `prismlauncher.org/download` → GitHub Releases,
  артефакты `PrismLauncher-macOS-<ver>.dmg` / `.zip` (проверено на релизе 12.0.0 —
  DMG 44 МБ и ZIP 42 МБ; источник: GitHub API `repos/PrismLauncher/PrismLauncher/releases/latest`).
- Обновления — встроенная проверка новых релизов (не механизм Mac App Store).

Вывод из прецедента: Minecraft-лаунчер, спавнящий JVM и играющий в песочнице-qua,
живёт без App Store. Регистрация в App Store для нашей интеграции **не обязательна**.

## Три пути для Stardust

### А. Mac App Store (регистрация в App Store Connect + ревью)

Требует: Apple Developer Program ($99/год), App Store Connect, полная метадата,
прохождение App Review. Ключевые правила (цитаты из App Review Guidelines,
developer.apple.com/app-store/review/guidelines/):

- **2.4.5(viii)**: «Apps distributed via the Mac App Store … may not use deprecated
  or optionally installed technologies (**such as Java**)».
- **2.4.5(iv)**: «They may not download or install standalone apps, kexts, **additional
  code**, or resources to add functionality or significantly change the app from
  what we see during the review process.»
- **2.5.2**: «Apps should be self-contained in their bundles, and may not read or
  write data outside the designated container area, nor may they **download, install,
  or execute code** which introduces or changes features or functionality of the app,
  including other apps.» (исключение — только обучающие приложения с полностью
  открытым исходным кодом внутри приложения.)
- **2.4.5(i)** sandbox по macOS File System Documentation; **(ii)** самодостаточный
  бандл, без установки кода в shared locations; **(iii)** без автозапуска и без
  процессов, продолжающих работу после выхода пользователя без его согласия;
  **(vii)** обновления только через Mac App Store.
- **2.1(a)**: демо-доступ для ревью (демо-аккаунт или утверждённый демо-режим,
  бэкенд должен быть жив во время ревью).

Что это значит для Stardust именно: лаунчер по своей природе скачивает Minecraft,
моды (JAR = исполняемый код) и рантайм Java и спавнит JVM-процесс. Это прямо
попадает под 2.4.5(iv)/(viii) и 2.5.2 в формулировках Apple. Обходные варианты
(бандлить JRE внутрь приложения) не снимают запрет на Java из 2.4.5(viii) и
добавляют sandbox-проблемы JIT у HotSpot. Прецедент рынка это подтверждает:
ни Prism Launcher, ни другие Minecraft-лаунчеры в Mac App Store не представлены.

### Б. Прямая нотаризованная дистрибуция (модель Prism) — рекомендуемый основной путь

- Developer ID Application сертификат (тот же Apple Developer Program) →
  подпись + notarization (`notarytool`) → DMG/ZIP на сайте/GitHub Releases.
- Sandbox можно **не включать** (Prism-модель): данные лаунчера лежат в обычном
  `data_dir`, JVM спавнится свободно, загрузка модов/рантайма — без конфликтов
  с 2.5.2 (правила App Review на нотаризацию не распространяются; Gatekeeper
  проверяет только подпись/нотаризацию и известное вредоносное ПО).
- Обновления своим механизмом: у нас уже есть подписанный `UpdateService`
  из слайса 6 ядра (тестовая пара ключей на момент разведки) — для продакшна
  нужна боевая пара ключей и канал релизов (GitHub Releases или свой хостинг).
- Hardened runtime нужен в обоих путях (уже включён в проекте).

### В. TestFlight

Только бета-тест внутри трека App Store (правило 2.2: беты — через TestFlight,
не в самом магазине). Для прямой дистрибуции TestFlight не нужен: пре-релизные
сборки раздаём нотаризованными DMG напрямую тестерам.

## Сравнение

| Критерий | Mac App Store | Прямая нотаризация (Prism) |
|---|---|---|
| Спавн Java/Minecraft | Запрет по 2.4.5(viii) «such as Java» + 2.5.2 на загрузку кода | Разрешён, sandbox не обязателен |
| Данные (data_dir, моды, рантаймы) | Только контейнер приложения + security-scoped закладки | Любые пути пользователя |
| Обновления | Только через App Store (2.4.5(vii)) | Свои (у нас есть подписанный UpdateService) |
| Ревью | Полное App Review, демо-режим для бэкенда (2.1a) | Только нотаризация (автопроверка) |
| Регистрация | App Store Connect + $99/год | Developer ID (та же программа) |
| Видимость в магазине | Есть (категория Games) | Нет (сайт/GitHub) |

**Рекомендация по доказательствам:** основной путь — прямая нотаризованная
дистрибуция по модели Prism Launcher. Mac App Store — опциональная ветка
на будущее, только если/когда запуск игры перестанет требовать внешний JVM
и загружаемый код (сегодня это не так), либо при специальном согласовании с Apple.

## Метаданные листинга (готовы для обоих путей, честные формулировки)

- Название: **Stardust** (30 символов — с запасом; уникальность не проверена в Connect).
- Подзаголовок: «Minecraft launcher for macOS» / RU «Лаунчер Minecraft для macOS».
- Категория: Games (основная) — для App Store; для прямой дистрибуции не применимо.
- Описание (факт по текущему приложению, RU):
  «Stardust — родной macOS-лаунчер на SwiftUI поверх локального ядра Stardust (gRPC).
  Управление сборкой и модами по профилям, просмотр логов с поиском и Regex,
  карта сервера, новости. Требуется локальное ядро Stardust; в демо-режиме всё
  работает на локальных данных.»
- Ключевые слова (честно, без чужих брендов): minecraft, launcher, mods, macos, swiftui.
- Скриншоты (уже сняты, `out/fixes/`, `out/home-variants/`): home mainline
  (variant20), news-detail, logs с подсветкой, settings. Для App Store нужны
  2880×1800 или 2560×1600 — переснять в полном размере окна перед сабмитом
  (текущие кадры 1118×758 — только для внутреннего сравнения).
- Возрастной рейтинг: анкета честно (мультяшное фэнтези-насилие внутри Minecraft —
  это контент игры, не лаунчера; в анкете указывать по факту вложенной игры).
- Privacy: приложение не собирает данные о пользователе за пределами локального
  ядра и macOS (`PrivacyInfo.xcprivacy` в бандле: UserDefaults CA92.1, без трекинга).

## Sandbox-разбор текущего приложения

Сейчас в проекте: `ENABLE_APP_SANDBOX=YES`, hardened runtime `YES`,
entitlements: `app-sandbox`, `network.client`, `files.user-selected.read-only`.

| Требование | Сейчас | Для App Store | Для прямой нотаризации |
|---|---|---|---|
| Sandbox | Включён | Обязателен (2.4.5i) | Не нужен; можно снять для спавна JVM |
| Данные вне контейнера | data_dir настраивается ядром (env) | Только контейнер + закладки | Как сейчас |
| Спавн Java | Не реализован в клиенте (ядро) | Блокер 2.4.5(viii)/2.5.2 | Разрешён |
| Загрузка кода (моды/рантайм) | Дизайн ядра | Блокер 2.5.2/2.4.5(iv) | Разрешена |
| Автообновление | Подписанный UpdateService (слайс 6) | Запрещено вне MAS (2.4.5vii) | Свой канал — ок |
| Сеть | network.client есть | Требуется для gRPC-ядра и карты (WKWebView) | Не требуется формально |

Итог одной строкой: технически приложение сегодня ближе к прямой нотаризованной
модели; App Store-трек упирается не в оформление, а в само существо лаунчера
(Java + загружаемый код), что прямо названо в правилах.

## Интеграция с приложением Games как у Prism

Проверено на этой машине (2026-12-09) по установленному Prism Launcher:

- `/Applications/Prism Launcher.app` (bundle `org.prismlauncher.PrismLauncher`)
  содержит `LSApplicationCategoryType = public.app-category.games` в Info.plist.
- Именно через категорию LaunchServices приложение Games подхватывает лаунчер
  в свою Library («Your Games»): регистрация в App Store и Game Center для этого
  не нужна, достаточно быть установленным приложением с категорией Games.
- Инстансы Prism (`~/Library/Application Support/PrismLauncher/instances/*`) —
  обычные папки, `.app`-бандлов на инстансы нет (проверено `find`): в Games
  виден сам лаунчер одной карточкой, а не каждая сборка/инстанс по отдельности.

Что нужно нам: у Stardust категория уже стоит —
`LSApplicationCategoryType = public.app-category.games` в
`Sources/StardustMac/Resources/Info.plist`. После установки в /Applications
приложение Games подхватит Stardust автоматически, без App Store Connect
и без Game Center SDK. Отдельные карточки на каждую сборку (если понадобятся)
потребовали бы генерировать `.app`-бандлы на сборку в ~/Applications —
Prism этого не делает, и мы не планируем без отдельного решения.
