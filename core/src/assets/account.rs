//! Скин собственного аккаунта: он живёт на auth-сервере Stardust, а не у
//! Mojang (поиск по нику дал бы скин постороннего человека с тем же ником).

use super::*;

impl LiveAssets {
    /// `GET <auth>/api/skin/<uuid>` и `/api/cape/<uuid>`; 404 скина —
    /// у аккаунта он не задан.
    pub async fn account_skin(
        &self,
        auth_url: &str,
        profile_id: &str,
        head_only: bool,
    ) -> Result<SkinOutcome> {
        let id = Self::undashed_uuid(profile_id)?;
        let base = auth_url.trim_end_matches('/');
        let host = url::Url::parse(base)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .ok_or_else(|| invalid_input("assets.bad_auth_url"))?;
        let (mut png, model) = self
            .account_png(&host, format!("{base}/api/skin/{id}"))
            .await?
            .ok_or_else(|| not_found("assets.skin_missing"))?;
        if head_only {
            png = png::crop_head_png(&png)
                .ok_or_else(|| invalid_input("assets.head_crop_failed"))?;
        }
        let cape_png = self
            .account_png(&host, format!("{base}/api/cape/{id}"))
            .await
            .ok()
            .flatten()
            .map(|(bytes, _)| bytes);
        Ok(SkinOutcome { png, model, cape_png, source: AssetSource::Network })
    }

    async fn account_png(&self, host: &str, url: String) -> Result<Option<(Vec<u8>, SkinModel)>> {
        let response = self
            .backend_for(host)
            .execute(HttpRequest { method: "GET".to_string(), url, headers: vec![], body: None })
            .await?;
        if response.status == 404 {
            return Ok(None);
        }
        if response.status != 200 {
            return Err(crate::backend::classify_http_status(response.status, &response.headers));
        }
        let slim = response
            .headers
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case("x-skin-model") && v == "slim");
        let model = if slim { SkinModel::Slim } else { SkinModel::Classic };
        let bytes = collect_limited(response, MAX_TEXTURE_BYTES).await?;
        Ok(Some((bytes, model)))
    }
}
