//! Главный экран лаунчера Stardust.
//!
//! Повторяет `old_source/launcher/src/components/MainScreen.tsx` и
//! относящиеся к нему классы `styles.css`: titlebar 38px, шапка с
//! аккаунтом, hero-сетка `220px + остальное`, карточки
//! «Статистика / Сервер / Сборка» и кнопка Play.
//!
//! Все данные приходят из ядра (core_link), демо-значений нет.
//! Тяжёлые статичные слои (аврора, модель скина, лицо, свечение) - готовые
//! изображения `img()`; покадрово анимируются только дешёвые элементы.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{
    canvas, div, ease_in_out, ease_out_quint, img, linear_color_stop, linear_gradient, point,
    prelude::*, px, relative, Animation, AnimationExt, AnyElement, Context, FocusHandle, FontWeight,
    Image, MouseButton, MouseDownEvent, MouseMoveEvent, ObjectFit, ScrollDelta, ScrollWheelEvent, Render, RenderImage,
    SharedString, Window,
};

use crate::{
    aurora,
    components::{ghost_button, glass_card, icon_button},
    logs::LogsView,
    core_link::{Command, CoreLink, CoreState},
    frame_stats,
    motion,
    profile::{self, Profile},
    skin::{self, SkinModel, SkinTexture},
    skin_backend::{self, Backend, FrameCache, Viewer},
    theme,
};

// ── Состояние кнопки Play ──────────────────────────────────────────


/// Какой экран показан в окне.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    Main,
    Settings(SettingsSection),
    News,
    /// Вкладка экрана сборки.
    Build(usize),
    /// Вкладка кастомизации: скин, ник.
    Customize(usize),
}

/// Настройки UI; память дополнительно зеркалит настройки ядра.
pub(crate) struct Prefs {
    pub memory_mb: u32,
    pub theme: usize,
    pub accent: usize,
    pub skin3d: bool,
    pub auto_update: bool,
    pub model_choice: usize,
}

/// Разделы настроек (как в оригинальном SettingsScreen.tsx).
#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsSection {
    Game,
    Interface,
    Account,
    Logs,
    About,
}

impl SettingsSection {
    const ALL: [SettingsSection; 5] = [
        SettingsSection::Game,
        SettingsSection::Interface,
        SettingsSection::Account,
        SettingsSection::Logs,
        SettingsSection::About,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Game => "Игра",
            Self::Interface => "Интерфейс",
            Self::Account => "Аккаунт",
            Self::Logs => "Логи",
            Self::About => "О лаунчере",
        }
    }
}

pub struct HomeView {
    screen: Screen,
    /// Скролл страницы настроек (tracked handle, состояние между кадрами).
    settings_scroll: gpui::ScrollHandle,
    animations_on: bool,
    /// Тоггл «Developer mode» в настройках (сохраняется в конфиг приложения).
    developer_mode: bool,
    prefs: Prefs,
    /// Открыт просмотрщик логов внутри раздела «Логи».
    logs_open: bool,
    players_open: bool,
    logs: gpui::Entity<LogsView>,
    core: CoreLink,
    login: login::LoginForm,
    account: account::AccountForm,
    /// Выбранный, но ещё не отправленный PNG: (имя файла, содержимое).
    picked_skin: Option<(String, Vec<u8>)>,
    from_license: bool,
    license: gpui::Entity<crate::input::TextInput>,
    keep_synced: bool,
    /// Выбор бейджа и градиента, пока не сохранён.
    nick_choice: Option<(Option<i32>, Option<i32>)>,
    crashes_open: bool,
    /// Первый запуск: экран выбора «Красиво / Экономно».
    onboarding: bool,
    /// `created_at` последнего прочитанного поста (файл `gpui-news-seen.txt`).
    news_seen: Option<String>,
    /// Hex-поле своего акцента.
    custom_input: gpui::Entity<crate::input::TextInput>,
    /// Открытый диалог поверх экрана (подтверждение, Java, обновление).
    dialog: Option<dialogs::Dialog>,
    /// Текст последнего разбора краша, чья карточка уже закрыта.
    crash_card_dismissed: String,
    /// Фильтр вкладки «Моды»; фильтр вкладок шейдеров/ресурс-паков.
    mod_search: gpui::Entity<crate::input::TextInput>,
    pack_search: gpui::Entity<crate::input::TextInput>,
    /// Путь к своей Java (поле при провайдере "custom").
    java_path: gpui::Entity<crate::input::TextInput>,
    java_path_seeded: bool,
    /// Раскрыта ли палитра своего акцента.
    accent_open: bool,
    state: CoreState,
    skin_applied: Option<Arc<crate::core_link::Skin>>,
    profile: Profile,
    texture: SkinTexture,
    model: SkinModel,
    cape: Option<skin::CapeTexture>,
    viewer: Viewer,
    frame_cache: FrameCache,
    /// Персонаж был в последнем кадре - нужен следующий.
    skin_visible: bool,
    first_frame: Arc<RenderImage>,
    reference_frame: Option<Arc<RenderImage>>,
    avatar: Arc<Image>,
    glow: Arc<Image>,
    /// То же свечение без размытия: так его показывает оригинал без анимаций.
    glow_still: Arc<Image>,
    aurora: Option<Arc<Image>>,
    /// Ширина окна последнего кадра: по ней считаются колонки сеток.
    view_width: f32,
    /// Фоновая регистрация шрифта Minecraft запускается один раз.
    fonts_requested: bool,
    /// Счётчик отрисованных кадров: шрифт грузим после первого кадра.
    render_count: u32,
    /// Время последнего взаимодействия: через `idle_timeout` бесконечные
    /// анимации замирают (как пауза вьюера в оригинале), кадры не запрашиваются.
    last_activity: Instant,
    idle_timeout: Duration,
    focus_account: FocusHandle,
    focus_settings: FocusHandle,
    focus_logout: FocusHandle,
    focus_news: FocusHandle,
    focus_customize: FocusHandle,
    focus_play: FocusHandle,
    focus_map: FocusHandle,
    focus_members: FocusHandle,
    focus_build: FocusHandle,
}

pub(crate) mod account;
pub(crate) mod transition;
#[cfg(not(target_os = "macos"))]
mod titlebar;
pub(crate) mod fixture;
// Без фичи ввода нет: кадр сразу объявляется готовым.
#[cfg_attr(not(feature = "fixture-input"), path = "fixture_ready.rs")]
mod fixture_input;
mod memory_slider;
pub(crate) mod onboarding;
pub(crate) mod accent_picker;
pub(crate) mod dialog_parts;
pub(crate) mod dialog_update;
pub(crate) mod dialogs;
pub(crate) mod appearance;
pub(crate) mod crash_card;
pub(crate) mod open_folder;
pub(crate) mod login;
pub(crate) mod markdown;
pub(crate) mod nick;
pub(crate) mod players;
pub(crate) mod skin_form;
pub(crate) mod skin_pick;
pub(crate) mod news;
pub(crate) mod play;
pub(crate) mod sync;
pub(crate) mod lifecycle;
pub(crate) mod chrome;
pub(crate) mod settings;
pub(crate) mod developer;
pub(crate) mod page;
pub(crate) mod screens;
pub(crate) mod mod_list;
pub(crate) mod section_account;
pub(crate) mod section_game;
pub(crate) mod section_main;
pub(crate) mod ui;
pub(crate) mod skin_viewer;
pub(crate) mod cards;
pub(crate) mod detail_cards;
pub(crate) mod play_button;
pub(crate) mod render;
pub(crate) mod helpers;
pub(crate) use play::*;
pub(crate) use lifecycle::first_frame;
pub(crate) use helpers::*;
