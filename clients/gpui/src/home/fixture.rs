//! Режим фикстуры для сравнения с оригиналом (только debug): вместо ядра
//! состояния приходят строками JSON в stdin (`tools/design-compare/matrix`),
//! после отрисовки в stdout уходит `ready <id>`.

use std::io::{BufRead, Write};
use std::sync::Mutex;
use std::time::Instant;

use serde_json::Value;

use super::*;
use crate::core_link::news::Post;
use crate::core_link::profile::{Badge, Gradient};
use crate::core_link::{Java, LinkStatus, Manifest, Mod, ServerInfo, Session};

static PENDING: Mutex<Option<Value>> = Mutex::new(None);

pub(crate) fn enabled() -> bool {
    crate::env_gate::var("STARDUST_GPUI_FIXTURE").is_some()
}

pub(crate) fn pending() -> bool {
    PENDING.lock().is_ok_and(|p| p.is_some())
}

pub(crate) fn listen() {
    std::thread::spawn(|| {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if let (Ok(value), Ok(mut slot)) = (serde_json::from_str::<Value>(&line), PENDING.lock()) {
                *slot = Some(value);
            }
        }
        std::process::exit(0);
    });
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

fn number(v: &Value) -> Option<u32> {
    v.as_u64().and_then(|n| u32::try_from(n).ok())
}

fn list(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

fn choice(id: String, name: String, m: &Value, optional: bool) -> Mod {
    Mod {
        path: format!("mods/{id}.jar"),
        id,
        name,
        enabled: m["enabled"].as_bool().unwrap_or(true),
        present: true,
        optional,
        version: String::new(),
        description: text(&m["description"]),
        size_bytes: m["size"].as_u64(),
    }
}

impl HomeView {
    /// Поворот модели перетаскиванием - той же математикой, что и мышью.
    fn fixture_spin(&mut self, spin: &Value, window: &mut Window) {
        static TURNED: Mutex<bool> = Mutex::new(false);
        let Ok(mut turned) = TURNED.lock() else { return };
        if !spin.is_object() && !*turned {
            return;
        }
        let now = Instant::now();
        let base = skin::animation_pose(skin::AnimationKind::Show, 0., skin_backend::BASE_YAW);
        self.viewer.yaw = skin_backend::BASE_YAW;
        self.viewer.phi = 90.;
        if spin.is_object() {
            let by = |k: &str| spin[k].as_f64().unwrap_or(0.) as f32;
            self.viewer.on_drag_start(0., 0., now);
            self.viewer.on_drag_move(by("dx"), by("dy"), now);
            self.viewer.on_drag_end(now);
        }
        *turned = spin.is_object();
        let yaw = base.yaw + self.viewer.yaw - skin_backend::BASE_YAW;
        let frame = super::lifecycle::turned_frame(&self.texture, self.model, self.cape.as_ref(), yaw, 90. - self.viewer.phi);
        let _ = window.drop_image(std::mem::replace(&mut self.first_frame, frame));
    }

    /// Скин из файла вместо кеша: модель classic, как в подмене оригинала.
    fn fixture_skin(&mut self, path: &str, window: &mut Window) {
        static LAST: Mutex<String> = Mutex::new(String::new());
        let Ok(mut last) = LAST.lock() else { return };
        if *last == path {
            return;
        }
        let Some(texture) = std::fs::read(path).ok().and_then(|png| SkinTexture::from_png(&png)) else {
            eprintln!("fixture skin not loaded: {path}");
            return;
        };
        *last = path.to_string();
        self.texture = texture;
        self.model = SkinModel::Classic;
        self.cape = None;
        self.avatar = skin::render_avatar(&self.texture);
        let frame = first_frame(&self.texture, self.model, None);
        let _ = window.drop_image(std::mem::replace(&mut self.first_frame, frame));
    }

    pub(crate) fn apply_fixture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = PENDING.lock().ok().and_then(|mut p| p.take()) else { return };
        let mut state = CoreState { link: LinkStatus::Up, ..CoreState::default() };
        let uuid = "a9de8c4221e94a38a4a0b4b80ceb81cf".to_string();
        state.session = Some(Session {
            authenticated: true,
            username: text(&f["nick"]),
            profile_id: uuid.clone(),
            banned: false,
        });
        state.telegram_linked = f["telegram"].as_bool();
        state.account.uuid = uuid;
        state.account.is_admin = f["admin"].as_bool();
        state.account.playtime_secs = f["playtime"].as_u64();
        state.account.last_joined_at = f["lastJoined"].as_str().map(str::to_string);
        if let Some(id) = number(&f["badge"]["id"]).map(|n| n as i32) {
            let b = &f["badge"];
            state.account.badge = Some(id);
            state.account.badges = vec![Badge { id, emoji: text(&b["emoji"]), label: String::new(), color: text(&b["color"]) }];
        }
        if let Some(id) = number(&f["gradient"]["id"]).map(|n| n as i32) {
            let g = &f["gradient"];
            state.account.gradient = Some(id);
            state.account.gradients = vec![Gradient { id, label: String::new(), start: text(&g["colorStart"]), end: text(&g["colorEnd"]) }];
        }
        state.manifest = Some(Manifest { mc_version: "26.2".into(), loader: "fabric".into(), ..Manifest::default() });
        let mut mods: Vec<Mod> = list(&f["mods"]["list"])
            .map(|m| choice(text(&m["modId"]), text(&m["name"]), m, true))
            .collect();
        let total = f["mods"]["total"].as_u64().unwrap_or(0) as usize;
        for i in mods.len()..total {
            mods.push(choice(format!("base{i}"), format!("base{i}"), &Value::Null, false));
        }
        state.content = Some(mods.clone());
        state.mods = Some(mods);
        state.packs = Some(Vec::new());
        state.memory_mb_setting = 4096;
        state.java_provider = Some("temurin".into());
        state.java_list = Some(Vec::new());
        state.java = Some(Java { ready: false, vendor: String::new(), major: 25, path: String::new(), cve_warning: None, version_string: String::new(), source: String::new() });
        state.data_dir = Some("C:\\data".into());
        let s = &f["server"];
        state.server = ServerInfo {
            online: s["online"].as_bool(),
            ping_ms: number(&s["ping"]),
            players: number(&s["players"]),
            max_players: number(&s["max"]),
            player_names: list(&s["sample"]).map(text).collect(),
        };
        state.news = Some(list(&f["news"]).map(|p| Post {
            id: p["id"].as_i64().unwrap_or(0),
            title: text(&p["title"]),
            markdown: text(&p["markdown"]),
            author: text(&p["authorName"]),
            pinned: p["pinned"].as_bool().unwrap_or(false),
            created_at: text(&p["createdAt"]),
        }).collect());

        let screen = text(&f["screen"]);
        self.open(match screen.as_str() {
            "news" => Screen::News,
            "build" => Screen::Build(0),
            "settings" => Screen::Settings(SettingsSection::Game),
            "settings-interface" => Screen::Settings(SettingsSection::Interface),
            "settings-account" => Screen::Settings(SettingsSection::Account),
            "settings-about" => Screen::Settings(SettingsSection::About),
            _ => Screen::Main,
        }, cx);
        self.players_open = screen == "players";
        self.onboarding = false;
        self.dialog = None;
        self.accent_open = false;
        self.developer_mode = false;
        self.prefs.skin3d = true;
        self.prefs.auto_update = true;
        self.animations_on = false;
        // У оригинала в подмене новость не прочитана.
        self.news_seen = None;
        self.prefs.memory_mb = 4096;
        self.prefs.theme = usize::from(f["theme"] == "amoled");
        self.prefs.accent = usize::from(f["accent"] == "gold");
        self.apply_appearance(cx);
        self.profile = Profile::from_core(&state);
        self.state = state;
        self.prefill_name(cx);
        if let (Some(w), Some(h)) = (number(&f["size"][0]), number(&f["size"][1])) {
            window.resize(gpui::size(px(w as f32), px(h as f32)));
        }
        if let Some(path) = f["skinPath"].as_str() {
            self.fixture_skin(path, window);
        }
        // Оригинал получает лица игроков всегда (get_player_skin подмены).
        {
            let face = Arc::new(self.avatar.bytes.clone());
            let names = self.profile.server.player_names.clone();
            self.state.extras.avatars = names.into_iter().map(|n| (n, face.clone())).collect();
        }
        self.fixture_spin(&f["spin"], window);
        super::fixture_input::apply(&f, window);
    }
}
