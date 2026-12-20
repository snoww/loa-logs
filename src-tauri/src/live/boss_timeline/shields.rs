use super::{BossTimelineRecorder, Entity, elapsed};
use crate::live::status_tracker::{StatusEffectDetails, StatusEffectTargetType};
use crate::models::{BossShield, BossTrack, LiveBossShield};
use hashbrown::HashMap;

/// Packet instance IDs only matter while the corresponding shield is active.
#[derive(Debug, Default)]
pub(super) struct ShieldTracker {
    active: HashMap<(u64, u32), ActiveShield>,
}

#[derive(Debug)]
struct ActiveShield {
    index: usize,
    last_decrease: bool,
}

impl ShieldTracker {
    pub(super) fn live_shields(&self, id: u64, boss: &BossTrack) -> Vec<LiveBossShield> {
        let mut shields: Vec<_> = self
            .active
            .iter()
            .filter(|((target, _), _)| *target == id)
            .map(|(_, active)| {
                let shield = &boss.shields[active.index];
                LiveBossShield {
                    effect_id: shield.effect_id,
                    applied: shield.applied,
                    initial: shield.initial,
                    balance: shield.updates.last().map(|p| p.1).or(shield.initial),
                }
            })
            .collect();
        shields.sort_unstable_by_key(|shield| (shield.applied, shield.effect_id));
        shields
    }

    pub(super) fn remove(&mut self, id: u64) {
        self.active.retain(|&(target, _), _| target != id);
    }
}

impl BossTimelineRecorder {
    pub(in crate::live) fn shield_applied(
        &mut self,
        target: &Entity,
        effect: &StatusEffectDetails,
        now: i64,
        start: i64,
    ) {
        self.observe_shield(target, effect, now, start, true);
    }

    pub(in crate::live) fn shield_balance(
        &mut self,
        target: &Entity,
        effect: &StatusEffectDetails,
        now: i64,
        start: i64,
    ) {
        self.observe_shield(target, effect, now, start, false);
    }

    fn observe_shield(
        &mut self,
        target: &Entity,
        effect: &StatusEffectDetails,
        now: i64,
        start: i64,
        applied: bool,
    ) {
        if effect.target_type != StatusEffectTargetType::Local || target.id != effect.target_id {
            return;
        }
        let time = elapsed(now, start);
        let index = if let Some(actor) = self.active.get(&target.id) {
            actor.index
        } else {
            self.observe_actor(target, now, start);
            let Some(actor) = self.active.get(&target.id) else {
                return;
            };
            actor.index
        };
        let track = &mut self.timeline.bosses[index];
        track.last_seen = time;
        let key = (effect.target_id, effect.instance_id);
        let value = effect.value;
        if let Some(active) = self.shields.active.get_mut(&key) {
            let shield = &mut track.shields[active.index];
            if start == 0 {
                shield.updates.clear();
                if applied {
                    shield.initial = (value > 0).then_some(value);
                } else if shield.initial != Some(value) {
                    shield.updates.push((0, value));
                }
            } else {
                let previous = shield.updates.last().map(|p| p.1).or(shield.initial);
                if !applied && previous == Some(value) {
                    return;
                }
                // Preserve refreshes and recharge peaks even if depleted in the same second.
                let decrease = !applied && previous.is_some_and(|v| v > value);
                if decrease
                    && active.last_decrease
                    && let Some(last) = shield.updates.last_mut()
                    && time / 1000 == last.0 / 1000
                {
                    *last = (time, value);
                } else {
                    shield.updates.push((time, value));
                }
                active.last_decrease = decrease;
            }
        } else {
            let index = track.shields.len();
            let mut shield = BossShield {
                effect_id: effect.status_effect_id,
                applied: time,
                initial: (applied && value > 0).then_some(value),
                ..Default::default()
            };
            if !applied {
                // Snapshots and syncs can start halfway through a shield.
                shield.updates.push((time, value));
            }
            track.shields.push(shield);
            self.shields.active.insert(
                key,
                ActiveShield {
                    index,
                    last_decrease: false,
                },
            );
        }
    }

    pub(in crate::live) fn unpublish_shields(&mut self, id: u64, now: i64, start: i64) {
        if self.shields.active.is_empty() {
            return;
        }
        let Some(actor) = self.active.get(&id) else {
            return;
        };
        // Visibility ended, but neither a break nor an expiry was observed.
        let track = &mut self.timeline.bosses[actor.index];
        if start == 0 {
            self.shields.remove(id);
            track.shields.clear();
        } else {
            self.shields.active.retain(|&(target, _), active| {
                if target != id {
                    return true;
                }
                track.last_seen = elapsed(now, start);
                track.shields[active.index].removed = Some(track.last_seen);
                false
            });
        }
    }

    pub(in crate::live) fn shields_removed(
        &mut self,
        id: u64,
        instances: &[u32],
        reason: u8,
        now: i64,
        start: i64,
    ) {
        if self.shields.active.is_empty() {
            return;
        }
        for &instance in instances {
            let Some(ActiveShield { index, .. }) = self.shields.active.remove(&(id, instance))
            else {
                continue;
            };
            let Some((time, track)) = self.track_mut(id, now, start) else {
                continue;
            };
            if start == 0 {
                // Retain only shields still present when combat starts.
                track.shields.remove(index);
                for (&(target, _), active) in &mut self.shields.active {
                    if target == id && active.index > index {
                        active.index -= 1;
                    }
                }
            } else {
                track.shields[index].removed = Some(time);
                track.shields[index].reason = Some(reason);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::EntityType;

    #[test]
    fn unpublishing_ends_shield_visibility_without_ending_the_boss() {
        let mut recorder = BossTimelineRecorder::default();
        let boss = Entity {
            id: 7,
            entity_type: EntityType::Boss,
            ..Default::default()
        };
        let effect = StatusEffectDetails {
            target_type: StatusEffectTargetType::Local,
            target_id: boss.id,
            instance_id: 1,
            status_effect_id: 42,
            value: 100,
            ..Default::default()
        };
        recorder.shield_applied(&boss, &effect, 1010, 1000);
        recorder.unpublish_shields(boss.id, 1100, 1000);
        recorder.spawn(&boss, 50, 100, 1200, 1000);
        recorder.shield_balance(&boss, &effect, 1300, 1000);
        let [track] = recorder.timeline.bosses.as_slice() else {
            panic!("lost boss continuity")
        };
        let [old, new] = track.shields.as_slice() else {
            panic!("reused a stale shield")
        };
        assert_eq!((old.removed, old.reason), (Some(100), None));
        assert_eq!(new.updates, [(300, 100)]);
    }

    #[test]
    fn overlapping_shields_keep_recharges_and_independent_removal_reasons() {
        let mut recorder = BossTimelineRecorder::default();
        let boss = Entity {
            id: 7,
            entity_type: EntityType::Boss,
            ..Default::default()
        };
        recorder.spawn(&boss, 100, 100, 900, 0);
        let mut effect = StatusEffectDetails {
            target_type: StatusEffectTargetType::Local,
            target_id: boss.id,
            instance_id: 1,
            status_effect_id: 42,
            value: 100,
            ..Default::default()
        };
        recorder.shield_balance(&boss, &effect, 950, 0);
        effect.instance_id = 2;
        effect.value = 80;
        recorder.shield_applied(&boss, &effect, 960, 0);
        effect.value = 100;
        recorder.shield_applied(&boss, &effect, 970, 0);
        effect.value = 95;
        recorder.shield_balance(&boss, &effect, 980, 0);
        for (time, value) in [(1100, 70), (1200, 30), (1300, 90), (1400, 55), (1500, 0)] {
            effect.value = value;
            recorder.shield_balance(&boss, &effect, time, 1000);
        }
        recorder.shields_removed(7, &[2], 4, 1510, 1000);
        let live = recorder
            .shields
            .live_shields(7, &recorder.timeline.bosses[0]);
        assert_eq!(live.len(), 1);
        assert_eq!(live[0].balance, Some(100));
        recorder.shields_removed(7, &[1], 1, 2100, 1000);
        let shields = &recorder.timeline.bosses[0].shields;
        assert_eq!(shields[0].initial, None);
        assert_eq!(shields[0].updates, [(0, 100)]);
        assert_eq!(
            (shields[0].removed, shields[0].reason),
            (Some(1100), Some(1))
        );
        assert_eq!(shields[1].initial, Some(100));
        assert_eq!(
            shields[1].updates,
            [(0, 95), (200, 30), (300, 90), (500, 0)]
        );
        assert_eq!(
            (shields[1].removed, shields[1].reason),
            (Some(510), Some(4))
        );
    }
}
