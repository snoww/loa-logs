use crate::data::{
    EXTERNAL_ABILITY_DATA, EXTERNAL_ARK_GRID_DATA, EXTERNAL_ARK_GRID_GEM_LEVELS_BY_OPTION_ID,
    EXTERNAL_ARK_PASSIVE_DATA, EXTERNAL_ARK_PASSIVE_KARMA_DATA, EXTERNAL_CARD_BOOK_DATA,
    EXTERNAL_ITEM_AMPLIFICATION_BASE_DATA, EXTERNAL_ITEM_DATA,
    EXTERNAL_ITEM_GRADE_STATIC_OPTION_DATA, EXTERNAL_ITEM_LEVEL_OPTION_DATA, STAT_TYPE_MAP,
};
use crate::live::addon_type::AddonType;
use crate::live::stat_type::StatType;
use crate::models::ExternalResourceAddon;

use hashbrown::HashMap;
use meter_defs::defs::{
    ArkPassiveItemOption, BraceletItemOption, GemItemOption, ItemData, MinMaxItemOption,
    PKTPCInspectResult,
};

const FLASH_ORB_UNIQUE_GROUP_ID: u32 = 523501;
const WIND_ORB_UNIQUE_GROUP_ID: u32 = 523201;
const STRENGTH_ORB_UNIQUE_GROUP_ID: u32 = 523401;
const DEFENSE_ORB_UNIQUE_GROUP_ID: u32 = 523301;
const SIDEREAL_WEAPON_HONE_MIN: u16 = 100;

#[derive(Debug, Clone, Copy)]
struct ParsedItemAddon {
    addon_type: u8,
    stat_type: u32,
    original_stat: u32,
    value: i64,
}

#[derive(Debug, Default, Clone)]
pub struct DerivedAbilityFeature {
    pub ability_id: u32,
    pub feature_type: String,
    pub level: u32,
    pub values: Vec<i64>,
}

#[derive(Debug, Default, Clone)]
pub struct InspectDerivedStats {
    pub stat_pairs: HashMap<u8, i64>,
    pub ally_attack_power_power: f64,
    pub ally_identity_damage_power: f64,
    pub ally_brand_power: f64,
    pub damage_conversion_type: Option<u8>,
    pub skill_attack_power_multiplier_by_skill: HashMap<u32, f64>,
    pub skill_status_effect_multiplier_by_skill: HashMap<u32, f64>,
    pub skill_group_status_effect_multiplier_by_group: HashMap<u32, f64>,
    pub ability_features: Vec<DerivedAbilityFeature>,
    pub buff_id_ownership: Vec<u32>,
    pub buff_unique_group_ownership: Vec<u32>,
    pub deferred_addons: Vec<ExternalResourceAddon>,
    pub item_build_debug: Vec<InspectItemBuildDebug>,
}

#[derive(Debug, Default, Clone)]
pub struct InspectItemBuildDebug {
    pub item_id: u32,
    pub item_name: String,
    pub data_type: u8,
    pub category: u32,
    pub raw_hone_level: u16,
    pub advanced_honing_level: u8,
    pub is_sidereal_weapon: bool,
    pub item_definition_found: bool,
    pub base_balance_level: u32,
    pub hone_adjusted: u32,
    pub advanced_balance_level_delta: u32,
    pub balance_level: u32,
    pub bonus_mult: f64,
    pub level_option_id: u32,
    pub static_option_ids: Vec<u32>,
    pub applied_option_found: bool,
    pub applied_option_kind: Option<String>,
    pub applied_option_id: Option<u32>,
    pub applied_weapon_power: i64,
    pub applied_strength: i64,
    pub applied_dexterity: i64,
    pub applied_intelligence: i64,
    pub applied_vitality: i64,
    pub applied_physical_defense: i64,
    pub applied_magic_defense: i64,
    pub ark_passive_line_count: usize,
    pub bracer_line_count: usize,
    pub quality_line_count: usize,
    pub gem_line_count: usize,
    pub issues: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default)]
struct ResolvedItemBalanceLevel {
    base_balance_level: u32,
    hone_adjusted: u32,
    advanced_balance_level_delta: u32,
    balance_level: u32,
    bonus_mult: f64,
}

pub fn derive_inspect_stats(result: &PKTPCInspectResult) -> InspectDerivedStats {
    let raw_stat_pairs = result
        .stat_pairs
        .iter()
        .map(|stat| (stat.stat_type, stat.value))
        .collect::<HashMap<_, _>>();
    let mut derived = InspectDerivedStats::default();

    for item in &result.equipped_items {
        apply_item(item, &raw_stat_pairs, &mut derived);
    }
    for item in &result.equipped_gems {
        apply_item(item, &raw_stat_pairs, &mut derived);
    }

    apply_ark_passives(result, &raw_stat_pairs, &mut derived);
    apply_ark_passive_karma(result, &raw_stat_pairs, &mut derived);
    apply_cards(result, &raw_stat_pairs, &mut derived);
    apply_ark_grid(result, &raw_stat_pairs, &mut derived);
    apply_engravings(result, &mut derived);

    derived
}

fn apply_engravings(result: &PKTPCInspectResult, derived: &mut InspectDerivedStats) {
    for engraving in &result.engraving_datas {
        let Some(ability) = EXTERNAL_ABILITY_DATA.get(&engraving.id) else {
            continue;
        };
        let level = u32::from(engraving.level);
        let Some(level_data) = ability.levels.get(&level) else {
            continue;
        };
        match normalize_feature_type(&ability.feature_type) {
            "matt_critical" => {
                if let Some(value) = level_data.values.get(2) {
                    add_flat_stat("critical_dam_rate", *value, &HashMap::new(), derived);
                }
            }
            "dagger_critical" => {
                for (name, value) in super::player_stats::precise_dagger_stats(&level_data.values) {
                    add_flat_stat(name, value, &HashMap::new(), derived);
                }
            }
            "spirit_absorption" => {
                if let Some(value) = level_data.values.first() {
                    add_flat_stat("move_speed_rate", *value, &HashMap::new(), derived);
                    add_flat_stat("attack_speed_rate", *value, &HashMap::new(), derived);
                }
            }
            "gravity_glove" => {
                if let Some(value) = level_data.values.first() {
                    add_flat_stat("attack_speed_rate", -*value, &HashMap::new(), derived);
                }
            }
            "troop_leader" | "broken_bone" => {
                add_ability_feature(
                    engraving.id,
                    &ability.feature_type,
                    level,
                    &level_data.values,
                    derived,
                );
            }
            "ether_boy" => {
                push_unique_u32(
                    &mut derived.buff_unique_group_ownership,
                    FLASH_ORB_UNIQUE_GROUP_ID,
                );
                push_unique_u32(
                    &mut derived.buff_unique_group_ownership,
                    WIND_ORB_UNIQUE_GROUP_ID,
                );
                push_unique_u32(
                    &mut derived.buff_unique_group_ownership,
                    STRENGTH_ORB_UNIQUE_GROUP_ID,
                );
                push_unique_u32(
                    &mut derived.buff_unique_group_ownership,
                    DEFENSE_ORB_UNIQUE_GROUP_ID,
                );
            }
            _ => {}
        }
    }
}

fn apply_item(
    item: &ItemData,
    raw_stat_pairs: &HashMap<u8, i64>,
    derived: &mut InspectDerivedStats,
) {
    let Some(item_id) = item.item_id else {
        return;
    };
    let Some(item_data) = item.item_data_typed.as_ref() else {
        return;
    };

    let mut item_debug = InspectItemBuildDebug {
        item_id,
        data_type: item_data.b_0,
        raw_hone_level: item.hone_level.unwrap_or_default(),
        level_option_id: 0,
        ..Default::default()
    };

    let Some(item_definition) = EXTERNAL_ITEM_DATA.get(&item_id) else {
        item_debug
            .issues
            .push("missing_item_definition".to_string());
        derived.item_build_debug.push(item_debug);
        return;
    };

    item_debug.item_definition_found = true;
    item_debug.item_name = item_definition.name.clone();
    item_debug.category = item_definition.category;
    let hone_level = item.hone_level.unwrap_or_default();
    let advanced_honing_level = item_data
        .equippable_item_data
        .as_ref()
        .and_then(|equippable| {
            equippable
                .sub_p_k_t_item_add_result_4_5_15
                .as_ref()
                .map(|advanced| advanced.b_0.max(advanced.b_1))
        })
        .unwrap_or_default();
    let amplification = if item_definition.item_amplification_base_id == 0 {
        None
    } else {
        EXTERNAL_ITEM_AMPLIFICATION_BASE_DATA
            .get(&item_definition.item_amplification_base_id)
            .and_then(|base| base.levels.get(&u32::from(advanced_honing_level)))
    };
    let resolved_balance_level = resolve_item_balance_level(
        item_definition,
        hone_level,
        advanced_honing_level,
        amplification,
    );
    item_debug.raw_hone_level = hone_level;
    item_debug.advanced_honing_level = advanced_honing_level;
    item_debug.is_sidereal_weapon = item_definition.grade.eq_ignore_ascii_case("esther");
    item_debug.base_balance_level = resolved_balance_level.base_balance_level;
    item_debug.hone_adjusted = resolved_balance_level.hone_adjusted;
    item_debug.advanced_balance_level_delta = resolved_balance_level.advanced_balance_level_delta;
    item_debug.balance_level = resolved_balance_level.balance_level;
    item_debug.level_option_id = item_definition.level_option_id;
    item_debug.static_option_ids = item_definition.static_option_ids.clone();
    let should_parse_extended_item_data =
        item_definition.tier > 3 || item_definition.grade.eq_ignore_ascii_case("esther");

    if should_parse_extended_item_data {
        if let Some(equippable) = item_data.equippable_item_data.as_ref() {
            let ark_passive_data = &equippable.ark_passive_data;
            if ark_passive_data.b_0 == 1 {
                item_debug.ark_passive_line_count = ark_passive_data
                    .ark_passive_item_options
                    .as_deref()
                    .map_or(0, |entries| entries.len());
                for option in ark_passive_data
                    .ark_passive_item_options
                    .as_deref()
                    .unwrap_or_default()
                {
                    apply_ark_passive_addon(option, raw_stat_pairs, derived);
                }
            }

            let bracer_data = &equippable.bracer_data;
            if bracer_data.b_0 != 0
                && let Some(bracer) = bracer_data.bracer_stats.as_ref()
            {
                item_debug.bracer_line_count =
                    bracer.bracelet_item_options.len() + bracer.bracelet_item_options0.len();
                for option in &bracer.bracelet_item_options {
                    apply_bracer_addon(option, raw_stat_pairs, derived);
                }
                for option in &bracer.bracelet_item_options0 {
                    apply_bracer_addon(option, raw_stat_pairs, derived);
                }
            }

            for quality_line in &equippable.quality_lines {
                item_debug.quality_line_count += 1;
                apply_quality_addon(quality_line, raw_stat_pairs, derived);
            }
        }

        if item_data.b_0 == 7 {
            let gem_options = item_data.gem_options.as_deref().expect("missing gem stats");
            assert!(!gem_options.is_empty(), "missing gem stats");
            item_debug.gem_line_count = gem_options.len();
            for option in gem_options {
                apply_gem_addon(option, raw_stat_pairs, derived);
            }
        }
    } else if item_data.equippable_item_data.is_some() || item_data.b_0 == 7 {
        item_debug
            .issues
            .push("skipped_extended_item_parse".to_string());
    }

    let bonus_mult = resolved_balance_level.bonus_mult;
    item_debug.bonus_mult = bonus_mult;

    if item_definition.level_option_id != 0
        && apply_item_level_option(
            item_definition.level_option_id,
            resolved_balance_level.balance_level,
            bonus_mult,
            raw_stat_pairs,
            derived,
        )
    {
        if let Some(level_data) = get_item_level_option(
            item_definition.level_option_id,
            resolved_balance_level.balance_level,
        ) {
            fill_item_option_debug(
                &mut item_debug,
                "level_option",
                item_definition.level_option_id,
                level_data,
                bonus_mult,
            );
        } else {
            item_debug.applied_option_kind = Some("level_option".to_string());
            item_debug.applied_option_id = Some(item_definition.level_option_id);
            item_debug
                .issues
                .push("level_option_missing_balance_level".to_string());
        }
        derived.item_build_debug.push(item_debug);
        return;
    }

    for option_id in &item_definition.static_option_ids {
        if apply_item_level_option(
            *option_id,
            resolved_balance_level.balance_level,
            bonus_mult,
            raw_stat_pairs,
            derived,
        ) {
            if let Some(level_data) =
                get_item_level_option(*option_id, resolved_balance_level.balance_level)
            {
                fill_item_option_debug(
                    &mut item_debug,
                    "static_level_option",
                    *option_id,
                    level_data,
                    bonus_mult,
                );
            } else {
                item_debug.applied_option_kind = Some("static_level_option".to_string());
                item_debug.applied_option_id = Some(*option_id);
                item_debug.issues.push(format!(
                    "static_level_option_missing_balance_level:{option_id}"
                ));
            }
            continue;
        }

        if let Some(option_data) = EXTERNAL_ITEM_GRADE_STATIC_OPTION_DATA.get(option_id) {
            apply_item_option_level(option_data, bonus_mult, raw_stat_pairs, derived);
            for addon in &option_data.addons {
                apply_external_addon(addon, raw_stat_pairs, derived);
            }
            fill_item_option_debug(
                &mut item_debug,
                "static_option",
                *option_id,
                option_data,
                bonus_mult,
            );
        }
    }

    if (item_definition.level_option_id != 0 || !item_definition.static_option_ids.is_empty())
        && !item_debug.applied_option_found
    {
        item_debug.issues.push("no_matching_option_row".to_string());
    }

    derived.item_build_debug.push(item_debug);
}

/// Every Ark Passive node the inspected player learned, across all tree sections.
fn learned_ark_passive_node_ids(result: &PKTPCInspectResult) -> std::collections::HashSet<u32> {
    result
        .ark_passive_tree_data_inspect
        .ark_passive_node_datas
        .iter()
        .flatten()
        .map(|node| node.ark_passive_id)
        .collect()
}

fn apply_ark_passives(
    result: &PKTPCInspectResult,
    raw_stat_pairs: &HashMap<u8, i64>,
    derived: &mut InspectDerivedStats,
) {
    let learned_node_ids = learned_ark_passive_node_ids(result);
    let mut goddess_blessing_level = 0u32;
    let mut goddess_blessing_values: Option<Vec<i64>> = None;
    for section in &result.ark_passive_tree_data_inspect.ark_passive_node_datas {
        for node in section {
            let Some(passive) = EXTERNAL_ARK_PASSIVE_DATA.get(&node.ark_passive_id) else {
                continue;
            };
            let level = node.points.unwrap_or(1);
            if let Some(level_data) = passive.levels.get(&level) {
                for addon in &level_data.addons {
                    // Alternative option rows of one node are gated on other learned nodes.
                    if !addon.is_admitted_by_node_gates(&learned_node_ids) {
                        continue;
                    }
                    if addon.addon_type == "ability_feature"
                        && let Some(ability) = EXTERNAL_ABILITY_DATA.get(&addon.key_index)
                        && let Some(ability_level) = ability.levels.get(&(addon.key_value as u32))
                    {
                        add_ability_feature(
                            addon.key_index,
                            &ability.feature_type,
                            addon.key_value as u32,
                            &ability_level.values,
                            derived,
                        );
                        if ability
                            .feature_type
                            .eq_ignore_ascii_case("goddess_blessing")
                            && (addon.key_value as u32) > goddess_blessing_level
                        {
                            goddess_blessing_level = addon.key_value as u32;
                            goddess_blessing_values = Some(ability_level.values.clone());
                        }
                    }
                    apply_external_addon(addon, raw_stat_pairs, derived);
                }
            }
        }
    }
    if let Some(values) = goddess_blessing_values {
        for buff_id in values.into_iter().take(2).filter(|value| *value > 0) {
            push_unique_u32(&mut derived.buff_id_ownership, buff_id as u32);
        }
    }
}

fn apply_ark_passive_karma(
    result: &PKTPCInspectResult,
    raw_stat_pairs: &HashMap<u8, i64>,
    derived: &mut InspectDerivedStats,
) {
    for stigma in &result.stigma_layout_datas {
        let Some(karma) = EXTERNAL_ARK_PASSIVE_KARMA_DATA.get(&stigma.stigma_id) else {
            continue;
        };
        if let Some(rank) = karma.ranks.get(&stigma.stigma_rank) {
            for addon in &rank.addons {
                apply_external_addon(addon, raw_stat_pairs, derived);
            }
        }
        if let Some(level) = karma.levels.get(&stigma.stigma_level) {
            for addon in &level.addons {
                apply_external_addon(addon, raw_stat_pairs, derived);
            }
        }
    }
}

fn apply_cards(
    result: &PKTPCInspectResult,
    raw_stat_pairs: &HashMap<u8, i64>,
    derived: &mut InspectDerivedStats,
) {
    for card_set in EXTERNAL_CARD_BOOK_DATA.values() {
        let mut card_count = 0u32;
        let mut awakening_sum = 0u32;

        for set_card in &card_set.card_ids {
            for card in &result.card_datas {
                if card.id == *set_card {
                    card_count += 1;
                    awakening_sum += card.awakening_level;
                }
            }
        }

        for level in &card_set.levels {
            if awakening_sum >= level.required_awakening_level_sum
                && card_count >= level.required_card_count
            {
                for addon in &level.addons {
                    apply_external_addon(addon, raw_stat_pairs, derived);
                }
                if let Some(damage_attr) = damage_attr_from_name(&level.damage_attr) {
                    derived.damage_conversion_type = Some(damage_attr);
                }
            }
        }
    }
}

fn apply_ark_grid(
    result: &PKTPCInspectResult,
    raw_stat_pairs: &HashMap<u8, i64>,
    derived: &mut InspectDerivedStats,
) {
    if result.ark_grid_cores.num == 0 {
        return;
    }
    apply_ark_grid_with_data(
        result,
        raw_stat_pairs,
        derived,
        &EXTERNAL_ARK_GRID_DATA,
        &EXTERNAL_ARK_GRID_GEM_LEVELS_BY_OPTION_ID,
    );
}

fn apply_ark_grid_with_data(
    result: &PKTPCInspectResult,
    raw_stat_pairs: &HashMap<u8, i64>,
    derived: &mut InspectDerivedStats,
    ark_grid: &crate::models::ExternalArkGridData,
    gem_levels: &HashMap<u32, Vec<crate::models::ExternalArkGridGemLevel>>,
) {
    let mut pending_ability_points: HashMap<u32, i64> = HashMap::new();
    let learned_node_ids = learned_ark_passive_node_ids(result);
    let entry_count = usize::min(
        usize::from(result.ark_grid_cores.num),
        usize::min(
            result.ark_grid_cores.core_entries.len(),
            result.ark_grid_cores.core_ids.len(),
        ),
    );

    for index in 0..entry_count {
        let core_id = result.ark_grid_cores.core_ids[index];
        let Some(core) = ark_grid.cores.get(&core_id) else {
            continue;
        };
        let gem_entries = &result.ark_grid_cores.core_entries[index];
        if gem_entries.is_empty() {
            continue;
        }
        let aggregate_rank = gem_entries
            .iter()
            .filter(|entry| entry.enabled != 0)
            .map(|entry| entry.order_rank)
            .sum::<u32>();

        for option_slot in &core.options {
            // An option activates once the gem points reach its requirement (ReqOptionPoint).
            // A core holds four gems of order rank 1-5, so the 20-point option is reachable
            // only as an exact match; requiring more would make it dead.
            if aggregate_rank < option_slot.required_points {
                continue;
            }
            let Some(core_option) = ark_grid.core_options.get(&option_slot.option_id) else {
                continue;
            };
            // EFTable_ArkGridCoreOption.IncludeEffectNodeId: the option applies only while
            // that Ark Passive node is learned.
            if core_option.include_effect_node_id != 0
                && !learned_node_ids.contains(&core_option.include_effect_node_id)
            {
                continue;
            }
            for addon in &core_option.addons {
                if addon.addon_type == "ability_point" {
                    *pending_ability_points.entry(addon.key_index).or_default() += addon.key_value;
                } else {
                    apply_external_addon(addon, raw_stat_pairs, derived);
                }
            }
        }

        for gem_entry in gem_entries.iter().filter(|entry| entry.enabled != 0) {
            for gem_value in &gem_entry.values {
                if gem_value.rank == 0 {
                    continue;
                }
                let Some(levels) = gem_levels.get(&gem_value.option_id) else {
                    continue;
                };
                if let Some(level) = levels.iter().find(|level| level.level == gem_value.rank) {
                    let addon = ExternalResourceAddon {
                        addon_type: level.addon_type.clone(),
                        stat_type: level.stat_type.clone(),
                        key_index: level.addon_index,
                        key_value: if level.addon_value_override != 0 {
                            level.addon_value_override
                        } else {
                            level.addon_value
                        },
                        include_effect_node_id: 0,
                        exclude_effect_node_id: 0,
                    };
                    apply_external_addon(&addon, raw_stat_pairs, derived);
                }
            }
        }
    }

    for (ability_id, total_points) in pending_ability_points {
        apply_external_addon(
            &ExternalResourceAddon {
                addon_type: "ability_point_passive".to_string(),
                key_index: ability_id,
                key_value: total_points,
                ..Default::default()
            },
            raw_stat_pairs,
            derived,
        );
    }
}

fn apply_external_addon(
    addon: &ExternalResourceAddon,
    raw_stat_pairs: &HashMap<u8, i64>,
    derived: &mut InspectDerivedStats,
) {
    match addon.addon_type.as_str() {
        "stat" => apply_named_stat(
            addon.stat_type.as_str(),
            addon.key_value,
            raw_stat_pairs,
            derived,
        ),
        "ability_point" | "ability_point_passive" => {
            if let Some((_, level)) = addon.resolve_ability_point(&EXTERNAL_ABILITY_DATA) {
                for nested in &level.addons {
                    apply_external_addon(nested, raw_stat_pairs, derived);
                }
            }
        }
        "attack_power_amplify_multiplier" => {
            derived.ally_attack_power_power += addon.key_value as f64 / 10000.0;
        }
        "skill_group_status_effect_stat_multiplier" => {
            *derived
                .skill_group_status_effect_multiplier_by_group
                .entry(addon.key_index)
                .or_default() += addon.key_value as f64 / 10000.0;
        }
        "skill_attack_power_amplify_multiplier" => {
            *derived
                .skill_attack_power_multiplier_by_skill
                .entry(addon.key_index)
                .or_default() += addon.key_value as f64 / 10000.0;
        }
        "skill_status_effect_stat_multiplier" => {
            *derived
                .skill_status_effect_multiplier_by_skill
                .entry(addon.key_index)
                .or_default() += addon.key_value as f64 / 10000.0;
        }
        "ability_feature" => {
            if let Some(ability) = EXTERNAL_ABILITY_DATA.get(&addon.key_index)
                && let Some(level) = ability.levels.get(&(addon.key_value as u32))
            {
                add_ability_feature(
                    addon.key_index,
                    &ability.feature_type,
                    addon.key_value as u32,
                    &level.values,
                    derived,
                );
            } else {
                derived.deferred_addons.push(addon.clone());
            }
        }
        "ark_passive_point"
        | "party_without_self_heal"
        | "party_without_self_shield"
        | "skill_group_cooldown_reduction"
        | "identity_gauge"
        | "mana_reduction" => {}
        _ => derived.deferred_addons.push(addon.clone()),
    }
}

fn add_ability_feature(
    ability_id: u32,
    feature_type: &str,
    level: u32,
    values: &[i64],
    derived: &mut InspectDerivedStats,
) {
    if let Some(existing) = derived
        .ability_features
        .iter_mut()
        .find(|feature| feature.ability_id == ability_id)
    {
        if level > existing.level {
            existing.feature_type = feature_type.to_string();
            existing.level = level;
            existing.values = values.to_vec();
        }
        return;
    }
    derived.ability_features.push(DerivedAbilityFeature {
        ability_id,
        feature_type: feature_type.to_string(),
        level,
        values: values.to_vec(),
    });
}

fn normalize_feature_type(feature_type: &str) -> &str {
    feature_type.strip_prefix("ap_").unwrap_or(feature_type)
}

fn push_unique_u32(values: &mut Vec<u32>, value: u32) {
    if value != 0 && !values.contains(&value) {
        values.push(value);
    }
}

fn apply_numeric_addon(
    addon_type: u8,
    stat_or_key: u32,
    value: i64,
    raw_stat_pairs: &HashMap<u8, i64>,
    derived: &mut InspectDerivedStats,
) {
    match AddonType::from_raw(addon_type) {
        Some(AddonType::STAT) => {
            let _ = raw_stat_pairs;
            if let Ok(stat_id) = u8::try_from(stat_or_key) {
                *derived.stat_pairs.entry(stat_id).or_default() += value;
            }
        }
        Some(AddonType::ABILITY_POINT | AddonType::ABILITY_POINT_PASSIVE) => {
            apply_external_addon(
                &ExternalResourceAddon {
                    addon_type: if addon_type == AddonType::ABILITY_POINT as u8 {
                        "ability_point"
                    } else {
                        "ability_point_passive"
                    }
                    .to_string(),
                    key_index: stat_or_key,
                    key_value: value,
                    ..Default::default()
                },
                raw_stat_pairs,
                derived,
            );
        }
        Some(
            addon_type @ (AddonType::COMBAT_EFFECT
            | AddonType::CLASS_OPTION
            | AddonType::ABILITY_FEATURE
            | AddonType::SKILL_FEATURE),
        ) => {
            let addon_name = match addon_type {
                AddonType::COMBAT_EFFECT => "combat_effect",
                AddonType::CLASS_OPTION => "class_option",
                AddonType::ABILITY_FEATURE => "ability_feature",
                AddonType::SKILL_FEATURE => "skill_feature",
                _ => unreachable!(),
            };
            apply_external_addon(
                &ExternalResourceAddon {
                    addon_type: addon_name.to_string(),
                    key_index: stat_or_key,
                    key_value: value,
                    ..Default::default()
                },
                raw_stat_pairs,
                derived,
            );
        }
        Some(AddonType::ATTACK_POWER_AMPLIFY_MULTIPLIER) => {
            derived.ally_attack_power_power += value as f64 / 10000.0;
        }
        Some(AddonType::ARK_PASSIVE_POINT) => {}
        Some(AddonType::SKILL_STATUS_EFFECT_STAT_MULTIPLIER) => {
            *derived
                .skill_status_effect_multiplier_by_skill
                .entry(stat_or_key)
                .or_default() += value as f64 / 10000.0;
        }
        Some(AddonType::SKILL_GROUP_STATUS_EFFECT_STAT_MULTIPLIER) => {
            *derived
                .skill_group_status_effect_multiplier_by_group
                .entry(stat_or_key)
                .or_default() += value as f64 / 10000.0;
        }
        Some(AddonType::SKILL_ATTACK_POWER_AMPLIFY_MULTIPLIER) => {
            *derived
                .skill_attack_power_multiplier_by_skill
                .entry(stat_or_key)
                .or_default() += value as f64 / 10000.0;
        }
        _ => {}
    }
}

fn apply_parsed_item_addon(
    addon: ParsedItemAddon,
    raw_stat_pairs: &HashMap<u8, i64>,
    derived: &mut InspectDerivedStats,
) {
    match AddonType::from_raw(addon.addon_type) {
        Some(AddonType::STAT) => {
            let _ = raw_stat_pairs;
            let stat_id = u8::try_from(addon.stat_type)
                .unwrap_or_else(|_| panic!("invalid item stat id: {}", addon.stat_type));
            assert!(
                StatType::from_raw(u32::from(stat_id)).is_some(),
                "undefined item stat id: {}",
                addon.stat_type
            );
            *derived.stat_pairs.entry(stat_id).or_default() += addon.value;
        }
        Some(AddonType::ABILITY_POINT) => derived.deferred_addons.push(ExternalResourceAddon {
            addon_type: "ability_point".to_string(),
            stat_type: addon.stat_type.to_string(),
            key_index: addon.original_stat,
            key_value: addon.value,
            ..Default::default()
        }),
        Some(AddonType::COMBAT_EFFECT) => derived.deferred_addons.push(ExternalResourceAddon {
            addon_type: "combat_effect".to_string(),
            stat_type: addon.stat_type.to_string(),
            key_index: addon.original_stat,
            key_value: addon.value,
            ..Default::default()
        }),
        Some(AddonType::CLASS_OPTION) => derived.deferred_addons.push(ExternalResourceAddon {
            addon_type: "class_option".to_string(),
            stat_type: addon.stat_type.to_string(),
            key_index: addon.original_stat,
            key_value: addon.value,
            ..Default::default()
        }),
        Some(AddonType::ATTACK_POWER_AMPLIFY_MULTIPLIER) => {
            derived.ally_attack_power_power += addon.value as f64 / 10000.0;
        }
        Some(AddonType::ARK_PASSIVE_POINT) => {}
        Some(AddonType::SKILL_STATUS_EFFECT_STAT_MULTIPLIER) => {
            *derived
                .skill_status_effect_multiplier_by_skill
                .entry(addon.original_stat)
                .or_default() += addon.value as f64 / 10000.0;
        }
        Some(AddonType::SKILL_GROUP_STATUS_EFFECT_STAT_MULTIPLIER) => {
            *derived
                .skill_group_status_effect_multiplier_by_group
                .entry(addon.original_stat)
                .or_default() += addon.value as f64 / 10000.0;
        }
        Some(AddonType::SKILL_ATTACK_POWER_AMPLIFY_MULTIPLIER) => {
            *derived
                .skill_attack_power_multiplier_by_skill
                .entry(addon.original_stat)
                .or_default() += addon.value as f64 / 10000.0;
        }
        Some(AddonType::PARTY_WITHOUT_SELF_HEAL | AddonType::PARTY_WITHOUT_SELF_SHIELD) => {}
        _ => panic!(
            "unhandled parsed item addon type: {} / stat {} / original {} / value {}",
            addon.addon_type, addon.stat_type, addon.original_stat, addon.value
        ),
    }
}

fn apply_ark_passive_addon(
    option: &ArkPassiveItemOption,
    raw_stat_pairs: &HashMap<u8, i64>,
    derived: &mut InspectDerivedStats,
) {
    let addon = parse_ark_passive_addon(option);
    apply_parsed_item_addon(addon, raw_stat_pairs, derived);
}

fn apply_bracer_addon(
    option: &BraceletItemOption,
    raw_stat_pairs: &HashMap<u8, i64>,
    derived: &mut InspectDerivedStats,
) {
    let addon = parse_bracer_addon(option);
    apply_parsed_item_addon(addon, raw_stat_pairs, derived);
}

fn apply_quality_addon(
    option: &MinMaxItemOption,
    raw_stat_pairs: &HashMap<u8, i64>,
    derived: &mut InspectDerivedStats,
) {
    let addon = parse_quality_addon(option);
    apply_parsed_item_addon(addon, raw_stat_pairs, derived);
}

fn parse_ark_passive_addon(option: &ArkPassiveItemOption) -> ParsedItemAddon {
    let addon_type = option.addon_type;
    let original_stat = option.key;
    let mut value = option.value as i32 as i64;
    let mut stat_type = original_stat;

    match AddonType::from_raw(addon_type) {
        Some(AddonType::STAT) => {}
        Some(AddonType::ARK_PASSIVE_POINT) => {}
        Some(AddonType::COMBAT_EFFECT) => {
            value = match original_stat {
                x if x == StatType::OUTGOING_DAMAGE_0 as u32 => 55,
                x if x == StatType::OUTGOING_DAMAGE_1 as u32 => 120,
                x if x == StatType::OUTGOING_DAMAGE_2 as u32 => 200,
                _ => panic!("unhandled ark passive combat effect stat: {original_stat} [{value}]"),
            };
            stat_type = StatType::OUTGOING_DAMAGE as u32;
        }
        Some(AddonType::CLASS_OPTION) => {
            value = match original_stat {
                x if x == StatType::SUPPORT_GAUGE_0 as u32 => 160,
                x if x == StatType::SUPPORT_GAUGE_1 as u32 => 360,
                x if x == StatType::SUPPORT_GAUGE_2 as u32 => 600,
                _ => panic!("unhandled ark passive class option stat: {original_stat} [{value}]"),
            };
            stat_type = StatType::SUPPORT_GAUGE as u32;
        }
        Some(AddonType::SKILL_GROUP_STATUS_EFFECT_STAT_MULTIPLIER) => {}
        Some(AddonType::ATTACK_POWER_AMPLIFY_MULTIPLIER) => {
            stat_type = StatType::ALLY_ATK_POWER_ENHANCEMENT_EFFECT as u32;
        }
        Some(AddonType::PARTY_WITHOUT_SELF_SHIELD) => {
            stat_type = StatType::SHIELD_FOR_PARTY_MEMBERS as u32;
        }
        Some(AddonType::PARTY_WITHOUT_SELF_HEAL) => {
            stat_type = StatType::RECOVERY_FOR_PARTY_MEMBERS as u32;
        }
        _ => panic!(
            "unhandled ark passive addon type: {addon_type} / stat {original_stat} / value {value}"
        ),
    }

    ParsedItemAddon {
        addon_type,
        stat_type,
        original_stat,
        value,
    }
}

fn parse_bracer_addon(option: &BraceletItemOption) -> ParsedItemAddon {
    let addon_type = option.addon_type;
    let original_stat = option.key;
    let value = option.value as i32 as i64;
    let mut stat_type = original_stat;

    match AddonType::from_raw(addon_type) {
        Some(AddonType::STAT) => {}
        Some(AddonType::ABILITY_POINT) => {}
        Some(AddonType::COMBAT_EFFECT) => {}
        Some(AddonType::SKILL_GROUP_STATUS_EFFECT_STAT_MULTIPLIER) => {}
        Some(AddonType::ATTACK_POWER_AMPLIFY_MULTIPLIER) => {
            stat_type = StatType::ALLY_ATK_POWER_ENHANCEMENT_EFFECT as u32;
        }
        _ => panic!(
            "unhandled bracer addon type: {addon_type} / stat {original_stat} / value {value}"
        ),
    }

    ParsedItemAddon {
        addon_type,
        stat_type,
        original_stat,
        value,
    }
}

fn parse_quality_addon(option: &MinMaxItemOption) -> ParsedItemAddon {
    let addon_type = option.addon_type;
    assert!(
        AddonType::from_raw(addon_type) == Some(AddonType::STAT),
        "unhandled quality addon type: {addon_type}"
    );

    ParsedItemAddon {
        addon_type,
        stat_type: option.key,
        original_stat: option.key,
        value: option.value as i32 as i64,
    }
}

fn resolve_item_balance_level(
    item_definition: &crate::models::ExternalItemData,
    hone_level: u16,
    advanced_honing_level: u8,
    amplification: Option<&crate::models::ExternalItemAmplificationLevel>,
) -> ResolvedItemBalanceLevel {
    let hone_adjusted = u32::from(hone_level.saturating_sub(SIDEREAL_WEAPON_HONE_MIN));
    let base_balance_level = if item_definition.grade.eq_ignore_ascii_case("esther")
        && hone_level >= SIDEREAL_WEAPON_HONE_MIN
    {
        get_sidereal_weapon_balance_level(hone_adjusted)
    } else {
        item_definition
            .balance_level
            .saturating_add(hone_adjusted.saturating_mul(5))
    };
    let mut resolved = ResolvedItemBalanceLevel {
        base_balance_level,
        hone_adjusted,
        advanced_balance_level_delta: 0,
        balance_level: base_balance_level,
        bonus_mult: 1.0,
    };

    if let Some(level) = amplification {
        if advanced_honing_level > 0 && level.stage_bonus_stat_rate > 0 {
            resolved.bonus_mult += level.stage_bonus_stat_rate as f64 / 10000.0;
        }
        resolved.advanced_balance_level_delta = level.balance_level.max(0) as u32;
        resolved.balance_level = resolved
            .balance_level
            .saturating_add(resolved.advanced_balance_level_delta);
    }

    resolved
}

fn get_sidereal_weapon_balance_level(hone_level: u32) -> u32 {
    match hone_level {
        0 => 1100,
        1 => 1200,
        2 => 1300,
        3 => 1400,
        4 => 1500,
        5 => 1600,
        6 => 1675,
        7 => 1695,
        8 => 1715,
        9 => 1745,
        10 => 1775,
        11 => 1800,
        12 => 1830,
        _ => panic!("unsupported sidereal weapon hone level: {hone_level}"),
    }
}

fn get_item_level_option(
    option_id: u32,
    balance_level: u32,
) -> Option<&'static crate::models::ExternalItemOptionLevel> {
    EXTERNAL_ITEM_LEVEL_OPTION_DATA
        .get(&option_id)
        .and_then(|level_option| level_option.levels.get(&balance_level))
}

fn fill_item_option_debug<T: ItemOptionLevelLike>(
    item_debug: &mut InspectItemBuildDebug,
    applied_option_kind: &str,
    applied_option_id: u32,
    option_data: &T,
    bonus_mult: f64,
) {
    item_debug.applied_option_found = true;
    item_debug.applied_option_kind = Some(applied_option_kind.to_string());
    item_debug.applied_option_id = Some(applied_option_id);
    item_debug.applied_weapon_power =
        scale_item_option_stat(option_data.weapon_power(), bonus_mult);
    item_debug.applied_strength = scale_item_option_stat(option_data.strength(), bonus_mult);
    item_debug.applied_dexterity = scale_item_option_stat(option_data.dexterity(), bonus_mult);
    item_debug.applied_intelligence =
        scale_item_option_stat(option_data.intelligence(), bonus_mult);
    item_debug.applied_vitality = scale_item_option_stat(option_data.vitality(), bonus_mult);
    item_debug.applied_physical_defense =
        scale_item_option_stat(option_data.physical_defense(), bonus_mult);
    item_debug.applied_magic_defense =
        scale_item_option_stat(option_data.magic_defense(), bonus_mult);
}

fn apply_item_level_option(
    option_id: u32,
    balance_level: u32,
    bonus_mult: f64,
    raw_stat_pairs: &HashMap<u8, i64>,
    derived: &mut InspectDerivedStats,
) -> bool {
    let Some(level_option) = EXTERNAL_ITEM_LEVEL_OPTION_DATA.get(&option_id) else {
        return false;
    };
    if let Some(level_stats) = level_option.levels.get(&balance_level) {
        apply_item_option_level(level_stats, bonus_mult, raw_stat_pairs, derived);
    }
    true
}

fn apply_gem_addon(
    option: &GemItemOption,
    raw_stat_pairs: &HashMap<u8, i64>,
    derived: &mut InspectDerivedStats,
) {
    apply_numeric_addon(
        option.addon_type,
        option.ability_id,
        option.value as i32 as i64,
        raw_stat_pairs,
        derived,
    );
}

fn apply_item_option_level<T: ItemOptionLevelLike>(
    level: &T,
    bonus_mult: f64,
    raw_stat_pairs: &HashMap<u8, i64>,
    derived: &mut InspectDerivedStats,
) {
    add_flat_stat(
        "weapon_dam",
        scale_item_option_stat(level.weapon_power(), bonus_mult),
        raw_stat_pairs,
        derived,
    );
    add_flat_stat(
        "int",
        scale_item_option_stat(level.intelligence(), bonus_mult),
        raw_stat_pairs,
        derived,
    );
    add_flat_stat(
        "str",
        scale_item_option_stat(level.strength(), bonus_mult),
        raw_stat_pairs,
        derived,
    );
    add_flat_stat(
        "agi",
        scale_item_option_stat(level.dexterity(), bonus_mult),
        raw_stat_pairs,
        derived,
    );
    add_flat_stat(
        "con",
        scale_item_option_stat(level.vitality(), bonus_mult),
        raw_stat_pairs,
        derived,
    );
    add_flat_stat(
        "def",
        scale_item_option_stat(level.physical_defense(), bonus_mult),
        raw_stat_pairs,
        derived,
    );
    add_flat_stat(
        "res",
        scale_item_option_stat(level.magic_defense(), bonus_mult),
        raw_stat_pairs,
        derived,
    );
}

fn scale_item_option_stat(value: i64, bonus_mult: f64) -> i64 {
    (value as f64 * bonus_mult) as i64
}

fn apply_named_stat(
    stat_name: &str,
    value: i64,
    raw_stat_pairs: &HashMap<u8, i64>,
    derived: &mut InspectDerivedStats,
) {
    match stat_name {
        "stigma_power_rate" => {
            derived.ally_brand_power += value as f64 / 10000.0;
        }
        "none" | "" => {}
        _ => add_flat_stat(stat_name, value, raw_stat_pairs, derived),
    }
}

fn add_flat_stat(
    stat_name: &str,
    value: i64,
    raw_stat_pairs: &HashMap<u8, i64>,
    derived: &mut InspectDerivedStats,
) {
    let _ = raw_stat_pairs;
    let Some(stat_id) = STAT_TYPE_MAP
        .get(stat_name)
        .copied()
        .and_then(|stat_id| u8::try_from(stat_id).ok())
    else {
        return;
    };
    *derived.stat_pairs.entry(stat_id).or_default() += value;
}

fn damage_attr_from_name(name: &str) -> Option<u8> {
    match name.to_ascii_lowercase().as_str() {
        "fire" => Some(1),
        "ice" => Some(2),
        "electricity" => Some(3),
        "wind" => Some(4),
        "earth" => Some(5),
        "dark" => Some(6),
        "holy" => Some(7),
        _ => None,
    }
}

trait ItemOptionLevelLike {
    fn weapon_power(&self) -> i64;
    fn physical_defense(&self) -> i64;
    fn magic_defense(&self) -> i64;
    fn strength(&self) -> i64;
    fn dexterity(&self) -> i64;
    fn intelligence(&self) -> i64;
    fn vitality(&self) -> i64;
}

impl ItemOptionLevelLike for crate::models::ExternalItemOptionLevel {
    fn weapon_power(&self) -> i64 {
        self.weapon_power
    }
    fn physical_defense(&self) -> i64 {
        self.physical_defense
    }
    fn magic_defense(&self) -> i64 {
        self.magic_defense
    }
    fn strength(&self) -> i64 {
        self.strength
    }
    fn dexterity(&self) -> i64 {
        self.dexterity
    }
    fn intelligence(&self) -> i64 {
        self.intelligence
    }
    fn vitality(&self) -> i64 {
        self.vitality
    }
}

impl ItemOptionLevelLike for crate::models::ExternalItemGradeStaticOptionData {
    fn weapon_power(&self) -> i64 {
        self.weapon_power
    }
    fn physical_defense(&self) -> i64 {
        self.physical_defense
    }
    fn magic_defense(&self) -> i64 {
        self.magic_defense
    }
    fn strength(&self) -> i64 {
        self.strength
    }
    fn dexterity(&self) -> i64 {
        self.dexterity
    }
    fn intelligence(&self) -> i64 {
        self.intelligence
    }
    fn vitality(&self) -> i64 {
        self.vitality
    }
}

#[cfg(test)]
mod code_port_tests {
    use super::*;
    use crate::live::entity_tracker::InspectSnapshot;
    use crate::live::player_stats::PlayerStats;
    use crate::live::test_data::{GEM_ITEM_ID, POINT_ABILITY_ID, POINT_ABILITY_SKILL_ID};
    use meter_defs::defs::{GemItemOption, ItemDataTyped};

    #[test]
    fn honing_uses_the_balance_delta_but_only_positive_stage_bonuses() {
        let item = crate::models::ExternalItemData {
            balance_level: 1600,
            ..Default::default()
        };
        for (stage, rate, expected) in [(0, 500, 1.0), (1, -500, 1.0), (1, 500, 1.05)] {
            let level = crate::models::ExternalItemAmplificationLevel {
                balance_level: 3,
                stage_bonus_stat_rate: rate,
            };
            let resolved = resolve_item_balance_level(&item, 102, stage, Some(&level));
            assert_eq!(resolved.balance_level, 1613);
            assert_eq!(resolved.bonus_mult, expected);
        }
    }

    #[test]
    fn base_damage_addend_quality_lines_survive_snapshot_refresh_without_double_counting() {
        crate::live::test_data::initialize();
        assert_eq!(
            crate::data::stat_type_name_from_id(114).as_deref(),
            Some("base_damage_addend")
        );
        let mut stats = PlayerStats::default();
        for addend in [237, 519, 0] {
            let mut derived = InspectDerivedStats::default();
            let raw = HashMap::from([(114, i64::from(addend))]);
            apply_quality_addon(
                &MinMaxItemOption {
                    addon_type: AddonType::STAT as u8,
                    key: 114,
                    value: addend,
                    minimum_value: 0,
                    maximum_value: 1000,
                    ..Default::default()
                },
                &raw,
                &mut derived,
            );
            assert_eq!(derived.stat_pairs[&114], i64::from(addend));
            let snapshot = InspectSnapshot {
                derived_stats: derived,
                stat_pairs: raw,
                ..Default::default()
            };
            for _ in 0..2 {
                stats.load_from_snapshot(&snapshot, 1, 204);
                let index = stats
                    .iterate_stat_datas()
                    .into_iter()
                    .find(|index| stats.get_stat_data_name(*index) == "base_damage_addend_")
                    .unwrap();
                assert_eq!(stats.get_stat_data_ref(index).value(), f64::from(addend));
            }
        }
        stats.load_from_snapshot(&InspectSnapshot::default(), 1, 204);
        let index = stats
            .iterate_stat_datas()
            .into_iter()
            .find(|index| stats.get_stat_data_name(*index) == "base_damage_addend_")
            .unwrap();
        assert_eq!(stats.get_stat_data_ref(index).value(), 0.0);
    }

    fn gem_item(options: Option<Vec<GemItemOption>>) -> ItemData {
        ItemData {
            item_id: Some(GEM_ITEM_ID),
            item_data_typed: Some(ItemDataTyped {
                b_0: 7,
                gem_options: options,
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn typed_gem_options_preserve_keys_signed_values_and_all_lines() {
        crate::live::test_data::initialize();
        let item = gem_item(Some(vec![
            GemItemOption {
                addon_type: AddonType::SKILL_STATUS_EFFECT_STAT_MULTIPLIER as u8,
                ability_id: 4_000_000_001,
                value: 125,
            },
            GemItemOption {
                addon_type: AddonType::SKILL_ATTACK_POWER_AMPLIFY_MULTIPLIER as u8,
                ability_id: 4_000_000_002,
                value: 5000,
            },
            GemItemOption {
                addon_type: AddonType::STAT as u8,
                ability_id: StatType::WEAPON_DAM as u32,
                value: (-75_i32) as u32,
            },
        ]));
        let mut derived = InspectDerivedStats::default();
        apply_item(&item, &HashMap::new(), &mut derived);

        assert_eq!(
            derived.skill_status_effect_multiplier_by_skill[&4_000_000_001],
            0.0125
        );
        assert_eq!(
            derived.skill_attack_power_multiplier_by_skill[&4_000_000_002],
            0.5
        );
        assert_eq!(derived.stat_pairs[&(StatType::WEAPON_DAM as u8)], -75);
        assert_eq!(derived.item_build_debug[0].gem_line_count, 3);
        assert!(derived.item_build_debug[0].issues.is_empty());

        let snapshot = InspectSnapshot {
            derived_stats: derived,
            ..Default::default()
        };
        let mut stats = PlayerStats::default();
        stats.load_from_snapshot(&snapshot, 17, 204);
        assert_eq!(
            stats.get_skill_status_effect_multiplier(4_000_000_001, &[]),
            0.0125
        );
        assert_eq!(stats.get_skill_attack_power_multiplier(4_000_000_002), 0.5);
    }

    #[test]
    fn port_regression_gem_runtime_addons_reach_the_shared_inspect_bridge() {
        crate::live::test_data::initialize();
        let mut derived = InspectDerivedStats::default();
        for addon_type in [
            AddonType::COMBAT_EFFECT,
            AddonType::CLASS_OPTION,
            AddonType::SKILL_FEATURE,
        ] {
            apply_gem_addon(
                &GemItemOption {
                    addon_type: addon_type as u8,
                    ability_id: 4_000_000_009,
                    value: 1,
                },
                &HashMap::new(),
                &mut derived,
            );
        }
        let addons: Vec<_> = derived
            .deferred_addons
            .iter()
            .map(|addon| (addon.addon_type.as_str(), addon.key_index, addon.key_value))
            .collect();
        assert_eq!(
            addons,
            vec![
                ("combat_effect", 4_000_000_009, 1),
                ("class_option", 4_000_000_009, 1),
                ("skill_feature", 4_000_000_009, 1),
            ]
        );
        apply_gem_addon(
            &GemItemOption {
                addon_type: AddonType::ABILITY_FEATURE as u8,
                ability_id: crate::live::test_data::NEXT_ABILITY_ID,
                value: 1,
            },
            &HashMap::new(),
            &mut derived,
        );
        assert_eq!(derived.ability_features.len(), 1);
        assert_eq!(
            derived.ability_features[0].ability_id,
            crate::live::test_data::NEXT_ABILITY_ID
        );
        let mut stats = PlayerStats::default();
        stats.load_from_snapshot(
            &InspectSnapshot {
                derived_stats: InspectDerivedStats {
                    ability_features: derived.ability_features,
                    ..Default::default()
                },
                ..Default::default()
            },
            17,
            204,
        );
        assert!(
            stats
                .active_ability_features
                .iter()
                .any(|feature| feature.ability_id == crate::live::test_data::NEXT_ABILITY_ID)
        );
    }

    #[test]
    fn typed_gem_ability_points_use_the_shared_level_resolution() {
        crate::live::test_data::initialize();
        for addon_type in [AddonType::ABILITY_POINT, AddonType::ABILITY_POINT_PASSIVE] {
            let mut derived = InspectDerivedStats::default();
            apply_gem_addon(
                &GemItemOption {
                    addon_type: addon_type as u8,
                    ability_id: POINT_ABILITY_ID,
                    value: 10,
                },
                &HashMap::new(),
                &mut derived,
            );
            assert_eq!(
                derived.skill_status_effect_multiplier_by_skill[&POINT_ABILITY_SKILL_ID], 0.025,
                "{addon_type:?}"
            );
        }
    }

    #[test]
    #[should_panic(expected = "missing gem stats")]
    fn gem_item_rejects_absent_options() {
        crate::live::test_data::initialize();
        apply_item(
            &gem_item(None),
            &HashMap::new(),
            &mut InspectDerivedStats::default(),
        );
    }

    #[test]
    #[should_panic(expected = "missing gem stats")]
    fn gem_item_rejects_empty_options() {
        crate::live::test_data::initialize();
        apply_item(
            &gem_item(Some(vec![])),
            &HashMap::new(),
            &mut InspectDerivedStats::default(),
        );
    }

    #[test]
    fn precise_dagger_inspect_keeps_the_rate_bonus_and_subtracts_the_damage_penalty_once() {
        crate::live::test_data::initialize();
        let result = PKTPCInspectResult {
            engraving_datas: vec![meter_defs::defs::EngravingData {
                id: 1303,
                level: 13,
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut snapshot = InspectSnapshot::default();
        apply_engravings(&result, &mut snapshot.derived_stats);
        let mut stats = PlayerStats::default();
        for _ in 0..2 {
            stats.load_from_snapshot(&snapshot, 1, 202);
            // Level 13 grants 21 points of crit rate and takes 6 points off a 200% crit.
            assert!((stats.critical_hit_rate.value() - 0.21).abs() < 1e-9);
            assert!((stats.critical_damage_rate.value() - 0.94).abs() < 1e-9);
        }
    }

    #[test]
    fn inspect_ability_points_select_the_resolved_level_without_clamping() {
        crate::live::test_data::initialize();
        for addon_type in ["ability_point", "ability_point_passive"] {
            for (points, expected_multiplier) in [
                (5, Some(0.0125)),
                (10, Some(0.025)),
                (15, Some(0.0375)),
                (0, None),
                (-5, None),
                (6, None),
                (20, None),
            ] {
                let addon = ExternalResourceAddon {
                    addon_type: addon_type.to_string(),
                    stat_type: "none".to_string(),
                    key_index: POINT_ABILITY_ID,
                    key_value: points,
                    ..Default::default()
                };
                let mut derived = InspectDerivedStats::default();
                apply_external_addon(&addon, &HashMap::new(), &mut derived);
                assert_eq!(
                    derived
                        .skill_status_effect_multiplier_by_skill
                        .get(&POINT_ABILITY_SKILL_ID)
                        .copied(),
                    expected_multiplier,
                    "{addon_type} points={points}"
                );
                assert_eq!(
                    derived.skill_status_effect_multiplier_by_skill.len(),
                    usize::from(expected_multiplier.is_some())
                );
            }
        }
    }
}

#[cfg(test)]
mod ark_grid_port_tests {
    use super::*;
    use crate::models::{
        ExternalArkGridCoreData, ExternalArkGridCoreOptionData, ExternalArkGridCoreOptionSlot,
        ExternalArkGridData, ExternalArkGridGemLevel,
    };
    use meter_defs::defs::{ArkGridCoreData, ArkGridCoreGemOptionEntry, ArkGridCoreOptionInspect};

    fn core_data(required_points: u32) -> ExternalArkGridData {
        ExternalArkGridData {
            cores: HashMap::from([(
                21,
                ExternalArkGridCoreData {
                    options: vec![ExternalArkGridCoreOptionSlot {
                        option_id: 31,
                        required_points,
                    }],
                    ..Default::default()
                },
            )]),
            core_options: HashMap::from([(
                31,
                ExternalArkGridCoreOptionData {
                    addons: vec![ExternalResourceAddon {
                        addon_type: "attack_power_amplify_multiplier".to_string(),
                        key_value: 1250,
                        ..Default::default()
                    }],
                    ..Default::default()
                },
            )]),
            ..Default::default()
        }
    }

    fn inspect(base_id: u32, enabled: u8, order_rank: u32) -> PKTPCInspectResult {
        PKTPCInspectResult {
            ark_grid_cores: ArkGridCoreData {
                num: 1,
                core_ids: vec![21],
                base_ids: vec![base_id],
                core_entries: vec![vec![ArkGridCoreOptionInspect {
                    enabled,
                    order_rank,
                    values: vec![ArkGridCoreGemOptionEntry {
                        option_id: 41,
                        rank: 2,
                    }],
                    ..Default::default()
                }]],
            },
            ..Default::default()
        }
    }

    #[test]
    fn known_core_options_do_not_depend_on_base_id_order() {
        for base_id in [20, 21, 22] {
            let mut derived = InspectDerivedStats::default();
            apply_ark_grid_with_data(
                &inspect(base_id, 1, 5),
                &HashMap::new(),
                &mut derived,
                &core_data(5),
                &HashMap::new(),
            );
            assert_eq!(derived.ally_attack_power_power, 0.125, "base_id={base_id}");
        }
    }

    #[test]
    fn nonzero_enabled_gems_apply_exact_ranks_and_core_point_boundaries() {
        let gem_level = |level| ExternalArkGridGemLevel {
            level,
            addon_type: "attack_power_amplify_multiplier".to_string(),
            addon_value: 125,
            ..Default::default()
        };
        // Rank zero must be ignored even if the data contains a matching row.
        let gem_levels = HashMap::from([(41, vec![gem_level(0), gem_level(2)])]);
        for (enabled, order_rank, rank, expected) in [
            (0, 5, 2, 0.0),
            (1, 4, 2, 0.0125),
            (1, 5, 2, 0.1375),
            (2, 5, 2, 0.1375),
            (1, 5, 3, 0.125),
            (1, 5, 0, 0.125),
        ] {
            let mut result = inspect(21, enabled, order_rank);
            result.ark_grid_cores.core_entries[0][0].values[0].rank = rank;
            let mut derived = InspectDerivedStats::default();
            apply_ark_grid_with_data(
                &result,
                &HashMap::new(),
                &mut derived,
                &core_data(5),
                &gem_levels,
            );
            assert!(
                (derived.ally_attack_power_power - expected).abs() < 1e-12,
                "enabled={enabled} order_rank={order_rank} rank={rank}"
            );
        }
    }

    #[test]
    fn core_without_gem_entries_has_no_active_options() {
        let mut result = inspect(21, 1, 5);
        result.ark_grid_cores.core_entries[0].clear();
        let mut derived = InspectDerivedStats::default();
        apply_ark_grid_with_data(
            &result,
            &HashMap::new(),
            &mut derived,
            &core_data(0),
            &HashMap::new(),
        );
        assert_eq!(derived.ally_attack_power_power, 0.0);
    }

    #[test]
    fn core_ability_points_resolve_once_after_stacking_without_clamping() {
        crate::live::test_data::initialize();
        for (points_per_core, expected) in [(5, Some(0.025)), (10, None)] {
            let mut data = core_data(5);
            data.core_options.get_mut(&31).unwrap().addons = vec![ExternalResourceAddon {
                addon_type: "ability_point".to_string(),
                key_index: crate::live::test_data::POINT_ABILITY_ID,
                key_value: points_per_core,
                ..Default::default()
            }];
            let mut result = inspect(22, 1, 5);
            result.ark_grid_cores.num = 2;
            result.ark_grid_cores.core_ids.push(21);
            result.ark_grid_cores.base_ids.push(22);
            result
                .ark_grid_cores
                .core_entries
                .push(vec![ArkGridCoreOptionInspect {
                    enabled: 1,
                    order_rank: 5,
                    ..Default::default()
                }]);
            let mut derived = InspectDerivedStats::default();
            apply_ark_grid_with_data(
                &result,
                &HashMap::new(),
                &mut derived,
                &data,
                &HashMap::new(),
            );
            assert_eq!(
                derived
                    .skill_status_effect_multiplier_by_skill
                    .get(&crate::live::test_data::POINT_ABILITY_SKILL_ID)
                    .copied(),
                expected,
            );
        }
    }
}

#[cfg(test)]
mod ark_passive_gate_tests {
    use crate::models::ExternalArkPassiveData;
    use hashbrown::HashMap;
    use std::collections::HashSet;

    fn ark_passive_data() -> HashMap<u32, ExternalArkPassiveData> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("meter-data")
            .join("ArkPassive.json");
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    }

    #[test]
    fn ark_passive_alternatives_respect_both_row_gates() {
        let data = ark_passive_data();
        let passive = &data[&2220800];
        for (orb_bonus, level, expected_effect) in [
            (false, 1, 2220800),
            (true, 1, 2220805),
            (false, 5, 2220804),
            (true, 5, 2220809),
        ] {
            let mut learned = HashSet::from([2220800u32]);
            if orb_bonus {
                learned.insert(2220300);
            }
            let effects = passive.levels[&level]
                .addons
                .iter()
                .filter(|addon| addon.is_admitted_by_node_gates(&learned))
                .map(|addon| addon.key_index)
                .collect::<Vec<_>>();
            assert_eq!(
                effects,
                vec![expected_effect],
                "orb_bonus={orb_bonus} level={level}"
            );
        }
    }
}
