//! Рантайм машины: журнал + координаты осей + replay при старте.
//!
//! Координаты типизируются параметрически (`auth::Coord` и т.п. из
//! сгенерированного кода), чтобы рантайм не зависел от stardust-graph
//! (он build-time, SPEC §2.5): машине нужен лишь мост строка <-> координата.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::clock::{Clock, Entropy};
use crate::journal::{Journal, JournalError, Replay};

/// Ось рантайма: имя, initial, текущая координата.
pub struct AxisState {
    /// Имя оси как в KDL (`auth`).
    pub id: String,
    /// Имя initial-координаты (холодный старт).
    pub initial: String,
    /// Текущая координата (имя состояния).
    pub coord: String,
}

impl AxisState {
    pub fn new(id: &str, initial: &str) -> Self {
        AxisState {
            id: id.to_string(),
            initial: initial.to_string(),
            coord: initial.to_string(),
        }
    }
}

/// Ошибка рантайма.
#[derive(Debug)]
pub enum MachineError {
    Journal(JournalError),
    /// Событие, которому нет ребра из текущей координаты (ручной вызов,
    /// не из типстейтов) — обнаруживается в рантайме, не компиляции.
    UnknownTransition { axis: String, from: String, event: String },
}

impl std::fmt::Display for MachineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MachineError::Journal(e) => write!(f, "{e}"),
            MachineError::UnknownTransition { axis, from, event } => {
                write!(f, "ось {axis}: нет перехода из {from} по событию {event}")
            }
        }
    }
}

impl std::error::Error for MachineError {}

impl From<JournalError> for MachineError {
    fn from(e: JournalError) -> Self {
        MachineError::Journal(e)
    }
}

/// Машина в рантайме: оси + журнал + seams. Типстейты — наверху
/// (generated.rs / stardust-core), здесь — честная runtime-координата
/// для журнала, телеметрии и IPC.
pub struct Machine {
    dir: PathBuf,
    pub journal: Journal,
    /// Оси в порядке объявления (стабильный вывод status/telemetry).
    axes: Vec<AxisState>,
    pub clock: Arc<dyn Clock>,
    pub entropy: Arc<dyn Entropy>,
}

/// Итог старта машины.
pub struct Boot {
    pub replay: Replay,
}

impl Machine {
    /// Открыть машину в data-dir: replay журнала, восстановление координат.
    ///
    /// `axis_ids` — пары (id, initial) по всем осям, в порядке объявления.
    pub fn boot(
        dir: &Path,
        axis_ids: &[(String, String)],
        clock: Arc<dyn Clock>,
        entropy: Arc<dyn Entropy>,
    ) -> Result<(Machine, Boot), MachineError> {
        let (journal, replay) = Journal::open(dir)?;
        let mut axes = Vec::with_capacity(axis_ids.len());
        for (id, initial) in axis_ids {
            let mut state = AxisState::new(id, initial);
            if let Some(coord) = replay.coord_of(id) {
                state.coord = coord.to_string();
            }
            axes.push(state);
        }
        Ok((Machine { dir: dir.to_path_buf(), journal, axes, clock, entropy }, Boot { replay }))
    }

    /// Текущая координата оси.
    pub fn coord(&self, axis: &str) -> Option<&str> {
        self.axes.iter().find(|a| a.id == axis).map(|a| a.coord.as_str())
    }

    /// Снимок всех осей в порядке объявления (для IPC `status`).
    pub fn snapshot(&self) -> Vec<(String, String)> {
        self.axes.iter().map(|a| (a.id.clone(), a.coord.clone())).collect()
    }

    /// Совершить переход: intent (fsync) -> вернуть IntentToken для эффекта
    /// -> ack после эффекта. Типстейт-вариант (M2+) скроет токен внутри
    /// ребра-метода; ручной путь — для IPC/тестов.
    ///
    /// `#[must_use]` на токене: потерянный переход виден в журнале как
    /// хвост без продолжения (SPEC §2.6).
    #[must_use = "переход без ack — орфанный intent; журнал его увидит"]
    pub fn begin_transition(
        &mut self,
        axis: &str,
        event: &str,
        to: &str,
    ) -> Result<Transition<'_>, MachineError> {
        let id = self.journal.intent(&*self.clock, &*self.entropy, axis, event, to)?;
        Ok(Transition { machine: self, intent_id: id, axis: axis.to_string(), to: to.to_string() })
    }

    pub fn data_dir(&self) -> &Path {
        &self.dir
    }
}

/// Незавершённый переход: держит ссылку на машину до ack.
/// Drop без commit = орфанный intent в журнале (штатно при крахе;
/// подозрительно в живом процессе — видно по pending()).
pub struct Transition<'m> {
    machine: &'m mut Machine,
    intent_id: String,
    axis: String,
    to: String,
}

impl Transition<'_> {
    /// Подтвердить переход после эффекта: ack (fsync) + сдвиг координаты.
    pub fn commit(self) -> Result<(), MachineError> {
        self.machine.journal.ack(&*self.machine.clock, &*self.machine.entropy, &self.intent_id)?;
        let axis = self
            .machine
            .axes
            .iter_mut()
            .find(|a| a.id == self.axis)
            // axis валидирован в begin_transition: begin не создаёт
            // Transition для несуществующей оси.
            .expect("ось существует: Transition создаётся только из begin_transition");
        axis.coord = self.to.clone();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::test_seams::{TestClock, TestEntropy};
    use std::sync::Arc;

    fn axes() -> Vec<(String, String)> {
        vec![
            ("auth".to_string(), "Unauthenticated".to_string()),
            ("sync".to_string(), "NoManifest".to_string()),
            ("game".to_string(), "Idle".to_string()),
            ("update".to_string(), "Unchecked".to_string()),
        ]
    }

    fn tempdir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("stardust-machine-test-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn boot_restores_coordinates_after_kill() {
        let dir = tempdir("boot");
        let clock = Arc::new(TestClock::at(1_000));
        let entropy = Arc::new(TestEntropy::new());

        // Первая жизнь: два перехода.
        {
            let (mut m, _boot) = Machine::boot(&dir, &axes(), clock.clone(), entropy.clone()).expect("boot");
            m.begin_transition("auth", "StoredValid", "Authed").expect("begin").commit().expect("commit");
            m.begin_transition("game", "LaunchRequested", "BuildingPlan").expect("begin").commit().expect("commit");
            // «kill -9»: drop без чистого выхода.
        }

        // Вторая жизнь: replay восстанавливает координаты.
        let (m, boot) = Machine::boot(&dir, &axes(), clock, entropy).expect("reboot");
        assert_eq!(m.coord("auth"), Some("Authed"));
        assert_eq!(m.coord("game"), Some("BuildingPlan"));
        assert_eq!(m.coord("sync"), Some("NoManifest"));
        assert_eq!(m.coord("update"), Some("Unchecked"));
        assert!(boot.replay.orphaned_intents.is_empty());
    }

    #[test]
    fn uncommitted_transition_is_orphaned_but_restored() {
        let dir = tempdir("orphan-boot");
        let clock = Arc::new(TestClock::at(1_000));
        let entropy = Arc::new(TestEntropy::new());

        {
            let (mut m, _boot) = Machine::boot(&dir, &axes(), clock.clone(), entropy.clone()).expect("boot");
            let t = m.begin_transition("game", "LaunchRequested", "BuildingPlan").expect("begin");
            // Крах между intent и ack: токен выброшен без commit.
            drop(t);
        }

        let (m, boot) = Machine::boot(&dir, &axes(), clock, entropy).expect("reboot");
        assert_eq!(boot.replay.orphaned_intents.len(), 1);
        assert_eq!(m.coord("game"), Some("BuildingPlan"));
    }
}
