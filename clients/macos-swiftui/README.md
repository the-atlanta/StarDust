# macOS-клиент (SwiftUI)

- Роль: нативный GUI-лаунчер Stardust, тонкий UI над ядром `core/` по gRPC.
- Основная сборка - `Stardust.xcodeproj` (генерируется XcodeGen из `project.yml`);
  `Package.swift` остаётся для быстрой сборки библиотеки и `swift run`.
- Deployment target приложения и пакета - **macOS 26.0** (macOS 16 не
  существует: Apple перешла с 15 сразу на 26). gRPC Swift 2 требует
  минимум macOS 15, так что граница 26 его покрывает; на хосте macOS 26.x
  сборка и тесты проходят при этой границе (проверено; при границе 14
  линкер ещё и предупреждал, что системная `libpcre2-8` собрана для 26.0).
  Следствие: рантайм-ветки `#available(macOS 15)` удалены как мёртвые.
- Дизайн: [`docs/design/macos.md`](../../docs/design/macos.md) - обычные
  средства macOS, без собственной палитры и 3D-просмотра скина, по HIG.

## Структура

```
clients/macos-swiftui/
  project.yml                  спецификация XcodeGen
  Stardust.xcodeproj           сгенерированный проект (не редактировать вручную)
  Package.swift                SwiftPM: библиотека + голый executable
  Sources/
    CPCRE2/                    системная библиотека PCRE2 (module map)
    StardustClient/            библиотека без SwiftUI
      Backend/                 LauncherBackend, GRPCLauncherBackend, MockLauncherBackend
      Models/                  LauncherBuild, CoreVersion, LauncherSettings, ошибки
      Logs/                    запись лога, LogQuery, PCRE2Pattern, ошибки поиска
      Support/                 локализация (String Catalog библиотеки)
      Resources/               Localizable.xcstrings (EN/RU)
      Generated/               SwiftProtobuf/gRPC-стабы из корневого proto/
    StardustMac/
      App/                     @main, команды, AppState (+ запуск, действия), настройки
      Navigation/              Route, RootView (NavigationSplitView)
      Features/                Home, Build, Server, News, Logs, Settings, MenuBar
      Sheets/                  Skin, Update, CrashHistory, Auth, CommandPalette, общий chrome
      Models/                  модели экранов и демо-данные
      Components/              тост
      Integration/             уведомления, буфер обмена, Finder
      Resources/               Info.plist, entitlements, Assets, Localizable.xcstrings
  Tests/
    StardustClientTests/       библиотека (общие с `swift test`)
    StardustMacTests/          тесты приложения (hosted by Stardust)
    StardustMacUITests/        UI smoke test
  Fixtures/                    стресс-логи (11 157 строк)
```

## Сборка и тесты

Требуется полный Xcode (`DEVELOPER_DIR`) и Homebrew PCRE2:

```sh
brew install pcre2 pkg-config
cd clients/macos-swiftui
export DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer

xcodegen generate
xcodebuild -project Stardust.xcodeproj -scheme StardustMac \
  -configuration Debug -destination 'platform=macOS' build
xcodebuild test -project Stardust.xcodeproj -scheme StardustMac \
  -destination 'platform=macOS'
```

Схема `StardustMac` запускает unit-тесты библиотеки и приложения. UI-тесты
вынесены в схему `StardustMacUITests`: им нужна интерактивная GUI-сессия и
разрешение автоматизации.

Быстрый путь через SwiftPM:

```sh
swift build
swift run StardustMac          # подключение к ядру на 127.0.0.1:47627
swift run StardustMac --mock   # демо без ядра
swift test
```

`swift run` запускает голый executable без `.app`-бандла: окно работает, но
уведомления, URL-схема и имя приложения доступны только в собранном бандле.
SwiftPM не компилирует String Catalog, поэтому в этом режиме строки остаются
английскими; приложение из Xcode локализовано (EN/RU).

## Проект Xcode

- `project.yml` - источник истины; `Stardust.xcodeproj` перегенерируется
  командой `xcodegen generate`.
- Цели: `StardustClient` (framework), `Stardust` (app, bundle id
  `com.stardust.launcher`), `StardustClientTests`, `StardustMacTests`,
  `StardustMacUITests`.
- `Stardust.app` содержит Info.plist с URL-схемой `stardust://`,
  `LSApplicationCategoryType`, `NSHighResolutionCapable`; entitlements -
  App Sandbox, сетевой клиент и чтение выбранных пользователем файлов;
  hardened runtime включён.
- Зависимости grpc-swift-2, grpc-swift-protobuf, grpc-swift-nio-transport и
  swift-protobuf объявлены в `project.yml` с теми же версиями, что и в
  `Package.swift`. Проект и пакет держат собственные `Package.resolved`,
  поэтому их версии могут отличаться в пределах разрешённого диапазона.

## Контракт и логи

Swift-стабы в `Sources/StardustClient/Generated/` получены из корневого
`proto/`. Для регенерации нужны `protoc`, `protoc-gen-swift` (SwiftProtobuf
1.39.0 или новее) и `protoc-gen-grpc-swift-2` (grpc-swift-protobuf 2.5.0 или
новее) в `PATH`; затем `sh scripts/generate-proto.sh`.

В живом режиме подключены версия, health и настройки. Сборка, игровые операции
и живые логи ещё не доступны по RPC. Демо-логи идут из `MockLauncherBackend`;
чтобы использовать большую фикстуру вместо короткого примера:

```sh
STARDUST_MOCK_LOG_FIXTURE="$PWD/Fixtures/stress-logs.ndjson" swift run StardustMac --mock
# или для .app:
open Stardust.app --args --mock
```

См. [формат и проверку фикстуры](Fixtures/README.md). Литеральный поиск не
различает регистр; в режиме PCRE2 регистр учитывается (добавь `(?i)`, если не
нужно).
