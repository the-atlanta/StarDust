# Googlebook / Chromebook клиент (Kotlin, Jetpack Compose)

- Платформа: Googlebook OS (десктопный Android, Material 3 Expressive) и Chromebook.
- Роль: нативный GUI-лаунчер для ноутбуков Google / Chromebook.
- Подключение: gRPC-клиент к ядру `core/` по localhost.
- Архитектура: APK-клиент; ядро - Linux-бинарь в Debian-терминале Googlebook OS
  (или встроено в APK как native lib - решается позже).
- Дизайн: [`docs/design/googlebook.md`](../../docs/design/googlebook.md).

```
clients/googlebook/
  settings.gradle.kts
  build.gradle.kts
  gradle/libs.versions.toml
  app/
    build.gradle.kts
    src/main/AndroidManifest.xml
    src/main/kotlin/dev/stardust/googlebook/
      MainActivity.kt
      ui/StardustApp.kt          # NavigationSuiteScaffold: bottom bar / rail / drawer
      ui/theme/                 # Material You + fallback Stardust
      ui/screens/               # Главная, Сборка, Сервер, Новости, Настройки
```

## Сборка

Нужны JDK 17+, Android SDK и Gradle 8.x. На машине, где создавался скелет,
их нет, поэтому сборка **не проверена**:

```sh
cd clients/googlebook
gradle :app:assembleDebug
```

Версии в `gradle/libs.versions.toml` - плейсхолдеры, обновить при первой сборке.

Сейчас: скелет UI (тема, адаптивная навигация, пустые экраны), без gRPC-клиента.

**Статус: отложено.** Скелет сохранён на будущее, работа приостановлена.
