use crate::data::SKILL_DATA;
use crate::live::entity_tracker::Entity;
use crate::models::{CastEvent, SkillCast, SkillHit};
use hashbrown::{HashMap, hash_map::Entry};
use meter_defs::defs::SkillCooldownStruct;
use moka::sync::Cache;
use std::collections::BTreeMap;
use std::time::Duration;

const TIME_WIELDER: u32 = 220_500_000;

#[derive(Debug)]
pub struct SkillTracker {
    pub fight_start: i64,
    pub skills: HashMap<(u64, u32, i64), SkillCast>,
    pub projectile_id_to_timestamp: Cache<u64, i64>,
    pub skill_timestamp: Cache<(u64, u32), i64>,

    // map of skill_id to a list of CastEvents
    pub skill_cooldowns: HashMap<u32, Vec<CastEvent>>,
}

impl SkillTracker {
    pub fn new() -> Self {
        SkillTracker {
            fight_start: -1,
            skills: HashMap::new(),
            projectile_id_to_timestamp: Cache::builder()
                .time_to_idle(Duration::from_secs(20))
                .build(),
            skill_timestamp: Cache::builder()
                .time_to_idle(Duration::from_secs(20))
                .build(),
            skill_cooldowns: HashMap::new(),
        }
    }

    pub(super) fn on_skill_cooldown(&mut self, cooldown: SkillCooldownStruct, timestamp: i64) {
        let stacks = cooldown.skill_cooldown_stack_data;
        let has_stacks = stacks.has_stacks > 0;
        let remaining = if has_stacks {
            stacks.current_stack_cooldown.unwrap_or_default()
        } else {
            cooldown.current_cooldown
        };
        let remaining_ms = (remaining * 1000.0) as i64;
        if timestamp.checked_add(remaining_ms).is_none() {
            return;
        }
        let events = self.skill_cooldowns.entry(cooldown.skill_id).or_default();
        Self::record_cooldown(events, timestamp, remaining_ms, has_stacks);
    }

    pub(super) fn on_skill_cooldown_list(
        &mut self,
        local: &Entity,
        rows: Vec<SkillCooldownStruct>,
        timestamp: i64,
    ) {
        let split = Self::is_split_timeline(local);
        for row in rows {
            if row.skill_id == 0
                || row.skill_cooldown_stack_data.has_stacks > 0
                || !row.current_cooldown.is_finite()
                || row.current_cooldown < 0.0
            {
                continue;
            }
            let Some(events) = self.skill_cooldowns.get_mut(&row.skill_id) else {
                continue;
            };
            let Some(last) = events.last_mut() else {
                continue;
            };
            let remaining_ms = (row.current_cooldown * 1000.0) as i64;
            if last.has_stacks
                || timestamp < last.timestamp
                || timestamp.checked_add(remaining_ms).is_none()
            {
                continue;
            }

            if split
                && SKILL_DATA
                    .get(&row.skill_id)
                    .and_then(|skill| skill.groups.as_ref())
                    .is_some_and(|groups| groups.contains(&TIME_WIELDER))
            {
                Self::restore_timeline_cooldown(events, timestamp, remaining_ms);
            } else {
                Self::shorten_active_cooldown(last, timestamp, remaining_ms);
            }
        }
    }

    fn shorten_active_cooldown(last: &mut CastEvent, timestamp: i64, remaining_ms: i64) {
        let elapsed = timestamp.saturating_sub(last.timestamp);
        if elapsed < last.cooldown_duration_ms && remaining_ms < last.cooldown_duration_ms - elapsed
        {
            last.cooldown_duration_ms = elapsed + remaining_ms;
        }
    }

    fn restore_timeline_cooldown(events: &mut Vec<CastEvent>, timestamp: i64, remaining_ms: i64) {
        // A zero ends a running timer, but must not start a new one.
        if remaining_ms == 0
            && events.last().is_none_or(|last| {
                timestamp.saturating_sub(last.timestamp) >= last.cooldown_duration_ms
            })
        {
            return;
        }
        Self::record_cooldown(events, timestamp, remaining_ms, false);
    }

    fn record_cooldown(
        events: &mut Vec<CastEvent>,
        timestamp: i64,
        remaining_ms: i64,
        has_stacks: bool,
    ) {
        if let Some(last) = events.last_mut() {
            let elapsed = timestamp.saturating_sub(last.timestamp);
            if elapsed < last.cooldown_duration_ms {
                last.cooldown_duration_ms = elapsed.saturating_add(remaining_ms);
                last.has_stacks |= has_stacks;
                return;
            }
        }
        events.push(CastEvent {
            timestamp,
            cooldown_duration_ms: remaining_ms,
            has_stacks,
        });
    }

    fn is_split_timeline(local: &Entity) -> bool {
        // The restore arrives before the stance changes back from Split Timeline.
        if local.class_id != 612 || local.stance != 2 {
            return false;
        }
        let enlightenment = local
            .inspect_snapshot
            .as_ref()
            .filter(|_| !local.inspect_stale)
            .and_then(|snapshot| snapshot.ark_passive_data.as_ref())
            .and_then(|tree| tree.enlightenment.as_ref());
        match enlightenment {
            Some(nodes) => nodes
                .iter()
                .any(|node| node.id == TIME_WIELDER && node.lv > 0),
            None => local
                .skill_runtime_data
                .get(&2_050_930) // Timeline Divergence
                .is_some_and(|skill| skill.last_start_at_ms.is_some()),
        }
    }

    pub fn new_cast(
        &mut self,
        entity_id: u64,
        skill_id: u32,
        summon_source: Option<Vec<u32>>,
        timestamp: i64,
    ) {
        let relative = timestamp - self.fight_start;
        if let Some(summon_source) = summon_source {
            for source in summon_source {
                if self.skill_timestamp.get(&(entity_id, source)).is_some() {
                    // info!("ignoring summon: {}|{}|{}", entity_id, source, relative);
                    return;
                }
            }
        }
        // info!("new skill CAST: {}|{}|{}", entity_id, skill_id, relative);
        self.skill_timestamp.insert((entity_id, skill_id), relative);
        self.skills
            .entry((entity_id, skill_id, relative))
            .or_insert(SkillCast {
                hits: Vec::new(),
                timestamp: relative,
                last: relative,
            });
    }

    pub fn on_hit(
        &mut self,
        entity_id: u64,
        projectile_id: u64,
        skill_id: u32,
        info: SkillHit,
        summon_source: Option<Vec<u32>>,
        recorded_cast_timestamp: impl FnOnce() -> Option<i64>,
    ) {
        let skill_timestamp = if let Some(summon_source) = summon_source {
            let mut source_timestamp = info.timestamp;
            let mut found = false;
            for source in summon_source {
                if let Some(skill_timestamp) = self.skill_timestamp.get(&(entity_id, source)) {
                    found = true;
                    source_timestamp = skill_timestamp;
                    break;
                }
            }
            if !found {
                self.skill_timestamp
                    .insert((entity_id, skill_id), source_timestamp);
            }
            source_timestamp
        } else if let Some(skill_timestamp) = self.projectile_id_to_timestamp.get(&projectile_id) {
            skill_timestamp
        } else {
            self.skill_timestamp
                .get(&(entity_id, skill_id))
                .or_else(recorded_cast_timestamp)
                .unwrap_or(-1)
        };

        if skill_timestamp >= 0 {
            // info!(
            //     "new skill HIT: {}|{}|{}|{}",
            //     entity_id, projectile_id, skill_id, skill_timestamp
            // );
            let timestamp = info.timestamp;
            self.skills
                .entry((entity_id, skill_id, skill_timestamp))
                .and_modify(|skill| {
                    skill.hits.push(info.clone());
                    skill.last = timestamp;
                })
                .or_insert(SkillCast {
                    hits: vec![info],
                    timestamp: skill_timestamp,
                    last: timestamp,
                });
        }
    }

    pub fn get_cast_log(&mut self) -> HashMap<u64, HashMap<u32, BTreeMap<i64, SkillCast>>> {
        let mut cast_log: HashMap<u64, HashMap<u32, BTreeMap<i64, SkillCast>>> = HashMap::new();
        for ((entity_id, skill_id, timestamp), cast) in self.skills.iter() {
            cast_log
                .entry(*entity_id)
                .or_default()
                .entry(*skill_id)
                .or_default()
                .insert(*timestamp, cast.clone());
        }

        cast_log
    }

    pub fn rebind_entity_id(&mut self, old_entity_id: u64, new_entity_id: u64) {
        if old_entity_id == 0 || old_entity_id == new_entity_id {
            return;
        }

        let old_skills = self
            .skills
            .keys()
            .filter_map(|(entity_id, skill_id, timestamp)| {
                (*entity_id == old_entity_id).then_some((*skill_id, *timestamp))
            })
            .collect::<Vec<_>>();
        let mut moved_skill_ids = Vec::new();

        for (skill_id, timestamp) in old_skills {
            let Some(old_cast) = self.skills.remove(&(old_entity_id, skill_id, timestamp)) else {
                continue;
            };

            match self.skills.entry((new_entity_id, skill_id, timestamp)) {
                Entry::Occupied(mut entry) => {
                    let cast = entry.get_mut();
                    cast.last = cast.last.max(old_cast.last);
                    Self::append_missing_hits(&mut cast.hits, old_cast.hits);
                }
                Entry::Vacant(entry) => {
                    entry.insert(old_cast);
                }
            }

            if !moved_skill_ids.contains(&skill_id) {
                moved_skill_ids.push(skill_id);
            }
        }

        for skill_id in moved_skill_ids {
            if let Some(timestamp) = self.skill_timestamp.get(&(old_entity_id, skill_id))
                && self
                    .skill_timestamp
                    .get(&(new_entity_id, skill_id))
                    .is_none()
            {
                self.skill_timestamp
                    .insert((new_entity_id, skill_id), timestamp);
            }
            self.skill_timestamp.invalidate(&(old_entity_id, skill_id));
        }
    }

    fn append_missing_hits(target: &mut Vec<SkillHit>, source: Vec<SkillHit>) {
        for hit in source {
            if !target
                .iter()
                .any(|existing| Self::skill_hits_match(existing, &hit))
            {
                target.push(hit);
            }
        }
        target.sort_unstable_by_key(|hit| hit.timestamp);
    }

    fn skill_hits_match(a: &SkillHit, b: &SkillHit) -> bool {
        a.timestamp == b.timestamp
            && a.damage == b.damage
            && a.unbuffed_damage == b.unbuffed_damage
            && a.rdps_damage_received == b.rdps_damage_received
            && a.rdps_damage_received_support == b.rdps_damage_received_support
            && a.crit == b.crit
            && a.critical_tier == b.critical_tier
            && a.back_attack == b.back_attack
            && a.front_attack == b.front_attack
            && a.buffed_by == b.buffed_by
            && a.debuffed_by == b.debuffed_by
            && a.stagger == b.stagger
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeline_restore_requires_split_stance_and_time_wielder() {
        use crate::live::entity_tracker::InspectSnapshot;
        use crate::models::{ArkPassiveData, ArkPassiveNode};

        let mut local = Entity {
            class_id: 612,
            stance: 2,
            ..Default::default()
        };
        local.skill_runtime_data.entry(2_050_930).or_default();
        assert!(!SkillTracker::is_split_timeline(&local));
        local
            .skill_runtime_data
            .entry(2_050_930)
            .or_default()
            .last_start_at_ms = Some(20);
        assert!(SkillTracker::is_split_timeline(&local));

        let inspect = |id| InspectSnapshot {
            ark_passive_data: Some(ArkPassiveData {
                enlightenment: Some(vec![ArkPassiveNode { id, lv: 1 }]),
                ..Default::default()
            }),
            ..Default::default()
        };
        local.inspect_snapshot = Some(inspect(220_500_100));
        assert!(!SkillTracker::is_split_timeline(&local));
        local.inspect_stale = true;
        assert!(SkillTracker::is_split_timeline(&local));
        local.inspect_stale = false;
        local.inspect_snapshot = Some(inspect(TIME_WIELDER));
        local.skill_runtime_data.clear();
        assert!(SkillTracker::is_split_timeline(&local));
        local.stance = 1;
        assert!(!SkillTracker::is_split_timeline(&local));
        local.stance = 2;
        local.class_id = 205;
        assert!(!SkillTracker::is_split_timeline(&local));
    }

    #[test]
    fn timeline_restore_resumes_known_cooldowns_and_can_extend_them() {
        let normal = Entity::default();
        let mut split = Entity {
            class_id: 612,
            stance: 2,
            ..Default::default()
        };
        split
            .skill_runtime_data
            .entry(2_050_930)
            .or_default()
            .last_start_at_ms = Some(20);
        crate::live::test_data::initialize();
        let mut tracker = SkillTracker::new();
        let update = |skill_id, current_cooldown| SkillCooldownStruct {
            skill_id,
            current_cooldown,
            ..Default::default()
        };
        let skill = 2_050_230; // Temporal Crush
        tracker.on_skill_cooldown_list(&split, vec![update(skill, 19.0)], 1000);
        assert!(tracker.skill_cooldowns.is_empty());
        tracker.on_skill_cooldown(update(skill, 20.0), 1000);
        tracker.on_skill_cooldown(update(skill, 0.0), 2000);
        tracker.on_skill_cooldown_list(&normal, vec![update(skill, 19.0)], 5000);
        tracker.on_skill_cooldown_list(&split, vec![update(skill, 0.0)], 5000);
        assert_eq!(tracker.skill_cooldowns[&skill].len(), 1);
        tracker.on_skill_cooldown_list(&split, vec![update(skill, 19.0)], 5000);
        tracker.on_skill_cooldown_list(&normal, vec![update(skill, 14.0)], 8000);
        tracker.on_skill_cooldown_list(&normal, vec![update(skill, 18.0)], 9000);
        let events = &tracker.skill_cooldowns[&skill];
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].cooldown_duration_ms, 1000);
        assert_eq!(events[1].timestamp, 5000);
        assert_eq!(events[1].cooldown_duration_ms, 17000);

        let awakening = 2_050_540;
        let movement = 2_050_020;
        for id in [awakening, movement] {
            tracker.on_skill_cooldown(update(id, 20.0), 1000);
        }
        tracker.on_skill_cooldown_list(
            &split,
            vec![update(awakening, 19.0), update(movement, 19.0)],
            5000,
        );
        assert_eq!(
            tracker.skill_cooldowns[&awakening][0].cooldown_duration_ms,
            23000
        );
        assert_eq!(
            tracker.skill_cooldowns[&movement][0].cooldown_duration_ms,
            20000
        );
    }

    #[test]
    fn rebind_entity_id_moves_casts_and_hits() {
        let mut tracker = SkillTracker::new();
        tracker.fight_start = 1_000;
        tracker.new_cast(10, 20, None, 2_000);
        tracker.on_hit(
            10,
            0,
            20,
            SkillHit {
                damage: 30,
                timestamp: 1_500,
                ..Default::default()
            },
            None,
            || Some(1_200),
        );

        tracker.rebind_entity_id(10, 99);

        let cast_log = tracker.get_cast_log();
        assert!(!cast_log.contains_key(&10));
        let casts = cast_log
            .get(&99)
            .and_then(|skills| skills.get(&20))
            .expect("rebinding should move old entity casts to the new entity id");
        let cast = casts
            .values()
            .next()
            .expect("rebinding should retain the skill cast");
        assert_eq!(cast.hits.len(), 1);
        assert_eq!(cast.hits[0].damage, 30);
        assert!(tracker.skill_timestamp.get(&(10, 20)).is_none());
        assert_eq!(tracker.skill_timestamp.get(&(99, 20)), Some(1_000));
    }

    #[test]
    fn rebind_entity_id_preserves_existing_active_skill_timestamp() {
        let mut tracker = SkillTracker::new();
        tracker.fight_start = 1_000;
        tracker.new_cast(10, 20, None, 2_000);
        tracker.new_cast(99, 20, None, 3_000);

        tracker.rebind_entity_id(10, 99);

        assert!(tracker.skill_timestamp.get(&(10, 20)).is_none());
        assert_eq!(tracker.skill_timestamp.get(&(99, 20)), Some(2_000));
        assert!(tracker.skills.contains_key(&(99, 20, 1_000)));
        assert!(tracker.skills.contains_key(&(99, 20, 2_000)));
    }

    #[test]
    fn duplicate_new_cast_does_not_replace_existing_hits() {
        let mut tracker = SkillTracker::new();
        tracker.fight_start = 1_000;
        tracker.new_cast(10, 20, None, 2_000);
        tracker.on_hit(
            10,
            0,
            20,
            SkillHit {
                damage: 30,
                timestamp: 1_500,
                ..Default::default()
            },
            None,
            || None,
        );

        tracker.new_cast(10, 20, None, 2_000);

        let cast = tracker
            .skills
            .get(&(10, 20, 1_000))
            .expect("duplicate cast should keep the existing cast entry");
        assert_eq!(cast.hits.len(), 1);
        assert_eq!(cast.hits[0].damage, 30);
    }

    #[test]
    fn rebind_entity_id_deduplicates_same_cast_hit_collisions() {
        let mut tracker = SkillTracker::new();
        tracker.fight_start = 1_000;
        let hit = SkillHit {
            damage: 30,
            timestamp: 1_500,
            crit: true,
            buffed_by: vec![1, 2],
            ..Default::default()
        };

        tracker.new_cast(10, 20, None, 2_000);
        tracker.on_hit(10, 0, 20, hit.clone(), None, || None);
        tracker.new_cast(99, 20, None, 2_000);
        tracker.on_hit(99, 0, 20, hit, None, || None);

        tracker.rebind_entity_id(10, 99);

        let cast_log = tracker.get_cast_log();
        let casts = cast_log
            .get(&99)
            .and_then(|skills| skills.get(&20))
            .expect("rebinding should keep the target cast");
        let cast = casts
            .get(&1_000)
            .expect("same-timestamp casts should merge into one cast");
        assert_eq!(cast.hits.len(), 1);
        assert_eq!(cast.hits[0].damage, 30);
        assert!(cast.hits[0].crit);
    }
}
