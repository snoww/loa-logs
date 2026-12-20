use serde::{Deserialize, Serialize};

/// Local recording. All times are milliseconds from fight start. A boss's index
/// in this recording identifies one instance, even when names or NPC IDs repeat.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BossTimeline {
    pub version: u8,
    pub bosses: Vec<BossTrack>,
    pub interrupted: bool,
    pub invalid: bool,
    /// (time, phase transition code)
    pub transitions: Vec<(u32, i32)>,
}

impl Default for BossTimeline {
    fn default() -> Self {
        Self {
            version: 1,
            bosses: Vec::new(),
            interrupted: false,
            invalid: false,
            transitions: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BossTrack {
    pub npc_id: u32,
    pub max_hp: i64,
    pub hp_bars: u32,
    pub owner_index: Option<u32>,
    pub first_seen: u32,
    pub last_seen: u32,
    pub death: Option<u32>,
    pub removal: Option<u32>,
    /// (time, HP excluding shields, activity)
    pub hp: Vec<(u32, i64, u8)>,
    /// (time, new maximum HP) after the initial max_hp
    pub max_hp_changes: Vec<(u32, i64)>,
    /// (time, raw skill ID)
    pub casts: Vec<(u32, u32)>,
    pub shields: Vec<BossShield>,
    /// (last hit time in ms, total positive shield damage observed that second)
    /// Damage is recorded per actor and cannot be attributed to an individual effect.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shield_damage: Vec<(u32, i64)>,
}

/// One shield application. A missing initial balance means it was unknown.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BossShield {
    pub effect_id: u32,
    pub applied: u32,
    pub initial: Option<u64>,
    /// (time, remaining balance)
    pub updates: Vec<(u32, u64)>,
    pub removed: Option<u32>,
    pub reason: Option<u8>,
}

/// A bounded view of one damaged actor, sent only with live encounter updates.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveBoss {
    pub index: u32,
    pub npc_id: u32,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub guardian: Option<bool>,
    pub hp_bars: u32,
    pub first_seen: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner_index: Option<u32>,
    pub max_hp: i64,
    pub hp: Vec<(u32, i64, u8)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub death: Option<u32>,
    /// (time, previous HP, new HP) of the last significant rise at a stable maximum.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rise: Option<(u32, i64, i64)>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub casts: Vec<(u32, u32)>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub shields: Vec<LiveBossShield>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_shield_damage: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveBossShield {
    pub effect_id: u32,
    pub applied: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub initial: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub balance: Option<u64>,
}
