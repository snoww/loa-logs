use super::{ActiveBoss, BossEvent, BossTimelineRecorder, Entity, EntityType, elapsed};
use meter_defs::defs::PKTTriggerStartNotify;

// we can get state and stagger before NewNpc
const MAX_PENDING: usize = 128;
// pending events can still be added after we hit this limit
const MAX_PRE_PULL: usize = 512;

#[derive(Debug)]
pub(super) enum Observation {
    State(u32, i32, String),
    Stagger(u32, bool),
}

impl ActiveBoss {
    fn change(&mut self, observation: Observation) -> Option<BossEvent> {
        let boss_index = self.index as u32;
        match observation {
            Observation::State(time, state_index, name) => {
                if self
                    .state
                    .as_ref()
                    .is_some_and(|(i, s)| *i == state_index && *s == name)
                {
                    return None;
                }
                self.state = Some((state_index, name.clone()));
                Some(BossEvent::State {
                    time,
                    boss_index,
                    state_index,
                    name,
                })
            }
            Observation::Stagger(time, on) => {
                (self.stagger.replace(on) != Some(on)).then_some(BossEvent::Stagger {
                    time,
                    boss_index,
                    on,
                })
            }
        }
    }
}

impl BossTimelineRecorder {
    pub(in crate::live) fn clear_pre_pull_events(&mut self) {
        self.sequence = 0;
        self.events.clear();
        self.pending.clear();
        self.retired.clear();
        for active in self.active.values_mut() {
            active.state = None;
            active.stagger = None;
        }
    }

    pub(in crate::live) fn possible_boss(&self, entity: Option<&Entity>, start: i64) -> bool {
        let Some(entity) = entity else { return true };
        match entity.entity_type {
            EntityType::Unknown => true,
            // entity tracker can still have the boss from the last pull
            EntityType::Boss => start != 0 || self.active.contains_key(&entity.id),
            _ => false,
        }
    }

    fn accepting_events(&self, start: i64) -> bool {
        // we can still have buffered damage to process after a clear or wipe
        self.terminal.is_none()
            && !self
                .timeline
                .transitions
                .iter()
                .any(|(_, code)| matches!(code, 0 | 2 | 3 | 4))
            && (start != 0 || self.events.len() < MAX_PRE_PULL)
    }

    pub(in crate::live) fn npc_state(
        &mut self,
        id: u64,
        index: i32,
        name: String,
        now: i64,
        start: i64,
    ) {
        self.observe(
            id,
            Observation::State(elapsed(now, start), index, name),
            start,
        );
    }

    pub(in crate::live) fn stagger(&mut self, id: u64, on: bool, now: i64, start: i64) {
        self.observe(id, Observation::Stagger(elapsed(now, start), on), start);
    }

    fn observe(&mut self, id: u64, observation: Observation, start: i64) {
        if id == 0 || !self.accepting_events(start) {
            return;
        }
        self.sequence += 1;
        if let Some(active) = self.active.get_mut(&id) {
            if let Some(event) = active.change(observation) {
                self.events.push((self.sequence, event));
            }
        } else if !self.retired.contains(&id) {
            if self.pending.len() == MAX_PENDING {
                self.pending.remove(0);
            }
            self.pending.push((id, self.sequence, observation));
        }
    }

    pub(super) fn resolve_events(&mut self, id: u64) {
        self.retired.retain(|actor| *actor != id);
        let active = self.active.get_mut(&id).unwrap();
        for (_, order, observation) in self.pending.extract_if(.., |(actor, ..)| *actor == id) {
            if let Some(event) = active.change(observation) {
                self.events.push((order, event));
            }
        }
    }

    pub(super) fn retire(&mut self, id: u64) {
        // ignore late packets in case the same id gets reused
        if self.retired.len() == MAX_PENDING {
            self.retired.pop_front();
        }
        self.retired.push_back(id);
    }

    pub(in crate::live) fn trigger(
        &mut self,
        packet: &PKTTriggerStartNotify,
        source: Option<&Entity>,
        now: i64,
        start: i64,
    ) {
        if !self.accepting_events(start) {
            return;
        }
        let id = packet.source_entity_id;
        let npc = if id == 0 {
            Some(0)
        } else {
            source
                .filter(|entity| {
                    matches!(
                        entity.entity_type,
                        EntityType::Boss | EntityType::Npc | EntityType::Summon
                    )
                })
                .map(|entity| entity.npc_id)
                .filter(|template| *template != 0)
        };
        let boss = self
            .active
            .get(&id)
            .filter(|actor| Some(self.timeline.bosses[actor.index].npc_id) == npc)
            .map(|actor| actor.index as u32);
        match packet.signal {
            // assembly
            27 => {}
            // clear, wipe and phase changes can have a source id of 0
            32 | 55 | 57..=64 | 74..=83 | 112 | 113 if start != 0 => {}
            // some mechs are triggered by a separate npc
            8 | 14..=20 | 115 | 116 | 126.. if matches!(npc, Some(1..)) => {
                // ignore npcs left over from the last pull
                if start == 0
                    && self.active.is_empty()
                    && !self
                        .events
                        .iter()
                        .any(|(_, e)| matches!(e, BossEvent::Trigger { signal: 27, .. }))
                {
                    return;
                }
            }
            _ => return,
        }
        self.sequence += 1;
        self.events.push((
            self.sequence,
            BossEvent::Trigger {
                time: elapsed(now, start),
                zone: packet.u32_0,
                signal: packet.signal,
                unit: packet.trigger_unit_index,
                source_npc_id: npc,
                source_boss_index: boss,
            },
        ));
    }
}
