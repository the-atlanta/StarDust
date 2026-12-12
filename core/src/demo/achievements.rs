//! Demo AchievementsService: весь датасет blazeandcave (1205) из
//! `achievements_metadata.json` (include_str!, парсинг один раз).
//! Locked/unlocked в демо детерминированно: FNV-1a(id) % 3 == 0 → unlocked.

use std::sync::OnceLock;

use serde::Deserialize;
use tonic::{Request, Response, Status};

use crate::proto::achievements_service_server::AchievementsService;
use crate::proto::{
    AchievementItem, AchievementRewardItem, AchievementsResponse, AchievementsSource,
    GetAchievementsRequest,
};

#[derive(Clone, Default)]
pub struct DemoAchievementsService {
    /// Папка данных: оттуда берём названия предметов скачанной игры.
    pub root: std::path::PathBuf,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RawItem {
    id: String,
    category: Option<String>,
    title_ru: Option<String>,
    description_ru: Option<String>,
    title_en: Option<String>,
    description_en: Option<String>,
    title_key: Option<String>,
    description_key: Option<String>,
    frame: Option<String>,
    tier: Option<String>,
    icon_item: Option<String>,
    hidden: Option<bool>,
    criteria_summary: Option<RawCriteria>,
    reward_items: Option<Vec<RawReward>>,
    reward_xp: Option<i64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RawCriteria {
    count: Option<i64>,
}

#[derive(Debug, Default, Deserialize, Clone)]
#[serde(default)]
struct RawReward {
    id: String,
    count: i64,
}

fn fixture() -> &'static Vec<AchievementItem> {
    static FIXTURE: OnceLock<Vec<AchievementItem>> = OnceLock::new();
    FIXTURE.get_or_init(|| {
        let raw: Vec<RawItem> =
            serde_json::from_str(include_str!("achievements_metadata.json")).unwrap_or_default();
        raw.iter().map(to_item).collect()
    })
}

fn fnv1a(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn tier_of(raw: &RawItem) -> String {
    raw.tier
        .as_deref()
        .filter(|t| !t.is_empty())
        .or(raw.frame.as_deref().filter(|f| !f.is_empty()))
        .unwrap_or("task")
        .to_string()
}

fn points_for_tier(tier: &str) -> i64 {
    match tier {
        "goal" => 2,
        "challenge" => 5,
        "super_challenge" => 20,
        "milestone" => 50,
        "hidden" => 0,
        "advancement_legend" => 500,
        _ => 1,
    }
}

fn color_for_tier(tier: &str) -> &'static str {
    match tier {
        "goal" => "#75E1FF",
        "challenge" => "dark_purple",
        "super_challenge" => "#FF2A2A",
        "milestone" => "yellow",
        "hidden" => "light_purple",
        "advancement_legend" => "gold",
        _ => "green",
    }
}

fn icon_for_category(category: &str) -> &'static str {
    match category {
        "adventure" => "compass",
        "animal" => "pawprint",
        "bacap" => "gift",
        "biomes" => "mountain.2",
        "building" => "building.columns",
        "challenges" => "trophy",
        "enchanting" => "sparkles",
        "end" => "moon.stars",
        "farming" => "leaf",
        "mining" => "hammer",
        "monsters" => "shield.slash",
        "nether" => "flame",
        _ => "star",
    }
}

fn pick_text<'a>(ru: &'a Option<String>, en: &'a Option<String>, key: &'a Option<String>, id: &'a str) -> String {
    ru.as_deref()
        .filter(|t| !t.is_empty())
        .or(en.as_deref().filter(|t| !t.is_empty()))
        .or(key.as_deref().filter(|t| !t.is_empty()))
        .unwrap_or(id)
        .to_string()
}

fn to_item(raw: &RawItem) -> AchievementItem {
    let hash = fnv1a(&raw.id);
    let unlocked = hash % 3 == 0;
    let tier = tier_of(raw);
    let category = raw.category.clone().unwrap_or_default();
    let reward_items: Vec<AchievementRewardItem> = raw
        .reward_items
        .clone()
        .unwrap_or_default()
        .into_iter()
        .map(|r| AchievementRewardItem { id: r.id, count: r.count, name: String::new() })
        .collect();
    let criteria_count = raw.criteria_summary.as_ref().and_then(|c| c.count).filter(|c| *c > 0);
    let (progress_current, progress_total) = match criteria_count {
        Some(total) => {
            let current = if unlocked { total } else { (hash % (total as u64)) as i64 };
            (Some(current), Some(total))
        }
        None => (None, None),
    };
    let reward_text = if reward_items.iter().any(|r| r.id.contains("elytra")) {
        "Элитра".to_string()
    } else if let Some(xp) = raw.reward_xp.filter(|xp| *xp > 0) {
        format!("+{xp} XP")
    } else if let Some(first) = reward_items.first() {
        first.id.clone()
    } else {
        String::new()
    };
    AchievementItem {
        id: raw.id.clone(),
        title: pick_text(&raw.title_ru, &raw.title_en, &raw.title_key, &raw.id),
        description: pick_text(&raw.description_ru, &raw.description_en, &raw.description_key, &raw.id),
        icon: icon_for_category(&category).to_string(),
        locked: !unlocked,
        hidden: tier == "hidden" || raw.hidden == Some(true),
        progress_current,
        progress_total,
        reward_text,
        category,
        unlocked_at: unlocked.then_some("2026-11-01T12:00:00Z".to_string()),
        frame: raw.frame.clone().filter(|f| !f.is_empty()).unwrap_or_else(|| "task".to_string()),
        points: Some(points_for_tier(&tier)),
        tier: tier.clone(),
        color: color_for_tier(&tier).to_string(),
        icon_item: raw.icon_item.clone().unwrap_or_default(),
        reward_xp: raw.reward_xp,
        reward_items,
    }
}

#[tonic::async_trait]
impl AchievementsService for DemoAchievementsService {
    async fn get_achievements(
        &self,
        _request: Request<GetAchievementsRequest>,
    ) -> Result<Response<AchievementsResponse>, Status> {
        Ok(Response::new(AchievementsResponse {
            items: {
                let mut items = fixture().clone();
                for reward in items.iter_mut().flat_map(|i| i.reward_items.iter_mut()) {
                    reward.name = crate::assets::game_files::item_name(&self.root, &reward.id);
                }
                items
            },
            source: AchievementsSource::Demo as i32,
            unavailable_reason: String::new(),
        }))
    }
}
