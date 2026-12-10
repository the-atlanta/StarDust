//! Demo AchievementsService: фикстура вкладки достижений для дизайна
//! (живой сервер/мод ещё не отдают достижения — см. live-стаб в
//! `services::achievements`).

use tonic::{Request, Response, Status};

use crate::proto::achievements_service_server::AchievementsService;
use crate::proto::{
    AchievementItem, AchievementsResponse, AchievementsSource, GetAchievementsRequest,
};

#[derive(Clone, Default)]
pub struct DemoAchievementsService;

fn item(
    id: &str,
    title: &str,
    description: &str,
    icon: &str,
    locked: bool,
    hidden: bool,
    progress: Option<(i64, i64)>,
    reward_text: &str,
    category: &str,
    unlocked_at: Option<&str>,
) -> AchievementItem {
    AchievementItem {
        id: id.to_string(),
        title: title.to_string(),
        description: description.to_string(),
        icon: icon.to_string(),
        locked,
        hidden,
        progress_current: progress.map(|(current, _)| current),
        progress_total: progress.map(|(_, total)| total),
        reward_text: reward_text.to_string(),
        category: category.to_string(),
        unlocked_at: unlocked_at.map(str::to_string),
    }
}

pub fn fixture_items() -> Vec<AchievementItem> {
    vec![
        item("story/root", "Аккуратно внутрь", "Съешь что-нибудь", "fork.knife", false, false, None, "+10 XP", "story", Some("2026-11-01T12:00:00Z")),
        item("story/mine_stone", "Камень по камню", "Добыть камень киркой", "hammer", false, false, None, "+15 XP", "crafting", Some("2026-11-01T12:05:00Z")),
        item("crafting/table", "Верстак в деле", "Скрафтить верстак", "wrench.and.screwdriver", false, false, None, "+20 XP", "crafting", Some("2026-11-01T12:07:00Z")),
        item("crafting/pickaxe_iron", "Железный друг", "Сделать железную кирку", "hammer.fill", false, false, None, "+50 XP", "crafting", Some("2026-11-01T12:20:00Z")),
        item("crafting/diamond", "Блестит!", "Найти алмазы", "diamond", false, false, None, "+200 XP", "crafting", Some("2026-11-01T12:40:00Z")),
        item("farming/bread", "Хлеб насущный", "Выпечь хлеб", "leaf", false, false, None, "+25 XP", "farming", Some("2026-11-01T13:00:00Z")),
        item("farming/farm_plot", "Фермер-новичок", "Обработать землю мотыгой", "sprout", true, false, Some((3, 10)), "+40 XP", "farming", None),
        item("exploration/sail", "Попутный ветер", "Проплыть на лодке 1000 блоков", "sailboat", true, false, Some((420, 1000)), "+80 XP", "exploration", None),
        item("exploration/village", "Гость деревни", "Найти деревню жителя", "house", false, false, None, "+60 XP", "exploration", Some("2026-11-02T09:00:00Z")),
        item("nether/enter", "Горячо", "Войти в Незер", "flame", true, false, None, "+150 XP", "nether", None),
        item("nether/fortress", "Крепость Незера", "Найти крепость незера", "building.columns", true, false, Some((0, 1)), "+300 XP", "nether", None),
        item("end/enter", "Край света", "Войти в Край", "moon.stars", true, true, None, "+500 XP", "end", None),
        item("end/dragon", "Срази дракона", "Убить дракона Края", "bird", true, true, None, "Элитра", "end", None),
        item("end/elytra_flight", "В полёт!", "Пролететь 5000 блоков на элитре", "paperplane", true, true, Some((1200, 5000)), "+1000 XP", "end", None),
        item("adventure/kill_mob", "Охотник", "Убить 100 враждебных мобов", "sword", true, false, Some((37, 100)), "+120 XP", "adventure", None),
    ]
}

#[tonic::async_trait]
impl AchievementsService for DemoAchievementsService {
    async fn get_achievements(
        &self,
        _request: Request<GetAchievementsRequest>,
    ) -> Result<Response<AchievementsResponse>, Status> {
        Ok(Response::new(AchievementsResponse {
            items: fixture_items(),
            source: AchievementsSource::Demo as i32,
            unavailable_reason: String::new(),
        }))
    }
}
