//! Record packet-time boss observations before startup buffering and name-based
//! aggregation. Spawn state is kept at time zero until combat. Ordinary damage
//! retains the final raw HP in each second, separate from shield balances.
//! Saving moves the timeline to the database writer without copying it into live updates.

use super::entity_tracker::{Entity, EntityTracker};
use crate::models::{BossEvent, BossTimeline, BossTrack, DamageData, EntityType, LiveBoss};
use hashbrown::HashMap;
use std::collections::VecDeque;

mod events;
mod shields;
use shields::ShieldTracker;

/// Only encounter-local indices are persisted. Names and NPC types can be shared by
/// several live objects, and a removed object's ID can be published again.
#[derive(Debug, Default)]
pub(super) struct BossTimelineRecorder {
    timeline: BossTimeline,
    active: HashMap<u64, ActiveBoss>,
    shields: ShieldTracker,
    terminal: Option<Vec<LiveBoss>>,
    sequence: usize,
    events: Vec<(usize, BossEvent)>,
    pending: Vec<(u64, usize, events::Observation)>,
    retired: VecDeque<u64>,
}

#[derive(Debug, Default)]
struct ActiveBoss {
    index: usize,
    name: String,
    guardian: bool,
    has_hit: bool,
    unpublished: bool,
    last_hp_was_hit: bool,
    rise: Option<(u32, i64, i64)>,
    teammates: [u64; 3],
    keep_last: bool,
    state: Option<(i32, String)>,
    stagger: Option<bool>,
}

// Activity for each sample: bit 0 local hit, bits 1-2 distinct teammates (excluding
// self), bit 3 other party, bit 4 unknown source/party. Zero means no positive hit.
const LOCAL: u8 = 1;
const TEAMMATE: u8 = 2;
const OTHER_PARTY: u8 = 8;
const UNKNOWN: u8 = 16;

fn elapsed(now: i64, start: i64) -> u32 {
    if start == 0 {
        0
    } else {
        (now - start).max(0) as u32
    }
}

fn current_max_hp(boss: &BossTrack) -> i64 {
    boss.max_hp_changes
        .last()
        .map_or(boss.max_hp, |&(_, hp)| hp)
}

impl ActiveBoss {
    fn observe_hp(&mut self, boss: &mut BossTrack, time: u32, hp: i64, max_hp: i64, hit: bool) {
        self.unpublished = false;
        boss.last_seen = time;
        if boss.hp.is_empty() {
            boss.max_hp = max_hp;
        }
        let boundary = if max_hp != current_max_hp(boss) {
            boss.max_hp_changes.push((time, max_hp));
            self.rise = None;
            true
        } else if let Some(&(previous_time, previous, _)) = boss.hp.last() {
            let increase = hp.saturating_sub(previous);
            // Spawn scaling and the first hit are not evidence of a phase reset.
            if self.has_hit && max_hp > 0 && increase > max_hp / 100 {
                self.rise = Some((time, previous, hp));
            }
            // Adjacent hits can briefly undo the previous hit's damage. Coalesce
            // only these small reversals, never an explicit HP stat update.
            increase > 0
                && !(hit
                    && self.last_hp_was_hit
                    && time.abs_diff(previous_time) <= 10
                    && increase <= max_hp / 1000)
        } else {
            true
        };
        self.last_hp_was_hit = hit;
        // Preserve both sides of a heal/reset even if damage resumes in the same second.
        if !boundary
            && !self.keep_last
            && let Some(last) = boss.hp.last_mut()
            && last.0 / 1000 == time / 1000
        {
            last.0 = time;
            last.1 = hp;
        } else {
            self.teammates = [0; 3];
            boss.hp.push((time, hp, 0));
        }
        self.keep_last = boundary;
    }

    fn mark_hit(&mut self, activity: &mut u8, source: &Entity, tracker: &EntityTracker) {
        self.has_hit = true;
        let character = source.character_id;
        if (source.id != 0 && source.id == tracker.local_entity_id)
            || (character != 0 && character == tracker.get_local_character_id())
        {
            *activity |= LOCAL;
            return;
        }
        if character == 0 || source.entity_type != EntityType::Player {
            *activity |= UNKNOWN;
            return;
        }
        let local_party = tracker
            .entities
            .get(&tracker.local_entity_id)
            .and_then(|player| tracker.party_membership_for_player(player));
        let Some((local, party)) = local_party.zip(tracker.party_membership_for_player(source))
        else {
            *activity |= UNKNOWN;
            return;
        };
        if local.party_instance_id == 0 || party.party_instance_id == 0 {
            *activity |= UNKNOWN;
        } else if local != party {
            *activity |= OTHER_PARTY;
        } else if !self.teammates.contains(&character)
            && let Some(slot) = self.teammates.iter_mut().find(|id| **id == 0)
        {
            *slot = character;
            *activity += TEAMMATE;
        }
    }
}

impl BossTimelineRecorder {
    pub(super) fn reset(&mut self, keep_pre_pull: bool) {
        if keep_pre_pull {
            // A battle trigger can arrive after actors and shields, before the opening hit.
            self.timeline.invalid = false;
            self.timeline.interrupted = false;
            self.timeline.transitions.clear();
        } else {
            *self = Self::default();
        }
    }

    pub(super) fn take_snapshot(&mut self) -> Option<BossTimeline> {
        // The database save moves the recording before the final meter update.
        let mut recorder = std::mem::take(self);
        self.terminal = recorder.live_progress();
        // pending events get added out of order and can have the same timestamp
        recorder.events.sort_unstable_by_key(|(order, _)| *order);
        recorder.timeline.events = recorder
            .events
            .into_iter()
            .map(|(_, event)| event)
            .collect();
        (!recorder.timeline.bosses.is_empty()).then_some(recorder.timeline)
    }

    pub(super) fn live_progress(&self) -> Option<Vec<LiveBoss>> {
        if self.terminal.is_some() {
            return self.terminal.clone();
        }
        let mut progress = Vec::new();
        for (&id, active) in &self.active {
            if !active.has_hit || active.unpublished {
                continue;
            }
            let boss = &self.timeline.bosses[active.index];
            let Some(&(latest, ..)) = boss.hp.last() else {
                continue;
            };
            let hp = &boss.hp[boss.hp.len().saturating_sub(6)..];
            let cutoff = latest.saturating_sub(3000);
            progress.push(LiveBoss {
                index: active.index as u32,
                npc_id: boss.npc_id,
                name: active.name.clone(),
                guardian: active.guardian.then_some(true),
                hp_bars: boss.hp_bars,
                first_seen: boss.first_seen,
                owner_index: boss.owner_index,
                max_hp: current_max_hp(boss),
                hp: hp[hp.partition_point(|p| p.0 < cutoff)..].to_vec(),
                death: boss.death,
                rise: active.rise,
                casts: boss.casts[boss.casts.len().saturating_sub(3)..].to_vec(),
                shields: self.shields.live_shields(id, boss),
                last_shield_damage: boss.shield_damage.last().map(|p| p.0),
            });
        }
        progress.sort_unstable_by_key(|boss| boss.index);
        (!progress.is_empty()).then_some(progress)
    }

    pub(super) fn interrupt(&mut self) {
        self.timeline.interrupted = true;
    }

    pub(super) fn invalid(&mut self) {
        self.timeline.invalid = true;
    }

    pub(super) fn transition(&mut self, code: i32, now: i64, start: i64) {
        if start != 0 {
            self.timeline.transitions.push((elapsed(now, start), code));
        } else if matches!(code, 0 | 2 | 4) {
            self.clear_pre_pull_events();
        }
    }

    fn register(&mut self, entity: &Entity, time: u32) -> usize {
        let index = self.timeline.bosses.len();
        self.timeline.bosses.push(BossTrack {
            npc_id: entity.npc_id,
            hp_bars: entity.hp_bars.unwrap_or_default(),
            owner_index: self
                .active
                .get(&entity.owner_id)
                .map(|owner| owner.index as u32),
            first_seen: time,
            last_seen: time,
            ..Default::default()
        });
        self.active.insert(
            entity.id,
            ActiveBoss {
                index,
                name: entity.name.clone(),
                guardian: entity.grade == "raid",
                ..Default::default()
            },
        );
        self.resolve_events(entity.id);
        index
    }

    // A manual reset may leave the boss published. Its first fresh observation
    // can be a cast or a shield, before a hit supplies the current HP and maximum.
    fn actor_index(&mut self, entity: &Entity, time: u32) -> usize {
        self.active
            .get(&entity.id)
            .map(|actor| actor.index)
            .unwrap_or_else(|| self.register(entity, time))
    }

    pub(super) fn spawn(&mut self, entity: &Entity, hp: i64, max_hp: i64, now: i64, start: i64) {
        if entity.entity_type != EntityType::Boss {
            self.pending.retain(|(id, ..)| *id != entity.id);
            return;
        }
        if let Some(active) = self.active.get(&entity.id) {
            let boss = &self.timeline.bosses[active.index];
            if entity.npc_id != boss.npc_id || boss.death.is_some() {
                self.remove(entity.id, now, start);
            }
        }
        self.stat_change(entity, Some(hp), Some(max_hp), now, start);
    }

    pub(super) fn stat_change(
        &mut self,
        entity: &Entity,
        hp: Option<i64>,
        max_hp: Option<i64>,
        now: i64,
        start: i64,
    ) {
        if entity.entity_type != EntityType::Boss || (hp.is_none() && max_hp.is_none()) {
            return;
        }
        let time = elapsed(now, start);
        let index = self.actor_index(entity, time);
        let active = self.active.get_mut(&entity.id).unwrap();
        let boss = &mut self.timeline.bosses[index];
        // Damage packets update this history independently of Entity.stats.
        let max_hp = max_hp.unwrap_or_else(|| current_max_hp(boss));
        let Some(hp) = hp.or_else(|| boss.hp.last().map(|sample| sample.1)) else {
            boss.max_hp = max_hp;
            boss.last_seen = time;
            return;
        };
        if start == 0 {
            boss.hp.clear();
        }
        active.observe_hp(boss, time, hp, max_hp, false);
    }

    pub(super) fn record_damage(
        &mut self,
        target: &Entity,
        source: &Entity,
        tracker: &EntityTracker,
        data: &DamageData,
        now: i64,
        start: i64,
    ) {
        if target.entity_type != EntityType::Boss {
            return;
        }
        let time = elapsed(now, start);
        let active = if let Some(active) = self.active.get_mut(&target.id) {
            active
        } else {
            self.register(target, time);
            self.active.get_mut(&target.id).unwrap()
        };
        let boss = &mut self.timeline.bosses[active.index];
        let shield_damage = data.shield_damage.unwrap_or_default();
        let hit = data.damage > 0 || shield_damage > 0;
        active.observe_hp(boss, time, data.target_current_hp, data.target_max_hp, hit);
        if shield_damage > 0 {
            if let Some((last, total)) = boss.shield_damage.last_mut()
                && *last / 1000 == time / 1000
            {
                *last = time;
                *total += shield_damage;
            } else {
                boss.shield_damage.push((time, shield_damage));
            }
        }
        if hit {
            active.mark_hit(&mut boss.hp.last_mut().unwrap().2, source, tracker);
        }
    }

    fn track_mut(&mut self, id: u64, now: i64, start: i64) -> Option<(u32, &mut BossTrack)> {
        let active = self.active.get(&id)?;
        let boss = &mut self.timeline.bosses[active.index];
        let time = elapsed(now, start);
        boss.last_seen = time;
        Some((time, boss))
    }

    pub(super) fn cast(&mut self, entity: &Entity, skill_id: u32, now: i64, start: i64) {
        if start == 0 || skill_id == 0 {
            return;
        }
        let time = elapsed(now, start);
        let index = self.actor_index(entity, time);
        let boss = &mut self.timeline.bosses[index];
        boss.last_seen = time;
        boss.casts.push((time, skill_id));
    }

    pub(super) fn death(&mut self, id: u64, now: i64, start: i64) {
        if start == 0 {
            self.remove(id, now, start);
        } else if let Some((time, boss)) = self.track_mut(id, now, start) {
            boss.death.get_or_insert(time);
            self.shields.remove(id);
        }
    }

    pub(super) fn unpublish(&mut self, id: u64, now: i64, start: i64) {
        if start == 0 {
            self.remove(id, now, start);
        } else if let Some(active) = self.active.get_mut(&id) {
            // Keep the track for a returning object, but it must not compete
            // with a visible boss of the same type while out of view.
            active.unpublished = true;
            let boss = &mut self.timeline.bosses[active.index];
            boss.last_seen = elapsed(now, start);
            self.shields.unpublish(id, boss);
        }
    }

    pub(super) fn remove(&mut self, id: u64, now: i64, start: i64) {
        let active = self.active.remove(&id);
        let pending = self.pending.len();
        self.pending.retain(|(actor, ..)| *actor != id);
        if self.pending.len() != pending || active.is_some() {
            self.retire(id);
        }
        let Some(active) = active else {
            return;
        };
        self.shields.remove(id);
        if start != 0 {
            let boss = &mut self.timeline.bosses[active.index];
            boss.last_seen = elapsed(now, start);
            boss.removal = Some(boss.last_seen);
            return;
        }
        // Before combat keep only currently published bosses, with no history of
        // objects that disappeared while waiting for the pull.
        self.timeline.bosses.remove(active.index);
        let removed = active.index as u32;
        let reindex = |index: u32| match index.cmp(&removed) {
            std::cmp::Ordering::Equal => None,
            std::cmp::Ordering::Greater => Some(index - 1),
            std::cmp::Ordering::Less => Some(index),
        };
        self.events.retain_mut(|(_, event)| match event {
            BossEvent::State { boss_index, .. } | BossEvent::Stagger { boss_index, .. } => {
                let Some(index) = reindex(*boss_index) else {
                    return false;
                };
                *boss_index = index;
                true
            }
            // keep the trigger even if we removed the boss
            BossEvent::Trigger {
                source_boss_index, ..
            } => {
                *source_boss_index = source_boss_index.and_then(reindex);
                true
            }
        });
        for other in self.active.values_mut() {
            if other.index > active.index {
                other.index -= 1;
            }
            let owner = &mut self.timeline.bosses[other.index].owner_index;
            *owner = owner.and_then(reindex);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::{
        id_tracker::IdTracker, party_tracker::PartyTracker, status_tracker::StatusTracker,
    };
    use meter_defs::defs::SkillDamageEvent;
    use std::{cell::RefCell, rc::Rc};

    fn boss(id: u64) -> Entity {
        Entity {
            id,
            entity_type: EntityType::Boss,
            npc_id: 42,
            ..Default::default()
        }
    }

    #[test]
    fn same_name_instances_and_reused_object_ids_keep_separate_lifetimes() {
        let mut recorder = BossTimelineRecorder::default();
        let mut add = boss(3);
        add.owner_id = 2;
        recorder.spawn(&boss(1), 100, 100, 500, 0);
        recorder.spawn(&boss(2), 100, 100, 600, 0);
        recorder.spawn(&add, 40, 40, 700, 0);
        recorder.unpublish(1, 800, 0);
        recorder.reset(true);
        recorder.cast(&add, 777, 1200, 1000);
        recorder.death(3, 1250, 1000);
        recorder.remove(3, 1300, 1000);
        recorder.spawn(&add, 30, 40, 1400, 1000);
        recorder.cast(&boss(2), 888, 1500, 1000);
        let tracks = recorder.take_snapshot().unwrap().bosses;
        assert_eq!(tracks.len(), 3);
        assert_eq!(tracks[0].casts, [(500, 888)]);
        assert_eq!(tracks[1].owner_index, Some(0));
        assert_eq!(tracks[1].casts, [(200, 777)]);
        assert_eq!(tracks[1].death, Some(250));
        assert_eq!(tracks[1].removal, Some(300));
        assert_eq!(tracks[2].hp, [(400, 30, 0)]);
        assert!(tracks[2].death.is_none());
    }

    #[test]
    fn partial_stats_preserve_intervening_heals_and_latest_damage_hp() {
        let tracker = players();
        let source = &tracker.entities[&1];
        let mut recorder = BossTimelineRecorder::default();
        let mut target = boss(10);
        target.stats.insert(1, 100);
        target.stats.insert(27, 100);
        recorder.spawn(&target, 100, 100, 500, 0);
        let mut hit = DamageData::from_event(0, 0, &SkillDamageEvent::default());
        hit.damage = 90;
        hit.target_max_hp = 100;
        hit.target_current_hp = 10;
        recorder.record_damage(&target, source, &tracker, &hit, 1100, 1000);
        recorder.stat_change(&target, None, Some(120), 1150, 1000);
        recorder.stat_change(&target, Some(95), None, 1200, 1000);
        hit.target_max_hp = 120;
        hit.target_current_hp = 5;
        recorder.record_damage(&target, source, &tracker, &hit, 1250, 1000);
        let track = &recorder.timeline.bosses[0];
        assert_eq!(track.max_hp_changes, [(150, 120)]);
        assert_eq!(
            track.hp,
            [
                (0, 100, 0),
                (100, 10, LOCAL),
                (150, 10, 0),
                (200, 95, 0),
                (250, 5, LOCAL)
            ]
        );
    }

    fn players() -> EntityTracker {
        let ids = Rc::new(RefCell::new(IdTracker::new()));
        let parties = Rc::new(RefCell::new(PartyTracker::new(ids.clone())));
        let statuses = Rc::new(RefCell::new(StatusTracker::new(parties.clone())));
        let mut tracker = EntityTracker::new(statuses, ids, parties.clone());
        tracker.local_entity_id = 1;
        for id in 1..=5 {
            if id < 5 {
                parties
                    .borrow_mut()
                    .add(1, if id == 4 { 2 } else { 1 }, 100 + id, id, None);
            }
            tracker.entities.insert(
                id,
                Entity {
                    id,
                    character_id: 100 + id,
                    entity_type: EntityType::Player,
                    ..Default::default()
                },
            );
        }
        tracker
    }

    #[test]
    fn live_frame_retains_reset_after_it_leaves_the_tail_and_after_save() {
        let mut recorder = BossTimelineRecorder::default();
        let tracker = players();
        let target = boss(10);
        recorder.spawn(&boss(11), 100, 100, 400, 0);
        recorder.spawn(&target, 1, 100, 500, 0);
        let mut hit = DamageData::from_event(0, 0, &SkillDamageEvent::default());
        hit.target_max_hp = 100;
        hit.target_current_hp = 60;
        hit.damage = 1;
        recorder.record_damage(&target, &tracker.entities[&1], &tracker, &hit, 1000, 0);
        assert!(recorder.live_progress().unwrap()[0].rise.is_none());
        recorder.unpublish(target.id, 1100, 1000);
        assert!(recorder.live_progress().is_none());
        recorder.stat_change(&target, Some(90), None, 1500, 1000);
        for second in 1..=8 {
            let now = 1000 + second * 1000;
            recorder.cast(&target, second as u32, now, 1000);
            hit.target_current_hp = 90 - second;
            recorder.record_damage(&target, &tracker.entities[&1], &tracker, &hit, now, 1000);
        }
        recorder.death(10, 9100, 1000);
        let saved = recorder.take_snapshot().unwrap();
        let frame = recorder.live_progress().unwrap();
        assert_eq!(frame.len(), 1);
        assert_eq!(frame[0].index, 1);
        assert_eq!(frame[0].rise, Some((500, 60, 90)));
        assert_eq!(frame[0].death, Some(8100));
        assert_eq!(frame[0].hp, saved.bosses[1].hp[7..]);
        assert_eq!(frame[0].casts, [(6000, 6), (7000, 7), (8000, 8)]);
        recorder.reset(false);
        assert!(recorder.live_progress().is_none());
    }

    #[test]
    fn only_adjacent_small_hit_reversals_share_an_hp_sample() {
        let tracker = players();
        let mut recorder = BossTimelineRecorder::default();
        let target = boss(10);
        recorder.spawn(&target, 10_000, 10_000, 500, 0);
        let hit = |recorder: &mut BossTimelineRecorder, ms: i64, id, hp| {
            let mut data = DamageData::from_event(0, 0, &SkillDamageEvent::default());
            data.damage = 1;
            data.target_max_hp = 10_000;
            data.target_current_hp = hp;
            recorder.record_damage(
                &target,
                &tracker.entities[&id],
                &tracker,
                &data,
                1000 + ms,
                1000,
            );
        };
        hit(&mut recorder, 100, 1, 8000);
        hit(&mut recorder, 110, 2, 8010);
        hit(&mut recorder, 121, 2, 8011); // too late
        hit(&mut recorder, 123, 3, 8022); // too large
        hit(&mut recorder, 124, 4, 8023);
        recorder.stat_change(&target, Some(8024), None, 1125, 1000);
        hit(&mut recorder, 126, 1, 8000);
        recorder.stat_change(&target, Some(7999), None, 1127, 1000);
        hit(&mut recorder, 128, 2, 8000);
        assert_eq!(
            recorder.timeline.bosses[0].hp,
            [
                (0, 10_000, 0),
                (110, 8010, LOCAL | TEAMMATE),
                (121, 8011, TEAMMATE),
                (123, 8022, TEAMMATE),
                (124, 8023, OTHER_PARTY),
                (125, 8024, 0),
                (127, 7999, LOCAL),
                (128, 8000, TEAMMATE),
            ]
        );
    }

    #[test]
    fn subsecond_reset_preserves_extrema_and_hit_evidence() {
        let tracker = players();
        let mut recorder = BossTimelineRecorder::default();
        let target = boss(10);
        recorder.spawn(&target, 100, 100, 500, 0);
        for (ms, id, hp, max_hp, shield) in [
            (0, 1, 80, 100, None),
            (100, 2, 70, 100, Some(10)),
            (150, 2, 50, 100, Some(20)),
            (200, 3, 1, 100, None),
            (300, 4, 90, 100, None),
            (400, 5, 85, 100, None),
            (500, 2, 60, 80, None),
            (600, 1, 40, 80, None),
            (1000, 1, 40, 80, Some(5)),
        ] {
            let mut hit = DamageData::from_event(0, 0, &SkillDamageEvent::default());
            hit.damage = if ms == 1000 { 0 } else { 1 };
            hit.shield_damage = shield;
            hit.target_current_hp = hp;
            hit.target_max_hp = max_hp;
            recorder.record_damage(
                &target,
                &tracker.entities[&id],
                &tracker,
                &hit,
                1000 + ms,
                if ms == 0 { 0 } else { 1000 },
            );
        }
        let track = &recorder.timeline.bosses[0];
        assert_eq!(track.shield_damage, [(150, 30), (1000, 5)]);
        assert_eq!(
            recorder.live_progress().unwrap()[0].last_shield_damage,
            Some(1000)
        );
        assert_eq!(track.max_hp_changes, [(500, 80)]);
        assert!(recorder.live_progress().unwrap()[0].rise.is_none());
        assert_eq!(
            track.hp,
            [
                (0, 100, 0),
                (200, 1, LOCAL | (2 * TEAMMATE)),
                (300, 90, OTHER_PARTY),
                (400, 85, UNKNOWN),
                (500, 60, TEAMMATE),
                (600, 40, LOCAL),
                (1000, 40, LOCAL)
            ]
        );
    }
}
