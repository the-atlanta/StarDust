# skin-cli: headless-рендер игроков

Сборка и запуск (из корня репозитория, окна не открываются):

    DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo build --release -p skin-cli
    target/release/skin-cli render crates/skin-cli/examples/tsundere_solo.json --out OUT_DIR
    target/release/skin-cli sheet  SCENE.json --out sheet.png --count 8
    target/release/skin-cli check  SCENE.json   # пересечения частей тела по кадрам
    target/release/skin-cli bones               # все кости и их суставы

Выход - PNG-кадры (RGBA). Видео и звук кодирует вызывающий пайплайн.

## Эталоны и замеры

    target/release/skin-cli golden [--sheet sheet.png]   # сравнить с golden/ref
    target/release/skin-cli golden --update              # переписать эталоны (смотри лист глазами)
    target/release/skin-cli bench                        # таблица мс

Эталонные скины синтетические (генерируются кодом), сцены - golden/scenes.
Допуск: канал >8 не более чем у 0.5% пикселей (края MSAA на другом GPU).

## Сцена (JSON, пути относительно файла сцены)

    {"width":720,"height":1280,"fps":30,"duration":6.0,
     "background":[235,235,240,255],
     "camera":[{"t":0,"yaw":0,"pitch":0,"distance":50,"target":[0,16,0],"fov":55}],
     "actors":[{"skin":"a.png","cape":"cape.png","model":"slim","position":[0,0,0],"yaw":0,
       "clips":[{"clip":"stomp.sdanim","start":0,"end":1.4,"weight":1,"fade":0,"additive":false}]}]}

`background` можно опустить (прозрачный), `model` - тоже (определится по
текстуре). Клипы накладываются по порядку: поздний перекрывает затронутые
каналы с весом `weight`; `additive` прибавляет. Ключи камеры интерполируются.
Плащ симулируется как ткань, если задан `cape`; жёсткость ткани настраивается полями
актёра `cape_stiffness` (1 — по умолчанию, больше — плотнее держит форму и меньше болтается)
и `cape_wind` (1 — базовый ветер, 0 — без ветра).

Встроенные клипы и реакции: `"clip":"builtin:wave"` - idle (петля), wave, nod,
shake, cheer, sad, surprised, cross_arms. Внешний слой скина объёмный (стенки
по непрозрачным текселям).

## Позы (.sdpose)

`"clip":"pose:NAME"` - готовые позы (список: `skin-cli poses`); `"fade":0.3` даёт
плавный переход. Свой файл:
`{"name":"my","title":"Моя","bones":{"head":{"rot":[0,20,0]},"root":{"pos":[0,-6,0]}}}`.

## Пальцы и лицо

Пальцы выключены; `"fingers": true` у актёра или в разметке. Кости
finger1..4_l/r, thumb_l/r. Разметка - файл `<скин>.skinmarkup.json` рядом со скином:

    {"version":1,"fingers":true,"source":"my@4x.png",
     "face":{"eye_l":{"rect":[13,12,2,1],"cover":[10,10]},
             "mouth":{"rect":[11,14,2,1],"cover":[10,10],"inside":[9,11]}}}

Необязательные `"finger_rects":{"l":[5 штук [u,v,w,h]],"r":[...]}` (finger1..4,
большой) задают пальцам свои участки текстуры (рукав над ними не рисуется).

Координаты в сетке 64x64, rect - внутри передней грани головы (8..16). Черты:
eye_l/r, brow_l/r, mouth; _l - левая сторона персонажа (в текстуре справа).
cover - тексель кожи, которым закрывается черта (и веко); source - текстура 64*N.
Моргание: `builtin:blink` (или pos eyelid_* [0,0,0.14]); брови и рот двигаются
pos; открыть рот - pos mouth_open [0,-0.6,0.15]. Слой шляпы может закрывать лицо.

Лимиты сцены: до 4096x4096, 36000 кадров, 200 актёров.

## Анимация (.sdanim)

    {"name":"x","duration":1.2,"loop":false,"tracks":{
      "forearm_l":{"rot":[{"t":0,"v":[0,0,0]},{"t":0.18,"v":[-80,0,-40],"ease":"back"}]}}}

`t` - секунды; `rot` - Эйлер в градусах (X, затем Y, затем Z, оси родителя);
`pos` - сдвиг в пикселях модели; `ease`: linear, step, in, out, inout (по
умолчанию), back (перелёт), smooth (Catmull-Rom).

Оси: Y вверх, персонаж смотрит в +Z, его левая сторона +X. Для висящей руки или
ноги: отрицательный X - вперёд; положительный Z - в сторону +X. Колено сгибается
положительным X, локоть - отрицательным.

## Лицо: реакции для мема

Нужна разметка рядом со скином (для nikki.png она лежит в
`memes/tsundere/skins/nikki.skinmarkup.json`, сам PNG не менялся; плюс
`"model":"slim"`). Без разметки эти клипы ничего не делают.

| clip | что делает |
|---|---|
| `builtin:eyes_closed` | закрытые глаза (держится) |
| `builtin:puff_cheeks` | щёки надуваются за 0.18 с, румянец |
| `builtin:tsundere_face` | всё сразу: глаза, щёки, румянец, надутый ротик, злые брови |
| `builtin:blink` | моргание (петля) |

Пример на кросс-холде:
`{"clip":"builtin:tsundere_face","start":1.65,"end":3.0}`. Клип накладывается
после телесной анимации и трогает только кости лица.

Поля разметки для щёк и рта: `cheek_l/r {rect, cover, blush?}`, `pout {rect,
paint:[r,g,b]}`, `lash:[r,g,b]`.

## IK кистей и замок рук

Дорожки `ik_hand_l` / `ik_hand_r`: `pos` - где центр кисти (координаты модели,
относительно груди), `pole` - куда смотрит локоть. Плечо и предплечье решаются
сами, FK этих костей перекрывается (fade/weight смешивают).
`{"ik_hand_l":{"pos":[{"t":0,"v":[-1.8,19,6.2]}],"pole":[{"t":0,"v":[3,-3,0.3]}]}}`.
Дотянуться: не дальше 9 пикс. от плеча. Готовый замок: `builtin:cross_arms`
или `pose:arms_crossed` (head x arm пересечений нет).

## Кости

83 кости, полный список: `skin-cli bones`. Торс: root, hips, spine1-3, chest,
upper_chest, neck, neck2, head, jaw; волосы hair_{front,back,l,r} и _tip; cape.
На сторону (_l/_r): clavicle, shoulder, upperarm, upperarm_twist, elbow,
forearm, forearm_twist, hand, finger1-4 и _tip, thumb, thumb_tip, thigh,
thigh_twist, knee, shin, shin_twist, foot, toe; лицо: eyelid, brow, cheek,
blush; mouth, mouth_open, pout. shoulder/elbow/knee сами берут половину
поворота соседней кости (сглаживают сгиб).
