use crate::data::{
    COMBAT_EFFECT_DATA, EXTERNAL_ABILITY_DATA, EXTERNAL_ADDON_SKILL_FEATURE_DATA,
    EXTERNAL_ITEM_CLASS_OPTION_DATA, SKILL_DATA, identity_category_matches, stat_type_name_from_id,
};
use crate::live::entity_tracker::{InspectSnapshot, SkillRuntimeData, forced_crit_conversion};
use crate::live::stat_type::StatType;
use crate::live::status_tracker::StatusEffectDetails;
use crate::models::{CombatEffectAction, CombatEffectCondition, HitFlag, HitOption};
use hashbrown::{HashMap, HashSet};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::cmp::Ordering;
use std::fmt;
use std::sync::Arc;

const DAMAGE_ATTR_SLOTS: usize = 8;
const DEFAULT_CRITICAL_DAMAGE_RATE: f64 = 1.0;
const DEFAULT_CRITICAL_HIT_RATE_CAP: f64 = 5.0;
const MOVE_SPEED_ATTACK_SPEED_CAP: f64 = 0.4;
const DESTROYER_RELEASE_IDENTITY_CATEGORY_ID: &str = "7";
const DESTROYER_RELEASE_IDENTITY_CATEGORY: &str = "destroyer_release";
const DESTROYER_HYPERGRAVITY_VORTEX_SKILL_GROUP_ID: u32 = 2180060;
const DESTROYER_RECENT_CONSUMED_CORE_WINDOW_MS: i64 = 5_000;
const ROSTER_MAIN_STAT_BONUS: f64 = 1930.0;
const ROSTER_CRITICAL_HIT_BONUS: f64 = 69.0;
const SKIN_MAIN_STAT_MULTIPLIER_CAP: f64 = 0.08;
/// The defense model assumes target defense equals the attacker's level constant.
const TARGET_NORMALIZED_DEFENSE: f64 = 1.0;
const DEADEYE_CLASS_ID: u32 = 503;
const DEADEYE_RIFLE_IDENTITY_CATEGORY: &str = "devil_hunter_rifle";
const GUNSLINGER_CLASS_ID: u32 = 512;
const GUNSLINGER_SHOTGUN_IDENTITY_CATEGORY: &str = "devil_hunter_shotgun";
const PET_MAIN_STAT_MULTIPLIER: f64 = 0.011057;
const PET_SKILL_DAMAGE_RATE: f64 = 0.01;
const FIXED_STAT_DATA_COUNT: usize = 62;
pub const STAT_PRIORITY_SUPPORT: i32 = 0;
pub const STAT_PRIORITY_DEFAULT: i32 = 100;

/// Damage multiplier from a summed defense reduction fraction on the target (same-stat reductions add).
pub fn defense_reduction_multiplier(defense_reduction: f64) -> f64 {
    (1.0 + TARGET_NORMALIZED_DEFENSE)
        / (1.0 + TARGET_NORMALIZED_DEFENSE * (1.0 - defense_reduction))
}

/// Every layer multiplies on remaining defense: the `instant_stat_amplify` and `def_x` target
/// layers, the `def_pen_rate` stat bucket, and the per-hit skill penetration. 12% and 20% target
/// reductions leave 0.88 * 0.80 of it.
pub fn remaining_defense(
    amplify_reduction: f64,
    x_reduction: f64,
    penetration_rate: f64,
    skill_penetration: f64,
) -> f64 {
    (1.0 - amplify_reduction)
        * (1.0 - x_reduction)
        * (1.0 - penetration_rate)
        * (1.0 - skill_penetration)
}

pub fn defense_multiplier_from_remaining(remaining_defense: f64) -> f64 {
    (1.0 + TARGET_NORMALIZED_DEFENSE) / (1.0 + TARGET_NORMALIZED_DEFENSE * remaining_defense)
}

/// Total and self-owned reduction of one defense layer.
#[derive(Clone, Copy, Default)]
pub struct DefenseLayer {
    total: f64,
    self_owned: f64,
}

impl DefenseLayer {
    fn external_log_remaining(self) -> f64 {
        (1.0 - self.self_owned).ln() - (1.0 - self.total).ln()
    }

    fn weighted_remaining_share(self, remaining: f64) -> f64 {
        if self.total == self.self_owned {
            0.0
        } else {
            self.external_log_remaining() * (remaining - self.self_owned)
                / (self.total - self.self_owned)
        }
    }
}

/// Captured before source removal; external factors share only the gain above self-only damage.
/// The external gain is split between the defense layers by their log remaining defense, which is
/// exact for layers that multiply, and linearly by reduction inside each layer. Skill penetration is
/// attacker-owned and part of the baseline.
#[derive(Clone, Copy)]
pub struct DefenseAttributionContext {
    amplify: DefenseLayer,
    x: DefenseLayer,
    penetration_rate: DefenseLayer,
    skill_penetration: f64,
}

impl DefenseAttributionContext {
    fn multiplier(
        self,
        remaining_amplify_reduction: f64,
        remaining_x_reduction: f64,
        remaining_penetration_rate: f64,
    ) -> f64 {
        let external_log_remaining = self.amplify.external_log_remaining()
            + self.x.external_log_remaining()
            + self.penetration_rate.external_log_remaining();
        if external_log_remaining == 0.0 {
            return defense_multiplier_from_remaining(remaining_defense(
                remaining_amplify_reduction,
                remaining_x_reduction,
                remaining_penetration_rate,
                self.skill_penetration,
            ));
        }
        let remaining_share = (self
            .amplify
            .weighted_remaining_share(remaining_amplify_reduction)
            + self.x.weighted_remaining_share(remaining_x_reduction)
            + self
                .penetration_rate
                .weighted_remaining_share(remaining_penetration_rate))
            / external_log_remaining;
        let self_multiplier = defense_multiplier_from_remaining(remaining_defense(
            self.amplify.self_owned,
            self.x.self_owned,
            self.penetration_rate.self_owned,
            self.skill_penetration,
        ));
        let external_multiplier = defense_multiplier_from_remaining(remaining_defense(
            self.amplify.total,
            self.x.total,
            self.penetration_rate.total,
            self.skill_penetration,
        )) / self_multiplier;
        self_multiplier * external_multiplier.powf(remaining_share)
    }
}

#[derive(Default)]
struct DamageSplitScratch {
    elementary_symmetric: Vec<f64>,
    excluded_symmetric: Vec<f64>,
    weights: Vec<f64>,
}

thread_local! {
    static DAMAGE_SPLIT_SCRATCH: RefCell<DamageSplitScratch> = RefCell::new(DamageSplitScratch::default());
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum OperationType {
    #[default]
    Additive,
    Multiplicative,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[repr(u8)]
pub enum StatSource {
    /// Base crit stat, but also some clamping?
    Base = 0,
    /// Stat directly from inspect data.
    Inspect,
    /// Stat derived from inspect?
    InspectStatDerived(StatType),
    /// Stat derived from inspect data (e.g. crit based on ark passive loadout)
    InspectDerived,
    /// ???
    InspectDeferred,
    /// ???
    Contribution,
    /// ???
    StatDiff,
    /// Additional crit rate gained from back attacks.
    BackAttack,
    /// Stats gained from roster progression.
    Roster,
    /// Stats gained from pets.
    Pet,
    /// Stats gained from skins.
    Skin,
    /// Tripods that adjust skill stats like attack speed, crit rate, etc
    SkillTripods,
    /// Base AP from WP + main stat
    BaseAP,
    /// Attack power base multiplier
    AttackPowerBaseMultiplier,
    /// Clamp adjustments (positive if less than min, negative if greater than max)
    Clamp,
    /// Sourced from an AbilityFeature (todo: enum?)
    AbilityFeature(String),
    /// Sourced from a SkillBuff
    SkillBuff(u32),
    /// Sourced from an Ability
    Ability(u32),
    /// Sourced from one stat being converted into another stat.
    Composite {
        converter: Box<StatSource>,
        original: Box<StatSource>,
    },
    Domination,
    NpcWeakness,
    /// Only used in unit tests.
    #[cfg(test)]
    Test,
}

impl StatSource {
    fn kind_rank(&self) -> u8 {
        // safe because StatSource is #[repr(u8)]
        unsafe { *<*const _>::from(self).cast::<u8>() }
    }

    /// Convert stat source to a JSON representation for use in the UI. Output format
    /// is [rank, additional data...], where rank is determined by `kind_rank`
    pub fn serialize(&self) -> serde_json::Value {
        use serde_json::json;
        let rank = self.kind_rank();
        match self {
            #[cfg(test)]
            StatSource::Test => json!("<TEST>"),

            // sources with additional data
            StatSource::InspectStatDerived(stat_type) => json!([rank, *stat_type as u32]),
            StatSource::AbilityFeature(feature) => json!([rank, feature]),
            StatSource::SkillBuff(buff_id) => json!([rank, buff_id]),
            StatSource::Ability(ability_id) => json!([rank, ability_id]),
            StatSource::Composite {
                converter,
                original,
            } => json!([rank, converter.serialize(), original.serialize()]),

            // otherwise, just use rank
            _ => json!([rank]),
        }
    }
}

impl Ord for StatSource {
    fn cmp(&self, other: &Self) -> Ordering {
        // compare by rank first
        let by_rank = self.kind_rank().cmp(&other.kind_rank());
        if by_rank != Ordering::Equal {
            return by_rank;
        }

        match (self, other) {
            // composite+composite: sort by converter, then original
            (
                StatSource::Composite {
                    converter: lhs_converter,
                    original: lhs_original,
                },
                StatSource::Composite {
                    converter: rhs_converter,
                    original: rhs_original,
                },
            ) => lhs_converter
                .cmp(rhs_converter)
                .then_with(|| lhs_original.cmp(rhs_original)),

            // composite+non-composite: composite sorts next to its converter
            (
                StatSource::Composite {
                    converter,
                    original: _,
                },
                _,
            ) => converter.as_ref().cmp(other).then(Ordering::Greater),

            // non-composite+composite: composite sorts next to its converter
            (
                _,
                StatSource::Composite {
                    converter,
                    original: _,
                },
            ) => self.cmp(converter.as_ref()).then(Ordering::Less),

            // other variants with additional data: sort by that data
            (StatSource::InspectStatDerived(a), StatSource::InspectStatDerived(b)) => a.cmp(b),
            (StatSource::AbilityFeature(a), StatSource::AbilityFeature(b)) => a.cmp(b),
            (StatSource::SkillBuff(a), StatSource::SkillBuff(b)) => a.cmp(b),
            (StatSource::Ability(a), StatSource::Ability(b)) => a.cmp(b),

            // otherwise, truly equal
            _ => Ordering::Equal,
        }
    }
}

impl PartialOrd for StatSource {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct IdentityGaugeSnapshot {
    pub identity_gauge1: u32,
    pub identity_gauge2: u32,
    pub identity_gauge3: u32,
}

#[derive(Debug)]
pub struct StatDataValue {
    pub value: f64,
    pub source: StatSource,
}

impl Clone for StatDataValue {
    fn clone(&self) -> Self {
        Self {
            value: self.value,
            source: self.source.clone(),
        }
    }

    fn clone_from(&mut self, source: &Self) {
        self.value = source.value;
        self.source.clone_from(&source.source);
    }
}

#[derive(Debug)]
pub struct StatModification {
    pub values: Vec<StatDataValue>,
    pub source_entity_id: u64,
    pub source_priority: i32,
}

impl Clone for StatModification {
    fn clone(&self) -> Self {
        Self {
            values: self.values.clone(),
            source_entity_id: self.source_entity_id,
            source_priority: self.source_priority,
        }
    }

    fn clone_from(&mut self, source: &Self) {
        self.values.clone_from(&source.values);
        self.source_entity_id = source.source_entity_id;
        self.source_priority = source.source_priority;
    }
}

impl Default for StatModification {
    fn default() -> Self {
        Self {
            values: Vec::new(),
            source_entity_id: 0,
            source_priority: STAT_PRIORITY_DEFAULT,
        }
    }
}

#[derive(Debug, Default)]
pub struct StatData {
    pub self_values: Vec<StatDataValue>,
    pub modified_values: Vec<StatModification>,
    pub operation_type: OperationType,
}

impl Clone for StatData {
    fn clone(&self) -> Self {
        Self {
            self_values: self.self_values.clone(),
            modified_values: self.modified_values.clone(),
            operation_type: self.operation_type,
        }
    }

    fn clone_from(&mut self, source: &Self) {
        self.self_values.clone_from(&source.self_values);
        self.modified_values.clone_from(&source.modified_values);
        self.operation_type = source.operation_type;
    }
}

impl StatData {
    fn compare_stat_data_value(lhs: &StatDataValue, rhs: &StatDataValue) -> Ordering {
        lhs.source
            .cmp(&rhs.source)
            .then_with(|| lhs.value.total_cmp(&rhs.value))
    }

    fn compare_stat_modification(lhs: &StatModification, rhs: &StatModification) -> Ordering {
        lhs.source_priority
            .cmp(&rhs.source_priority)
            .then_with(|| lhs.source_entity_id.cmp(&rhs.source_entity_id))
    }

    fn sort_self_values(&mut self) {
        self.self_values.sort_by(Self::compare_stat_data_value);
    }

    fn sort_modification_values(modification: &mut StatModification) {
        modification.values.sort_by(Self::compare_stat_data_value);
    }

    fn sort_modifications(&mut self) {
        self.modified_values
            .sort_by(Self::compare_stat_modification);
    }

    pub fn value(&self) -> f64 {
        let mut value = self.self_value();
        match self.operation_type {
            OperationType::Additive => {
                for modification in &self.modified_values {
                    value += modification.value(self.operation_type);
                }
            }
            OperationType::Multiplicative => {
                value += 1.0;
                for modification in &self.modified_values {
                    value *= 1.0 + modification.value(self.operation_type);
                }
                value -= 1.0;
            }
        }
        value
    }

    // Remove positive terms using this stat's operation, keeping reductions in the baseline.
    // Damage-taken terms retain opposing signs separately even when source names match.
    pub fn positive_multiplier(&self) -> f64 {
        let values = self
            .self_values
            .iter()
            .chain(self.modified_values.iter().flat_map(|entry| &entry.values));
        match self.operation_type {
            OperationType::Additive => {
                let mut positive_sum = 0.0;
                let mut negative_sum = 0.0;
                for entry in values {
                    positive_sum += entry.value.max(0.0);
                    negative_sum += entry.value.min(0.0);
                }
                if positive_sum == 0.0 {
                    1.0
                } else {
                    (1.0 + negative_sum + positive_sum) / (1.0 + negative_sum)
                }
            }
            OperationType::Multiplicative => values
                .filter(|entry| entry.value > 0.0)
                .fold(1.0, |multiplier, entry| multiplier * (1.0 + entry.value)),
        }
    }

    pub fn self_value(&self) -> f64 {
        match self.operation_type {
            OperationType::Additive => self.self_values.iter().map(|value| value.value).sum(),
            OperationType::Multiplicative => {
                let mut value = 1.0;
                for entry in &self.self_values {
                    value *= 1.0 + entry.value;
                }
                value - 1.0
            }
        }
    }

    pub fn get_value(&self) -> f64 {
        self.value()
    }

    pub fn modification_count(&self) -> usize {
        self.modified_values.len()
    }

    pub fn add_self(&mut self, value: f64, source: StatSource) {
        self.add_self_internal(value, source, false);
    }

    /// Like `add_self`, but a value never merges into a same-source entry of the opposite
    /// sign, so `positive_multiplier` can remove only the positive part.
    pub fn add_self_preserving_sign(&mut self, value: f64, source: StatSource) {
        self.add_self_internal(value, source, true);
    }

    fn add_self_internal(&mut self, value: f64, source: StatSource, preserve_opposing_signs: bool) {
        if value == 0.0 {
            return;
        }
        if self.operation_type == OperationType::Additive
            && let Some(existing) = self.self_values.iter_mut().find(|entry| {
                entry.source == source
                    && (!preserve_opposing_signs || (entry.value > 0.0) == (value > 0.0))
            })
        {
            existing.value += value;
            return;
        }
        self.self_values.push(StatDataValue { value, source });
        self.sort_self_values();
    }

    /// `add` that keeps opposing signs of one source apart; see `add_self_preserving_sign`.
    pub fn add_preserving_sign(
        &mut self,
        value: f64,
        stats_owner_id: u64,
        value_owner_id: u64,
        source: StatSource,
    ) {
        if stats_owner_id == value_owner_id || value_owner_id == 0 {
            self.add_self_preserving_sign(value, source);
            return;
        }
        self.add_modification_internal(value, value_owner_id, source, STAT_PRIORITY_DEFAULT, true);
    }

    pub fn add(
        &mut self,
        value: f64,
        stats_owner_id: u64,
        value_owner_id: u64,
        source: StatSource,
    ) {
        self.add_with_priority(
            value,
            stats_owner_id,
            value_owner_id,
            source,
            STAT_PRIORITY_DEFAULT,
        );
    }

    pub fn add_with_priority(
        &mut self,
        value: f64,
        stats_owner_id: u64,
        value_owner_id: u64,
        source: StatSource,
        source_priority: i32,
    ) {
        if stats_owner_id == value_owner_id || value_owner_id == 0 {
            self.add_self(value, source);
            return;
        }
        self.add_modification_with_priority(value, value_owner_id, source, source_priority);
    }

    pub fn add_modification(&mut self, value: f64, source_entity_id: u64, source: StatSource) {
        self.add_modification_with_priority(value, source_entity_id, source, STAT_PRIORITY_DEFAULT);
    }

    pub fn add_modification_with_priority(
        &mut self,
        value: f64,
        source_entity_id: u64,
        source: StatSource,
        source_priority: i32,
    ) {
        self.add_modification_internal(value, source_entity_id, source, source_priority, false);
    }

    fn add_modification_internal(
        &mut self,
        value: f64,
        source_entity_id: u64,
        source: StatSource,
        source_priority: i32,
        preserve_opposing_signs: bool,
    ) {
        if value == 0.0 {
            return;
        }
        if let Some(index) = self
            .modified_values
            .iter()
            .position(|modification| modification.source_entity_id == source_entity_id)
        {
            let modification = &mut self.modified_values[index];
            let mut should_sort_modifications = false;
            if source_priority < modification.source_priority {
                modification.source_priority = source_priority;
                should_sort_modifications = true;
            }
            if self.operation_type == OperationType::Additive
                && let Some(existing) = modification.values.iter_mut().find(|entry| {
                    entry.source == source
                        && (!preserve_opposing_signs || (entry.value > 0.0) == (value > 0.0))
                })
            {
                existing.value += value;
                if should_sort_modifications {
                    self.sort_modifications();
                }
                return;
            }
            modification.values.push(StatDataValue { value, source });
            Self::sort_modification_values(modification);
            if should_sort_modifications {
                self.sort_modifications();
            }
            return;
        }
        self.modified_values.push(StatModification {
            values: vec![StatDataValue { value, source }],
            source_entity_id,
            source_priority,
        });
        self.sort_modifications();
    }

    pub fn get_value_for_entity_id(&self, entity_id: u64) -> f64 {
        if entity_id == 0 {
            return self.self_value();
        }
        self.modified_values
            .iter()
            .find(|modification| modification.source_entity_id == entity_id)
            .map(|modification| modification.value(self.operation_type))
            .unwrap_or_default()
    }

    pub fn set_self(&mut self, value: f64, source: StatSource) {
        self.self_values.clear();
        self.self_values.push(StatDataValue { value, source });
    }

    pub fn set_modification(&mut self, value: f64, source_entity_id: u64, source: StatSource) {
        self.set_modification_with_priority(value, source_entity_id, source, STAT_PRIORITY_DEFAULT);
    }

    pub fn set_modification_with_priority(
        &mut self,
        value: f64,
        source_entity_id: u64,
        source: StatSource,
        source_priority: i32,
    ) {
        if let Some(index) = self
            .modified_values
            .iter()
            .position(|modification| modification.source_entity_id == source_entity_id)
        {
            let modification = &mut self.modified_values[index];
            modification.values.clear();
            modification.values.push(StatDataValue { value, source });
            if source_priority < modification.source_priority {
                modification.source_priority = source_priority;
                self.sort_modifications();
            }
            return;
        }
        self.modified_values.push(StatModification {
            values: vec![StatDataValue { value, source }],
            source_entity_id,
            source_priority,
        });
        self.sort_modifications();
    }

    pub fn set(
        &mut self,
        value: f64,
        stats_owner_id: u64,
        value_owner_id: u64,
        source: StatSource,
    ) {
        self.set_with_priority(
            value,
            stats_owner_id,
            value_owner_id,
            source,
            STAT_PRIORITY_DEFAULT,
        );
    }

    pub fn set_with_priority(
        &mut self,
        value: f64,
        stats_owner_id: u64,
        value_owner_id: u64,
        source: StatSource,
        source_priority: i32,
    ) {
        if stats_owner_id == value_owner_id || value_owner_id == 0 {
            self.set_self(value, source);
            return;
        }
        self.set_modification_with_priority(value, value_owner_id, source, source_priority);
    }

    pub fn operation_type(&self) -> OperationType {
        self.operation_type
    }

    pub fn get_operation_type(&self) -> OperationType {
        self.operation_type()
    }

    pub fn set_operation_type(&mut self, operation_type: OperationType) {
        self.operation_type = operation_type;
    }

    pub fn copy_from(&mut self, source: &Self) {
        *self = source.clone();
    }

    pub fn clear(&mut self) {
        self.self_values.clear();
        self.modified_values.clear();
        self.operation_type = OperationType::Additive;
    }

    pub fn clamp(&mut self, min: f64, max: f64) {
        if self.operation_type != OperationType::Additive {
            panic!("Not supported for multiplicative yet!");
        }
        let sum = self.value();
        if sum < min {
            self.add_self(min - sum, StatSource::Clamp);
            return;
        }
        if sum <= max {
            return;
        }
        let mut to_fix = sum - max;
        for modification in self.modified_values.iter_mut().rev() {
            for value in modification.values.iter_mut().rev() {
                if value.value <= 0.0 {
                    continue;
                }
                let fix_allowed = value.value.min(to_fix);
                value.value -= fix_allowed;
                to_fix -= fix_allowed;
                if to_fix <= 0.0 {
                    return;
                }
            }
        }
        for value in self.self_values.iter_mut().rev() {
            if value.value <= 0.0 {
                continue;
            }
            let fix_allowed = value.value.min(to_fix);
            value.value -= fix_allowed;
            to_fix -= fix_allowed;
            if to_fix <= 0.0 {
                return;
            }
        }
        if to_fix > 0.0 {
            self.add_self(-to_fix, StatSource::Clamp);
        }
    }

    pub fn zero_for_entity(&mut self, stats_owner_id: u64, entity_id: u64) {
        if entity_id == 0 {
            self.self_values.clear();
            return;
        }
        if stats_owner_id == entity_id {
            self.self_values.clear();
            return;
        }
        if let Some(modification) = self
            .modified_values
            .iter_mut()
            .find(|modification| modification.source_entity_id == entity_id)
        {
            modification.values.clear();
        }
    }

    /// Take ownership of the values vec representing `entity_id`'s contribution,
    /// leaving an empty vec in its place. An empty vec is semantically equivalent
    /// to "no contribution from this source," so this is the cheap way to compute
    /// "what would attack power be without this entity?" without cloning the stat.
    /// Returns None if there's nothing to take.
    pub fn take_values_for_entity(
        &mut self,
        stats_owner_id: u64,
        entity_id: u64,
    ) -> Option<Vec<StatDataValue>> {
        if entity_id == 0 || stats_owner_id == entity_id {
            (!self.self_values.is_empty()).then(|| std::mem::take(&mut self.self_values))
        } else {
            self.modified_values
                .iter_mut()
                .find(|modification| modification.source_entity_id == entity_id)
                .filter(|modification| !modification.values.is_empty())
                .map(|modification| std::mem::take(&mut modification.values))
        }
    }

    /// Restore the values vec previously taken by `take_values_for_entity`.
    pub fn restore_values_for_entity(
        &mut self,
        stats_owner_id: u64,
        entity_id: u64,
        values: Vec<StatDataValue>,
    ) {
        if entity_id == 0 || stats_owner_id == entity_id {
            self.self_values = values;
        } else if let Some(modification) = self
            .modified_values
            .iter_mut()
            .find(|modification| modification.source_entity_id == entity_id)
        {
            modification.values = values;
        }
    }

    pub fn contributing_entities(&self, out: &mut HashSet<u64>) {
        for modification in &self.modified_values {
            if !modification.values.is_empty() {
                out.insert(modification.source_entity_id);
            }
        }
    }

    pub fn get_modification_at(&self, index: usize) -> &StatModification {
        &self.modified_values[index]
    }

    pub fn get_modification_for_entity_id(&self, entity_id: u64) -> &StatModification {
        self.modified_values
            .iter()
            .find(|modification| modification.source_entity_id == entity_id)
            .unwrap_or_else(|| panic!("Modification for entity {entity_id} not found."))
    }

    pub fn get_modification_for_entity_id_mut(&mut self, entity_id: u64) -> &mut StatModification {
        self.modified_values
            .iter_mut()
            .find(|modification| modification.source_entity_id == entity_id)
            .unwrap_or_else(|| panic!("Modification for entity {entity_id} not found."))
    }

    pub fn copy(&mut self, source: &Self) {
        self.copy_from(source);
    }

    pub fn multiplied_by_scalar(&self, scalar: f64) -> Self {
        let mut out = self.clone();
        for value in &mut out.self_values {
            value.value *= scalar;
        }
        for modification in &mut out.modified_values {
            for value in &mut modification.values {
                value.value *= scalar;
            }
        }
        out
    }

    pub fn divided_by_scalar(&self, scalar: f64) -> Self {
        let mut out = self.clone();
        for value in &mut out.self_values {
            value.value /= scalar;
        }
        for modification in &mut out.modified_values {
            for value in &mut modification.values {
                value.value /= scalar;
            }
        }
        out
    }

    pub fn multiplied_by_stat(&self, right: &Self) -> Self {
        let mut out = Self::default();
        out.add_self(self.value() * right.value(), StatSource::Base);
        out
    }

    pub fn mad(&self, right: &Self) -> Self {
        self.added(&self.multiplied_by_stat(right))
    }

    pub fn added(&self, right: &Self) -> Self {
        let mut out = self.clone();
        for value in &right.self_values {
            out.add_self(value.value, value.source.clone());
        }
        for modification in &right.modified_values {
            for value in &modification.values {
                out.add_modification_with_priority(
                    value.value,
                    modification.source_entity_id,
                    value.source.clone(),
                    modification.source_priority,
                );
            }
        }
        out
    }

    pub fn subtracted(&self, right: &Self) -> Self {
        let mut out = self.clone();
        for value in &right.self_values {
            out.add_self(-value.value, value.source.clone());
        }
        for modification in &right.modified_values {
            for value in &modification.values {
                out.add_modification_with_priority(
                    -value.value,
                    modification.source_entity_id,
                    value.source.clone(),
                    modification.source_priority,
                );
            }
        }
        out
    }
}

impl StatModification {
    pub fn get_value(&self, operation_type: OperationType) -> f64 {
        self.value(operation_type)
    }

    fn value(&self, operation_type: OperationType) -> f64 {
        match operation_type {
            OperationType::Additive => self.values.iter().map(|value| value.value).sum(),
            OperationType::Multiplicative => {
                let mut value = 1.0;
                for entry in &self.values {
                    value *= 1.0 + entry.value;
                }
                value - 1.0
            }
        }
    }
}

impl fmt::Display for StatData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.value())
    }
}

#[derive(Debug, Clone, Default)]
pub struct RuntimeState {
    pub next_skill: super::next_skill::NextSkillSnapshot,
    pub identity_runtime_reliable: bool,
    pub identity_stance: u8,
    pub identity_gauge1: u32,
    pub identity_gauge2: u32,
    pub identity_gauge3: u32,
    pub identity_gauge1_prev: u32,
    pub identity_gauge2_prev: u32,
    pub identity_gauge3_prev: u32,
    pub last_skill_start_id: u32,
    pub last_skill_start_at_ms: i64,
    pub destroyer_recent_consumed_cores: i32,
    pub destroyer_recent_consumed_at_ms: i64,
    pub current_hp: i64,
    pub max_hp: i64,
    pub current_mp: i64,
    pub max_mp: i64,
    pub combat_mp_recovery: i64,
    pub skill_start_identity_gauge_snapshots: HashMap<u32, IdentityGaugeSnapshot>,
}

impl RuntimeState {
    pub fn create() -> Self {
        let mut state = Self::default();
        state.clear();
        state
    }

    pub fn clear(&mut self) {
        self.next_skill = Default::default();
        self.identity_runtime_reliable = false;
        self.identity_stance = 0;
        self.identity_gauge1 = 0;
        self.identity_gauge2 = 0;
        self.identity_gauge3 = 0;
        self.identity_gauge1_prev = 0;
        self.identity_gauge2_prev = 0;
        self.identity_gauge3_prev = 0;
        self.last_skill_start_id = 0;
        self.last_skill_start_at_ms = 0;
        self.destroyer_recent_consumed_cores = 0;
        self.destroyer_recent_consumed_at_ms = 0;
        self.current_hp = 0;
        self.max_hp = 0;
        self.current_mp = 0;
        self.max_mp = 0;
        self.combat_mp_recovery = 0;
        self.skill_start_identity_gauge_snapshots.clear();
    }

    pub fn copy_from(&mut self, source: &Self) {
        *self = source.clone();
    }
}

#[derive(Debug, Clone)]
pub struct AbilityFeatureState {
    pub ability_id: u32,
    pub feature_type: String,
    pub level: u32,
    pub values: Vec<i64>,
    pub owner_id: u64,
}

#[derive(Debug, Clone)]
pub struct ActiveCombatEffect {
    pub combat_effect_id: u32,
    pub effect: Arc<crate::models::CombatEffectDetail>,
    pub owner_id: u64,
    pub source: StatSource,
}

#[derive(Debug, Clone)]
pub struct ActiveAddonSkillFeature {
    pub feature_id: u32,
    pub owner_id: u64,
}

#[derive(Debug, Clone, Copy)]
enum CompositeTarget {
    CriticalRate,
    CriticalDamage,
    MoveSpeedDamage,
    CriticalHitToDamage,
    CriticalRateCapOverToEvolution,
}

#[derive(Debug, Clone, Copy)]
enum CompositeOwnership {
    PreserveSource,
    ForceSelf,
}

#[derive(Debug, Clone, Copy)]
pub struct HitCritMetrics {
    pub crit_rate_raw: f64,
    pub crit_rate_capped: f64,
    pub without_crit: i64,
    pub all_crit: i64,
    pub average: i64,
    pub variance: f64,
}

#[derive(Debug, Clone)]
pub struct PlayerStats {
    pub owner_id: u64,
    pub runtime_state: RuntimeState,
    pub weapon_power: StatData,
    pub weapon_dam_x: StatData,
    pub base_damage_addend: StatData,
    pub attack_power_base_multiplier: StatData,
    pub attack_power_rate: StatData,
    pub str_stat: StatData,
    pub dex_stat: StatData,
    pub int_stat: StatData,
    pub str_multiplier_stat: StatData,
    pub dex_multiplier_stat: StatData,
    pub int_multiplier_stat: StatData,
    pub critical_hit_stat: StatData,
    pub move_speed_rate: StatData,
    pub attack_speed_rate: StatData,
    pub ally_identity_damage_power: StatData,
    pub ally_attack_power_power: StatData,
    pub ally_brand_power: StatData,
    pub evolution_damage: StatData,
    pub modify_damage_combat_effect: StatData,
    pub npc_window: super::npc_windows::HitWindow,
    pub domination_damage_rate: StatData,
    pub broken_bone_damage_rate: StatData,
    // Authored WeaknessAttack is independent of target incoming-damage stat buckets.
    pub npc_action_weakness_damage_rate: StatData,
    pub stagger_combat_effect_damage_rate: StatData,
    // Buff contributions add within each exact target stat; the hit's buckets multiply.
    pub target_physical_inc_rate: StatData,
    pub target_physical_inc_sub_rate_1: StatData,
    pub target_physical_inc_sub_rate_2: StatData,
    pub target_magical_inc_rate: StatData,
    pub target_magical_inc_sub_rate_1: StatData,
    pub target_magical_inc_sub_rate_2: StatData,
    // Matching elemental-resistance modifiers retain their per-source multiplication.
    pub target_elemental_damage_taken_rate: StatData,

    pub spec_bonus_identity_1: StatData,
    pub spec_bonus_identity_2: StatData,
    pub spec_bonus_identity_3: StatData,
    pub critical_hit_rate: StatData,
    pub critical_hit_rate_cap: f64,
    pub observed_critical_tier: Option<u8>,
    pub critical_damage_rate: StatData,
    pub critical_damage_rate_2: StatData,
    pub attack_power_addend: StatData,
    pub attack_power_addend_2: StatData,
    pub attack_power_sub_rate_1: StatData,
    pub attack_power_sub_rate_2: StatData,
    pub skill_damage_sub_rate_1: StatData,
    pub skill_damage_sub_rate_2: StatData,
    pub skill_damage_rate: StatData,
    pub ultimate_awakening_damage_rate: StatData,
    pub move_speed_to_damage_rate: StatData,
    pub critical_hit_to_damage_rate: StatData,
    /// Defense reductions live in two layers that multiply on remaining defense: `instant_stat_amplify`
    /// values add within `*_defense_break`, `def_x` / `res_x` values (Dark Grenade) add within
    /// `*_defense_x_break`.
    pub physical_defense_break: StatData,
    pub magical_defense_break: StatData,
    pub physical_defense_x_break: StatData,
    pub magical_defense_x_break: StatData,
    /// Attacker-side penetration. `def_pen_rate` / `res_pen_rate` stat values add within
    /// `*_penetration_rate`; the per-hit identity value (Gunslinger Shotgun stance) and the skill's
    /// "ignore defense" tripod are separate factors. Every layer multiplies on remaining defense.
    pub physical_penetration_rate: StatData,
    pub magical_penetration_rate: StatData,
    pub identity_penetration: StatData,
    pub tripod_penetration: StatData,
    pub outgoing_dmg_stat_amp: StatData,
    pub skill_damage_amplify: StatData,
    pub front_attack_amplify: StatData,
    pub back_attack_amplify: StatData,
    pub physical_critical_damage_amplify: StatData,
    pub magical_critical_damage_amplify: StatData,
    pub damage_attr_rates: Vec<StatData>,
    pub damage_attr_amplifications: Vec<StatData>,
    pub damage_conversion_type: Option<u8>,
    pub evolution_damage_bonus_from_blunt_thorn: StatData,
    pub has_blunt_thorn: bool,
    pub evolution_damage_bonus_from_supersonic_breakthrough: StatData,
    pub evolution_damage_bonus_from_supersonic_breakthrough_cap: f64,
    pub standing_striker_buff_id: u32,
    pub skill_status_effect_multiplier: HashMap<u32, f64>,
    pub skill_attack_power_multiplier: HashMap<u32, f64>,
    pub skill_group_status_effect_multiplier: HashMap<u32, f64>,
    pub active_combat_effects: Vec<ActiveCombatEffect>,
    pub active_addon_skill_features: Vec<ActiveAddonSkillFeature>,
    pub active_ability_features: Vec<AbilityFeatureState>,
}

impl Default for PlayerStats {
    fn default() -> Self {
        let mut stats = Self {
            owner_id: 0,
            runtime_state: RuntimeState::create(),
            weapon_power: StatData::default(),
            weapon_dam_x: StatData::default(),
            base_damage_addend: StatData::default(),
            attack_power_base_multiplier: StatData::default(),
            attack_power_rate: StatData::default(),
            str_stat: StatData::default(),
            dex_stat: StatData::default(),
            int_stat: StatData::default(),
            str_multiplier_stat: StatData::default(),
            dex_multiplier_stat: StatData::default(),
            int_multiplier_stat: StatData::default(),
            critical_hit_stat: StatData::default(),
            move_speed_rate: StatData::default(),
            attack_speed_rate: StatData::default(),
            ally_identity_damage_power: StatData::default(),
            ally_attack_power_power: StatData::default(),
            ally_brand_power: StatData::default(),
            evolution_damage: StatData::default(),
            modify_damage_combat_effect: StatData::default(),
            npc_window: Default::default(),
            domination_damage_rate: StatData::default(),
            broken_bone_damage_rate: StatData::default(),
            npc_action_weakness_damage_rate: StatData::default(),
            stagger_combat_effect_damage_rate: StatData::default(),
            target_physical_inc_rate: StatData::default(),
            target_physical_inc_sub_rate_1: StatData::default(),
            target_physical_inc_sub_rate_2: StatData::default(),
            target_magical_inc_rate: StatData::default(),
            target_magical_inc_sub_rate_1: StatData::default(),
            target_magical_inc_sub_rate_2: StatData::default(),
            target_elemental_damage_taken_rate: StatData::default(),

            spec_bonus_identity_1: StatData::default(),
            spec_bonus_identity_2: StatData::default(),
            spec_bonus_identity_3: StatData::default(),
            critical_hit_rate: StatData::default(),
            critical_hit_rate_cap: DEFAULT_CRITICAL_HIT_RATE_CAP,
            observed_critical_tier: None,
            critical_damage_rate: StatData::default(),
            critical_damage_rate_2: StatData::default(),
            attack_power_addend: StatData::default(),
            attack_power_addend_2: StatData::default(),
            attack_power_sub_rate_1: StatData::default(),
            attack_power_sub_rate_2: StatData::default(),
            skill_damage_sub_rate_1: StatData::default(),
            skill_damage_sub_rate_2: StatData::default(),
            skill_damage_rate: StatData::default(),
            ultimate_awakening_damage_rate: StatData::default(),
            move_speed_to_damage_rate: StatData::default(),
            critical_hit_to_damage_rate: StatData::default(),
            physical_defense_break: StatData::default(),
            magical_defense_break: StatData::default(),
            physical_defense_x_break: StatData::default(),
            magical_defense_x_break: StatData::default(),
            physical_penetration_rate: StatData::default(),
            magical_penetration_rate: StatData::default(),
            identity_penetration: StatData::default(),
            tripod_penetration: StatData::default(),
            outgoing_dmg_stat_amp: StatData::default(),
            skill_damage_amplify: StatData::default(),
            front_attack_amplify: StatData::default(),
            back_attack_amplify: StatData::default(),
            physical_critical_damage_amplify: StatData::default(),
            magical_critical_damage_amplify: StatData::default(),
            damage_attr_rates: vec![StatData::default(); DAMAGE_ATTR_SLOTS],
            damage_attr_amplifications: vec![StatData::default(); DAMAGE_ATTR_SLOTS],
            damage_conversion_type: None,
            evolution_damage_bonus_from_blunt_thorn: StatData::default(),
            has_blunt_thorn: false,
            evolution_damage_bonus_from_supersonic_breakthrough: StatData::default(),
            evolution_damage_bonus_from_supersonic_breakthrough_cap: 0.0,
            standing_striker_buff_id: 0,
            skill_status_effect_multiplier: HashMap::new(),
            skill_attack_power_multiplier: HashMap::new(),
            skill_group_status_effect_multiplier: HashMap::new(),
            active_combat_effects: Vec::new(),
            active_addon_skill_features: Vec::new(),
            active_ability_features: Vec::new(),
        };
        stats.clear();
        stats
    }
}

impl PlayerStats {
    /// Field-wise `clone_from` so callers that hold a long-lived scratch
    /// `PlayerStats` can refresh it without freeing/reallocating the inner
    /// `Vec`/`String`/`HashMap` storage. Hot path: `compute_hit_stat_damage_metrics`
    /// resets a thread-local scratch up to nine times per hit.
    pub fn restore_from(&mut self, source: &Self) {
        macro_rules! restore {
            ($($field:ident),* $(,)?) => {
                $( self.$field.clone_from(&source.$field); )*
            };
        }
        restore!(
            owner_id,
            runtime_state,
            weapon_power,
            weapon_dam_x,
            base_damage_addend,
            attack_power_base_multiplier,
            attack_power_rate,
            str_stat,
            dex_stat,
            int_stat,
            str_multiplier_stat,
            dex_multiplier_stat,
            int_multiplier_stat,
            critical_hit_stat,
            move_speed_rate,
            attack_speed_rate,
            ally_identity_damage_power,
            ally_attack_power_power,
            ally_brand_power,
            evolution_damage,
            modify_damage_combat_effect,
            npc_window,
            domination_damage_rate,
            broken_bone_damage_rate,
            npc_action_weakness_damage_rate,
            stagger_combat_effect_damage_rate,
            target_physical_inc_rate,
            target_physical_inc_sub_rate_1,
            target_physical_inc_sub_rate_2,
            target_magical_inc_rate,
            target_magical_inc_sub_rate_1,
            target_magical_inc_sub_rate_2,
            target_elemental_damage_taken_rate,
            spec_bonus_identity_1,
            spec_bonus_identity_2,
            spec_bonus_identity_3,
            critical_hit_rate,
            critical_hit_rate_cap,
            observed_critical_tier,
            critical_damage_rate,
            critical_damage_rate_2,
            attack_power_addend,
            attack_power_addend_2,
            attack_power_sub_rate_1,
            attack_power_sub_rate_2,
            skill_damage_sub_rate_1,
            skill_damage_sub_rate_2,
            skill_damage_rate,
            ultimate_awakening_damage_rate,
            move_speed_to_damage_rate,
            critical_hit_to_damage_rate,
            physical_defense_break,
            magical_defense_break,
            physical_defense_x_break,
            magical_defense_x_break,
            physical_penetration_rate,
            magical_penetration_rate,
            identity_penetration,
            tripod_penetration,
            outgoing_dmg_stat_amp,
            skill_damage_amplify,
            front_attack_amplify,
            back_attack_amplify,
            physical_critical_damage_amplify,
            magical_critical_damage_amplify,
            damage_attr_rates,
            damage_attr_amplifications,
            damage_conversion_type,
            evolution_damage_bonus_from_blunt_thorn,
            has_blunt_thorn,
            evolution_damage_bonus_from_supersonic_breakthrough,
            evolution_damage_bonus_from_supersonic_breakthrough_cap,
            standing_striker_buff_id,
            skill_status_effect_multiplier,
            skill_attack_power_multiplier,
            skill_group_status_effect_multiplier,
            active_combat_effects,
            active_addon_skill_features,
            active_ability_features,
        );
    }

    fn compare_combat_effect_condition(
        lhs: &CombatEffectCondition,
        rhs: &CombatEffectCondition,
    ) -> Ordering {
        lhs.condition_type
            .cmp(&rhs.condition_type)
            .then_with(|| lhs.actor_type.cmp(&rhs.actor_type))
            .then_with(|| lhs.arg.cmp(&rhs.arg))
    }

    fn compare_combat_effect_action(
        lhs: &CombatEffectAction,
        rhs: &CombatEffectAction,
    ) -> Ordering {
        lhs.action_type
            .cmp(&rhs.action_type)
            .then_with(|| lhs.actor_type.cmp(&rhs.actor_type))
            .then_with(|| lhs.args.len().cmp(&rhs.args.len()))
            .then_with(|| {
                lhs.args
                    .iter()
                    .zip(rhs.args.iter())
                    .map(|(lhs_arg, rhs_arg)| lhs_arg.cmp(rhs_arg))
                    .find(|ordering| *ordering != Ordering::Equal)
                    .unwrap_or(Ordering::Equal)
            })
    }

    fn compare_combat_effect_detail(
        lhs: &crate::models::CombatEffectDetail,
        rhs: &crate::models::CombatEffectDetail,
    ) -> Ordering {
        lhs.ratio
            .cmp(&rhs.ratio)
            .then_with(|| lhs.cooldown.cmp(&rhs.cooldown))
            .then_with(|| lhs.conditions.len().cmp(&rhs.conditions.len()))
            .then_with(|| {
                lhs.conditions
                    .iter()
                    .zip(rhs.conditions.iter())
                    .map(|(lhs_condition, rhs_condition)| {
                        Self::compare_combat_effect_condition(lhs_condition, rhs_condition)
                    })
                    .find(|ordering| *ordering != Ordering::Equal)
                    .unwrap_or(Ordering::Equal)
            })
            .then_with(|| lhs.actions.len().cmp(&rhs.actions.len()))
            .then_with(|| {
                lhs.actions
                    .iter()
                    .zip(rhs.actions.iter())
                    .map(|(lhs_action, rhs_action)| {
                        Self::compare_combat_effect_action(lhs_action, rhs_action)
                    })
                    .find(|ordering| *ordering != Ordering::Equal)
                    .unwrap_or(Ordering::Equal)
            })
    }

    fn sort_active_combat_effects(entries: &mut [ActiveCombatEffect]) {
        entries.sort_by(|lhs, rhs| {
            lhs.owner_id
                .cmp(&rhs.owner_id)
                .then_with(|| lhs.combat_effect_id.cmp(&rhs.combat_effect_id))
                .then_with(|| lhs.source.cmp(&rhs.source))
                .then_with(|| Self::compare_combat_effect_detail(&lhs.effect, &rhs.effect))
        });
    }

    fn sort_active_addon_skill_features(entries: &mut [ActiveAddonSkillFeature]) {
        entries.sort_by(|lhs, rhs| {
            lhs.owner_id
                .cmp(&rhs.owner_id)
                .then_with(|| lhs.feature_id.cmp(&rhs.feature_id))
        });
    }

    fn sort_active_ability_features(entries: &mut [AbilityFeatureState]) {
        entries.sort_by(|lhs, rhs| {
            lhs.owner_id
                .cmp(&rhs.owner_id)
                .then_with(|| lhs.ability_id.cmp(&rhs.ability_id))
                .then_with(|| {
                    normalize_feature_type(&lhs.feature_type)
                        .cmp(normalize_feature_type(&rhs.feature_type))
                })
                .then_with(|| lhs.level.cmp(&rhs.level))
        });
    }

    pub fn create() -> Self {
        Self::default()
    }

    pub fn copy(&mut self, source: &Self) {
        *self = source.clone();
    }

    pub fn clear(&mut self) {
        self.runtime_state.clear();
        self.skill_status_effect_multiplier.clear();
        self.skill_attack_power_multiplier.clear();
        self.skill_group_status_effect_multiplier.clear();
        self.active_combat_effects.clear();
        self.active_addon_skill_features.clear();
        self.active_ability_features.clear();
        self.damage_conversion_type = None;
        self.evolution_damage_bonus_from_blunt_thorn.clear();
        self.has_blunt_thorn = false;
        self.evolution_damage_bonus_from_supersonic_breakthrough
            .clear();
        self.evolution_damage_bonus_from_supersonic_breakthrough_cap = 0.0;
        self.standing_striker_buff_id = 0;

        self.for_each_stat_mut(|stat| stat.clear());
        self.modify_damage_combat_effect.operation_type = OperationType::Multiplicative;
        self.npc_window = Default::default();
        self.set_damage_window_operations();

        self.critical_hit_rate_cap = DEFAULT_CRITICAL_HIT_RATE_CAP;
        self.observed_critical_tier = None;
        self.critical_damage_rate
            .set_self(DEFAULT_CRITICAL_DAMAGE_RATE, StatSource::Base);
    }

    fn set_damage_window_operations(&mut self) {
        self.domination_damage_rate.operation_type = OperationType::Multiplicative;
        self.broken_bone_damage_rate.operation_type = OperationType::Multiplicative;
        self.npc_action_weakness_damage_rate.operation_type = OperationType::Multiplicative;
        self.target_elemental_damage_taken_rate.operation_type = OperationType::Multiplicative;
        self.stagger_combat_effect_damage_rate.operation_type = OperationType::Multiplicative;
    }

    fn for_each_damage_window_stat_mut<F: FnMut(&mut StatData)>(&mut self, mut f: F) {
        f(&mut self.domination_damage_rate);
        f(&mut self.broken_bone_damage_rate);
        f(&mut self.npc_action_weakness_damage_rate);
        f(&mut self.stagger_combat_effect_damage_rate);
        f(&mut self.target_physical_inc_rate);
        f(&mut self.target_physical_inc_sub_rate_1);
        f(&mut self.target_physical_inc_sub_rate_2);
        f(&mut self.target_magical_inc_rate);
        f(&mut self.target_magical_inc_sub_rate_1);
        f(&mut self.target_magical_inc_sub_rate_2);
        f(&mut self.target_elemental_damage_taken_rate);
    }

    pub fn apply_npc_window(&mut self, window: super::npc_windows::HitWindow) {
        self.npc_window = window;
        self.for_each_damage_window_stat_mut(|stat| stat.clear());
        self.set_damage_window_operations();
        if !window.enabled {
            return;
        }
        if let Some(bonus) = window.domination {
            self.domination_damage_rate.add(
                bonus,
                self.owner_id,
                window.bonus_owner(
                    super::npc_windows::NpcDamageAttribution::DOMINATION,
                    self.owner_id,
                ),
                StatSource::Domination,
            );
        }
        if let Some(bonus) = window.weakness {
            self.add_npc_action_weakness_bonus(bonus, StatSource::NpcWeakness);
        }
    }

    /// The target's damage-taken owner for an NPC-owned bonus: positive bonuses may be
    /// credited to the NPC window; reductions affect the hit without NPC damage credit.
    fn npc_damage_taken_bonus_owner(&self, bonus: f64) -> u64 {
        if bonus > 0.0 {
            self.npc_window.bonus_owner(
                super::npc_windows::NpcDamageAttribution::DAMAGE_TAKEN,
                self.owner_id,
            )
        } else {
            self.owner_id
        }
    }

    pub fn add_npc_action_weakness_bonus(&mut self, bonus: f64, source: StatSource) {
        let owner = self.npc_damage_taken_bonus_owner(bonus);
        let stats_owner_id = self.owner_id;
        self.npc_action_weakness_damage_rate.add_preserving_sign(
            bonus,
            stats_owner_id,
            owner,
            source,
        );
    }

    pub fn add_target_elemental_damage_taken_bonus(&mut self, bonus: f64, source: StatSource) {
        let owner = self.npc_damage_taken_bonus_owner(bonus);
        self.add_target_elemental_damage_taken_bonus_from_source(bonus, owner, source);
    }

    pub fn add_target_elemental_damage_taken_bonus_from_source(
        &mut self,
        bonus: f64,
        value_owner_id: u64,
        source: StatSource,
    ) {
        let stats_owner_id = self.owner_id;
        self.target_elemental_damage_taken_rate.add_preserving_sign(
            bonus,
            stats_owner_id,
            value_owner_id,
            source,
        );
    }

    pub fn is_target_incoming_damage_stat(key_stat: &str) -> bool {
        matches!(
            key_stat,
            "physical_inc_rate"
                | "physical_inc_sub_rate_1"
                | "physical_inc_sub_rate_2"
                | "magical_inc_rate"
                | "magical_inc_sub_rate_1"
                | "magical_inc_sub_rate_2"
        )
    }

    /// An NPC-owned incoming-damage debuff on the target; see `npc_damage_taken_bonus_owner`.
    pub fn add_target_incoming_damage_stat(
        &mut self,
        key_stat: &str,
        bonus: f64,
        source: StatSource,
    ) {
        let owner = self.npc_damage_taken_bonus_owner(bonus);
        self.add_target_incoming_damage_stat_from_source(key_stat, bonus, owner, source);
    }

    /// An incoming-damage debuff on the target credited to `value_owner_id`.
    pub fn add_target_incoming_damage_stat_from_source(
        &mut self,
        key_stat: &str,
        bonus: f64,
        value_owner_id: u64,
        source: StatSource,
    ) {
        let stats_owner_id = self.owner_id;
        self.target_incoming_damage_stat_mut(key_stat)
            .add_preserving_sign(bonus, stats_owner_id, value_owner_id, source);
    }

    fn target_incoming_damage_stat_mut(&mut self, key_stat: &str) -> &mut StatData {
        match key_stat {
            "physical_inc_rate" => &mut self.target_physical_inc_rate,
            "physical_inc_sub_rate_1" => &mut self.target_physical_inc_sub_rate_1,
            "physical_inc_sub_rate_2" => &mut self.target_physical_inc_sub_rate_2,
            "magical_inc_rate" => &mut self.target_magical_inc_rate,
            "magical_inc_sub_rate_1" => &mut self.target_magical_inc_sub_rate_1,
            "magical_inc_sub_rate_2" => &mut self.target_magical_inc_sub_rate_2,
            _ => panic!("{key_stat} is not a target incoming-damage stat."),
        }
    }

    /// The three incoming-damage buckets the hit's damage type selects: (rate, sub rate 1,
    /// sub rate 2). Physical damage is type 0, magical damage type 1.
    fn target_incoming_damage_stats(&self, damage_type: u8) -> Option<[&StatData; 3]> {
        match damage_type {
            0 => Some([
                &self.target_physical_inc_rate,
                &self.target_physical_inc_sub_rate_1,
                &self.target_physical_inc_sub_rate_2,
            ]),
            1 => Some([
                &self.target_magical_inc_rate,
                &self.target_magical_inc_sub_rate_1,
                &self.target_magical_inc_sub_rate_2,
            ]),
            _ => None,
        }
    }

    /// Product of the positive parts of every damage-taken bucket that applies to the hit,
    /// with reductions left in the baseline. Hyper Awakening ignores every bucket.
    pub fn get_npc_damage_taken_positive_multiplier(
        &self,
        is_hyper_awakening: bool,
        damage_type: u8,
    ) -> f64 {
        if is_hyper_awakening {
            return 1.0;
        }
        let mut multiplier = self.npc_action_weakness_damage_rate.positive_multiplier()
            * self
                .target_elemental_damage_taken_rate
                .positive_multiplier();
        if let Some(incoming_stats) = self.target_incoming_damage_stats(damage_type) {
            for stat in incoming_stats {
                multiplier *= stat.positive_multiplier();
            }
        }
        multiplier
    }

    fn apply_damage_window_multipliers(&self, attack_power: StatData, damage_type: u8) -> StatData {
        let mut attack_power = attack_power
            .mad(&self.domination_damage_rate)
            .mad(&self.broken_bone_damage_rate)
            .mad(&self.npc_action_weakness_damage_rate)
            .mad(&self.stagger_combat_effect_damage_rate)
            .mad(&self.target_elemental_damage_taken_rate);
        if let Some(incoming_stats) = self.target_incoming_damage_stats(damage_type) {
            for stat in incoming_stats {
                attack_power = attack_power.mad(stat);
            }
        }
        attack_power
    }

    /// Combined factor of the NPC damage-window stats for a hit of `damage_type`.
    pub fn get_damage_window_multiplier(&self, is_hyper_awakening: bool, damage_type: u8) -> f64 {
        if is_hyper_awakening {
            return 1.0;
        }
        let mut base_value = StatData::default();
        base_value.set_self(1.0, StatSource::Base);
        self.apply_damage_window_multipliers(base_value, damage_type)
            .value()
    }

    pub fn apply_runtime_state(&mut self, runtime_state: RuntimeState) {
        self.runtime_state = runtime_state;
    }

    pub fn capture_runtime_state_snapshot(&self) -> RuntimeState {
        self.runtime_state.clone()
    }

    pub fn apply_runtime_state_snapshot(&mut self, runtime_snapshot: RuntimeState) {
        self.runtime_state = runtime_snapshot;
    }

    pub fn clear_runtime_state(&mut self) {
        self.runtime_state.clear();
    }

    pub fn copy_runtime_state_from(&mut self, source: &Self) {
        self.runtime_state.copy_from(&source.runtime_state);
    }

    pub fn record_skill_start(&mut self, skill_id: u32, timestamp: i64) {
        const DESTROYER_VORTEX_GRAVITY_SKILL_ID: u32 = 18011;
        const DESTROYER_HYPERGRAVITY_BASIC_ATTACK_SKILL_ID: u32 = 18030;

        self.runtime_state.last_skill_start_id = skill_id;
        self.runtime_state.last_skill_start_at_ms = timestamp;
        if skill_id == 0 {
            return;
        }
        self.runtime_state
            .skill_start_identity_gauge_snapshots
            .insert(
                skill_id,
                IdentityGaugeSnapshot {
                    identity_gauge1: self.runtime_state.identity_gauge1,
                    identity_gauge2: self.runtime_state.identity_gauge2,
                    identity_gauge3: self.runtime_state.identity_gauge3,
                },
            );
        if skill_id == DESTROYER_VORTEX_GRAVITY_SKILL_ID
            || skill_id == DESTROYER_HYPERGRAVITY_BASIC_ATTACK_SKILL_ID
        {
            self.runtime_state.destroyer_recent_consumed_cores = 0;
            self.runtime_state.destroyer_recent_consumed_at_ms = 0;
        }
    }

    pub fn record_identity_gauge_change(
        &mut self,
        class_id: u32,
        identity_gauge1: u32,
        identity_gauge2: u32,
        identity_gauge3: u32,
        timestamp: i64,
    ) {
        const DESTROYER_CLASS_ID: u32 = 103;
        const DESTROYER_VORTEX_GRAVITY_SKILL_ID: u32 = 18011;
        const DESTROYER_HYPERGRAVITY_BASIC_ATTACK_SKILL_ID: u32 = 18030;
        const RECENT_DESTROYER_SKILL_START_WINDOW_MS: i64 = 4_000;

        let previous_gauge2 = self.runtime_state.identity_gauge2;
        self.runtime_state.identity_gauge1_prev = self.runtime_state.identity_gauge1;
        self.runtime_state.identity_gauge2_prev = self.runtime_state.identity_gauge2;
        self.runtime_state.identity_gauge3_prev = self.runtime_state.identity_gauge3;
        self.runtime_state.identity_gauge1 = identity_gauge1;
        self.runtime_state.identity_gauge2 = identity_gauge2;
        self.runtime_state.identity_gauge3 = identity_gauge3;
        if class_id != DESTROYER_CLASS_ID {
            return;
        }
        let recent_destroyer_skill = self.runtime_state.last_skill_start_id
            == DESTROYER_VORTEX_GRAVITY_SKILL_ID
            || self.runtime_state.last_skill_start_id
                == DESTROYER_HYPERGRAVITY_BASIC_ATTACK_SKILL_ID;
        if !recent_destroyer_skill
            || timestamp < self.runtime_state.last_skill_start_at_ms
            || timestamp - self.runtime_state.last_skill_start_at_ms
                > RECENT_DESTROYER_SKILL_START_WINDOW_MS
        {
            return;
        }
        if previous_gauge2 <= identity_gauge2 {
            return;
        }
        let consumed_cores = (previous_gauge2 - identity_gauge2) as i32;
        if consumed_cores <= 0 {
            return;
        }
        self.runtime_state.destroyer_recent_consumed_cores = consumed_cores;
        self.runtime_state.destroyer_recent_consumed_at_ms = timestamp;
    }

    pub fn set_identity_stance(&mut self, stance: u8) {
        self.runtime_state.identity_stance = stance;
    }

    pub fn load_from_snapshot(&mut self, snapshot: &InspectSnapshot, owner_id: u64, class_id: u32) {
        let runtime_state = self.capture_runtime_state_snapshot();
        self.clear();
        self.apply_runtime_state_snapshot(runtime_state);
        self.owner_id = owner_id;
        for (stat_id, value) in &snapshot.derived_stats.stat_pairs {
            if let Some(name) = stat_name_from_id(*stat_id) {
                self.add_stat_by_name(&name, *value, owner_id, StatSource::InspectDerived);
            }
        }

        self.ally_attack_power_power.add_self(
            snapshot.derived_stats.ally_attack_power_power,
            StatSource::Inspect,
        );
        self.ally_identity_damage_power.add_self(
            snapshot.derived_stats.ally_identity_damage_power,
            StatSource::Inspect,
        );
        self.ally_brand_power
            .add_self(snapshot.derived_stats.ally_brand_power, StatSource::Inspect);
        for (skill_id, multiplier) in &snapshot
            .derived_stats
            .skill_attack_power_multiplier_by_skill
        {
            *self
                .skill_attack_power_multiplier
                .entry(*skill_id)
                .or_default() += *multiplier;
        }
        for (skill_id, multiplier) in &snapshot
            .derived_stats
            .skill_status_effect_multiplier_by_skill
        {
            *self
                .skill_status_effect_multiplier
                .entry(*skill_id)
                .or_default() += *multiplier;
        }
        for (group_id, multiplier) in &snapshot
            .derived_stats
            .skill_group_status_effect_multiplier_by_group
        {
            *self
                .skill_group_status_effect_multiplier
                .entry(*group_id)
                .or_default() += *multiplier;
        }
        for addon in &snapshot.derived_stats.deferred_addons {
            self.handle_external_addon(addon, owner_id, class_id, StatSource::InspectDeferred);
        }
        for feature in &snapshot.derived_stats.ability_features {
            self.add_identified_ability_feature(
                feature.ability_id,
                &feature.feature_type,
                feature.level,
                &feature.values,
                owner_id,
            );
        }
        self.damage_conversion_type = snapshot.derived_stats.damage_conversion_type;
        self.apply_base_inspect_bonuses();
        self.apply_stat_pair_fallback(&snapshot.stat_pairs);
    }

    pub fn apply_skill_runtime_data(
        &mut self,
        skill_effect_id: u32,
        runtime_data: Option<&SkillRuntimeData>,
    ) {
        let Some(runtime_data) = runtime_data else {
            return;
        };
        self.critical_hit_rate.add_self(
            runtime_data.cached_critical_rate_bonus,
            StatSource::SkillTripods,
        );
        self.critical_damage_rate.add_self(
            runtime_data.cached_critical_hit_damage_bonus,
            StatSource::SkillTripods,
        );
        // atk spd from tripods does not get added to overall atk speed
        // as it would affect ssb ark passive node, but it does not
        // self.attack_speed_rate.add_self(
        //     runtime_data.cached_attack_speed_bonus,
        //     StatSource::SkillTripods,
        // );
        if let Some(value) = runtime_data
            .cached_critical_rate_bonus_per_skill_effect
            .get(&skill_effect_id)
        {
            self.critical_hit_rate
                .add_self(*value, StatSource::SkillTripods);
        }
        if let Some(value) = runtime_data
            .cached_critical_hit_damage_bonus_per_skill_effect
            .get(&skill_effect_id)
        {
            self.critical_damage_rate
                .add_self(*value, StatSource::SkillTripods);
        }
    }

    pub fn apply_dynamic_effects(
        &mut self,
        skill_id: u32,
        skill_real_id: u32,
        skill_effect_id: u32,
        skill_groups: &[u32],
        skill_real_groups: &[u32],
        runtime_data: Option<&SkillRuntimeData>,
        target_entity: Option<&crate::live::entity_tracker::Entity>,
        hit_option: Option<&HitOption>,
        self_effects: &[StatusEffectDetails],
        target_effects: &[StatusEffectDetails],
        eval_tick_ms: i64,
        include_next_skill: bool,
    ) {
        self.evaluate_combat_effects(
            skill_id,
            skill_real_id,
            skill_effect_id,
            skill_groups,
            skill_real_groups,
            runtime_data,
            target_entity,
            hit_option,
            self_effects,
            target_effects,
        );
        let conversion = self.evaluate_addon_skill_features(
            skill_id,
            skill_real_id,
            skill_effect_id,
            skill_groups,
            skill_real_groups,
            runtime_data,
        );
        self.evaluate_addon_ability_features(
            skill_id,
            skill_real_id,
            skill_groups,
            skill_real_groups,
            runtime_data,
            eval_tick_ms,
            include_next_skill,
            conversion,
        );
    }

    pub fn evaluate_dynamic_effects(
        &mut self,
        skill_id: u32,
        skill_real_id: u32,
        skill_effect_id: u32,
        skill_groups: &[u32],
        skill_real_groups: &[u32],
        runtime_data: Option<&SkillRuntimeData>,
        target_entity: Option<&crate::live::entity_tracker::Entity>,
        hit_option: Option<&HitOption>,
        self_effects: &[StatusEffectDetails],
        target_effects: &[StatusEffectDetails],
        eval_tick_ms: i64,
    ) {
        self.apply_dynamic_effects(
            skill_id,
            skill_real_id,
            skill_effect_id,
            skill_groups,
            skill_real_groups,
            runtime_data,
            target_entity,
            hit_option,
            self_effects,
            target_effects,
            eval_tick_ms,
            true,
        );
    }

    pub fn add_stat_from_source(
        &mut self,
        name: &str,
        stat_value: i64,
        owner_id: u64,
        source: StatSource,
    ) {
        self.add_stat_by_name_with_priority(
            name,
            stat_value,
            owner_id,
            source,
            STAT_PRIORITY_DEFAULT,
        );
    }

    pub fn add_stat_from_source_with_priority(
        &mut self,
        name: &str,
        stat_value: i64,
        owner_id: u64,
        source: StatSource,
        source_priority: i32,
    ) {
        self.add_stat_by_name_with_priority(name, stat_value, owner_id, source, source_priority);
    }

    pub fn add_stat(&mut self, name: &str, stat_value: i64, owner_id: u64, source: StatSource) {
        self.add_stat_by_name_with_priority(
            name,
            stat_value,
            owner_id,
            source,
            STAT_PRIORITY_DEFAULT,
        );
    }

    pub fn add_value(
        &mut self,
        stat_data: &mut StatData,
        value: f64,
        owner_id: u64,
        source: StatSource,
    ) {
        stat_data.add(value, self.owner_id, owner_id, source);
    }

    pub fn add_value_with_priority(
        &mut self,
        stat_data: &mut StatData,
        value: f64,
        owner_id: u64,
        source: StatSource,
        source_priority: i32,
    ) {
        stat_data.add_with_priority(value, self.owner_id, owner_id, source, source_priority);
    }

    pub fn add_combat_effect_from_id(
        &mut self,
        combat_effect_id: u32,
        owner_id: u64,
        source: StatSource,
    ) {
        if let Some(combat_effect) = COMBAT_EFFECT_DATA.get(&(combat_effect_id as i32)) {
            for effect in &combat_effect.effects {
                self.active_combat_effects.push(ActiveCombatEffect {
                    combat_effect_id,
                    effect: Arc::new(effect.clone()),
                    owner_id,
                    source: source.clone(),
                });
            }
            Self::sort_active_combat_effects(&mut self.active_combat_effects);
        }
    }

    pub fn add_combat_effect(&mut self, combat_effect_id: u32, owner_id: u64, source: StatSource) {
        self.add_combat_effect_from_id(combat_effect_id, owner_id, source);
    }

    pub fn handle_combat_effect(
        &mut self,
        combat_effect_id: u32,
        owner_id: u64,
        source: StatSource,
    ) {
        self.add_combat_effect_from_id(combat_effect_id, owner_id, source);
    }

    pub fn add_attack_power_amplify_multiplier(
        &mut self,
        value: f64,
        owner_id: u64,
        source: StatSource,
    ) {
        self.add_attack_power_amplify_multiplier_with_priority(
            value,
            owner_id,
            source,
            STAT_PRIORITY_DEFAULT,
        );
    }

    pub fn add_attack_power_amplify_multiplier_with_priority(
        &mut self,
        value: f64,
        owner_id: u64,
        source: StatSource,
        source_priority: i32,
    ) {
        self.ally_attack_power_power.add_with_priority(
            value,
            self.owner_id,
            owner_id,
            source,
            source_priority,
        );
    }

    pub fn add_external_addon_from_source(
        &mut self,
        addon_type: &str,
        stat_type: &str,
        key_index: u32,
        key_value: i64,
        owner_id: u64,
        class_id: u32,
        source: StatSource,
    ) {
        self.add_external_addon_from_source_with_priority(
            addon_type,
            stat_type,
            key_index,
            key_value,
            owner_id,
            class_id,
            source,
            STAT_PRIORITY_DEFAULT,
        );
    }

    pub fn add_external_addon_from_source_with_priority(
        &mut self,
        addon_type: &str,
        stat_type: &str,
        key_index: u32,
        key_value: i64,
        owner_id: u64,
        class_id: u32,
        source: StatSource,
        source_priority: i32,
    ) {
        let addon = crate::models::ExternalResourceAddon {
            addon_type: addon_type.to_string(),
            stat_type: stat_type.to_string(),
            key_index,
            key_value,
            ..Default::default()
        };
        self.handle_external_addon_with_priority(
            &addon,
            owner_id,
            class_id,
            source,
            source_priority,
        );
    }

    pub fn handle_addon(
        &mut self,
        addon: &crate::models::ExternalResourceAddon,
        owner_id: u64,
        class_id: u32,
        source: StatSource,
    ) {
        self.handle_external_addon(addon, owner_id, class_id, source);
    }

    pub fn add_ability_feature(
        &mut self,
        feature_type: &str,
        level: u32,
        values: &[i64],
        owner_id: u64,
    ) {
        self.add_identified_ability_feature(0, feature_type, level, values, owner_id);
    }

    pub fn add_identified_ability_feature(
        &mut self,
        ability_id: u32,
        feature_type: &str,
        level: u32,
        values: &[i64],
        owner_id: u64,
    ) {
        assert!(
            ability_id != 0 || !super::next_skill::is_feature(feature_type),
            "next skill ability needs an id"
        );
        let normalized = normalize_feature_type(feature_type);
        if let Some(existing) = self.active_ability_features.iter_mut().find(|feature| {
            if ability_id == 0 {
                feature.ability_id == 0
                    && normalize_feature_type(&feature.feature_type) == normalized
            } else {
                feature.ability_id == ability_id
            }
        }) {
            if level > existing.level {
                existing.feature_type = feature_type.to_string();
                existing.level = level;
                existing.values = values.to_vec();
                existing.owner_id = owner_id;
                Self::sort_active_ability_features(&mut self.active_ability_features);
            }
            return;
        }
        self.active_ability_features.push(AbilityFeatureState {
            ability_id,
            feature_type: feature_type.to_string(),
            level,
            values: values.to_vec(),
            owner_id,
        });
        Self::sort_active_ability_features(&mut self.active_ability_features);
    }

    pub fn add_addon_skill_feature(&mut self, feature_id: u32, owner_id: u64) {
        self.active_addon_skill_features
            .push(ActiveAddonSkillFeature {
                feature_id,
                owner_id,
            });
        Self::sort_active_addon_skill_features(&mut self.active_addon_skill_features);
    }

    fn evaluate_combat_effects(
        &mut self,
        skill_id: u32,
        skill_real_id: u32,
        skill_effect_id: u32,
        skill_groups: &[u32],
        skill_real_groups: &[u32],
        runtime_data: Option<&SkillRuntimeData>,
        target_entity: Option<&crate::live::entity_tracker::Entity>,
        hit_option: Option<&HitOption>,
        self_effects: &[StatusEffectDetails],
        target_effects: &[StatusEffectDetails],
    ) {
        let mut active_effects = self.active_combat_effects.clone();
        if let Some(runtime_data) = runtime_data {
            for (effect_skill_effect_id, effect_ids) in &runtime_data.added_chain_combat_effects {
                if *effect_skill_effect_id != 0 && *effect_skill_effect_id != skill_effect_id {
                    continue;
                }
                for effect_id in effect_ids {
                    if let Some(combat_effect) = COMBAT_EFFECT_DATA.get(&(*effect_id as i32)) {
                        for effect in &combat_effect.effects {
                            active_effects.push(ActiveCombatEffect {
                                combat_effect_id: *effect_id,
                                effect: Arc::new(effect.clone()),
                                owner_id: self.owner_id,
                                source: StatSource::SkillTripods,
                            });
                        }
                    }
                }
            }

            for (effect_skill_effect_id, changes) in &runtime_data.changed_combat_effects {
                if *effect_skill_effect_id != 0 && *effect_skill_effect_id != skill_effect_id {
                    continue;
                }
                for active in &mut active_effects {
                    for change in changes {
                        if change.combat_effect_id != active.combat_effect_id {
                            continue;
                        }
                        for action in &mut Arc::make_mut(&mut active.effect).actions {
                            let changed_count = usize::min(change.values.len(), action.args.len());
                            for index in 0..changed_count {
                                if change.relative {
                                    action.args[index] = (action.args[index] as f64
                                        * (1.0 + (change.values[index] as f64 * 0.01)))
                                        as i32;
                                } else {
                                    action.args[index] += change.values[index] as i32;
                                }
                            }
                        }
                    }
                }
            }
        }
        Self::sort_active_combat_effects(&mut active_effects);

        for active in active_effects {
            if runtime_data.is_some_and(|runtime| {
                runtime
                    .removed_chain_combat_effects
                    .contains(&active.combat_effect_id)
            }) {
                continue;
            }
            if !self.combat_effect_conditions_satisfied(
                &active.effect.conditions,
                skill_id,
                skill_real_id,
                skill_effect_id,
                skill_groups,
                skill_real_groups,
                runtime_data,
                target_entity,
                hit_option,
                self_effects,
                target_effects,
            ) {
                continue;
            }
            let target_stagger = active.effect.conditions.iter().any(|condition| {
                condition.actor_type == "target"
                    && super::npc_windows::is_stagger_condition(
                        &condition.condition_type,
                        condition.arg,
                    )
            });
            let owner_id = if target_stagger {
                self.npc_window.bonus_owner(
                    super::npc_windows::NpcDamageAttribution::COMBAT_EFFECTS,
                    active.owner_id,
                )
            } else {
                active.owner_id
            };
            for action in &active.effect.actions {
                if target_stagger && action.action_type == "modify_damage" {
                    if let Some(value) = action.args.first() {
                        self.stagger_combat_effect_damage_rate.add(
                            *value as f64 / 10000.0,
                            self.owner_id,
                            owner_id,
                            active.source.clone(),
                        );
                    }
                } else {
                    self.evaluate_combat_effect_action(action, owner_id, active.source.clone());
                }
            }
        }
    }

    fn combat_effect_conditions_satisfied(
        &self,
        conditions: &[CombatEffectCondition],
        skill_id: u32,
        skill_real_id: u32,
        skill_effect_id: u32,
        skill_groups: &[u32],
        skill_real_groups: &[u32],
        runtime_data: Option<&SkillRuntimeData>,
        target_entity: Option<&crate::live::entity_tracker::Entity>,
        hit_option: Option<&HitOption>,
        self_effects: &[StatusEffectDetails],
        target_effects: &[StatusEffectDetails],
    ) -> bool {
        let identity_category = self.resolve_skill_identity_category(skill_id, runtime_data);
        let identity_category_real =
            self.resolve_skill_identity_category(skill_real_id, runtime_data);
        let has_identity_gauge_runtime_state = self.has_reliable_identity_gauge_runtime_state();
        for condition in conditions {
            let satisfied = match condition.condition_type.as_str() {
                "current_skill" => {
                    skill_id == condition.arg as u32 || skill_real_id == condition.arg as u32
                }
                "current_skill_group" => {
                    let group_id = condition.arg as u32;
                    skill_groups.contains(&group_id) || skill_real_groups.contains(&group_id)
                }
                "skill_identity_category" => {
                    let target = condition.arg.to_string();
                    identity_category
                        .as_deref()
                        .is_some_and(|category| identity_category_matches(category, &target))
                        || identity_category_real
                            .as_deref()
                            .is_some_and(|category| identity_category_matches(category, &target))
                }
                "identity_stance" => self.runtime_state.identity_stance == condition.arg as u8,
                "identity_element_value_less" => {
                    if !has_identity_gauge_runtime_state {
                        true
                    } else {
                        let max_identity_percent = condition.arg as f64 / 1000.0;
                        (self
                            .try_get_skill_start_identity_gauge_snapshot(
                                skill_id,
                                skill_real_id,
                                runtime_data,
                            )
                            .map(|snapshot| snapshot.identity_gauge1)
                            .unwrap_or(self.runtime_state.identity_gauge1)
                            as f64
                            / 10000.0)
                            < max_identity_percent
                    }
                }
                "identity_element_value" => {
                    if !has_identity_gauge_runtime_state {
                        true
                    } else {
                        self.get_identity_element_value(skill_id, skill_real_id, runtime_data)
                            .is_some_and(|value| value == condition.arg)
                    }
                }
                "directional_attack" => hit_option.is_some_and(|option| match condition.arg {
                    1 => matches!(option, HitOption::BACK_ATTACK),
                    2 => matches!(option, HitOption::FRONTAL_ATTACK),
                    3 => matches!(option, HitOption::FLANK_ATTACK),
                    _ => false,
                }),
                "skill_effect_id" => skill_effect_id == condition.arg as u32,
                "not_skill_effect_id" => skill_effect_id != condition.arg as u32,
                "status_effect_on" => match condition.actor_type.as_str() {
                    "self" => self_effects
                        .iter()
                        .any(|effect| effect.status_effect_id == condition.arg as u32),
                    "target" => target_effects
                        .iter()
                        .any(|effect| effect.status_effect_id == condition.arg as u32),
                    _ => false,
                },
                "directional_skill_effect" => {
                    self.effective_directional_mask_for_hit(skill_id, skill_real_id, runtime_data)
                        != 0
                }
                "npc_grade_greater" | "abnormal_move_immune" => true,
                "hp_less" => {
                    if condition.actor_type.eq_ignore_ascii_case("target") {
                        false
                    } else {
                        self.runtime_state.max_hp > 0
                            && (self.runtime_state.current_hp as f64
                                / self.runtime_state.max_hp as f64)
                                < condition.arg as f64
                    }
                }
                "npc_grade_less" => target_entity
                    .and_then(|entity| Self::npc_grade_rank(&entity.grade))
                    .is_some_and(|grade| grade < condition.arg),
                "npc_id" => {
                    target_entity.is_some_and(|target| target.npc_id == condition.arg as u32)
                }
                "abnormal_move" | "abnormal_move_all" | "abnormal_move_status_all" => {
                    self.npc_window.enabled
                        && super::npc_windows::is_stagger_condition(
                            &condition.condition_type,
                            condition.arg,
                        )
                        && match condition.actor_type.as_str() {
                            "target" => {
                                self.npc_window.target_stagger == super::npc_windows::Signal::Active
                            }
                            "self" => {
                                self.npc_window.self_stagger == super::npc_windows::Signal::Active
                            }
                            _ => false,
                        }
                }
                "abnormal_status" => false,
                _ => true,
            };
            if !satisfied {
                return false;
            }
        }
        true
    }

    fn evaluate_combat_effect_action(
        &mut self,
        action: &CombatEffectAction,
        owner_id: u64,
        source: StatSource,
    ) {
        let Some(value) = action.args.first().copied() else {
            return;
        };
        match action.action_type.as_str() {
            "modify_critical_multiplier" => self.critical_damage_rate.add(
                value as f64 / 10000.0,
                self.owner_id,
                owner_id,
                source,
            ),
            "modify_critical_ratio" => {
                self.critical_hit_rate
                    .add(value as f64 / 10000.0, self.owner_id, owner_id, source)
            }
            "modify_damage_when_critical" => self.critical_damage_rate_2.add(
                value as f64 / 10000.0,
                self.owner_id,
                owner_id,
                source,
            ),
            "modify_evolution_damage_multiplier" => {
                self.evolution_damage
                    .add(value as f64 / 10000.0, self.owner_id, owner_id, source)
            }
            "modify_damage" => {
                self.modify_damage_combat_effect.add(
                    value as f64 / 10000.0,
                    self.owner_id,
                    owner_id,
                    source,
                );
            }
            _ => {}
        }
    }

    fn evaluate_addon_skill_features(
        &mut self,
        skill_id: u32,
        skill_real_id: u32,
        skill_effect_id: u32,
        skill_groups: &[u32],
        skill_real_groups: &[u32],
        runtime_data: Option<&SkillRuntimeData>,
    ) -> Option<f64> {
        let mut conversion = runtime_data.and_then(|runtime| {
            let rates = &runtime.forced_crit_conversion_by_effect;
            rates
                .get(&skill_effect_id)
                .or_else(|| rates.get(&0))
                .copied()
        });
        for active in self.active_addon_skill_features_for_hit(runtime_data) {
            let Some(feature) = EXTERNAL_ADDON_SKILL_FEATURE_DATA.get(&active.feature_id) else {
                continue;
            };
            for row in &feature.rows {
                if !Self::addon_row_applies_to_hit(
                    row,
                    skill_id,
                    skill_real_id,
                    skill_groups,
                    skill_real_groups,
                    runtime_data,
                ) {
                    continue;
                }
                if row.feature_type == "change_forced_critical" {
                    if !row.target_mode_type.eq_ignore_ascii_case("b")
                        && let Some((effect, rate)) = forced_crit_conversion(&row.parameters)
                        && (effect == 0 || effect == skill_effect_id)
                    {
                        conversion = Some(rate);
                    }
                } else {
                    self.apply_addon_skill_feature(row, active.owner_id);
                }
            }
        }
        conversion
    }

    fn active_addon_skill_features_for_hit(
        &self,
        runtime_data: Option<&SkillRuntimeData>,
    ) -> Vec<ActiveAddonSkillFeature> {
        let mut active_features = self.active_addon_skill_features.clone();
        if let Some(runtime_data) = runtime_data {
            for feature_id in &runtime_data.addon_skill_feature_ids {
                active_features.push(ActiveAddonSkillFeature {
                    feature_id: *feature_id,
                    owner_id: self.owner_id,
                });
            }
        }
        active_features
    }

    fn addon_row_targets_skill(
        row: &crate::models::ExternalAddonSkillFeatureRow,
        skill_id: u32,
        skill_groups: &[u32],
    ) -> bool {
        if row.skill_id != 0 {
            row.skill_id == skill_id
        } else if row.skill_group_id != 0 {
            skill_groups.contains(&row.skill_group_id)
        } else {
            true
        }
    }

    fn addon_row_applies_to_hit(
        row: &crate::models::ExternalAddonSkillFeatureRow,
        skill_id: u32,
        skill_real_id: u32,
        skill_groups: &[u32],
        skill_real_groups: &[u32],
        runtime_data: Option<&SkillRuntimeData>,
    ) -> bool {
        if row.skill_tier_index == 0 {
            return Self::addon_row_targets_skill(row, skill_real_id, skill_real_groups)
                || Self::addon_row_targets_skill(row, skill_id, skill_groups);
        }

        runtime_data.is_some_and(|runtime| {
            runtime.selected_tripod_keys.contains(&row.skill_tier_index)
                && Self::addon_row_targets_skill(row, skill_real_id, skill_real_groups)
        })
    }

    /// Returns a skill's directional mask after its selected tripod and every applicable addon
    /// row. Addon rows are applied in authored order, so an explicit zero mask removes eligibility.
    pub fn effective_directional_mask(
        &self,
        skill_id: u32,
        runtime_skill_id: u32,
        runtime_data: Option<&SkillRuntimeData>,
    ) -> i32 {
        let skill_groups = SKILL_DATA
            .get(&skill_id)
            .and_then(|skill| skill.groups.as_deref())
            .unwrap_or(&[]);
        let mut mask = SKILL_DATA
            .get(&skill_id)
            .map(|skill| skill.directional_mask)
            .unwrap_or_default();
        if skill_id == runtime_skill_id
            && let Some(runtime_mask) =
                runtime_data.and_then(|runtime| runtime.cached_directional_mask)
        {
            mask = runtime_mask;
        }

        for active in self.active_addon_skill_features_for_hit(runtime_data) {
            let Some(feature) = EXTERNAL_ADDON_SKILL_FEATURE_DATA.get(&active.feature_id) else {
                continue;
            };
            for row in &feature.rows {
                if row.feature_type == "change_attack_mask"
                    && (row.skill_tier_index == 0
                        || (skill_id == runtime_skill_id
                            && runtime_data.is_some_and(|runtime| {
                                runtime.selected_tripod_keys.contains(&row.skill_tier_index)
                            })))
                    && Self::addon_row_targets_skill(row, skill_id, skill_groups)
                {
                    // The exporter trims trailing zeroes, so an explicit mask 0 is either [] or
                    // [effect id].
                    mask = row.parameters.get(1).copied().unwrap_or_default() as i32;
                }
            }
        }
        mask
    }

    /// Combines the packet skill and its resolved skill after applying only the resolved skill's
    /// runtime tripod data to the skill that owns it.
    pub fn effective_directional_mask_for_hit(
        &self,
        skill_id: u32,
        skill_real_id: u32,
        runtime_data: Option<&SkillRuntimeData>,
    ) -> i32 {
        let mask = self.effective_directional_mask(skill_id, skill_real_id, runtime_data);
        if skill_real_id == skill_id {
            mask
        } else {
            mask | self.effective_directional_mask(skill_real_id, skill_real_id, runtime_data)
        }
    }

    fn apply_addon_skill_feature(
        &mut self,
        feature: &crate::models::ExternalAddonSkillFeatureRow,
        owner_id: u64,
    ) {
        match feature.feature_type.as_str() {
            "change_dam_critical_rate" => {
                if feature.parameters.len() > 1
                    && feature.parameter_type.eq_ignore_ascii_case("absolute")
                {
                    self.critical_hit_rate.add(
                        feature.parameters[1] as f64 / 10000.0,
                        self.owner_id,
                        owner_id,
                        StatSource::SkillTripods,
                    );
                }
            }
            "change_dam_critical" => {
                if feature.parameters.len() > 1
                    && (feature.parameter_type.eq_ignore_ascii_case("absolute")
                        || feature.parameter_type.eq_ignore_ascii_case("relative"))
                {
                    self.critical_damage_rate.add(
                        feature.parameters[1] as f64 / 10000.0,
                        self.owner_id,
                        owner_id,
                        StatSource::SkillTripods,
                    );
                }
            }
            "change_attack_stage_speed" => {
                // Casting speed, not character attack speed. It must not feed Raid Captain or
                // Supersonic Breakthrough, matching the ordinary tripod path.
            }
            "change_attack_mask" => {}
            _ => {}
        }
    }

    pub(super) fn passive_flat_evolution(&self, node_id: u32, feature_type: &str) -> Option<f64> {
        let feature = self
            .active_ability_features
            .iter()
            .find(|f| normalize_feature_type(&f.feature_type) == feature_type)?;
        let level = crate::data::EXTERNAL_ARK_PASSIVE_DATA
            .get(&node_id)?
            .levels
            .get(&feature.level)?;
        let flat = level
            .addons
            .iter()
            .find(|a| a.addon_type == "stat" && a.stat_type == "evolution_dam_rate")?;
        Some(flat.key_value as f64 / 10000.0)
    }

    /// The flat evolution stat belongs to the passive, while the cap and conversion belong to its ability.
    pub(super) fn without_blunt_thorn(&self) -> Option<impl Fn(&mut Self)> {
        const BLUNT_THORN_NODE: u32 = 1040100;
        let flat = self.passive_flat_evolution(BLUNT_THORN_NODE, "blocky_thorn")?;
        Some(move |stats: &mut Self| {
            stats
                .active_ability_features
                .retain(|f| normalize_feature_type(&f.feature_type) != "blocky_thorn");
            stats.evolution_damage.add_self(-flat, StatSource::StatDiff);
        })
    }

    fn evaluate_addon_ability_features(
        &mut self,
        skill_id: u32,
        skill_real_id: u32,
        skill_groups: &[u32],
        skill_real_groups: &[u32],
        runtime_data: Option<&SkillRuntimeData>,
        eval_tick_ms: i64,
        include_next_skill: bool,
        forced_crit_conversion: Option<f64>,
    ) {
        let skill_identity_category = self.resolve_skill_identity_category(skill_id, runtime_data);
        let skill_real_identity_category =
            self.resolve_skill_identity_category(skill_real_id, runtime_data);
        let skill_level = runtime_data
            .map(|runtime| runtime.skill_level.max(1))
            .unwrap_or(1) as u32;
        let mut critical_rate_cap_over_to_evo_damage_multiplier = 0.0f64;
        let mut critical_rate_cap_over_to_damage_multiplier_cap = 0.0f64;
        let mut critical_hit_to_damage_rates = Vec::<(f64, StatSource)>::new();
        let matches_skill_or_real_id =
            |target_skill_id: u32| skill_id == target_skill_id || skill_real_id == target_skill_id;
        let matches_skill_or_real_group = |target_group_id: u32| {
            skill_groups.contains(&target_group_id) || skill_real_groups.contains(&target_group_id)
        };
        let matches_identity_category = |expected: &[&str]| {
            skill_identity_category.as_deref().is_some_and(|category| {
                expected
                    .iter()
                    .any(|expected| identity_category_matches(category, expected))
            }) || skill_real_identity_category
                .as_deref()
                .is_some_and(|category| {
                    expected
                        .iter()
                        .any(|expected| identity_category_matches(category, expected))
                })
        };

        for active in self.active_ability_features.clone() {
            if include_next_skill
                && super::next_skill::is_feature(&active.feature_type)
                && let Some(definition) = super::next_skill::definition_index()
                    .and_then(|index| index.definitions.get(&(active.ability_id, active.level)))
                && self
                    .runtime_state
                    .next_skill
                    .has_cast(definition.key, skill_id, skill_real_id)
            {
                let source = StatSource::Ability(active.ability_id);
                self.critical_hit_rate.add(
                    definition.critical_rate as f64 / 10000.0,
                    self.owner_id,
                    active.owner_id,
                    source.clone(),
                );
                self.skill_damage_rate.add(
                    definition.damage_rate as f64 / 10000.0,
                    self.owner_id,
                    active.owner_id,
                    source,
                );
            }
            match normalize_feature_type(&active.feature_type) {
                "matt_critical" => {
                    if active.values.len() > 2 {
                        self.critical_damage_rate.add(
                            active.values[2] as f64 / 10000.0,
                            self.owner_id,
                            active.owner_id,
                            StatSource::AbilityFeature(active.feature_type.clone()),
                        );
                    }
                }
                "dagger_critical" => {
                    for (name, value) in precise_dagger_stats(&active.values) {
                        self.add_stat_by_name(
                            name,
                            value,
                            active.owner_id,
                            StatSource::AbilityFeature(active.feature_type.clone()),
                        );
                    }
                }
                "spirit_absorption" => {
                    if let Some(value) = active.values.first() {
                        let rate = *value as f64 / 10000.0;
                        self.move_speed_rate.add(
                            rate,
                            self.owner_id,
                            active.owner_id,
                            StatSource::AbilityFeature(active.feature_type.clone()),
                        );
                        self.attack_speed_rate.add(
                            rate,
                            self.owner_id,
                            active.owner_id,
                            StatSource::AbilityFeature(active.feature_type.clone()),
                        );
                    }
                }
                "gravity_glove" => {
                    if let Some(value) = active.values.first() {
                        self.attack_speed_rate.add(
                            -(*value as f64 / 10000.0),
                            self.owner_id,
                            active.owner_id,
                            StatSource::AbilityFeature(active.feature_type.clone()),
                        );
                    }
                }
                "blocky_thorn" => {
                    if active.values.len() > 2 {
                        self.critical_hit_rate_cap = active.values[0] as f64 / 10000.0;
                        critical_rate_cap_over_to_evo_damage_multiplier =
                            active.values[1] as f64 / 10000.0;
                        critical_rate_cap_over_to_damage_multiplier_cap =
                            active.values[2] as f64 / 10000.0;
                        self.has_blunt_thorn = true;
                    }
                }
                "identity_soul_eater_tricall" => {
                    if let Some(value) = active.values.first() {
                        self.critical_hit_rate.add(
                            *value as f64 / 10000.0,
                            self.owner_id,
                            active.owner_id,
                            StatSource::AbilityFeature(active.feature_type.clone()),
                        );
                    }
                }
                "identity_summoner_senior" => {
                    if matches_identity_category(&[
                        "26",
                        "27",
                        "summoner_normal",
                        "summoner_ancient",
                    ]) && active.values.len() > 2
                    {
                        self.critical_hit_rate.add(
                            active.values[2] as f64 / 10000.0,
                            self.owner_id,
                            active.owner_id,
                            StatSource::AbilityFeature(active.feature_type.clone()),
                        );
                    }
                }
                "identity_hawkeye_secondcolleague" => {
                    if matches_identity_category(&["25", "hawkeye_summon"])
                        && !active.values.is_empty()
                    {
                        self.critical_hit_rate.add(
                            active.values[0] as f64 / 10000.0,
                            self.owner_id,
                            active.owner_id,
                            StatSource::AbilityFeature(active.feature_type.clone()),
                        );
                    }
                }
                "identity_infighter_male_sura" => {
                    if (matches_skill_or_real_id(47020) || matches_skill_or_real_group(36000))
                        && active.values.len() > 2
                    {
                        critical_hit_to_damage_rates.push((
                            active.values[2] as f64 / 10000.0,
                            StatSource::AbilityFeature(active.feature_type.clone()),
                        ));
                    }
                }
                "identity_infighter_male_dusk" => {
                    if skill_id == 47950 {
                        self.critical_hit_rate.add(
                            0.15,
                            self.owner_id,
                            active.owner_id,
                            StatSource::AbilityFeature(active.feature_type.clone()),
                        );
                    }
                    if active.values.len() > 5 && skill_id == active.values[5] as u32 {
                        self.critical_hit_rate.add(
                            0.15,
                            self.owner_id,
                            active.owner_id,
                            StatSource::AbilityFeature(active.feature_type.clone()),
                        );
                    }
                }
                "identity_weather_artist_storm" => {
                    if active.values.len() > 4 {
                        let atk_speed_to_crit_dmg_percent = active.values[3] as f64 / 10000.0;
                        let move_speed_to_crit_rate_percent = active.values[4] as f64 / 10000.0;
                        self.add_to_composite_stat_with_function(
                            &self.move_speed_rate.clone(),
                            MOVE_SPEED_ATTACK_SPEED_CAP,
                            1000.0,
                            move_speed_to_crit_rate_percent,
                            StatSource::AbilityFeature(active.feature_type.clone()),
                            CompositeTarget::CriticalRate,
                            CompositeOwnership::ForceSelf,
                        );
                        self.add_to_composite_stat_with_function(
                            &self.attack_speed_rate.clone(),
                            MOVE_SPEED_ATTACK_SPEED_CAP,
                            1000.0,
                            atk_speed_to_crit_dmg_percent,
                            StatSource::AbilityFeature(active.feature_type.clone()),
                            CompositeTarget::CriticalDamage,
                            CompositeOwnership::ForceSelf,
                        );
                    }
                }
                "mana_incinerator" => {
                    if active.values.len() > 2 {
                        let cap_evo_dmg = active.values[2] as f64 / 10000.0;
                        let mana_cost_to_evo_dmg = active.values[1] as f64 / 10000.0;
                        let mana_per_point = active.values[0].max(1) as i32;
                        let mana_cost = SKILL_DATA
                            .get(&skill_real_id)
                            .and_then(|skill| skill.levels.get(&skill_level))
                            .or_else(|| {
                                SKILL_DATA
                                    .get(&skill_id)
                                    .and_then(|skill| skill.levels.get(&skill_level))
                            })
                            .map(|level| level.mana_cost)
                            .unwrap_or_default();
                        let bonus_evo_dmg = ((mana_cost / mana_per_point) as f64
                            * mana_cost_to_evo_dmg)
                            .min(cap_evo_dmg);
                        self.evolution_damage.add(
                            bonus_evo_dmg,
                            self.owner_id,
                            active.owner_id,
                            StatSource::AbilityFeature(active.feature_type.clone()),
                        );
                    }
                }
                "sonic_boom" => {
                    if active.values.len() > 3 {
                        let default_percent = active.values[0] as f64 / 10000.0;
                        let over_cap_bonus = active.values[1] as f64 / 10000.0;
                        let over_cap_percent = active.values[2] as f64 / 10000.0;
                        let cap_evo_dmg = active.values[3] as f64 / 10000.0;
                        self.evolution_damage_bonus_from_supersonic_breakthrough_cap = cap_evo_dmg;
                        let move_speed_bonus = self.move_speed_rate.value();
                        let attack_speed_bonus = self.attack_speed_rate.value();
                        let mut local_evo_dmg = StatData::default();
                        let base_bonus = ((move_speed_bonus.min(MOVE_SPEED_ATTACK_SPEED_CAP)
                            + attack_speed_bonus.min(MOVE_SPEED_ATTACK_SPEED_CAP))
                            * default_percent)
                            .max(0.0);
                        local_evo_dmg.add_self(
                            base_bonus,
                            StatSource::AbilityFeature(active.feature_type.clone()),
                        );
                        if move_speed_bonus > MOVE_SPEED_ATTACK_SPEED_CAP
                            && attack_speed_bonus > MOVE_SPEED_ATTACK_SPEED_CAP
                        {
                            local_evo_dmg.add_self(
                                over_cap_bonus,
                                StatSource::AbilityFeature(active.feature_type.clone()),
                            );
                            let mut attack_speed_accumulator = 0.0;
                            let attack_speed_evo_left = cap_evo_dmg - local_evo_dmg.value();
                            Self::add_self_to_stat_with_function(
                                &mut local_evo_dmg,
                                &self.attack_speed_rate,
                                1000.0,
                                attack_speed_evo_left,
                                |value| {
                                    attack_speed_accumulator += value;
                                    if attack_speed_accumulator > MOVE_SPEED_ATTACK_SPEED_CAP {
                                        (attack_speed_accumulator - MOVE_SPEED_ATTACK_SPEED_CAP)
                                            .min(value)
                                            * over_cap_percent
                                    } else {
                                        0.0
                                    }
                                },
                                StatSource::AbilityFeature(active.feature_type.clone()),
                            );
                            let mut move_speed_accumulator = 0.0;
                            let move_speed_evo_left = cap_evo_dmg - local_evo_dmg.value();
                            Self::add_self_to_stat_with_function(
                                &mut local_evo_dmg,
                                &self.move_speed_rate,
                                1000.0,
                                move_speed_evo_left,
                                |value| {
                                    move_speed_accumulator += value;
                                    if move_speed_accumulator > MOVE_SPEED_ATTACK_SPEED_CAP {
                                        (move_speed_accumulator - MOVE_SPEED_ATTACK_SPEED_CAP)
                                            .min(value)
                                            * over_cap_percent
                                    } else {
                                        0.0
                                    }
                                },
                                StatSource::AbilityFeature(active.feature_type.clone()),
                            );
                        }
                        self.evolution_damage = self.evolution_damage.added(&local_evo_dmg);
                        self.evolution_damage_bonus_from_supersonic_breakthrough = local_evo_dmg;
                    }
                }
                "standing_striker" => {
                    if let Some(value) = active.values.first() {
                        self.standing_striker_buff_id = *value as u32;
                    }
                }
                "broken_bone" => {
                    if self.npc_window.enabled
                        && self.npc_window.target_stagger == super::npc_windows::Signal::Active
                        && let Some(value) = active.values.first()
                    {
                        self.broken_bone_damage_rate.add(
                            *value as f64 / 10000.0,
                            self.owner_id,
                            self.npc_window.bonus_owner(
                                super::npc_windows::NpcDamageAttribution::BROKEN_BONE,
                                self.owner_id,
                            ),
                            StatSource::AbilityFeature(active.feature_type.clone()),
                        );
                    }
                }
                "troop_leader" => {
                    if let Some(value) = active.values.first() {
                        self.add_to_composite_stat_with_function(
                            &self.move_speed_rate.clone(),
                            MOVE_SPEED_ATTACK_SPEED_CAP,
                            1000.0,
                            *value as f64 / 10000.0,
                            StatSource::AbilityFeature(active.feature_type.clone()),
                            CompositeTarget::MoveSpeedDamage,
                            CompositeOwnership::ForceSelf,
                        );
                    }
                }
                "identity_warlord_lonely_knight" => {
                    if matches_identity_category(&["41", "warlord_lance"])
                        && active.values.len() > 4
                    {
                        critical_hit_to_damage_rates.push((
                            active.values[4] as f64 / 10000.0,
                            StatSource::AbilityFeature(active.feature_type.clone()),
                        ));
                    }
                }
                "identity_holyknight_female_radiant" => {
                    if active.values.len() > 7 {
                        critical_hit_to_damage_rates.push((
                            active.values[7] as f64 / 10000.0,
                            StatSource::AbilityFeature(format!(
                                "{}.AllDamage",
                                active.feature_type
                            )),
                        ));
                    }
                    if matches_identity_category(&["71", "holyknight_female_identity_x"])
                        && active.values.len() > 2
                    {
                        critical_hit_to_damage_rates.push((
                            active.values[2] as f64 / 10000.0,
                            StatSource::AbilityFeature(format!(
                                "{}.FinalSplendor",
                                active.feature_type
                            )),
                        ));
                    }
                }
                "identity_lancemaster_climax" => {}
                "identity_destroyer_angry_hammer" => {
                    if matches_identity_category(&[
                        DESTROYER_RELEASE_IDENTITY_CATEGORY_ID,
                        DESTROYER_RELEASE_IDENTITY_CATEGORY,
                    ]) && active.values.len() > 1
                    {
                        let consumed_cores = if self.has_reliable_identity_gauge_runtime_state() {
                            let Some(consumed_cores) =
                                self.get_recent_destroyer_consumed_cores(eval_tick_ms)
                            else {
                                continue;
                            };
                            consumed_cores
                        } else {
                            3
                        };
                        self.critical_hit_rate.add(
                            consumed_cores as f64 * (active.values[0] as f64 / 10000.0),
                            self.owner_id,
                            active.owner_id,
                            StatSource::AbilityFeature(active.feature_type.clone()),
                        );
                        self.critical_damage_rate.add(
                            consumed_cores as f64 * (active.values[1] as f64 / 10000.0),
                            self.owner_id,
                            active.owner_id,
                            StatSource::AbilityFeature(active.feature_type.clone()),
                        );
                    }
                }
                "identity_destroyer_gravity_up" => {
                    let is_destroyer_basic_attack =
                        matches_skill_or_real_group(DESTROYER_HYPERGRAVITY_VORTEX_SKILL_GROUP_ID);
                    if is_destroyer_basic_attack && active.values.len() > 1 {
                        self.critical_hit_rate.add(
                            active.values[1] as f64 / 10000.0,
                            self.owner_id,
                            active.owner_id,
                            StatSource::AbilityFeature(active.feature_type.clone()),
                        );
                    }
                }
                "identity_destroyer_transform" => {
                    if self.try_is_destroyer_transform_mode() == Some(true)
                        && !active.values.is_empty()
                    {
                        critical_hit_to_damage_rates.push((
                            active.values[0] as f64 / 10000.0,
                            StatSource::AbilityFeature(active.feature_type.clone()),
                        ));
                    }
                }
                "identity_blaster_free_bomb_ardment" => {
                    if matches_skill_or_real_group(2300400) && active.values.len() > 1 {
                        self.critical_hit_rate.add(
                            active.values[1] as f64 / 10000.0,
                            self.owner_id,
                            active.owner_id,
                            StatSource::AbilityFeature(active.feature_type.clone()),
                        );
                    }
                }
                "identity_devil_hunter_female_hunt_time" => {
                    if let Some(value) = active.values.first() {
                        self.critical_hit_rate.add(
                            *value as f64 / 10000.0,
                            self.owner_id,
                            active.owner_id,
                            StatSource::AbilityFeature(active.feature_type.clone()),
                        );
                    }
                }
                _ => {}
            }
        }

        for (rate, source) in critical_hit_to_damage_rates {
            self.add_to_composite_stat_with_function(
                &self.critical_hit_rate.clone(),
                self.critical_hit_rate_cap,
                rate,
                rate,
                source,
                CompositeTarget::CriticalHitToDamage,
                CompositeOwnership::PreserveSource,
            );
        }

        if let Some(rate) = forced_crit_conversion {
            // Preserve each source's damage credit, then let Blunt Thorn cap the guaranteed crit.
            let converted = self.critical_hit_rate.multiplied_by_scalar(rate);
            self.critical_hit_to_damage_rate = self.critical_hit_to_damage_rate.added(&converted);
            self.critical_hit_rate.clear();
            self.critical_hit_rate
                .set_self(1.0, StatSource::SkillTripods);
        }

        if critical_rate_cap_over_to_evo_damage_multiplier > 0.0 {
            self.add_to_composite_stat_over_threshold(
                &self.critical_hit_rate.clone(),
                self.critical_hit_rate_cap,
                critical_rate_cap_over_to_damage_multiplier_cap,
                critical_rate_cap_over_to_evo_damage_multiplier,
                StatSource::AbilityFeature("blocky_thorn".to_string()),
                CompositeTarget::CriticalRateCapOverToEvolution,
                CompositeOwnership::PreserveSource,
            );
        }
    }

    fn resolve_skill_identity_category(
        &self,
        skill_id: u32,
        runtime_data: Option<&SkillRuntimeData>,
    ) -> Option<String> {
        runtime_data
            .and_then(|runtime| runtime.cached_identity_category.clone())
            .or_else(|| {
                SKILL_DATA
                    .get(&skill_id)
                    .and_then(|skill| skill.identity_category.clone())
            })
    }

    fn try_get_skill_start_identity_gauge_snapshot(
        &self,
        skill_id: u32,
        skill_real_id: u32,
        runtime_data: Option<&SkillRuntimeData>,
    ) -> Option<IdentityGaugeSnapshot> {
        if let Some(runtime_data) = runtime_data
            && runtime_data.identity_gauge1_at_start.is_some()
        {
            return Some(IdentityGaugeSnapshot {
                identity_gauge1: runtime_data.identity_gauge1_at_start.unwrap_or_default(),
                identity_gauge2: runtime_data.identity_gauge2_at_start.unwrap_or_default(),
                identity_gauge3: runtime_data.identity_gauge3_at_start.unwrap_or_default(),
            });
        }
        self.runtime_state
            .skill_start_identity_gauge_snapshots
            .get(&skill_real_id)
            .copied()
            .or_else(|| {
                self.runtime_state
                    .skill_start_identity_gauge_snapshots
                    .get(&skill_id)
                    .copied()
            })
    }

    fn get_identity_element_value(
        &self,
        skill_id: u32,
        skill_real_id: u32,
        runtime_data: Option<&SkillRuntimeData>,
    ) -> Option<i32> {
        let gauge_1 = self
            .try_get_skill_start_identity_gauge_snapshot(skill_id, skill_real_id, runtime_data)
            .map(|snapshot| snapshot.identity_gauge1)
            .unwrap_or(self.runtime_state.identity_gauge1);
        let resolved_skill_id = if skill_real_id != 0 {
            skill_real_id
        } else {
            skill_id
        };
        match resolved_skill_id {
            27950 => Some(if gauge_1 >= 2000 { 1 } else { 0 }),
            34640 => Some(if gauge_1 >= 10_000 { 1 } else { 0 }),
            _ => None,
        }
    }

    fn npc_grade_rank(grade: &str) -> Option<i32> {
        match grade.to_ascii_lowercase().as_str() {
            "none" => Some(0),
            "underling" => Some(1),
            "normal" => Some(2),
            "elite" => Some(3),
            "named" => Some(4),
            "seed" => Some(5),
            "boss" => Some(6),
            "raid" => Some(7),
            "lucky" => Some(8),
            "epic_raid" => Some(9),
            "commander" => Some(10),
            _ => None,
        }
    }

    fn get_recent_destroyer_consumed_cores(&self, eval_tick_ms: i64) -> Option<i32> {
        if self.runtime_state.destroyer_recent_consumed_cores <= 0 {
            return None;
        }
        if eval_tick_ms < self.runtime_state.destroyer_recent_consumed_at_ms {
            return None;
        }
        if eval_tick_ms - self.runtime_state.destroyer_recent_consumed_at_ms
            > DESTROYER_RECENT_CONSUMED_CORE_WINDOW_MS
        {
            return None;
        }
        Some(self.runtime_state.destroyer_recent_consumed_cores)
    }

    fn try_is_destroyer_transform_mode(&self) -> Option<bool> {
        match self.runtime_state.identity_stance {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }

    fn has_reliable_identity_gauge_runtime_state(&self) -> bool {
        self.runtime_state.identity_runtime_reliable
    }

    fn build_composite_source(converter: &StatSource, original: &StatSource) -> StatSource {
        StatSource::Composite {
            converter: Box::new(converter.clone()),
            original: Box::new(original.clone()),
        }
    }

    fn stat_data_value_chunk(
        operation_type: OperationType,
        accumulator: &mut f64,
        value: f64,
    ) -> f64 {
        match operation_type {
            OperationType::Additive => value,
            OperationType::Multiplicative => {
                let previous = *accumulator;
                *accumulator *= 1.0 + value;
                *accumulator - previous
            }
        }
    }

    fn add_self_to_stat_with_function<F>(
        add_to_stat: &mut StatData,
        source_stat: &StatData,
        source_stat_max_to_add: f64,
        add_to_stat_max_to_add: f64,
        mut calculate_stat_value_func: F,
        source: StatSource,
    ) where
        F: FnMut(f64) -> f64,
    {
        let mut stat_left_to_add = source_stat_max_to_add;
        let mut added_value_left_to_add = add_to_stat_max_to_add;

        let mut multiplicative_accumulator = 1.0;
        for value in &source_stat.self_values {
            if added_value_left_to_add <= 0.0 {
                break;
            }
            let source_value = Self::stat_data_value_chunk(
                source_stat.operation_type,
                &mut multiplicative_accumulator,
                value.value,
            );
            let to_add = source_value.min(stat_left_to_add);
            stat_left_to_add -= to_add;
            let added_value = calculate_stat_value_func(to_add).min(added_value_left_to_add);
            added_value_left_to_add -= added_value;
            add_to_stat.add_self(
                added_value,
                Self::build_composite_source(&source, &value.source),
            );
        }

        for modification in &source_stat.modified_values {
            if added_value_left_to_add <= 0.0 {
                break;
            }
            multiplicative_accumulator = 1.0;
            for value in &modification.values {
                if added_value_left_to_add <= 0.0 {
                    break;
                }
                let source_value = Self::stat_data_value_chunk(
                    source_stat.operation_type,
                    &mut multiplicative_accumulator,
                    value.value,
                );
                let to_add = source_value.min(stat_left_to_add);
                stat_left_to_add -= to_add;
                let added_value = calculate_stat_value_func(to_add).min(added_value_left_to_add);
                added_value_left_to_add -= added_value;
                add_to_stat.add_self(
                    added_value,
                    Self::build_composite_source(&source, &value.source),
                );
            }
        }
    }

    fn add_to_composite_stat_with_function(
        &mut self,
        source_stat: &StatData,
        source_stat_max_to_add: f64,
        add_to_stat_max_to_add: f64,
        rate: f64,
        source: StatSource,
        target: CompositeTarget,
        ownership: CompositeOwnership,
    ) {
        let mut stat_left_to_add = source_stat_max_to_add;
        let mut added_left = add_to_stat_max_to_add;

        let apply_chunk = |this: &mut Self,
                           value: f64,
                           owner_id: u64,
                           source_label: StatSource,
                           source_priority: i32,
                           added_left: &mut f64| {
            if value <= 0.0 || *added_left <= 0.0 {
                return;
            }
            let added_value = match target {
                CompositeTarget::CriticalRate => value * rate,
                CompositeTarget::CriticalDamage => value * rate,
                CompositeTarget::MoveSpeedDamage => {
                    calculate_move_speed_to_damage_bonus(value, rate, true)
                }
                CompositeTarget::CriticalHitToDamage => value * rate,
                CompositeTarget::CriticalRateCapOverToEvolution => value * rate,
            }
            .min(*added_left);
            *added_left -= added_value;
            let output_owner_id = match ownership {
                CompositeOwnership::PreserveSource => owner_id,
                CompositeOwnership::ForceSelf => this.owner_id,
            };
            let output_priority = match ownership {
                CompositeOwnership::PreserveSource => source_priority,
                CompositeOwnership::ForceSelf => STAT_PRIORITY_DEFAULT,
            };
            match target {
                CompositeTarget::CriticalRate => this.critical_hit_rate.add_with_priority(
                    added_value,
                    this.owner_id,
                    output_owner_id,
                    source_label,
                    output_priority,
                ),
                CompositeTarget::CriticalDamage => this.critical_damage_rate.add_with_priority(
                    added_value,
                    this.owner_id,
                    output_owner_id,
                    source_label,
                    output_priority,
                ),
                CompositeTarget::CriticalRateCapOverToEvolution => {
                    this.evolution_damage.add_with_priority(
                        added_value,
                        this.owner_id,
                        output_owner_id,
                        source_label.clone(),
                        output_priority,
                    );
                    this.evolution_damage_bonus_from_blunt_thorn
                        .add_with_priority(
                            added_value,
                            this.owner_id,
                            output_owner_id,
                            source_label,
                            output_priority,
                        );
                }
                CompositeTarget::MoveSpeedDamage => {
                    this.move_speed_to_damage_rate.add_with_priority(
                        added_value,
                        this.owner_id,
                        output_owner_id,
                        source_label,
                        output_priority,
                    )
                }
                CompositeTarget::CriticalHitToDamage => {
                    this.critical_hit_to_damage_rate.add_with_priority(
                        added_value,
                        this.owner_id,
                        output_owner_id,
                        source_label,
                        output_priority,
                    )
                }
            }
        };

        let mut multiplicative_accumulator = 1.0;
        for value in &source_stat.self_values {
            if stat_left_to_add <= 0.0 || added_left <= 0.0 {
                break;
            }
            let source_value = Self::stat_data_value_chunk(
                source_stat.operation_type,
                &mut multiplicative_accumulator,
                value.value,
            );
            let to_add = source_value.min(stat_left_to_add);
            stat_left_to_add -= to_add;
            apply_chunk(
                self,
                to_add,
                self.owner_id,
                Self::build_composite_source(&source, &value.source),
                STAT_PRIORITY_DEFAULT,
                &mut added_left,
            );
        }

        for modification in &source_stat.modified_values {
            if stat_left_to_add <= 0.0 || added_left <= 0.0 {
                break;
            }
            multiplicative_accumulator = 1.0;
            for value in &modification.values {
                if stat_left_to_add <= 0.0 || added_left <= 0.0 {
                    break;
                }
                let source_value = Self::stat_data_value_chunk(
                    source_stat.operation_type,
                    &mut multiplicative_accumulator,
                    value.value,
                );
                let to_add = source_value.min(stat_left_to_add);
                stat_left_to_add -= to_add;
                apply_chunk(
                    self,
                    to_add,
                    modification.source_entity_id,
                    Self::build_composite_source(&source, &value.source),
                    modification.source_priority,
                    &mut added_left,
                );
            }
        }
    }

    fn add_to_composite_stat_over_threshold(
        &mut self,
        source_stat: &StatData,
        threshold: f64,
        add_to_stat_max_to_add: f64,
        rate: f64,
        source: StatSource,
        target: CompositeTarget,
        ownership: CompositeOwnership,
    ) {
        let mut accumulator = 0.0;
        let mut added_left = add_to_stat_max_to_add;
        let apply_chunk = |this: &mut Self,
                           value: f64,
                           owner_id: u64,
                           source_label: StatSource,
                           source_priority: i32,
                           added_left: &mut f64,
                           accumulator: &mut f64| {
            if value <= 0.0 || *added_left <= 0.0 {
                return;
            }
            *accumulator += value;
            if *accumulator <= threshold {
                return;
            }
            let over_cap = (*accumulator - threshold).min(value);
            if over_cap <= 0.0 {
                return;
            }
            let added_value = (over_cap * rate).min(*added_left);
            *added_left -= added_value;
            let output_owner_id = match ownership {
                CompositeOwnership::PreserveSource => owner_id,
                CompositeOwnership::ForceSelf => this.owner_id,
            };
            let output_priority = match ownership {
                CompositeOwnership::PreserveSource => source_priority,
                CompositeOwnership::ForceSelf => STAT_PRIORITY_DEFAULT,
            };
            if let CompositeTarget::CriticalRateCapOverToEvolution = target {
                this.evolution_damage.add_with_priority(
                    added_value,
                    this.owner_id,
                    output_owner_id,
                    source_label.clone(),
                    output_priority,
                );
                this.evolution_damage_bonus_from_blunt_thorn
                    .add_with_priority(
                        added_value,
                        this.owner_id,
                        output_owner_id,
                        source_label,
                        output_priority,
                    );
            }
        };

        let mut multiplicative_accumulator = 1.0;
        for value in &source_stat.self_values {
            if added_left <= 0.0 {
                break;
            }
            let source_value = Self::stat_data_value_chunk(
                source_stat.operation_type,
                &mut multiplicative_accumulator,
                value.value,
            );
            apply_chunk(
                self,
                source_value,
                self.owner_id,
                Self::build_composite_source(&source, &value.source),
                STAT_PRIORITY_DEFAULT,
                &mut added_left,
                &mut accumulator,
            );
        }
        for modification in &source_stat.modified_values {
            if added_left <= 0.0 {
                break;
            }
            multiplicative_accumulator = 1.0;
            for value in &modification.values {
                if added_left <= 0.0 {
                    break;
                }
                let source_value = Self::stat_data_value_chunk(
                    source_stat.operation_type,
                    &mut multiplicative_accumulator,
                    value.value,
                );
                apply_chunk(
                    self,
                    source_value,
                    modification.source_entity_id,
                    Self::build_composite_source(&source, &value.source),
                    modification.source_priority,
                    &mut added_left,
                    &mut accumulator,
                );
            }
        }
    }

    pub fn calculate_base_attack_power(&self) -> StatData {
        let mut base_attack_power = StatData::default();
        let weapon_power = self.weapon_power.value();
        let main_stat = self.get_main_stat_calculated().value();
        if weapon_power < 0.0 || main_stat < 0.0 {
            return base_attack_power;
        }
        base_attack_power.add_self(
            (weapon_power * (1.0 + self.weapon_dam_x.value()) * (main_stat / 6.0)).sqrt(),
            StatSource::BaseAP,
        );
        base_attack_power = base_attack_power.added(&self.base_damage_addend);
        base_attack_power.add_self(
            base_attack_power.value() * self.attack_power_base_multiplier.value(),
            StatSource::AttackPowerBaseMultiplier,
        );
        base_attack_power
    }

    pub fn calculate_self_attack_power(&self) -> f64 {
        self.calculate_base_attack_power()
            .added(&self.attack_power_addend_2)
            .value()
    }

    pub fn calculate_stat_sheet_attack_power(&self) -> f64 {
        self.calculate_attack_power_pre_multipliers().value()
            * (1.0 + self.attack_power_rate.value())
    }

    pub fn calculate_move_speed_to_damage_bonus(
        move_speed_rate: f64,
        ms_to_damage_multiplier: f64,
        capped_ms: bool,
    ) -> f64 {
        calculate_move_speed_to_damage_bonus(move_speed_rate, ms_to_damage_multiplier, capped_ms)
    }

    pub fn calculate_attack_power_pre_multipliers(&self) -> StatData {
        self.calculate_base_attack_power()
            .added(&self.attack_power_addend_2)
            .added(&self.attack_power_addend)
    }

    fn defense_break_stat(&self, damage_type: u8) -> &StatData {
        if damage_type == 0 {
            &self.physical_defense_break
        } else {
            &self.magical_defense_break
        }
    }

    fn defense_x_break_stat(&self, damage_type: u8) -> &StatData {
        if damage_type == 0 {
            &self.physical_defense_x_break
        } else {
            &self.magical_defense_x_break
        }
    }

    fn penetration_rate_stat(&self, damage_type: u8) -> &StatData {
        if damage_type == 0 {
            &self.physical_penetration_rate
        } else {
            &self.magical_penetration_rate
        }
    }

    fn skill_penetration(&self) -> f64 {
        1.0 - (1.0 - self.identity_penetration.value()) * (1.0 - self.tripod_penetration.value())
    }

    /// Per-hit attacker penetration: the class identity value for the skill's stance and the skill's
    /// "ignore defense" tripod. Both are attacker-owned and multiply each other.
    pub fn set_attacker_penetration(&mut self, identity_penetration: f64, tripod_penetration: f64) {
        self.identity_penetration
            .set_self(identity_penetration, StatSource::Base);
        self.tripod_penetration
            .set_self(tripod_penetration, StatSource::SkillTripods);
    }

    /// Specialization gives one gunner stance its identity value as defense penetration (42.84% at 1198
    /// Specialization): Gunslinger Shotgun skills take `identity_value2` and Deadeye Rifle skills take
    /// `identity_value3`. The slots are not symmetric: Deadeye `identity_value2` is Shotgun skill damage
    /// and Gunslinger `identity_value3` is Rifle skill damage. The selected "ignore defense" tripods come
    /// from the skill runtime.
    pub fn apply_attacker_penetration(
        &mut self,
        class_id: u32,
        skill_id: u32,
        runtime_data: Option<&SkillRuntimeData>,
    ) {
        let (piercing_identity_category, piercing_identity_value) = match class_id {
            GUNSLINGER_CLASS_ID => (
                Some(GUNSLINGER_SHOTGUN_IDENTITY_CATEGORY),
                self.spec_bonus_identity_2.value(),
            ),
            DEADEYE_CLASS_ID => (
                Some(DEADEYE_RIFLE_IDENTITY_CATEGORY),
                self.spec_bonus_identity_3.value(),
            ),
            _ => (None, 0.0),
        };
        let identity_penetration = match piercing_identity_category {
            Some(piercing_identity_category)
                if self
                    .resolve_skill_identity_category(skill_id, runtime_data)
                    .is_some_and(|category| {
                        category.eq_ignore_ascii_case(piercing_identity_category)
                    }) =>
            {
                piercing_identity_value
            }
            _ => 0.0,
        };
        let tripod_penetration =
            runtime_data.map_or(0.0, |runtime| runtime.cached_defense_penetration);
        self.set_attacker_penetration(identity_penetration, tripod_penetration);
    }

    pub fn create_defense_attribution_context(&self, damage_type: u8) -> DefenseAttributionContext {
        let layer = |stat: &StatData| DefenseLayer {
            total: stat.value(),
            self_owned: stat.get_value_for_entity_id(0),
        };
        DefenseAttributionContext {
            amplify: layer(self.defense_break_stat(damage_type)),
            x: layer(self.defense_x_break_stat(damage_type)),
            penetration_rate: layer(self.penetration_rate_stat(damage_type)),
            skill_penetration: self.skill_penetration(),
        }
    }

    /// `defense_attribution` is captured before removing external sources; full-hit calculations use `None`.
    pub fn calculate_final_attack_power(
        &self,
        hit_option: &HitOption,
        hit_flag: &HitFlag,
        damage_attr: Option<u8>,
        damage_type: u8,
        is_hyper_awakening: bool,
        is_affected_by_buffs: bool,
        can_crit: bool,
        include_average_crit: bool,
        defense_attribution: Option<DefenseAttributionContext>,
    ) -> StatData {
        if is_hyper_awakening {
            let mut attack_power = StatData::default();
            attack_power.set_self(1.0, StatSource::Base);
            return attack_power.mad(&self.ultimate_awakening_damage_rate);
        }
        if !is_affected_by_buffs {
            let mut attack_power = StatData::default();
            attack_power.set_self(1.0, StatSource::Base);
            return attack_power;
        }

        let mut attack_power = self
            .calculate_attack_power_pre_multipliers()
            .mad(&self.evolution_damage)
            .mad(&self.attack_power_rate)
            .mad(&self.skill_damage_sub_rate_1)
            .mad(&self.skill_damage_sub_rate_2)
            .mad(&self.attack_power_sub_rate_1)
            .mad(&self.attack_power_sub_rate_2)
            .mad(&self.outgoing_dmg_stat_amp)
            .mad(&self.skill_damage_amplify)
            .mad(&self.skill_damage_rate);
        if let Some(index) = damage_attr_to_index(damage_attr) {
            attack_power = attack_power.mad(&self.damage_attr_rates[index]);
        }
        attack_power = self
            .apply_damage_window_multipliers(
                attack_power.mad(&self.modify_damage_combat_effect),
                damage_type,
            )
            .mad(&self.move_speed_to_damage_rate)
            .mad(&self.critical_hit_to_damage_rate);
        if let Some(index) = damage_attr_to_index(damage_attr) {
            attack_power = attack_power.mad(&self.damage_attr_amplifications[index]);
        }
        let defense_amplify_reduction = self.defense_break_stat(damage_type).value();
        let defense_x_reduction = self.defense_x_break_stat(damage_type).value();
        let penetration_rate = self.penetration_rate_stat(damage_type).value();
        let defense_multiplier = match defense_attribution {
            Some(context) => context.multiplier(
                defense_amplify_reduction,
                defense_x_reduction,
                penetration_rate,
            ),
            None => defense_multiplier_from_remaining(remaining_defense(
                defense_amplify_reduction,
                defense_x_reduction,
                penetration_rate,
                self.skill_penetration(),
            )),
        };
        attack_power = attack_power.multiplied_by_scalar(defense_multiplier);

        match hit_option {
            HitOption::FRONTAL_ATTACK => {
                attack_power = attack_power.mad(&self.front_attack_amplify)
            }
            HitOption::BACK_ATTACK => attack_power = attack_power.mad(&self.back_attack_amplify),
            _ => {}
        }

        if can_crit {
            let tiers = if include_average_crit {
                self.capped_crit_rate()
            } else {
                self.observed_tiers(hit_flag)
            };
            attack_power =
                attack_power.multiplied_by_scalar(self.crit_multiplier(damage_type, tiers));
        }

        attack_power
    }

    fn capped_crit_rate(&self) -> f64 {
        self.critical_hit_rate
            .value()
            .clamp(0.0, self.critical_hit_rate_cap)
    }

    fn observed_tiers(&self, flag: &HitFlag) -> f64 {
        if is_critical(flag) {
            f64::from(self.observed_critical_tier.unwrap_or(1).max(1))
        } else {
            0.0
        }
    }

    fn crit_multiplier(&self, damage_type: u8, tiers: f64) -> f64 {
        let primary = self.critical_damage_rate.value();
        let amplification = if damage_type == 0 {
            self.physical_critical_damage_amplify.value()
        } else {
            self.magical_critical_damage_amplify.value()
        };
        let once = (1.0 + self.critical_damage_rate_2.value()) * (1.0 + amplification);
        // Only the primary bonus repeats after the first guaranteed critical hit.
        if tiers < 1.0 {
            1.0 + tiers * ((1.0 + primary) * once - 1.0)
        } else {
            (1.0 + tiers * primary) * once
        }
    }

    pub fn hit_crit_metrics(
        &self,
        damage: i64,
        flag: &HitFlag,
        damage_type: u8,
    ) -> Option<HitCritMetrics> {
        let rate = self.capped_crit_rate();
        let observed = self.observed_tiers(flag);
        let multiplier = |tier| self.crit_multiplier(damage_type, tier);
        let observed_multiplier = multiplier(observed);
        if observed_multiplier <= 0.0 {
            return None;
        }
        let without_crit = (damage as f64 / observed_multiplier) as i64;
        let baseline = without_crit as f64;
        let lower = rate.floor();
        let chance = rate - lower;
        let low_multiplier = multiplier(lower);
        let step = baseline * (multiplier(lower + 1.0) - low_multiplier);
        let highest = rate.ceil().max(1.0).max(observed);
        Some(HitCritMetrics {
            crit_rate_raw: self.critical_hit_rate.value(),
            crit_rate_capped: rate,
            without_crit,
            all_crit: if highest == observed {
                damage
            } else {
                (baseline * multiplier(highest)) as i64
            },
            average: (baseline * low_multiplier + chance * step) as i64,
            variance: step * step * chance * (1.0 - chance),
        })
    }

    pub fn resolve_damage_attr(&self, damage_attr: Option<u8>) -> Option<u8> {
        let resolved = self
            .damage_conversion_type
            .filter(|damage_attr| *damage_attr != 0)
            .or(damage_attr);
        Some(match resolved {
            Some(0..=7) => resolved.unwrap_or(0),
            _ => 0,
        })
    }

    pub fn get_damage_increase_contributed_from_entity_id(
        &mut self,
        entity_id: u64,
        total_attack_power_original: f64,
        hit_option: &HitOption,
        hit_flag: &HitFlag,
        damage_attr: Option<u8>,
        damage_type: u8,
        is_hyper_awakening: bool,
        is_affected_by_buffs: bool,
        can_crit: bool,
        include_average_crit: bool,
    ) -> f64 {
        let without_value = self.recompute_attack_power_without_entity(
            entity_id,
            hit_option,
            hit_flag,
            damage_attr,
            damage_type,
            is_hyper_awakening,
            is_affected_by_buffs,
            can_crit,
            include_average_crit,
        );
        let delta = total_attack_power_original - without_value;
        delta / without_value
    }

    pub fn get_damage_portion_contributed_from_entity_id(
        &mut self,
        entity_id: u64,
        total_attack_power_original: f64,
        hit_option: &HitOption,
        hit_flag: &HitFlag,
        damage_attr: Option<u8>,
        damage_type: u8,
        is_hyper_awakening: bool,
        is_affected_by_buffs: bool,
        can_crit: bool,
        include_average_crit: bool,
    ) -> f64 {
        let without_value = self.recompute_attack_power_without_entity(
            entity_id,
            hit_option,
            hit_flag,
            damage_attr,
            damage_type,
            is_hyper_awakening,
            is_affected_by_buffs,
            can_crit,
            include_average_crit,
        );
        let delta = total_attack_power_original - without_value;
        delta / total_attack_power_original
    }

    /// Recompute attack power as if `entity_id` had contributed nothing, then
    /// restore self to its original state. Avoids cloning PlayerStats by swapping
    /// each affected `values: Vec<StatDataValue>` out via mem::take and putting
    /// it back after the read-only computation.
    fn recompute_attack_power_without_entity(
        &mut self,
        entity_id: u64,
        hit_option: &HitOption,
        hit_flag: &HitFlag,
        damage_attr: Option<u8>,
        damage_type: u8,
        is_hyper_awakening: bool,
        is_affected_by_buffs: bool,
        can_crit: bool,
        include_average_crit: bool,
    ) -> f64 {
        let owner_id = self.owner_id;
        let defense_attribution = self.create_defense_attribution_context(damage_type);
        let mut snapshots: Vec<(usize, Vec<StatDataValue>)> = Vec::new();
        for stat_idx in self.iterate_stat_datas() {
            if let Some(taken) = self
                .get_stat_data_ref_mut(stat_idx)
                .take_values_for_entity(owner_id, entity_id)
            {
                snapshots.push((stat_idx, taken));
            }
        }

        let without_value = self
            .calculate_final_attack_power(
                hit_option,
                hit_flag,
                damage_attr,
                damage_type,
                is_hyper_awakening,
                is_affected_by_buffs,
                can_crit,
                include_average_crit,
                Some(defense_attribution),
            )
            .value();

        for (stat_idx, original) in snapshots {
            self.get_stat_data_ref_mut(stat_idx)
                .restore_values_for_entity(owner_id, entity_id, original);
        }

        without_value
    }

    pub fn get_damage_portions_contributed_from_all_entities(
        &mut self,
        total_attack_power_original: f64,
        hit_option: &HitOption,
        hit_flag: &HitFlag,
        damage_attr: Option<u8>,
        damage_type: u8,
        is_hyper_awakening: bool,
        is_affected_by_buffs: bool,
        can_crit: bool,
        include_average_crit: bool,
    ) -> Vec<(f64, u64)> {
        let entities = self.get_all_contributing_entity_ids();
        let mut increases = Vec::with_capacity(entities.len());
        for entity_id in &entities {
            increases.push(self.get_damage_increase_contributed_from_entity_id(
                *entity_id,
                total_attack_power_original,
                hit_option,
                hit_flag,
                damage_attr,
                damage_type,
                is_hyper_awakening,
                is_affected_by_buffs,
                can_crit,
                true,
            ));
        }
        let splits = get_damage_splits(1.0, &increases);
        let mut out = Vec::with_capacity(splits.len());
        out.push((splits.first().copied().unwrap_or_default(), self.owner_id));
        for (index, entity_id) in entities.into_iter().enumerate() {
            out.push((
                splits.get(index + 1).copied().unwrap_or_default(),
                entity_id,
            ));
        }
        out
    }

    pub fn debug_dump_value(&self) -> Value {
        let stat_datas = self
            .iterate_stat_datas()
            .into_iter()
            .map(|index| {
                let stat = self.get_stat_data_ref(index);
                (self.get_stat_data_name(index), debug_stat_data_value(stat))
            })
            .collect::<Vec<_>>();

        json!({
            "owner_id": self.owner_id,
            "summary": {
                "weapon_power": debug_float_value(self.weapon_power.value()),
                "main_stat": debug_float_value(self.get_main_stat_calculated().value()),
                "base_attack_power": debug_float_value(self.calculate_base_attack_power().value()),
                "attack_power_pre_multipliers": debug_float_value(self.calculate_attack_power_pre_multipliers().value()),
                "self_attack_power": debug_float_value(self.calculate_self_attack_power()),
                "stat_sheet_attack_power": debug_float_value(self.calculate_stat_sheet_attack_power()),
                "has_blunt_thorn": self.has_blunt_thorn,
                "evolution_damage_bonus_from_supersonic_breakthrough_cap": debug_float_value(self.evolution_damage_bonus_from_supersonic_breakthrough_cap),
                "standing_striker_buff_id": self.standing_striker_buff_id,
                "move_speed_to_damage_bonus_capped": debug_float_value(Self::calculate_move_speed_to_damage_bonus(
                    self.move_speed_rate.value(),
                    self.move_speed_to_damage_rate.value(),
                    true,
                )),
                "move_speed_to_damage_bonus_uncapped": debug_float_value(Self::calculate_move_speed_to_damage_bonus(
                    self.move_speed_rate.value(),
                    self.move_speed_to_damage_rate.value(),
                    false,
                )),
            },
            "runtime_state": {
                "next_skill": self.runtime_state.next_skill.debug_value(),
                "identity_stance": self.runtime_state.identity_stance,
                "identity_gauge1": self.runtime_state.identity_gauge1,
                "identity_gauge2": self.runtime_state.identity_gauge2,
                "identity_gauge3": self.runtime_state.identity_gauge3,
                "identity_gauge1_prev": self.runtime_state.identity_gauge1_prev,
                "identity_gauge2_prev": self.runtime_state.identity_gauge2_prev,
                "identity_gauge3_prev": self.runtime_state.identity_gauge3_prev,
                "last_skill_start_id": self.runtime_state.last_skill_start_id,
                "last_skill_start_tick_ms": self.runtime_state.last_skill_start_at_ms,
                "destroyer_recent_consumed_cores": self.runtime_state.destroyer_recent_consumed_cores,
                "destroyer_recent_consumed_tick_ms": self.runtime_state.destroyer_recent_consumed_at_ms,
                "current_hp": self.runtime_state.current_hp,
                "max_hp": self.runtime_state.max_hp,
                "current_mp": self.runtime_state.current_mp,
                "max_mp": self.runtime_state.max_mp,
                "combat_mp_recovery": self.runtime_state.combat_mp_recovery,
                "identity_runtime_reliable": self.runtime_state.identity_runtime_reliable,
                "skill_start_identity_gauge_snapshots": self.runtime_state.skill_start_identity_gauge_snapshots.iter().map(|(skill_id, snapshot)| {
                    json!({
                        "skill_id": skill_id,
                        "identity_gauge1": snapshot.identity_gauge1,
                        "identity_gauge2": snapshot.identity_gauge2,
                        "identity_gauge3": snapshot.identity_gauge3,
                    })
                }).collect::<Vec<_>>(),
            },
            "critical_hit_rate_cap": self.critical_hit_rate_cap,
            "observed_critical_tier": self.observed_critical_tier,
            "damage_conversion_type": self.damage_conversion_type,
            "skill_status_effect_multiplier": self.skill_status_effect_multiplier.iter().map(|(skill_id, value)| {
                json!({
                    "skill_id": skill_id,
                    "value": debug_float_value(*value),
                })
            }).collect::<Vec<_>>(),
            "skill_attack_power_multiplier": self.skill_attack_power_multiplier.iter().map(|(skill_id, value)| {
                json!({
                    "skill_id": skill_id,
                    "value": debug_float_value(*value),
                })
            }).collect::<Vec<_>>(),
            "skill_group_status_effect_multiplier": self.skill_group_status_effect_multiplier.iter().map(|(group_id, value)| {
                json!({
                    "group_id": group_id,
                    "value": debug_float_value(*value),
                })
            }).collect::<Vec<_>>(),
            "active_combat_effects": self.active_combat_effects.iter().map(|entry| {
                json!({
                    "owner_id": entry.owner_id,
                    "source": format!("{:?}", entry.source),
                    "combat_effect_id": entry.combat_effect_id,
                    "effect": format!("{:?}", entry.effect),
                })
            }).collect::<Vec<_>>(),
            "active_addon_skill_features": self.active_addon_skill_features.iter().map(|entry| {
                json!({
                    "owner_id": entry.owner_id,
                    "feature_id": entry.feature_id,
                })
            }).collect::<Vec<_>>(),
            "active_ability_features": self.active_ability_features.iter().map(|entry| {
                json!({
                    "ability_id": entry.ability_id,
                    "owner_id": entry.owner_id,
                    "feature_type": entry.feature_type,
                    "level": entry.level,
                    "values": entry.values,
                })
            }).collect::<Vec<_>>(),
            "stat_datas": stat_datas,
        })
    }

    pub fn get_damage_splits(&self, damage: f64, factors: &[f64]) -> Vec<f64> {
        get_damage_splits(damage, factors)
    }

    pub fn get_damage_increase_contributed_from_all_entity_ids(
        &self,
        total_attack_power_original: f64,
        hit_option: &HitOption,
        hit_flag: &HitFlag,
        damage_attr: Option<u8>,
        damage_type: u8,
        is_hyper_awakening: bool,
        is_affected_by_buffs: bool,
        can_crit: bool,
        include_average_crit: bool,
    ) -> f64 {
        let defense_attribution = self.create_defense_attribution_context(damage_type);
        let mut copied = self.clone();
        let owner_id = copied.owner_id;
        copied.for_each_stat_mut(|stat| {
            let old_value = stat.get_value_for_entity_id(0);
            stat.clear();
            stat.set(old_value, owner_id, owner_id, StatSource::Contribution);
        });
        let without_value = copied
            .calculate_final_attack_power(
                hit_option,
                hit_flag,
                damage_attr,
                damage_type,
                is_hyper_awakening,
                is_affected_by_buffs,
                can_crit,
                include_average_crit,
                Some(defense_attribution),
            )
            .value();
        let delta = total_attack_power_original - without_value;
        delta / without_value
    }

    pub fn get_stat_data_ref(&self, index: usize) -> &StatData {
        match index {
            0 => &self.weapon_power,
            1 => &self.weapon_dam_x,
            2 => &self.attack_power_base_multiplier,
            3 => &self.attack_power_rate,
            4 => &self.str_stat,
            5 => &self.dex_stat,
            6 => &self.int_stat,
            7 => &self.str_multiplier_stat,
            8 => &self.dex_multiplier_stat,
            9 => &self.int_multiplier_stat,
            10 => &self.critical_hit_stat,
            11 => &self.move_speed_rate,
            12 => &self.attack_speed_rate,
            13 => &self.ally_identity_damage_power,
            14 => &self.ally_attack_power_power,
            15 => &self.ally_brand_power,
            16 => &self.evolution_damage,
            17 => &self.modify_damage_combat_effect,
            18 => &self.spec_bonus_identity_1,
            19 => &self.spec_bonus_identity_2,
            20 => &self.spec_bonus_identity_3,
            21 => &self.critical_hit_rate,
            22 => &self.critical_damage_rate,
            23 => &self.critical_damage_rate_2,
            24 => &self.attack_power_addend,
            25 => &self.attack_power_addend_2,
            26 => &self.attack_power_sub_rate_1,
            27 => &self.attack_power_sub_rate_2,
            28 => &self.skill_damage_sub_rate_1,
            29 => &self.skill_damage_sub_rate_2,
            30 => &self.skill_damage_rate,
            31 => &self.ultimate_awakening_damage_rate,
            32 => &self.move_speed_to_damage_rate,
            33 => &self.physical_defense_break,
            34 => &self.magical_defense_break,
            35 => &self.outgoing_dmg_stat_amp,
            36 => &self.skill_damage_amplify,
            37 => &self.front_attack_amplify,
            38 => &self.back_attack_amplify,
            39 => &self.physical_critical_damage_amplify,
            40 => &self.magical_critical_damage_amplify,
            41 => &self.critical_hit_to_damage_rate,
            42 => &self.evolution_damage_bonus_from_blunt_thorn,
            43 => &self.evolution_damage_bonus_from_supersonic_breakthrough,
            44 => &self.domination_damage_rate,
            45 => &self.broken_bone_damage_rate,
            46 => &self.npc_action_weakness_damage_rate,
            47 => &self.stagger_combat_effect_damage_rate,
            48 => &self.target_physical_inc_rate,
            49 => &self.target_physical_inc_sub_rate_1,
            50 => &self.target_physical_inc_sub_rate_2,
            51 => &self.target_magical_inc_rate,
            52 => &self.target_magical_inc_sub_rate_1,
            53 => &self.target_magical_inc_sub_rate_2,
            54 => &self.target_elemental_damage_taken_rate,
            55 => &self.physical_defense_x_break,
            56 => &self.magical_defense_x_break,
            57 => &self.physical_penetration_rate,
            58 => &self.magical_penetration_rate,
            59 => &self.identity_penetration,
            60 => &self.tripod_penetration,
            61 => &self.base_damage_addend,

            _ => {
                let index_in_arrays = index.saturating_sub(FIXED_STAT_DATA_COUNT);
                if index_in_arrays < self.damage_attr_amplifications.len() {
                    &self.damage_attr_amplifications[index_in_arrays]
                } else {
                    let rate_index = index_in_arrays - self.damage_attr_amplifications.len();
                    if rate_index < self.damage_attr_rates.len() {
                        &self.damage_attr_rates[rate_index]
                    } else {
                        panic!("Invalid StatData index.");
                    }
                }
            }
        }
    }

    pub fn get_stat_data_ref_mut(&mut self, index: usize) -> &mut StatData {
        match index {
            0 => &mut self.weapon_power,
            1 => &mut self.weapon_dam_x,
            2 => &mut self.attack_power_base_multiplier,
            3 => &mut self.attack_power_rate,
            4 => &mut self.str_stat,
            5 => &mut self.dex_stat,
            6 => &mut self.int_stat,
            7 => &mut self.str_multiplier_stat,
            8 => &mut self.dex_multiplier_stat,
            9 => &mut self.int_multiplier_stat,
            10 => &mut self.critical_hit_stat,
            11 => &mut self.move_speed_rate,
            12 => &mut self.attack_speed_rate,
            13 => &mut self.ally_identity_damage_power,
            14 => &mut self.ally_attack_power_power,
            15 => &mut self.ally_brand_power,
            16 => &mut self.evolution_damage,
            17 => &mut self.modify_damage_combat_effect,
            18 => &mut self.spec_bonus_identity_1,
            19 => &mut self.spec_bonus_identity_2,
            20 => &mut self.spec_bonus_identity_3,
            21 => &mut self.critical_hit_rate,
            22 => &mut self.critical_damage_rate,
            23 => &mut self.critical_damage_rate_2,
            24 => &mut self.attack_power_addend,
            25 => &mut self.attack_power_addend_2,
            26 => &mut self.attack_power_sub_rate_1,
            27 => &mut self.attack_power_sub_rate_2,
            28 => &mut self.skill_damage_sub_rate_1,
            29 => &mut self.skill_damage_sub_rate_2,
            30 => &mut self.skill_damage_rate,
            31 => &mut self.ultimate_awakening_damage_rate,
            32 => &mut self.move_speed_to_damage_rate,
            33 => &mut self.physical_defense_break,
            34 => &mut self.magical_defense_break,
            35 => &mut self.outgoing_dmg_stat_amp,
            36 => &mut self.skill_damage_amplify,
            37 => &mut self.front_attack_amplify,
            38 => &mut self.back_attack_amplify,
            39 => &mut self.physical_critical_damage_amplify,
            40 => &mut self.magical_critical_damage_amplify,
            41 => &mut self.critical_hit_to_damage_rate,
            42 => &mut self.evolution_damage_bonus_from_blunt_thorn,
            43 => &mut self.evolution_damage_bonus_from_supersonic_breakthrough,
            44 => &mut self.domination_damage_rate,
            45 => &mut self.broken_bone_damage_rate,
            46 => &mut self.npc_action_weakness_damage_rate,
            47 => &mut self.stagger_combat_effect_damage_rate,
            48 => &mut self.target_physical_inc_rate,
            49 => &mut self.target_physical_inc_sub_rate_1,
            50 => &mut self.target_physical_inc_sub_rate_2,
            51 => &mut self.target_magical_inc_rate,
            52 => &mut self.target_magical_inc_sub_rate_1,
            53 => &mut self.target_magical_inc_sub_rate_2,
            54 => &mut self.target_elemental_damage_taken_rate,
            55 => &mut self.physical_defense_x_break,
            56 => &mut self.magical_defense_x_break,
            57 => &mut self.physical_penetration_rate,
            58 => &mut self.magical_penetration_rate,
            59 => &mut self.identity_penetration,
            60 => &mut self.tripod_penetration,
            61 => &mut self.base_damage_addend,

            _ => {
                let index_in_arrays = index.saturating_sub(FIXED_STAT_DATA_COUNT);
                if index_in_arrays < self.damage_attr_amplifications.len() {
                    &mut self.damage_attr_amplifications[index_in_arrays]
                } else {
                    let rate_index = index_in_arrays - self.damage_attr_amplifications.len();
                    if rate_index < self.damage_attr_rates.len() {
                        &mut self.damage_attr_rates[rate_index]
                    } else {
                        panic!("Invalid StatData index.");
                    }
                }
            }
        }
    }

    pub fn get_stat_data_name(&self, index: usize) -> String {
        match index {
            0 => "weapon_power_".to_string(),
            1 => "weapon_dam_x_".to_string(),
            2 => "attack_power_base_multiplier_".to_string(),
            3 => "attack_power_rate_".to_string(),
            4 => "str_stat_".to_string(),
            5 => "dex_stat_".to_string(),
            6 => "int_stat_".to_string(),
            7 => "str_multiplier_stat_".to_string(),
            8 => "dex_multiplier_stat_".to_string(),
            9 => "int_multiplier_stat_".to_string(),
            10 => "critical_hit_stat_".to_string(),
            11 => "move_speed_rate_".to_string(),
            12 => "attack_speed_rate_".to_string(),
            13 => "ally_identity_damage_power_".to_string(),
            14 => "ally_attack_power_power_".to_string(),
            15 => "ally_brand_power_".to_string(),
            16 => "evolution_damage_".to_string(),
            17 => "modify_damage_combat_effect_".to_string(),
            18 => "spec_bonus_identity_1_".to_string(),
            19 => "spec_bonus_identity_2_".to_string(),
            20 => "spec_bonus_identity_3_".to_string(),
            21 => "critical_hit_rate_".to_string(),
            22 => "critical_damage_rate_".to_string(),
            23 => "critical_damage_rate_2_".to_string(),
            24 => "attack_power_addend_".to_string(),
            25 => "attack_power_addend_2_".to_string(),
            26 => "attack_power_sub_rate_1_".to_string(),
            27 => "attack_power_sub_rate_2_".to_string(),
            28 => "skill_damage_sub_rate_1_".to_string(),
            29 => "skill_damage_sub_rate_2_".to_string(),
            30 => "skill_damage_rate_".to_string(),
            31 => "ultimate_awakening_damage_rate_".to_string(),
            32 => "move_speed_to_damage_rate_".to_string(),
            33 => "physical_defense_break_".to_string(),
            34 => "magical_defense_break_".to_string(),
            35 => "outgoing_dmg_stat_amp_".to_string(),
            36 => "skill_damage_amplify_".to_string(),
            37 => "front_attack_amplify_".to_string(),
            38 => "back_attack_amplify_".to_string(),
            39 => "physical_critical_damage_amplify_".to_string(),
            40 => "magical_critical_damage_amplify_".to_string(),
            41 => "critical_hit_to_damage_rate_".to_string(),
            42 => "evolution_damage_bonus_from_blunt_thorn_".to_string(),
            43 => "evolution_damage_bonus_from_supersonic_breakthrough_".to_string(),
            44 => "domination_damage_rate_".to_string(),
            45 => "broken_bone_damage_rate_".to_string(),
            46 => "npc_action_weakness_damage_rate_".to_string(),
            47 => "stagger_combat_effect_damage_rate_".to_string(),
            48 => "target_physical_inc_rate_".to_string(),
            49 => "target_physical_inc_sub_rate_1_".to_string(),
            50 => "target_physical_inc_sub_rate_2_".to_string(),
            51 => "target_magical_inc_rate_".to_string(),
            52 => "target_magical_inc_sub_rate_1_".to_string(),
            53 => "target_magical_inc_sub_rate_2_".to_string(),
            54 => "target_elemental_damage_taken_rate_".to_string(),
            55 => "physical_defense_x_break_".to_string(),
            56 => "magical_defense_x_break_".to_string(),
            57 => "physical_penetration_rate_".to_string(),
            58 => "magical_penetration_rate_".to_string(),
            59 => "identity_penetration_".to_string(),
            60 => "tripod_penetration_".to_string(),
            61 => "base_damage_addend_".to_string(),

            _ => {
                let index_in_arrays = index.saturating_sub(FIXED_STAT_DATA_COUNT);
                if index_in_arrays < self.damage_attr_amplifications.len() {
                    let damage_attr_name = damage_attr_debug_name(index_in_arrays)
                        .unwrap_or_else(|| panic!("Invalid StatData index."));
                    format!("damage_attr_amplifications_[{damage_attr_name}]")
                } else {
                    let rate_index = index_in_arrays - self.damage_attr_amplifications.len();
                    let damage_attr_name = damage_attr_debug_name(rate_index)
                        .unwrap_or_else(|| panic!("Invalid StatData index."));
                    format!("damage_attr_rates_[{damage_attr_name}]")
                }
            }
        }
    }

    pub fn iterate_stat_datas(&self) -> Vec<usize> {
        let mut indices = (0..FIXED_STAT_DATA_COUNT).collect::<Vec<_>>();
        for index in 0..self.damage_attr_amplifications.len() {
            indices.push(FIXED_STAT_DATA_COUNT + index);
            indices.push(FIXED_STAT_DATA_COUNT + self.damage_attr_amplifications.len() + index);
        }
        indices
    }

    pub fn get_all_contributing_entity_ids(&self) -> Vec<u64> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for index in self.iterate_stat_datas() {
            let stat = self.get_stat_data_ref(index);
            for modification in &stat.modified_values {
                if modification.values.is_empty() || !seen.insert(modification.source_entity_id) {
                    continue;
                }
                out.push(modification.source_entity_id);
            }
        }
        out.sort_unstable();
        out
    }

    pub fn get_skill_status_effect_multiplier(&self, skill_id: u32, skill_groups: &[u32]) -> f64 {
        let mut multiplier = self
            .skill_status_effect_multiplier
            .get(&skill_id)
            .copied()
            .unwrap_or_default();
        for group_id in skill_groups {
            multiplier += self
                .skill_group_status_effect_multiplier
                .get(group_id)
                .copied()
                .unwrap_or_default();
        }
        multiplier
    }

    pub fn get_skill_attack_power_multiplier(&self, skill_id: u32) -> f64 {
        self.skill_attack_power_multiplier
            .get(&skill_id)
            .copied()
            .unwrap_or_default()
    }

    pub fn get_skill_identity_category(
        &self,
        skill_id: u32,
        runtime_data: Option<&SkillRuntimeData>,
    ) -> Option<String> {
        self.resolve_skill_identity_category(skill_id, runtime_data)
    }

    pub fn get_main_stat(&self) -> &StatData {
        let int_self = self.int_stat.self_value();
        let dex_self = self.dex_stat.self_value();
        let str_self = self.str_stat.self_value();
        if int_self >= dex_self && int_self >= str_self {
            return &self.int_stat;
        }
        if dex_self >= int_self && dex_self >= str_self {
            return &self.dex_stat;
        }
        &self.str_stat
    }

    pub fn get_main_stat_calculated(&self) -> StatData {
        let int_self = self.int_stat.self_value();
        let dex_self = self.dex_stat.self_value();
        let str_self = self.str_stat.self_value();
        if int_self >= dex_self && int_self >= str_self {
            return self.int_stat.mad(&self.int_multiplier_stat);
        }
        if dex_self >= int_self && dex_self >= str_self {
            return self.dex_stat.mad(&self.dex_multiplier_stat);
        }
        self.str_stat.mad(&self.str_multiplier_stat)
    }

    fn handle_external_addon(
        &mut self,
        addon: &crate::models::ExternalResourceAddon,
        owner_id: u64,
        class_id: u32,
        source: StatSource,
    ) {
        self.handle_external_addon_with_priority(
            addon,
            owner_id,
            class_id,
            source,
            STAT_PRIORITY_DEFAULT,
        );
    }

    fn handle_external_addon_with_priority(
        &mut self,
        addon: &crate::models::ExternalResourceAddon,
        owner_id: u64,
        class_id: u32,
        source: StatSource,
        source_priority: i32,
    ) {
        match addon.addon_type.as_str() {
            "stat" => self.add_stat_by_name_with_priority(
                &addon.stat_type,
                addon.key_value,
                owner_id,
                source,
                source_priority,
            ),
            "combat_effect" => {
                if let Some(combat_effect) = COMBAT_EFFECT_DATA.get(&(addon.key_index as i32)) {
                    for effect in &combat_effect.effects {
                        self.active_combat_effects.push(ActiveCombatEffect {
                            combat_effect_id: addon.key_index,
                            effect: Arc::new(effect.clone()),
                            owner_id,
                            source: source.clone(),
                        });
                    }
                }
            }
            "ability_point" | "ability_point_passive" => {
                self.handle_ability_point(addon, owner_id, class_id, source, source_priority)
            }
            "ability_feature" => self.handle_ability_feature(addon, owner_id),
            "skill_feature" => {
                if EXTERNAL_ADDON_SKILL_FEATURE_DATA.contains_key(&addon.key_index) {
                    self.active_addon_skill_features
                        .push(ActiveAddonSkillFeature {
                            feature_id: addon.key_index,
                            owner_id,
                        });
                }
            }
            "attack_power_amplify_multiplier" => {
                self.ally_attack_power_power
                    .add_self(addon.key_value as f64 / 10000.0, source);
            }
            "skill_group_status_effect_stat_multiplier" => {
                *self
                    .skill_group_status_effect_multiplier
                    .entry(addon.key_index)
                    .or_default() += addon.key_value as f64 / 10000.0;
            }
            "skill_attack_power_amplify_multiplier" => {
                *self
                    .skill_attack_power_multiplier
                    .entry(addon.key_index)
                    .or_default() += addon.key_value as f64 / 10000.0;
            }
            "skill_status_effect_stat_multiplier" => {
                *self
                    .skill_status_effect_multiplier
                    .entry(addon.key_index)
                    .or_default() += addon.key_value as f64 / 10000.0;
            }
            "ark_passive_point"
            | "party_without_self_heal"
            | "party_without_self_shield"
            | "skill_group_cooldown_reduction"
            | "identity_gauge"
            | "mana_reduction" => {}
            "class_option" => self.handle_class_option(
                addon.key_index,
                owner_id,
                class_id,
                source,
                source_priority,
            ),
            _ => {}
        }
    }

    fn handle_ability_feature(
        &mut self,
        addon: &crate::models::ExternalResourceAddon,
        owner_id: u64,
    ) {
        if let Some(ability) = EXTERNAL_ABILITY_DATA.get(&addon.key_index)
            && let Some(level) = ability.levels.get(&(addon.key_value as u32))
        {
            self.add_identified_ability_feature(
                addon.key_index,
                &ability.feature_type,
                addon.key_value as u32,
                &level.values,
                owner_id,
            );
        }
    }

    fn handle_ability_point(
        &mut self,
        addon: &crate::models::ExternalResourceAddon,
        owner_id: u64,
        class_id: u32,
        _source: StatSource,
        source_priority: i32,
    ) {
        if let Some((ability_id, level)) = addon.resolve_ability_point(&EXTERNAL_ABILITY_DATA) {
            let nested_source = StatSource::Ability(ability_id);
            for nested in &level.addons {
                self.handle_external_addon_with_priority(
                    nested,
                    owner_id,
                    class_id,
                    nested_source.clone(),
                    source_priority,
                );
            }
        }
    }

    fn handle_class_option(
        &mut self,
        key_index: u32,
        owner_id: u64,
        class_id: u32,
        source: StatSource,
        source_priority: i32,
    ) {
        if let Some(option) = EXTERNAL_ITEM_CLASS_OPTION_DATA.get(&key_index)
            && let Some(class_addon) = option.class_options.get(&class_id)
        {
            self.handle_external_addon_with_priority(
                class_addon,
                owner_id,
                class_id,
                source,
                source_priority,
            );
        }
    }

    fn add_stat_by_name(&mut self, name: &str, stat_value: i64, owner_id: u64, source: StatSource) {
        self.add_stat_by_name_with_priority(
            name,
            stat_value,
            owner_id,
            source,
            STAT_PRIORITY_DEFAULT,
        );
    }

    fn add_stat_by_name_with_priority(
        &mut self,
        name: &str,
        stat_value: i64,
        owner_id: u64,
        source: StatSource,
        source_priority: i32,
    ) {
        let value_as_multiplier = stat_value as f64 / 10000.0;
        match name {
            "int" => self.int_stat.add_with_priority(
                stat_value as f64,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "agi" => self.dex_stat.add_with_priority(
                stat_value as f64,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "str" => self.str_stat.add_with_priority(
                stat_value as f64,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "int_x" => self.int_multiplier_stat.add_with_priority(
                value_as_multiplier,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "agi_x" => self.dex_multiplier_stat.add_with_priority(
                value_as_multiplier,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "str_x" => self.str_multiplier_stat.add_with_priority(
                value_as_multiplier,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "char_attack_dam" => {}
            "criticalhit" => self.critical_hit_stat.add_with_priority(
                stat_value as f64,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "hp" => self.runtime_state.current_hp = stat_value,
            "max_hp" => self.runtime_state.max_hp = stat_value,
            "mp" => self.runtime_state.current_mp = stat_value,
            "max_mp" => self.runtime_state.max_mp = stat_value,
            "combat_mp_recovery" => self.runtime_state.combat_mp_recovery = stat_value,
            "critical_hit_rate" => self.critical_hit_rate.add_with_priority(
                value_as_multiplier,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "critical_dam_rate" => self.critical_damage_rate.add_with_priority(
                value_as_multiplier,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "weapon_dam" => self.weapon_power.add_with_priority(
                stat_value as f64,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "weapon_dam_x" => self.weapon_dam_x.add_with_priority(
                value_as_multiplier,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "attack_power_rate" => self.attack_power_rate.add_with_priority(
                value_as_multiplier,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "evolution_dam_rate" => self.evolution_damage.add_with_priority(
                value_as_multiplier,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "stigma_power_rate" => self.ally_brand_power.add_with_priority(
                value_as_multiplier,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "move_speed_rate" => self.move_speed_rate.add_with_priority(
                value_as_multiplier,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "base_damage_addend" => self.base_damage_addend.add_with_priority(
                stat_value as f64,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "base_damage_rate" => self.attack_power_base_multiplier.add_with_priority(
                value_as_multiplier,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "attack_speed_rate" => self.attack_speed_rate.add_with_priority(
                value_as_multiplier,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "attack_power_addend" => self.attack_power_addend.add_with_priority(
                stat_value as f64,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "attack_power_addend_2" => self.attack_power_addend_2.add_with_priority(
                stat_value as f64,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "attack_power_sub_rate_1" => self.attack_power_sub_rate_1.add_with_priority(
                value_as_multiplier,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "attack_power_sub_rate_2" => self.attack_power_sub_rate_2.add_with_priority(
                value_as_multiplier,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "skill_damage_sub_rate_1" => self.skill_damage_sub_rate_1.add_with_priority(
                value_as_multiplier,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "skill_damage_sub_rate_2" => self.skill_damage_sub_rate_2.add_with_priority(
                value_as_multiplier,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "skill_damage_rate" => self.skill_damage_rate.add_with_priority(
                value_as_multiplier,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "ultimate_awakening_dam_rate" | "awakening_dam_rate" => {
                self.ultimate_awakening_damage_rate.add_with_priority(
                    value_as_multiplier,
                    self.owner_id,
                    owner_id,
                    source,
                    source_priority,
                )
            }
            "dark_dam_rate" => self.damage_attr_rates[6].add_with_priority(
                value_as_multiplier,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "holy_dam_rate" => self.damage_attr_rates[7].add_with_priority(
                value_as_multiplier,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "earth_dam_rate" => self.damage_attr_rates[5].add_with_priority(
                value_as_multiplier,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "electricity_dam_rate" => self.damage_attr_rates[3].add_with_priority(
                value_as_multiplier,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "fire_dam_rate" => self.damage_attr_rates[1].add_with_priority(
                value_as_multiplier,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "ice_dam_rate" => self.damage_attr_rates[2].add_with_priority(
                value_as_multiplier,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "elements_dam_rate" => {
                self.add_stat_by_name_with_priority(
                    "dark_dam_rate",
                    stat_value,
                    owner_id,
                    source.clone(),
                    source_priority,
                );
                self.add_stat_by_name_with_priority(
                    "holy_dam_rate",
                    stat_value,
                    owner_id,
                    source.clone(),
                    source_priority,
                );
                self.add_stat_by_name_with_priority(
                    "earth_dam_rate",
                    stat_value,
                    owner_id,
                    source.clone(),
                    source_priority,
                );
                self.add_stat_by_name_with_priority(
                    "electricity_dam_rate",
                    stat_value,
                    owner_id,
                    source.clone(),
                    source_priority,
                );
                self.add_stat_by_name_with_priority(
                    "fire_dam_rate",
                    stat_value,
                    owner_id,
                    source.clone(),
                    source_priority,
                );
                self.add_stat_by_name_with_priority(
                    "ice_dam_rate",
                    stat_value,
                    owner_id,
                    source.clone(),
                    source_priority,
                );
            }
            "identity_value1" => self.spec_bonus_identity_1.add_with_priority(
                value_as_multiplier,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "identity_value2" => self.spec_bonus_identity_2.add_with_priority(
                value_as_multiplier,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "identity_value3" => self.spec_bonus_identity_3.add_with_priority(
                value_as_multiplier,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "def_pen_rate" => self.physical_penetration_rate.add_with_priority(
                value_as_multiplier,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            "res_pen_rate" => self.magical_penetration_rate.add_with_priority(
                value_as_multiplier,
                self.owner_id,
                owner_id,
                source,
                source_priority,
            ),
            _ => {}
        }
    }

    fn apply_base_inspect_bonuses(&mut self) {
        self.dex_stat
            .add_self(ROSTER_MAIN_STAT_BONUS, StatSource::Roster);
        self.int_stat
            .add_self(ROSTER_MAIN_STAT_BONUS, StatSource::Roster);
        self.str_stat
            .add_self(ROSTER_MAIN_STAT_BONUS, StatSource::Roster);

        self.dex_multiplier_stat.set_self(
            self.dex_multiplier_stat
                .value()
                .min(SKIN_MAIN_STAT_MULTIPLIER_CAP),
            StatSource::Skin,
        );
        self.int_multiplier_stat.set_self(
            self.int_multiplier_stat
                .value()
                .min(SKIN_MAIN_STAT_MULTIPLIER_CAP),
            StatSource::Skin,
        );
        self.str_multiplier_stat.set_self(
            self.str_multiplier_stat
                .value()
                .min(SKIN_MAIN_STAT_MULTIPLIER_CAP),
            StatSource::Skin,
        );

        self.dex_multiplier_stat
            .add_self(PET_MAIN_STAT_MULTIPLIER, StatSource::Pet);
        self.int_multiplier_stat
            .add_self(PET_MAIN_STAT_MULTIPLIER, StatSource::Pet);
        self.str_multiplier_stat
            .add_self(PET_MAIN_STAT_MULTIPLIER, StatSource::Pet);
        self.skill_damage_rate
            .add_self(PET_SKILL_DAMAGE_RATE, StatSource::Pet);
        self.critical_hit_stat
            .add_self(ROSTER_CRITICAL_HIT_BONUS, StatSource::Roster);
    }

    fn apply_stat_pair_fallback(&mut self, stat_pairs: &HashMap<u8, i64>) {
        for (stat_id, value) in stat_pairs {
            let Some(ty) = StatType::from_raw(*stat_id as u32) else {
                log::error!("Unknown stat_id {stat_id} in stat pair fallback.");
                continue;
            };
            match ty {
                StatType::CRITICALHIT => {
                    self.critical_hit_rate.add_self(
                        (*value as f64 / 27.94) * 0.01,
                        StatSource::InspectStatDerived(StatType::CRITICALHIT),
                    );
                }
                StatType::RAPIDITY => {
                    let rapidity_bonus = *value as f64 * 0.01717757 * 0.01;
                    self.move_speed_rate.add_self(
                        rapidity_bonus,
                        StatSource::InspectStatDerived(StatType::RAPIDITY),
                    );
                    self.attack_speed_rate.add_self(
                        rapidity_bonus,
                        StatSource::InspectStatDerived(StatType::RAPIDITY),
                    );
                }
                StatType::BASE_DAMAGE_RATE => {
                    self.attack_power_base_multiplier.set_self(
                        *value as f64 / 10000.0,
                        StatSource::InspectStatDerived(StatType::BASE_DAMAGE_RATE),
                    );
                }
                StatType::IDENTITY_VALUE1 => {
                    self.spec_bonus_identity_1.set_self(
                        *value as f64 / 10000.0,
                        StatSource::InspectStatDerived(StatType::IDENTITY_VALUE1),
                    );
                }
                StatType::IDENTITY_VALUE2 => {
                    self.spec_bonus_identity_2.set_self(
                        *value as f64 / 10000.0,
                        StatSource::InspectStatDerived(StatType::IDENTITY_VALUE2),
                    );
                }
                StatType::IDENTITY_VALUE3 => {
                    self.spec_bonus_identity_3.set_self(
                        *value as f64 / 10000.0,
                        StatSource::InspectStatDerived(StatType::IDENTITY_VALUE3),
                    );
                }
                StatType::HP => self.runtime_state.current_hp = *value,
                StatType::MAX_HP => self.runtime_state.max_hp = *value,
                StatType::MP => self.runtime_state.current_mp = *value,
                StatType::MAX_MP => self.runtime_state.max_mp = *value,
                StatType::COMBAT_MP_RECOVERY => self.runtime_state.combat_mp_recovery = *value,
                _ => {}
            }
        }
    }

    fn for_each_stat<F: FnMut(&StatData)>(&self, mut f: F) {
        f(&self.weapon_power);
        f(&self.weapon_dam_x);
        f(&self.base_damage_addend);
        f(&self.attack_power_base_multiplier);
        f(&self.attack_power_rate);
        f(&self.str_stat);
        f(&self.dex_stat);
        f(&self.int_stat);
        f(&self.str_multiplier_stat);
        f(&self.dex_multiplier_stat);
        f(&self.int_multiplier_stat);
        f(&self.critical_hit_stat);
        f(&self.move_speed_rate);
        f(&self.attack_speed_rate);
        f(&self.ally_identity_damage_power);
        f(&self.ally_attack_power_power);
        f(&self.ally_brand_power);
        f(&self.evolution_damage);
        f(&self.modify_damage_combat_effect);
        f(&self.domination_damage_rate);
        f(&self.broken_bone_damage_rate);
        f(&self.npc_action_weakness_damage_rate);
        f(&self.stagger_combat_effect_damage_rate);
        f(&self.target_physical_inc_rate);
        f(&self.target_physical_inc_sub_rate_1);
        f(&self.target_physical_inc_sub_rate_2);
        f(&self.target_magical_inc_rate);
        f(&self.target_magical_inc_sub_rate_1);
        f(&self.target_magical_inc_sub_rate_2);
        f(&self.target_elemental_damage_taken_rate);

        f(&self.spec_bonus_identity_1);
        f(&self.spec_bonus_identity_2);
        f(&self.spec_bonus_identity_3);
        f(&self.critical_hit_rate);
        f(&self.critical_damage_rate);
        f(&self.critical_damage_rate_2);
        f(&self.attack_power_addend);
        f(&self.attack_power_addend_2);
        f(&self.attack_power_sub_rate_1);
        f(&self.attack_power_sub_rate_2);
        f(&self.skill_damage_sub_rate_1);
        f(&self.skill_damage_sub_rate_2);
        f(&self.skill_damage_rate);
        f(&self.ultimate_awakening_damage_rate);
        f(&self.move_speed_to_damage_rate);
        f(&self.critical_hit_to_damage_rate);
        f(&self.physical_defense_break);
        f(&self.magical_defense_break);
        f(&self.physical_defense_x_break);
        f(&self.magical_defense_x_break);
        f(&self.physical_penetration_rate);
        f(&self.magical_penetration_rate);
        f(&self.identity_penetration);
        f(&self.tripod_penetration);
        f(&self.outgoing_dmg_stat_amp);
        f(&self.skill_damage_amplify);
        f(&self.front_attack_amplify);
        f(&self.back_attack_amplify);
        f(&self.physical_critical_damage_amplify);
        f(&self.magical_critical_damage_amplify);
        for index in 0..self.damage_attr_amplifications.len() {
            f(&self.damage_attr_amplifications[index]);
            f(&self.damage_attr_rates[index]);
        }
    }

    fn for_each_stat_mut<F: FnMut(&mut StatData)>(&mut self, mut f: F) {
        f(&mut self.weapon_power);
        f(&mut self.weapon_dam_x);
        f(&mut self.base_damage_addend);
        f(&mut self.attack_power_base_multiplier);
        f(&mut self.attack_power_rate);
        f(&mut self.str_stat);
        f(&mut self.dex_stat);
        f(&mut self.int_stat);
        f(&mut self.str_multiplier_stat);
        f(&mut self.dex_multiplier_stat);
        f(&mut self.int_multiplier_stat);
        f(&mut self.critical_hit_stat);
        f(&mut self.move_speed_rate);
        f(&mut self.attack_speed_rate);
        f(&mut self.ally_identity_damage_power);
        f(&mut self.ally_attack_power_power);
        f(&mut self.ally_brand_power);
        f(&mut self.evolution_damage);
        f(&mut self.modify_damage_combat_effect);
        f(&mut self.domination_damage_rate);
        f(&mut self.broken_bone_damage_rate);
        f(&mut self.npc_action_weakness_damage_rate);
        f(&mut self.stagger_combat_effect_damage_rate);
        f(&mut self.target_physical_inc_rate);
        f(&mut self.target_physical_inc_sub_rate_1);
        f(&mut self.target_physical_inc_sub_rate_2);
        f(&mut self.target_magical_inc_rate);
        f(&mut self.target_magical_inc_sub_rate_1);
        f(&mut self.target_magical_inc_sub_rate_2);
        f(&mut self.target_elemental_damage_taken_rate);

        f(&mut self.spec_bonus_identity_1);
        f(&mut self.spec_bonus_identity_2);
        f(&mut self.spec_bonus_identity_3);
        f(&mut self.critical_hit_rate);
        f(&mut self.critical_damage_rate);
        f(&mut self.critical_damage_rate_2);
        f(&mut self.attack_power_addend);
        f(&mut self.attack_power_addend_2);
        f(&mut self.attack_power_sub_rate_1);
        f(&mut self.attack_power_sub_rate_2);
        f(&mut self.skill_damage_sub_rate_1);
        f(&mut self.skill_damage_sub_rate_2);
        f(&mut self.skill_damage_rate);
        f(&mut self.ultimate_awakening_damage_rate);
        f(&mut self.move_speed_to_damage_rate);
        f(&mut self.critical_hit_to_damage_rate);
        f(&mut self.physical_defense_break);
        f(&mut self.magical_defense_break);
        f(&mut self.physical_defense_x_break);
        f(&mut self.magical_defense_x_break);
        f(&mut self.physical_penetration_rate);
        f(&mut self.magical_penetration_rate);
        f(&mut self.identity_penetration);
        f(&mut self.tripod_penetration);
        f(&mut self.outgoing_dmg_stat_amp);
        f(&mut self.skill_damage_amplify);
        f(&mut self.front_attack_amplify);
        f(&mut self.back_attack_amplify);
        f(&mut self.physical_critical_damage_amplify);
        f(&mut self.magical_critical_damage_amplify);
        for index in 0..self.damage_attr_amplifications.len() {
            f(&mut self.damage_attr_amplifications[index]);
            f(&mut self.damage_attr_rates[index]);
        }
    }
}

fn debug_stat_data_value(stat: &StatData) -> Value {
    json!({
        "operation_type": format!("{:?}", stat.operation_type),
        "value": debug_float_value(stat.value()),
        "self_value": debug_float_value(stat.self_value()),
        "self_values": stat.self_values.iter().map(|value| {
            json!({
                "value": debug_float_value(value.value),
                "source": format!("{:?}", value.source),
            })
        }).collect::<Vec<_>>(),
        "modified_values": stat.modified_values.iter().map(|modification| {
            json!({
                "source_entity_id": modification.source_entity_id,
                "source_priority": modification.source_priority,
                "value": debug_float_value(modification.get_value(stat.operation_type)),
                "values": modification.values.iter().map(|value| {
                    json!({
                        "value": debug_float_value(value.value),
                        "source": format!("{:?}", value.source),
                    })
                }).collect::<Vec<_>>(),
            })
        }).collect::<Vec<_>>(),
    })
}

fn debug_float_value(value: f64) -> Value {
    if value.is_finite() {
        json!(value)
    } else {
        json!({
            "non_finite": format!("{value:?}"),
        })
    }
}

fn calculate_move_speed_to_damage_bonus(move_speed_rate: f64, rate: f64, capped_ms: bool) -> f64 {
    let move_speed_bonus = if capped_ms {
        move_speed_rate.min(MOVE_SPEED_ATTACK_SPEED_CAP)
    } else {
        move_speed_rate
    };
    move_speed_bonus * rate
}

fn stat_name_from_id(stat_id: u8) -> Option<String> {
    stat_type_name_from_id(stat_id as u32)
}

fn damage_attr_to_index(damage_attr: Option<u8>) -> Option<usize> {
    match damage_attr {
        Some(value @ 0..=7) => Some(value as usize),
        _ => None,
    }
}

fn is_critical(hit_flag: &HitFlag) -> bool {
    matches!(hit_flag, HitFlag::CRITICAL | HitFlag::DOT_CRITICAL)
}

pub(super) fn precise_dagger_stats(values: &[i64]) -> impl Iterator<Item = (&'static str, i64)> {
    // Both values are magnitudes in basis points. Only crit damage is a penalty.
    values
        .first()
        .map(|&bonus| ("critical_hit_rate", bonus))
        .into_iter()
        .chain(
            values
                .get(1)
                .map(|&penalty| ("critical_dam_rate", -penalty)),
        )
}

fn normalize_feature_type(feature_type: &str) -> &str {
    feature_type.strip_prefix("ap_").unwrap_or(feature_type)
}

fn damage_attr_debug_name(index: usize) -> Option<&'static str> {
    match index {
        0 => Some("NONE"),
        1 => Some("FIRE"),
        2 => Some("ICE"),
        3 => Some("ELECTRICITY"),
        4 => Some("WIND"),
        5 => Some("EARTH"),
        6 => Some("DARK"),
        7 => Some("HOLY"),
        _ => None,
    }
}

fn get_damage_splits(damage: f64, factors: &[f64]) -> Vec<f64> {
    let count = factors.len();
    let mut pieces = vec![0.0; count + 1];
    if count == 0 {
        pieces[0] = damage;
        return pieces;
    }

    DAMAGE_SPLIT_SCRATCH.with(|scratch_cell| {
        let mut scratch = scratch_cell.borrow_mut();
        let DamageSplitScratch {
            elementary_symmetric,
            excluded_symmetric,
            weights,
        } = &mut *scratch;

        // Group the Shapley sum by subset size over each contributor's remaining damage
        // fraction 1 / (1 + factor). Products of remaining damage stay finite when removing a
        // bonus leaves zero damage (an infinite factor), unlike products of (1 + factor).
        // The elementary symmetric coefficients contain the summed product for every subset
        // of a given size, avoiding explicit enumeration of all 2^count subsets.
        elementary_symmetric.resize(count + 1, 0.0);
        elementary_symmetric.fill(0.0);
        elementary_symmetric[0] = 1.0;
        for (factor_index, factor) in factors.iter().copied().enumerate() {
            let remaining_damage = 1.0 / (1.0 + factor);
            for degree in (1..=factor_index + 1).rev() {
                elementary_symmetric[degree] += remaining_damage * elementary_symmetric[degree - 1];
            }
        }

        let base_damage = elementary_symmetric[count];
        pieces[0] = base_damage * damage;

        weights.resize(count, 0.0);
        weights[0] = 1.0 / count as f64;
        let mut binomial = 1.0;
        for degree in 1..count {
            binomial *= (count - degree) as f64 / degree as f64;
            weights[degree] = 1.0 / (count as f64 * binomial);
        }

        excluded_symmetric.resize(count, 0.0);
        for (index, factor) in factors.iter().copied().enumerate() {
            let remaining_damage = 1.0 / (1.0 + factor);
            excluded_symmetric[0] = 1.0;
            let mut weighted_sum = weights[0];
            for degree in 1..count {
                // e[k] = q[k] + remaining_damage * q[k - 1], where q is the
                // polynomial with this contributor excluded.
                excluded_symmetric[degree] = elementary_symmetric[degree]
                    - remaining_damage * excluded_symmetric[degree - 1];
                weighted_sum += excluded_symmetric[degree] * weights[degree];
            }
            // The contributor removes this fraction of the damage present with it.
            let removed_fraction = 1.0 - remaining_damage;
            pieces[index + 1] = removed_fraction * weighted_sum * damage;
        }
    });

    pieces
}

#[cfg(test)]
mod critical_tier_tests {
    use super::*;

    fn stats(rate: f64) -> PlayerStats {
        let mut stats = PlayerStats::default();
        stats
            .attack_power_addend_2
            .set_self(100.0, StatSource::Test);
        stats.critical_hit_rate.set_self(rate, StatSource::Test);
        stats.critical_damage_rate.set_self(1.5, StatSource::Test);
        stats
            .critical_damage_rate_2
            .set_self(0.25, StatSource::Test);
        stats
    }

    fn power(stats: &PlayerStats, flag: HitFlag, damage_type: u8, average: bool) -> f64 {
        stats
            .calculate_final_attack_power(
                &HitOption::NONE,
                &flag,
                None,
                damage_type,
                false,
                true,
                true,
                average,
                None,
            )
            .value()
    }

    #[test]
    fn expected_power_and_hit_variance_account_for_fractional_crit_tiers() {
        // A 1600 hit deals 5000 at tier one, then gains 3000 per additional tier.
        for (rate, average, variance) in [
            (-0.1, 1600, 0.0),
            (0.5, 3300, 2_890_000.0),
            (1.0, 5000, 0.0),
            (1.25, 5750, 1_687_500.0),
            (5.5, 17000, 0.0),
        ] {
            let stats = stats(rate);
            let hit = stats.hit_crit_metrics(1600, &HitFlag::NORMAL, 0).unwrap();
            assert_eq!(hit.average, average, "rate {rate}");
            assert_eq!(hit.variance, variance, "rate {rate}");
            let base = power(&stats, HitFlag::NORMAL, 0, false);
            let multiplier = power(&stats, HitFlag::NORMAL, 0, true) / base;
            assert!(
                (multiplier - average as f64 / 1600.0).abs() < 1e-9,
                "rate {rate}"
            );
        }
    }

    #[test]
    fn crit_amplification_applies_once_and_respects_a_lower_rate_cap() {
        let mut stats = stats(2.0);
        stats
            .physical_critical_damage_amplify
            .set_self(0.25, StatSource::Test);
        stats
            .magical_critical_damage_amplify
            .set_self(0.50, StatSource::Test);
        let base = power(&stats, HitFlag::NORMAL, 0, false);
        assert!((power(&stats, HitFlag::NORMAL, 0, true) / base - 6.25).abs() < 1e-9);
        assert!((power(&stats, HitFlag::NORMAL, 1, true) / base - 7.5).abs() < 1e-9);
        stats.critical_hit_rate_cap = 0.8;
        assert!((power(&stats, HitFlag::NORMAL, 0, true) / base - 3.325).abs() < 1e-9);
        let hit = stats.hit_crit_metrics(1600, &HitFlag::NORMAL, 0).unwrap();
        assert_eq!((hit.crit_rate_raw, hit.crit_rate_capped), (2.0, 0.8));
    }

    #[test]
    fn external_crit_rate_still_contributes_above_one_guaranteed_tier() {
        let mut stats = stats(1.0);
        stats.owner_id = 1;
        stats
            .critical_hit_rate
            .add_modification(0.5, 2, StatSource::SkillBuff(7));
        let full = power(&stats, HitFlag::NORMAL, 0, true);
        let portion = stats.get_damage_portion_contributed_from_entity_id(
            2,
            full,
            &HitOption::NONE,
            &HitFlag::NORMAL,
            None,
            0,
            false,
            true,
            true,
            true,
        );
        // The extra half tier raises the multiplier from 3.125 to 4.0625.
        assert!((portion - 3.0 / 13.0).abs() < 1e-9);
        assert_eq!(stats.critical_hit_rate.value(), 1.5);
    }

    #[test]
    fn observed_tiers_follow_the_hit_flag_and_reset_between_snapshots() {
        let mut source = stats(1.5);
        source.observed_critical_tier = Some(2);
        let mut snapshot = PlayerStats::default();
        snapshot.restore_from(&source);
        source.clear();
        assert_eq!(source.observed_critical_tier, None);
        let base = power(&snapshot, HitFlag::NORMAL, 0, false);
        assert_eq!(power(&snapshot, HitFlag::CRITICAL, 0, false) / base, 5.0);
        for tier in [None, Some(0)] {
            snapshot.observed_critical_tier = tier;
            let single = snapshot
                .hit_crit_metrics(25000, &HitFlag::CRITICAL, 0)
                .unwrap();
            assert_eq!((single.without_crit, single.all_crit), (8000, 40000));
        }
        snapshot.observed_critical_tier = Some(3);
        let high = snapshot
            .hit_crit_metrics(55001, &HitFlag::CRITICAL, 0)
            .unwrap();
        assert_eq!((high.without_crit, high.all_crit), (8000, 55001));
    }
}

#[cfg(test)]
mod base_damage_addend_tests {
    use super::*;

    fn stats(base_rate: i64) -> PlayerStats {
        let mut stats = PlayerStats {
            owner_id: 1,
            ..Default::default()
        };
        for (name, value) in [
            ("int", 6000),
            ("int_x", 2500),
            ("weapon_dam", 1000),
            ("weapon_dam_x", 2500),
            ("base_damage_rate", base_rate),
        ] {
            stats.add_stat(name, value, 1, StatSource::Test);
        }
        stats
    }

    fn final_ap(stats: &PlayerStats) -> f64 {
        stats
            .calculate_final_attack_power(
                &HitOption::NONE,
                &HitFlag::NORMAL,
                None,
                0,
                false,
                true,
                false,
                false,
                None,
            )
            .value()
    }

    fn assert_close(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() < 1e-8,
            "expected {expected}, got {actual}"
        );
    }

    #[test]
    fn flat_base_ap_is_added_after_the_square_root_before_base_and_later_rates() {
        // Independently pinned from (1250 + flat base AP) * (1 + base AP rate).
        for (addend, rate, expected) in [
            (0, 2000, 1500.0),
            (850, 2000, 2520.0),
            (2030, 2000, 3936.0),
            (9050, 2000, 12360.0),
            (237, 0, 1487.0),
        ] {
            let mut stats = stats(rate);
            stats.handle_external_addon(
                &crate::models::ExternalResourceAddon {
                    addon_type: "stat".to_string(),
                    stat_type: "base_damage_addend".to_string(),
                    key_value: addend,
                    ..Default::default()
                },
                1,
                204,
                StatSource::Test,
            );
            stats.add_stat("attack_power_addend_2", 50, 1, StatSource::Test);
            stats.add_stat("attack_power_addend", 200, 2, StatSource::Test);
            stats.add_stat("attack_power_rate", 1000, 1, StatSource::Test);
            stats.add_stat("attack_power_sub_rate_1", 2000, 1, StatSource::Test);
            assert_close(stats.calculate_base_attack_power().value(), expected);
            assert_close(stats.calculate_self_attack_power(), expected + 50.0);
            assert_close(
                stats.calculate_attack_power_pre_multipliers().value(),
                expected + 250.0,
            );
            assert_close(
                stats.calculate_stat_sheet_attack_power(),
                (expected + 250.0) * 1.1,
            );
            assert_close(final_ap(&stats), (expected + 250.0) * 1.32);
            assert_eq!(
                stats
                    .calculate_final_attack_power(
                        &HitOption::NONE,
                        &HitFlag::NORMAL,
                        None,
                        0,
                        true,
                        true,
                        false,
                        false,
                        None
                    )
                    .value(),
                1.0
            );
        }
    }

    #[test]
    fn flat_base_ap_remains_when_the_square_root_component_is_zero() {
        for (weapon, main) in [(0, 0), (0, 6000), (1000, 0)] {
            let mut stats = PlayerStats {
                owner_id: 1,
                ..Default::default()
            };
            stats.add_stat("weapon_dam", weapon, 1, StatSource::Test);
            stats.add_stat("int", main, 1, StatSource::Test);
            stats.add_stat("base_damage_addend", 850, 1, StatSource::Test);
            stats.add_stat("base_damage_rate", 2000, 1, StatSource::Test);
            assert_close(stats.calculate_base_attack_power().value(), 1020.0);
        }
    }

    #[test]
    fn flat_base_ap_survives_clone_restore_debug_and_contribution_removal_then_clears() {
        let mut stats = stats(2000);
        stats.add_stat("base_damage_addend", 200, 0, StatSource::Inspect);
        stats.add_stat("base_damage_addend", 300, 1, StatSource::InspectDerived);
        stats.add_stat_from_source_with_priority(
            "base_damage_addend",
            250,
            2,
            StatSource::SkillBuff(900_000_115),
            STAT_PRIORITY_SUPPORT,
        );
        assert_close(final_ap(&stats), 2400.0);
        assert_eq!(stats.get_all_contributing_entity_ids(), vec![2]);
        assert_close(
            stats.get_damage_increase_contributed_from_entity_id(
                2,
                2400.0,
                &HitOption::NONE,
                &HitFlag::NORMAL,
                None,
                0,
                false,
                true,
                false,
                false,
            ),
            1.0 / 7.0,
        );
        assert_close(
            stats.get_damage_increase_contributed_from_all_entity_ids(
                2400.0,
                &HitOption::NONE,
                &HitFlag::NORMAL,
                None,
                0,
                false,
                true,
                false,
                false,
            ),
            1.0 / 7.0,
        );
        let cloned = stats.clone();
        let mut restored = PlayerStats::default();
        restored.restore_from(&stats);
        stats.clear();
        assert_eq!(stats.calculate_base_attack_power().value(), 0.0);
        for copy in [cloned, restored.clone()] {
            assert_close(final_ap(&copy), 2400.0);
            let indices: Vec<_> = copy
                .iterate_stat_datas()
                .into_iter()
                .filter(|index| copy.get_stat_data_name(*index) == "base_damage_addend_")
                .collect();
            assert_eq!(indices.len(), 1);
            let stat = copy.get_stat_data_ref(indices[0]);
            assert_eq!(stat.self_value(), 500.0);
            assert_eq!(stat.self_values.len(), 2);
            assert_eq!(
                stat.modified_values[0].source_priority,
                STAT_PRIORITY_SUPPORT
            );
            let debug = copy.debug_dump_value();
            let row = debug["stat_datas"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row[0] == "base_damage_addend_")
                .unwrap();
            assert_eq!(row[1]["value"], 750.0);
            assert_eq!(row[1]["modified_values"][0]["source_entity_id"], 2);
        }
        restored.restore_from(&stats);
        assert_eq!(restored.calculate_base_attack_power().value(), 0.0);
        assert!(restored.get_all_contributing_entity_ids().is_empty());
    }
}

#[cfg(test)]
mod code_port_tests {
    use super::*;
    use crate::live::test_data::{POINT_ABILITY_ID, POINT_ABILITY_SKILL_ID};
    use crate::models::ExternalResourceAddon;

    #[test]
    fn ability_registration_keeps_distinct_ids_and_the_highest_exact_level() {
        let mut stats = PlayerStats::default();
        stats.add_identified_ability_feature(20, "ag_alpha_next_skill_enhance", 1, &[100], 9);
        stats.add_identified_ability_feature(10, "ag_alpha_next_skill_enhance", 1, &[200], 10);
        stats.add_identified_ability_feature(20, "ag_alpha_next_skill_enhance", 2, &[300], 3);
        stats.add_identified_ability_feature(20, "ag_alpha_next_skill_enhance", 1, &[900], 1);
        let registrations: Vec<_> = stats
            .active_ability_features
            .iter()
            .map(|feature| {
                (
                    feature.ability_id,
                    feature.level,
                    feature.owner_id,
                    feature.values[0],
                )
            })
            .collect();
        assert_eq!(registrations, vec![(20, 2, 3, 300), (10, 1, 10, 200)]);
    }

    #[test]
    fn runtime_ability_points_select_the_resolved_level_without_clamping() {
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
                let mut stats = PlayerStats {
                    owner_id: 17,
                    ..Default::default()
                };
                stats.handle_external_addon(&addon, 19, 204, StatSource::Test);
                assert_eq!(
                    stats
                        .skill_status_effect_multiplier
                        .get(&POINT_ABILITY_SKILL_ID)
                        .copied(),
                    expected_multiplier,
                    "{addon_type} points={points}"
                );
                assert_eq!(
                    stats.skill_status_effect_multiplier.len(),
                    usize::from(expected_multiplier.is_some())
                );
            }
        }
    }
}

#[cfg(test)]
mod precise_dagger_tests {
    use super::{PlayerStats, StatSource};

    #[test]
    fn precise_dagger_uses_the_magnitude_in_the_second_value() {
        crate::live::test_data::initialize();
        let mut stats = PlayerStats::default();
        stats.critical_hit_rate.set_self(0.9, StatSource::Test);
        stats.critical_damage_rate.set_self(1.5, StatSource::Test);
        stats.add_ability_feature("dagger_critical", 1, &[1800, 450], 1);
        stats.evaluate_addon_ability_features(0, 0, &[], &[], None, 0, false, None);
        assert!((stats.critical_hit_rate.value() - 1.08).abs() < 1e-9);
        assert!((stats.crit_multiplier(0, 1.0) - 2.455).abs() < 1e-9);
        assert!((stats.crit_multiplier(0, 2.0) - 3.91).abs() < 1e-9);
    }
}

#[cfg(test)]
mod gravity_training_tests {
    use super::{PlayerStats, StatSource};
    use crate::live::entity_tracker::SkillRuntimeData;

    fn crit_rate_for_skill_group(skill_group: u32) -> f64 {
        let mut stats = PlayerStats {
            owner_id: 1,
            ..Default::default()
        };
        stats.critical_hit_rate.add_self(0.55, StatSource::Test);
        stats.add_ability_feature("ap_identity_destroyer_gravity_up", 7, &[18011, 3000], 1);
        let runtime_data = SkillRuntimeData {
            cached_identity_category: Some("destroyer_normal".to_string()),
            ..Default::default()
        };
        stats.evaluate_addon_ability_features(
            18030,
            18030,
            &[skill_group],
            &[skill_group],
            Some(&runtime_data),
            0,
            true,
            None,
        );
        stats.critical_hit_rate.value()
    }

    #[test]
    fn gravity_training_adds_crit_rate_to_hypergravity_and_vortex_group() {
        assert!((crit_rate_for_skill_group(2180060) - 0.85).abs() < 1e-9);
    }

    #[test]
    fn gravity_training_does_not_apply_to_old_destroyer_combat_group() {
        assert!((crit_rate_for_skill_group(2160060) - 0.55).abs() < 1e-9);
    }
}

#[cfg(test)]
mod damage_split_tests {
    use super::{ActiveCombatEffect, StatSource, get_damage_splits};
    use crate::models::CombatEffectDetail;
    use std::sync::Arc;

    #[test]
    fn cloned_active_combat_effects_share_details_until_mutated() {
        let original = ActiveCombatEffect {
            combat_effect_id: 123,
            effect: Arc::new(CombatEffectDetail {
                ratio: 100,
                ..Default::default()
            }),
            owner_id: 456,
            source: StatSource::Test,
        };
        let mut cloned = original.clone();

        assert!(Arc::ptr_eq(&original.effect, &cloned.effect));
        Arc::make_mut(&mut cloned.effect).ratio = 200;

        assert_eq!(original.effect.ratio, 100);
        assert_eq!(cloned.effect.ratio, 200);
        assert!(!Arc::ptr_eq(&original.effect, &cloned.effect));
    }

    fn subset_reference(damage: f64, factors: &[f64]) -> Vec<f64> {
        let mut pieces = vec![0.0; factors.len() + 1];
        let active = factors
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, factor)| *factor != 0.0)
            .collect::<Vec<_>>();
        let count = active.len();
        if count == 0 {
            pieces[0] = damage;
            return pieces;
        }

        let mut factorial = vec![1.0; count + 1];
        for index in 1..=count {
            factorial[index] = factorial[index - 1] * index as f64;
        }
        let mut total_factor = 1.0;
        for (_, factor) in &active {
            total_factor *= 1.0 + factor;
        }
        let base_damage = 1.0 / total_factor;
        pieces[0] = base_damage * damage;

        for (active_index, (output_index, factor)) in active.iter().enumerate() {
            let mut weighted_sum = 0.0;
            for mask in 0..(1usize << count) {
                if mask & (1 << active_index) != 0 {
                    continue;
                }
                let mut product = 1.0;
                let mut subset_size = 0;
                for (factor_index, (_, subset_factor)) in active.iter().enumerate() {
                    if mask & (1 << factor_index) != 0 {
                        product *= 1.0 + subset_factor;
                        subset_size += 1;
                    }
                }
                weighted_sum +=
                    product * factorial[subset_size] * factorial[count - subset_size - 1]
                        / factorial[count];
            }
            pieces[output_index + 1] = base_damage * factor * weighted_sum * damage;
        }
        pieces
    }

    #[test]
    fn quadratic_damage_splits_match_subset_reference() {
        let cases = [
            vec![],
            vec![0.0],
            vec![0.1],
            vec![0.0, 0.1, 0.0, 0.2],
            vec![-0.1, 0.2, 0.05],
            (0..12)
                .map(|index| 0.01 + (index % 7) as f64 * 0.013)
                .collect(),
        ];

        for factors in cases {
            let damage = 987_654_321.0;
            let expected = subset_reference(damage, &factors);
            let actual = get_damage_splits(damage, &factors);
            for (expected_piece, actual_piece) in expected.iter().zip(&actual) {
                let tolerance = expected_piece.abs().max(1.0) * 1e-10;
                assert!(
                    (expected_piece - actual_piece).abs() <= tolerance,
                    "factors={factors:?}, expected={expected:?}, actual={actual:?}"
                );
            }
            let total = actual.iter().sum::<f64>();
            assert!((total - damage).abs() <= damage * 1e-10);
        }
    }

    #[test]
    fn damage_splits_preserve_shares_for_finite_and_zero_baselines() {
        // Expected Shapley shares average the marginal damage across the source orderings.
        let cases: [(&[f64], &[f64]); 7] = [
            (&[], &[1.0]),
            (&[0.0, 0.0], &[1.0, 0.0, 0.0]),
            (&[0.25, 1.0, 3.0], &[0.1, 0.1, 0.2875, 0.5125]),
            (&[0.25, 0.0, 1.0, 3.0], &[0.1, 0.1, 0.0, 0.2875, 0.5125]),
            (&[0.25, -0.2], &[1.0, 0.225, -0.225]),
            (&[f64::INFINITY, 0.25], &[0.0, 0.9, 0.1]),
            (&[f64::INFINITY, f64::INFINITY], &[0.0, 0.5, 0.5]),
        ];
        for (factors, expected) in cases {
            let splits = get_damage_splits(10_000.0, factors);
            assert_eq!(splits.len(), expected.len(), "factors={factors:?}");
            for (split, expected_share) in splits.iter().zip(expected) {
                assert!(
                    (split - expected_share * 10_000.0).abs() <= 1e-8,
                    "factors={factors:?}, expected={expected:?}, actual={splits:?}"
                );
            }
            assert!((splits.iter().sum::<f64>() - 10_000.0).abs() <= 1e-8);
        }
    }
}

#[cfg(test)]
mod target_incoming_damage_tests {
    use super::{OperationType, PlayerStats, StatData, StatSource};
    use crate::live::npc_windows::{HitWindow, NpcDamageAttribution};
    use crate::models::{HitFlag, HitOption};

    const NPC_ID: u64 = 99;

    fn stats_with_window(attribution: NpcDamageAttribution) -> PlayerStats {
        let mut stats = PlayerStats {
            owner_id: 1,
            ..Default::default()
        };
        stats
            .attack_power_addend_2
            .add_self(100.0, StatSource::Test);
        stats.apply_npc_window(HitWindow {
            enabled: true,
            npc_id: NPC_ID,
            attribution,
            domination: Some(0.0),
            weakness: Some(0.0),
            ..Default::default()
        });
        stats
    }

    fn final_attack_power(stats: &PlayerStats, damage_type: u8) -> f64 {
        stats
            .calculate_final_attack_power(
                &HitOption::FLANK_ATTACK,
                &HitFlag::NORMAL,
                None,
                damage_type,
                false,
                true,
                false,
                false,
                None,
            )
            .value()
    }

    const BUCKETS: [(&str, u8); 6] = [
        ("physical_inc_rate", 0),
        ("physical_inc_sub_rate_1", 0),
        ("physical_inc_sub_rate_2", 0),
        ("magical_inc_rate", 1),
        ("magical_inc_sub_rate_1", 1),
        ("magical_inc_sub_rate_2", 1),
    ];

    #[test]
    fn different_buffs_add_within_the_same_incoming_stat() {
        for (key_stat, damage_type) in BUCKETS {
            let mut stats = stats_with_window(NpcDamageAttribution::DAMAGE_TAKEN);
            stats.add_target_incoming_damage_stat(key_stat, 0.2, StatSource::SkillBuff(900000001));
            stats.add_target_incoming_damage_stat(key_stat, 0.1, StatSource::SkillBuff(900000002));
            stats.add_target_incoming_damage_stat(key_stat, 0.1, StatSource::SkillBuff(900000002));
            // Independent buffs contribute 20% and two 10% stacks to one additive bucket.
            assert!(
                (final_attack_power(&stats, damage_type) - 140.0).abs() < 1e-8,
                "{key_stat}"
            );
        }
    }

    #[test]
    fn only_the_hits_three_buckets_multiply_across_damage_and_display_paths() {
        let mut stats = stats_with_window(NpcDamageAttribution::DAMAGE_TAKEN);
        for (key_stat, bonus, buff_id) in [
            ("physical_inc_rate", 0.1, 900000001),
            ("physical_inc_rate", 0.2, 900000002),
            ("physical_inc_sub_rate_1", 0.15, 900000003),
            ("physical_inc_sub_rate_2", -0.1, 900000004),
            ("magical_inc_rate", 0.4, 900000005),
            ("magical_inc_sub_rate_1", -0.2, 900000006),
            ("magical_inc_sub_rate_2", 0.05, 900000007),
        ] {
            stats.add_target_incoming_damage_stat(key_stat, bonus, StatSource::SkillBuff(buff_id));
        }
        // Physical: (1 + .1 + .2) * 1.15 * .9. Magical: 1.4 * .8 * 1.05.
        for (damage_type, expected, expected_positive_gain) in
            [(0, 1.3455, 1.495), (1, 1.176, 1.47)]
        {
            assert!((final_attack_power(&stats, damage_type) - 100.0 * expected).abs() < 1e-8);
            assert!(
                (stats.get_damage_window_multiplier(false, damage_type) - expected).abs() < 1e-8
            );
            assert!(
                (stats.get_npc_damage_taken_positive_multiplier(false, damage_type)
                    - expected_positive_gain)
                    .abs()
                    < 1e-8
            );
            assert_eq!(stats.get_damage_window_multiplier(true, damage_type), 1.0);
            assert_eq!(
                stats.get_npc_damage_taken_positive_multiplier(true, damage_type),
                1.0
            );
        }
    }

    #[test]
    fn stagger_and_weaken_add_while_authored_action_weakness_multiplies() {
        for (key_stat, damage_type) in [
            ("physical_inc_sub_rate_1", 0),
            ("magical_inc_sub_rate_1", 1),
        ] {
            let mut stats = stats_with_window(NpcDamageAttribution::DAMAGE_TAKEN);
            stats.apply_npc_window(HitWindow {
                weakness: Some(0.2),
                domination: Some(0.05),
                attribution: NpcDamageAttribution::DAMAGE_TAKEN | NpcDamageAttribution::DOMINATION,
                ..stats.npc_window
            });
            stats.add_target_incoming_damage_stat(key_stat, 0.2, StatSource::SkillBuff(420672406));
            stats.add_target_incoming_damage_stat(key_stat, 0.2, StatSource::SkillBuff(420676006));

            assert!((stats.npc_action_weakness_damage_rate.value() - 0.2).abs() < 1e-8);
            assert!((final_attack_power(&stats, damage_type) - 176.4).abs() < 1e-8);
            assert!(
                (stats.get_npc_damage_taken_positive_multiplier(false, damage_type) - 1.68).abs()
                    < 1e-8
            );
        }
    }

    #[test]
    fn positive_gain_removes_additive_bonuses_and_keeps_same_source_reductions() {
        for (attribution, reduction, first_bonus, second_bonus, expected_multiplier) in [
            (NpcDamageAttribution::empty(), -0.5, 0.2, 0.1, 1.6),
            (NpcDamageAttribution::DAMAGE_TAKEN, -0.5, 0.2, 0.1, 1.6),
            (NpcDamageAttribution::empty(), -1.0, 0.2, 0.0, f64::INFINITY),
            (
                NpcDamageAttribution::DAMAGE_TAKEN,
                -1.0,
                0.2,
                0.0,
                f64::INFINITY,
            ),
            (NpcDamageAttribution::empty(), -0.5, 0.0, 0.0, 1.0),
            (NpcDamageAttribution::DAMAGE_TAKEN, -0.5, 0.0, 0.0, 1.0),
        ] {
            let mut stats = stats_with_window(attribution);
            let source = StatSource::SkillBuff(1);
            stats.add_target_incoming_damage_stat(
                "physical_inc_sub_rate_1",
                reduction,
                source.clone(),
            );
            stats.add_target_incoming_damage_stat(
                "physical_inc_sub_rate_1",
                first_bonus,
                source.clone(),
            );
            stats.add_target_incoming_damage_stat("physical_inc_sub_rate_1", second_bonus, source);

            let positive_multiplier = stats.get_npc_damage_taken_positive_multiplier(false, 0);
            assert_eq!(
                positive_multiplier, expected_multiplier,
                "{attribution:?} {reduction}"
            );
            let expected_attack_power = 100.0 * (1.0 + reduction + first_bonus + second_bonus);
            assert!((final_attack_power(&stats, 0) - expected_attack_power).abs() < 1e-8);
            let expected_credit = if attribution.is_empty() {
                0.0
            } else {
                first_bonus + second_bonus
            };
            assert!(
                (stats
                    .target_physical_inc_sub_rate_1
                    .get_value_for_entity_id(NPC_ID)
                    - expected_credit)
                    .abs()
                    < 1e-8
            );
        }
    }

    #[test]
    fn six_buckets_retain_their_stat_identity_across_clone_restore_debug_and_hit_reset() {
        let names = [
            "target_physical_inc_rate_",
            "target_physical_inc_sub_rate_1_",
            "target_physical_inc_sub_rate_2_",
            "target_magical_inc_rate_",
            "target_magical_inc_sub_rate_1_",
            "target_magical_inc_sub_rate_2_",
        ];
        let mut stats = stats_with_window(NpcDamageAttribution::DAMAGE_TAKEN);
        for (index, (key_stat, _)) in BUCKETS.iter().enumerate() {
            stats.add_target_incoming_damage_stat(
                key_stat,
                0.01 * (index + 1) as f64,
                StatSource::Test,
            );
            stats.add_target_incoming_damage_stat(key_stat, 0.1, StatSource::Base);
        }
        let mut copy = PlayerStats::default();
        copy.restore_from(&stats);
        let cloned = stats.clone();
        stats.clear();
        let exported = copy.debug_dump_value();
        let exported_stats = exported["stat_datas"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| {
                (
                    row[0].as_str().unwrap().to_string(),
                    row[1]["value"].as_f64().unwrap(),
                )
            })
            .collect::<std::collections::HashMap<_, _>>();
        for (index, name) in names.iter().enumerate() {
            let expected = 0.1 + 0.01 * (index + 1) as f64;
            let stat_indices = copy
                .iterate_stat_datas()
                .into_iter()
                .filter(|stat_index| copy.get_stat_data_name(*stat_index) == *name)
                .collect::<Vec<_>>();
            assert_eq!(stat_indices.len(), 1, "{name}");
            let stat_index = stat_indices[0];
            assert!((copy.get_stat_data_ref(stat_index).value() - expected).abs() < 1e-8);
            assert!((cloned.get_stat_data_ref(stat_index).value() - expected).abs() < 1e-8);
            assert!((exported_stats[*name] - expected).abs() < 1e-8);
            assert_eq!(
                copy.get_stat_data_ref(stat_index).operation_type(),
                OperationType::Additive
            );
            assert_eq!(stats.get_stat_data_ref(stat_index).value(), 0.0);
        }

        copy.apply_npc_window(HitWindow {
            npc_id: 100,
            ..copy.npc_window
        });
        for ((key_stat, _), name) in BUCKETS.iter().zip(names) {
            let stat_index = copy
                .iterate_stat_datas()
                .into_iter()
                .find(|stat_index| copy.get_stat_data_name(*stat_index) == name)
                .unwrap();
            assert_eq!(copy.get_stat_data_ref(stat_index).value(), 0.0);
            copy.add_target_incoming_damage_stat(key_stat, 0.2, StatSource::Test);
            copy.add_target_incoming_damage_stat(key_stat, 0.1, StatSource::Test);
            assert_eq!(
                copy.get_stat_data_ref(stat_index)
                    .get_value_for_entity_id(NPC_ID),
                0.0
            );
            assert!(
                (copy
                    .get_stat_data_ref(stat_index)
                    .get_value_for_entity_id(100)
                    - 0.3)
                    .abs()
                    < 1e-8
            );
        }
    }

    fn zero_baseline_stats(support_bonus: f64) -> PlayerStats {
        let mut stats = stats_with_window(NpcDamageAttribution::DAMAGE_TAKEN);
        stats.add_target_incoming_damage_stat(
            "physical_inc_sub_rate_1",
            -1.0,
            StatSource::SkillBuff(1),
        );
        stats.add_target_incoming_damage_stat(
            "physical_inc_sub_rate_1",
            0.2,
            StatSource::SkillBuff(2),
        );
        stats
            .attack_power_rate
            .add(support_bonus, 1, 2, StatSource::SkillBuff(3));
        stats
    }

    #[test]
    fn zero_baseline_npc_attribution_conserves_damage() {
        for (support_bonus, npc_share, support_share) in [(0.0, 1.0, 0.0), (0.25, 0.9, 0.1)] {
            let mut stats = zero_baseline_stats(support_bonus);
            let attack_power = final_attack_power(&stats, 0);
            let portions = stats.get_damage_portions_contributed_from_all_entities(
                attack_power,
                &HitOption::FLANK_ATTACK,
                &HitFlag::NORMAL,
                None,
                0,
                false,
                true,
                false,
                false,
            );
            assert!(portions.iter().all(|(portion, _)| portion.is_finite()));
            assert!((portions.iter().map(|(portion, _)| portion).sum::<f64>() - 1.0).abs() < 1e-8);
            let portion_of = |entity_id: u64| {
                portions
                    .iter()
                    .find(|(_, owner)| *owner == entity_id)
                    .map(|(portion, _)| *portion)
            };
            assert_eq!(portion_of(1), Some(0.0));
            assert!((portion_of(NPC_ID).unwrap() - npc_share).abs() < 1e-8);
            if support_bonus > 0.0 {
                assert!((portion_of(2).unwrap() - support_share).abs() < 1e-8);
            }
        }
    }

    #[test]
    fn ordinary_crit_sources_still_cancel_before_the_cap_is_applied() {
        let mut crit = StatData::default();
        crit.add_self(0.9, StatSource::Base);
        crit.add_modification(0.2, 2, StatSource::SkillBuff(1));
        crit.add_modification(0.3, 3, StatSource::SkillBuff(2));
        crit.add_modification(-0.3, 3, StatSource::SkillBuff(2));
        crit.clamp(0.0, 1.0);

        assert!((crit.value() - 1.0).abs() < 1e-8);
        assert!((crit.get_value_for_entity_id(2) - 0.1).abs() < 1e-8);
        assert_eq!(crit.get_value_for_entity_id(3), 0.0);
    }

    #[test]
    fn additive_positive_multiplier_keeps_opposing_signs_of_one_source_apart() {
        let mut stat = StatData::default();
        stat.add_self_preserving_sign(-0.5, StatSource::Base);
        stat.add_self_preserving_sign(0.2, StatSource::Base);
        stat.add_self_preserving_sign(0.1, StatSource::Base);
        assert_eq!(stat.self_values.len(), 2);
        assert!((stat.value() + 0.2).abs() < 1e-8);
        assert!((stat.positive_multiplier() - 1.6).abs() < 1e-8);

        let mut merged = StatData::default();
        merged.add_self(-0.5, StatSource::Base);
        merged.add_self(0.3, StatSource::Base);
        assert_eq!(merged.self_values.len(), 1);
        assert_eq!(merged.positive_multiplier(), 1.0);
    }
}

#[cfg(test)]
mod defense_reduction_tests {
    use super::{
        PlayerStats, STAT_PRIORITY_DEFAULT, SkillRuntimeData, StatSource,
        defense_reduction_multiplier, remaining_defense,
    };
    use crate::models::{HitFlag, HitOption};

    const OWNER_ID: u64 = 1;

    fn stats_with_self_and_external_reductions(
        damage_type: u8,
        self_reduction: f64,
        external_reductions: &[(u64, f64)],
    ) -> PlayerStats {
        let mut stats = stats_with_physical_defense_reductions(&[]);
        let (defense, other_defense) = if damage_type == 0 {
            (
                &mut stats.physical_defense_break,
                &mut stats.magical_defense_break,
            )
        } else {
            (
                &mut stats.magical_defense_break,
                &mut stats.physical_defense_break,
            )
        };
        defense.add_self(self_reduction, StatSource::Test);
        for &(entity_id, reduction) in external_reductions {
            defense.add_with_priority(
                reduction,
                OWNER_ID,
                entity_id,
                StatSource::Test,
                STAT_PRIORITY_DEFAULT,
            );
        }
        other_defense.add_self(0.50, StatSource::Test);
        stats
    }

    fn attack_power_for_type(stats: &PlayerStats, damage_type: u8) -> f64 {
        stats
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
            .value()
    }

    #[test]
    fn removing_the_only_external_source_retains_the_self_only_damage() {
        for damage_type in [0, 1] {
            for self_reduction in [0.0, 0.12, 0.24] {
                let mut stats = stats_with_self_and_external_reductions(
                    damage_type,
                    self_reduction,
                    &[(2, 0.20)],
                );
                let total = attack_power_for_type(&stats, damage_type);
                let expected_without = 200.0 / (2.0 - self_reduction);
                assert!((total - 200.0 / (1.8 - self_reduction)).abs() < 1e-9);
                let increase = stats.get_damage_increase_contributed_from_entity_id(
                    2,
                    total,
                    &HitOption::NONE,
                    &HitFlag::NORMAL,
                    None,
                    damage_type,
                    false,
                    true,
                    false,
                    false,
                );
                let portion = stats.get_damage_portion_contributed_from_entity_id(
                    2,
                    total,
                    &HitOption::NONE,
                    &HitFlag::NORMAL,
                    None,
                    damage_type,
                    false,
                    true,
                    false,
                    false,
                );
                let all_increase = stats.get_damage_increase_contributed_from_all_entity_ids(
                    total,
                    &HitOption::NONE,
                    &HitFlag::NORMAL,
                    None,
                    damage_type,
                    false,
                    true,
                    false,
                    false,
                );
                assert!((total / (1.0 + increase) - expected_without).abs() < 1e-9);
                assert!((total * (1.0 - portion) - expected_without).abs() < 1e-9);
                assert!((total / (1.0 + all_increase) - expected_without).abs() < 1e-9);
                assert!((attack_power_for_type(&stats, damage_type) - total).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn equal_external_sources_share_only_the_gain_above_self_damage() {
        for damage_type in [0, 1] {
            let mut stats =
                stats_with_self_and_external_reductions(damage_type, 0.12, &[(2, 0.12), (3, 0.12)]);
            let total = attack_power_for_type(&stats, damage_type);
            let portions = stats.get_damage_portions_contributed_from_all_entities(
                total,
                &HitOption::NONE,
                &HitFlag::NORMAL,
                None,
                damage_type,
                false,
                true,
                false,
                false,
            );
            let share = |id| {
                portions
                    .iter()
                    .find(|(_, entity_id)| *entity_id == id)
                    .unwrap()
                    .0
            };
            let expected_owner = 1.64 / 1.88;
            assert!((share(OWNER_ID) - expected_owner).abs() < 1e-9);
            assert!((share(2) - (1.0 - expected_owner) / 2.0).abs() < 1e-9);
            assert!((share(3) - (1.0 - expected_owner) / 2.0).abs() < 1e-9);
            assert!((portions.iter().map(|(share, _)| share).sum::<f64>() - 1.0).abs() < 1e-9);
            let all_increase = stats.get_damage_increase_contributed_from_all_entity_ids(
                total,
                &HitOption::NONE,
                &HitFlag::NORMAL,
                None,
                damage_type,
                false,
                true,
                false,
                false,
            );
            assert!((total / (1.0 + all_increase) - 200.0 / 1.88).abs() < 1e-9);
        }
    }

    #[test]
    fn other_stats_do_not_redistribute_self_owned_defense() {
        for damage_type in [0, 1] {
            let mut stats = stats_with_self_and_external_reductions(damage_type, 0.24, &[]);
            stats.attack_power_rate.add_with_priority(
                0.15,
                OWNER_ID,
                2,
                StatSource::Test,
                STAT_PRIORITY_DEFAULT,
            );
            let total = attack_power_for_type(&stats, damage_type);
            let increase = stats.get_damage_increase_contributed_from_entity_id(
                2,
                total,
                &HitOption::NONE,
                &HitFlag::NORMAL,
                None,
                damage_type,
                false,
                true,
                false,
                false,
            );
            assert!((increase - 0.15).abs() < 1e-9);
            assert!((total / (1.0 + increase) - 200.0 / 1.76).abs() < 1e-9);
        }
    }

    #[test]
    fn captured_context_retains_its_baseline_across_partial_and_full_removal() {
        for damage_type in [0, 1] {
            let mut stats =
                stats_with_self_and_external_reductions(damage_type, 0.12, &[(2, 0.12), (3, 0.12)]);
            let context = stats.create_defense_attribution_context(damage_type);
            let defense_index = if damage_type == 0 { 33 } else { 34 };
            stats
                .get_stat_data_ref_mut(defense_index)
                .set(0.0, OWNER_ID, 2, StatSource::Test);
            let partial = stats
                .calculate_final_attack_power(
                    &HitOption::NONE,
                    &HitFlag::NORMAL,
                    None,
                    damage_type,
                    false,
                    true,
                    false,
                    false,
                    Some(context),
                )
                .value();
            // One of two equal external sources retains the geometric mean of full and self-only damage.
            assert!((partial - 200.0 / (1.88_f64 * 1.64).sqrt()).abs() < 1e-9);
            stats
                .get_stat_data_ref_mut(defense_index)
                .set(0.0, OWNER_ID, 3, StatSource::Test);
            let without = stats
                .calculate_final_attack_power(
                    &HitOption::NONE,
                    &HitFlag::NORMAL,
                    None,
                    damage_type,
                    false,
                    true,
                    false,
                    false,
                    Some(context),
                )
                .value();
            assert!((without - 200.0 / 1.88).abs() < 1e-9);
        }
    }

    fn stats_with_physical_defense_reductions(reductions: &[(u64, f64)]) -> PlayerStats {
        let mut stats = PlayerStats {
            owner_id: OWNER_ID,
            ..Default::default()
        };
        stats
            .attack_power_addend_2
            .add_self(100.0, StatSource::Test);
        for &(entity_id, reduction) in reductions {
            stats.physical_defense_break.add_with_priority(
                reduction,
                OWNER_ID,
                entity_id,
                StatSource::Test,
                STAT_PRIORITY_DEFAULT,
            );
        }
        stats
    }

    fn final_attack_power(stats: &PlayerStats) -> f64 {
        stats
            .calculate_final_attack_power(
                &HitOption::NONE,
                &HitFlag::NORMAL,
                None,
                0,
                false,
                true,
                false,
                false,
                None,
            )
            .value()
    }

    fn with_physical_dark_grenade(
        mut stats: PlayerStats,
        entity_id: u64,
        reduction: f64,
    ) -> PlayerStats {
        stats.physical_defense_x_break.add_with_priority(
            reduction,
            OWNER_ID,
            entity_id,
            StatSource::Test,
            STAT_PRIORITY_DEFAULT,
        );
        stats
    }

    #[test]
    fn summed_defense_reductions_scale_damage_by_two_over_two_minus_x() {
        let undebuffed = final_attack_power(&stats_with_physical_defense_reductions(&[]));
        let single = final_attack_power(&stats_with_physical_defense_reductions(&[(2, 0.12)]));
        assert!((single / undebuffed - 2.0 / 1.88).abs() < 1e-9);

        // Three `instant_stat_amplify` sources add to 44% inside their layer before the curve.
        let stacked = final_attack_power(&stats_with_physical_defense_reductions(&[
            (2, 0.12),
            (3, 0.12),
            (4, 0.20),
        ]));
        assert!((stacked / undebuffed - 2.0 / 1.56).abs() < 1e-9);
        assert!((defense_reduction_multiplier(0.44) - 2.0 / 1.56).abs() < 1e-12);
    }

    #[test]
    fn defense_layers_multiply_on_remaining_defense() {
        let undebuffed = final_attack_power(&stats_with_physical_defense_reductions(&[]));
        let grenade_only = final_attack_power(&with_physical_dark_grenade(
            stats_with_physical_defense_reductions(&[]),
            4,
            0.20,
        ));
        assert!((grenade_only / undebuffed - 2.0 / 1.8).abs() < 1e-9);

        // A 12% `instant_stat_amplify` synergy and a 20% `def_x` grenade leave 0.88 * 0.80.
        let layered = final_attack_power(&with_physical_dark_grenade(
            stats_with_physical_defense_reductions(&[(2, 0.12)]),
            4,
            0.20,
        ));
        assert!((layered / undebuffed - 2.0 / 1.704).abs() < 1e-9);

        // Synergies add inside their layer before the grenade layer multiplies.
        let stacked = final_attack_power(&with_physical_dark_grenade(
            stats_with_physical_defense_reductions(&[(2, 0.12), (3, 0.12)]),
            4,
            0.20,
        ));
        assert!((stacked / undebuffed - 2.0 / 1.608).abs() < 1e-9);
        assert!((remaining_defense(0.24, 0.20, 0.0, 0.0) - 0.608).abs() < 1e-12);
    }

    #[test]
    fn penetration_rate_stat_is_its_own_multiplying_layer() {
        // A 28% def_pen_rate bucket owned by the attacker and a 12% external synergy leave 0.72 * 0.88.
        let mut stats = stats_with_physical_defense_reductions(&[(2, 0.12)]);
        stats
            .physical_penetration_rate
            .add_self(0.28, StatSource::Test);
        let undebuffed = final_attack_power(&stats_with_physical_defense_reductions(&[]));
        let total = final_attack_power(&stats);
        assert!((total / undebuffed - 2.0 / (1.0 + 0.72 * 0.88)).abs() < 1e-9);

        // The synergy's factor is its exact marginal over the attacker-owned baseline.
        let increase = stats.get_damage_increase_contributed_from_entity_id(
            2,
            total,
            &HitOption::NONE,
            &HitFlag::NORMAL,
            None,
            0,
            false,
            true,
            false,
            false,
        );
        assert!((1.0 + increase - 1.72 / 1.6336).abs() < 1e-9);
        // The magical channel is untouched by a physical penetration bucket.
        stats.magical_defense_break.add_self(0.0, StatSource::Test);
        assert!((attack_power_for_type(&stats, 1) - 100.0).abs() < 1e-9);
    }

    #[test]
    fn skill_penetration_is_attacker_owned_and_multiplies_with_target_layers() {
        // Gunslinger Shotgun identity value 42.84% and a 70% ignore-defense tripod multiply each other.
        let mut stats =
            with_physical_dark_grenade(stats_with_physical_defense_reductions(&[]), 4, 0.20);
        stats.set_attacker_penetration(0.4284, 0.7);
        let undebuffed = final_attack_power(&stats_with_physical_defense_reductions(&[]));
        let total = final_attack_power(&stats);
        let remaining = 0.5716 * 0.3 * 0.8;
        assert!((total / undebuffed - 2.0 / (1.0 + remaining)).abs() < 1e-9);

        // The grenade is worth less once the attacker already ignores most of the defense.
        let increase = stats.get_damage_increase_contributed_from_entity_id(
            4,
            total,
            &HitOption::NONE,
            &HitFlag::NORMAL,
            None,
            0,
            false,
            true,
            false,
            false,
        );
        assert!((1.0 + increase - (1.0 + 0.17148) / (1.0 + 0.17148 * 0.8)).abs() < 1e-9);
        let all_increase = stats.get_damage_increase_contributed_from_all_entity_ids(
            total,
            &HitOption::NONE,
            &HitFlag::NORMAL,
            None,
            0,
            false,
            true,
            false,
            false,
        );
        assert!((total / (1.0 + all_increase) / undebuffed - 2.0 / 1.17148).abs() < 1e-9);
    }

    #[test]
    fn gunslinger_shotgun_skills_take_identity_value2_as_penetration() {
        crate::live::test_data::initialize();
        let mut stats = stats_with_physical_defense_reductions(&[]);
        stats
            .spec_bonus_identity_2
            .add_self(0.4284, StatSource::Test);
        let mut runtime = SkillRuntimeData::default();
        runtime.cached_defense_penetration = 0.7;

        // Sharpshooter (Shotgun) takes the identity value; the tripod comes from the skill runtime.
        stats.apply_attacker_penetration(512, 38110, Some(&runtime));
        assert!((stats.identity_penetration.value() - 0.4284).abs() < 1e-12);
        assert!((stats.tripod_penetration.value() - 0.7).abs() < 1e-12);
        // Dexterous Shot (Handgun) and a non-Gunslinger class get no identity penetration.
        stats.apply_attacker_penetration(512, 38200, None);
        assert_eq!(stats.identity_penetration.value(), 0.0);
        assert_eq!(stats.tripod_penetration.value(), 0.0);
        stats.apply_attacker_penetration(102, 38110, None);
        assert_eq!(stats.identity_penetration.value(), 0.0);
    }

    #[test]
    fn deadeye_rifle_skills_take_identity_value3_as_penetration() {
        crate::live::test_data::initialize();
        let mut stats = stats_with_physical_defense_reductions(&[]);
        stats
            .spec_bonus_identity_3
            .add_self(0.4284, StatSource::Test);
        let mut runtime = SkillRuntimeData::default();
        runtime.cached_defense_penetration = 0.7;

        // Catastrophe (Rifle) takes the identity value; the tripod comes from the skill runtime.
        stats.apply_attacker_penetration(503, 29080, Some(&runtime));
        assert!((stats.identity_penetration.value() - 0.4284).abs() < 1e-12);
        assert!((stats.tripod_penetration.value() - 0.7).abs() < 1e-12);
        // Shotgun Dominator (Shotgun) and Dexterous Shot (Handgun) get no identity penetration.
        stats.apply_attacker_penetration(503, 29110, None);
        assert_eq!(stats.identity_penetration.value(), 0.0);
        assert_eq!(stats.tripod_penetration.value(), 0.0);
        stats.apply_attacker_penetration(503, 29200, None);
        assert_eq!(stats.identity_penetration.value(), 0.0);
        stats.apply_attacker_penetration(102, 29080, None);
        assert_eq!(stats.identity_penetration.value(), 0.0);
    }

    #[test]
    fn gunner_piercing_identity_slot_follows_class_and_stance() {
        // The piercing slots are not symmetric: Gunslinger Shotgun skills read `identity_value2` and
        // Deadeye Rifle skills read `identity_value3`. Gunslinger `identity_value3` is Rifle skill damage
        // and Deadeye `identity_value2` is Shotgun skill damage, so neither pierces.
        crate::live::test_data::initialize();
        let mut stats = stats_with_physical_defense_reductions(&[]);
        stats.spec_bonus_identity_2.add_self(0.30, StatSource::Test);
        stats
            .spec_bonus_identity_3
            .add_self(0.4284, StatSource::Test);
        let undebuffed = final_attack_power(&stats_with_physical_defense_reductions(&[]));
        for (class_id, skill_id, expected_penetration) in [
            // Gunslinger Sharpshooter (Shotgun) and Catastrophe (Rifle).
            (512, 38110, 0.30),
            (512, 38080, 0.0),
            // Deadeye Catastrophe (Rifle), Shotgun Dominator (Shotgun) and Dexterous Shot (Handgun).
            (503, 29080, 0.4284),
            (503, 29110, 0.0),
            (503, 29200, 0.0),
        ] {
            stats.apply_attacker_penetration(class_id, skill_id, None);
            assert!(
                (stats.identity_penetration.value() - expected_penetration).abs() < 1e-12,
                "skill {skill_id}: identity penetration {}",
                stats.identity_penetration.value()
            );
            let ratio = final_attack_power(&stats) / undebuffed;
            assert!(
                (ratio - 2.0 / (2.0 - expected_penetration)).abs() < 1e-9,
                "skill {skill_id}: damage ratio {ratio}"
            );
        }
    }

    #[test]
    fn layered_external_sources_multiply_back_to_the_full_hit() {
        let mut stats = with_physical_dark_grenade(
            stats_with_physical_defense_reductions(&[(2, 0.12), (3, 0.12)]),
            4,
            0.20,
        );
        let total = final_attack_power(&stats);
        let portions = stats.get_damage_portions_contributed_from_all_entities(
            total,
            &HitOption::NONE,
            &HitFlag::NORMAL,
            None,
            0,
            false,
            true,
            false,
            false,
        );
        let share = |entity_id: u64| {
            portions
                .iter()
                .find(|(_, id)| *id == entity_id)
                .map(|(share, _)| *share)
                .unwrap()
        };
        // The owner keeps exactly 1 / M(0.392); equal synergies share equally; the larger grenade
        // layer earns more.
        assert!((share(OWNER_ID) - 1.608 / 2.0).abs() < 1e-9);
        assert!((share(2) - share(3)).abs() < 1e-9);
        assert!(share(4) > share(2));
        assert!((portions.iter().map(|(share, _)| share).sum::<f64>() - 1.0).abs() < 1e-9);

        // Removing each external source with the captured context multiplies back to the full hit.
        let mut product = 1.0;
        for entity_id in [2, 3, 4] {
            let increase = stats.get_damage_increase_contributed_from_entity_id(
                entity_id,
                total,
                &HitOption::NONE,
                &HitFlag::NORMAL,
                None,
                0,
                false,
                true,
                false,
                false,
            );
            product *= 1.0 + increase;
        }
        let undebuffed = final_attack_power(&stats_with_physical_defense_reductions(&[]));
        assert!((product - total / undebuffed).abs() < 1e-9);
    }
}
