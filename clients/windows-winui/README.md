# Windows-клиент (WinUI 3)

- Платформа: Windows 10 1809+ / Windows 11, x64.
- Роль: нативный GUI-лаунчер; тонкий UI над ядром `core/` по gRPC.
- Стек: C# / .NET 8, WinUI 3 (Windows App SDK), CommunityToolkit.Mvvm,
  Microsoft.Extensions.DependencyInjection.
- Подключение: `Grpc.Net.Client`, `Google.Protobuf`, `Grpc.Tools`.

## Что лежит в каталоге

```
clients/windows-winui/
  Stardust.sln
  StardustClient/                  библиотека без UI (net8.0)
    Models/                        CoreVersion, LauncherSettings(+Patch),
                                   LauncherLogEntry, LauncherBackendException
    ILauncherBackend.cs            контракт операций ядра для UI
    GrpcLauncherBackend.cs         gRPC к http://127.0.0.1:47627 (plaintext)
    MockLauncherBackend.cs         память + примеры логов для разработки и тестов
  StardustApp/                     приложение WinUI 3
    MainWindow.xaml                NavigationView (6 разделов) + Frame + InfoBar
    ViewModels/ShellViewModel.cs   CommunityToolkit.Mvvm: [ObservableProperty],
                                   [RelayCommand], ILauncherBackend через DI
    Views/                         Home, Build, Server, News, Logs, Settings
  StardustClient.Tests/            xUnit: семантика патча и примеры логов
```

Контракт общий, а не скопированный: `StardustClient.csproj` линкует
`stardust/core/v1/core.proto` из корневого `proto/` через `Grpc.Tools`
(`GrpcServices="Client"`). Сгенерированные protobuf-типы остаются внутри
библиотеки; UI получает обычные C#-модели.

## Сборка и запуск (Windows)

Требования:

- Windows 10 1809+ или Windows 11, x64;
- Visual Studio 2022 (17.8+) с рабочей нагрузкой «Разработка классических
  приложений .NET» и компонентом WinUI / Windows App SDK C# Templates
  («Средства разработки приложений Windows»);
- .NET 8 SDK.

```powershell
cd clients\windows-winui
dotnet restore Stardust.sln
dotnet build Stardust.sln -c Debug
```

Запуск:

- в Visual Studio: открыть `Stardust.sln`, сделать `StardustApp` стартовым
  проектом и нажать F5;
- из консоли после сборки (путь зависит от конфигурации):

```powershell
.\StardustApp\bin\x64\Debug\net8.0-windows10.0.19041.0\win-x64\StardustApp.exe
```

Флаги:

```powershell
StardustApp.exe          # живой режим: подключается к ядру на 127.0.0.1:47627
StardustApp.exe --mock   # демо без ядра: MockLauncherBackend
```

Без запущенного ядра приложение не падает: ошибка подключения показывается
в InfoBar с кнопкой «Повторить».

Тесты (проект `net8.0`, не требует Windows-специфичных API):

```powershell
dotnet test StardustClient.Tests\StardustClient.Tests.csproj
```

## Режимы и данные

- В live-режиме подключены версия, health, чтение и обновление настроек.
- RPC логов в контракте пока нет: `GrpcLauncherBackend.GetLogsAsync` честно
  бросает `NotSupportedException`, а страница логов показывает сообщение,
  а не поддельные строки.
- Память, Java и прокси на странице настроек - локальные предпочтения клиента:
  контракт ядра описывает лишь анимации, динамические цвета и старый дизайн.
- Данные сборки, модов, сервера и новостей - демонстрационные, пока у ядра
  нет соответствующих сервисов.

## Что НЕ проверено

WinUI 3 собирается и запускается только на Windows. Этот scaffold написан на
macOS (x86_64), где нет ни `dotnet`, ни C#-тулчейна, поэтому он **не собирался
и не запускался**. Проверено только статически: пространства имён, привязки
`x:Bind` к свойствам `ShellViewModel`/`ModItem`/`NewsItem`, ссылки csproj и
правдоподобность версий NuGet-пакетов. Версии пакетов нужно восстановить и
зафиксировать (lock-файлы или централизованное управление версиями) при первой
сборке на Windows.
