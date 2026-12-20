use anyhow::Result;
use flate2::Compression;
use flate2::write::GzEncoder;
use hashbrown::HashMap;
use semver::Version;
use serde::Serialize;
use std::cmp::{Ordering, max};
use std::collections::BTreeMap;
use std::io::Write;
use std::str::FromStr;

use crate::constants::{WINDOW_MS, WINDOW_S};
use crate::data::{ENGRAVING_DATA, GEM_SKILL_MAP};
use crate::database::sql_types::{CompressedJson, JsonColumn};
use crate::models::*;
use crate::utils::*;

pub const VERSION_1_13_5: Version = Version::new(1, 13, 5);

pub fn build_delete_encounters_query(ids_len: usize) -> String {
    let placeholders = std::iter::repeat_n("?", ids_len)
        .collect::<Vec<_>>()
        .join(",");
    format!("DELETE FROM encounter WHERE id IN ({})", placeholders)
}

pub fn build_sync_candidates_query(force_resync: bool) -> String {
    let upstream_condition = if force_resync { "= '0'" } else { "IS NULL" };
    format!(
        "
        SELECT id
        FROM encounter_preview
        LEFT JOIN sync_logs ON encounter_id = id
        WHERE cleared = true AND boss_only_damage = 1 AND upstream_id {}
          AND difficulty NOT IN ('', 'Solo', 'Matching')
        ORDER BY fight_start;
        ",
        upstream_condition
    )
}

pub fn prepare_get_encounter_preview_query(
    search: String,
    filter: SearchFilter,
) -> (Vec<String>, String, String) {
    let mut params = vec![];

    let join_clause = if search.len() > 2 {
        let escaped_search = search
            .split_whitespace()
            .map(|word| format!("\"{}\"", word.replace("\"", "")))
            .collect::<Vec<_>>()
            .join(" ");
        params.push(escaped_search);
        "JOIN encounter_search(?) ON encounter_search.rowid = e.id"
    } else {
        ""
    };

    params.push((filter.min_duration * 1000).to_string());

    let boss_filter = if !filter.bosses.is_empty() {
        let mut placeholders = "?,".repeat(filter.bosses.len());
        placeholders.pop(); // remove trailing comma
        params.extend(filter.bosses);
        format!("AND e.current_boss IN ({})", placeholders)
    } else {
        "".to_string()
    };

    let raid_clear_filter = if filter.cleared {
        "AND cleared = 1"
    } else {
        ""
    };

    let favorite_filter = if filter.favorite {
        "AND favorite = 1"
    } else {
        ""
    };

    let boss_only_damage_filter = if filter.boss_only_damage {
        "AND boss_only_damage = 1"
    } else {
        ""
    };

    let difficulty_filter = if !filter.difficulty.is_empty() {
        let is_extreme = filter.difficulty == "Extreme";
        params.push(filter.difficulty);
        if is_extreme {
            "AND INSTR(e.difficulty, ?) > 0"
        } else {
            "AND e.difficulty = ?"
        }
    } else {
        ""
    };

    let raids_only_filter = if filter.raids_only {
        "AND difficulty IS NOT NULL and difficulty != ''"
    } else {
        ""
    };

    let local_player_filter = if !filter.local_player.is_empty() {
        params.push(filter.local_player);
        "AND e.local_player = ?"
    } else {
        ""
    };

    let query = format!(
        "SELECT
    e.id,               -- 0
    e.fight_start,      -- 1
    e.current_boss,     -- 2
    e.duration,         -- 3
    e.difficulty,       -- 4
    e.favorite,         -- 5
    e.cleared,          -- 6
    e.local_player,     -- 7
    e.my_dps,           -- 8
    e.players,          -- 9
    le.spec,            -- 10
    le.support_ap,      -- 11
    le.support_brand,   -- 12
    le.support_identity,-- 13
    le.support_hyper,   -- 14
    le.unbuffed_dps,    -- 15
    e.my_ndps           -- 16
    FROM encounter_preview e
    LEFT JOIN entity le ON le.encounter_id = e.id AND le.name = e.local_player
    {}
    WHERE e.duration > ? {}
    {} {} {} {} {} {}
    ORDER BY {} {}
    LIMIT ?
    OFFSET ?",
        join_clause,
        boss_filter,
        raid_clear_filter,
        favorite_filter,
        difficulty_filter,
        raids_only_filter,
        boss_only_damage_filter,
        local_player_filter,
        filter.sort,
        filter.order
    );

    let count_query = format!(
        "SELECT COUNT(*)
        FROM encounter_preview e {join_clause}
        WHERE duration > ? {boss_filter}
        {raid_clear_filter} {raids_only_filter} {favorite_filter} {difficulty_filter} {boss_only_damage_filter} {local_player_filter}"
    );

    (params, query, count_query)
}

pub fn map_encounter(row: &rusqlite::Row) -> rusqlite::Result<(Encounter, Version)> {
    let misc_str: String = row.get("misc").unwrap_or_default();
    let misc = serde_json::from_str::<EncounterMisc>(misc_str.as_str())
        .map(Some)
        .unwrap_or_default();

    let version: Version = misc
        .as_ref()
        .and_then(|m| m.version.as_ref())
        .and_then(|v| Version::parse(v).ok())
        .unwrap_or_else(|| Version::new(0, 0, 0));

    let encounter_damage_stats = if version >= VERSION_1_13_5 {
        stats_for_1_13_5_and_up(row, misc.clone())?
    } else {
        stats_for_older_versions(row, misc.clone())?
    };

    let encounter = Encounter {
        last_combat_packet: row.get("last_combat_packet")?,
        fight_start: row.get("fight_start")?,
        local_player: row.get("local_player").unwrap_or("You".to_string()),
        current_boss_name: row.get("current_boss")?,
        duration: row.get("duration")?,
        encounter_damage_stats,
        difficulty: row.get("difficulty")?,
        favorite: row.get("favorite")?,
        cleared: row.get("cleared")?,
        boss_only_damage: row.get("boss_only_damage")?,
        ..Default::default()
    };

    Ok((encounter, version))
}

fn stats_for_1_13_5_and_up(
    row: &rusqlite::Row,
    misc: Option<EncounterMisc>,
) -> rusqlite::Result<EncounterDamageStats> {
    let CompressedJson(boss_hp_log): CompressedJson<HashMap<String, Vec<BossHpLog>>> =
        row.get("boss_hp_log")?;
    let CompressedJson(buffs): CompressedJson<HashMap<u32, StatusEffect>> = row.get("buffs")?;
    let CompressedJson(debuffs): CompressedJson<HashMap<u32, StatusEffect>> = row.get("debuffs")?;
    let CompressedJson(applied_shield_buffs): CompressedJson<HashMap<u32, StatusEffect>> =
        row.get("applied_shield_buffs")?;

    let total_shielding = row.get("total_shielding").unwrap_or_default();
    let total_effective_shielding = row.get("total_effective_shielding").unwrap_or_default();

    Ok(EncounterDamageStats {
        total_damage_dealt: row.get("total_damage_dealt")?,
        top_damage_dealt: row.get("top_damage_dealt")?,
        total_damage_taken: row.get("total_damage_taken")?,
        top_damage_taken: row.get("top_damage_taken")?,
        dps: row.get("dps")?,
        buffs,
        debuffs,
        misc,
        total_shielding,
        total_effective_shielding,
        applied_shield_buffs,
        boss_hp_log,
        ..Default::default()
    })
}

fn stats_for_older_versions(
    row: &rusqlite::Row,
    misc: Option<EncounterMisc>,
) -> rusqlite::Result<EncounterDamageStats> {
    let boss_hp_log: HashMap<String, Vec<BossHpLog>> = misc
        .as_ref()
        .and_then(|pr| pr.boss_hp_log.clone())
        .unwrap_or_default();

    let JsonColumn(buffs): JsonColumn<HashMap<u32, StatusEffect>> = row.get("buffs")?;
    let JsonColumn(debuffs): JsonColumn<HashMap<u32, StatusEffect>> = row.get("debuffs")?;
    let JsonColumn(applied_shield_buffs): JsonColumn<HashMap<u32, StatusEffect>> =
        row.get("applied_shield_buffs")?;

    let total_shielding = row.get("total_shielding").unwrap_or_default();
    let total_effective_shielding = row.get("total_effective_shielding").unwrap_or_default();

    Ok(EncounterDamageStats {
        total_damage_dealt: row.get("total_damage_dealt")?,
        top_damage_dealt: row.get("top_damage_dealt")?,
        total_damage_taken: row.get("total_damage_taken")?,
        top_damage_taken: row.get("top_damage_taken")?,
        dps: row.get("dps")?,
        buffs,
        debuffs,
        misc,
        total_shielding,
        total_effective_shielding,
        applied_shield_buffs,
        boss_hp_log,
        ..Default::default()
    })
}

pub fn map_encounter_preview(row: &rusqlite::Row) -> rusqlite::Result<EncounterPreview> {
    let classes_str: String = row.get("players").unwrap_or_default();
    let (classes, names) = parse_class_names(classes_str);

    Ok(EncounterPreview {
        id: row.get("id")?,
        fight_start: row.get("fight_start")?,
        boss_name: row.get("current_boss")?,
        duration: row.get("duration")?,
        classes,
        names,
        difficulty: row.get("difficulty")?,
        favorite: row.get("favorite")?,
        cleared: row.get("cleared")?,
        local_player: row.get("local_player")?,
        my_dps: row.get("my_dps").unwrap_or(0),
        spec: row.get("spec").unwrap_or_default(),
        support_ap: row.get("support_ap").unwrap_or_default(),
        support_brand: row.get("support_brand").unwrap_or_default(),
        support_identity: row.get("support_identity").unwrap_or_default(),
        support_hyper: row.get("support_hyper").unwrap_or_default(),
        udps: row.get("unbuffed_dps").unwrap_or_default(),
        my_rdps: row.get("my_rdps").unwrap_or_default(),
        my_ndps: row.get("my_ndps").unwrap_or_default(),
    })
}

pub fn map_entity(row: &rusqlite::Row, version: &Version) -> rusqlite::Result<EncounterEntity> {
    let (skills, damage_stats) = if version >= &VERSION_1_13_5 {
        let CompressedJson(skills): CompressedJson<HashMap<u32, Skill>> = row.get("skills")?;
        let CompressedJson(damage_stats): CompressedJson<DamageStats> = row.get("damage_stats")?;

        (skills, damage_stats)
    } else {
        let JsonColumn(skills): JsonColumn<HashMap<u32, Skill>> = row.get("skills")?;
        let JsonColumn(damage_stats): JsonColumn<DamageStats> = row.get("damage_stats")?;

        (skills, damage_stats)
    };

    let JsonColumn(skill_stats): JsonColumn<SkillStats> = row.get("skill_stats")?;
    let entity_type: String = row.get("entity_type").unwrap_or_default();
    let engraving_data: Option<Vec<String>> = row
        .get::<_, JsonColumn<Option<Vec<String>>>>("engravings")
        .ok()
        .and_then(|JsonColumn(inner)| inner);
    let spec: Option<String> = row.get("spec").unwrap_or_default();
    let ark_passive_active: Option<bool> = row.get("ark_passive_active").unwrap_or_default();
    let JsonColumn(ark_passive_data): JsonColumn<Option<ArkPassiveData>> =
        row.get("ark_passive_data")?;

    let entity = EncounterEntity {
        name: row.get("name")?,
        class_id: row.get("class_id")?,
        class: row.get("class")?,
        gear_score: row.get("gear_score")?,
        current_hp: row.get("current_hp")?,
        max_hp: row.get("max_hp")?,
        is_dead: row.get("is_dead")?,
        skills,
        damage_stats,
        skill_stats,
        entity_type: EntityType::from_str(entity_type.as_str()).unwrap_or_default(),
        npc_id: row.get("npc_id")?,
        hp_bars: row.get("hp_bars").unwrap_or_default(),
        character_id: row.get("character_id").unwrap_or_default(),
        engraving_data,
        spec,
        ark_passive_active,
        ark_passive_data,
        loadout_hash: row.get("loadout_hash").unwrap_or_default(),
        combat_power: row.get("combat_power").unwrap_or_default(),
        ..Default::default()
    };

    Ok(entity)
}

fn parse_class_names(input: String) -> (Vec<i32>, Vec<String>) {
    input
        .split(',')
        .map(|s| {
            let parts: Vec<&str> = s.split(':').collect();
            if parts.len() != 2 {
                (101, "Unknown".to_string())
            } else {
                (parts[0].parse::<i32>().unwrap_or(101), parts[1].to_string())
            }
        })
        .unzip()
}

pub fn get_total_available_time(
    skill_cooldown: &Vec<CastEvent>,
    encounter_start: i64,
    encounter_end: i64,
) -> i64 {
    let mut total_available_time = 0;
    let mut current_available_from = encounter_start;

    for event in skill_cooldown {
        if event.timestamp > current_available_from {
            total_available_time += event.timestamp - current_available_from;
        }

        let cooldown_end = event.timestamp + event.cooldown_duration_ms;
        current_available_from = current_available_from.max(cooldown_end);
    }

    if encounter_end > current_available_from {
        total_available_time += encounter_end - current_available_from;
    }

    total_available_time
}

pub fn should_insert_entity(entity: &EncounterEntity, local_player: &str) -> bool {
    if matches!(
        entity.entity_type,
        EntityType::DarkGrenade | EntityType::NpcBonus | EntityType::Atropine
    ) {
        return entity.damage_stats.rdps_damage_given > 0;
    }
    let is_insertable_damage_entity = is_confirmed_player_entity(entity, local_player)
        || entity.name == local_player
        || entity.entity_type == EntityType::Esther
        || (entity.entity_type == EntityType::Boss && entity.max_hp > 0);

    is_insertable_damage_entity && entity.damage_stats.damage_dealt > 0
}

pub fn update_entity_stats(
    entity: &mut EncounterEntity,
    fight_start: i64,
    fight_end: i64,
    intermission_duration: i64,
    intermission_ms: Option<(i64, i64)>,
    damage_log: &HashMap<String, Vec<(i64, i64)>>,
    ndps_damage_log: &HashMap<String, Vec<(i64, i64)>>,
    rdps_valid: bool,
) {
    let duration = fight_end - fight_start - intermission_duration;
    let duration_seconds = max(duration / 1000, 1);
    let intervals = generate_intervals(fight_start, fight_end);

    if entity.entity_type == EntityType::Player {
        let fight_start_sec = fight_start / 1000;
        let fight_end_sec = fight_end / 1000;
        let intermission_sec = intermission_ms.map(|(start, end)| (start / 1000, end / 1000));

        if let Some(player_log) = damage_log.get(&entity.name) {
            for interval in intervals {
                let start = fight_start + interval - WINDOW_MS;
                let end = fight_start + interval + WINDOW_MS;
                let damage = sum_in_range(player_log, start, end);
                entity
                    .damage_stats
                    .dps_rolling_10s_avg
                    .push(damage / (WINDOW_S * 2));
            }

            entity.damage_stats.dps_average =
                calculate_average_dps(player_log, fight_start_sec, fight_end_sec, intermission_sec);
        }

        if rdps_valid && let Some(player_ndps_log) = ndps_damage_log.get(&entity.name) {
            entity.damage_stats.ndps_average =
                calculate_ndps_curve(player_ndps_log, fight_start, fight_end, intermission_ms);
        }

        // let mut buffed_damage = 0;
        // for skill in entity.skills.values() {
        //     for (rdps_type, entry) in skill.rdps_received.iter() {
        //         if matches!(*rdps_type, 1 | 3 | 5) {
        //             buffed_damage += entry.values().sum::<i64>();
        //         }
        //     }
        // }
        //
        // let unbuffed_damage = entity.damage_stats.damage_dealt - buffed_damage;
        let buffed_damage = entity.damage_stats.buffed_damage;
        let unbuffed_damage = entity.damage_stats.damage_dealt - buffed_damage;
        let unbuffed_dps = unbuffed_damage / duration_seconds;
        entity.damage_stats.unbuffed_damage = unbuffed_damage;
        entity.damage_stats.unbuffed_dps = unbuffed_dps;
    }

    if rdps_valid
        && matches!(
            entity.entity_type,
            EntityType::Player
                | EntityType::DarkGrenade
                | EntityType::NpcBonus
                | EntityType::Atropine
        )
    {
        let ndmg = entity.damage_stats.damage_dealt - entity.damage_stats.rdps_damage_received;
        let rdmg = ndmg + entity.damage_stats.rdps_damage_given;
        entity.damage_stats.ndps = ndmg / duration_seconds;
        entity.damage_stats.rdps = rdmg / duration_seconds;
    }

    entity.damage_stats.dps = entity.damage_stats.damage_dealt / duration_seconds;

    for (_, skill) in entity.skills.iter_mut() {
        skill.dps = skill.total_damage / duration_seconds;
    }
}

pub fn sanitize_invalid_rdps(
    encounter: &mut Encounter,
    contribution_splits: &mut Vec<ContributionSplit>,
) {
    for entity in encounter.entities.values_mut() {
        entity.damage_stats.rdps_damage_received = 0;
        entity.damage_stats.rdps_damage_received_npc = 0;
        entity.damage_stats.rdps_damage_received_atropine = 0;
        entity.damage_stats.rdps_damage_received_support = 0;
        entity.damage_stats.rdps_damage_given = 0;
        entity.damage_stats.rdps = 0;
        entity.damage_stats.ndps = 0;
        entity.damage_stats.ndps_average.clear();

        for skill in entity.skills.values_mut() {
            skill.rdps_damage_received = 0;
            skill.rdps_damage_received_support = 0;
            for cast in &mut skill.skill_cast_log {
                for hit in &mut cast.hits {
                    hit.rdps_damage_received = 0;
                    hit.rdps_damage_received_support = 0;
                }
            }
        }
    }

    contribution_splits.retain_mut(|split| {
        split.damage_done_by_entity_skill_group.clear();
        split.damage_increase_by_entity_skill_group.clear();
        split.damage_split_by_name.clear();
        let Some(entity) = encounter.entities.get(&split.name) else {
            return false;
        };
        if entity.entity_type != EntityType::Player || entity.damage_stats.damage_dealt <= 0 {
            return false;
        }
        split
            .damage_split_by_name
            .insert(split.name.clone(), entity.damage_stats.damage_dealt);
        true
    });
}

pub fn apply_gems_to_skills(entity: &mut EncounterEntity, info: &InspectInfo) {
    for gem in info.gems.iter().flatten() {
        let skill_ids = if matches!(gem.gem_type, 34 | 35 | 65 | 63 | 61) {
            GEM_SKILL_MAP
                .get(&gem.skill_id)
                .cloned()
                .unwrap_or_default()
        } else {
            vec![gem.skill_id]
        };

        for skill_id in skill_ids {
            if let Some(skill) = entity.skills.get_mut(&skill_id) {
                match gem.gem_type {
                    27 | 35 => {
                        skill.gem_cooldown = Some(cooldown_gem_value_to_level(gem.value, gem.tier));
                        skill.gem_tier = Some(gem.tier);
                    }
                    64 | 65 => {
                        skill.gem_damage = Some(support_damage_gem_value_to_level(gem.value));
                        skill.gem_tier_dmg = Some(gem.tier);
                    }
                    _ => {
                        skill.gem_damage = Some(damage_gem_value_to_level(gem.value, gem.tier));
                        skill.gem_tier_dmg = Some(gem.tier);
                    }
                }
            }
        }
    }
}

pub fn apply_player_info(entity: &mut EncounterEntity, info: &InspectInfo, skip_support: bool) {
    apply_gems_to_skills(entity, info);

    entity.ark_passive_active = Some(info.ark_passive_enabled);
    entity.engraving_data = get_engravings(&info.engravings);
    entity.ark_passive_data = info.ark_passive_data.clone();
    entity.loadout_hash = info.loadout_snapshot.clone();
    entity.combat_power = info.combat_power.as_ref().map(|c| c.score);

    // get spec from inspect
    if let Some(tree) = info.ark_passive_data.as_ref()
        && let Some(enlightenment) = tree.enlightenment.as_ref()
        && !skip_support
    {
        for node in enlightenment.iter() {
            let spec = get_spec_from_ark_passive(node);
            if spec != "Unknown" {
                entity.spec = Some(spec);
                break;
            }
        }
    }

    // princess gl check
    if entity.class_id == 104
        && let Some(engr) = &entity.engraving_data
        && engr
            .iter()
            .any(|e| e == "Awakening" || e == "Drops of Ether")
    {
        entity.spec = Some("Princess".to_string());
    }
}

pub fn apply_cast_logs(
    entity: &mut EncounterEntity,
    cast_log: &HashMap<String, HashMap<u32, Vec<i32>>>,
    skill_cast_log: &HashMap<u64, HashMap<u32, BTreeMap<i64, SkillCast>>>,
) {
    if let Some(player_log) = cast_log.get(&entity.name) {
        for (skill_id, log) in player_log {
            entity.skills.entry(*skill_id).and_modify(|skill| {
                skill.cast_log.clone_from(log);
            });
        }
    }

    if let Some(entity_log) = skill_cast_log.get(&entity.id) {
        for (skill_id, log) in entity_log {
            entity.skills.entry(*skill_id).and_modify(|skill| {
                let average_cast = skill.total_damage as f64 / skill.casts as f64;
                let filter = average_cast * 0.05;
                let mut adj_hits = 0;
                let mut adj_crits = 0;
                for cast in log.values() {
                    for hit in cast.hits.iter() {
                        if hit.damage as f64 > filter {
                            adj_hits += 1;
                            if hit.crit {
                                adj_crits += 1;
                            }
                        }
                    }
                }
                if adj_hits > 0 {
                    skill.adjusted_crit = Some(adj_crits as f64 / adj_hits as f64);
                }

                skill.max_damage_cast = log
                    .values()
                    .map(|cast| cast.hits.iter().map(|hit| hit.damage).sum::<i64>())
                    .max()
                    .unwrap_or_default();

                skill.skill_cast_log = log.values().cloned().collect();
            });
        }
    }
}

pub fn calculate_average_dps(
    data: &[(i64, i64)],
    start_time: i64,
    end_time: i64,
    intermission: Option<(i64, i64)>,
) -> Vec<i64> {
    let step = 5;
    let mut results = vec![0; ((end_time - start_time) / step + 1) as usize];
    let mut current_sum = 0;
    let mut data_iter = data.iter();
    let mut current_data = data_iter.next();
    let intermission = intermission
        .filter(|(start, end)| end > start)
        .map(|(start, end)| (max(start, start_time), end.min(end_time)))
        .filter(|(start, end)| end > start);

    for t in (start_time..=end_time).step_by(step as usize) {
        while let Some((timestamp, value)) = current_data {
            if *timestamp / 1000 <= t {
                current_sum += value;
                current_data = data_iter.next();
            } else {
                break;
            }
        }

        let paused_time = if let Some((inter_start, inter_end)) = intermission {
            if t < inter_start {
                0
            } else if t >= inter_end {
                inter_end - inter_start
            } else {
                t - inter_start + 1
            }
        } else {
            0
        };

        let elapsed = max((t - start_time + 1) - paused_time, 1);
        results[((t - start_time) / step) as usize] = current_sum / elapsed;
    }

    results
}

pub fn calculate_ndps_curve(
    data: &[(i64, i64)],
    fight_start: i64,
    fight_end: i64,
    intermission_ms: Option<(i64, i64)>,
) -> Vec<i64> {
    if fight_end < fight_start {
        return Vec::new();
    }

    let step_ms = 5_000;
    let intermission = intermission_ms
        .filter(|(start, end)| end > start)
        .map(|(start, end)| (max(start, fight_start), end.min(fight_end)))
        .filter(|(start, end)| end > start);

    let regular_steps = (fight_end - fight_start) / step_ms;
    let has_tail_sample = (fight_end - fight_start) % step_ms != 0;
    let mut results = Vec::with_capacity((regular_steps + 1 + i64::from(has_tail_sample)) as usize);

    let mut current_sum = 0;
    let mut data_iter = data.iter();
    let mut current_data = data_iter.next();

    let mut sample_at = |t_ms: i64, drain_all: bool| {
        while let Some((timestamp, value)) = current_data {
            if drain_all || *timestamp <= t_ms {
                current_sum += value;
                current_data = data_iter.next();
            } else {
                break;
            }
        }

        let paused_ms = if let Some((inter_start, inter_end)) = intermission {
            if t_ms <= inter_start {
                0
            } else if t_ms >= inter_end {
                inter_end - inter_start
            } else {
                t_ms - inter_start
            }
        } else {
            0
        };

        let elapsed_seconds = max((t_ms - fight_start - paused_ms) / 1000, 1);
        results.push(current_sum / elapsed_seconds);
    };

    for step_idx in 0..=regular_steps {
        let t_ms = fight_start + step_idx * step_ms;
        let is_final = !has_tail_sample && step_idx == regular_steps;
        sample_at(t_ms, is_final);
    }

    if has_tail_sample {
        sample_at(fight_end, true);
    }

    results
}

pub fn get_damage_without_hyper_or_special(e: &EncounterEntity) -> i64 {
    let hyper = e.damage_stats.hyper_awakening_damage;
    let special = e
        .skills
        .values()
        .filter(|s| s.special.unwrap_or(false))
        .map(|s| s.total_damage)
        .sum::<i64>();
    e.damage_stats.damage_dealt - hyper - special
}

pub fn generate_intervals(start: i64, end: i64) -> Vec<i64> {
    if start >= end {
        return Vec::new();
    }

    (0..end - start).step_by(1_000).collect()
}

pub fn sum_in_range(vec: &[(i64, i64)], start: i64, end: i64) -> i64 {
    let start_idx = binary_search_left(vec, start);
    let end_idx = binary_search_left(vec, end + 1);

    vec[start_idx..end_idx]
        .iter()
        .map(|&(_, second)| second)
        .sum()
}

pub fn binary_search_left(vec: &[(i64, i64)], target: i64) -> usize {
    let mut left = 0;
    let mut right = vec.len();

    while left < right {
        let mid = left + (right - left) / 2;
        match vec[mid].0.cmp(&target) {
            Ordering::Less => left = mid + 1,
            _ => right = mid,
        }
    }

    left
}

pub fn get_engravings(engraving_ids: &Option<Vec<u32>>) -> Option<Vec<String>> {
    let ids = match engraving_ids {
        Some(engravings) => engravings,
        None => return None,
    };
    let mut engravings: Vec<String> = Vec::new();

    for engraving_id in ids.iter() {
        if let Some(engraving_data) = ENGRAVING_DATA.get(engraving_id)
            && engraving_data.name.as_ref().is_some_and(|n| !n.is_empty())
        {
            engravings.push(engraving_data.name.clone()?);
        }
    }

    engravings.sort_unstable();
    Some(engravings)
}

pub fn compress_json<T>(value: &T) -> Result<Vec<u8>>
where
    T: ?Sized + Serialize,
{
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    let bytes = serde_json::to_vec(value)?;
    encoder.write_all(&bytes)?;
    let data = encoder.finish()?;
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encounter_preview_extreme_filter_includes_specific_difficulties() {
        let filter = SearchFilter {
            difficulty: "Extreme".to_string(),
            ..Default::default()
        };

        let (params, query, count_query) =
            prepare_get_encounter_preview_query(String::new(), filter);

        assert_eq!(params, vec!["0", "Extreme"]);
        assert!(query.contains("AND INSTR(e.difficulty, ?) > 0"));
        assert!(count_query.contains("AND INSTR(e.difficulty, ?) > 0"));
    }

    #[test]
    fn encounter_preview_non_extreme_filter_remains_exact() {
        let filter = SearchFilter {
            difficulty: "Hard".to_string(),
            ..Default::default()
        };

        let (_, query, count_query) = prepare_get_encounter_preview_query(String::new(), filter);

        assert!(query.contains("AND e.difficulty = ?"));
        assert!(count_query.contains("AND e.difficulty = ?"));
    }
}
