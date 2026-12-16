use crate::constants::{ATROPINE_BUFF_ID, ATROPINE_ENTITY_ID, DARK_GRENADE_ENTITY_ID};

use crate::data::{
    ENGRAVING_DATA, RDPS_ADDITIONAL_IDENTITY_GROUP, SKILL_BUFF_DATA, SKILL_DATA, SKILL_EFFECT_DATA,
    SUPPORT_IDENTITY_GROUP, SUPPORT_MARKING_GROUP, identity_category_matches,
};
use crate::live::entity_tracker::{
    Entity, EntityTracker, InspectSnapshot, SkillRuntimeData, entity_owns_status_effect,
};
use crate::live::player_stats::{
    HitCritMetrics, PlayerStats, STAT_PRIORITY_DEFAULT, STAT_PRIORITY_SUPPORT, StatSource,
    defense_reduction_multiplier,
};
use crate::live::status_tracker::{StatusEffectDetails, identity_stat_key};
use crate::live::{
    DEBUG_DUMP_DAMAGE_STATE_JSON, compute_stat_damage_metrics, write_debug_json_dump,
};
use crate::models::{
    ArkPassiveData, EntityType, HitFlag, HitOption, PerLevelData, StatDamageContribution,
};
use crate::utils::{is_support_class, is_support_spec};
use hashbrown::HashMap;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::sync::Arc;

thread_local! {
    static STAT_DAMAGE_SCRATCH: RefCell<PlayerStats> = RefCell::new(PlayerStats::default());
}

#[derive(Debug, Clone)]
pub struct HitRdpsAttribution {
    pub rdps_type: u8,
    pub source_entity_id: u64,
    pub source_skill_id: u32,
    pub damage: i64,
    pub is_support: bool,
}

#[derive(Debug, Clone)]
pub struct HitEntityRdpsAttribution {
    pub source_entity_id: u64,
    pub damage: i64,
    pub is_support: bool,
}

#[derive(Debug, Clone)]
pub struct HitSkillGroupAttribution {
    pub source_entity_id: u64,
    pub group_name: String,
    pub damage: i64,
    /// None when the relative increase is undefined because removing the bonus leaves zero
    /// damage.
    pub damage_increase: Option<i64>,
}

#[derive(Debug, Clone, Default)]
pub struct HitRdpsResult {
    pub rdps_damage_received: i64,
    pub rdps_damage_received_support: i64,
    pub entity_attributions: Vec<HitEntityRdpsAttribution>,
    pub attributions: Vec<HitRdpsAttribution>,
    pub skill_group_attributions: Vec<HitSkillGroupAttribution>,
}

#[derive(Debug, Clone)]
pub struct HitAnalysisResult {
    pub crit_metrics: Option<HitCritMetrics>,
    pub stat_damage_metrics: Option<HitStatDamageMetrics>,
    pub rdps: HitRdpsOutcome,
}

#[derive(Debug, Clone, Default)]
pub struct HitStatDamageMetrics {
    pub npc_windows: crate::models::NpcWindowDamageMetrics,
    pub atropine_damage_bonus: StatDamageContribution,
    pub additional_damage_1percent_damage: StatDamageContribution,
    pub critical_hit_rate_1percent_damage: StatDamageContribution,
    pub critical_damage_rate_1percent_damage: StatDamageContribution,
    pub evo_damage_1percent_damage: StatDamageContribution,
    pub weapon_power_1000_damage: StatDamageContribution,
    pub weapon_power_1percent_damage: StatDamageContribution,
    pub attack_power_1000_damage: StatDamageContribution,
    pub attack_power_1percent_damage: StatDamageContribution,
    pub main_stat_1000_damage: StatDamageContribution,
    pub raid_captain_efficiency: StatDamageContribution,
    pub blunt_thorn_efficiency: StatDamageContribution,
    pub blunt_thorn_damage_gain: StatDamageContribution,
    pub supersonic_breakthrough_efficiency: StatDamageContribution,
    pub standing_striker_efficiency: StatDamageContribution,
    pub standing_striker_damage_gain: StatDamageContribution,
}

#[derive(Debug, Clone)]
pub enum HitRdpsOutcome {
    Computed(HitRdpsResult),
    NotApplicable(RdpsNotApplicableReason),
    Invalid(RdpsInvalidReason),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RdpsNotApplicableReason {
    NonPositiveDamage,
    SpecialSkill,
    NonAttributableSource,
    BuffsCannotAffectSkill,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceStatsRequirement {
    AttackPowerAmplify,
    SkillDamageAmplify,
    IdentityDamageMultiplier,
    IdentityPassiveStat,
}

#[derive(Debug, Clone)]
pub enum RdpsInvalidReason {
    MissingAttackerSnapshot {
        attacker_entity_id: u64,
        attacker_name: String,
        skill_id: u32,
        skill_effect_id: u32,
    },
    NonPositiveTotalAttackPower {
        attacker_entity_id: u64,
        attacker_name: String,
        skill_id: u32,
        skill_effect_id: u32,
    },
    MissingRequiredSourceStats {
        source_entity_id: u64,
        source_skill_id: u32,
        status_effect_id: u32,
        requirement: SourceStatsRequirement,
    },
}

impl RdpsInvalidReason {
    pub fn message_key(&self) -> &'static str {
        match self {
            Self::MissingAttackerSnapshot { .. } => "missing_attacker_snapshot",
            Self::NonPositiveTotalAttackPower { .. } => "invalid_attack_power",
            Self::MissingRequiredSourceStats { .. } => "missing_source_stats",
        }
    }

    pub fn diagnostic_context(&self) -> String {
        match self {
            Self::MissingAttackerSnapshot {
                attacker_entity_id,
                attacker_name,
                skill_id,
                skill_effect_id,
            } => format!(
                "attacker={}({}), skill_id={}, skill_effect_id={}",
                attacker_name, attacker_entity_id, skill_id, skill_effect_id
            ),
            Self::NonPositiveTotalAttackPower {
                attacker_entity_id,
                attacker_name,
                skill_id,
                skill_effect_id,
            } => format!(
                "attacker={}({}), skill_id={}, skill_effect_id={}",
                attacker_name, attacker_entity_id, skill_id, skill_effect_id
            ),
            Self::MissingRequiredSourceStats {
                source_entity_id,
                source_skill_id,
                status_effect_id,
                requirement,
            } => format!(
                "source_entity_id={}, source_skill_id={}, status_effect_id={}, requirement={:?}",
                source_entity_id, source_skill_id, status_effect_id, requirement
            ),
        }
    }
}

#[derive(Debug, Clone)]
struct ContributionFactor {
    rdps_type: u8,
    source_entity_id: u64,
    source_skill_id: u32,
    factor: f64,
    is_support: bool,
}

const RDPS_TYPE_DAMAGE_BUFF: u8 = 1;
const RDPS_TYPE_TARGET_DEBUFF: u8 = 3;
const RDPS_TYPE_HYPER: u8 = 5;
const RDPS_MOVE_SPEED_ATTACK_SPEED_CAP: f64 = 0.4;
const SUPPORT_IDENTITY_SOURCE_SKILLS: [u32; 3] = [21140, 21141, 21142];
const SUPPORT_IDENTITY_SKILL_GROUPS: [u32; 4] = [15000, 60000, 24000, 16000];
const BERSERKER_BURST_SPEC_SCALING_STATUS_EFFECT_IDS: [u32; 3] = [10080101, 10080102, 10080112];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SourceRole {
    Unknown,
    ConfirmedSupport,
    ConfirmedDps,
}

pub fn is_dark_grenade_buff(status_effect_id: u32) -> bool {
    matches!(status_effect_id, 32240 | 32246)
}

#[allow(clippy::too_many_arguments)]
fn compute_hit_stat_damage_metrics(
    final_player_stats: &PlayerStats,
    pre_dynamic_player_stats: Option<&PlayerStats>,
    final_attack_power: f64,
    damage_done: i64,
    skill_id: u32,
    skill_id_real: u32,
    skill_effect_id: u32,
    skill_groups: &[u32],
    skill_real_groups: &[u32],
    runtime_data: Option<&SkillRuntimeData>,
    target: &Entity,
    hit_option: &HitOption,
    hit_flag: &HitFlag,
    damage_attr: Option<u8>,
    damage_type: u8,
    can_crit: bool,
    se_on_source: &[StatusEffectDetails],
    se_on_target: &[StatusEffectDetails],
    event_timestamp: i64,
) -> HitStatDamageMetrics {
    let mut metrics = HitStatDamageMetrics::default();

    if compute_stat_damage_metrics()
        && let Some(pre_dynamic_player_stats) = pre_dynamic_player_stats
    {
        let calculate_adjusted_power = |adjust_stats: &dyn Fn(&mut PlayerStats)| -> f64 {
            STAT_DAMAGE_SCRATCH.with(|scratch| {
                let mut scratch = scratch.borrow_mut();
                scratch.restore_from(pre_dynamic_player_stats);
                adjust_stats(&mut scratch);
                scratch.apply_dynamic_effects(
                    skill_id,
                    skill_id_real,
                    skill_effect_id,
                    skill_groups,
                    skill_real_groups,
                    runtime_data,
                    Some(target),
                    Some(hit_option),
                    se_on_source,
                    se_on_target,
                    event_timestamp,
                    true,
                );
                scratch
                    .calculate_final_attack_power(
                        hit_option,
                        hit_flag,
                        damage_attr,
                        damage_type,
                        false,
                        true,
                        can_crit,
                        can_crit,
                        None,
                    )
                    .value()
            })
        };
        let calculate_adjusted_damage = |adjust_stats: &dyn Fn(&mut PlayerStats)| {
            calculate_adjusted_power(adjust_stats) / final_attack_power * damage_done as f64
        };

        if can_crit
            && final_player_stats.has_blunt_thorn
            && let Some(remove_node) = pre_dynamic_player_stats.without_blunt_thorn()
        {
            // Undo the observed crit roll once, then use average crit damage for both builds.
            let observed_power = final_player_stats
                .calculate_final_attack_power(
                    hit_option,
                    hit_flag,
                    damage_attr,
                    damage_type,
                    false,
                    true,
                    true,
                    false,
                    None,
                )
                .value();
            if observed_power > 0.0 {
                let damage_per_power = damage_done as f64 / observed_power;
                metrics.blunt_thorn_damage_gain.add(
                    damage_per_power * final_attack_power,
                    damage_per_power * calculate_adjusted_power(&remove_node),
                );
            }
        }

        metrics.additional_damage_1percent_damage.add(
            calculate_adjusted_damage(&|stats| {
                stats.skill_damage_rate.add_self(0.01, StatSource::StatDiff)
            }),
            damage_done as f64,
        );
        metrics.critical_hit_rate_1percent_damage.add(
            calculate_adjusted_damage(&|stats| {
                stats.critical_hit_rate.add_self(0.01, StatSource::StatDiff)
            }),
            damage_done as f64,
        );
        metrics.critical_damage_rate_1percent_damage.add(
            calculate_adjusted_damage(&|stats| {
                stats
                    .critical_damage_rate
                    .add_self(0.01, StatSource::StatDiff)
            }),
            damage_done as f64,
        );
        metrics.evo_damage_1percent_damage.add(
            calculate_adjusted_damage(&|stats| {
                stats.evolution_damage.add_self(0.01, StatSource::StatDiff)
            }),
            damage_done as f64,
        );
        metrics.weapon_power_1000_damage.add(
            calculate_adjusted_damage(&|stats| {
                stats.weapon_power.add_self(1000.0, StatSource::StatDiff)
            }),
            damage_done as f64,
        );
        metrics.weapon_power_1percent_damage.add(
            calculate_adjusted_damage(&|stats| {
                stats.weapon_dam_x.add_self(0.01, StatSource::StatDiff)
            }),
            damage_done as f64,
        );
        metrics.attack_power_1000_damage.add(
            calculate_adjusted_damage(&|stats| {
                stats
                    .attack_power_addend_2
                    .add_self(1000.0, StatSource::StatDiff)
            }),
            damage_done as f64,
        );
        metrics.attack_power_1percent_damage.add(
            calculate_adjusted_damage(&|stats| {
                stats.attack_power_rate.add_self(0.01, StatSource::StatDiff)
            }),
            damage_done as f64,
        );
        metrics.main_stat_1000_damage.add(
            calculate_adjusted_damage(&|stats| {
                let int_self = stats.int_stat.self_value();
                let dex_self = stats.dex_stat.self_value();
                let str_self = stats.str_stat.self_value();
                if int_self >= dex_self && int_self >= str_self {
                    stats.int_stat.add_self(1000.0, StatSource::StatDiff);
                } else if dex_self >= int_self && dex_self >= str_self {
                    stats.dex_stat.add_self(1000.0, StatSource::StatDiff);
                } else {
                    stats.str_stat.add_self(1000.0, StatSource::StatDiff);
                }
            }),
            damage_done as f64,
        );
    }

    let damage_before_evolution =
        damage_done as f64 / (1.0 + final_player_stats.evolution_damage.value());

    let rc_dmg_mod = final_player_stats.move_speed_to_damage_rate.value();
    let base_dmg_without_rc = damage_done as f64 / (1.0 + rc_dmg_mod);
    let rc_final_dmg_bonus = PlayerStats::calculate_move_speed_to_damage_bonus(
        final_player_stats.move_speed_rate.value(),
        0.1,
        true,
    );
    let rc_new_dmg_bonus = PlayerStats::calculate_move_speed_to_damage_bonus(
        RDPS_MOVE_SPEED_ATTACK_SPEED_CAP,
        0.1,
        true,
    );
    metrics.raid_captain_efficiency.add(
        base_dmg_without_rc * rc_new_dmg_bonus,
        base_dmg_without_rc * rc_final_dmg_bonus,
    );

    // Keep the saved numerator as damage from excess crit. The old conversion ceiling no longer exists.
    if final_player_stats.has_blunt_thorn && can_crit {
        let bonus = final_player_stats
            .evolution_damage_bonus_from_blunt_thorn
            .value();
        metrics
            .blunt_thorn_efficiency
            .add(damage_done as f64, damage_before_evolution * bonus);
    }

    // Supersonic Breakthrough has no flat bonus. Its utilization numerator is the full damage gained.
    metrics.supersonic_breakthrough_efficiency.add(
        damage_before_evolution
            * final_player_stats.evolution_damage_bonus_from_supersonic_breakthrough_cap,
        damage_before_evolution
            * final_player_stats
                .evolution_damage_bonus_from_supersonic_breakthrough
                .value(),
    );

    let standing_striker_buff_id = final_player_stats.standing_striker_buff_id;
    if standing_striker_buff_id != 0
        && let Some(skill_buff_data) = SKILL_BUFF_DATA.get(&standing_striker_buff_id)
    {
        let matching_effect = se_on_source
            .iter()
            .find(|effect| effect.status_effect_id == standing_striker_buff_id);
        let mut standing_striker_bonus_evo_dmg = 0.0;
        let mut standing_striker_bonus_evo_dmg_per_stack = 0.0;

        if let Some(effect) = matching_effect {
            let skill_level = effect.skill_level.max(1);
            if effect.stack_count > 0 {
                if let Some(per_level_data) = get_level_data_resolved(
                    skill_buff_data,
                    skill_level,
                    effect.source_skill_runtime_snapshot.as_ref(),
                    effect.stack_count,
                ) {
                    let stack_count = effect.stack_count as f64;
                    for option in &per_level_data.passive_options {
                        if option.option_type != "stat" || option.key_stat != "evolution_dam_rate" {
                            continue;
                        }

                        let bonus_evo_dmg = get_passive_option_stat_value(
                            option,
                            effect.status_effect_id,
                            effect
                                .owner_player_stats_snapshot
                                .as_deref()
                                .or(Some(final_player_stats)),
                        ) as f64
                            / 10000.0;
                        standing_striker_bonus_evo_dmg += bonus_evo_dmg;
                        standing_striker_bonus_evo_dmg_per_stack += bonus_evo_dmg / stack_count;
                    }
                }
            } else if let Some(per_level_data) = get_level_data(skill_buff_data, skill_level) {
                for option in &per_level_data.passive_options {
                    if option.option_type != "stat" || option.key_stat != "evolution_dam_rate" {
                        continue;
                    }

                    // Buff can be fully inactive between hits; keep the cap and record zero actual.
                    standing_striker_bonus_evo_dmg_per_stack += get_passive_option_stat_value(
                        option,
                        standing_striker_buff_id,
                        Some(final_player_stats),
                    ) as f64
                        / 10000.0;
                }
            }
        } else if let Some(per_level_data) = get_level_data(skill_buff_data, 1) {
            for option in &per_level_data.passive_options {
                if option.option_type != "stat" || option.key_stat != "evolution_dam_rate" {
                    continue;
                }

                // Buff can be fully inactive between hits; keep the cap and record zero actual.
                standing_striker_bonus_evo_dmg_per_stack += get_passive_option_stat_value(
                    option,
                    standing_striker_buff_id,
                    Some(final_player_stats),
                ) as f64
                    / 10000.0;
            }
        }

        if standing_striker_bonus_evo_dmg_per_stack > 0.0 && skill_buff_data.overlap_flag != 0 {
            let standing_striker_bonus_evo_dmg_cap =
                standing_striker_bonus_evo_dmg_per_stack * skill_buff_data.overlap_flag as f64;
            metrics.standing_striker_efficiency.add(
                damage_before_evolution * standing_striker_bonus_evo_dmg_cap,
                damage_before_evolution * standing_striker_bonus_evo_dmg,
            );
            // Only stacks affect utilization. Personal damage also includes the rank's flat evolution.
            const STANDING_STRIKER_NODE: u32 = 1040400;
            if let Some(flat) =
                final_player_stats.passive_flat_evolution(STANDING_STRIKER_NODE, "standing_striker")
            {
                let gained = damage_before_evolution * (flat + standing_striker_bonus_evo_dmg);
                metrics
                    .standing_striker_damage_gain
                    .add(damage_done as f64, damage_done as f64 - gained);
            }
        }
    }
    metrics
}

struct RdpsAttackerContext<'a> {
    entity_id: u64,
    name: &'a str,
    class_id: u32,
    character_id: u64,
    inspect_snapshot: Option<&'a InspectSnapshot>,
    entity: &'a Entity,
}

fn resolve_rdps_attacker_context<'a>(
    attacker: &'a Entity,
    buffered_entities: Option<&'a HashMap<u64, Entity>>,
    entity_tracker: &'a EntityTracker,
) -> Option<RdpsAttackerContext<'a>> {
    let player_entity = if matches!(attacker.entity_type, EntityType::Player) {
        Some(attacker)
    } else if attacker.owner_id != 0 {
        get_buffered_or_live_entity(attacker.owner_id, buffered_entities, entity_tracker)
            .filter(|entity| matches!(entity.entity_type, EntityType::Player))
    } else {
        None
    }?;

    Some(RdpsAttackerContext {
        entity_id: player_entity.id,
        name: &player_entity.name,
        class_id: player_entity.class_id,
        character_id: player_entity.character_id,
        inspect_snapshot: player_entity.inspect_snapshot.as_ref().or_else(|| {
            get_buffered_or_live_snapshot(player_entity.id, buffered_entities, entity_tracker)
        }),
        entity: player_entity,
    })
}

pub fn analyze_hit_rdps(
    attacker: &Entity,
    target: &Entity,
    damage: i64,
    skill_id: u32,
    skill_id_real: u32,
    skill_effect_id: u32,
    hit_option: &HitOption,
    hit_flag: &HitFlag,
    critical_tier: Option<u8>,
    damage_attr: Option<u8>,
    damage_type: u8,
    is_hyper_awakening: bool,
    special: bool,
    se_on_source: &[StatusEffectDetails],
    se_on_target: &[StatusEffectDetails],
    event_timestamp: i64,
    entity_tracker: &EntityTracker,
    buffered_entities: Option<&HashMap<u64, Entity>>,
    buffered_owner_self_effects: Option<&HashMap<u64, Vec<StatusEffectDetails>>>,
    npc_attribution: super::npc_windows::NpcDamageAttribution,
    attribute_atropine_attack_power_to_potion: bool,
) -> HitAnalysisResult {
    if damage <= 0 {
        return HitAnalysisResult {
            crit_metrics: None,
            stat_damage_metrics: None,
            rdps: HitRdpsOutcome::NotApplicable(RdpsNotApplicableReason::NonPositiveDamage),
        };
    }
    if special {
        return HitAnalysisResult {
            crit_metrics: None,
            stat_damage_metrics: None,
            rdps: HitRdpsOutcome::NotApplicable(RdpsNotApplicableReason::SpecialSkill),
        };
    }
    let debug_enabled = *DEBUG_DUMP_DAMAGE_STATE_JSON
        && matches!(attacker.entity_type, crate::models::EntityType::Player);

    let (can_crit, is_affected_by_buffs) =
        resolve_skill_effect_flags(skill_effect_id, is_hyper_awakening);
    let Some(attacker_context) =
        resolve_rdps_attacker_context(attacker, buffered_entities, entity_tracker)
    else {
        return HitAnalysisResult {
            crit_metrics: None,
            stat_damage_metrics: None,
            rdps: HitRdpsOutcome::NotApplicable(RdpsNotApplicableReason::NonAttributableSource),
        };
    };
    let attacker_snapshot = attacker_context.inspect_snapshot;
    if !is_affected_by_buffs && !is_hyper_awakening {
        let mut metrics = HitStatDamageMetrics::default();
        metrics
            .atropine_damage_bonus
            .add(damage as f64, damage as f64);
        return HitAnalysisResult {
            crit_metrics: None,
            stat_damage_metrics: Some(metrics),
            rdps: HitRdpsOutcome::NotApplicable(RdpsNotApplicableReason::BuffsCannotAffectSkill),
        };
    }
    let Some(attacker_snapshot) = attacker_snapshot else {
        if debug_enabled {
            dump_rdps_hit_trace(
                "missing_attacker_snapshot",
                attacker,
                target,
                damage,
                skill_id,
                skill_id_real,
                skill_effect_id,
                hit_option,
                hit_flag,
                damage_attr,
                damage_type,
                is_hyper_awakening,
                event_timestamp,
                None,
                None,
                None,
                None,
                None,
                se_on_source,
                se_on_target,
                &[],
                None,
                None,
                None,
                &HitRdpsResult::default(),
            );
        }
        return HitAnalysisResult {
            crit_metrics: None,
            stat_damage_metrics: None,
            rdps: HitRdpsOutcome::Invalid(RdpsInvalidReason::MissingAttackerSnapshot {
                attacker_entity_id: attacker_context.entity_id,
                attacker_name: attacker_context.name.to_string(),
                skill_id,
                skill_effect_id,
            }),
        };
    };
    let mut stats = player_stats_from_inspect_snapshot(
        attacker_context.entity,
        attacker_snapshot,
        attacker_context.entity_id,
        attacker_context.class_id,
    );
    stats.observed_critical_tier = critical_tier;
    let target_stagger = super::npc_windows::stagger_state(se_on_target);
    let enabled = !is_hyper_awakening && is_affected_by_buffs && target.npc_id != 0;
    let domination = if enabled && target_stagger == super::npc_windows::Signal::Active {
        crate::data::NPC_WINDOW_DATA.domination_bonus(
            attacker_snapshot
                .stat_pairs
                .get(&(crate::live::stat_type::StatType::OPPRESSION as u8))
                .copied(),
            attacker_context.entity.level,
        )
    } else if target_stagger == super::npc_windows::Signal::Unresolved && enabled {
        None
    } else {
        Some(0.0)
    };
    stats.apply_npc_window(super::npc_windows::HitWindow {
        target_stagger,
        self_stagger: super::npc_windows::stagger_state(se_on_source),
        enabled,
        npc_id: target.id,
        attribution: npc_attribution,
        domination,
        weakness: if enabled {
            crate::data::NPC_WINDOW_DATA.weakness_bonus(target, event_timestamp)
        } else {
            Some(0.0)
        },
    });
    let stats_after_snapshot = if debug_enabled {
        Some(stats.debug_dump_value())
    } else {
        None
    };
    let mut runtime_state = attacker_context.entity.runtime_state();
    if buffered_entities.is_none()
        && let Some(current) = entity_tracker.get_entity_ref(attacker_context.entity_id)
    {
        runtime_state.next_skill = current.next_skill.snapshot();
    }
    runtime_state.identity_runtime_reliable = attacker_context.entity_id != 0
        && attacker_context.entity_id == entity_tracker.local_entity_id;
    stats.apply_runtime_state(runtime_state);
    let runtime_data = attacker_context
        .entity
        .skill_runtime_data
        .get(&skill_id_real)
        .or_else(|| {
            get_buffered_or_live_skill_runtime_data(
                attacker_context.entity_id,
                skill_id_real,
                buffered_entities,
                entity_tracker,
            )
        });
    stats.apply_skill_runtime_data(skill_effect_id, runtime_data);
    stats.apply_attacker_penetration(
        attacker_context.entity.class_id,
        skill_id_real,
        runtime_data,
    );
    let stats_after_runtime = if debug_enabled {
        Some(stats.debug_dump_value())
    } else {
        None
    };
    let effective_damage_attr = stats.resolve_damage_attr(damage_attr);
    let skill_groups = get_skill_groups(skill_id);
    let skill_real_groups = if skill_id_real != skill_id {
        get_skill_groups(skill_id_real)
    } else {
        skill_groups
    };
    if can_crit
        && matches!(hit_option, HitOption::BACK_ATTACK)
        && (stats.effective_directional_mask_for_hit(skill_id, skill_id_real, runtime_data) & 1)
            != 0
    {
        stats
            .critical_hit_rate
            .add_self(0.1, StatSource::BackAttack);
    }
    let mut contributions = Vec::new();
    let attacker_stats_for_source_effects = stats.clone();
    let atropine_attack_power_rate = match append_source_contributions(
        &mut stats,
        &mut contributions,
        attacker_context.entity_id,
        attacker_context.class_id,
        attacker_context.character_id,
        &attacker_stats_for_source_effects,
        skill_id_real,
        hit_flag,
        effective_damage_attr,
        is_hyper_awakening,
        runtime_data,
        se_on_source,
        event_timestamp,
        entity_tracker,
        buffered_entities,
        buffered_owner_self_effects,
        attribute_atropine_attack_power_to_potion,
    ) {
        Ok(atropine_attack_power_rate) => atropine_attack_power_rate,
        Err(reason) => {
            return HitAnalysisResult {
                crit_metrics: None,
                stat_damage_metrics: None,
                rdps: HitRdpsOutcome::Invalid(reason),
            };
        }
    };
    let attacker_stats_for_target_effects = stats.clone();
    if let Err(reason) = append_target_contributions(
        &mut stats,
        &mut contributions,
        attacker_context.entity,
        attacker_context.character_id,
        &attacker_stats_for_target_effects,
        skill_id,
        skill_effect_id,
        hit_option,
        hit_flag,
        can_crit,
        effective_damage_attr,
        damage_type,
        is_hyper_awakening,
        target,
        se_on_target,
        event_timestamp,
        entity_tracker,
        buffered_entities,
        buffered_owner_self_effects,
    ) {
        return HitAnalysisResult {
            crit_metrics: None,
            stat_damage_metrics: None,
            rdps: HitRdpsOutcome::Invalid(reason),
        };
    }
    let stat_damage_eligible = is_affected_by_buffs && !is_hyper_awakening;
    let stat_damage_base_stats = if compute_stat_damage_metrics() && stat_damage_eligible {
        Some(stats.clone())
    } else {
        None
    };
    stats.apply_dynamic_effects(
        skill_id,
        skill_id_real,
        skill_effect_id,
        skill_groups,
        skill_real_groups,
        runtime_data,
        Some(target),
        Some(hit_option),
        se_on_source,
        se_on_target,
        event_timestamp,
        true,
    );
    let stats_after_effects = if debug_enabled {
        Some(stats.debug_dump_value())
    } else {
        None
    };
    let crit_metrics = if can_crit {
        stats.hit_crit_metrics(damage, hit_flag, damage_type)
    } else {
        None
    };

    let total_attack_power = stats
        .calculate_final_attack_power(
            hit_option,
            hit_flag,
            effective_damage_attr,
            damage_type,
            is_hyper_awakening,
            is_affected_by_buffs,
            can_crit,
            can_crit,
            None,
        )
        .value();
    if total_attack_power <= 0.0 {
        let result = HitRdpsResult::default();
        if debug_enabled {
            dump_rdps_hit_trace(
                "non_positive_total_attack_power",
                attacker,
                target,
                damage,
                skill_id,
                skill_id_real,
                skill_effect_id,
                hit_option,
                hit_flag,
                damage_attr,
                damage_type,
                is_hyper_awakening,
                event_timestamp,
                Some(attacker_snapshot),
                runtime_data,
                stats_after_snapshot,
                stats_after_runtime,
                stats_after_effects,
                se_on_source,
                se_on_target,
                &contributions,
                Some(stats.get_damage_window_multiplier(is_hyper_awakening, damage_type)),
                Some(total_attack_power),
                None,
                &result,
            );
        }
        return HitAnalysisResult {
            crit_metrics,
            stat_damage_metrics: None,
            rdps: HitRdpsOutcome::Invalid(RdpsInvalidReason::NonPositiveTotalAttackPower {
                attacker_entity_id: attacker_context.entity_id,
                attacker_name: attacker_context.name.to_string(),
                skill_id,
                skill_effect_id,
            }),
        };
    }
    let mut stat_damage_metrics = if stat_damage_eligible {
        Some(compute_hit_stat_damage_metrics(
            &stats,
            stat_damage_base_stats.as_ref(),
            total_attack_power,
            damage,
            skill_id,
            skill_id_real,
            skill_effect_id,
            skill_groups,
            skill_real_groups,
            runtime_data,
            target,
            hit_option,
            hit_flag,
            effective_damage_attr,
            damage_type,
            can_crit,
            se_on_source,
            se_on_target,
            event_timestamp,
        ))
    } else {
        None
    };

    let metrics = stat_damage_metrics.get_or_insert_with(HitStatDamageMetrics::default);
    let atropine_bonus = if stat_damage_eligible {
        atropine_attack_power_rate.max(0.0)
    } else {
        0.0
    };
    let attack_power_multiplier = 1.0 + stats.attack_power_rate.value();
    if atropine_bonus == 0.0 {
        metrics
            .atropine_damage_bonus
            .add(damage as f64, damage as f64);
    } else if attack_power_multiplier.is_finite() && attack_power_multiplier > 0.0 {
        // Remove only Atropine from the additive AP bucket, retaining other AP and speed bonuses.
        metrics.atropine_damage_bonus.add(
            damage as f64,
            damage as f64 * ((attack_power_multiplier - atropine_bonus) / attack_power_multiplier),
        );
    }
    metrics.npc_windows.tracked_hits = 1;
    metrics.npc_windows.incomplete_hits = i64::from(stats.npc_window.incomplete());
    metrics.npc_windows.missing_stagger_hits =
        i64::from(enabled && target_stagger == super::npc_windows::Signal::Unresolved);
    metrics.npc_windows.missing_domination_hits = i64::from(enabled && domination.is_none());
    metrics.npc_windows.missing_weakness_hits =
        i64::from(enabled && stats.npc_window.weakness.is_none());
    for (metric, stat) in [
        (
            &mut metrics.npc_windows.domination,
            &stats.domination_damage_rate,
        ),
        (
            &mut metrics.npc_windows.broken_bone,
            &stats.broken_bone_damage_rate,
        ),
        (
            &mut metrics.npc_windows.stagger_combat_effect,
            &stats.stagger_combat_effect_damage_rate,
        ),
    ] {
        let multiplier = if enabled {
            stat.positive_multiplier()
        } else {
            1.0
        };
        metric.add(damage as f64, damage as f64 / multiplier);
    }
    // Every damage-taken bucket of the hit: action weakness, elemental resistance and the
    // damage type's three incoming-damage stats. An infinite gain has a valid zero baseline.
    let npc_damage_taken_multiplier = if enabled {
        stats.get_npc_damage_taken_positive_multiplier(is_hyper_awakening, damage_type)
    } else {
        1.0
    };
    if npc_damage_taken_multiplier > 0.0 {
        metrics
            .npc_windows
            .npc_damage_taken
            .add(damage as f64, damage as f64 / npc_damage_taken_multiplier);
    }

    let entity_portions = stats.get_damage_portions_contributed_from_all_entities(
        total_attack_power,
        hit_option,
        hit_flag,
        effective_damage_attr,
        damage_type,
        is_hyper_awakening,
        is_affected_by_buffs,
        can_crit,
        can_crit,
    );

    let mut result = HitRdpsResult::default();
    result.skill_group_attributions = compute_skill_group_attributions(
        &mut stats,
        total_attack_power,
        damage,
        &entity_portions,
        hit_option,
        hit_flag,
        effective_damage_attr,
        damage_type,
        is_hyper_awakening,
        is_affected_by_buffs,
        can_crit,
    );
    for &(portion, entity_id) in &entity_portions {
        let entity_damage = (portion * damage as f64).round() as i64;
        if entity_id == attacker_context.entity_id {
            continue;
        }
        if entity_damage <= 0 {
            continue;
        }

        result.rdps_damage_received += entity_damage;
        let grouped = contributions
            .iter()
            .filter(|contribution| contribution.source_entity_id == entity_id)
            .cloned()
            .collect::<Vec<_>>();
        let entity_is_support = grouped.iter().any(|contribution| contribution.is_support)
            || get_buffered_or_live_entity(entity_id, buffered_entities, entity_tracker)
                .is_some_and(|entity| is_support_class(&entity.class_id));
        result.entity_attributions.push(HitEntityRdpsAttribution {
            source_entity_id: entity_id,
            damage: entity_damage,
            is_support: entity_is_support,
        });
        let factor_sum = grouped
            .iter()
            .map(|entry| entry.factor.max(0.0))
            .sum::<f64>();
        if grouped.is_empty() || factor_sum <= 0.0 {
            if entity_is_support {
                result.rdps_damage_received_support += entity_damage;
            }
            continue;
        }

        for contribution in grouped {
            let attributed_damage =
                ((contribution.factor.max(0.0) / factor_sum) * entity_damage as f64).round() as i64;
            if attributed_damage <= 0 {
                continue;
            }
            if contribution.is_support {
                result.rdps_damage_received_support += attributed_damage;
            }
            result.attributions.push(HitRdpsAttribution {
                rdps_type: contribution.rdps_type,
                source_entity_id: contribution.source_entity_id,
                source_skill_id: contribution.source_skill_id,
                damage: attributed_damage,
                is_support: contribution.is_support,
            });
        }
    }

    if debug_enabled {
        dump_rdps_hit_trace(
            "ok",
            attacker,
            target,
            damage,
            skill_id,
            skill_id_real,
            skill_effect_id,
            hit_option,
            hit_flag,
            damage_attr,
            damage_type,
            is_hyper_awakening,
            event_timestamp,
            Some(attacker_snapshot),
            runtime_data,
            stats_after_snapshot,
            stats_after_runtime,
            stats_after_effects,
            se_on_source,
            se_on_target,
            &contributions,
            Some(stats.get_damage_window_multiplier(is_hyper_awakening, damage_type)),
            Some(total_attack_power),
            Some(&entity_portions),
            &result,
        );
    }

    HitAnalysisResult {
        crit_metrics,
        stat_damage_metrics,
        rdps: HitRdpsOutcome::Computed(result),
    }
}

#[cfg(test)]
mod npc_windows_integration_tests {
    use super::*;
    use crate::live::entity_tracker::{InspectBaseStats, InspectSnapshot};
    use crate::live::id_tracker::IdTracker;
    use crate::live::npc_windows::NpcDamageAttribution;
    use crate::live::npc_windows::tests::{base_stats, drex, effect};
    use crate::live::party_tracker::PartyTracker;
    use crate::live::status_tracker::StatusTracker;
    use crate::live::test_data::initialize;
    use crate::models::EntityType;
    use std::cell::RefCell;
    use std::rc::Rc;

    fn run_hit(
        stacks: u8,
        npc_attribution: NpcDamageAttribution,
        hyper: bool,
        have_action: bool,
        have_domination: bool,
    ) -> HitAnalysisResult {
        run_hit_with_effects(
            npc_attribution,
            hyper,
            have_action,
            have_domination,
            &[effect(49000010, 1), effect(420676006, stacks)],
        )
    }

    fn run_hit_with_effects(
        npc_attribution: NpcDamageAttribution,
        hyper: bool,
        have_action: bool,
        have_domination: bool,
        effects: &[StatusEffectDetails],
    ) -> HitAnalysisResult {
        initialize();
        let mut base = base_stats();
        base.add_ability_feature(
            "broken_bone",
            3,
            &crate::data::EXTERNAL_ABILITY_DATA[&245].levels[&3].values,
            1,
        );
        base.add_combat_effect(605100031, 1, StatSource::Ability(605100031));
        let attacker = Entity {
            id: 1,
            name: "Player".into(),
            entity_type: EntityType::Player,
            class_id: 102,
            level: 70,
            inspect_snapshot: Some(InspectSnapshot {
                stat_pairs: if have_domination {
                    HashMap::from([(17, 79)])
                } else {
                    HashMap::new()
                },
                ..Default::default()
            }),
            inspect_base_stats: Some(InspectBaseStats {
                owner_id: 1,
                class_id: 102,
                stats: Arc::new(base),
            }),
            ..Default::default()
        };
        let mut target = drex();
        if have_action {
            target.observe_npc_action(4206760, Some(0), 1, 0.0, 0, false);
        }
        let ids = Rc::new(RefCell::new(IdTracker::new()));
        let party = Rc::new(RefCell::new(PartyTracker::new(ids.clone())));
        let statuses = Rc::new(RefCell::new(StatusTracker::new(party.clone())));
        let mut tracker = EntityTracker::new(statuses, ids, party);
        tracker.entities.insert(1, attacker.clone());
        // Target is intentionally absent from the live tracker: queued hits keep their frozen target.
        analyze_hit_rdps(
            &attacker,
            &target,
            1_000_000,
            0,
            0,
            0,
            &HitOption::NONE,
            &HitFlag::NORMAL,
            None,
            None,
            0,
            hyper,
            false,
            &[],
            effects,
            1000,
            &tracker,
            None,
            None,
            npc_attribution,
            crate::live::ATTRIBUTE_ATROPINE_ATTACK_POWER_TO_POTION,
        )
    }

    #[test]
    fn npc_window_stat_gains_remove_only_positive_bonuses() {
        // The exported NPC buff applies -50% physical and magical damage taken.
        let reduction = effect(413914310, 1);
        for (effects, positive_multiplier) in [
            (vec![reduction.clone()], 1.0),
            (vec![reduction.clone(), effect(420676006, 1)], 1.2),
            (vec![reduction.clone(), effect(420676006, 2)], 1.4),
            // Weaken and Total Offensive share PHYSICAL_INC_SUB_RATE_1, so they add; the
            // reduction sits in PHYSICAL_INC_SUB_RATE_2 and stays in the baseline.
            (
                vec![reduction, effect(420676006, 1), effect(429970096, 1)],
                1.23,
            ),
        ] {
            for attribution in [
                NpcDamageAttribution::empty(),
                NpcDamageAttribution::DAMAGE_TAKEN,
            ] {
                for hyper in [false, true] {
                    let hit = run_hit_with_effects(attribution, hyper, false, false, &effects);
                    let metrics = hit
                        .stat_damage_metrics
                        .unwrap()
                        .npc_windows
                        .npc_damage_taken;
                    let multiplier = if hyper { 1.0 } else { positive_multiplier };
                    let expected_without = (1_000_000.0 / multiplier) as i64;
                    assert!((metrics.damage_done_by_stat - expected_without).abs() <= 1);
                    assert_eq!(metrics.damage_done_by_stat_plus_value, 1_000_000);
                    let HitRdpsOutcome::Computed(rdps) = hit.rdps else {
                        panic!("NPC stat-gain hit failed")
                    };
                    let expected_credit = if !hyper && !attribution.is_empty() {
                        1_000_000 - expected_without
                    } else {
                        0
                    };
                    assert!((rdps.rdps_damage_received - expected_credit).abs() <= 1);
                }
            }
        }
    }

    #[test]
    fn full_hit_counts_stacks_and_preserves_metrics_for_every_attribution_combination() {
        for stacks in [1, 2] {
            let player = run_hit(stacks, NpcDamageAttribution::empty(), false, true, true);
            let metrics = player.stat_damage_metrics.unwrap().npc_windows;
            let expected_without = (1_000_000.0 / (1.2 * (1.0 + 0.2 * f64::from(stacks)))) as i64;
            assert_eq!(
                metrics.npc_damage_taken.damage_done_by_stat,
                expected_without
            );
            assert_eq!(
                metrics.npc_damage_taken.damage_done_by_stat_plus_value,
                1_000_000
            );
            assert_eq!(metrics.incomplete_hits, 0);
            let expected_metrics = serde_json::to_value(metrics).unwrap();
            let HitRdpsOutcome::Computed(player_rdps) = player.rdps else {
                panic!("player attribution failed")
            };
            assert_eq!(player_rdps.rdps_damage_received, 0);
            for bits in 0..=15 {
                let attribution = NpcDamageAttribution::from_bits(bits).unwrap();
                let npc = run_hit(stacks, attribution, false, true, true);
                assert_eq!(
                    expected_metrics,
                    serde_json::to_value(npc.stat_damage_metrics.unwrap().npc_windows).unwrap()
                );
                let HitRdpsOutcome::Computed(result) = npc.rdps else {
                    panic!("NPC attribution failed")
                };
                assert_eq!(result.rdps_damage_received > 0, !attribution.is_empty());
                assert_eq!(
                    result.entity_attributions.len(),
                    usize::from(!attribution.is_empty())
                );
                if let Some(npc) = result.entity_attributions.first() {
                    assert_eq!(npc.source_entity_id, 2);
                    assert_eq!(npc.damage, result.rdps_damage_received);
                }
                for (flag, source) in [
                    (
                        NpcDamageAttribution::DOMINATION,
                        "domination_damage_rate_/$@[19]",
                    ),
                    (
                        NpcDamageAttribution::BROKEN_BONE,
                        "broken_bone_damage_rate_/$@[15,\"broken_bone\"]",
                    ),
                    (
                        NpcDamageAttribution::DAMAGE_TAKEN,
                        "npc_action_weakness_damage_rate_/$@[20]",
                    ),
                    (
                        NpcDamageAttribution::DAMAGE_TAKEN,
                        "target_physical_inc_sub_rate_1_/$@[16,420676006]",
                    ),
                    (
                        NpcDamageAttribution::COMBAT_EFFECTS,
                        "stagger_combat_effect_damage_rate_/$@[17,605100031]",
                    ),
                ] {
                    assert_eq!(
                        result.skill_group_attributions.iter().any(|entry| {
                            entry.source_entity_id == 2
                                && entry.group_name == source
                                && entry.damage > 0
                        }),
                        attribution.contains(flag),
                        "{attribution:?}: {source}",
                    );
                }
            }
        }
    }

    #[test]
    fn configured_npc_window_attribution_exposes_bonus_sources() {
        let analysis = run_hit(
            1,
            crate::live::ATTRIBUTE_NPC_BONUSES_TO_NPC,
            false,
            true,
            true,
        );
        let HitRdpsOutcome::Computed(result) = analysis.rdps else {
            panic!("configured NPC attribution failed")
        };
        assert_eq!(
            crate::live::ATTRIBUTE_NPC_BONUSES_TO_NPC,
            NpcDamageAttribution::DAMAGE_TAKEN
        );
        assert_eq!(
            result.rdps_damage_received,
            (1_000_000.0_f64 * (1.0 - 1.0 / 1.44)).round() as i64
        );
        assert_eq!(result.entity_attributions.len(), 1);
        assert_eq!(result.entity_attributions[0].source_entity_id, 2);
        assert_eq!(
            result.entity_attributions[0].damage,
            result.rdps_damage_received
        );
        for source in [
            "npc_action_weakness_damage_rate_/$@[20]",
            "target_physical_inc_sub_rate_1_/$@[16,420676006]",
        ] {
            assert!(
                result.skill_group_attributions.iter().any(|attribution| {
                    attribution.source_entity_id == 2
                        && attribution.group_name == source
                        && attribution.damage > 0
                }),
                "missing NPC contribution: {source}"
            );
        }
    }

    #[test]
    fn npc_window_rejects_other_party_sources_without_reassigning_them_to_the_boss() {
        initialize();
        let ids = Rc::new(RefCell::new(IdTracker::new()));
        let party = Rc::new(RefCell::new(PartyTracker::new(ids.clone())));
        let statuses = Rc::new(RefCell::new(StatusTracker::new(party.clone())));
        let mut tracker = EntityTracker::new(statuses, ids.clone(), party.clone());
        for (id, party_id) in [(1, 1), (3, 1), (4, 2)] {
            ids.borrow_mut().add_mapping(id + 100, id);
            party
                .borrow_mut()
                .add(1, party_id, id + 100, id, Some(format!("Player {id}")));
            let mut base = base_stats();
            base.owner_id = id;
            tracker.entities.insert(
                id,
                Entity {
                    id,
                    character_id: id + 100,
                    name: format!("Player {id}"),
                    entity_type: EntityType::Player,
                    class_id: 102,
                    level: 70,
                    inspect_snapshot: Some(InspectSnapshot {
                        stat_pairs: HashMap::from([(17, 0)]),
                        ..Default::default()
                    }),
                    inspect_base_stats: Some(InspectBaseStats {
                        owner_id: id,
                        class_id: 102,
                        stats: Arc::new(base),
                    }),
                    ..Default::default()
                },
            );
        }
        let attacker = tracker.entities[&1].clone();
        let target = drex(); // Queued target is intentionally absent from live entities.
        let make_effect = |buff_id, owner| {
            let mut entry = effect(buff_id, 1);
            entry.source_id = owner;
            entry.target_id = target.id;
            entry.unique_group = SKILL_BUFF_DATA[&buff_id].unique_group;
            entry.owner_player_stats_snapshot = Some(Arc::new(base_stats()));
            entry
        };
        let own_party = make_effect(361004, 3);
        let other_party = make_effect(480010, 4);
        let npc = make_effect(429970096, target.id);
        let dark = make_effect(32240, 3);
        let own_bracelet = make_effect(605100063, 3);
        let own_card = make_effect(610001002, 3);
        for attribution in [
            NpcDamageAttribution::empty(),
            NpcDamageAttribution::DAMAGE_TAKEN,
        ] {
            let analyze = |effects: &[StatusEffectDetails]| {
                analyze_hit_rdps(
                    &attacker,
                    &target,
                    1_000_000,
                    0,
                    0,
                    0,
                    &HitOption::NONE,
                    &HitFlag::NORMAL,
                    None,
                    None,
                    0,
                    false,
                    false,
                    &[],
                    effects,
                    1000,
                    &tracker,
                    None,
                    None,
                    attribution,
                    crate::live::ATTRIBUTE_ATROPINE_ATTACK_POWER_TO_POTION,
                )
            };
            let baseline_effects = [
                own_party.clone(),
                npc.clone(),
                dark.clone(),
                own_bracelet.clone(),
                own_card.clone(),
            ];
            let baseline = analyze(&baseline_effects);
            let mut observed_effects = baseline_effects.to_vec();
            observed_effects.extend([
                other_party.clone(),
                make_effect(480010, 0),
                make_effect(605100063, 4),
                make_effect(610001002, 4),
                make_effect(608244000, 4),
                make_effect(161210, 4),
            ]);
            let observed = analyze(&observed_effects);
            let HitRdpsOutcome::Computed(baseline) = baseline.rdps else {
                panic!("baseline")
            };
            let HitRdpsOutcome::Computed(observed) = observed.rdps else {
                panic!("observed")
            };
            assert_eq!(observed.rdps_damage_received, baseline.rdps_damage_received);
            let portions = |result: &HitRdpsResult| {
                result
                    .entity_attributions
                    .iter()
                    .map(|entry| (entry.source_entity_id, entry.damage))
                    .collect::<HashMap<_, _>>()
            };
            assert_eq!(portions(&observed), portions(&baseline));
            assert!(
                observed
                    .entity_attributions
                    .iter()
                    .any(|entry| entry.source_entity_id == 3)
            );
            assert!(
                observed
                    .entity_attributions
                    .iter()
                    .any(|entry| entry.source_entity_id == DARK_GRENADE_ENTITY_ID)
            );
            assert!(
                !observed
                    .skill_group_attributions
                    .iter()
                    .any(|entry| entry.group_name.contains("480010"))
            );
            for entry in observed
                .skill_group_attributions
                .iter()
                .filter(|entry| entry.source_entity_id == target.id)
            {
                assert_eq!(
                    entry.group_name,
                    "target_physical_inc_sub_rate_1_/$@[16,429970096]"
                );
            }
        }
        let filtered = filter_target_effects_for_attacker(
            &attacker,
            &target,
            &[own_party, other_party],
            &tracker,
            None,
        );
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].status_effect_id, 361004);
        let mut unresolved_stagger = make_effect(49000010, 0);
        unresolved_stagger.owner_player_stats_snapshot = None;
        let filtered = filter_target_effects_for_attacker(
            &attacker,
            &target,
            &[npc, unresolved_stagger, make_effect(480010, 0)],
            &tracker,
            None,
        );
        assert_eq!(
            filtered
                .iter()
                .map(|entry| entry.status_effect_id)
                .collect::<Vec<_>>(),
            vec![429970096, 49000010]
        );
    }

    #[test]
    fn unknown_windows_count_known_bonuses_and_hyper_awakening_stays_raw() {
        let partial = run_hit(1, NpcDamageAttribution::all(), false, false, false);
        let metrics = partial.stat_damage_metrics.unwrap().npc_windows;
        assert_eq!(metrics.incomplete_hits, 1);
        assert_eq!(metrics.missing_domination_hits, 1);
        assert_eq!(metrics.missing_weakness_hits, 1);
        assert!(metrics.broken_bone.damage_done_by_stat < 1_000_000);
        assert_eq!(
            metrics.npc_damage_taken.damage_done_by_stat,
            (1_000_000.0 / 1.2) as i64
        );
        assert!(matches!(partial.rdps, HitRdpsOutcome::Computed(_)));
        let hyper = run_hit(2, NpcDamageAttribution::all(), true, true, true);
        let metrics = hyper.stat_damage_metrics.unwrap().npc_windows;
        for stat in [
            metrics.domination,
            metrics.broken_bone,
            metrics.npc_damage_taken,
            metrics.stagger_combat_effect,
        ] {
            assert_eq!(stat.damage_done_by_stat, 1_000_000);
            assert_eq!(stat.damage_done_by_stat_plus_value, 1_000_000);
        }
        assert_eq!(metrics.incomplete_hits, 0);
        let HitRdpsOutcome::Computed(rdps) = hyper.rdps else {
            panic!("hyper awakening attribution failed")
        };
        assert_eq!(rdps.rdps_damage_received, 0);
        assert!(rdps.entity_attributions.is_empty());
    }
}

pub fn snapshot_owner_player_stats_for_buffs(
    owner_entity: &Entity,
    source_skill_id: Option<u32>,
    self_effects: &[StatusEffectDetails],
    eval_tick_ms: i64,
    entity_tracker: &EntityTracker,
) -> Option<PlayerStats> {
    let owner_snapshot = owner_entity.inspect_snapshot.as_ref()?;
    snapshot_owner_player_stats_from_snapshot(
        owner_entity,
        owner_snapshot,
        source_skill_id,
        self_effects,
        eval_tick_ms,
        entity_tracker,
    )
}

fn player_stats_from_inspect_snapshot(
    owner_entity: &Entity,
    snapshot: &InspectSnapshot,
    owner_id: u64,
    class_id: u32,
) -> PlayerStats {
    if let Some(cached) = &owner_entity.inspect_base_stats
        && cached.owner_id == owner_id
        && cached.class_id == class_id
    {
        return cached.stats.as_ref().clone();
    }

    let mut stats = PlayerStats::default();
    stats.load_from_snapshot(snapshot, owner_id, class_id);
    stats
}

fn snapshot_owner_player_stats_from_snapshot(
    owner_entity: &Entity,
    owner_snapshot: &InspectSnapshot,
    source_skill_id: Option<u32>,
    self_effects: &[StatusEffectDetails],
    eval_tick_ms: i64,
    entity_tracker: &EntityTracker,
) -> Option<PlayerStats> {
    let mut stats = player_stats_from_inspect_snapshot(
        owner_entity,
        owner_snapshot,
        owner_entity.id,
        owner_entity.class_id,
    );

    let mut runtime_state = owner_entity.runtime_state();
    runtime_state.identity_runtime_reliable =
        owner_entity.id != 0 && owner_entity.id == entity_tracker.local_entity_id;
    stats.apply_runtime_state_snapshot(runtime_state);

    let source_runtime_data =
        source_skill_id.and_then(|skill_id| owner_entity.skill_runtime_data.get(&skill_id));
    stats.apply_skill_runtime_data(0, source_runtime_data);
    apply_owner_snapshot_self_buffs(&mut stats, self_effects, entity_tracker, owner_entity);

    if let Some(source_skill_id) = source_skill_id {
        let skill_groups = get_skill_groups(source_skill_id);
        stats.apply_dynamic_effects(
            source_skill_id,
            source_skill_id,
            0,
            skill_groups,
            skill_groups,
            source_runtime_data,
            None,
            None,
            self_effects,
            &[],
            eval_tick_ms,
            false,
        );
    }

    Some(stats)
}

fn apply_owner_snapshot_self_buffs(
    stats: &mut PlayerStats,
    self_effects: &[StatusEffectDetails],
    entity_tracker: &EntityTracker,
    owner_entity: &Entity,
) {
    for effect in select_unique_group_effects(self_effects) {
        let Some(skill_buff) = SKILL_BUFF_DATA.get(&effect.status_effect_id) else {
            continue;
        };
        let source_entity_id = resolve_effect_source_id(
            &effect,
            skill_buff,
            owner_scope_for_effect(skill_buff, owner_entity.id, owner_entity.character_id),
            entity_tracker,
            None,
        );
        let effect_runtime_data = effect.source_skill_runtime_snapshot.as_ref();
        let Some(level_data) = get_level_data_resolved(
            skill_buff,
            effect.skill_level,
            effect_runtime_data,
            effect.stack_count,
        ) else {
            continue;
        };
        let buff_source = StatSource::SkillBuff(skill_buff.id as u32);

        for option in &level_data.passive_options {
            match option.option_type.as_str() {
                "stat" => {
                    let value =
                        get_passive_option_stat_value(option, effect.status_effect_id, Some(stats));
                    stats.add_stat_from_source(
                        &option.key_stat,
                        value,
                        source_entity_id,
                        buff_source.clone(),
                    );
                }
                "combat_effect" if option.key_index > 0 => {
                    stats.add_combat_effect_from_id(
                        option.key_index as u32,
                        source_entity_id,
                        buff_source.clone(),
                    );
                }
                "attack_power_amplify_multiplier" => {
                    stats.add_attack_power_amplify_multiplier(
                        option.value / 10000.0,
                        source_entity_id,
                        buff_source.clone(),
                    );
                }
                _ => apply_passive_addon_option(
                    stats,
                    option,
                    source_entity_id,
                    owner_entity.class_id,
                    buff_source.clone(),
                    STAT_PRIORITY_DEFAULT,
                ),
            }
        }
    }
}

fn resolve_self_source_stats<'a>(
    source_player_stats: Option<&'a Arc<PlayerStats>>,
    source_entity: Option<&Entity>,
    source_entity_id: u64,
    attacker_id: u64,
    attacker_character_id: u64,
    attacker_stats: &'a PlayerStats,
) -> Option<&'a PlayerStats> {
    let is_self_source = source_entity_id == attacker_id
        || source_entity.is_some_and(|entity| {
            attacker_character_id != 0
                && entity.character_id != 0
                && entity.character_id == attacker_character_id
        });
    if is_self_source {
        return Some(attacker_stats);
    }
    source_player_stats.map(Arc::as_ref)
}

fn require_source_player_stats(
    requirement: SourceStatsRequirement,
    source_player_stats: Option<&PlayerStats>,
    source_entity_id: u64,
    source_skill_id: u32,
    status_effect_id: u32,
    is_required: bool,
) -> Result<Option<&PlayerStats>, RdpsInvalidReason> {
    if let Some(source_player_stats) = source_player_stats {
        return Ok(Some(source_player_stats));
    }
    if is_required {
        return Err(RdpsInvalidReason::MissingRequiredSourceStats {
            source_entity_id,
            source_skill_id,
            status_effect_id,
            requirement,
        });
    }
    Ok(None)
}

fn append_source_contributions(
    stats: &mut PlayerStats,
    contributions: &mut Vec<ContributionFactor>,
    attacker_id: u64,
    attacker_class_id: u32,
    attacker_character_id: u64,
    attacker_stats: &PlayerStats,
    skill_id_real: u32,
    hit_flag: &HitFlag,
    damage_attr: Option<u8>,
    is_hyper_awakening: bool,
    current_skill_runtime_data: Option<&SkillRuntimeData>,
    se_on_source: &[StatusEffectDetails],
    event_timestamp: i64,
    entity_tracker: &EntityTracker,
    buffered_entities: Option<&HashMap<u64, Entity>>,
    buffered_owner_self_effects: Option<&HashMap<u64, Vec<StatusEffectDetails>>>,
    attribute_atropine_attack_power_to_potion: bool,
) -> Result<f64, RdpsInvalidReason> {
    let mut atropine_attack_power_rate = 0.0;
    let attacker_attack_power = stats
        .calculate_attack_power_pre_multipliers()
        .value()
        .max(1.0);

    for (effect, source_entity_id) in select_source_effects_for_affected_entity(
        attacker_id,
        attacker_character_id,
        se_on_source,
        entity_tracker,
        buffered_entities,
    ) {
        let Some(skill_buff) = SKILL_BUFF_DATA.get(&effect.status_effect_id) else {
            continue;
        };
        let source_priority =
            source_priority_for_entity(source_entity_id, entity_tracker, buffered_entities);
        let is_attributable_source =
            is_player_source_entity_id(source_entity_id, buffered_entities, entity_tracker);

        let effect_runtime_data = effect.source_skill_runtime_snapshot.as_ref();
        let Some(level_data) = get_level_data_resolved(
            skill_buff,
            effect.skill_level,
            effect_runtime_data,
            effect.stack_count,
        ) else {
            continue;
        };
        let source_skill_id = source_skill_id_from_effect(&effect);
        let source_entity =
            get_buffered_or_live_entity(source_entity_id, buffered_entities, entity_tracker);
        let is_self_source = source_entity_id == attacker_id
            || source_entity.is_some_and(|entity| {
                attacker_character_id != 0
                    && entity.character_id != 0
                    && entity.character_id == attacker_character_id
            });
        let source_snapshot =
            get_buffered_or_live_snapshot(source_entity_id, buffered_entities, entity_tracker);
        let source_class_id = source_entity
            .map(|entity| entity.class_id)
            .unwrap_or_default();
        // A pre-zone instance keeps the owner snapshot taken at its creation: the owner's build
        // may have changed since, and the fight-start inspect would describe the wrong build.
        let instance_owner_snapshot: Option<Arc<PlayerStats>> = buffered_owner_self_effects
            .filter(|_| !keeps_creation_owner_snapshot(&effect))
            .and_then(|_| {
                rebuild_missing_effect_owner_snapshot(
                    &effect,
                    source_entity_id,
                    source_entity,
                    buffered_entities,
                    buffered_owner_self_effects,
                    event_timestamp,
                    entity_tracker,
                )
            })
            .map(Arc::new)
            .or_else(|| effect.owner_player_stats_snapshot.clone());
        let source_player_stats: Option<Arc<PlayerStats>> =
            instance_owner_snapshot.clone().or_else(|| {
                source_snapshot.and_then(|snapshot| {
                    source_entity.map(|entity| {
                        Arc::new(load_player_stats_from_snapshot(
                            snapshot,
                            source_entity_id,
                            entity.class_id,
                        ))
                    })
                })
            });
        let source_player_stats_ref = resolve_self_source_stats(
            source_player_stats.as_ref(),
            source_entity,
            source_entity_id,
            attacker_id,
            attacker_character_id,
            attacker_stats,
        );
        // An identity buff's magnitude was fixed at the instance's creation, so the owner's own
        // copy follows the instance snapshot too; current attacker stats only fill a missing one.
        let identity_source_stats_ref: Option<&PlayerStats> = if is_self_source {
            instance_owner_snapshot
                .as_deref()
                .or(source_player_stats_ref)
        } else {
            source_player_stats_ref
        };
        let is_identity_buff = is_identity_skill_buff(skill_buff);
        let passive_source_stats_ref = if is_identity_buff {
            identity_source_stats_ref
        } else {
            source_player_stats_ref
        };
        let is_support = is_attributable_source
            && is_support_source(
                source_entity_id,
                skill_buff,
                entity_tracker,
                buffered_entities,
            );
        let buff_source = StatSource::SkillBuff(skill_buff.id as u32);

        for option in &level_data.passive_options {
            match option.option_type.as_str() {
                "stat" => {
                    let is_atropine_attack_power = is_self_source
                        && effect.status_effect_id == ATROPINE_BUFF_ID
                        && option.key_stat == "attack_power_rate";
                    let attack_power_before = if is_atropine_attack_power {
                        stats.attack_power_rate.value()
                    } else {
                        0.0
                    };
                    let stat_owner_id =
                        if attribute_atropine_attack_power_to_potion && is_atropine_attack_power {
                            ATROPINE_ENTITY_ID
                        } else {
                            source_entity_id
                        };
                    // A receiver-side measurement pins this instance's applied value.
                    let measured_stat_value = effect
                        .measured_stat
                        .filter(|measured| identity_stat_key(measured.stat_type) == option.key_stat)
                        .map(|measured| measured.value);
                    apply_source_passive_stat(
                        stats,
                        option,
                        skill_buff,
                        stat_owner_id,
                        effect.status_effect_id,
                        source_class_id,
                        source_skill_id,
                        passive_source_stats_ref,
                        is_attributable_source,
                        is_self_source,
                        measured_stat_value,
                        buff_source.clone(),
                        source_priority,
                    )?;
                    if is_atropine_attack_power {
                        atropine_attack_power_rate +=
                            stats.attack_power_rate.value() - attack_power_before;
                    }
                }
                "combat_effect" if option.key_index > 0 => stats.add_combat_effect_from_id(
                    option.key_index as u32,
                    source_entity_id,
                    buff_source.clone(),
                ),
                "attack_power_amplify_multiplier" => stats
                    .add_attack_power_amplify_multiplier_with_priority(
                        option.value / 10000.0,
                        source_entity_id,
                        buff_source.clone(),
                        source_priority,
                    ),
                _ => apply_passive_addon_option(
                    stats,
                    option,
                    source_entity_id,
                    attacker_class_id,
                    buff_source.clone(),
                    source_priority,
                ),
            }
        }

        if skill_buff.buff_type == "attack_power_amplify" && !is_hyper_awakening {
            let Some(status_effect_values) = level_data.status_effect_values.as_ref() else {
                continue;
            };
            let Some(percent_buff_raw) = status_effect_values.first() else {
                continue;
            };
            let percent_buff = *percent_buff_raw / 10000.0;
            if percent_buff <= 0.0 {
                continue;
            }

            let source_player_stats = require_source_player_stats(
                SourceStatsRequirement::AttackPowerAmplify,
                source_player_stats_ref,
                source_entity_id,
                source_skill_id,
                effect.status_effect_id,
                is_attributable_source,
            )?;
            let Some(source_player_stats) = source_player_stats else {
                continue;
            };

            let source_base_attack_power =
                source_player_stats.calculate_base_attack_power().value();
            if source_base_attack_power <= 0.0 {
                continue;
            }

            let percent_buff = percent_buff
                * (1.0
                    + get_ally_attack_power_power(source_player_stats)
                    + get_skill_attack_power_multiplier(source_player_stats, source_skill_id));
            let buff_value = source_base_attack_power * percent_buff;
            let factor = (source_base_attack_power * percent_buff) / attacker_attack_power;
            if factor > 0.0 {
                stats.attack_power_addend.add_with_priority(
                    buff_value,
                    attacker_id,
                    source_entity_id,
                    buff_source.clone(),
                    source_priority,
                );
                if is_attributable_source && !is_self_source {
                    contributions.push(ContributionFactor {
                        rdps_type: RDPS_TYPE_DAMAGE_BUFF,
                        source_entity_id,
                        source_skill_id,
                        factor,
                        is_support,
                    });
                }
            }
        }

        if skill_buff.id == 192833
            && stats
                .get_skill_identity_category(skill_id_real, current_skill_runtime_data)
                .as_deref()
                .is_some_and(|category| identity_category_matches(category, "arcana_normal"))
        {
            stats.critical_hit_rate.add_with_priority(
                0.2,
                attacker_id,
                source_entity_id,
                buff_source.clone(),
                source_priority,
            );
        }

        let (normal_damage_factor, hyper_damage_factor) = get_source_passive_factors(
            &level_data.passive_options,
            hit_flag,
            damage_attr,
            is_hyper_awakening,
        );
        let normal_damage_factor = if normal_damage_factor > 0.0 {
            normal_damage_factor
                * get_source_damage_multiplier(
                    skill_buff,
                    source_skill_id,
                    effect.status_effect_id,
                    source_class_id,
                    source_entity_id,
                    passive_source_stats_ref,
                    is_attributable_source,
                    is_self_source,
                )?
        } else {
            normal_damage_factor
        };
        if normal_damage_factor > 0.0 && is_attributable_source && !is_self_source {
            contributions.push(ContributionFactor {
                rdps_type: RDPS_TYPE_DAMAGE_BUFF,
                source_entity_id,
                source_skill_id,
                factor: normal_damage_factor,
                is_support,
            });
        }
        if hyper_damage_factor > 0.0 && is_attributable_source && !is_self_source {
            contributions.push(ContributionFactor {
                rdps_type: RDPS_TYPE_HYPER,
                source_entity_id,
                source_skill_id,
                factor: hyper_damage_factor,
                is_support,
            });
        }
    }
    Ok(atropine_attack_power_rate)
}

/// Whether the effect's resolved level data (including runtime-added stats) carries a passive
/// `stat` option for `key_stat`.
pub(crate) fn effect_provides_passive_stat(effect: &StatusEffectDetails, key_stat: &str) -> bool {
    let Some(skill_buff) = SKILL_BUFF_DATA
        .try_get()
        .and_then(|data| data.get(&effect.status_effect_id))
    else {
        return false;
    };
    get_level_data_resolved(
        skill_buff,
        effect.skill_level,
        effect.source_skill_runtime_snapshot.as_ref(),
        effect.stack_count,
    )
    .is_some_and(|level_data| {
        level_data.passive_options.iter().any(|option| {
            option.option_type.eq_ignore_ascii_case("stat") && option.key_stat == key_stat
        })
    })
}

/// Evaluates a player's stats with the given tracked buffs through the same path hit analysis
/// uses for source effects; inspect calibration compares the result with the stat sheet.
pub(crate) fn evaluate_stats_with_tracked_buffs(
    receiver: &Entity,
    se_on_source: &[StatusEffectDetails],
    entity_tracker: &EntityTracker,
) -> Option<PlayerStats> {
    let snapshot = receiver.inspect_snapshot.as_ref()?;
    let mut stats =
        player_stats_from_inspect_snapshot(receiver, snapshot, receiver.id, receiver.class_id);
    let base_stats = stats.clone();
    let mut contributions = Vec::new();
    append_source_contributions(
        &mut stats,
        &mut contributions,
        receiver.id,
        receiver.class_id,
        receiver.character_id,
        &base_stats,
        0,
        &HitFlag::NORMAL,
        None,
        false,
        None,
        se_on_source,
        chrono::Utc::now().timestamp_millis(),
        entity_tracker,
        None,
        None,
        false,
    )
    .ok()?;
    Some(stats)
}

fn apply_source_passive_stat(
    stats: &mut PlayerStats,
    option: &crate::models::PassiveOption<impl Copy + Into<f64>>,
    skill_buff: &crate::models::SkillBuffData,
    source_entity_id: u64,
    status_effect_id: u32,
    source_class_id: u32,
    source_skill_id: u32,
    source_player_stats: Option<&PlayerStats>,
    is_attributable_source: bool,
    is_self_source: bool,
    measured_stat_value: Option<i64>,
    buff_source: StatSource,
    source_priority: i32,
) -> Result<(), RdpsInvalidReason> {
    let mut value = get_passive_option_stat_value(option, status_effect_id, source_player_stats);
    if let Some(measured_stat_value) = measured_stat_value {
        // The receiver's inspect stat sheet fixed this instance's applied value, so the owner
        // snapshot no longer matters for it.
        value = measured_stat_value;
    } else if matches!(
        option.key_stat.as_str(),
        "skill_damage_sub_rate_1" | "skill_damage_sub_rate_2"
    ) && let Some(source_player_stats) = require_source_player_stats(
        SourceStatsRequirement::IdentityPassiveStat,
        source_player_stats,
        source_entity_id,
        source_skill_id,
        status_effect_id,
        is_attributable_source
            && option.value.into() != 0.0
            && (is_identity_skill_buff(skill_buff)
                || option
                    .key_stat
                    .eq_ignore_ascii_case("skill_damage_sub_rate_2")),
    )? {
        if is_identity_skill_buff(skill_buff) {
            value = ((value as f64)
                * get_identity_buff_multiplier(
                    source_player_stats,
                    source_class_id,
                    source_skill_id,
                    is_self_source,
                ))
            .round() as i64;
        } else if option
            .key_stat
            .eq_ignore_ascii_case("skill_damage_sub_rate_2")
        {
            value = ((value as f64)
                * (1.0
                    + get_ally_identity_damage_power(source_player_stats)
                    + get_skill_status_effect_multiplier(source_player_stats, source_skill_id)))
            .round() as i64;
        }
    }
    stats.add_stat_from_source_with_priority(
        &option.key_stat,
        value,
        source_entity_id,
        buff_source,
        source_priority,
    );
    Ok(())
}

fn append_target_contributions(
    stats: &mut PlayerStats,
    contributions: &mut Vec<ContributionFactor>,
    attacker: &Entity,
    attacker_character_id: u64,
    attacker_stats: &PlayerStats,
    skill_id: u32,
    skill_effect_id: u32,
    hit_option: &HitOption,
    hit_flag: &HitFlag,
    can_crit: bool,
    damage_attr: Option<u8>,
    damage_type: u8,
    is_hyper_awakening: bool,
    target: &Entity,
    se_on_target: &[StatusEffectDetails],
    event_timestamp: i64,
    entity_tracker: &EntityTracker,
    buffered_entities: Option<&HashMap<u64, Entity>>,
    buffered_owner_self_effects: Option<&HashMap<u64, Vec<StatusEffectDetails>>>,
) -> Result<(), RdpsInvalidReason> {
    if is_hyper_awakening {
        return Ok(());
    }

    let selected_effects = select_target_effects(
        attacker,
        target,
        se_on_target,
        entity_tracker,
        buffered_entities,
    );
    for (effect, source_entity_id) in selected_effects {
        let Some(skill_buff) = SKILL_BUFF_DATA.get(&effect.status_effect_id) else {
            continue;
        };
        let is_dark_grenade = is_dark_grenade_buff(effect.status_effect_id);
        if source_entity_id == 0 {
            continue;
        }
        let source_priority = if is_dark_grenade {
            STAT_PRIORITY_DEFAULT
        } else {
            source_priority_for_entity(source_entity_id, entity_tracker, buffered_entities)
        };
        let is_self_source = !is_dark_grenade
            && is_same_player(
                attacker,
                source_entity_id,
                buffered_entities,
                entity_tracker,
            );
        let is_attributable_source = is_dark_grenade
            || is_player_source_entity_id(source_entity_id, buffered_entities, entity_tracker);
        let npc_self_effect = is_npc_self_effect(&effect, target);
        if !npc_self_effect
            && !should_apply_target_effect(
                skill_buff,
                attacker,
                source_entity_id,
                entity_tracker,
                buffered_entities,
            )
        {
            continue;
        }
        let source_skill_id = source_skill_id_from_effect(&effect);
        let raw_level_data = get_level_data(skill_buff, effect.skill_level);
        let effect_runtime_data = effect.source_skill_runtime_snapshot.as_ref();
        let Some(level_data) = get_level_data_resolved(
            skill_buff,
            effect.skill_level,
            effect_runtime_data,
            effect.stack_count,
        ) else {
            continue;
        };
        let is_support = !is_dark_grenade
            && is_attributable_source
            && is_support_source(
                source_entity_id,
                skill_buff,
                entity_tracker,
                buffered_entities,
            );
        let source_entity = if is_dark_grenade {
            None
        } else {
            get_buffered_or_live_entity(source_entity_id, buffered_entities, entity_tracker)
        };
        let source_snapshot = if is_dark_grenade {
            None
        } else {
            get_buffered_or_live_snapshot(source_entity_id, buffered_entities, entity_tracker)
        };
        let source_player_stats: Option<Arc<PlayerStats>> = if is_dark_grenade {
            None
        } else {
            buffered_owner_self_effects
                .filter(|_| !keeps_creation_owner_snapshot(&effect))
                .and_then(|_| {
                    rebuild_missing_effect_owner_snapshot(
                        &effect,
                        source_entity_id,
                        source_entity,
                        buffered_entities,
                        buffered_owner_self_effects,
                        event_timestamp,
                        entity_tracker,
                    )
                })
                .map(Arc::new)
                .or_else(|| effect.owner_player_stats_snapshot.clone())
                .or_else(|| {
                    source_snapshot.and_then(|snapshot| {
                        source_entity.map(|entity| {
                            Arc::new(load_player_stats_from_snapshot(
                                snapshot,
                                source_entity_id,
                                entity.class_id,
                            ))
                        })
                    })
                })
        };
        let source_player_stats_ref = resolve_self_source_stats(
            source_player_stats.as_ref(),
            source_entity,
            source_entity_id,
            attacker.id,
            attacker_character_id,
            attacker_stats,
        );
        let buff_source = StatSource::SkillBuff(skill_buff.id as u32);
        for option in &level_data.passive_options {
            // NPC self effects belong to the attacker's target multiplier, not a support
            // contribution; other sources keep their credit inside the same bucket.
            match target_damage_taken_bonus(option, damage_attr) {
                Some(TargetDamageTakenBonus::Incoming(key_stat, bonus)) => {
                    if npc_self_effect {
                        stats.add_target_incoming_damage_stat(key_stat, bonus, buff_source.clone());
                    } else {
                        stats.add_target_incoming_damage_stat_from_source(
                            key_stat,
                            bonus,
                            source_entity_id,
                            buff_source.clone(),
                        );
                    }
                }
                Some(TargetDamageTakenBonus::Elemental(bonus)) => {
                    if npc_self_effect {
                        stats.add_target_elemental_damage_taken_bonus(bonus, buff_source.clone());
                    } else {
                        stats.add_target_elemental_damage_taken_bonus_from_source(
                            bonus,
                            source_entity_id,
                            buff_source.clone(),
                        );
                    }
                }
                None => {}
            }
            // DEF_X / RES_X target debuffs (Dark Grenade, the Dagger bracelet effect) keep their applier's
            // credit; a grenade's source is already the shared grenade entity.
            if let Some(factor) = apply_defense_x_target_passive_stat(
                stats,
                attacker.id,
                source_entity_id,
                option,
                damage_type,
                buff_source.clone(),
                source_priority,
            ) && factor > 0.0
                && is_attributable_source
                && !is_self_source
            {
                contributions.push(ContributionFactor {
                    rdps_type: RDPS_TYPE_TARGET_DEBUFF,
                    source_entity_id,
                    source_skill_id,
                    factor,
                    is_support,
                });
            }
        }
        if skill_buff.buff_type == "skill_damage_amplify" {
            let Some(status_effect_values) = level_data.status_effect_values.as_ref() else {
                continue;
            };
            let Some(raw_status_effect_values) =
                raw_level_data.and_then(|level_data| level_data.status_effect_values.as_ref())
            else {
                continue;
            };
            if status_effect_values.len() > 1 {
                let skill_id_to_buff = raw_status_effect_values
                    .first()
                    .copied()
                    .unwrap_or_default() as u32;
                let skill_effect_id_to_buff =
                    raw_status_effect_values.get(4).copied().unwrap_or_default() as u32;
                if (skill_id_to_buff == 0 || skill_id_to_buff == skill_id)
                    && (skill_effect_id_to_buff == 0 || skill_effect_id_to_buff == skill_effect_id)
                {
                    let mut factor = status_effect_values[1] / 10000.0;
                    if factor <= 0.0 {
                        continue;
                    }
                    let Some(source_player_stats) = require_source_player_stats(
                        SourceStatsRequirement::SkillDamageAmplify,
                        source_player_stats_ref,
                        source_entity_id,
                        source_skill_id,
                        effect.status_effect_id,
                        is_attributable_source && !is_dark_grenade,
                    )?
                    else {
                        continue;
                    };
                    let mut multiplier = 1.0
                        + get_skill_status_effect_multiplier(source_player_stats, source_skill_id);
                    if SUPPORT_MARKING_GROUP.contains(&skill_buff.unique_group) {
                        multiplier += get_ally_brand_power(source_player_stats);
                    }
                    factor *= multiplier;
                    if factor > 0.0 {
                        stats.skill_damage_amplify.add_with_priority(
                            factor,
                            attacker.id,
                            source_entity_id,
                            buff_source,
                            source_priority,
                        );
                        if is_attributable_source && !is_self_source {
                            contributions.push(ContributionFactor {
                                rdps_type: RDPS_TYPE_TARGET_DEBUFF,
                                source_entity_id,
                                source_skill_id,
                                factor,
                                is_support,
                            });
                        }
                    }
                }
            }
        }

        let direct_factor = get_target_direct_factor(
            skill_buff,
            &level_data,
            hit_option,
            hit_flag,
            can_crit,
            damage_attr,
            damage_type,
        );
        apply_target_direct_stats(
            stats,
            attacker.id,
            source_entity_id,
            skill_buff,
            &level_data,
            hit_option,
            hit_flag,
            damage_attr,
            damage_type,
            source_priority,
        );
        if direct_factor > 0.0 && is_attributable_source && !is_self_source {
            contributions.push(ContributionFactor {
                rdps_type: RDPS_TYPE_TARGET_DEBUFF,
                source_entity_id,
                source_skill_id,
                factor: direct_factor,
                is_support,
            });
        }
    }
    Ok(())
}

fn get_source_passive_factors(
    passive_options: &[crate::models::PassiveOption<f64>],
    hit_flag: &HitFlag,
    damage_attr: Option<u8>,
    is_hyper_awakening: bool,
) -> (f64, f64) {
    let mut normal_damage_factor = 0.0;
    let mut hyper_damage_factor = 0.0;
    let is_critical = is_critical_hit(hit_flag);

    for option in passive_options {
        let factor = option.value.trunc() / 10000.0;
        if factor == 0.0 {
            continue;
        }

        match option.key_stat.as_str() {
            "ultimate_awakening_dam_rate" | "awakening_dam_rate" if is_hyper_awakening => {
                hyper_damage_factor += factor;
            }
            "attack_power_rate"
            | "attack_power_sub_rate_1"
            | "attack_power_sub_rate_2"
            | "skill_damage_sub_rate_1"
            | "skill_damage_sub_rate_2"
            | "skill_damage_rate"
            | "evolution_dam_rate"
                if !is_hyper_awakening =>
            {
                normal_damage_factor += factor;
            }
            "critical_dam_rate" if !is_hyper_awakening && is_critical => {
                normal_damage_factor += factor;
            }
            "fire_dam_rate" if !is_hyper_awakening && damage_attr == Some(1) => {
                normal_damage_factor += factor;
            }
            "ice_dam_rate" if !is_hyper_awakening && damage_attr == Some(2) => {
                normal_damage_factor += factor;
            }
            "electricity_dam_rate" if !is_hyper_awakening && damage_attr == Some(3) => {
                normal_damage_factor += factor;
            }
            "earth_dam_rate" if !is_hyper_awakening && damage_attr == Some(5) => {
                normal_damage_factor += factor;
            }
            "dark_dam_rate" if !is_hyper_awakening && damage_attr == Some(6) => {
                normal_damage_factor += factor;
            }
            "holy_dam_rate" if !is_hyper_awakening && damage_attr == Some(7) => {
                normal_damage_factor += factor;
            }
            _ => {}
        }
    }

    (normal_damage_factor, hyper_damage_factor)
}

pub fn resolve_skill_effect_flags(skill_effect_id: u32, is_hyper_awakening: bool) -> (bool, bool) {
    if is_hyper_awakening {
        return (false, false);
    }

    let Some(skill_effect) = SKILL_EFFECT_DATA.get(&skill_effect_id) else {
        return (true, true);
    };
    let Some(flags) = skill_effect.values.get(9).copied() else {
        return (true, true);
    };

    let can_crit = (flags & (1 << 1)) == 0 && (flags & (1 << 2)) == 0;
    if can_crit {
        (true, true)
    } else {
        (false, false)
    }
}

fn get_skill_groups(skill_id: u32) -> &'static [u32] {
    SKILL_DATA
        .get(&skill_id)
        .and_then(|skill| skill.groups.as_deref())
        .unwrap_or(&[])
}

fn get_buffered_or_live_entity<'a>(
    entity_id: u64,
    buffered_entities: Option<&'a HashMap<u64, Entity>>,
    entity_tracker: &'a EntityTracker,
) -> Option<&'a Entity> {
    buffered_entities
        .and_then(|entities| entities.get(&entity_id))
        .or_else(|| entity_tracker.known_effect_owner(entity_id))
}

fn get_buffered_or_live_snapshot<'a>(
    entity_id: u64,
    buffered_entities: Option<&'a HashMap<u64, Entity>>,
    entity_tracker: &'a EntityTracker,
) -> Option<&'a InspectSnapshot> {
    get_buffered_or_live_entity(entity_id, buffered_entities, entity_tracker)
        .and_then(|entity| entity.inspect_snapshot.as_ref())
        .or_else(|| entity_tracker.get_inspect_snapshot(entity_id))
}

fn source_priority_for_entity(
    entity_id: u64,
    entity_tracker: &EntityTracker,
    buffered_entities: Option<&HashMap<u64, Entity>>,
) -> i32 {
    match resolve_source_role(entity_id, entity_tracker, buffered_entities) {
        SourceRole::ConfirmedSupport => STAT_PRIORITY_SUPPORT,
        SourceRole::ConfirmedDps | SourceRole::Unknown => STAT_PRIORITY_DEFAULT,
    }
}

fn resolve_source_role(
    entity_id: u64,
    entity_tracker: &EntityTracker,
    buffered_entities: Option<&HashMap<u64, Entity>>,
) -> SourceRole {
    // Prefer live tracker state during bootstrap replay; buffered entities can be stale.
    if let Some(role) = entity_tracker
        .get_entity_ref(entity_id)
        .and_then(role_from_entity_inspect)
    {
        return role;
    }
    if let Some(role) = entity_tracker
        .get_inspect_snapshot(entity_id)
        .and_then(role_from_inspect_snapshot)
    {
        return role;
    }
    if let Some(buffered_entity) = buffered_entities.and_then(|entities| entities.get(&entity_id))
        && let Some(role) = role_from_rebound_live_entity(buffered_entity, entity_tracker)
    {
        return role;
    }
    SourceRole::Unknown
}

fn role_from_rebound_live_entity(
    buffered_entity: &Entity,
    entity_tracker: &EntityTracker,
) -> Option<SourceRole> {
    let live_entity = entity_tracker.entities.values().find(|entity| {
        matches!(entity.entity_type, crate::models::EntityType::Player)
            && ((buffered_entity.character_id != 0
                && entity.character_id == buffered_entity.character_id)
                || (!buffered_entity.name.is_empty()
                    && entity.name == buffered_entity.name
                    && entity.class_id == buffered_entity.class_id))
    })?;
    role_from_entity_inspect(live_entity).or_else(|| {
        entity_tracker
            .get_inspect_snapshot(live_entity.id)
            .and_then(role_from_inspect_snapshot)
    })
}

fn role_from_entity_inspect(entity: &Entity) -> Option<SourceRole> {
    entity
        .inspect_info
        .as_ref()
        .and_then(|inspect| {
            inspect
                .ark_passive_data
                .as_ref()
                .and_then(role_from_ark_passive_data)
                .or_else(|| {
                    inspect
                        .engravings
                        .as_ref()
                        .and_then(|engravings| role_from_engraving_ids(engravings.iter().copied()))
                })
        })
        .or_else(|| {
            entity
                .inspect_snapshot
                .as_ref()
                .and_then(role_from_inspect_snapshot)
        })
}

fn role_from_inspect_snapshot(snapshot: &InspectSnapshot) -> Option<SourceRole> {
    snapshot
        .ark_passive_data
        .as_ref()
        .and_then(role_from_ark_passive_data)
        .or_else(|| {
            role_from_engraving_ids(snapshot.engravings.iter().map(|engraving| engraving.id))
        })
}

fn role_from_ark_passive_data(data: &ArkPassiveData) -> Option<SourceRole> {
    data.enlightenment.as_deref().and_then(|nodes| {
        nodes
            .iter()
            .find_map(|node| role_from_ark_passive_id(node.id))
    })
}

fn role_from_ark_passive_id(id: u32) -> Option<SourceRole> {
    match id {
        2360010 | 2210000 | 2310000 | 2480100 => Some(SourceRole::ConfirmedSupport),
        2360000 | 2210100 | 2310600 | 2480000 => Some(SourceRole::ConfirmedDps),
        _ => None,
    }
}

fn role_from_engraving_ids(ids: impl Iterator<Item = u32>) -> Option<SourceRole> {
    ids.filter_map(|id| ENGRAVING_DATA.get(&id))
        .filter_map(|engraving| engraving.name.as_deref())
        .find_map(role_from_spec)
}

fn role_from_spec(spec: &str) -> Option<SourceRole> {
    if is_support_spec(spec) {
        return Some(SourceRole::ConfirmedSupport);
    }
    if matches!(
        spec,
        "Judgment" | "True Courage" | "Recurrence" | "Shining Knight"
    ) {
        return Some(SourceRole::ConfirmedDps);
    }
    None
}

fn is_player_source_entity_id(
    entity_id: u64,
    buffered_entities: Option<&HashMap<u64, Entity>>,
    entity_tracker: &EntityTracker,
) -> bool {
    get_buffered_or_live_entity(entity_id, buffered_entities, entity_tracker)
        .is_some_and(|entity| matches!(entity.entity_type, crate::models::EntityType::Player))
}

/// An established creation snapshot is not revalued by a later inspect.
fn keeps_creation_owner_snapshot(effect: &StatusEffectDetails) -> bool {
    effect.owner_player_stats_snapshot.is_some()
}

fn rebuild_missing_effect_owner_snapshot(
    effect: &StatusEffectDetails,
    source_entity_id: u64,
    source_entity: Option<&Entity>,
    buffered_entities: Option<&HashMap<u64, Entity>>,
    buffered_owner_self_effects: Option<&HashMap<u64, Vec<StatusEffectDetails>>>,
    event_timestamp: i64,
    entity_tracker: &EntityTracker,
) -> Option<PlayerStats> {
    let owner_self_effects = buffered_owner_self_effects?.get(&source_entity_id)?;
    let source_entity = source_entity?;
    let owner_snapshot =
        get_buffered_or_live_snapshot(source_entity_id, buffered_entities, entity_tracker)?;
    snapshot_owner_player_stats_from_snapshot(
        source_entity,
        owner_snapshot,
        effect.source_skill_id,
        owner_self_effects,
        event_timestamp,
        entity_tracker,
    )
}

fn get_buffered_or_live_skill_runtime_data<'a>(
    entity_id: u64,
    skill_id: u32,
    buffered_entities: Option<&'a HashMap<u64, Entity>>,
    entity_tracker: &'a EntityTracker,
) -> Option<&'a crate::live::entity_tracker::SkillRuntimeData> {
    if let Some(buffered_entities) = buffered_entities {
        return buffered_entities
            .get(&entity_id)
            .and_then(|entity| entity.skill_runtime_data.get(&skill_id));
    }

    entity_tracker.get_skill_runtime_data(entity_id, skill_id)
}

fn is_same_player(
    attacker: &Entity,
    source_entity_id: u64,
    buffered_entities: Option<&HashMap<u64, Entity>>,
    entity_tracker: &EntityTracker,
) -> bool {
    if attacker.id == source_entity_id {
        return true;
    }

    get_buffered_or_live_entity(source_entity_id, buffered_entities, entity_tracker).is_some_and(
        |source_entity| {
            attacker.character_id != 0
                && source_entity.character_id != 0
                && attacker.character_id == source_entity.character_id
        },
    )
}

fn should_apply_target_effect(
    skill_buff: &crate::models::SkillBuffData,
    attacker: &Entity,
    source_entity_id: u64,
    entity_tracker: &EntityTracker,
    buffered_entities: Option<&HashMap<u64, Entity>>,
) -> bool {
    if get_buffered_or_live_entity(source_entity_id, buffered_entities, entity_tracker)
        .is_some_and(|source| source.npc_id != 0)
    {
        return true;
    }
    if is_party_wide_skill_buff(skill_buff) {
        if is_same_party_target_effect_source(
            attacker,
            source_entity_id,
            entity_tracker,
            buffered_entities,
        ) {
            return true;
        }
        return false;
    }
    if is_self_target_skill_buff(skill_buff)
        && !is_same_player(
            attacker,
            source_entity_id,
            buffered_entities,
            entity_tracker,
        )
    {
        return false;
    }
    true
}

fn is_npc_self_effect(effect: &StatusEffectDetails, target: &Entity) -> bool {
    target.npc_id != 0 && effect.source_id == target.id
}

pub fn filter_target_effects_for_attacker(
    attacker: &Entity,
    target: &Entity,
    se_on_target: &[StatusEffectDetails],
    entity_tracker: &EntityTracker,
    buffered_entities: Option<&HashMap<u64, Entity>>,
) -> Vec<StatusEffectDetails> {
    if se_on_target.is_empty() {
        return Vec::new();
    }
    se_on_target
        .iter()
        .filter(|effect| {
            let Some(skill_buff) = SKILL_BUFF_DATA.get(&effect.status_effect_id) else {
                return true;
            };
            if is_npc_self_effect(effect, target)
                || (target.npc_id != 0 && skill_buff.buff_type == "paralyzation")
            {
                return true;
            }
            // Skip the source resolution when the buff can't be filtered out anyway.
            if !is_party_wide_skill_buff(skill_buff) && !is_self_target_skill_buff(skill_buff) {
                return true;
            }
            let source_entity_id = resolve_effect_source_id(
                effect,
                skill_buff,
                owner_scope_for_effect(skill_buff, attacker.id, attacker.character_id),
                entity_tracker,
                buffered_entities,
            );
            if source_entity_id == 0 {
                return false;
            }
            should_apply_target_effect(
                skill_buff,
                attacker,
                source_entity_id,
                entity_tracker,
                buffered_entities,
            )
        })
        .cloned()
        .collect()
}

enum TargetDamageTakenBonus<'a> {
    /// One of the six incoming-damage stats; the hit's damage type selects which apply.
    Incoming(&'a str, f64),
    /// A resistance modifier matching the hit's damage attribute, as a damage bonus.
    Elemental(f64),
}

fn target_damage_taken_bonus(
    option: &crate::models::PassiveOption<f64>,
    damage_attr: Option<u8>,
) -> Option<TargetDamageTakenBonus<'_>> {
    if !option.option_type.eq_ignore_ascii_case("stat") {
        return None;
    }

    let value = option.value.trunc() / 10000.0;
    if value == 0.0 {
        return None;
    }

    if PlayerStats::is_target_incoming_damage_stat(&option.key_stat) {
        return Some(TargetDamageTakenBonus::Incoming(&option.key_stat, value));
    }

    // FIRE_DAM_RATE and the like only appear on paradise effects whose descriptions read
    // like -resistance (e.g. Humidity), so resistance modifiers act as damage taken here.
    if matches!(
        (option.key_stat.as_str(), damage_attr),
        ("fire_res_rate", Some(1))
            | ("ice_res_rate", Some(2))
            | ("electricity_res_rate", Some(3))
            | ("earth_res_rate", Some(5))
            | ("dark_res_rate", Some(6))
            | ("holy_res_rate", Some(7))
    ) {
        return Some(TargetDamageTakenBonus::Elemental(-value));
    }

    None
}

/// Applies a `def_x` / `res_x` target debuff to the DEF_X defense layer credited to `source_entity_id`
/// and returns the buff's standalone damage factor when it affects the hit's damage type.
fn apply_defense_x_target_passive_stat(
    stats: &mut PlayerStats,
    attacker_id: u64,
    source_entity_id: u64,
    option: &crate::models::PassiveOption<f64>,
    damage_type: u8,
    buff_source: StatSource,
    source_priority: i32,
) -> Option<f64> {
    if !option.option_type.eq_ignore_ascii_case("stat") {
        return None;
    }

    let value = option.value.trunc() / 10000.0;
    if value == 0.0 {
        return None;
    }

    let defense_reduction = -value;
    let standalone_damage_factor = defense_reduction_multiplier(defense_reduction) - 1.0;
    match option.key_stat.as_str() {
        "def_x" => {
            stats.physical_defense_x_break.add_with_priority(
                defense_reduction,
                attacker_id,
                source_entity_id,
                buff_source,
                source_priority,
            );
            (damage_type == 0).then_some(standalone_damage_factor)
        }
        "res_x" => {
            stats.magical_defense_x_break.add_with_priority(
                defense_reduction,
                attacker_id,
                source_entity_id,
                buff_source,
                source_priority,
            );
            (damage_type != 0).then_some(standalone_damage_factor)
        }
        _ => None,
    }
}

fn is_same_party_target_effect_source(
    attacker: &Entity,
    source_entity_id: u64,
    entity_tracker: &EntityTracker,
    buffered_entities: Option<&HashMap<u64, Entity>>,
) -> bool {
    get_buffered_or_live_entity(source_entity_id, buffered_entities, entity_tracker)
        .is_some_and(|source| entity_tracker.are_same_party_players(attacker, source))
}
fn is_party_wide_skill_buff(skill_buff: &crate::models::SkillBuffData) -> bool {
    skill_buff.target.eq_ignore_ascii_case("party")
        || skill_buff.target.eq_ignore_ascii_case("self_party")
        || (skill_buff.target.eq_ignore_ascii_case("none")
            && skill_buff
                .icon_show_type
                .as_deref()
                .is_some_and(|icon| icon.eq_ignore_ascii_case("caster_or_party")))
}

fn is_self_target_skill_buff(skill_buff: &crate::models::SkillBuffData) -> bool {
    skill_buff.target.eq_ignore_ascii_case("self")
}

fn get_target_direct_factor(
    skill_buff: &crate::models::SkillBuffData,
    level_data: &PerLevelData<f64>,
    hit_option: &HitOption,
    _hit_flag: &HitFlag,
    can_crit: bool,
    damage_attr: Option<u8>,
    damage_type: u8,
) -> f64 {
    let Some(status_effect_values) = level_data.status_effect_values.as_ref() else {
        return 0.0;
    };

    match skill_buff.buff_type.as_str() {
        "directional_attack_amplify" => match hit_option {
            HitOption::FRONTAL_ATTACK => {
                get_status_effect_factor_with_divisor(status_effect_values, 0, 100.0)
            }
            HitOption::BACK_ATTACK => {
                get_status_effect_factor_with_divisor(status_effect_values, 4, 100.0)
            }
            _ => 0.0,
        },
        "instant_stat_amplify" => {
            let mut factor = get_status_effect_factor(status_effect_values, 7);
            let defense_reduction = -get_status_effect_factor(
                status_effect_values,
                if damage_type == 0 { 2 } else { 3 },
            );
            factor += defense_reduction_multiplier(defense_reduction) - 1.0;
            if can_crit {
                factor += get_status_effect_factor(status_effect_values, 0);
                factor += get_status_effect_factor(status_effect_values, 1);
                factor += match damage_type {
                    0 => get_status_effect_factor(status_effect_values, 9),
                    1 => get_status_effect_factor(status_effect_values, 10),
                    _ => 0.0,
                };
            }
            factor
        }
        "instant_stat_amplify_by_contents" => {
            if damage_attr.is_some_and(|attr| {
                status_effect_values
                    .get(1)
                    .copied()
                    .is_some_and(|value| value as u8 == attr)
            }) {
                -get_status_effect_factor(status_effect_values, 2)
            } else {
                0.0
            }
        }
        _ => 0.0,
    }
}

fn apply_target_direct_stats(
    stats: &mut PlayerStats,
    attacker_id: u64,
    source_entity_id: u64,
    skill_buff: &crate::models::SkillBuffData,
    level_data: &PerLevelData<f64>,
    _hit_option: &HitOption,
    _hit_flag: &HitFlag,
    _damage_attr: Option<u8>,
    _damage_type: u8,
    source_priority: i32,
) {
    let Some(status_effect_values) = level_data.status_effect_values.as_ref() else {
        return;
    };
    let buff_source = StatSource::SkillBuff(skill_buff.id as u32);

    match skill_buff.buff_type.as_str() {
        "directional_attack_amplify" => {
            let front_value = get_status_effect_factor_with_divisor(status_effect_values, 0, 100.0);
            let back_value = get_status_effect_factor_with_divisor(status_effect_values, 4, 100.0);
            if front_value != 0.0 {
                stats.front_attack_amplify.add_with_priority(
                    front_value,
                    attacker_id,
                    source_entity_id,
                    buff_source.clone(),
                    source_priority,
                );
            }
            if back_value != 0.0 {
                stats.back_attack_amplify.add_with_priority(
                    back_value,
                    attacker_id,
                    source_entity_id,
                    buff_source.clone(),
                    source_priority,
                );
            }
        }
        "instant_stat_amplify" => {
            let crit_rate = get_status_effect_factor(status_effect_values, 0);
            if crit_rate != 0.0 {
                stats.critical_hit_rate.add_with_priority(
                    crit_rate,
                    attacker_id,
                    source_entity_id,
                    buff_source.clone(),
                    source_priority,
                );
            }
            let crit_damage = get_status_effect_factor(status_effect_values, 1);
            if crit_damage != 0.0 {
                stats.critical_damage_rate.add_with_priority(
                    crit_damage,
                    attacker_id,
                    source_entity_id,
                    buff_source.clone(),
                    source_priority,
                );
            }
            stats.outgoing_dmg_stat_amp.add_with_priority(
                get_status_effect_factor(status_effect_values, 7),
                attacker_id,
                source_entity_id,
                buff_source.clone(),
                source_priority,
            );
            let physical_crit_damage_amp = get_status_effect_factor(status_effect_values, 9);
            if physical_crit_damage_amp != 0.0 {
                stats.physical_critical_damage_amplify.add_with_priority(
                    physical_crit_damage_amp,
                    attacker_id,
                    source_entity_id,
                    buff_source.clone(),
                    source_priority,
                );
            }
            let magical_crit_damage_amp = get_status_effect_factor(status_effect_values, 10);
            if magical_crit_damage_amp != 0.0 {
                stats.magical_critical_damage_amplify.add_with_priority(
                    magical_crit_damage_amp,
                    attacker_id,
                    source_entity_id,
                    buff_source.clone(),
                    source_priority,
                );
            }
            stats.physical_defense_break.add_with_priority(
                -get_status_effect_factor(status_effect_values, 2),
                attacker_id,
                source_entity_id,
                buff_source.clone(),
                source_priority,
            );
            stats.magical_defense_break.add_with_priority(
                -get_status_effect_factor(status_effect_values, 3),
                attacker_id,
                source_entity_id,
                buff_source.clone(),
                source_priority,
            );
        }
        "instant_stat_amplify_by_contents" => {
            if let Some(index) = status_effect_values
                .get(1)
                .copied()
                .and_then(|value| damage_attr_index(value as u8))
            {
                stats.damage_attr_amplifications[index].add_with_priority(
                    -get_status_effect_factor(status_effect_values, 2),
                    attacker_id,
                    source_entity_id,
                    buff_source,
                    source_priority,
                );
            }
        }
        _ => {}
    }
}

fn get_ally_attack_power_power(player_stats: &PlayerStats) -> f64 {
    player_stats.ally_attack_power_power.value()
}

fn get_ally_brand_power(player_stats: &PlayerStats) -> f64 {
    player_stats.ally_brand_power.value()
}

fn get_skill_attack_power_multiplier(player_stats: &PlayerStats, source_skill_id: u32) -> f64 {
    player_stats.get_skill_attack_power_multiplier(source_skill_id)
}

fn get_skill_status_effect_multiplier(player_stats: &PlayerStats, source_skill_id: u32) -> f64 {
    player_stats
        .get_skill_status_effect_multiplier(source_skill_id, get_skill_groups(source_skill_id))
}

fn get_source_damage_multiplier(
    skill_buff: &crate::models::SkillBuffData,
    source_skill_id: u32,
    status_effect_id: u32,
    source_class_id: u32,
    source_entity_id: u64,
    source_player_stats: Option<&PlayerStats>,
    is_attributable_source: bool,
    is_self_source: bool,
) -> Result<f64, RdpsInvalidReason> {
    let requires_stats =
        is_identity_skill_buff(skill_buff) || source_skill_has_identity_group(source_skill_id);
    let Some(source_player_stats) = require_source_player_stats(
        SourceStatsRequirement::IdentityDamageMultiplier,
        source_player_stats,
        source_entity_id,
        source_skill_id,
        status_effect_id,
        is_attributable_source && requires_stats,
    )?
    else {
        return Ok(1.0);
    };

    if is_identity_skill_buff(skill_buff) {
        return Ok(get_identity_buff_multiplier(
            source_player_stats,
            source_class_id,
            source_skill_id,
            is_self_source,
        ));
    }
    if source_skill_has_identity_group(source_skill_id) {
        return Ok(1.0
            + get_ally_identity_damage_power(source_player_stats)
            + get_skill_status_effect_multiplier(source_player_stats, source_skill_id));
    }
    Ok(1.0)
}

fn is_critical_hit(hit_flag: &HitFlag) -> bool {
    matches!(hit_flag, HitFlag::CRITICAL | HitFlag::DOT_CRITICAL)
}

fn get_status_effect_factor(status_effect_values: &[f64], index: usize) -> f64 {
    status_effect_values.get(index).copied().unwrap_or_default() / 10000.0
}

fn get_status_effect_factor_with_divisor(
    status_effect_values: &[f64],
    index: usize,
    divisor: f64,
) -> f64 {
    status_effect_values.get(index).copied().unwrap_or_default() / divisor
}

fn get_passive_option_stat_value(
    option: &crate::models::PassiveOption<impl Copy + Into<f64>>,
    status_effect_id: u32,
    owner_player_stats: Option<&PlayerStats>,
) -> i64 {
    get_passive_option_value(option, status_effect_id, owner_player_stats) as i64
}

fn get_passive_option_value(
    option: &crate::models::PassiveOption<impl Copy + Into<f64>>,
    status_effect_id: u32,
    owner_player_stats: Option<&PlayerStats>,
) -> f64 {
    let mut value = option.value.into();
    if BERSERKER_BURST_SPEC_SCALING_STATUS_EFFECT_IDS.contains(&status_effect_id)
        && let Some(owner_player_stats) = owner_player_stats
    {
        value *= 1.0 + owner_player_stats.spec_bonus_identity_2.value();
    }
    value
}

fn apply_passive_addon_option(
    stats: &mut PlayerStats,
    option: &crate::models::PassiveOption<impl Copy + Into<f64>>,
    source_entity_id: u64,
    owner_class_id: u32,
    buff_source: StatSource,
    source_priority: i32,
) {
    stats.add_external_addon_from_source_with_priority(
        &option.option_type,
        &option.key_stat,
        option.key_index as u32,
        option.value.into() as i64,
        source_entity_id,
        owner_class_id,
        buff_source,
        source_priority,
    );
}

fn damage_attr_index(damage_attr: u8) -> Option<usize> {
    match damage_attr {
        0..=7 => Some(damage_attr as usize),
        _ => None,
    }
}

fn get_damage_splits(dmg: f64, factors: &[f64]) -> Vec<f64> {
    let n = factors.len();
    let mut pieces = vec![0.0; n + 1];
    let mut shapley = vec![0.0; n];

    let mut total_factor = 1.0;
    for factor in factors {
        total_factor *= 1.0 + *factor;
    }
    let base_damage = 1.0 / total_factor;

    let mut factorial = vec![1.0; n + 1];
    for idx in 1..=n {
        factorial[idx] = idx as f64 * factorial[idx - 1];
    }

    let max_mask = 1usize << n;
    for idx in 0..n {
        let mut sum = 0.0;
        for mask in 0..max_mask {
            if (mask & (1 << idx)) != 0 {
                continue;
            }

            let mut prod = 1.0;
            let mut subset_size = 0usize;
            for factor_idx in 0..n {
                if (mask & (1 << factor_idx)) != 0 {
                    prod *= 1.0 + factors[factor_idx];
                    subset_size += 1;
                }
            }
            sum += prod * factorial[subset_size] * factorial[n - subset_size - 1];
        }
        shapley[idx] = base_damage * factors[idx] * sum / factorial[n];
    }

    pieces[0] = base_damage * dmg;
    for (idx, value) in shapley.into_iter().enumerate() {
        pieces[idx + 1] = value * dmg;
    }
    pieces
}

fn compute_skill_group_attributions(
    stats: &mut PlayerStats,
    total_attack_power: f64,
    damage: i64,
    entity_portions: &[(f64, u64)],
    hit_option: &HitOption,
    hit_flag: &HitFlag,
    damage_attr: Option<u8>,
    damage_type: u8,
    is_hyper_awakening: bool,
    is_affected_by_buffs: bool,
    can_crit: bool,
) -> Vec<HitSkillGroupAttribution> {
    let mut output = Vec::new();
    let defense_attribution = stats.create_defense_attribution_context(damage_type);
    for &(entity_damage_portion, entity_id) in entity_portions {
        if entity_id == 0 || entity_id == stats.owner_id || entity_damage_portion <= 0.0 {
            continue;
        }

        let mut stat_contributions = Vec::<(f64, String, f64, Vec<(f64, String)>)>::new();
        let stat_indices = stats.iterate_stat_datas();
        for stat_idx in stat_indices {
            let source_stat = stats.get_stat_data_ref(stat_idx);
            if source_stat.get_value_for_entity_id(entity_id) <= 0.0 {
                continue;
            }

            let modification = source_stat.get_modification_for_entity_id(entity_id);
            let mut sum_value = 0.0;
            let mut original_values = Vec::with_capacity(modification.values.len());
            let mut mod_values = Vec::with_capacity(modification.values.len());
            for value in &modification.values {
                original_values.push(value.value);
                if value.value == 0.0 {
                    continue;
                }
                sum_value += value.value;
                mod_values.push((value.value, format!("$@{}", value.source.serialize())));
            }
            if sum_value == 0.0 {
                continue;
            }

            {
                let modification = stats
                    .get_stat_data_ref_mut(stat_idx)
                    .get_modification_for_entity_id_mut(entity_id);
                for value in &mut modification.values {
                    value.value = 0.0;
                }
            }

            let attack_power_without = stats
                .calculate_final_attack_power(
                    hit_option,
                    hit_flag,
                    damage_attr,
                    damage_type,
                    is_hyper_awakening,
                    is_affected_by_buffs,
                    can_crit,
                    true,
                    Some(defense_attribution),
                )
                .value();

            {
                let modification = stats
                    .get_stat_data_ref_mut(stat_idx)
                    .get_modification_for_entity_id_mut(entity_id);
                for (index, value) in modification.values.iter_mut().enumerate() {
                    value.value = original_values.get(index).copied().unwrap_or_default();
                }
            }

            let delta = total_attack_power - attack_power_without;
            // An additive target bonus can have infinite relative gain over a zero-damage
            // baseline; the damage splits handle that factor.
            let contribution = if attack_power_without > 0.0 {
                delta / attack_power_without
            } else if delta > 0.0 {
                f64::INFINITY
            } else {
                continue;
            };
            if contribution > 0.0 {
                stat_contributions.push((
                    contribution,
                    stats.get_stat_data_name(stat_idx),
                    sum_value,
                    mod_values,
                ));
            }
        }

        if stat_contributions.is_empty() {
            continue;
        }

        let factors = stat_contributions
            .iter()
            .map(|(contribution, _, _, _)| *contribution)
            .collect::<Vec<_>>();
        let splits = stats.get_damage_splits(1.0, &factors);
        let self_portion = splits.first().copied().unwrap_or_default();
        let denominator = 1.0 - self_portion;
        if denominator <= 0.0 {
            continue;
        }
        let scalar = entity_damage_portion / denominator;

        for (index, (stat_factor, stat_name, sum_value, mod_values)) in
            stat_contributions.into_iter().enumerate()
        {
            let stat_shapley = splits.get(index + 1).copied().unwrap_or_default();
            for (value, source) in mod_values {
                if value == 0.0 {
                    continue;
                }

                let name = format!("{stat_name}/{source}");
                let contribution = stat_shapley * (value / sum_value);
                let damage_contribution = (contribution * damage as f64 * scalar) as i64;
                // A zero comparison baseline has no finite relative increase to report.
                let damage_increase = stat_factor
                    .is_finite()
                    .then(|| (stat_factor * value / sum_value * damage as f64) as i64);
                if damage_contribution == 0 && damage_increase.unwrap_or_default() == 0 {
                    continue;
                }

                output.push(HitSkillGroupAttribution {
                    source_entity_id: entity_id,
                    group_name: name,
                    damage: damage_contribution,
                    damage_increase,
                });
            }
        }
    }

    output
}

/// Records the rDPS trace for a Dimensional Trigger detonation. The detonation carries no detonation-time stats, so it
/// never reaches the buff path that writes the ordinary trace; only the split inherited from the hits that fed the break
/// is known, and every stat-side field stays empty.
#[allow(clippy::too_many_arguments)]
pub fn dump_inherited_dimensional_break_hit_trace(
    attacker: &Entity,
    target: &Entity,
    damage: i64,
    skill_id: u32,
    skill_id_real: u32,
    skill_effect_id: u32,
    hit_option: &HitOption,
    hit_flag: &HitFlag,
    damage_attr: Option<u8>,
    damage_type: u8,
    is_hyper_awakening: bool,
    event_timestamp: i64,
    se_on_source: &[StatusEffectDetails],
    se_on_target: &[StatusEffectDetails],
    entity_portions: &[(f64, u64)],
    result: &HitRdpsResult,
) {
    dump_rdps_hit_trace(
        "dimensional_break_inherited",
        attacker,
        target,
        damage,
        skill_id,
        skill_id_real,
        skill_effect_id,
        hit_option,
        hit_flag,
        damage_attr,
        damage_type,
        is_hyper_awakening,
        event_timestamp,
        None,
        None,
        None,
        None,
        None,
        se_on_source,
        se_on_target,
        &[],
        None,
        None,
        Some(entity_portions),
        result,
    );
}

#[allow(clippy::too_many_arguments)]
fn dump_rdps_hit_trace(
    reason: &str,
    attacker: &Entity,
    target: &Entity,
    damage: i64,
    skill_id: u32,
    skill_id_real: u32,
    skill_effect_id: u32,
    hit_option: &HitOption,
    hit_flag: &HitFlag,
    damage_attr: Option<u8>,
    damage_type: u8,
    is_hyper_awakening: bool,
    event_timestamp: i64,
    attacker_snapshot: Option<&InspectSnapshot>,
    runtime_data: Option<&SkillRuntimeData>,
    stats_after_snapshot: Option<Value>,
    stats_after_runtime: Option<Value>,
    stats_after_effects: Option<Value>,
    se_on_source: &[StatusEffectDetails],
    se_on_target: &[StatusEffectDetails],
    contributions: &[ContributionFactor],
    damage_multiplier: Option<f64>,
    total_attack_power: Option<f64>,
    entity_portions: Option<&[(f64, u64)]>,
    result: &HitRdpsResult,
) {
    let label = format!(
        "{}-{}-{}-{}",
        attacker.name, event_timestamp, skill_id_real, reason
    );
    write_debug_json_dump(
        "rdps-hit",
        &label,
        &json!({
            "reason": reason,
            "context": {
                "event_timestamp": event_timestamp,
                "damage": damage,
                "skill_id": skill_id,
                "skill_id_real": skill_id_real,
                "skill_effect_id": skill_effect_id,
                "hit_option": format!("{hit_option:?}"),
                "hit_flag": format!("{hit_flag:?}"),
                "damage_attr": damage_attr,
                "damage_type": damage_type,
                "is_hyper_awakening": is_hyper_awakening,
            },
            "attacker": entity_debug_value(attacker),
            "target": entity_debug_value(target),
            "attacker_snapshot": attacker_snapshot.map(inspect_snapshot_debug_value),
            "runtime_data": skill_runtime_data_debug_value(runtime_data),
            "status_effects_on_source": se_on_source.iter().map(status_effect_debug_value).collect::<Vec<_>>(),
            "status_effects_on_target": se_on_target.iter().map(status_effect_debug_value).collect::<Vec<_>>(),
            "stats_after_snapshot": stats_after_snapshot,
            "stats_after_runtime": stats_after_runtime,
            "stats_after_effects": stats_after_effects,
            "contributions": contributions.iter().map(contribution_factor_debug_value).collect::<Vec<_>>(),
            "damage_multiplier": damage_multiplier.map(debug_json_f64),
            "total_attack_power": total_attack_power.map(debug_json_f64),
            "entity_portions": entity_portions.map(|portions| {
                portions.iter().map(|(portion, entity_id)| {
                    json!({
                        "entity_id": entity_id,
                        "portion": debug_json_f64(*portion),
                    })
                }).collect::<Vec<_>>()
            }),
            "result": hit_rdps_result_debug_value(result),
        }),
    );
}

fn entity_debug_value(entity: &Entity) -> Value {
    let runtime_state = entity.runtime_state();
    json!({
        "id": entity.id,
        "name": entity.name,
        "class_id": entity.class_id,
        "character_id": entity.character_id,
        "entity_type": format!("{:?}", entity.entity_type),
        "stance": entity.stance,
        "level": entity.level,
        "gear_level": debug_json_f64(entity.gear_level as f64),
        "owner_id": entity.owner_id,
        "npc_grade": entity.grade,
        "hp": runtime_state.current_hp,
        "max_hp": runtime_state.max_hp,
        "mp": runtime_state.current_mp,
        "max_mp": runtime_state.max_mp,
        "combat_mp_recovery": runtime_state.combat_mp_recovery,
        "inspect_stale": entity.inspect_stale,
        "has_inspect_snapshot": entity.inspect_snapshot.is_some(),
        "combat_state": {
            "identity_gauge1": entity.identity_gauge1,
            "identity_gauge2": entity.identity_gauge2,
            "identity_gauge3": entity.identity_gauge3,
            "identity_gauge1_prev": entity.identity_gauge1_prev,
            "identity_gauge2_prev": entity.identity_gauge2_prev,
            "identity_gauge3_prev": entity.identity_gauge3_prev,
            "identity_last_skill_start_id": entity.identity_last_skill_start_id,
            "identity_last_skill_start_at_ms": entity.identity_last_skill_start_at_ms,
            "destroyer_recent_consumed_cores": entity.destroyer_recent_consumed_cores,
            "destroyer_recent_consumed_at_ms": entity.destroyer_recent_consumed_at_ms,
        },
    })
}

fn inspect_item_build_debug_value(
    item: &crate::live::inspect_stats::InspectItemBuildDebug,
) -> Value {
    json!({
        "item_id": item.item_id,
        "item_name": item.item_name,
        "data_type": item.data_type,
        "category": item.category,
        "raw_hone_level": item.raw_hone_level,
        "advanced_honing_level": item.advanced_honing_level,
        "is_sidereal_weapon": item.is_sidereal_weapon,
        "item_definition_found": item.item_definition_found,
        "base_balance_level": item.base_balance_level,
        "hone_adjusted": item.hone_adjusted,
        "advanced_balance_level_delta": item.advanced_balance_level_delta,
        "balance_level": item.balance_level,
        "bonus_mult": debug_json_f64(item.bonus_mult),
        "level_option_id": item.level_option_id,
        "static_option_ids": item.static_option_ids,
        "applied_option_found": item.applied_option_found,
        "applied_option_kind": item.applied_option_kind,
        "applied_option_id": item.applied_option_id,
        "applied_weapon_power": item.applied_weapon_power,
        "applied_strength": item.applied_strength,
        "applied_dexterity": item.applied_dexterity,
        "applied_intelligence": item.applied_intelligence,
        "applied_vitality": item.applied_vitality,
        "applied_physical_defense": item.applied_physical_defense,
        "applied_magic_defense": item.applied_magic_defense,
        "ark_passive_line_count": item.ark_passive_line_count,
        "bracer_line_count": item.bracer_line_count,
        "quality_line_count": item.quality_line_count,
        "gem_line_count": item.gem_line_count,
        "issues": item.issues,
    })
}

fn inspect_snapshot_debug_value(snapshot: &InspectSnapshot) -> Value {
    json!({
        "gear_level": debug_json_f64(snapshot.gear_level as f64),
        "stat_pairs": snapshot.stat_pairs.iter().map(|(stat_type, value)| {
            json!({
                "stat_type": stat_type,
                "value": value,
            })
        }).collect::<Vec<_>>(),
        "derived_stats": {
            "stat_pairs": snapshot.derived_stats.stat_pairs.iter().map(|(stat_type, value)| {
                json!({
                    "stat_type": stat_type,
                    "value": value,
                })
            }).collect::<Vec<_>>(),
            "ally_attack_power_power": debug_json_f64(snapshot.derived_stats.ally_attack_power_power),
            "ally_identity_damage_power": debug_json_f64(snapshot.derived_stats.ally_identity_damage_power),
            "ally_brand_power": debug_json_f64(snapshot.derived_stats.ally_brand_power),
            "damage_conversion_type": snapshot.derived_stats.damage_conversion_type,
            "skill_attack_power_multiplier_by_skill": snapshot.derived_stats.skill_attack_power_multiplier_by_skill.iter().map(|(skill_id, value)| {
                json!({
                    "skill_id": skill_id,
                    "value": debug_json_f64(*value),
                })
            }).collect::<Vec<_>>(),
            "skill_status_effect_multiplier_by_skill": snapshot.derived_stats.skill_status_effect_multiplier_by_skill.iter().map(|(skill_id, value)| {
                json!({
                    "skill_id": skill_id,
                    "value": debug_json_f64(*value),
                })
            }).collect::<Vec<_>>(),
            "skill_group_status_effect_multiplier_by_group": snapshot.derived_stats.skill_group_status_effect_multiplier_by_group.iter().map(|(group_id, value)| {
                json!({
                    "group_id": group_id,
                    "value": debug_json_f64(*value),
                })
            }).collect::<Vec<_>>(),
            "ability_features": snapshot.derived_stats.ability_features.iter().map(|feature| {
                json!({
                    "ability_id": feature.ability_id,
                    "feature_type": feature.feature_type,
                    "level": feature.level,
                    "values": feature.values,
                })
            }).collect::<Vec<_>>(),
            "item_build_debug": snapshot.derived_stats.item_build_debug.iter().map(inspect_item_build_debug_value).collect::<Vec<_>>(),
            "buff_id_ownership": snapshot.derived_stats.buff_id_ownership,
            "buff_unique_group_ownership": snapshot.derived_stats.buff_unique_group_ownership,
            "deferred_addons": snapshot.derived_stats.deferred_addons.iter().map(|addon| format!("{addon:?}")).collect::<Vec<_>>(),
        },
        "addon_values": snapshot.addon_values.iter().map(|value| {
            json!({
                "addon_type": value.addon_type,
                "value": value.value,
            })
        }).collect::<Vec<_>>(),
        "engravings": snapshot.engravings.iter().map(|engraving| {
            json!({
                "id": engraving.id,
                "unknown": engraving.unknown,
                "level": engraving.level,
            })
        }).collect::<Vec<_>>(),
        "equipped_items": snapshot.equipped_items.iter().map(|item| {
            json!({
                "unique_id": item.unique_id,
                "raw_item_id": item.raw_item_id,
                "raw_hone_level": item.raw_hone_level,
                "raw_slot_index": item.raw_slot_index,
                "data_type": item.data_type,
                "has_equippable_item_data": item.has_equippable_item_data,
                "has_ark_grid_gem_data": item.has_ark_grid_gem_data,
            })
        }).collect::<Vec<_>>(),
        "equipped_gems": snapshot.equipped_gems.iter().map(|item| {
            json!({
                "unique_id": item.unique_id,
                "raw_item_id": item.raw_item_id,
                "raw_hone_level": item.raw_hone_level,
                "raw_slot_index": item.raw_slot_index,
                "data_type": item.data_type,
                "has_equippable_item_data": item.has_equippable_item_data,
                "has_ark_grid_gem_data": item.has_ark_grid_gem_data,
            })
        }).collect::<Vec<_>>(),
        "cards": snapshot.cards.iter().map(|card| {
            json!({
                "id": card.id,
                "awakening_level": card.awakening_level,
            })
        }).collect::<Vec<_>>(),
        "stigma_layouts": snapshot.stigma_layouts.iter().map(|layout| {
            json!({
                "stigma_id": layout.stigma_id,
                "stigma_level": layout.stigma_level,
                "stigma_rank": layout.stigma_rank,
            })
        }).collect::<Vec<_>>(),
        "ark_grid_cores": snapshot.ark_grid_cores.iter().map(|core| {
            json!({
                "core_id": core.core_id,
                "base_id": core.base_id,
                "options": core.options.iter().map(|option| {
                    json!({
                        "willpower_rank": option.willpower_rank,
                        "item_id": option.item_id,
                        "enabled": option.enabled,
                        "order_rank": option.order_rank,
                        "slot_index": option.slot_index,
                        "values": option.values.iter().map(|value| {
                            json!({
                                "option_id": value.option_id,
                                "rank": value.rank,
                            })
                        }).collect::<Vec<_>>(),
                    })
                }).collect::<Vec<_>>(),
            })
        }).collect::<Vec<_>>(),
        "ark_passive_data": snapshot.ark_passive_data.as_ref().map(|data| format!("{data:?}")),
    })
}

fn skill_runtime_data_debug_value(runtime_data: Option<&SkillRuntimeData>) -> Value {
    match runtime_data {
        Some(runtime_data) => json!({
            "skill_level": runtime_data.skill_level,
            "skill_option_data": runtime_data.skill_option_data.as_ref().map(|data| json!({
                "layer_index": data.layer_index,
                "start_stage_index": data.start_stage_index,
                "transit_index": data.transit_index,
                "stage_start_time": data.stage_start_time,
                "farmost_dist": data.farmost_dist.map(|value| debug_json_f64(value as f64)),
                "tripod_index": data.tripod_index,
                "tripod_level": data.tripod_level,
            })),
            "last_cast_at_ms": runtime_data.last_cast_at_ms,
            "last_start_at_ms": runtime_data.last_start_at_ms,
            "identity_gauge1_at_start": runtime_data.identity_gauge1_at_start,
            "identity_gauge2_at_start": runtime_data.identity_gauge2_at_start,
            "identity_gauge3_at_start": runtime_data.identity_gauge3_at_start,
            "cached_critical_hit_damage_bonus": debug_json_f64(runtime_data.cached_critical_hit_damage_bonus),
            "cached_critical_rate_bonus": debug_json_f64(runtime_data.cached_critical_rate_bonus),
            "cached_attack_speed_bonus": debug_json_f64(runtime_data.cached_attack_speed_bonus),
            "cached_critical_hit_damage_bonus_per_skill_effect": runtime_data.cached_critical_hit_damage_bonus_per_skill_effect.iter().map(|(skill_effect_id, value)| {
                json!({
                    "skill_effect_id": skill_effect_id,
                    "value": debug_json_f64(*value),
                })
            }).collect::<Vec<_>>(),
            "cached_critical_rate_bonus_per_skill_effect": runtime_data.cached_critical_rate_bonus_per_skill_effect.iter().map(|(skill_effect_id, value)| {
                json!({
                    "skill_effect_id": skill_effect_id,
                    "value": debug_json_f64(*value),
                })
            }).collect::<Vec<_>>(),
        }),
        None => Value::Null,
    }
}

fn status_effect_debug_value(effect: &StatusEffectDetails) -> Value {
    json!({
        "instance_id": effect.instance_id,
        "status_effect_id": effect.status_effect_id,
        "custom_id": effect.custom_id,
        "target_id": effect.target_id,
        "source_id": effect.source_id,
        "source_skill_id": effect.source_skill_id,
        "target_type": format!("{:?}", effect.target_type),
        "db_target_type": effect.db_target_type,
        "skill_level": effect.skill_level,
        "buff_type_flags": effect.buff_type_flags,
        "value": effect.value,
        "stack_count": effect.stack_count,
        "category": format!("{:?}", effect.category),
        "buff_category": format!("{:?}", effect.buff_category),
        "show_type": format!("{:?}", effect.show_type),
        "status_effect_type": format!("{:?}", effect.status_effect_type),
        "expiration_delay": debug_json_f64(effect.expiration_delay as f64),
        "expire_at": effect.expire_at.map(|value| value.to_rfc3339()),
        "end_tick": effect.end_tick,
        "timestamp": effect.timestamp.to_rfc3339(),
        "name": effect.name,
        "unique_group": effect.unique_group,
        "has_owner_player_stats_snapshot": effect.owner_player_stats_snapshot.is_some(),
        "has_source_skill_runtime_snapshot": effect.source_skill_runtime_snapshot.is_some(),
    })
}

fn contribution_factor_debug_value(contribution: &ContributionFactor) -> Value {
    json!({
        "rdps_type": contribution.rdps_type,
        "source_entity_id": contribution.source_entity_id,
        "source_skill_id": contribution.source_skill_id,
        "factor": debug_json_f64(contribution.factor),
        "is_support": contribution.is_support,
    })
}

fn hit_rdps_result_debug_value(result: &HitRdpsResult) -> Value {
    json!({
        "rdps_damage_received": result.rdps_damage_received,
        "rdps_damage_received_support": result.rdps_damage_received_support,
        "entity_attributions": result.entity_attributions.iter().map(|attribution| {
            json!({
                "source_entity_id": attribution.source_entity_id,
                "damage": attribution.damage,
                "is_support": attribution.is_support,
            })
        }).collect::<Vec<_>>(),
        "attributions": result.attributions.iter().map(|attribution| {
            json!({
                "rdps_type": attribution.rdps_type,
                "source_entity_id": attribution.source_entity_id,
                "source_skill_id": attribution.source_skill_id,
                "damage": attribution.damage,
                "is_support": attribution.is_support,
            })
        }).collect::<Vec<_>>(),
        "skill_group_attributions": result.skill_group_attributions.iter().map(|attribution| {
            json!({
                "source_entity_id": attribution.source_entity_id,
                "group_name": attribution.group_name,
                "damage": attribution.damage,
                "damage_increase": attribution.damage_increase,
            })
        }).collect::<Vec<_>>(),
    })
}

fn debug_json_f64(value: f64) -> Value {
    if value.is_finite() {
        json!(value)
    } else {
        json!({
            "non_finite": format!("{value:?}"),
        })
    }
}

fn get_level_data(
    skill_buff: &crate::models::SkillBuffData,
    skill_level: u8,
) -> Option<&PerLevelData> {
    skill_buff
        .per_level_data
        .get(&skill_level.max(1).to_string())
        .or_else(|| skill_buff.per_level_data.get("1"))
}

// Dumped resources retain their integer representation. Buff calculations preserve
// fractional tripod values through stacking and owner scaling before applying stats.
fn get_level_data_resolved(
    skill_buff: &crate::models::SkillBuffData,
    skill_level: u8,
    runtime_data: Option<&crate::live::entity_tracker::SkillRuntimeData>,
    stack_count: u8,
) -> Option<PerLevelData<f64>> {
    if super::next_skill::is_marker(skill_buff.id as u32) {
        return None;
    }
    let raw_level = get_level_data(skill_buff, skill_level)?;
    let mut level_data = PerLevelData {
        status_effect_values: raw_level
            .status_effect_values
            .as_ref()
            .map(|values| values.iter().map(|value| f64::from(*value)).collect()),
        passive_options: Vec::new(),
    };
    let added_stats =
        runtime_data.and_then(|runtime| runtime.buff_added_stats.get(&(skill_buff.id as u32)));
    for option in raw_level
        .passive_options
        .iter()
        .chain(added_stats.into_iter().flatten())
    {
        let mut value = f64::from(option.value);
        if option.option_type == "stat"
            && let Some((change, relative)) = runtime_data
                .and_then(|runtime| runtime.buff_stat_changes.get(&(skill_buff.id as u32)))
                .and_then(|changes| changes.get(&option.key_stat))
        {
            value = if *relative {
                value * (1.0 + *change as f64 / 100.0)
            } else {
                *change as f64
            };
        }
        if matches!(
            option.option_type.as_str(),
            "stat" | "attack_power_amplify_multiplier"
        ) {
            value *= f64::from(stack_count.max(1));
        }
        level_data
            .passive_options
            .push(crate::models::PassiveOption {
                option_type: option.option_type.clone(),
                key_stat: option.key_stat.clone(),
                key_index: option.key_index,
                value,
            });
    }
    if let Some((values, relative)) =
        runtime_data.and_then(|runtime| runtime.buff_param_changes.get(&(skill_buff.id as u32)))
    {
        let params = level_data.status_effect_values.get_or_insert_with(Vec::new);
        if params.len() < values.len() {
            params.resize(values.len(), 0.0);
        }
        for (index, value) in values.iter().enumerate() {
            params[index] = if *relative {
                params[index] * (1.0 + *value as f64 / 100.0)
            } else {
                *value as f64
            };
        }
    }
    if let Some(values) = level_data.status_effect_values.as_mut() {
        for value in values {
            *value *= f64::from(stack_count.max(1));
        }
    }
    Some(level_data)
}

fn source_skill_id_from_effect(effect: &StatusEffectDetails) -> u32 {
    effect
        .source_skill_id
        .filter(|skill_id| *skill_id > 0)
        .unwrap_or((effect.status_effect_id / 10).max(1))
}

#[derive(Debug, Clone, Copy)]
enum OwnerScope {
    Any,
    SamePlayer { entity_id: u64, character_id: u64 },
    SameParty { entity_id: u64, character_id: u64 },
}

fn owner_scope_for_effect(
    skill_buff: &crate::models::SkillBuffData,
    entity_id: u64,
    character_id: u64,
) -> OwnerScope {
    if is_self_target_skill_buff(skill_buff) {
        OwnerScope::SamePlayer {
            entity_id,
            character_id,
        }
    } else if is_party_wide_skill_buff(skill_buff) {
        OwnerScope::SameParty {
            entity_id,
            character_id,
        }
    } else {
        OwnerScope::Any
    }
}

fn entity_matches_owner_scope(
    entity: &Entity,
    scope: OwnerScope,
    entity_tracker: &EntityTracker,
    buffered_entities: Option<&HashMap<u64, Entity>>,
) -> bool {
    match scope {
        OwnerScope::Any => true,
        OwnerScope::SamePlayer {
            entity_id,
            character_id,
        } => entity.id == entity_id || (character_id != 0 && entity.character_id == character_id),
        OwnerScope::SameParty {
            entity_id,
            character_id,
        } => {
            entity.id == entity_id
                || (character_id != 0 && entity.character_id == character_id)
                || get_buffered_or_live_entity(entity_id, buffered_entities, entity_tracker)
                    .is_some_and(|affected| entity_tracker.are_same_party_players(affected, entity))
        }
    }
}
fn resolve_effect_source_id(
    effect: &StatusEffectDetails,
    skill_buff: &crate::models::SkillBuffData,
    scope: OwnerScope,
    entity_tracker: &EntityTracker,
    buffered_entities: Option<&HashMap<u64, Entity>>,
) -> u64 {
    let owns_effect = |entity: &Entity| {
        entity_owns_status_effect(entity, effect.status_effect_id, skill_buff.unique_group)
    };

    let mut direct_source_player_out_of_scope = false;
    if effect.source_id != 0
        && let Some(source_entity) =
            get_buffered_or_live_entity(effect.source_id, buffered_entities, entity_tracker)
    {
        if matches!(
            source_entity.entity_type,
            crate::models::EntityType::Boss
                | crate::models::EntityType::Guardian
                | crate::models::EntityType::Monster
                | crate::models::EntityType::Npc
                | crate::models::EntityType::Esther
        ) {
            return effect.source_id;
        }
        if matches!(source_entity.entity_type, crate::models::EntityType::Player) {
            let direct_player_matches_scope =
                entity_matches_owner_scope(source_entity, scope, entity_tracker, buffered_entities);
            direct_source_player_out_of_scope = !direct_player_matches_scope;
            if direct_player_matches_scope
                && (effect.owner_was_selected || owns_effect(source_entity))
            {
                return effect.source_id;
            }
        }
    }

    if let Some(buffered_entities) = buffered_entities
        && let Some(entity) = buffered_entities.values().find(|entity| {
            matches!(entity.entity_type, crate::models::EntityType::Player)
                && owns_effect(entity)
                && entity_matches_owner_scope(
                    entity,
                    scope,
                    entity_tracker,
                    Some(buffered_entities),
                )
        })
    {
        return entity.id;
    }

    entity_tracker
        .entities
        .values()
        .find(|entity| {
            matches!(entity.entity_type, crate::models::EntityType::Player)
                && owns_effect(entity)
                && entity_matches_owner_scope(entity, scope, entity_tracker, buffered_entities)
        })
        .map(|entity| entity.id)
        .unwrap_or_else(|| {
            if direct_source_player_out_of_scope {
                0
            } else {
                effect.source_id
            }
        })
}

fn select_unique_group_effects(status_effects: &[StatusEffectDetails]) -> Vec<StatusEffectDetails> {
    let mut selected_by_group = std::collections::BTreeMap::new();
    let mut selected = Vec::new();

    for status_effect in status_effects {
        if super::next_skill::is_marker(status_effect.status_effect_id) {
            continue;
        }
        if status_effect.unique_group == 0 {
            selected.push(status_effect.clone());
            continue;
        }

        let entry = selected_by_group
            .entry(status_effect.unique_group)
            .or_insert_with(|| status_effect.clone());
        if status_effect.status_effect_id < entry.status_effect_id {
            *entry = status_effect.clone();
        }
    }

    selected.extend(selected_by_group.into_values());
    selected
}

fn select_source_effects_for_affected_entity(
    affected_entity_id: u64,
    affected_character_id: u64,
    status_effects: &[StatusEffectDetails],
    entity_tracker: &EntityTracker,
    buffered_entities: Option<&HashMap<u64, Entity>>,
) -> Vec<(StatusEffectDetails, u64)> {
    select_source_effects_for_affected_entity_with(
        affected_entity_id,
        affected_character_id,
        status_effects,
        entity_tracker,
        buffered_entities,
        |status_effect_id| SKILL_BUFF_DATA.get(&status_effect_id),
    )
}

fn select_source_effects_for_affected_entity_with<'a>(
    affected_entity_id: u64,
    affected_character_id: u64,
    status_effects: &[StatusEffectDetails],
    entity_tracker: &EntityTracker,
    buffered_entities: Option<&HashMap<u64, Entity>>,
    skill_buff_for: impl Fn(u32) -> Option<&'a crate::models::SkillBuffData>,
) -> Vec<(StatusEffectDetails, u64)> {
    let mut selected_by_group = std::collections::BTreeMap::new();
    let mut selected = Vec::new();

    for status_effect in status_effects {
        let Some(skill_buff) = skill_buff_for(status_effect.status_effect_id) else {
            continue;
        };
        let source_entity_id = resolve_effect_source_id(
            status_effect,
            skill_buff,
            owner_scope_for_effect(skill_buff, affected_entity_id, affected_character_id),
            entity_tracker,
            buffered_entities,
        );
        if source_entity_id == 0 {
            continue;
        }

        if status_effect.unique_group == 0 {
            selected.push((status_effect.clone(), source_entity_id));
            continue;
        }

        let entry = selected_by_group
            .entry(status_effect.unique_group)
            .or_insert_with(|| (status_effect.clone(), source_entity_id));
        if status_effect.status_effect_id < entry.0.status_effect_id {
            *entry = (status_effect.clone(), source_entity_id);
        }
    }

    selected.extend(selected_by_group.into_values());
    selected
}

fn select_target_effects(
    attacker: &Entity,
    target: &Entity,
    status_effects: &[StatusEffectDetails],
    entity_tracker: &EntityTracker,
    buffered_entities: Option<&HashMap<u64, Entity>>,
) -> Vec<(StatusEffectDetails, u64)> {
    let mut selected_by_group = std::collections::BTreeMap::new();
    let mut selected_dark_grenade = None;
    let mut selected = Vec::new();

    for status_effect in status_effects {
        let Some(skill_buff) = SKILL_BUFF_DATA.get(&status_effect.status_effect_id) else {
            continue;
        };
        if is_dark_grenade_buff(status_effect.status_effect_id) {
            if selected_dark_grenade
                .as_ref()
                .is_none_or(|entry: &(StatusEffectDetails, u64)| {
                    status_effect.status_effect_id < entry.0.status_effect_id
                })
            {
                selected_dark_grenade = Some((status_effect.clone(), DARK_GRENADE_ENTITY_ID));
            }
            continue;
        }

        let source_entity_id = if is_npc_self_effect(status_effect, target) {
            target.id
        } else {
            resolve_effect_source_id(
                status_effect,
                skill_buff,
                owner_scope_for_effect(skill_buff, attacker.id, attacker.character_id),
                entity_tracker,
                buffered_entities,
            )
        };
        if source_entity_id == 0 {
            continue;
        }
        if status_effect.unique_group == 0 {
            selected.push((status_effect.clone(), source_entity_id));
            continue;
        }

        let should_group = !is_party_wide_skill_buff(skill_buff)
            || is_same_party_target_effect_source(
                attacker,
                source_entity_id,
                entity_tracker,
                buffered_entities,
            );
        if !should_group {
            selected.push((status_effect.clone(), source_entity_id));
            continue;
        }

        let entry = selected_by_group
            .entry(status_effect.unique_group)
            .or_insert_with(|| (status_effect.clone(), source_entity_id));
        if status_effect.status_effect_id < entry.0.status_effect_id {
            *entry = (status_effect.clone(), source_entity_id);
        }
    }

    selected.extend(selected_by_group.into_values());
    if let Some(status_effect) = selected_dark_grenade {
        selected.push(status_effect);
    }
    selected
}

fn is_support_source(
    source_entity_id: u64,
    skill_buff: &crate::models::SkillBuffData,
    entity_tracker: &EntityTracker,
    buffered_entities: Option<&HashMap<u64, Entity>>,
) -> bool {
    match resolve_source_role(source_entity_id, entity_tracker, buffered_entities) {
        SourceRole::ConfirmedSupport => true,
        SourceRole::ConfirmedDps => false,
        SourceRole::Unknown => {
            get_buffered_or_live_entity(source_entity_id, buffered_entities, entity_tracker)
                .is_some_and(|entity| is_support_class(&entity.class_id))
                || skill_buff
                    .buff_category
                    .as_deref()
                    .is_some_and(|category| category == "supportbuff")
        }
    }
}

pub(crate) fn is_identity_skill_buff(skill_buff: &crate::models::SkillBuffData) -> bool {
    SUPPORT_IDENTITY_GROUP.contains(&skill_buff.unique_group)
        || RDPS_ADDITIONAL_IDENTITY_GROUP.contains(&skill_buff.unique_group)
        || skill_buff
            .source_skills
            .as_ref()
            .and_then(|skills| skills.first())
            .is_some_and(|skill_id| SUPPORT_IDENTITY_SOURCE_SKILLS.contains(skill_id))
}

fn source_skill_has_identity_group(source_skill_id: u32) -> bool {
    SKILL_DATA
        .get(&source_skill_id)
        .and_then(|skill| skill.groups.as_ref())
        .is_some_and(|groups| {
            groups
                .iter()
                .any(|group_id| SUPPORT_IDENTITY_SKILL_GROUPS.contains(group_id))
        })
}

/// Whether the owner's specialization scales this identity buff instance. Paladin (105) and
/// Artist (602) identities scale every copy; Bard (204) and Valkyrie (113) identities scale only
/// the party copies, not the owner's own copy.
fn identity_buff_uses_specialization(source_class_id: u32, is_self_copy: bool) -> bool {
    matches!(source_class_id, 105 | 602) || (matches!(source_class_id, 204 | 113) && !is_self_copy)
}

fn get_identity_buff_multiplier(
    player_stats: &PlayerStats,
    source_class_id: u32,
    source_skill_id: u32,
    is_self_copy: bool,
) -> f64 {
    let spec_bonus = if !identity_buff_uses_specialization(source_class_id, is_self_copy) {
        0.0
    } else if matches!(source_class_id, 105 | 602) {
        player_stats.spec_bonus_identity_1.value()
    } else {
        player_stats.spec_bonus_identity_2.value()
    };
    (1.0 + spec_bonus.max(0.0))
        * (1.0
            + get_ally_identity_damage_power(player_stats)
            + get_skill_status_effect_multiplier(player_stats, source_skill_id))
}

fn get_ally_identity_damage_power(player_stats: &PlayerStats) -> f64 {
    player_stats.ally_identity_damage_power.value()
}

fn load_player_stats_from_snapshot(
    snapshot: &InspectSnapshot,
    owner_id: u64,
    class_id: u32,
) -> PlayerStats {
    let mut player_stats = PlayerStats::default();
    player_stats.load_from_snapshot(snapshot, owner_id, class_id);
    if *DEBUG_DUMP_DAMAGE_STATE_JSON {
        write_debug_json_dump(
            "inspect-item-build",
            &format!("owner-{}-class-{}", owner_id, class_id),
            &json!({
                "owner_id": owner_id,
                "class_id": class_id,
                "item_build_debug": snapshot.derived_stats.item_build_debug.iter().map(inspect_item_build_debug_value).collect::<Vec<_>>(),
            }),
        );
        write_debug_json_dump(
            "player-stats-calc",
            &format!("owner-{}-class-{}", owner_id, class_id),
            &json!({
                "owner_id": owner_id,
                "class_id": class_id,
                "snapshot": inspect_snapshot_debug_value(snapshot),
                "player_stats": player_stats.debug_dump_value(),
            }),
        );
    }
    player_stats
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::entity_tracker::{InspectBaseStats, InspectSnapshot};
    use crate::live::npc_windows::{NpcDamageAttribution, tests::base_stats};
    use crate::models::EntityType;

    #[test]
    fn blunt_thorn_net_gain_restores_uncapped_crits_and_removes_only_the_nodes_evolution() {
        crate::live::test_data::initialize();
        let ability = &crate::data::EXTERNAL_ABILITY_DATA[&1000410];
        // Base damage is 100k. At 130% rate the uncapped average is 2.3x.
        for (rank, flat, other, rate, normal, with_node, without_node) in [
            (2, 0.19, 0.31, 1.3, 220000, 396000, 301300),
            (1, 0.095, 0.0, 0.5, 109500, 164250, 150000),
            (1, 0.095, 3.0, 1.0, 433500, 780300, 800000),
        ] {
            let mut pre = base_stats();
            pre.add_identified_ability_feature(
                1000410,
                &ability.feature_type,
                rank,
                &ability.levels[&rank].values,
                1,
            );
            pre.critical_hit_rate.set_self(rate, StatSource::Test);
            pre.critical_damage_rate.set_self(1.0, StatSource::Test);
            pre.evolution_damage
                .set_self(other + flat, StatSource::Test);
            let mut stats = pre.clone();
            stats.apply_dynamic_effects(0, 0, 0, &[], &[], None, None, None, &[], &[], 0, false);
            for (flag, damage) in [(HitFlag::NORMAL, normal), (HitFlag::CRITICAL, 2 * normal)] {
                let power = stats
                    .calculate_final_attack_power(
                        &HitOption::NONE,
                        &flag,
                        None,
                        0,
                        false,
                        true,
                        true,
                        true,
                        None,
                    )
                    .value();
                let gain = compute_hit_stat_damage_metrics(
                    &stats,
                    Some(&pre),
                    power,
                    damage,
                    0,
                    0,
                    0,
                    &[],
                    &[],
                    None,
                    &Entity::default(),
                    &HitOption::NONE,
                    &flag,
                    None,
                    0,
                    true,
                    &[],
                    &[],
                    0,
                )
                .blunt_thorn_damage_gain;
                assert!((gain.damage_done_by_stat_plus_value - with_node).abs() <= 1);
                assert!((gain.damage_done_by_stat - without_node).abs() <= 1);
                assert_eq!(pre.active_ability_features.len(), 1);
                assert_eq!(pre.evolution_damage.value(), other + flat);
            }
        }
    }

    #[test]
    fn blunt_thorn_counts_excess_damage_and_eligible_hits_at_both_ranks() {
        crate::live::test_data::initialize();
        let ability = &crate::data::EXTERNAL_ABILITY_DATA[&1000410];
        let mut total = StatDamageContribution::default();
        for (rank, flat, crit, damage, excess) in [
            (0, 0.0, 1.3, 100000, 0),
            (1, 0.095, 0.8, 100000, 0),
            (1, 0.095, 1.3, 169500, 60000),
            (2, 0.19, 1.3, 189000, 70000),
        ] {
            let mut stats = base_stats();
            if rank > 0 {
                stats.add_ability_feature(
                    &ability.feature_type,
                    rank,
                    &ability.levels[&rank].values,
                    1,
                );
            }
            stats.critical_hit_rate.set_self(crit, StatSource::Test);
            stats.evolution_damage.set_self(flat, StatSource::Test);
            stats.apply_dynamic_effects(0, 0, 0, &[], &[], None, None, None, &[], &[], 0, false);
            let metrics = compute_hit_stat_damage_metrics(
                &stats,
                None,
                100.0,
                damage,
                0,
                0,
                0,
                &[],
                &[],
                None,
                &Entity::default(),
                &HitOption::NONE,
                &HitFlag::NORMAL,
                None,
                0,
                true,
                &[],
                &[],
                0,
            );
            let thorn = metrics.blunt_thorn_efficiency;
            assert_eq!(
                thorn.damage_done_by_stat_plus_value,
                if rank > 0 { damage } else { 0 }
            );
            assert!((excess - 1..=excess).contains(&thorn.damage_done_by_stat));
            total.merge(thorn);
        }
        assert_eq!(total.damage_done_by_stat_plus_value, 458500);
        assert!((129998..=130000).contains(&total.damage_done_by_stat));
    }

    #[test]
    fn base_damage_addend_support_buff_uses_the_owner_snapshot_and_base_ap_rate() {
        crate::live::test_data::initialize();
        let tracker = test_entity_tracker(vec![
            test_player(1, 101, "Support", None, None),
            test_player(2, 102, "Attacker", None, None),
        ]);
        for (base_rate, expected_buff) in [(2000, 630.0), (3250, 695.625)] {
            let mut owner = PlayerStats {
                owner_id: 1,
                ..Default::default()
            };
            for (name, value) in [
                ("int", 6000),
                ("int_x", 2500),
                ("weapon_dam", 1000),
                ("weapon_dam_x", 2500),
                ("base_damage_rate", base_rate),
                ("base_damage_addend", 850),
                ("attack_power_addend_2", 2000),
                ("attack_power_rate", 7500),
            ] {
                owner.add_stat(name, value, 1, StatSource::Test);
            }
            owner
                .ally_attack_power_power
                .add_self(0.25, StatSource::Test);
            let mut snapshot = PlayerStats::default();
            snapshot.restore_from(&owner);
            owner.clear();
            let effect = StatusEffectDetails {
                status_effect_id: crate::live::test_data::BASE_AP_BUFF_ID,
                source_id: 1,
                target_id: 2,
                skill_level: 1,
                stack_count: 1,
                owner_player_stats_snapshot: Some(Arc::new(snapshot)),
                ..Default::default()
            };
            let mut attacker = PlayerStats {
                owner_id: 2,
                ..Default::default()
            };
            attacker
                .attack_power_addend_2
                .add_self(1000.0, StatSource::Test);
            let mut stats = attacker.clone();
            let mut contributions = Vec::new();
            append_source_contributions(
                &mut stats,
                &mut contributions,
                2,
                102,
                102,
                &attacker,
                0,
                &HitFlag::NORMAL,
                None,
                false,
                None,
                &[effect],
                1000,
                &tracker,
                None,
                None,
                false,
            )
            .unwrap();
            // (1250 + 850) * (1.2 or 1.325) * 20% * 1.25. Keep the existing fractional-AP behavior.
            assert_approx_eq(stats.attack_power_addend.value(), expected_buff);
            assert_approx_eq(
                stats.attack_power_addend.get_value_for_entity_id(1),
                expected_buff,
            );
            assert_eq!(contributions.len(), 1);
            assert_approx_eq(contributions[0].factor, expected_buff / 1000.0);
        }
    }

    #[test]
    fn defense_skill_breakdown_uses_the_same_self_only_baseline() {
        for (damage_type, stat_name) in [
            (0, "physical_defense_break_"),
            (1, "magical_defense_break_"),
        ] {
            let mut stats = PlayerStats {
                owner_id: 1,
                ..Default::default()
            };
            stats
                .attack_power_addend_2
                .add_self(100.0, StatSource::Test);
            let defense = if damage_type == 0 {
                &mut stats.physical_defense_break
            } else {
                &mut stats.magical_defense_break
            };
            defense.add_self(0.12, StatSource::Test);
            defense.add_with_priority(0.20, 1, 2, StatSource::Test, STAT_PRIORITY_DEFAULT);
            let total = stats
                .calculate_final_attack_power(
                    &HitOption::NONE,
                    &HitFlag::NORMAL,
                    None,
                    damage_type,
                    false,
                    true,
                    false,
                    false,
                    None,
                )
                .value();
            let groups = compute_skill_group_attributions(
                &mut stats,
                total,
                940000,
                &[(42.0 / 47.0, 1), (5.0 / 47.0, 2)],
                &HitOption::NONE,
                &HitFlag::NORMAL,
                None,
                damage_type,
                false,
                true,
                false,
            );
            assert_eq!(groups.len(), 1);
            assert_eq!(groups[0].source_entity_id, 2);
            assert!(groups[0].group_name.starts_with(&format!("{stat_name}/")));
            assert!((99999..=100000).contains(&groups[0].damage));
            // Relative gain over self-only damage: (1.88 / 1.68 - 1) * 940000.
            assert_eq!(groups[0].damage_increase, Some(111904));
            let restored = stats
                .calculate_final_attack_power(
                    &HitOption::NONE,
                    &HitFlag::NORMAL,
                    None,
                    damage_type,
                    false,
                    true,
                    false,
                    false,
                    None,
                )
                .value();
            assert!((restored - 200.0 / 1.68).abs() < 1e-9);
        }
    }

    #[test]
    fn tripod_buff_mutations_preserve_fractional_values_until_stat_application() {
        let buff = crate::models::SkillBuffData {
            id: 10080101,
            per_level_data: HashMap::from([(
                "1".to_string(),
                PerLevelData {
                    status_effect_values: Some(vec![13]),
                    passive_options: vec![crate::models::PassiveOption {
                        option_type: "stat".to_string(),
                        key_stat: "critical_hit_rate".to_string(),
                        value: 107,
                        ..Default::default()
                    }],
                },
            )]),
            ..Default::default()
        };
        let runtime = SkillRuntimeData {
            buff_stat_changes: HashMap::from([(
                10080101,
                HashMap::from([("critical_hit_rate".to_string(), (25, true))]),
            )]),
            buff_param_changes: HashMap::from([(10080101, (vec![15], true))]),
            ..Default::default()
        };
        let resolved = get_level_data_resolved(&buff, 1, Some(&runtime), 3).unwrap();
        assert!((resolved.status_effect_values.as_ref().unwrap()[0] as f64 - 44.85).abs() < 1e-12);
        assert_eq!(resolved.passive_options[0].value as f64, 401.25);
        let mut owner = PlayerStats::default();
        owner.spec_bonus_identity_2.add_self(0.2, StatSource::Test);
        assert_eq!(
            get_passive_option_stat_value(&resolved.passive_options[0], 10080101, Some(&owner)),
            481
        );
        assert_eq!(buff.per_level_data["1"].passive_options[0].value, 107);
    }

    #[test]
    fn runtime_added_buff_stats_receive_the_same_tripod_changes() {
        let buff = crate::models::SkillBuffData {
            id: 51,
            per_level_data: HashMap::from([("1".to_string(), PerLevelData::default())]),
            ..Default::default()
        };
        for (relative, changed_value, expected) in [(true, 25, 401.25), (false, 17, 51.0)] {
            let runtime = SkillRuntimeData {
                buff_stat_changes: HashMap::from([(
                    51,
                    HashMap::from([("critical_hit_rate".to_string(), (changed_value, relative))]),
                )]),
                buff_added_stats: HashMap::from([(
                    51,
                    vec![crate::models::PassiveOption {
                        option_type: "stat".to_string(),
                        key_stat: "critical_hit_rate".to_string(),
                        value: 107,
                        ..Default::default()
                    }],
                )]),
                ..Default::default()
            };
            let resolved = get_level_data_resolved(&buff, 1, Some(&runtime), 3).unwrap();
            assert_eq!(resolved.passive_options[0].value as f64, expected);
        }
    }

    #[test]
    fn resolved_passive_stats_truncate_at_application_for_both_signs() {
        let mut stats = PlayerStats::default();
        stats.owner_id = 1;
        for (value, expected) in [(401.75, 0.0401), (-401.75, -0.0401)] {
            let option = crate::models::PassiveOption {
                option_type: "stat".to_string(),
                key_stat: "def_x".to_string(),
                value,
                ..Default::default()
            };
            assert_eq!(
                get_passive_option_stat_value(&option, 51, None),
                (value as i64)
            );
            stats.physical_defense_x_break.clear();
            apply_defense_x_target_passive_stat(
                &mut stats,
                1,
                2,
                &option,
                0,
                StatSource::Test,
                STAT_PRIORITY_DEFAULT,
            );
            assert_eq!(stats.physical_defense_x_break.value(), -expected);
            let incoming = crate::models::PassiveOption {
                key_stat: "physical_inc_rate".to_string(),
                ..option
            };
            let Some(TargetDamageTakenBonus::Incoming(_, actual)) =
                target_damage_taken_bonus(&incoming, None)
            else {
                panic!("expected incoming damage stat");
            };
            assert_eq!(actual, expected);
        }
    }

    #[test]
    fn shining_growth_runtime_adjustment_resolves_full_crit_rate() {
        let status_effect_id = 201618_u32;
        let skill_buff = crate::models::SkillBuffData {
            id: status_effect_id as i32,
            per_level_data: HashMap::from([(
                "1".to_string(),
                PerLevelData {
                    passive_options: vec![crate::models::PassiveOption {
                        option_type: "stat".to_string(),
                        key_stat: "critical_hit_rate".to_string(),
                        value: 600,
                        ..Default::default()
                    }],
                    ..Default::default()
                },
            )]),
            ..Default::default()
        };
        let skill_runtime = SkillRuntimeData {
            buff_stat_changes: HashMap::from([(
                status_effect_id,
                HashMap::from([("critical_hit_rate".to_string(), (97, true))]),
            )]),
            ..Default::default()
        };

        let resolved = get_level_data_resolved(&skill_buff, 1, Some(&skill_runtime), 1)
            .expect("Shining Growth level data should resolve");

        assert_eq!(resolved.passive_options[0].value, 1182.0);
    }

    #[test]
    fn stale_inspect_base_stats_are_not_reused() {
        let snapshot = InspectSnapshot::default();
        let mut stale = PlayerStats::default();
        stale.skill_attack_power_multiplier.insert(42, 0.5);
        let owner_entity = Entity {
            id: 123,
            class_id: 202,
            inspect_snapshot: Some(snapshot.clone()),
            inspect_base_stats: Some(crate::live::entity_tracker::InspectBaseStats {
                owner_id: 999,
                class_id: 202,
                stats: Arc::new(stale),
            }),
            ..Default::default()
        };

        let actual = player_stats_from_inspect_snapshot(&owner_entity, &snapshot, 123, 202);

        assert!(!actual.skill_attack_power_multiplier.contains_key(&42));
    }
    use crate::live::id_tracker::IdTracker;
    use crate::live::party_tracker::PartyTracker;
    use crate::live::status_tracker::StatusTracker;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn missing_required_source_stats_invalidates() {
        let result = require_source_player_stats(
            SourceStatsRequirement::AttackPowerAmplify,
            None,
            123,
            456,
            789,
            true,
        );

        assert!(matches!(
            result,
            Err(RdpsInvalidReason::MissingRequiredSourceStats {
                source_entity_id: 123,
                source_skill_id: 456,
                status_effect_id: 789,
                requirement: SourceStatsRequirement::AttackPowerAmplify,
            })
        ));
    }

    #[test]
    fn missing_optional_source_stats_does_not_invalidate() {
        let result = require_source_player_stats(
            SourceStatsRequirement::IdentityDamageMultiplier,
            None,
            123,
            456,
            789,
            false,
        );

        assert!(matches!(result, Ok(None)));
    }

    #[test]
    fn zero_identity_passive_stat_does_not_require_source_stats() {
        let mut stats = PlayerStats::default();
        let option = crate::models::PassiveOption {
            option_type: "stat".to_string(),
            key_stat: "skill_damage_sub_rate_2".to_string(),
            key_index: 0,
            value: 0,
        };
        let skill_buff = crate::models::SkillBuffData {
            source_skills: Some(vec![SUPPORT_IDENTITY_SOURCE_SKILLS[0]]),
            ..Default::default()
        };

        let result = apply_source_passive_stat(
            &mut stats,
            &option,
            &skill_buff,
            123,
            456,
            0,
            789,
            None,
            true,
            false,
            None,
            StatSource::Test,
            STAT_PRIORITY_DEFAULT,
        );

        assert!(result.is_ok());
    }

    #[test]
    fn berserker_burst_passive_stat_scales_with_identity_2() {
        let mut owner_stats = PlayerStats::default();
        owner_stats
            .spec_bonus_identity_2
            .add_self(0.5, StatSource::Test);
        let option = crate::models::PassiveOption {
            option_type: "stat".to_string(),
            key_stat: "critical_hit_rate".to_string(),
            key_index: 0,
            value: 3000,
        };

        assert_eq!(
            get_passive_option_stat_value(&option, 10080102, Some(&owner_stats)),
            4500
        );
        assert_eq!(get_passive_option_stat_value(&option, 10080102, None), 3000);
        assert_eq!(
            get_passive_option_stat_value(&option, 123, Some(&owner_stats)),
            3000
        );
    }

    #[test]
    fn passive_addon_fallback_handles_status_effect_multiplier() {
        let mut stats = PlayerStats::default();
        let option = crate::models::PassiveOption {
            option_type: "skill_status_effect_stat_multiplier".to_string(),
            key_stat: String::new(),
            key_index: 123,
            value: 2500,
        };

        apply_passive_addon_option(
            &mut stats,
            &option,
            1,
            0,
            StatSource::Test,
            STAT_PRIORITY_DEFAULT,
        );

        assert_eq!(
            stats.skill_status_effect_multiplier.get(&123).copied(),
            Some(0.25)
        );
    }

    #[test]
    fn self_source_uses_attacker_stats() {
        let source_stats = Arc::new(PlayerStats::default());
        let attacker_stats = PlayerStats::default();
        let result =
            resolve_self_source_stats(Some(&source_stats), None, 123, 123, 0, &attacker_stats);

        assert!(result.is_some_and(|stats| std::ptr::eq(stats, &attacker_stats)));
    }

    #[test]
    fn loading_discovery_preserves_observed_party_scope_for_both_packet_orders() {
        ensure_rdps_test_data();
        for (local_character_id, has_local_mapping) in [(0, true), (101, true), (0, false)] {
            for loading_arrives_first in [false, true] {
                let id_tracker = Rc::new(RefCell::new(IdTracker::new()));
                let party_tracker = Rc::new(RefCell::new(PartyTracker::new(id_tracker.clone())));
                let status_tracker =
                    Rc::new(RefCell::new(StatusTracker::new(party_tracker.clone())));
                let mut tracker =
                    EntityTracker::new(status_tracker, id_tracker.clone(), party_tracker.clone());
                tracker.local_entity_id = 1;
                tracker.local_character_id = local_character_id;
                for entity_id in 1..=8 {
                    let character_id = 100 + entity_id;
                    if entity_id != 1 || has_local_mapping {
                        id_tracker.borrow_mut().add_mapping(character_id, entity_id);
                    }
                    tracker.entities.insert(
                        entity_id,
                        test_player(entity_id, character_id, "player", None, None),
                    );
                }

                let loaded_characters = (101..=108).collect::<Vec<_>>();
                if loading_arrives_first {
                    tracker.observe_loading_participants(1, loaded_characters.clone());
                }
                // Loading order supplies inspect candidates, never party membership.
                for entity_id in 1..=4 {
                    party_tracker
                        .borrow_mut()
                        .add(500, 40, 100 + entity_id, entity_id, None);
                }
                if !loading_arrives_first {
                    tracker.observe_loading_participants(1, loaded_characters);
                }
                assert_eq!(
                    tracker.inspect_discovery_characters(),
                    (101..=108).collect::<Vec<_>>()
                );
                assert_eq!(party_tracker.borrow().get_party_id_for_character(105), None);
                // Actual packets can supply nonconsecutive server party IDs.
                for entity_id in 5..=8 {
                    party_tracker
                        .borrow_mut()
                        .add(500, 900, 100 + entity_id, entity_id, None);
                }
                assert_eq!(
                    party_tracker.borrow().get_party_id_for_character(105),
                    Some(900)
                );
                assert!(tracker.are_same_party_entities(5, 6));
                assert!(!tracker.are_same_party_entities(1, 5));

                // Real Artist AP, identity, and hyper buffs observed on a damage dealer
                // must survive source selection immediately, including without InitPC.
                let effects =
                    [314010, 310506, 319503].map(|status_effect_id| StatusEffectDetails {
                        status_effect_id,
                        unique_group: SKILL_BUFF_DATA[&status_effect_id].unique_group,
                        source_id: 5,
                        ..Default::default()
                    });
                let selected =
                    select_source_effects_for_affected_entity(6, 106, &effects, &tracker, None);
                assert_eq!(selected.len(), 3);
                assert!(selected.iter().all(|(_, source_id)| *source_id == 5));
                assert!(
                    select_source_effects_for_affected_entity(1, 101, &effects, &tracker, None)
                        .is_empty()
                );

                let brand = StatusEffectDetails {
                    status_effect_id: 314260,
                    unique_group: 210230,
                    source_id: 5,
                    ..Default::default()
                };
                let boss = Entity {
                    id: 9,
                    npc_id: 486101,
                    entity_type: crate::models::EntityType::Boss,
                    ..Default::default()
                };
                for (attacker_id, expected_effect_count) in [(6, 1), (1, 0)] {
                    let selected = filter_target_effects_for_attacker(
                        &tracker.entities[&attacker_id],
                        &boss,
                        std::slice::from_ref(&brand),
                        &tracker,
                        None,
                    );
                    assert_eq!(selected.len(), expected_effect_count);
                }
                // A late roster entry can change attribution even with both inspect snapshots present.
                party_tracker
                    .borrow_mut()
                    .replace_party_members(500, 900, [(106, "DPS".into())]);
                for id in [5, 6] {
                    tracker.entities.get_mut(&id).unwrap().inspect_snapshot =
                        Some(InspectSnapshot::default());
                }
                for registered in [false, true] {
                    if registered {
                        party_tracker.borrow_mut().add(500, 900, 105, 5, None);
                    }
                    let buffs =
                        select_source_effects_for_affected_entity(6, 106, &effects, &tracker, None);
                    assert_eq!(buffs.len(), if registered { 3 } else { 0 });
                    for (attacker, visible) in [(5, true), (6, registered)] {
                        let selected = filter_target_effects_for_attacker(
                            &tracker.entities[&attacker],
                            &boss,
                            std::slice::from_ref(&brand),
                            &tracker,
                            None,
                        );
                        assert_eq!(selected.len(), usize::from(visible));
                    }
                }
            }
        }
    }

    #[test]
    fn party_scoped_owner_resolution_prefers_same_party_dance_owner() {
        let tracker = test_entity_tracker(vec![
            test_player(1, 101, "support_a", Some(vec![2000361]), None),
            test_player(2, 201, "support_b", Some(vec![2000361]), None),
            test_player(3, 102, "attacker", None, None),
        ]);
        let skill_buff = dance_skill_buff(2000361);
        let effect = StatusEffectDetails {
            status_effect_id: 2000361,
            unique_group: 2000360,
            source_id: 2,
            ..Default::default()
        };

        let source_id = resolve_effect_source_id(
            &effect,
            &skill_buff,
            owner_scope_for_effect(&skill_buff, 3, 102),
            &tracker,
            None,
        );

        assert_eq!(source_id, 1);
    }

    #[test]
    fn party_scoped_owner_resolution_rejects_cross_party_dance_owner() {
        let tracker = test_entity_tracker(vec![
            test_player(1, 101, "support_a", None, None),
            test_player(2, 201, "support_b", Some(vec![2000361]), None),
            test_player(3, 102, "attacker", None, None),
        ]);
        let skill_buff = dance_skill_buff(2000361);
        let effect = StatusEffectDetails {
            status_effect_id: 2000361,
            unique_group: 2000360,
            source_id: 2,
            ..Default::default()
        };

        let source_id = resolve_effect_source_id(
            &effect,
            &skill_buff,
            owner_scope_for_effect(&skill_buff, 3, 102),
            &tracker,
            None,
        );

        assert_eq!(source_id, 0);
    }

    #[test]
    fn source_selection_filters_invalid_owner_before_unique_grouping() {
        let tracker = test_entity_tracker(vec![
            test_player(1, 101, "support_a", Some(vec![2000362]), None),
            test_player(2, 201, "support_b", Some(vec![2000361]), None),
            test_player(3, 102, "attacker", None, None),
        ]);
        let effects = vec![
            StatusEffectDetails {
                status_effect_id: 2000361,
                unique_group: 2000360,
                source_id: 2,
                ..Default::default()
            },
            StatusEffectDetails {
                status_effect_id: 2000362,
                unique_group: 2000360,
                source_id: 1,
                ..Default::default()
            },
        ];
        let mut skill_buffs = HashMap::new();
        skill_buffs.insert(2000361, dance_skill_buff(2000361));
        skill_buffs.insert(2000362, dance_skill_buff(2000362));

        let selected = select_source_effects_for_affected_entity_with(
            3,
            102,
            &effects,
            &tracker,
            None,
            |status_effect_id| skill_buffs.get(&status_effect_id),
        );

        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].0.status_effect_id, 2000362);
        assert_eq!(selected[0].1, 1);
    }

    #[test]
    fn source_rdps_preserves_direct_same_party_source_without_owner_metadata() {
        ensure_rdps_test_data();
        let tracker = test_entity_tracker(vec![
            test_player(1, 101, "source", None, None),
            test_player(3, 102, "attacker", None, None),
        ]);
        let mut stats = PlayerStats {
            owner_id: 3,
            ..Default::default()
        };
        let attacker_stats = PlayerStats {
            owner_id: 3,
            ..Default::default()
        };
        let mut contributions = Vec::new();
        let effects = vec![StatusEffectDetails {
            status_effect_id: 2000361,
            unique_group: 2000360,
            source_id: 1,
            source_skill_id: Some(777),
            ..Default::default()
        }];

        append_source_contributions(
            &mut stats,
            &mut contributions,
            3,
            0,
            102,
            &attacker_stats,
            0,
            &HitFlag::NORMAL,
            None,
            false,
            None,
            &effects,
            0,
            &tracker,
            None,
            None,
            false,
        )
        .unwrap();

        assert_approx_eq(stats.evolution_damage.get_value_for_entity_id(1), 0.07);
        assert_eq!(contributions.len(), 1);
        assert_eq!(contributions[0].rdps_type, RDPS_TYPE_DAMAGE_BUFF);
        assert_eq!(contributions[0].source_entity_id, 1);
        assert_eq!(contributions[0].source_skill_id, 777);
        assert_approx_eq(contributions[0].factor, 0.07);
    }

    #[test]
    fn source_rdps_preserves_unresolved_source_stat_application_without_attribution() {
        ensure_rdps_test_data();
        let tracker = test_entity_tracker(vec![test_player(3, 102, "attacker", None, None)]);
        let mut stats = PlayerStats {
            owner_id: 3,
            ..Default::default()
        };
        let attacker_stats = PlayerStats {
            owner_id: 3,
            ..Default::default()
        };
        let mut contributions = Vec::new();
        let effects = vec![StatusEffectDetails {
            status_effect_id: 2000361,
            unique_group: 2000360,
            source_id: 999,
            source_skill_id: Some(777),
            ..Default::default()
        }];

        append_source_contributions(
            &mut stats,
            &mut contributions,
            3,
            0,
            102,
            &attacker_stats,
            0,
            &HitFlag::NORMAL,
            None,
            false,
            None,
            &effects,
            0,
            &tracker,
            None,
            None,
            false,
        )
        .unwrap();

        assert_approx_eq(stats.evolution_damage.get_value_for_entity_id(999), 0.07);
        assert!(contributions.is_empty());
    }

    #[test]
    fn target_rdps_preserves_direct_same_party_source_without_owner_metadata() {
        ensure_rdps_test_data();
        let tracker = test_entity_tracker(vec![
            test_player(1, 101, "source", None, None),
            test_player(3, 102, "attacker", None, None),
        ]);
        let attacker = tracker.entities.get(&3).unwrap().clone();
        let mut stats = PlayerStats {
            owner_id: attacker.id,
            ..Default::default()
        };
        let attacker_stats = PlayerStats {
            owner_id: attacker.id,
            ..Default::default()
        };
        let mut contributions = Vec::new();
        let effects = vec![StatusEffectDetails {
            status_effect_id: 521301,
            unique_group: 521301,
            source_id: 1,
            source_skill_id: Some(555),
            ..Default::default()
        }];

        append_target_contributions(
            &mut stats,
            &mut contributions,
            &attacker,
            attacker.character_id,
            &attacker_stats,
            0,
            0,
            &HitOption::NONE,
            &HitFlag::NORMAL,
            true,
            None,
            0,
            false,
            &Entity::default(),
            &effects,
            0,
            &tracker,
            None,
            None,
        )
        .unwrap();

        assert_approx_eq(stats.outgoing_dmg_stat_amp.get_value_for_entity_id(1), 0.05);
        assert_approx_eq(stats.get_damage_window_multiplier(false, 0), 1.0);
        assert_eq!(contributions.len(), 1);
        assert_eq!(contributions[0].rdps_type, RDPS_TYPE_TARGET_DEBUFF);
        assert_eq!(contributions[0].source_entity_id, 1);
        assert_eq!(contributions[0].source_skill_id, 555);
        assert_approx_eq(contributions[0].factor, 0.05);
    }

    #[test]
    fn dagger_bracelet_defense_break_joins_the_def_x_layer_with_its_applier() {
        ensure_rdps_test_data();
        let tracker = test_entity_tracker(vec![
            test_player(1, 101, "source", None, None),
            test_player(3, 102, "attacker", None, None),
        ]);
        let attacker = tracker.entities.get(&3).unwrap().clone();
        let mut stats = PlayerStats {
            owner_id: attacker.id,
            ..Default::default()
        };
        let attacker_stats = PlayerStats {
            owner_id: attacker.id,
            ..Default::default()
        };
        let mut contributions = Vec::new();
        // Dagger (605000033) is a def_x / res_x -2.5% passive option applied by another player.
        let effects = vec![StatusEffectDetails {
            status_effect_id: 605000033,
            unique_group: 605000040,
            source_id: 1,
            ..Default::default()
        }];

        append_target_contributions(
            &mut stats,
            &mut contributions,
            &attacker,
            attacker.character_id,
            &attacker_stats,
            0,
            0,
            &HitOption::NONE,
            &HitFlag::NORMAL,
            true,
            None,
            0,
            false,
            &Entity::default(),
            &effects,
            0,
            &tracker,
            None,
            None,
        )
        .unwrap();

        // It lands in the DEF_X layer credited to its applier, not in the synergy layer.
        assert_approx_eq(
            stats.physical_defense_x_break.get_value_for_entity_id(1),
            0.025,
        );
        assert_approx_eq(
            stats.magical_defense_x_break.get_value_for_entity_id(1),
            0.025,
        );
        assert_approx_eq(stats.physical_defense_break.get_value_for_entity_id(1), 0.0);
        assert_eq!(contributions.len(), 1);
        assert_eq!(contributions[0].rdps_type, RDPS_TYPE_TARGET_DEBUFF);
        assert_eq!(contributions[0].source_entity_id, 1);
        assert_approx_eq(contributions[0].factor, 2.0 / 1.975 - 1.0);
    }

    #[test]
    fn unscoped_source_selection_preserves_unique_group_resolution() {
        let tracker = test_entity_tracker(vec![test_player(1, 101, "source", None, None)]);
        let effects = vec![
            StatusEffectDetails {
                status_effect_id: 112,
                unique_group: 10,
                source_id: 1,
                ..Default::default()
            },
            StatusEffectDetails {
                status_effect_id: 111,
                unique_group: 10,
                source_id: 1,
                ..Default::default()
            },
        ];
        let mut skill_buffs = HashMap::new();
        skill_buffs.insert(
            111,
            crate::models::SkillBuffData {
                id: 111,
                unique_group: 10,
                ..Default::default()
            },
        );
        skill_buffs.insert(
            112,
            crate::models::SkillBuffData {
                id: 112,
                unique_group: 10,
                ..Default::default()
            },
        );

        let selected = select_source_effects_for_affected_entity_with(
            3,
            102,
            &effects,
            &tracker,
            None,
            |status_effect_id| skill_buffs.get(&status_effect_id),
        );

        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].0.status_effect_id, 111);
        assert_eq!(selected[0].1, 1);
    }

    #[test]
    fn party_scoped_resolution_preserves_same_party_raw_source_without_owner_metadata() {
        let tracker = test_entity_tracker(vec![
            test_player(1, 101, "support_a", None, None),
            test_player(2, 201, "support_b", Some(vec![2000361]), None),
            test_player(3, 102, "attacker", None, None),
        ]);
        let skill_buff = dance_skill_buff(2000361);
        let effect = StatusEffectDetails {
            status_effect_id: 2000361,
            unique_group: 2000360,
            source_id: 1,
            ..Default::default()
        };

        let source_id = resolve_effect_source_id(
            &effect,
            &skill_buff,
            owner_scope_for_effect(&skill_buff, 3, 102),
            &tracker,
            None,
        );

        assert_eq!(source_id, 1);
    }

    fn test_entity_tracker(players: Vec<Entity>) -> EntityTracker {
        let id_tracker = Rc::new(RefCell::new(IdTracker::new()));
        let party_tracker = Rc::new(RefCell::new(PartyTracker::new(id_tracker.clone())));
        let status_tracker = Rc::new(RefCell::new(StatusTracker::new(party_tracker.clone())));
        let mut tracker =
            EntityTracker::new(status_tracker, id_tracker.clone(), party_tracker.clone());

        for player in players {
            id_tracker
                .borrow_mut()
                .add_mapping(player.character_id, player.id);
            let party_id = if player.character_id < 200 { 1 } else { 2 };
            party_tracker.borrow_mut().add(
                1,
                party_id,
                player.character_id,
                player.id,
                Some(player.name.clone()),
            );
            tracker.entities.insert(player.id, player);
        }

        tracker
    }

    fn test_player(
        id: u64,
        character_id: u64,
        name: &str,
        buff_id_ownership: Option<Vec<u32>>,
        buff_unique_group_ownership: Option<Vec<u32>>,
    ) -> Entity {
        let inspect_snapshot =
            if buff_id_ownership.is_some() || buff_unique_group_ownership.is_some() {
                let mut snapshot = InspectSnapshot::default();
                snapshot.derived_stats.buff_id_ownership = buff_id_ownership.unwrap_or_default();
                snapshot.derived_stats.buff_unique_group_ownership =
                    buff_unique_group_ownership.unwrap_or_default();
                Some(snapshot)
            } else {
                None
            };

        Entity {
            id,
            character_id,
            name: name.to_string(),
            entity_type: EntityType::Player,
            inspect_snapshot,
            ..Default::default()
        }
    }

    fn dance_skill_buff(id: i32) -> crate::models::SkillBuffData {
        crate::models::SkillBuffData {
            id,
            target: "self_party".to_string(),
            unique_group: 2000360,
            ..Default::default()
        }
    }

    fn ensure_rdps_test_data() {
        crate::live::test_data::initialize();
    }

    fn assert_approx_eq(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() < 1e-9,
            "expected {actual} to equal {expected}"
        );
    }

    const POTION_ID: u64 = 0xFFFF_FFFF_3238_0000;

    struct HitOptions {
        hit_flag: HitFlag,
        critical_tier: Option<u8>,
        attribute: bool,
        other_attack_power: f64,
        raid_captain: bool,
        hyper: bool,
        skill_effect_id: u32,
        target_effects: Vec<StatusEffectDetails>,
        buffered: bool,
    }

    impl Default for HitOptions {
        fn default() -> Self {
            Self {
                hit_flag: HitFlag::NORMAL,
                critical_tier: None,
                // Tests pin the attribution switch themselves; the shipped value is not a requirement here.
                attribute: true,
                other_attack_power: 0.0,
                raid_captain: false,
                hyper: false,
                skill_effect_id: 0,
                target_effects: Vec::new(),
                buffered: false,
            }
        }
    }

    fn atropine(player_id: u64) -> StatusEffectDetails {
        StatusEffectDetails {
            status_effect_id: 32380,
            source_id: player_id,
            target_id: player_id,
            skill_level: 1,
            stack_count: 1,
            ..Default::default()
        }
    }

    fn run_hit(player_id: u64, damage: i64, buffs: &[StatusEffectDetails]) -> HitAnalysisResult {
        run_hit_with_options(player_id, damage, buffs, HitOptions::default())
    }

    fn run_hit_with_options(
        player_id: u64,
        damage: i64,
        buffs: &[StatusEffectDetails],
        options: HitOptions,
    ) -> HitAnalysisResult {
        crate::live::test_data::initialize();
        let mut base = base_stats();
        base.owner_id = player_id;
        base.attack_power_rate
            .add_self(options.other_attack_power, StatSource::Base);
        if options.raid_captain {
            base.add_ability_feature("troop_leader", 1, &[5500], player_id);
        }
        run_hit_with_stats(base, damage, buffs, options)
    }

    fn run_hit_with_stats(
        base: PlayerStats,
        damage: i64,
        buffs: &[StatusEffectDetails],
        options: HitOptions,
    ) -> HitAnalysisResult {
        let player_id = base.owner_id;
        let attacker = Entity {
            id: player_id,
            name: format!("Player {player_id}"),
            entity_type: EntityType::Player,
            class_id: 102,
            level: 70,
            inspect_snapshot: Some(InspectSnapshot::default()),
            inspect_base_stats: Some(InspectBaseStats {
                owner_id: player_id,
                class_id: 102,
                stats: Arc::new(base),
            }),
            ..Default::default()
        };
        let ids = Rc::new(RefCell::new(IdTracker::new()));
        let party = Rc::new(RefCell::new(PartyTracker::new(ids.clone())));
        let statuses = Rc::new(RefCell::new(StatusTracker::new(party.clone())));
        let mut tracker = EntityTracker::new(statuses, ids, party);
        let buffered = options
            .buffered
            .then(|| HashMap::from([(player_id, attacker.clone())]));
        if !options.buffered {
            tracker.entities.insert(player_id, attacker.clone());
        }
        let target = crate::live::npc_windows::tests::drex();
        analyze_hit_rdps(
            &attacker,
            &target,
            damage,
            0,
            0,
            options.skill_effect_id,
            &HitOption::NONE,
            &options.hit_flag,
            options.critical_tier,
            None,
            0,
            options.hyper,
            false,
            buffs,
            &options.target_effects,
            1000,
            &tracker,
            buffered.as_ref(),
            None,
            NpcDamageAttribution::DAMAGE_TAKEN,
            options.attribute,
        )
    }

    #[test]
    fn standing_striker_gain_includes_flat_evolution_but_utilization_only_counts_stacks() {
        crate::live::test_data::initialize();
        // 100k base damage with 30% other evolution. The flat bonus remains at zero stacks.
        for (rank, flat, buff, stacks, damage, stacked, maximum) in [
            (1, 0.06, 2000441, 6, 140500, 4500, 4500),
            (2, 0.12, 2000442, 0, 142000, 0, 9000),
            (2, 0.12, 2000442, 3, 146500, 4500, 9000),
            (2, 0.12, 2000442, 6, 151000, 9000, 9000),
        ] {
            let mut base = base_stats();
            base.evolution_damage
                .set_self(0.30 + flat, StatSource::Test);
            let ability = &crate::data::EXTERNAL_ABILITY_DATA[&1000440];
            base.add_identified_ability_feature(
                1000440,
                &ability.feature_type,
                rank,
                &ability.levels[&rank].values,
                1,
            );
            let effects = if stacks == 0 {
                vec![]
            } else {
                vec![StatusEffectDetails {
                    source_id: 1,
                    target_id: 1,
                    status_effect_id: buff,
                    stack_count: stacks,
                    skill_level: 1,
                    ..Default::default()
                }]
            };
            for (buffered, hyper) in [(false, false), (true, false), (false, true)] {
                let result = run_hit_with_stats(
                    base.clone(),
                    damage,
                    &effects,
                    HitOptions {
                        buffered,
                        hyper,
                        ..Default::default()
                    },
                );
                let metrics = result.stat_damage_metrics.unwrap();
                let gain = metrics.standing_striker_damage_gain;
                let utilization = metrics.standing_striker_efficiency;
                if hyper {
                    assert_eq!(gain.damage_done_by_stat_plus_value, 0);
                    assert_eq!(utilization.damage_done_by_stat_plus_value, 0);
                    continue;
                }
                assert_eq!(gain.damage_done_by_stat_plus_value, damage);
                assert!((gain.damage_done_by_stat - 130000).abs() <= 1);
                assert!((utilization.damage_done_by_stat - stacked).abs() <= 1);
                assert!((utilization.damage_done_by_stat_plus_value - maximum).abs() <= 1);
            }
        }
    }

    #[test]
    fn supersonic_breakthrough_utilization_records_the_damage_gained_and_its_ceiling() {
        crate::live::test_data::initialize();
        // Apply speed conversion on top of 30% other evolution, on a 100k base hit.
        for (rank, speed, damage, gained, maximum) in [
            (1, 0.20, 132000, 2000, 12000),
            (2, 0.00, 130000, 0, 24000),
            (2, 0.40, 138000, 8000, 24000),
            (2, 0.50, 152000, 22000, 24000),
            (2, 0.80, 154000, 24000, 24000),
        ] {
            let mut base = base_stats();
            base.evolution_damage.set_self(0.30, StatSource::Test);
            base.attack_speed_rate.set_self(speed, StatSource::Test);
            base.move_speed_rate.set_self(speed, StatSource::Test);
            let ability = &crate::data::EXTERNAL_ABILITY_DATA[&1000420];
            base.add_identified_ability_feature(
                1000420,
                &ability.feature_type,
                rank,
                &ability.levels[&rank].values,
                1,
            );
            let hit = run_hit_with_stats(base, damage, &[], HitOptions::default());
            let metrics = hit.stat_damage_metrics.unwrap();
            let utilization = metrics.supersonic_breakthrough_efficiency;
            assert!((utilization.damage_done_by_stat - gained).abs() <= 1);
            assert!((utilization.damage_done_by_stat_plus_value - maximum).abs() <= 1);
            assert_eq!(
                metrics
                    .standing_striker_damage_gain
                    .damage_done_by_stat_plus_value,
                0
            );
        }
    }

    #[test]
    fn hit_analysis_uses_the_packet_tier_for_dot_crits() {
        let event = meter_defs::defs::SkillDamageEvent {
            critical_tier: Some(3),
            has_critical_tier: 1,
            damage: 40000,
            ..Default::default()
        };
        let hit = crate::models::DamageData::from_event(0, 0, &event);
        let result = run_hit_with_options(
            1,
            hit.damage,
            &[],
            HitOptions {
                hit_flag: HitFlag::DOT_CRITICAL,
                critical_tier: hit.critical_tier,
                ..Default::default()
            },
        );
        assert_eq!(result.crit_metrics.unwrap().without_crit, 10000);
    }

    #[test]
    fn atropine_attack_power_is_separated_for_each_player() {
        for (player_id, damage, expected) in [(1, 130_000, 30_000), (3, 260_000, 60_000)] {
            let analysis = run_hit_with_options(
                player_id,
                damage,
                &[atropine(player_id)],
                HitOptions {
                    attribute: true,
                    ..Default::default()
                },
            );
            let HitRdpsOutcome::Computed(result) = analysis.rdps else {
                panic!("hit analysis failed: {:?}", analysis.rdps);
            };
            assert_eq!(result.entity_attributions.len(), 1);
            assert_eq!(result.entity_attributions[0].source_entity_id, POTION_ID);
            assert_eq!(result.entity_attributions[0].damage, expected);
            assert_eq!(result.rdps_damage_received_support, 0);
            let groups: Vec<_> = result
                .skill_group_attributions
                .iter()
                .filter(|entry| entry.source_entity_id == POTION_ID)
                .collect();
            assert_eq!(groups.len(), 1);
            assert_eq!(groups[0].group_name, "attack_power_rate_/$@[16,32380]");
        }
    }

    #[test]
    fn atropine_gain_retains_other_attack_power_in_both_modes() {
        for attribute in [false, true] {
            for (other_attack_power, damage, baseline) in
                [(0.2, 150_000, 120_000), (-0.2, 110_000, 80_000)]
            {
                let hit = run_hit_with_options(
                    1,
                    damage,
                    &[atropine(1)],
                    HitOptions {
                        attribute,
                        other_attack_power,
                        ..Default::default()
                    },
                );
                let gain = hit.stat_damage_metrics.unwrap().atropine_damage_bonus;
                assert_eq!(gain.damage_done_by_stat_plus_value, damage);
                assert!((gain.damage_done_by_stat - baseline).abs() <= 1);
                let HitRdpsOutcome::Computed(result) = hit.rdps else {
                    panic!("invalid hit")
                };
                assert_eq!(
                    result
                        .entity_attributions
                        .iter()
                        .any(|entry| entry.source_entity_id == POTION_ID),
                    attribute
                );
            }
        }
    }

    #[test]
    fn atropine_does_not_gain_damage_on_unbuffed_or_unaffected_hits() {
        for attribute in [false, true] {
            for (buffs, hyper, skill_effect_id) in [
                (vec![], false, 0),
                (vec![atropine(1)], true, 0),
                (vec![atropine(1)], false, 98725),
            ] {
                let hit = run_hit_with_options(
                    1,
                    130_000,
                    &buffs,
                    HitOptions {
                        attribute,
                        hyper,
                        skill_effect_id,
                        ..Default::default()
                    },
                );
                let gain = hit.stat_damage_metrics.unwrap().atropine_damage_bonus;
                assert_eq!(gain.damage_done_by_stat_plus_value, 130_000);
                assert_eq!(gain.damage_done_by_stat, 130_000);
                if let HitRdpsOutcome::Computed(result) = hit.rdps {
                    assert!(result.entity_attributions.is_empty());
                } else {
                    assert!(matches!(
                        hit.rdps,
                        HitRdpsOutcome::NotApplicable(
                            RdpsNotApplicableReason::BuffsCannotAffectSkill
                        )
                    ));
                }
            }
        }
    }

    #[test]
    fn atropine_speed_and_raid_captain_remain_player_owned() {
        for attribute in [false, true] {
            let hit = run_hit_with_options(
                1,
                144_300,
                &[atropine(1)],
                HitOptions {
                    attribute,
                    raid_captain: true,
                    ..Default::default()
                },
            );
            let metrics = hit.stat_damage_metrics.unwrap();
            assert!((metrics.atropine_damage_bonus.damage_done_by_stat - 111_000).abs() <= 1);
            assert!(
                (metrics
                    .raid_captain_efficiency
                    .damage_done_by_stat_plus_value
                    - 2 * metrics.raid_captain_efficiency.damage_done_by_stat)
                    .abs()
                    <= 2
            );
            let HitRdpsOutcome::Computed(result) = hit.rdps else {
                panic!("invalid hit")
            };
            assert_eq!(
                result.rdps_damage_received,
                if attribute { 33_300 } else { 0 }
            );
            assert!(
                result
                    .skill_group_attributions
                    .iter()
                    .filter(|entry| entry.source_entity_id == POTION_ID)
                    .all(|entry| entry.group_name == "attack_power_rate_/$@[16,32380]")
            );
        }
    }

    #[test]
    fn atropine_assigns_only_attack_power_to_potion_in_buff_stats() {
        crate::live::test_data::initialize();
        for attribute in [false, true] {
            let mut stats = base_stats();
            stats.add_ability_feature("troop_leader", 1, &[5500], 1);
            let attacker_stats = stats.clone();
            let ids = Rc::new(RefCell::new(IdTracker::new()));
            let party = Rc::new(RefCell::new(PartyTracker::new(ids.clone())));
            let statuses = Rc::new(RefCell::new(StatusTracker::new(party.clone())));
            let tracker = EntityTracker::new(statuses, ids, party);
            let attack_power = append_source_contributions(
                &mut stats,
                &mut Vec::new(),
                1,
                102,
                0,
                &attacker_stats,
                0,
                &HitFlag::NORMAL,
                None,
                false,
                None,
                &[atropine(1)],
                1000,
                &tracker,
                None,
                None,
                attribute,
            )
            .unwrap();
            crate::live::npc_windows::tests::apply_dynamic(&mut stats, &Entity::default());
            assert!((attack_power - 0.3).abs() < 1e-8);
            assert!(
                (stats.attack_power_rate.get_value_for_entity_id(POTION_ID)
                    - if attribute { 0.3 } else { 0.0 })
                .abs()
                    < 1e-8
            );
            for stat in [&stats.move_speed_rate, &stats.attack_speed_rate] {
                assert!((stat.self_value() - 0.2).abs() < 1e-8);
                assert_eq!(stat.get_value_for_entity_id(POTION_ID), 0.0);
            }
            assert!((stats.move_speed_to_damage_rate.self_value() - 0.11).abs() < 1e-8);
            assert_eq!(
                stats
                    .move_speed_to_damage_rate
                    .get_value_for_entity_id(POTION_ID),
                0.0
            );
        }
    }

    #[test]
    fn atropine_uses_frozen_buffs_and_attacker_for_buffered_hits() {
        let mut live_buffs = vec![atropine(1)];
        let frozen_buffs = live_buffs.clone();
        live_buffs.clear();
        let queued = run_hit_with_options(
            1,
            130_000,
            &frozen_buffs,
            HitOptions {
                attribute: true,
                buffered: true,
                ..Default::default()
            },
        );
        let HitRdpsOutcome::Computed(result) = queued.rdps else {
            panic!("invalid queued hit")
        };
        assert_eq!(result.rdps_damage_received, 30_000);
        let later = run_hit(1, 100_000, &live_buffs);
        let HitRdpsOutcome::Computed(result) = later.rdps else {
            panic!("invalid later hit")
        };
        assert_eq!(result.rdps_damage_received, 0);
        let mut gain = queued.stat_damage_metrics.unwrap().atropine_damage_bonus;
        gain.merge(later.stat_damage_metrics.unwrap().atropine_damage_bonus);
        assert_eq!(gain.damage_done_by_stat_plus_value, 230_000);
        assert!((gain.damage_done_by_stat - 200_000).abs() <= 1);
    }

    #[test]
    fn atropine_gain_is_independent_of_npc_and_dark_grenade_allocation() {
        for attribute in [false, true] {
            let hit = run_hit_with_options(
                1,
                171_600,
                &[atropine(1)],
                HitOptions {
                    attribute,
                    target_effects: vec![
                        crate::live::npc_windows::tests::effect(420676006, 1),
                        crate::live::npc_windows::tests::effect(32240, 1),
                    ],
                    ..Default::default()
                },
            );
            let gain = hit.stat_damage_metrics.unwrap().atropine_damage_bonus;
            assert!((gain.damage_done_by_stat - 132_000).abs() <= 1);
            let HitRdpsOutcome::Computed(result) = hit.rdps else {
                panic!("invalid hit")
            };
            assert!(
                result
                    .entity_attributions
                    .iter()
                    .any(|entry| entry.source_entity_id == DARK_GRENADE_ENTITY_ID)
            );
            assert!(
                result
                    .entity_attributions
                    .iter()
                    .any(|entry| entry.source_entity_id == 2)
            );
            if attribute {
                let potion = result
                    .entity_attributions
                    .iter()
                    .find(|entry| entry.source_entity_id == POTION_ID)
                    .unwrap();
                assert_ne!(
                    potion.damage,
                    gain.damage_done_by_stat_plus_value - gain.damage_done_by_stat
                );
            }
        }
    }
}

#[cfg(test)]
mod identity_instance_tests {
    use super::*;
    use crate::live::entity_tracker::{InspectBaseStats, InspectSnapshot};
    use crate::live::id_tracker::IdTracker;
    use crate::live::npc_windows::tests::base_stats;
    use crate::live::party_tracker::PartyTracker;
    use crate::live::status_tracker::StatusTracker;
    use crate::live::test_data::initialize;
    use crate::models::EntityType;
    use std::cell::RefCell;
    use std::rc::Rc;

    const ARTIST_CLASS_ID: u32 = 602;
    const MOONFALL_BUFF_ID: u32 = 310501;
    const MOONFALL_SKILL_ID: u32 = 31050;

    fn stats_with_identity_specialization(owner_id: u64, bonus: f64) -> PlayerStats {
        let mut stats = base_stats();
        stats.owner_id = owner_id;
        stats
            .spec_bonus_identity_1
            .add_self(bonus, StatSource::Test);
        stats
    }

    /// An inspected Artist whose current build carries the given identity specialization bonus.
    fn artist(id: u64, current_specialization_bonus: f64) -> (Entity, EntityTracker) {
        initialize();
        let entity = Entity {
            id,
            character_id: id + 100,
            name: format!("Artist {id}"),
            entity_type: EntityType::Player,
            class_id: ARTIST_CLASS_ID,
            level: 70,
            inspect_snapshot: Some(InspectSnapshot::default()),
            inspect_base_stats: Some(InspectBaseStats {
                owner_id: id,
                class_id: ARTIST_CLASS_ID,
                stats: Arc::new(stats_with_identity_specialization(
                    id,
                    current_specialization_bonus,
                )),
            }),
            ..Default::default()
        };
        let ids = Rc::new(RefCell::new(IdTracker::new()));
        let party = Rc::new(RefCell::new(PartyTracker::new(ids.clone())));
        let statuses = Rc::new(RefCell::new(StatusTracker::new(party.clone())));
        let mut tracker = EntityTracker::new(statuses, ids, party);
        tracker.entities.insert(id, entity.clone());
        (entity, tracker)
    }

    fn moonfall_on_self(owner: &Entity) -> StatusEffectDetails {
        StatusEffectDetails {
            instance_id: 1,
            status_effect_id: MOONFALL_BUFF_ID,
            unique_group: MOONFALL_BUFF_ID,
            source_id: owner.id,
            target_id: owner.id,
            source_skill_id: Some(MOONFALL_SKILL_ID),
            skill_level: 1,
            stack_count: 1,
            owner_is_player: true,
            ..Default::default()
        }
    }

    #[test]
    fn self_owned_identity_buff_follows_its_retained_creation_snapshot() {
        let (owner, tracker) = artist(1, 0.1);
        // Cast on the spec build (+50%) before entering the zone; the owner now runs +10%.
        let mut pre_zone_moonfall = moonfall_on_self(&owner);
        pre_zone_moonfall.owner_player_stats_snapshot =
            Some(Arc::new(stats_with_identity_specialization(owner.id, 0.5)));
        pre_zone_moonfall.created_before_zone = true;
        let stats =
            evaluate_stats_with_tracked_buffs(&owner, &[pre_zone_moonfall], &tracker).unwrap();
        assert!((stats.skill_damage_sub_rate_2.value() - 0.15).abs() < 1e-9);

        // Without a creation snapshot the owner's current stats fill in.
        let stats =
            evaluate_stats_with_tracked_buffs(&owner, &[moonfall_on_self(&owner)], &tracker)
                .unwrap();
        assert!((stats.skill_damage_sub_rate_2.value() - 0.11).abs() < 1e-9);
    }

    #[test]
    fn bard_and_valkyrie_specialization_affects_party_copies_only() {
        initialize();
        let mut owner_stats = PlayerStats::default();
        owner_stats
            .spec_bonus_identity_1
            .add_self(0.5, StatSource::Test);
        owner_stats
            .spec_bonus_identity_2
            .add_self(0.5, StatSource::Test);
        for (class_id, skill_id, self_multiplier) in [
            (204, 21140, 1.0),
            (113, 48040, 1.0),
            (105, 36800, 1.5),
            (ARTIST_CLASS_ID, MOONFALL_SKILL_ID, 1.5),
        ] {
            assert_eq!(
                get_identity_buff_multiplier(&owner_stats, class_id, skill_id, true),
                self_multiplier,
                "class {class_id} self copy"
            );
            assert_eq!(
                get_identity_buff_multiplier(&owner_stats, class_id, skill_id, false),
                1.5,
                "class {class_id} party copy"
            );
        }
    }
}
#[cfg(test)]
mod next_skill_tests {
    use super::*;
    #[test]
    fn next_skill_marker_is_not_applied_as_an_ordinary_buff() {
        crate::live::test_data::initialize();
        let marker = crate::models::SkillBuffData {
            id: crate::live::test_data::NEXT_MARKER_ID as i32,
            per_level_data: HashMap::from([(
                "1".to_string(),
                PerLevelData {
                    passive_options: vec![crate::models::PassiveOption {
                        option_type: "stat".to_string(),
                        key_stat: "skill_damage_rate".to_string(),
                        value: 9000,
                        ..Default::default()
                    }],
                    ..Default::default()
                },
            )]),
            ..Default::default()
        };
        assert!(get_level_data_resolved(&marker, 1, None, 1).is_none());
    }
}
