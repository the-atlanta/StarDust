//! Выбор PNG скина и отправка его через ядро.

use super::*;
use crate::core_link::profile::AccountAction;

impl HomeView {
    pub(crate) fn pick_skin(&mut self, cx: &mut Context<Self>) {
        if super::fixture::enabled() {
            return;
        }
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Выбрать PNG".into()),
        });
        cx.spawn(async move |weak, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let Ok(png) = std::fs::read(&path) else { return };
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            weak.update(cx, |this, cx| {
                this.picked_skin = Some((name, png));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn save_skin(&mut self, cx: &mut Context<Self>) {
        if let Some((_, png)) = self.picked_skin.take() {
            let slim = self.prefs.model_choice == 1;
            self.core.send(Command::Account(AccountAction::UploadSkin { png, slim }));
            cx.notify();
        }
    }
}
