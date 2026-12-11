# Stardust GPUI-клиент

Кросс-платформенный fallback-клиент Stardust на [GPUI](https://gpui.rs) 0.2.2
(Zed's GPU-accelerated UI framework). Тонкий UI: только представление,
без бизнес-логики и сети.

В этом проходе: **главный экран старого дизайна** по эталону
(`old_source/launcher/src/components/MainScreen.tsx`, `TitleBar.tsx`,
`Aurora.tsx`, `SkinViewer3D.tsx`, `FaceAvatar.tsx`, `MinecraftNickname.tsx`,
`SvgIcon.tsx` и `styles.css`) и **скин-вьюер с двумя бэкендами рендера**.

## Запуск

```sh
cargo run -p stardust-gpui
# проверки
DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo check -p stardust-gpui
DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test  -p stardust-gpui
```

`DEVELOPER_DIR` нужен, если `xcode-select` указывает на Command Line Tools:
GPUI собирает Metal-шейдеры через `xcrun metal`.

## Переменные окружения

| Переменная | Смысл |
| --- | --- |
| `STARDUST_GPUI_SKIN` | путь к PNG скина (64×64 или legacy 64×32 - конвертируется) |
| `STARDUST_GPUI_SKIN_MODEL` | `classic` (по умолчанию) или `slim` (руки 3px) |
| `STARDUST_GPUI_SKIN_BACKEND` | `optimized` (по умолчанию) или `reference` |
| `STARDUST_GPUI_SKIN_CACHE_DIR` | каталог кеша скинов |
| `STARDUST_GPUI_CAPE` | PNG плаща 64×32 |
| `STARDUST_GPUI_PROFILE_JSON` | профиль игрока (JSON из кешей старого лаунчера) |
| `STARDUST_GPUI_FRAME_STATS=1` | печать p50/p80/p99 времени `render()` каждые 5с |
| `STARDUST_GPUI_IDLE_SECS` | пауза анимаций в простое (по умолчанию 3с) |
| `STARDUST_GPUI_STARTUP_PROBE=1` | печать этапов старта |

Порядок выбора текстуры скина: `STARDUST_GPUI_SKIN` → последний скин из
диск-кеша → встроенный `DEFAULT_SKIN`.

**Каталог кеша:** `STARDUST_GPUI_SKIN_CACHE_DIR` → `STARDUST_DATA_DIR/skin-cache` →
`~/Library/Application Support/com.stardust.launcher/skin-cache` (на Linux -
`$XDG_DATA_HOME/stardust/skin-cache`). Ключ - FNV-1a хеш содержимого PNG,
указатель последнего скина - файл `last`.

## Рендер: два бэкенда

- **ReferenceBackend** (`reference`) - эталон: программная изометрическая
  растеризация настоящей текстуры по текселям (`src/skin.rs`), перспектива
  fov 55, скелетная поза (руки/ноги/голова/тело), шляпа, плащ, slim/classic.
  Перерисовывается каждый кадр.
- **OptimizedBackend** (`optimized`) - НЕ псевдо-3D: тот же reference-рендер,
  но с точным кешем кадров (LRU 16). Ключ - квантованная поза: вид анимации,
  фаза на сетке 30 fps, yaw с шагом 1°, присед/мах. Попадание в кеш отдаёт
  ровно тот кадр, который нарисовал бы reference, поэтому бэкенды
  попиксельно идентичны (проверено диффом: 0.000% пикселей с дельтой >8).
  Пауза при простое >3с и потере фокуса, кап 30 fps.

Взаимодействие: drag мышью вращает модель с инерцией, двойной клик -
присед, переход Play в «Игра запущена» - мах рукой.

Статичные слои (аврора, свечение площадки, лицо аватара) - тоже запечённые
изображения (`img()`), а не сотни `paint_path` на кадр. Шрифт Minecraft
грузится через `cx.text_system().add_fonts`, SVG-иконки - через `AssetSource`.

## Проверка совпадения с оригиналом

Артефакты: `tools/design-compare/out/skin-diff/` (heatmap и side-by-side),
`tools/design-compare/out/report*/`.

```sh
cd tools/design-compare
STARDUST_GPUI_IDLE_SECS=0 \
STARDUST_GPUI_SKIN=... STARDUST_GPUI_SKIN_MODEL=slim \
STARDUST_GPUI_PROFILE_JSON=... \
node capture/capture-new.mjs --out out/new --settle 2500
```

Поза замораживается `STARDUST_GPUI_IDLE_SECS=0` (анимации замирают сразу),
поэтому кадры детерминированы.

Текущие цифры (1100×700, скин пользователя slim, профиль из кешей):

| Метрика | Было | Стало |
| --- | --- | --- |
| MAE optimized↔original (весь кадр) | 28.4 | 12.0 |
| MAE optimized↔original (скин-колонка) | 25.6 | 18.2 |
| MAE optimized↔original (Play) | 71.8 | 11.4 |
| MAE optimized↔reference (весь кадр) | 2.37 (19-кадровый атлас) | 0.0000 (точный кеш) |

Модель скина: bbox 109×222 при вьюере в (12,123) против 127×223 у оригинала;
верх/низ/центр совпадают (180/401 vs 179/401), ширина уже на 18px -
у @daidr сильнее перспектива и шире поза рук.

## Воспринимаемая загрузка

- Скин - в первом же кадре (без fade): измерение ROI-детектором ловит его в
  первом снимке после появления окна, т.е. задержка после окна ≈ 0 (цифра
  0.44с в старом замере - латентность самого `screencapture`, ~0.38с).
- Аврора растеризуется в половинном разрешении и кешируется на диск по
  размеру окна: в debug старт до окна упал с ~2.3с до ~0.8с (in-process probe).
- Каскад входа главного экрана сокращён с ~0.82с до ~0.30с (180ms + задержки
  0/40/80/120).
- Остаток старта (release, in-process): шрифты ~0.38с + пол GPUI/Metal
  ~0.43-0.65с (замерен на пустом окне) + первый кадр ~0.06с.

## Ограничения GPUI 0.2.2 (с доказательствами)

- **backdrop-blur**: нет фильтра фона для элемента. Единственный blur - тень
  (`BoxShadow.blur_radius`, `src/style.rs:313`) и `WindowBackgroundAppearance::Blurred`
  для всего окна на macOS (`NSVisualEffectView`, `src/platform/mac/window.rs`,
  около 1287) - он размывает рабочий стол за окном, а не соседний контент.
- **letter-spacing**: в `TextStyle` GPUI 0.2.2 нет такого поля
  (`src/style.rs`, `src/styled.rs`).
- **transform: scale()** для обычных элементов: `Style` не имеет transform;
  `Transformation` доступен только элементам с собственной отрисовкой
  (`Svg::with_transformation`, `src/elements/svg.rs`).
- **3D-вьюер**: оригинал использует WebGL2 (`@daidr/minecraft-skin-renderer`).
  GPUI не даёт WebGL; встраивание Metal/SceneKit теоретически возможно через
  публичный `HasWindowHandle` (`src/window.rs:4845`), но требует AppKit-интеграции.
  Вместо этого модель растеризуется из настоящей текстуры программно.
