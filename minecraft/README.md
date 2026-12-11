# minecraft/ - интеграция с Minecraft

Три части:

| Каталог | Язык | Роль |
| --- | --- | --- |
| `mod-kotlin/` | Kotlin | Мод: тонкая обёртка над Fabric API |
| `jvm-logic/` | Rust (→ JVM) | Логика мода, вызывается из Kotlin-обёртки |
| `auth-injector/` | Scala | Yggdrasil auth injector (HTTP+JSON) |

## Контекст

В old_source мод был на NeoForge (MC 1.21.1, Java 21) плюс Fabric-вариант
(MC 26.x, Java 25). В новом проекте выбран Fabric API + Kotlin-обёртка.

## Открытые вопросы

- Целевая версия Minecraft и Java.
- Клиент и dedicated server - один мод или два артефакта.
- Как мод общается с ядром: напрямую по gRPC из JVM или через файлы/локальный сокет.
