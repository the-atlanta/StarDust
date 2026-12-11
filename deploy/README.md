# deploy/ - развёртывание

- Роль: Docker Compose, nginx/reverse proxy, окружения и инструкции для серверов Stardust.
- В old_source: Compose с PostgreSQL 17, auth-server, admin-server, telegram-bot,
  admin-web, website и Squid (egress-прокси), внешний reverse proxy + TLS,
  автодеплой на master через SSH.
- В перезапуске состав сервисов переписывается под новый стек
  (`core`, `server`, `telegram`, `crash-ai`, `admin-web`, `web`, `yggdrasil`).

Сейчас: заглушка, конфигурации ещё не написаны.
