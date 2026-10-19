# Спайк 002: реальный мод A/B — Java vs Rust→JVM (rcj) на серверном клее

**Дата:** 2026-10-19 · **Статус:** в работе
**Гипотеза:** реальный серверный мод StarDust — в основном клей к JVM API
(события NeoForge, HTTP, конфиг), а не вычисления; на такой нагрузке цена
rcj (спайк 001: ×624 на CPU-bound) может оказаться терпимой.

## Версии и исходники

- **Сторона A:** `/home/nika/stardust-ref/stardust-mod`, git `d7cb658`
  («feat: ветка Fabric Loader в рантайме лаунчера»), мод `stardust-mod` 0.4.9.
  В репозитории **нет gradle.properties** — версии объявлены в `build.gradle`:
  NeoForge **21.1.234** (Minecraft **1.21.1**), плагин `net.neoforged.moddev`
  2.0.78, Java toolchain 21.
- **Сторона B:** `side-b/` — Java-шим `stardust_rs` (тот же NeoForge 21.1.234)
  + Rust-ядро `stardust_core` (rcj, pinned nightly из `cargo jvm setup`).
- **JDK:** Temurin 21.0.12.1+1 (из спайка 001).
- **Стенд:** NeoForge dedicated server 21.1.234, `online-mode=false`,
  `eula=true`, мир прегенерирован один раз и копируется в каждый прогон.
  Мок auth-server: `mock_server.py` (python http.server, лог в JSONL).

## Сабсет стороны B (что реализовано)

1. join/quit телеметрия (PlayerLoggedIn/Out → Rust-счётчики + [+]/[-] в чат);
2. chat-listener (ServerChatEvent → cancel → rebroadcast `[name] text`, счётчик в Rust);
3. загрузка конфига `config/stardust-server.properties` (Rust, тот же файл/ключи, что у A);
4. HTTP POST телеметрии `{players, tps, mspt}` на `POST {auth-url}/api/server/telemetry`
   каждые 300 тиков, асинхронно (очередь + поток в Rust), формулы mspt/tps
   идентичны fallback-ветке A (Spark на стенде нет).

Не входит в сабсет B (и почему): TAB-интеграция (нет TAB на стенде), бейджи/градиенты
(Component-API — JVM-only), клиентские миксины, crash-reporter. Это сознательное
сужение до серверного телеметрического ядра.

## Находка: миксины из rcj

- rcj имеет `#[jvm::annotation("...", ...)]` — аннотации **уровня класса**
  работают (`side-b/mixin-test`: `@Mixin(PlayerList.class)` на struct компилируется).
- Аннотации **уровня метода макрос не принимает**: попытка повесить
  `@Inject(...)` на метод impl-блока падает с
  `error: #[jvm::annotation] requires a Rust struct` (см. вывод в `side-b/mixin-test/build.log`).
- Следствие: mixin-handler'ы из чистого rcj невозможны. Паттерн — шим:
  точки входа (методы с @Inject, @Mod-класс, слушатели событий) остаются на Java,
  тела делегируют в Rust-ядро через `org.rustlang.runtime.symbols.*` (плоские
  no_mangle extern "C" функции; строки — `Utf8View.fromJavaString`).
- Для серверного сабсета миксины вообще не понадобились: join/quit/chat/тик
  покрываются шиной событий NeoForge. (В A есть PlayerListMixin — гашение
  ванильных join/leave-сообщений; в B без миксина эти сообщения видны.
  На замеры не влияет, косметика.)

## HTTP из Rust под rcj

`std::net::TcpStream` работает (проба `side-b/probe`: POST на мок вернул 200,
см. `stand/probe-telemetry.log`). HTTP/1.1 клиент написан вручную на std
(`rust-core/src/http.rs`), таймаут 10с как у A. Только http:// (мок локальный;
TLS из rcj не проверялся — за пределами спайка).

## Замеры (заполняется по ходу)

TBD
