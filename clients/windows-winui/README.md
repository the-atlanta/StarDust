# Stardust для Windows (WinUI 3)

Тонкий клиент ядра `stardust-core`: все данные и действия идут по gRPC.
Дизайн — макет «Stardust — лаунчер для Windows (WinUI 3)» и macOS-клиент.

## Сборка

```powershell
cargo build -p stardust-core
dotnet build clients/windows-winui/Stardust.sln -c Debug -p:Platform=x64
```

Нужны .NET SDK 8+ и protoc (через пакет Grpc.Tools).

## Запуск

Клиент подключается к `STARDUST_GRPC_ADDR` (по умолчанию `127.0.0.1:47627`).
Если ядра там нет, запускает `STARDUST_CORE_PATH` или `stardust-core.exe` рядом
с приложением. Демо-режим: запустить ядро с `STARDUST_DEMO_MODE=1`.

`StardustApp.exe --shots <папка>` сохраняет PNG всех экранов.

## Что есть

Главная, сборка, логи, карта, рейтинг, достижения, сервер, новости, аккаунт
(гардероб, стиль имени, привязка Telegram), настройки; поиск команд (Ctrl+K),
Ctrl+1…6 разделы, Ctrl+Enter играть, Ctrl+. стоп, уведомления.

## Чего пока нет

Трей, смена дизайна, смена ника и пароля, история крашей, обновление лаунчера.
