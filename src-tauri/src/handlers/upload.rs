use anyhow::Context;
use hashbrown::HashMap;
use log::{info, warn};
use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;
use std::time::Duration;
use tauri::{State, async_runtime::spawn_blocking, command};
use tokio::sync::Mutex;

use super::error::Result;
use crate::database::{Repository, models::InsertSyncLogsArgs, utils::compress_json};
use crate::models::{BossEvent, Encounter, EntityType};

const API_URL: &str = "https://api.snow.xyz";
static CLIENT: LazyLock<Client> = LazyLock::new(|| {
    Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .expect("could not create upload client")
});
type SupportedBosses = HashMap<String, Vec<String>>;
static BOSSES: Mutex<Option<SupportedBosses>> = Mutex::const_new(None);

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum UploadResult {
    Uploaded { id: String },
    Skipped { message: &'static str },
    Rejected { message: String },
    Unauthorized,
    Failed,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum UploadResponse {
    Uploaded { id: String },
    Duplicate { duplicate: String },
    Rejected { error: String },
}

#[command]
pub async fn check_access_token(access_token: String) -> Result<bool> {
    if access_token.is_empty() {
        return Ok(false);
    }
    let response = CLIENT
        .get(format!("{API_URL}/auth/validate"))
        .header("access_token", access_token)
        .send()
        .await
        .context("could not validate upload token")?;
    match response.status() {
        StatusCode::OK => Ok(true),
        StatusCode::UNAUTHORIZED => Ok(false),
        status => Err(anyhow::anyhow!("could not validate upload token: {status}").into()),
    }
}

async fn supported_boss(boss: &str, difficulty: &str) -> reqwest::Result<bool> {
    let mut cache = BOSSES.lock().await;
    if cache.is_none() {
        let bosses = CLIENT
            .get(format!("{API_URL}/logs/upload/bosses"))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        *cache = Some(bosses);
    }
    Ok(cache
        .as_ref()
        .and_then(|list| list.get(boss))
        .is_some_and(|difficulties| {
            difficulties.is_empty() || difficulties.iter().any(|d| d == difficulty)
        }))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct UploadBody {
    #[serde(flatten)]
    encounter: Encounter,
    #[serde(skip_serializing_if = "Option::is_none")]
    boss_events: Option<BossEvents>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BossEvents {
    boss_npc_ids: Vec<u32>,
    events: Vec<BossEvent>,
}

fn upload_body(
    repository: &Repository,
    id: i32,
    mut encounter: Encounter,
) -> anyhow::Result<Vec<u8>> {
    // The API only stores the basic cast timestamps and aggregate skill stats.
    for entity in encounter.entities.values_mut() {
        for skill in entity.skills.values_mut() {
            skill.skill_cast_log.clear();
        }
    }

    let boss_events = match repository.get_boss_timeline(id, encounter.last_combat_packet) {
        Ok(Some(timeline))
            if timeline.version == 1
                && !timeline.invalid
                && !timeline.interrupted
                && !timeline.bosses.is_empty()
                && !timeline.events.is_empty() =>
        {
            // Keep duplicate NPC IDs because events reference bosses by index.
            Some(BossEvents {
                boss_npc_ids: timeline.bosses.iter().map(|boss| boss.npc_id).collect(),
                events: timeline.events,
            })
        }
        Ok(_) => None,
        Err(error) => {
            warn!("could not load boss events for encounter {id}: {error}");
            None
        }
    };
    compress_json(&UploadBody {
        encounter,
        boss_events,
    })
}

#[command]
pub async fn upload_log(
    repository: State<'_, Repository>,
    id: i32,
    access_token: String,
    refresh_supported_bosses: bool,
) -> Result<UploadResult> {
    // The first log in a forced batch can be skipped before checking boss support.
    if refresh_supported_bosses {
        *BOSSES.lock().await = None;
    }
    let reader = repository.inner().clone();
    let encounter = spawn_blocking(move || reader.get_encounter(&id.to_string()))
        .await
        .context("upload query task failed")?
        .with_context(|| format!("could not load encounter {id} for upload"))?;
    if !encounter.boss_only_damage {
        return Ok(UploadResult::Skipped {
            message: "Boss only damage not enabled for this log",
        });
    }
    let difficulty = encounter.difficulty.as_deref().unwrap_or_default();
    if !encounter.cleared
        || matches!(difficulty, "" | "Solo" | "Matching")
        || encounter
            .entities
            .values()
            .filter(|e| e.entity_type == EntityType::Player)
            .count()
            > 8
    {
        return Ok(UploadResult::Skipped {
            message: "Log not supported for upload",
        });
    }

    let boss = encounter.current_boss_name.clone();
    match supported_boss(&boss, difficulty).await {
        Ok(false) => {
            return Ok(UploadResult::Skipped {
                message: "Boss not supported for upload",
            });
        }
        Err(error) => warn!("failed to check upload support: {error}"),
        Ok(true) => {}
    }

    let reader = repository.inner().clone();
    let body = spawn_blocking(move || upload_body(&reader, id, encounter))
        .await
        .context("upload compression task failed")??;
    send_upload(repository.inner().clone(), id, &boss, access_token, body).await
}

async fn send_upload(
    repository: Repository,
    id: i32,
    boss: &str,
    access_token: String,
    body: Vec<u8>,
) -> Result<UploadResult> {
    let response = CLIENT
        .post(format!("{API_URL}/logs/upload"))
        .header("access_token", access_token)
        .header("Content-Encoding", "gzip")
        .header("Content-Type", "application/json")
        .body(body)
        .send()
        .await
        .with_context(|| format!("couldn't upload encounter {id} ({boss})"))?;
    let status = response.status();
    if status == StatusCode::UNAUTHORIZED {
        warn!("couldn't upload encounter {id} ({boss}) - invalid access token");
        return Ok(UploadResult::Unauthorized);
    }
    if !status.is_success() && status != StatusCode::BAD_REQUEST {
        let message = response.text().await.unwrap_or_default();
        warn!("couldn't upload encounter {id} ({boss}) - {status}: {message}");
        return Ok(UploadResult::Failed);
    }

    let response = response
        .json::<UploadResponse>()
        .await
        .with_context(|| format!("invalid upload response for encounter {id} ({boss})"))?;
    let result = match response {
        UploadResponse::Uploaded { id: upstream } => {
            info!("uploaded encounter {id} ({boss}) upstream: {upstream}");
            UploadResult::Uploaded { id: upstream }
        }
        UploadResponse::Duplicate { duplicate } => {
            info!("duplicate encounter {id} ({boss}) using existing upstream: {duplicate}");
            UploadResult::Uploaded { id: duplicate }
        }
        UploadResponse::Rejected { error } => {
            warn!("couldn't upload encounter {id} ({boss}) - error: {error}");
            UploadResult::Rejected { message: error }
        }
    };
    let sync = InsertSyncLogsArgs {
        encounter: id,
        upstream: match &result {
            UploadResult::Uploaded { id } => id.clone(),
            _ => "0".to_owned(),
        },
        failed: matches!(result, UploadResult::Rejected { .. }),
    };
    spawn_blocking(move || repository.insert_sync_logs(sync))
        .await
        .context("upload sync task failed")??;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Database;
    use crate::models::{EncounterEntity, Skill, SkillCast, SkillHit};
    use flate2::read::GzDecoder;
    use serde_json::{Value, json};

    #[test]
    fn upload_keeps_damage_buckets_and_cast_totals_but_drops_detailed_hits() {
        let mut encounter = Encounter::default();
        let mut player = EncounterEntity::default();
        player.damage_stats.damage_per_second = vec![0, 500];
        player.skills.insert(
            42,
            Skill {
                cast_log: vec![100],
                total_damage: 500,
                skill_cast_log: vec![SkillCast {
                    timestamp: 100,
                    last: 180,
                    hits: vec![SkillHit {
                        timestamp: 180,
                        damage: 500,
                        ..Default::default()
                    }],
                }],
                ..Default::default()
            },
        );
        encounter.entities.insert("Player".into(), player);
        let mut legacy = EncounterEntity::default();
        legacy.damage_stats.dps_average = vec![80, 120];
        legacy.damage_stats.dps_rolling_10s_avg = vec![50, 90];
        encounter.entities.insert("Legacy".into(), legacy);

        let database = Database::memory("1.14.0").unwrap();
        let body = upload_body(&database.create_repository(), 1, encounter).unwrap();
        let payload: Value = serde_json::from_reader(GzDecoder::new(&body[..])).unwrap();
        let stats = &payload["entities"]["Player"]["damageStats"];
        assert_eq!(stats["damagePerSecond"], json!([0, 500]));
        assert!(stats.get("dpsAverage").is_none());
        assert!(stats.get("dpsRolling10sAvg").is_none());
        let old_stats = &payload["entities"]["Legacy"]["damageStats"];
        assert!(old_stats.get("damagePerSecond").is_none());
        assert_eq!(old_stats["dpsAverage"], json!([80, 120]));
        assert_eq!(old_stats["dpsRolling10sAvg"], json!([50, 90]));
        let skill = &payload["entities"]["Player"]["skills"]["42"];
        assert_eq!(skill["castLog"], json!([100]));
        assert_eq!(skill["totalDamage"], 500);
        assert_eq!(skill["skillCastLog"], json!([]));
    }
}
