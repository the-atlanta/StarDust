# yggdrasil/ - Yggdrasil-сервис (Elixir)

Отдаёт Yggdrasil/sessionserver API по HTTP+JSON для `authlib-injector`
(Minecraft-клиент и сервер). Данными владеет Rust-бэкенд `server/`:
Elixir только читает/отдаёт и держит join-сессии.

## Стек (по плану)

Elixir, Phoenix или Plug + Bandit, Ecto (Postgres), `argon2_elixir`,
`:public_key` (RSA-SHA1), ETS для join-сессий.

## Эндпоинты (ожидаемые)

`/authserver/authenticate`, `/refresh`, `/validate`, `/invalidate`,
`/sessionserver/session/minecraft/join`, `/hasJoined`, `/profile`,
`/minecraft/profile`, textures (скины/плащи).

Сейчас: заглушка (только README). Mix-проект не создан.
