# crash-ai/ - AI-разбор крашей (Python, uv)

- Роль: анализ client/server crash reports и сторонних модов через
  OpenAI-совместимый `chat/completions`.
- Вход: лог, crash report, окружение, список модов, optional-выборы.
- Выход: вердикт `{summary, cause, suggestion, severity, model}`.
- В old_source это был Rust-крейт `crash-ai`; поведение и схема вердикта
  описаны в `docs/OLD_SOURCE_REVIEW.md`.

## Команды

```sh
cd crash-ai
uv sync          # окружение по pyproject.toml + uv.lock
uv run crash-ai  # запуск
```

Сейчас: база - uv-проект (`src/stardust_crash_ai/`), логики ещё нет.
