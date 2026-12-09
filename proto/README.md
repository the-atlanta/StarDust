# proto/ - контракт ядра

Единственный источник истины для общения между ядром (Rust gRPC-демон) и всеми клиентами.

```
proto/
  buf.yaml
  buf.gen.yaml
  stardust/core/v1/core.proto   # пакет stardust.core.v1
```

## Правила

- Поля только добавляются; номера и имена не переиспользуются.
- Ломающие изменения - только через новый пакет версии (`stardust.core.v2`).
- Клиенты не содержат бизнес-логики: только UI и вызовы ядра.

## Инструменты

- `buf` - lint, проверка breaking changes, генерация (см. план: buf + protoc).
- `buf lint` / `buf breaking --against '.git#branch=master'` / `buf generate`.

Генерация по языкам подключается в `buf.gen.yaml` по мере готовности клиентов.
