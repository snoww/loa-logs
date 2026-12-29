mod addon_type;
mod boss_timeline;
mod encounter_state;
mod entity_tracker;
mod id_tracker;
mod incapacitation;
mod inspect_stats;
mod manager;
mod next_skill;
pub(crate) mod npc_windows;
mod party_tracker;
mod player_stats;
mod rdps;
mod skill_tracker;
pub(crate) mod skill_windows;
mod stat_type;
mod status_tracker;
#[cfg(test)]
pub(crate) mod test_data;
mod utils;

use crate::api::{BanList, HeartBeatApi};
use crate::database::utils::apply_player_info;
use crate::live::encounter_state::EncounterState;
use crate::live::entity_tracker::{Entity, EntityTracker, get_current_and_max_hp};
use crate::live::id_tracker::IdTracker;
use crate::live::manager::{Command, EventManager};
use crate::live::party_tracker::{PartyTracker, RdpsPartyTrace};
use crate::live::stat_type::StatType;
use crate::live::status_tracker::{
    StatusEffectDetails, StatusEffectTargetType, StatusEffectType, StatusTracker,
    get_status_effect_value,
};
use crate::local::{LocalInfo, LocalPlayer, LocalPlayerRepository};
use crate::models::{DamageData, EntityType, Identity, TripodIndex};
use crate::nineveh::NinevehIPCPair;
use crate::settings::Settings;
use crate::utils::{get_class_from_id, is_support_class};
use anyhow::Result;
use chrono::Utc;
use hashbrown::HashMap;
use log::{info, warn};
use meter_decryption::PacketProcessResult;
use meter_defs::{BiSerializable, GamePacket, IntoLoaPacket, defs::*};
use nineveh_formats::ipc::{
    ConnectionId, IPCClientToServerMessage, IPCServerToClientMessage, PacketAction, PacketDirection,
};
use serde::Serialize;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tokio::runtime::Handle;
use tokio::sync::mpsc::UnboundedReceiver;

use crate::context::AppContext;

// Flip these only when debugging live inspect / attribution issues.
pub(crate) const DEBUG_TRACE_INSPECT_PACKETS: bool = true;
/// Per-hit damage state dumps, enabled through the environment so a shipped build can produce traces without a rebuild.
pub(crate) static DEBUG_DUMP_DAMAGE_STATE_JSON: LazyLock<bool> =
    LazyLock::new(|| debug_flag_from_environment("LOGS_DEBUG_DUMP_DAMAGE_STATE_JSON"));

fn debug_flag_from_environment(variable_name: &str) -> bool {
    std::env::var(variable_name).is_ok_and(|value| {
        let value = value.trim();
        value == "1"
            || value.eq_ignore_ascii_case("true")
            || value.eq_ignore_ascii_case("yes")
            || value.eq_ignore_ascii_case("on")
    })
}

// Only enabled categories leave the player's nDPS; damage and stat gains are unchanged.
pub(crate) const ATTRIBUTE_NPC_BONUSES_TO_NPC: npc_windows::NpcDamageAttribution =
    npc_windows::NpcDamageAttribution::DAMAGE_TAKEN;
// Only Atropine's AP bonus is attributed; speed-derived damage remains player-owned.
pub(crate) const ATTRIBUTE_ATROPINE_ATTACK_POWER_TO_POTION: bool = false;

static COMPUTE_STAT_DAMAGE_METRICS: AtomicBool = AtomicBool::new(true);
const LIVE_DURATION_EXCEED: Duration = Duration::from_millis(100);

pub(crate) fn compute_stat_damage_metrics() -> bool {
    COMPUTE_STAT_DAMAGE_METRICS.load(Ordering::Relaxed)
}

fn set_compute_stat_damage_metrics(enabled: bool) {
    COMPUTE_STAT_DAMAGE_METRICS.store(enabled, Ordering::Relaxed);
}

pub struct StartArgs {
    pub app: AppHandle,
    pub ipc: NinevehIPCPair,
    pub runtime: Handle,
    pub settings: Option<Settings>,
    pub local_info: LocalInfo,
    pub local_player_repository: LocalPlayerRepository,
    pub heartbeat_api: HeartBeatApi,
    pub ban_list: BanList,
}

enum LiveEvent {
    Command(Command),
    Nineveh(IPCServerToClientMessage),
}

fn next_live_event(
    runtime: &Handle,
    command_rx: &mut UnboundedReceiver<Command>,
    ipc_rx: &mut UnboundedReceiver<IPCServerToClientMessage>,
) -> Option<LiveEvent> {
    runtime.block_on(async {
        tokio::select! {
            biased;
            Some(command) = command_rx.recv() => Some(LiveEvent::Command(command)),
            event = ipc_rx.recv() => event.map(LiveEvent::Nineveh),
        }
    })
}

fn parse_complete_packet<T: GamePacket>(bytes: &[u8]) -> Result<T> {
    let mut reader = meter_defs::io::Reader::new(bytes);
    let packet = T::deserialize(&mut reader)?;
    anyhow::ensure!(reader.data.is_empty(), "trailing packet bytes");
    Ok(packet)
}

impl DamageData {
    fn from_event(skill_id: u32, skill_effect_id: u32, event: &SkillDamageEvent) -> Self {
        Self {
            skill_id,
            skill_effect_id,
            damage: event.damage,
            shield_damage: event.shield_damage.p64_0,
            modifier: i32::from(event.modifier),
            critical_tier: event.critical_tier,
            target_current_hp: event.cur_hp,
            target_max_hp: event.max_hp,
            damage_attribute: event.damage_attr,
            damage_type: event.damage_type,
            stagger: event.stagger_amount,
        }
    }
}

pub fn start(args: StartArgs) -> Result<()> {
    info!("live::start");
    let StartArgs {
        app,
        mut ipc,
        runtime,
        settings,
        mut local_info,
        local_player_repository,
        mut heartbeat_api,
        mut ban_list,
    } = args;
    let (command_tx, mut command_rx) = tokio::sync::mpsc::unbounded_channel();
    let manager = EventManager::new(app.clone(), command_tx);
    let id_tracker = Rc::new(RefCell::new(IdTracker::new()));
    let party_tracker = Rc::new(RefCell::new(PartyTracker::new(id_tracker.clone())));
    let status_tracker = Rc::new(RefCell::new(StatusTracker::new(party_tracker.clone())));
    let mut entity_tracker = EntityTracker::new(
        status_tracker.clone(),
        id_tracker.clone(),
        party_tracker.clone(),
    );
    let mut state = EncounterState::new(app.clone());

    let mut damage_handler = meter_decryption::DamageEncryptionHandler::new();

    let mut last_update = Instant::now();
    let mut duration = Duration::from_millis(200);
    let mut last_party_update = Instant::now();
    let party_duration = Duration::from_millis(2000);
    let mut last_inspect_queue_scan = Instant::now();
    let inspect_queue_scan_duration = Duration::from_millis(200);
    let mut raid_end_cd = Instant::now();
    let mut startup_event_seq: i64 = 0;

    if let Some(settings) = settings {
        if settings.general.boss_only_damage {
            manager.set_boss_only_damage();
            info!("boss only damage enabled")
        }
        if settings.general.low_performance_mode {
            duration = Duration::from_millis(1500);
            set_compute_stat_damage_metrics(false);
            info!("low performance mode enabled")
        }
    } else {
        info!("no settings found, using defaults");
    }

    get_and_set_region(&app, &mut state, &mut ban_list);
    ban_list.refresh();

    let mut party_freeze = false;
    let mut rdps_party_trace = RdpsPartyTrace::default();
    let mut banned = false;
    let mut ban_toast_sent = false;
    let mut connection_ids_by_port: HashMap<u16, ConnectionId> = HashMap::new();

    while let Some(live_event) = next_live_event(&runtime, &mut command_rx, &mut ipc.1) {
        let event = match live_event {
            LiveEvent::Command(Command::Reset) => {
                party_freeze = false;
                if state.soft_reset(true) {
                    state.boss_timeline.interrupt();
                    entity_tracker.retire_fight_inspect_requests();
                } else {
                    state.boss_timeline.clear_pre_pull_events();
                }
                continue;
            }
            LiveEvent::Command(Command::Save) => {
                if !party_freeze {
                    state.party_info = update_party(&party_tracker, &entity_tracker);
                }
                let saved = if banned {
                    false
                } else {
                    state.force_release_startup_barrier(&mut entity_tracker, "forced_save");
                    info!("manual saving encounter");
                    state.save_to_db(true);
                    true
                };

                if state.soft_reset(true) {
                    state.boss_timeline.interrupt();
                    entity_tracker.retire_fight_inspect_requests();
                } else {
                    state.boss_timeline.clear_pre_pull_events();
                }
                state.resetting = false;
                state.saved = false;
                party_freeze = false;

                if saved {
                    app.emit("save-encounter", "")?;
                }
                continue;
            }
            LiveEvent::Nineveh(event) => event,
        };

        let (connection_id, packet_id, direction, packet) = match event {
            IPCServerToClientMessage::Connected { connections } => {
                connection_ids_by_port.clear();
                for connection in connections {
                    connection_ids_by_port.insert(connection.remote_port, connection.id);
                }
                queue_missing_party_inspects(
                    &ipc.0,
                    &connection_ids_by_port,
                    &mut damage_handler,
                    &mut entity_tracker,
                    state.startup_barrier_active(),
                );
                state.try_flush_startup_barrier(&mut entity_tracker);
                continue;
            }
            IPCServerToClientMessage::NewConnection { info } => {
                connection_ids_by_port.insert(info.remote_port, info.id);
                queue_missing_party_inspects(
                    &ipc.0,
                    &connection_ids_by_port,
                    &mut damage_handler,
                    &mut entity_tracker,
                    state.startup_barrier_active(),
                );
                state.try_flush_startup_barrier(&mut entity_tracker);
                continue;
            }
            IPCServerToClientMessage::ConnectionClosed { id } => {
                connection_ids_by_port.retain(|_, connection_id| *connection_id != id);
                if state.startup_barrier_active() && !connection_ids_by_port.contains_key(&6020) {
                    state.force_release_startup_barrier(&mut entity_tracker, "inspect_unavailable");
                }
                continue;
            }
            IPCServerToClientMessage::HandshakeAck => {
                continue;
            }
            IPCServerToClientMessage::PacketReceived {
                connection_id,
                packet_id,
                direction,
                packet,
            } => (connection_id, packet_id, direction, packet),
        };

        // always unconditionally forward, but let the damage handler process first
        if packet_id != 0 {
            let action_start = Instant::now();
            let action = match damage_handler.process_packet(&packet) {
                PacketProcessResult::ForwardOriginal => PacketAction::Send(packet.clone()),
                PacketProcessResult::ForwardModified(packet) => PacketAction::Send(packet),
                PacketProcessResult::Drop => PacketAction::Drop,
            };
            let _ = ipc.0.send(IPCClientToServerMessage::PacketAction {
                connection_id,
                packet_id,
                action,
            });
            exceed_process_duration(
                packet.header.opcode,
                "ipc_packet_action",
                action_start.elapsed(),
            );
        }

        let inspect_start = Instant::now();
        let inspect_results = damage_handler.drain_inspect_results();
        let inspect_result_count = inspect_results.len();
        for inspect_event in inspect_results {
            let inspect_name = inspect_event.result.name.clone();
            if DEBUG_TRACE_INSPECT_PACKETS {
                let result = &inspect_event.result;
                info!(
                    "inspect result received: name={inspect_name} stats={} items={} engravings={} gear={:.2}",
                    result.stat_pairs.len(),
                    result.equipped_items.len(),
                    result.engraving_datas.len(),
                    result.gear_level1.max(result.gear_level2)
                );
            }
            if let Some(applied) = entity_tracker.apply_inspect_result(inspect_event.result) {
                if DEBUG_TRACE_INSPECT_PACKETS {
                    info!("inspect result applied: name={}", applied.name);
                }
                if let Some(entity) = state.encounter.entities.get_mut(&applied.name) {
                    apply_player_info(entity, &applied.info, is_support_class(&entity.class_id));
                }
                state.queue_identity_buff_measurement(&applied, &entity_tracker);
            } else if DEBUG_TRACE_INSPECT_PACKETS {
                info!("inspect result deferred: name={inspect_name}");
            }
        }
        let inspect_elapsed = inspect_start.elapsed();
        if inspect_elapsed >= LIVE_DURATION_EXCEED {
            warn!(
                "slow inspect_results for opcode {:?}: {:?}, count={}",
                packet.header.opcode, inspect_elapsed, inspect_result_count
            );
        }
        // state.set_lal_debug_damage_key_base64(damage_handler.current_damage_key_base64());
        let barrier_start = Instant::now();
        state.try_flush_startup_barrier(&mut entity_tracker);
        if state.startup_barrier_active() && !connection_ids_by_port.contains_key(&6020) {
            state.force_release_startup_barrier(&mut entity_tracker, "inspect_unavailable");
        }
        exceed_process_duration(
            packet.header.opcode,
            "startup_barrier_pre_handler",
            barrier_start.elapsed(),
        );

        if matches!(direction, PacketDirection::ClientToServer) {
            // ignore c2s packets
            continue;
        }

        if last_inspect_queue_scan.elapsed() >= inspect_queue_scan_duration {
            last_inspect_queue_scan = Instant::now();
            queue_missing_party_inspects(
                &ipc.0,
                &connection_ids_by_port,
                &mut damage_handler,
                &mut entity_tracker,
                state.startup_barrier_active(),
            );
        }

        if manager.has_toggled_boss_only_damage() {
            state.boss_only_damage = true;
        } else {
            state.boss_only_damage = false;
            state.encounter.boss_only_damage = false;
        }

        let start = Instant::now();
        let handler_start = Instant::now();
        let packet_timestamp = Utc::now().timestamp_millis();
        let fight_start = state.encounter.fight_start;
        state.encounter.advance_grab_movements(packet_timestamp);
        match packet.header.opcode {
            PKTSkillMoveNotify::OPCODE => {
                if let Ok(pkt) = parse_complete_packet::<PKTSkillMoveNotify>(&packet.body) {
                    incapacitation::on_skill_move(
                        &mut state.encounter,
                        &entity_tracker.entities,
                        &pkt,
                        packet_timestamp,
                    );
                }
            }
            PKTSkillCancelNotify::OPCODE => {
                if let Ok(pkt) = parse_complete_packet::<PKTSkillCancelNotify>(&packet.body)
                    && let Some(entity) = entity_tracker
                        .entities
                        .get_mut(&pkt.object_id)
                        .filter(|entity| entity.entity_type == EntityType::Player)
                    && !entity.consume_skill_cancel(pkt.skill_id, packet_timestamp)
                {
                    state.on_skill_cancel(entity, pkt.skill_id, pkt.cancel_reason);
                }
            }
            PKTTeleportFinishNotify::OPCODE => {
                if let Ok(pkt) = parse_complete_packet::<PKTTeleportFinishNotify>(&packet.body) {
                    incapacitation::on_teleport(&mut state.encounter, &pkt, packet_timestamp);
                }
            }
            PKTSkillEffectTargetNotify::OPCODE => {
                if let Some(pkt) = packet.try_parse::<PKTSkillEffectTargetNotify>().unwrap() {
                    incapacitation::on_skill_effect_target(
                        &mut state.encounter,
                        &entity_tracker.entities,
                        &pkt,
                        Utc::now().timestamp_millis(),
                        &status_tracker.borrow(),
                    );
                }
            }
            PKTBattleItemUseNotify::OPCODE => {
                if let Ok(Some(pkt)) = packet.try_parse::<PKTBattleItemUseNotify>()
                    && let Some(entity) = pkt
                        .character_id
                        .value
                        .and_then(|id| id_tracker.borrow().get_entity_id(id))
                        .and_then(|id| entity_tracker.known_effect_owner(id))
                        .or_else(|| entity_tracker.get_entity_ref(pkt.object_id))
                    && let Some(item) = crate::data::EXTERNAL_ITEM_DATA.get(&pkt.item_id)
                {
                    state.on_battle_item_use(entity, &pkt, item, packet_timestamp);
                }
            }
            PKTCounterAttackNotify::OPCODE => {
                if let Some(pkt) = packet.try_parse::<PKTCounterAttackNotify>().unwrap()
                    && let Some(entity) = entity_tracker.entities.get(&pkt.source_id)
                {
                    state.on_counterattack(entity);
                }
            }
            opcode @ (PKTPCDeathNotify::OPCODE | PKTDeathNotify::OPCODE) => {
                match death_event(opcode, &packet.body, &mut entity_tracker.entities) {
                    Some(DeathEvent::Died(entity)) => {
                        let recorded = state.on_death(entity, packet_timestamp);
                        if recorded || entity.entity_type != EntityType::Player {
                            debug_print!(
                                "death: {}, {}, {}",
                                entity.name,
                                entity.entity_type,
                                entity.id
                            );
                            entity.npc_action = None;
                            entity.active_skill_cast = None;
                            state
                                .boss_timeline
                                .death(entity.id, packet_timestamp, fight_start);
                        }
                    }
                    Some(DeathEvent::Recovered(player)) => {
                        state.on_revive(player, packet_timestamp, None)
                    }
                    None => {}
                }
            }
            PKTIdentityGaugeChangeNotify::OPCODE => {
                if let Some(pkt) = packet.try_parse::<PKTIdentityGaugeChangeNotify>().unwrap() {
                    let timestamp = Utc::now().timestamp_millis();
                    entity_tracker.record_identity_gauge_change(
                        pkt.player_id,
                        pkt.identity_gauge1,
                        pkt.identity_gauge2,
                        pkt.identity_gauge3,
                        timestamp,
                    );

                    if let Some(local_player) =
                        state.encounter.entities.get(&state.encounter.local_player)
                        && local_player.class == "Arcanist"
                        && !banned
                    {
                        debug_print!(
                            "identity: {}, {}, {}",
                            pkt.identity_gauge1,
                            pkt.identity_gauge2,
                            pkt.identity_gauge3
                        );
                    }

                    if manager.can_emit_details() {
                        app.emit(
                            "identity-update",
                            Identity {
                                gauge1: pkt.identity_gauge1,
                                gauge2: pkt.identity_gauge2,
                                gauge3: pkt.identity_gauge3,
                            },
                        )?;
                    }
                }
            }
            PKTIdentityStanceChangeNotify::OPCODE => {
                if let Some(pkt) = packet.try_parse::<PKTIdentityStanceChangeNotify>().unwrap() {
                    entity_tracker.record_identity_stance(pkt.object_id, pkt.state);
                }
            }
            PKTInitEnv::OPCODE => {
                // three methods of getting local player info
                // 1. MigrationExecute    + InitEnv      + PartyInfo
                // 2. Cached Local Player + InitEnv      + PartyInfo
                //    > character_id        > entity_id    > player_info
                // 3. InitPC

                if let Some(pkt) = packet.try_parse::<PKTInitEnv>().unwrap() {
                    if !party_freeze {
                        state.party_info = update_party(&party_tracker, &entity_tracker);
                    }
                    state.raid_difficulty = "".to_string();
                    state.raid_difficulty_id = 0;

                    get_and_set_region(&app, &mut state, &mut ban_list);
                    ban_list.refresh();
                    // clear banned if local player isn't on list
                    if !ban_list.is_banned(entity_tracker.local_character_id) {
                        banned = false;
                        ban_toast_sent = false;
                    }
                    let fight_was_active = state.encounter.fight_start != 0;
                    rdps_party_trace.before_reset(
                        packet_timestamp,
                        state.encounter.fight_start,
                        &party_tracker.borrow(),
                    );
                    let entity = entity_tracker.init_env(pkt);
                    state.on_init_env(entity);
                    party_freeze = false;
                    if fight_was_active {
                        entity_tracker.retire_fight_inspect_requests();
                    }
                    state.disabled = banned;
                }
            }
            PKTInitPC::OPCODE => {
                if let Some(pkt) = packet.try_parse::<PKTInitPC>().unwrap() {
                    if pkt.player_id == 0 {
                        warn!("empty initpc");
                        continue;
                    }
                    let (hp, max_hp) = get_current_and_max_hp(&pkt.stat_pairs);
                    let entity = entity_tracker.init_pc(pkt);
                    info!(
                        "local player: {}, {}, {}, eid: {}, id: {}",
                        entity.name,
                        get_class_from_id(&entity.class_id),
                        entity.gear_level,
                        entity.id,
                        entity.character_id
                    );

                    local_info
                        .local_players
                        .entry(entity.character_id)
                        .and_modify(|e| {
                            e.name = entity.name.clone();
                            e.count += 1;
                        })
                        .or_insert(LocalPlayer {
                            name: entity.name.clone(),
                            count: 1,
                        });

                    local_player_repository
                        .write(&local_info)
                        .expect("could not save local players");

                    let character_id = entity.character_id;
                    state.on_init_pc(entity, hp, max_hp, &entity_tracker);
                    if let Some((old_entity_id, new_entity_id)) =
                        entity_tracker.take_last_reconnect_rebind()
                    {
                        state.rebind_startup_player_entity_ids(old_entity_id, new_entity_id);
                    }
                    queue_missing_party_inspects(
                        &ipc.0,
                        &connection_ids_by_port,
                        &mut damage_handler,
                        &mut entity_tracker,
                        state.startup_barrier_active(),
                    );
                    state.try_flush_startup_barrier(&mut entity_tracker);
                    if !banned && ban_list.is_banned(character_id) {
                        warn!("banned local player detected");
                        banned = true;
                        state.disabled = true;
                    }
                }
            }
            // PKTInitItem::OPCODE => {
            //     if let Some(pkt) = parse_pkt(&data, PKTInitItem::new, "PKTInitItem") {
            //         if pkt.storage_type == 1 || pkt.storage_type == 20 {
            //             entity_tracker.get_local_player_set_options(pkt.item_data_list);
            //         }
            //     }
            // }
            // PKTMigrationExecute::OPCODE => {
            //     if let Some(pkt) = parse_pkt(&data, PKTMigrationExecute::new, "PKTMigrationExecute")
            //     {
            //         entity_tracker.migration_execute(pkt);
            //         get_and_set_region(region_file_path.as_ref(), &mut state);
            //     }
            // }
            PKTNewPC::OPCODE => {
                if let Some(pkt) = packet.try_parse::<PKTNewPC>().unwrap() {
                    let (hp, max_hp) = get_current_and_max_hp(&pkt.pc_struct.stat_pairs);
                    let entity = entity_tracker.new_pc(pkt.pc_struct);
                    debug_print!(
                        "new PC: {}, {}, {}, eid: {}, cid: {}",
                        entity.name,
                        get_class_from_id(&entity.class_id),
                        entity.gear_level,
                        entity.id,
                        entity.character_id
                    );
                    let rebound_gate_eligible = state.startup_barrier_active()
                        && entity_tracker
                            .is_bootstrap_party_inspect_eligible_player_entity(&entity);
                    let rebound_name = entity.name.clone();
                    state.on_new_pc(entity, hp, max_hp, &entity_tracker);
                    let rebound = entity_tracker.take_last_reconnect_rebind();
                    if let Some((old_entity_id, new_entity_id)) = rebound {
                        state.rebind_startup_player_entity_ids(old_entity_id, new_entity_id);
                    }
                    if rebound.is_some()
                        && rebound_gate_eligible
                        && !entity_tracker.has_inspect_snapshot_for_name(&rebound_name)
                    {
                        entity_tracker.queue_forced_inspect_refresh(&rebound_name);
                    }
                    queue_missing_party_inspects(
                        &ipc.0,
                        &connection_ids_by_port,
                        &mut damage_handler,
                        &mut entity_tracker,
                        state.startup_barrier_active(),
                    );
                    state.try_flush_startup_barrier(&mut entity_tracker);
                }
            }
            PKTNewVehicle::OPCODE => {
                if let Some(pkt) = packet.try_parse::<PKTNewVehicle>().unwrap()
                    && let Some(pc_struct) = pkt.vehicle_struct.p_c_struct_conditional.p_c_struct
                {
                    let (hp, max_hp) = get_current_and_max_hp(&pc_struct.stat_pairs);
                    let entity = entity_tracker.new_pc(pc_struct);
                    debug_print!(
                        "new PC from vehicle: {}, {}, {}, eid: {}, cid: {}",
                        entity.name,
                        get_class_from_id(&entity.class_id),
                        entity.gear_level,
                        entity.id,
                        entity.character_id
                    );
                    let rebound_gate_eligible = state.startup_barrier_active()
                        && entity_tracker
                            .is_bootstrap_party_inspect_eligible_player_entity(&entity);
                    let rebound_name = entity.name.clone();
                    state.on_new_pc(entity, hp, max_hp, &entity_tracker);
                    let rebound = entity_tracker.take_last_reconnect_rebind();
                    if let Some((old_entity_id, new_entity_id)) = rebound {
                        state.rebind_startup_player_entity_ids(old_entity_id, new_entity_id);
                    }
                    if rebound.is_some()
                        && rebound_gate_eligible
                        && !entity_tracker.has_inspect_snapshot_for_name(&rebound_name)
                    {
                        entity_tracker.queue_forced_inspect_refresh(&rebound_name);
                    }
                    queue_missing_party_inspects(
                        &ipc.0,
                        &connection_ids_by_port,
                        &mut damage_handler,
                        &mut entity_tracker,
                        state.startup_barrier_active(),
                    );
                    state.try_flush_startup_barrier(&mut entity_tracker);
                }
            }
            PKTNewNpc::OPCODE => {
                if let Some(pkt) = packet.try_parse::<PKTNewNpc>().unwrap() {
                    let (hp, max_hp) = get_current_and_max_hp(&pkt.npc_struct.stat_pairs);
                    let entity = entity_tracker.new_npc(pkt, max_hp);
                    debug_print!(
                        "new {}: {}, eid: {}, id: {}, hp: {}",
                        entity.entity_type,
                        entity.name,
                        entity.id,
                        entity.npc_id,
                        max_hp
                    );
                    on_npc_spawn(
                        &mut state,
                        &status_tracker,
                        entity,
                        hp,
                        max_hp,
                        packet_timestamp,
                    );
                }
            }
            PKTNewNpcSummon::OPCODE => {
                if let Some(pkt) = packet.try_parse::<PKTNewNpcSummon>().unwrap() {
                    let (hp, max_hp) = get_current_and_max_hp(&pkt.npc_struct.stat_pairs);
                    let entity = entity_tracker.new_npc_summon(pkt, max_hp);
                    debug_print!(
                        "new {}: {}, eid: {}, id: {}, hp: {}",
                        entity.entity_type,
                        entity.name,
                        entity.id,
                        entity.npc_id,
                        max_hp
                    );
                    let source_id = entity.id;
                    let owner_id = entity.owner_id;
                    on_npc_spawn(
                        &mut state,
                        &status_tracker,
                        entity,
                        hp,
                        max_hp,
                        packet_timestamp,
                    );
                    state.on_source_owner_resolved(source_id, owner_id, &entity_tracker);
                }
            }
            PKTNewProjectile::OPCODE => {
                if let Some(pkt) = packet.try_parse::<PKTNewProjectile>().unwrap() {
                    entity_tracker.new_projectile(&pkt);
                    if let Some(entity) = entity_tracker
                        .entities
                        .get_mut(&pkt.projectile_info.owner_id)
                    {
                        entity.observe_player_skill_projectile(pkt.projectile_info.skill_id);
                        if pkt.projectile_info.skill_id == 0 {
                            state.on_battle_item_projectile(
                                &entity.name,
                                pkt.projectile_info.skill_effect,
                                pkt.projectile_info.projectile_id,
                                packet_timestamp,
                            );
                        }
                    }
                    state.on_source_owner_resolved(
                        pkt.projectile_info.projectile_id,
                        pkt.projectile_info.owner_id,
                        &entity_tracker,
                    );
                    if entity_tracker.id_is_player(pkt.projectile_info.owner_id)
                        && pkt.projectile_info.skill_id > 0
                    {
                        let key = (pkt.projectile_info.owner_id, pkt.projectile_info.skill_id);
                        if let Some(timestamp) = state.skill_tracker.skill_timestamp.get(&key) {
                            state
                                .skill_tracker
                                .projectile_id_to_timestamp
                                .insert(pkt.projectile_info.projectile_id, timestamp);
                        }
                    }
                }
            }
            PKTNewTrap::OPCODE => {
                if let Some(pkt) = packet.try_parse::<PKTNewTrap>().unwrap() {
                    entity_tracker.new_trap(&pkt);
                    if let Some(entity) = entity_tracker.entities.get_mut(&pkt.trap_struct.owner_id)
                    {
                        entity.observe_player_skill_trap(pkt.trap_struct.skill_id);
                    }
                    state.on_source_owner_resolved(
                        pkt.trap_struct.object_id,
                        pkt.trap_struct.owner_id,
                        &entity_tracker,
                    );
                    if entity_tracker.id_is_player(pkt.trap_struct.owner_id)
                        && pkt.trap_struct.skill_id > 0
                    {
                        let key = (pkt.trap_struct.owner_id, pkt.trap_struct.skill_id);
                        if let Some(timestamp) = state.skill_tracker.skill_timestamp.get(&key) {
                            state
                                .skill_tracker
                                .projectile_id_to_timestamp
                                .insert(pkt.trap_struct.object_id, timestamp);
                        }
                    }
                }
            }
            PKTBossBattleStateNotify::OPCODE => {
                if let Ok(pkt) = parse_complete_packet::<PKTBossBattleStateNotify>(&packet.body)
                    && state
                        .boss_timeline
                        .possible_boss(entity_tracker.entities.get(&pkt.object_id), fight_start)
                {
                    state.boss_timeline.npc_state(
                        pkt.object_id,
                        pkt.state_id,
                        pkt.state_text,
                        packet_timestamp,
                        fight_start,
                    );
                }
            }
            PKTParalyzationStateNotify::OPCODE => {
                if let Ok(pkt) = parse_complete_packet::<PKTParalyzationStateNotify>(&packet.body)
                    && pkt.active_flag <= 1
                    && state
                        .boss_timeline
                        .possible_boss(entity_tracker.entities.get(&pkt.object_id), fight_start)
                {
                    state.boss_timeline.stagger(
                        pkt.object_id,
                        pkt.active_flag == 1,
                        packet_timestamp,
                        fight_start,
                    );
                }
            }
            PKTRaidBegin::OPCODE => {
                if let Some(pkt) = packet.try_parse::<PKTRaidBegin>().unwrap() {
                    debug_print!("raid begin: {}", pkt.raid_id);
                    match pkt.raid_id {
                        308226 | 308227 | 308239 | 308339 => {
                            state.raid_difficulty = "Trial".to_string();
                            state.raid_difficulty_id = 7;
                        }
                        308428 | 308429 | 308420 | 308410 | 308411 | 308414 | 308422 | 308424
                        | 308421 | 308412 | 308423 | 308426 | 308416 | 308419 | 308415 | 308437
                        | 308417 | 308418 | 308425 | 308430 => {
                            state.raid_difficulty = "Challenge".to_string();
                            state.raid_difficulty_id = 8;
                        }
                        _ => {
                            state.raid_difficulty = "".to_string();
                            state.raid_difficulty_id = 0;
                        }
                    }
                    if !banned {
                        for character_id in
                            party_tracker.borrow().get_all_registered_party_characters()
                        {
                            if ban_list.is_banned(character_id) {
                                banned = true;
                                state.disabled = true;
                                break;
                            }
                        }
                    }
                }
            }
            PKTRaidBossKillNotify::OPCODE => {
                state.raid_clear = true;
                if state.request_phase_transition(1, &mut entity_tracker) {
                    queue_missing_party_inspects(
                        &ipc.0,
                        &connection_ids_by_port,
                        &mut damage_handler,
                        &mut entity_tracker,
                        true,
                    );
                } else {
                    state.on_phase_transition(1);
                }
                info!("phase: 1 - RaidBossKillNotify");
            }
            PKTRaidResult::OPCODE => {
                const RAID_RESULT_CLEAR: u8 = 1;
                let raid_result = match packet.try_parse::<PKTRaidResult>() {
                    Ok(packet) => packet.map(|result| result.raid_result),
                    Err(err) => {
                        warn!("failed to parse PKTRaidResult: {err}");
                        None
                    }
                };
                state.raid_clear |= raid_result == Some(RAID_RESULT_CLEAR);
                if !party_freeze {
                    state.party_info = update_party(&party_tracker, &entity_tracker);
                }
                party_freeze = true;
                if state.request_phase_transition(0, &mut entity_tracker) {
                    queue_missing_party_inspects(
                        &ipc.0,
                        &connection_ids_by_port,
                        &mut damage_handler,
                        &mut entity_tracker,
                        true,
                    );
                } else {
                    state.on_phase_transition(0);
                }
                raid_end_cd = Instant::now();
                info!(
                    "phase: 0 - RaidResult (result={:?}, cleared={})",
                    raid_result, state.raid_clear
                );
            }
            PKTRemoveObject::OPCODE => {
                if let Some(pkt) = packet.try_parse::<PKTRemoveObject>().unwrap() {
                    let mut removed_startup_player = false;
                    for upo in pkt.unpublished_objects {
                        state
                            .encounter
                            .remove_grab_actor(upo.object_id, packet_timestamp);
                        state
                            .boss_timeline
                            .remove(upo.object_id, packet_timestamp, fight_start);
                        let removed_entity = entity_tracker.remove_object(upo.object_id);
                        let removed_player = removed_entity
                            .as_ref()
                            .filter(|entity| entity.entity_type == EntityType::Player);
                        if let Some(player) = removed_player {
                            // An inspect by name remains usable while the player is on the roster.
                            if state.startup_barrier_active()
                                && entity_tracker
                                    .get_bootstrap_inspect_name_for_character(player.character_id)
                                    .as_deref()
                                    != Some(player.name.as_str())
                            {
                                let keep_stats_required =
                                    state.remove_startup_required_player(player);
                                if crate::live::entity_tracker::is_resolved_player_name(
                                    &player.name,
                                ) {
                                    damage_handler.cancel_inspect_request(&player.name);
                                }
                                entity_tracker.cancel_bootstrap_inspect_for_player(
                                    player,
                                    keep_stats_required,
                                );
                                removed_startup_player = true;
                            }
                        } else {
                            status_tracker
                                .borrow_mut()
                                .remove_local_object(upo.object_id);
                        }
                    }
                    if removed_startup_player {
                        state.try_flush_startup_barrier(&mut entity_tracker);
                    }
                }
            }
            PKTSkillCastNotify::OPCODE => {
                if let Some(pkt) = packet.try_parse::<PKTSkillCastNotify>().unwrap() {
                    let mut entity = entity_tracker.get_source_entity(pkt.source_id);
                    // Mirror both notifications in the cast log, excluding casts attributed to an owner.
                    if entity.id == pkt.source_id && entity.entity_type == EntityType::Boss {
                        state.boss_timeline.cast(
                            &entity,
                            pkt.skill_id,
                            packet_timestamp,
                            fight_start,
                        );
                    }
                    entity_tracker.infer_entity_class_from_skill(&mut entity, pkt.skill_id);
                    if entity.name == state.encounter.local_player && entity.class_id == 202 {
                        debug_print!("used: {}", pkt.skill_id)
                    }
                    let should_buffer_for_startup =
                        state.startup_barrier_active() && entity.entity_type == EntityType::Player;
                    state.on_player_skill(&entity, pkt.source_id, pkt.skill_id, packet_timestamp);
                    let timestamp = Utc::now().timestamp_millis();
                    startup_event_seq += 1;
                    if should_buffer_for_startup {
                        state.queue_pending_skill_event(
                            startup_event_seq,
                            &entity,
                            pkt.skill_id,
                            pkt.skill_level,
                            None,
                            None,
                            timestamp,
                            false,
                        );
                    } else {
                        entity_tracker.record_skill_cast(
                            entity.id,
                            pkt.skill_id,
                            pkt.skill_level,
                            timestamp,
                        );
                        state.on_skill_start(&entity, pkt.skill_id, None, timestamp);
                        state.record_lal_skill_event_debug(&entity, pkt.skill_id, true);
                    }
                }
            }
            PKTSkillCooldownNotify::OPCODE => {
                if let Some(pkt) = packet.try_parse::<PKTSkillCooldownNotify>().unwrap() {
                    state
                        .skill_tracker
                        .on_skill_cooldown(pkt.skill_cooldown_struct, packet_timestamp);
                }
            }
            PKTSkillCooldownListNotify::OPCODE => {
                if let Ok(pkt) = parse_complete_packet::<PKTSkillCooldownListNotify>(&packet.body)
                    && let Some(local) =
                        entity_tracker.entities.get(&entity_tracker.local_entity_id)
                {
                    state.skill_tracker.on_skill_cooldown_list(
                        local,
                        pkt.skill_cooldowns,
                        packet_timestamp,
                    );
                }
            }
            PKTSkillStartNotify::OPCODE => {
                if let Some(pkt) = packet.try_parse::<PKTSkillStartNotify>().unwrap() {
                    incapacitation::on_skill_start(
                        &mut state.encounter,
                        pkt.source_id,
                        packet_timestamp,
                    );
                    if let Some(entity) = entity_tracker.entities.get_mut(&pkt.source_id) {
                        if entity.entity_type == EntityType::Boss {
                            state.boss_timeline.cast(
                                entity,
                                pkt.skill_id,
                                packet_timestamp,
                                fight_start,
                            );
                        }
                        let layer = u32::from(pkt.skill_option_data.layer_index.unwrap_or(0));
                        let stage = pkt.skill_option_data.start_stage_index.unwrap_or(0);
                        let stage_start_time =
                            f32::from_bits(pkt.skill_option_data.stage_start_time.unwrap_or(0))
                                as f64;
                        entity.observe_npc_action(
                            pkt.skill_id,
                            Some(layer),
                            stage,
                            stage_start_time,
                            Utc::now().timestamp_millis(),
                            false,
                        );
                        entity.observe_player_skill_start(
                            pkt.skill_id,
                            layer,
                            stage,
                            stage_start_time,
                            packet_timestamp,
                        );
                    }
                    let mut entity = entity_tracker.get_source_entity(pkt.source_id);
                    entity_tracker.infer_entity_class_from_skill(&mut entity, pkt.skill_id);
                    let should_buffer_for_startup =
                        state.startup_barrier_active() && entity.entity_type == EntityType::Player;
                    state.on_player_skill(&entity, pkt.source_id, pkt.skill_id, packet_timestamp);
                    let tripod_index =
                        pkt.skill_option_data
                            .tripod_index
                            .as_ref()
                            .map(|tripod_index| TripodIndex {
                                first: tripod_index.first,
                                second: tripod_index.second,
                                third: tripod_index.third,
                            });
                    let timestamp = Utc::now().timestamp_millis();
                    let skill_option_snapshot = Some(
                        crate::live::entity_tracker::SkillOptionSnapshot::from_skill_option_data(
                            &pkt.skill_option_data,
                        ),
                    );
                    startup_event_seq += 1;
                    if should_buffer_for_startup {
                        entity_tracker.record_next_skill_start(entity.id, pkt.skill_id, timestamp);
                        state.queue_pending_skill_event(
                            startup_event_seq,
                            &entity,
                            pkt.skill_id,
                            pkt.skill_level,
                            tripod_index,
                            skill_option_snapshot,
                            timestamp,
                            true,
                        );
                    } else {
                        entity_tracker.record_skill_start(
                            entity.id,
                            pkt.skill_id,
                            pkt.skill_level,
                            &pkt.skill_option_data,
                            timestamp,
                        );
                        let (skill_id, summon_source) =
                            state.on_skill_start(&entity, pkt.skill_id, tripod_index, timestamp);
                        state.record_lal_skill_event_debug(&entity, pkt.skill_id, false);

                        if (entity.entity_type == EntityType::Player
                            || entity.entity_type == EntityType::Unknown)
                            && entity.class_id > 0
                            && skill_id > 0
                        {
                            state.skill_tracker.new_cast(
                                entity.id,
                                skill_id,
                                summon_source,
                                timestamp,
                            );
                        }
                    }
                }
            }
            PKTSkillStageNotify::OPCODE => {
                if let Some(pkt) = packet.try_parse::<PKTSkillStageNotify>().unwrap()
                    && let Some(entity) = entity_tracker.entities.get_mut(&pkt.source_id)
                {
                    entity.observe_npc_action(
                        pkt.skill_id,
                        None,
                        pkt.stage,
                        0.0,
                        Utc::now().timestamp_millis(),
                        true,
                    );
                    entity.observe_player_skill_stage(pkt.skill_id, pkt.stage, packet_timestamp);
                }
            }
            PKTStatChangeOriginNotify::OPCODE => {
                if let Some(pkt) = packet.try_parse::<PKTStatChangeOriginNotify>().unwrap()
                    && let Some(entity) = entity_tracker.entities.get_mut(&pkt.object_id)
                {
                    on_stat_change(
                        &mut state,
                        entity,
                        &pkt.stat_pairs_results,
                        packet_timestamp,
                    );
                }
            }
            PKTStatChangeNotify::OPCODE => {
                if let Some(pkt) = packet.try_parse::<PKTStatChangeNotify>().unwrap()
                    && let Some(entity) = entity_tracker.entities.get_mut(&pkt.object_id)
                {
                    on_stat_change(&mut state, entity, &pkt.stat_pairs, packet_timestamp);
                }
            }
            PKTSkillDamageAbnormalMoveNotify::OPCODE => {
                let ignore_damage = Instant::now() - raid_end_cd < Duration::from_secs(10);
                if ignore_damage {
                    debug_print!("ignoring damage - SkillDamageAbnormalMoveNotify");
                }
                if let Ok(pkt) =
                    parse_complete_packet::<PKTSkillDamageAbnormalMoveNotify>(&packet.body)
                {
                    if !pkt.skill_damage_abnormal_move_events.is_empty()
                        && let Some(entity) = entity_tracker.entities.get_mut(&pkt.source_id)
                    {
                        entity.observe_player_skill_direct_damage(pkt.skill_id);
                    }
                    let now = Utc::now().timestamp_millis();
                    let owner = if ignore_damage {
                        None
                    } else {
                        let mut owner = entity_tracker.get_source_entity(pkt.source_id);
                        entity_tracker.infer_entity_class_from_skill(&mut owner, pkt.skill_id);
                        Some(owner)
                    };
                    let target_count = pkt.skill_damage_abnormal_move_events.len() as i32;
                    for mut event in pkt.skill_damage_abnormal_move_events.into_iter() {
                        let decrypted = incapacitation::process_abnormal_damage(
                            &mut state.encounter,
                            &entity_tracker.entities,
                            &mut event,
                            now,
                            &damage_handler,
                        );
                        let Some(owner) = owner.as_ref() else {
                            continue;
                        };
                        startup_event_seq += 1;
                        if !decrypted {
                            state.damage_is_valid = false;
                            state.boss_timeline.invalid();
                            continue;
                        }
                        let target_entity =
                            entity_tracker.get_or_create_entity(event.skill_damage_event.target_id);
                        let source_entity = entity_tracker.get_or_create_entity(pkt.source_id);

                        let (se_on_source, se_on_target) = status_tracker
                            .borrow_mut()
                            .get_status_effects(owner, &target_entity);

                        let damage_data = DamageData::from_event(
                            pkt.skill_id,
                            pkt.skill_effect_id,
                            &event.skill_damage_event,
                        );

                        {
                            let mut status_tracker = status_tracker.borrow_mut();
                            state.on_damage(
                                startup_event_seq,
                                owner,
                                &source_entity,
                                &target_entity,
                                damage_data,
                                se_on_source,
                                se_on_target,
                                target_count,
                                &mut entity_tracker,
                                &mut status_tracker,
                                connection_ids_by_port.contains_key(&6020),
                                now,
                            );
                        }
                        if state.startup_barrier_active() {
                            queue_missing_party_inspects(
                                &ipc.0,
                                &connection_ids_by_port,
                                &mut damage_handler,
                                &mut entity_tracker,
                                true,
                            );
                        }
                    }
                }
            }
            PKTSkillDamageNotify::OPCODE => {
                // use this to make sure damage packets are not tracked after a raid just wiped
                if Instant::now() - raid_end_cd < Duration::from_secs(10) {
                    debug_print!("ignoring damage - SkillDamageNotify");
                    continue;
                }
                if let Some(pkt) = packet.try_parse::<PKTSkillDamageNotify>().unwrap() {
                    if !pkt.skill_damage_events.is_empty()
                        && let Some(entity) = entity_tracker.entities.get_mut(&pkt.source_id)
                    {
                        entity.observe_player_skill_direct_damage(pkt.skill_id);
                    }
                    let now = Utc::now().timestamp_millis();
                    let mut owner = entity_tracker.get_source_entity(pkt.source_id);
                    entity_tracker.infer_entity_class_from_skill(&mut owner, pkt.skill_id);
                    let target_count = pkt.skill_damage_events.len() as i32;
                    for mut event in pkt.skill_damage_events.into_iter() {
                        startup_event_seq += 1;
                        if !damage_handler.decrypt_damage_event(&mut event) {
                            state.damage_is_valid = false;
                            state.boss_timeline.invalid();
                            continue;
                        }
                        let target_entity = entity_tracker.get_or_create_entity(event.target_id);
                        // source_entity is to determine battle item
                        let source_entity = entity_tracker.get_or_create_entity(pkt.source_id);
                        let (se_on_source, se_on_target) = status_tracker
                            .borrow_mut()
                            .get_status_effects(&owner, &target_entity);
                        let damage_data = DamageData::from_event(
                            pkt.skill_id,
                            pkt.skill_effect_id.unwrap_or_default(),
                            &event,
                        );
                        {
                            let mut status_tracker = status_tracker.borrow_mut();
                            state.on_damage(
                                startup_event_seq,
                                &owner,
                                &source_entity,
                                &target_entity,
                                damage_data,
                                se_on_source,
                                se_on_target,
                                target_count,
                                &mut entity_tracker,
                                &mut status_tracker,
                                connection_ids_by_port.contains_key(&6020),
                                now,
                            );
                        }
                        if state.startup_barrier_active() {
                            queue_missing_party_inspects(
                                &ipc.0,
                                &connection_ids_by_port,
                                &mut damage_handler,
                                &mut entity_tracker,
                                true,
                            );
                        }
                    }
                }
            }
            PKTCombatAnalyzerNotify::OPCODE => {
                if let Some(pkt) = packet.try_parse::<PKTCombatAnalyzerNotify>().unwrap() {
                    state.on_support_combat_analyzer_data(pkt.entries, &entity_tracker);
                }
            }
            PKTTroopInfo::OPCODE => {
                if let Some(pkt) = rdps_party_trace.troop_info(
                    packet_timestamp,
                    state.encounter.fight_start,
                    &packet.body,
                ) {
                    party_tracker.borrow_mut().set_troop_groups(pkt);
                    state.try_flush_startup_barrier(&mut entity_tracker);
                }
            }
            PKTPartyInfo::OPCODE => {
                if let Some(pkt) = packet.try_parse::<PKTPartyInfo>().unwrap() {
                    let member_ids = pkt
                        .party_member_datas
                        .iter()
                        .map(|m| m.character_id)
                        .collect::<Vec<_>>();
                    entity_tracker.party_info(pkt, &local_info);
                    let local_player_id = entity_tracker.local_entity_id;
                    if let Some(entity) = entity_tracker.entities.get(&local_player_id) {
                        state.update_local_player(entity, &entity_tracker);
                    }
                    if !banned {
                        for character_id in member_ids {
                            if ban_list.is_banned(character_id) {
                                banned = true;
                                state.disabled = true;
                                break;
                            }
                        }
                    }

                    queue_missing_party_inspects(
                        &ipc.0,
                        &connection_ids_by_port,
                        &mut damage_handler,
                        &mut entity_tracker,
                        state.startup_barrier_active(),
                    );
                    state.try_flush_startup_barrier(&mut entity_tracker);
                }
            }
            PKTPartyLeaveResult::OPCODE => {
                if let Some(pkt) = packet.try_parse::<PKTPartyLeaveResult>().unwrap() {
                    party_tracker
                        .borrow_mut()
                        .remove(pkt.party_instance_id, pkt.name);

                    state.try_flush_startup_barrier(&mut entity_tracker);
                }
            }
            PKTPartyStatusEffectAddNotify::OPCODE => {
                if let Some(pkt) = packet.try_parse::<PKTPartyStatusEffectAddNotify>().unwrap() {
                    // info!("{:?}", pkt);
                    let shields =
                        entity_tracker.party_status_effect_add(pkt, &state.encounter.entities);
                    for status_effect in shields {
                        let source = entity_tracker.get_source_entity(status_effect.source_id);
                        let target_id =
                            if status_effect.target_type == StatusEffectTargetType::Party {
                                id_tracker
                                    .borrow()
                                    .get_entity_id(status_effect.target_id)
                                    .unwrap_or_default()
                            } else {
                                status_effect.target_id
                            };
                        let target = entity_tracker.get_source_entity(target_id);
                        // info!("SHIELD SOURCE: {} > TARGET: {}", source.name, target.name);
                        state.on_boss_shield(&target, status_effect.value);
                        state.on_shield_applied(
                            &source,
                            &target,
                            status_effect.status_effect_id,
                            status_effect.value,
                        );
                    }
                }
            }
            PKTPartyStatusEffectRemoveNotify::OPCODE => {
                if let Some(pkt) = packet
                    .try_parse::<PKTPartyStatusEffectRemoveNotify>()
                    .unwrap()
                {
                    let (is_shield, shields_broken, _effects_removed, _left_workshop) =
                        entity_tracker.party_status_effect_remove(pkt);
                    if is_shield {
                        for status_effect in shields_broken {
                            let change = status_effect.value;
                            on_shield_change(
                                &mut entity_tracker,
                                &id_tracker,
                                &mut state,
                                status_effect,
                                change,
                            );
                        }
                    }
                }
            }
            PKTPartyStatusEffectResultNotify::OPCODE => {
                if let Some(pkt) = packet
                    .try_parse::<PKTPartyStatusEffectResultNotify>()
                    .unwrap()
                {
                    // info!("{:?}", pkt);
                    {
                        let name =
                            entity_tracker.get_resolved_player_name_for_character(pkt.character_id);
                        let mut tracker = party_tracker.borrow_mut();
                        tracker.add(
                            pkt.raid_instance_id,
                            pkt.party_instance_id,
                            pkt.character_id,
                            0,
                            name,
                        );
                    }
                    state.try_flush_startup_barrier(&mut entity_tracker);
                }
            }
            PKTStatusEffectAddNotify::OPCODE => {
                if let Some(pkt) = packet.try_parse::<PKTStatusEffectAddNotify>().unwrap() {
                    let object_id = pkt.object_id;
                    let status_effect = entity_tracker.build_and_register_status_effect(
                        &pkt.status_effect_data,
                        object_id,
                        Utc::now(),
                        Some(&state.encounter.entities),
                        false,
                    );

                    if status_effect.status_effect_type == StatusEffectType::Shield {
                        let source = entity_tracker.get_source_entity(status_effect.source_id);
                        let target_id =
                            if status_effect.target_type == StatusEffectTargetType::Party {
                                id_tracker
                                    .borrow()
                                    .get_entity_id(status_effect.target_id)
                                    .unwrap_or_default()
                            } else {
                                status_effect.target_id
                            };
                        let target = entity_tracker.get_source_entity(target_id);
                        if target.id == object_id && target.entity_type == EntityType::Boss {
                            state.boss_timeline.shield_applied(
                                &target,
                                &status_effect,
                                packet_timestamp,
                                fight_start,
                            );
                        }
                        state.on_boss_shield(&target, status_effect.value);
                        state.on_shield_applied(
                            &source,
                            &target,
                            status_effect.status_effect_id,
                            status_effect.value,
                        );
                    }

                    if status_effect.status_effect_type == StatusEffectType::HardCrowdControl {
                        let target = entity_tracker.get_source_entity(status_effect.target_id);
                        if target.entity_type == EntityType::Player {
                            state.on_cc_applied(&target, &status_effect);
                        }
                    }
                }
            }
            PKTStatusEffectDurationNotify::OPCODE => {
                if let Some(pkt) = packet.try_parse::<PKTStatusEffectDurationNotify>().unwrap()
                    && !entity_tracker.update_status_effect_duration(
                        pkt.object_id,
                        pkt.status_effect_instance_id,
                        pkt.end_tick,
                    )
                {
                    info!(
                        "Status effect duration for untracked instance {} on object id {:X}: end tick {}, b_0 {}.",
                        pkt.status_effect_instance_id, pkt.object_id, pkt.end_tick, pkt.b_0
                    );
                }
            }
            PKTStatusEffectRemoveNotify::OPCODE => {
                if let Some(pkt) = packet.try_parse::<PKTStatusEffectRemoveNotify>().unwrap() {
                    state.boss_timeline.shields_removed(
                        pkt.object_id,
                        &pkt.status_effect_instance_ids,
                        pkt.reason,
                        packet_timestamp,
                        fight_start,
                    );
                    let (is_shield, shields_broken, effects_removed, _left_workshop) =
                        status_tracker.borrow_mut().remove_status_effects(
                            pkt.object_id,
                            pkt.status_effect_instance_ids,
                            pkt.reason,
                            StatusEffectTargetType::Local,
                        );
                    if is_shield {
                        if shields_broken.is_empty() {
                            let target = entity_tracker.get_source_entity(pkt.object_id);
                            state.on_boss_shield(&target, 0);
                        } else {
                            for status_effect in shields_broken {
                                let change = status_effect.value;
                                on_shield_change(
                                    &mut entity_tracker,
                                    &id_tracker,
                                    &mut state,
                                    status_effect,
                                    change,
                                );
                            }
                        }
                    }
                    let now = Utc::now().timestamp_millis();
                    for effect_removed in effects_removed {
                        if effect_removed.status_effect_type == StatusEffectType::HardCrowdControl {
                            let target = entity_tracker.get_source_entity(effect_removed.target_id);
                            if target.entity_type == EntityType::Player {
                                state.on_cc_removed(&target, &effect_removed, now);
                            }
                        }
                    }
                }
            }
            PKTTriggerBossBattleStatus::OPCODE => {
                // need to hard code clown because it spawns before the trigger is sent???
                if state.encounter.current_boss_name.is_empty()
                    || state.encounter.fight_start == 0
                    || state.encounter.current_boss_name == "Saydon"
                {
                    if !banned {
                        for character_id in
                            party_tracker.borrow().get_all_registered_party_characters()
                        {
                            if ban_list.is_banned(character_id) {
                                banned = true;
                                state.disabled = true;
                                break;
                            }
                        }
                    }
                    if state.request_phase_transition(3, &mut entity_tracker) {
                        queue_missing_party_inspects(
                            &ipc.0,
                            &connection_ids_by_port,
                            &mut damage_handler,
                            &mut entity_tracker,
                            true,
                        );
                    } else {
                        state.on_phase_transition(3);
                    }
                    debug_print!("phase: 3 - resetting encounter - TriggerBossBattleStatus");
                }
            }
            PKTTriggerStartNotify::OPCODE => {
                if let Ok(Some(pkt)) = packet.try_parse::<PKTTriggerStartNotify>() {
                    // record this before we save the encounter on clear or wipe
                    state.boss_timeline.trigger(
                        &pkt,
                        entity_tracker.entities.get(&pkt.source_entity_id),
                        packet_timestamp,
                        fight_start,
                    );
                    match pkt.signal {
                        57 | 59 | 61 | 63 | 74 | 76 => {
                            if !party_freeze {
                                state.party_info = update_party(&party_tracker, &entity_tracker);
                            }
                            party_freeze = true;
                            state.raid_clear = true;
                            if state.request_phase_transition(2, &mut entity_tracker) {
                                queue_missing_party_inspects(
                                    &ipc.0,
                                    &connection_ids_by_port,
                                    &mut damage_handler,
                                    &mut entity_tracker,
                                    true,
                                );
                            } else {
                                state.on_phase_transition(2);
                            }
                            raid_end_cd = Instant::now();
                            info!("phase: 2 - clear - TriggerStartNotify");
                        }
                        58 | 60 | 62 | 64 | 75 | 77 => {
                            if !party_freeze {
                                state.party_info = update_party(&party_tracker, &entity_tracker);
                            }
                            party_freeze = true;
                            state.raid_clear = false;
                            if state.request_phase_transition(4, &mut entity_tracker) {
                                queue_missing_party_inspects(
                                    &ipc.0,
                                    &connection_ids_by_port,
                                    &mut damage_handler,
                                    &mut entity_tracker,
                                    true,
                                );
                            } else {
                                state.on_phase_transition(4);
                            }
                            raid_end_cd = Instant::now();
                            info!("phase: 4 - wipe - TriggerStartNotify");
                        }
                        27 | 10 | 11 => {
                            // debug_print!("old udps sync time - {}", pkt.trigger_signal_type);
                        }
                        _ => {}
                    }
                }
            }
            PKTZoneMemberLoadStatusNotify::OPCODE => {
                if let Some(pkt) = packet.try_parse::<PKTZoneMemberLoadStatusNotify>().unwrap() {
                    entity_tracker.observe_loading_zone(pkt.zone_id);
                    if pkt.load_complete != 0 {
                        entity_tracker
                            .observe_loading_participants(pkt.zone_id, pkt.all_characters.clone());
                    }
                    if state.raid_difficulty_id >= pkt.zone_id && !state.raid_difficulty.is_empty()
                    {
                        continue;
                    }
                    debug_print!("raid zone id: {}", &pkt.zone_id);
                    debug_print!("raid zone level: {}", &pkt.zone_level);
                    state.set_lal_debug_zone(pkt.zone_id, Some(pkt.zone_level as u32));
                    if let Some((difficulty, difficulty_id)) =
                        raid_difficulty_from_zone(pkt.zone_id, pkt.zone_level as u32)
                    {
                        state.raid_difficulty = difficulty.to_string();
                        state.raid_difficulty_id = difficulty_id;
                    }
                }
            }
            PKTZoneObjectUnpublishNotify::OPCODE => {
                if let Some(pkt) = packet.try_parse::<PKTZoneObjectUnpublishNotify>().unwrap() {
                    state
                        .boss_timeline
                        .unpublish(pkt.object_id, packet_timestamp, fight_start);
                    state
                        .encounter
                        .remove_grab_actor(pkt.object_id, packet_timestamp);
                    if let Some(entity) = entity_tracker.entities.get_mut(&pkt.object_id) {
                        entity.next_skill.close_fight(false);
                    }
                    status_tracker
                        .borrow_mut()
                        .remove_local_object(pkt.object_id);
                }
            }
            PKTStatusEffectSyncDataNotify::OPCODE => {
                if let Some(pkt) = packet.try_parse::<PKTStatusEffectSyncDataNotify>().unwrap() {
                    let (status_effect, old_value) = entity_tracker.sync_status_effect(
                        pkt.status_effect_instance_id,
                        pkt.character_id,
                        pkt.object_id,
                        pkt.value,
                    );
                    if let Some(status_effect) = status_effect
                        && status_effect.status_effect_type == StatusEffectType::Shield
                    {
                        if let Some(target) = entity_tracker.entities.get(&pkt.object_id)
                            && target.entity_type == EntityType::Boss
                        {
                            state.boss_timeline.shield_balance(
                                target,
                                &status_effect,
                                packet_timestamp,
                                fight_start,
                            );
                        }
                        let change = old_value.saturating_sub(status_effect.value);
                        on_shield_change(
                            &mut entity_tracker,
                            &id_tracker,
                            &mut state,
                            status_effect,
                            change,
                        );
                    }
                }
            }
            PKTTroopMemberUpdateMinNotify::OPCODE => {
                if let Some(pkt) = packet.try_parse::<PKTTroopMemberUpdateMinNotify>().unwrap() {
                    // info!("{:?}", pkt);
                    if let Some(object_id) = id_tracker.borrow().get_entity_id(pkt.character_id) {
                        if let Some(entity) = entity_tracker.get_entity_ref(object_id) {
                            state
                                .encounter
                                .entities
                                .entry(entity.name.clone())
                                .and_modify(|e| {
                                    e.current_hp = pkt.cur_hp;
                                    e.max_hp = pkt.max_hp;
                                });
                        }
                        for se in pkt.status_effect_datas.iter() {
                            let val = get_status_effect_value(&se.value.bytearray_0);
                            let (status_effect, old_value) = entity_tracker.sync_status_effect(
                                se.status_effect_instance_id,
                                pkt.character_id,
                                object_id,
                                val,
                            );
                            if let Some(status_effect) = status_effect
                                && status_effect.status_effect_type == StatusEffectType::Shield
                            {
                                let change = old_value.saturating_sub(status_effect.value);
                                on_shield_change(
                                    &mut entity_tracker,
                                    &id_tracker,
                                    &mut state,
                                    status_effect,
                                    change,
                                );
                            }
                        }
                    }
                }
            }
            PKTNewZone::OPCODE => {
                if packet.try_parse::<PKTNewZone>().unwrap().is_some() {
                    entity_tracker.end_next_skill_fight();
                }
            }
            PKTNewTransit::OPCODE => {
                if let Some(pkt) = packet.try_parse::<PKTNewTransit>().unwrap() {
                    debug_print!("transit zone id: {}", pkt.zone_id);
                    state.set_lal_debug_zone(pkt.zone_id, None);
                    state.damage_is_valid = true;
                    damage_handler.update_zone_instance_id(pkt.zone_instance_id);
                    // Capture the roster before transit cleanup.
                    // update party info
                    if !party_freeze {
                        state.party_info = update_party(&party_tracker, &entity_tracker);
                    }
                    entity_tracker.on_new_transit();
                    if state.on_transit(pkt.zone_id) {
                        party_freeze = false;
                        entity_tracker.retire_fight_inspect_requests();
                    }
                }
            }
            _ => {}
        }
        let fight_start = state.encounter.fight_start;
        let roster_event = match packet.header.opcode {
            _ if fight_start != 0 && rdps_party_trace.fight_start != fight_start => {
                Some("fight_start")
            }
            PKTPartyInfo::OPCODE => Some("PartyInfo"),
            PKTTroopInfo::OPCODE => Some("TroopInfo"),
            PKTPartyLeaveResult::OPCODE => Some("PartyLeaveResult"),
            PKTPartyStatusEffectResultNotify::OPCODE => Some("PartyStatusEffectResultNotify"),
            _ => None,
        };
        if let Some(reason) = roster_event {
            rdps_party_trace.observe(
                packet_timestamp,
                fight_start,
                &party_tracker.borrow(),
                reason,
            );
        }
        entity_tracker.synchronize_next_skill_markers();
        exceed_process_duration(
            packet.header.opcode,
            "packet_handler",
            handler_start.elapsed(),
        );

        state.try_flush_startup_barrier(&mut entity_tracker);
        if state.startup_barrier_active() && !connection_ids_by_port.contains_key(&6020) {
            state.force_release_startup_barrier(&mut entity_tracker, "inspect_unavailable");
        }

        if last_update.elapsed() >= duration || state.resetting || state.boss_dead_update {
            state.try_flush_startup_barrier(&mut entity_tracker);
            let boss_dead = state.boss_dead_update;
            if state.boss_dead_update {
                entity_tracker.end_next_skill_fight();
                state.boss_dead_update = false;
            }

            if banned {
                if !ban_toast_sent {
                    app.emit("banned-event", "")?;
                    ban_toast_sent = true;
                }
                last_update = Instant::now();
                // skip encounter update while a banned player is present
                if state.resetting {
                    if state.soft_reset(true) {
                        entity_tracker.retire_fight_inspect_requests();
                    }
                    state.resetting = false;
                    state.saved = false;
                    party_freeze = false;
                }
                continue;
            }

            let damage_valid = state.damage_is_valid;
            let app_handle = app.clone();

            let party_info: Option<Vec<Vec<String>>> =
                if last_party_update.elapsed() >= party_duration && !party_freeze {
                    last_party_update = Instant::now();

                    Some(update_party(&party_tracker, &entity_tracker))
                } else {
                    None
                };

            let snapshot_party_info;
            let current_party_info: &[Vec<String>] = if party_freeze {
                &state.party_info
            } else if let Some(ref updated) = party_info {
                updated
            } else {
                snapshot_party_info = update_party(&party_tracker, &entity_tracker);
                &snapshot_party_info
            };

            let live_update = state.live_snapshot(boss_dead, current_party_info);

            tokio::task::spawn(async move {
                if !live_update.entities.is_empty() {
                    if !damage_valid {
                        app_handle
                            .emit("invalid-damage", "")
                            .expect("failed to emit invalid-damage");
                    } else {
                        crate::ui::encounter_updates::send_encounter_update(
                            &app_handle,
                            live_update,
                        )
                        .expect("failed to send encounter-update");

                        if party_info.is_some() {
                            app_handle
                                .emit("party-update", party_info)
                                .expect("failed to emit party-update");
                        }
                    }
                }
            });

            last_update = Instant::now();
        }

        if state.resetting {
            if state.soft_reset(true) {
                entity_tracker.retire_fight_inspect_requests();
            }
            state.resetting = false;
            state.saved = false;
            party_freeze = false;
        }

        if let Some(ref region) = state.region {
            heartbeat_api.heartbeat(region);
        }

        if start.elapsed() >= LIVE_DURATION_EXCEED {
            log::error!(
                "took too long to process packet {:?}: {:?}",
                packet.header.opcode,
                start.elapsed()
            );
        }
    }

    Ok(())
}

fn update_party(
    party_tracker: &Rc<RefCell<PartyTracker>>,
    entity_tracker: &EntityTracker,
) -> Vec<Vec<String>> {
    let tracker = party_tracker.borrow();
    let mut parties = std::collections::BTreeMap::new();
    for (character, membership) in tracker.memberships() {
        let name = entity_tracker
            .get_resolved_player_name_for_character(character)
            .or_else(|| tracker.get_name_for_character(character));
        if let Some(name) = name.filter(|name| !name.is_empty()) {
            parties
                .entry(membership)
                .or_insert_with(Vec::new)
                .push(name);
        }
    }
    parties
        .into_values()
        .map(|mut names| {
            names.sort();
            names.dedup();
            names
        })
        .collect()
}

enum DeathEvent<'a> {
    Died(&'a mut Entity),
    Recovered(&'a Entity),
}

fn death_event<'a>(
    opcode: u16,
    body: &[u8],
    entities: &'a mut HashMap<u64, Entity>,
) -> Option<DeathEvent<'a>> {
    const PC_LIFE_STATE_NONE: u8 = 0;
    const PC_LIFE_STATE_COMA: u8 = 1;

    match opcode {
        PKTDeathNotify::OPCODE => {
            let packet = PKTDeathNotify::from_bytes(body).ok()?;
            entities.get_mut(&packet.target_id).map(DeathEvent::Died)
        }
        PKTPCDeathNotify::OPCODE => {
            let packet = PKTPCDeathNotify::from_bytes(body).ok()?;
            let player = entities
                .get_mut(&packet.target_id)
                .filter(|entity| entity.entity_type == EntityType::Player)?;
            match packet.life_state {
                PC_LIFE_STATE_COMA => Some(DeathEvent::Died(player)),
                PC_LIFE_STATE_NONE => Some(DeathEvent::Recovered(player)),
                _ => None,
            }
        }
        _ => None,
    }
}

fn on_stat_change(state: &mut EncounterState, entity: &mut Entity, stats: &[StatPair], now: i64) {
    // Notifications are partial. Missing HP must not be interpreted as zero.
    let mut hp = None;
    let mut max_hp = None;
    for stat in stats {
        entity.observe_stat(stat.stat_type, stat.value);
        if stat.stat_type == StatType::HP as u8 {
            hp = Some(stat.value);
        } else if stat.stat_type == StatType::MAX_HP as u8 {
            max_hp = Some(stat.value);
        }
    }
    if entity.entity_type == EntityType::Player && hp.is_some() {
        state.on_revive(entity, now, hp);
    }
    state
        .boss_timeline
        .stat_change(entity, hp, max_hp, now, state.encounter.fight_start);
}

fn on_npc_spawn(
    state: &mut EncounterState,
    status_tracker: &RefCell<StatusTracker>,
    entity: Entity,
    hp: i64,
    max_hp: i64,
    now: i64,
) {
    let start = state.encounter.fight_start;
    state.boss_timeline.spawn(&entity, hp, max_hp, now, start);
    if entity.entity_type == EntityType::Boss {
        for effect in status_tracker.borrow().local_shields(entity.id) {
            state
                .boss_timeline
                .shield_balance(&entity, effect, now, start);
        }
    }
    state.on_new_npc(entity, hp, max_hp);
}

fn on_shield_change(
    entity_tracker: &mut EntityTracker,
    id_tracker: &Rc<RefCell<IdTracker>>,
    state: &mut EncounterState,
    status_effect: StatusEffectDetails,
    change: u64,
) {
    if change == 0 {
        return;
    }
    let source = entity_tracker.get_source_entity(status_effect.source_id);
    let target_id = if status_effect.target_type == StatusEffectTargetType::Party {
        id_tracker
            .borrow()
            .get_entity_id(status_effect.target_id)
            .unwrap_or_default()
    } else {
        status_effect.target_id
    };
    let target = entity_tracker.get_source_entity(target_id);
    state.on_boss_shield(&target, status_effect.value);
    state.on_shield_used(&source, &target, status_effect.status_effect_id, change);
}

fn queue_missing_party_inspects(
    sender: &tokio::sync::mpsc::UnboundedSender<IPCClientToServerMessage>,
    connection_ids_by_port: &HashMap<u16, ConnectionId>,
    damage_handler: &mut meter_decryption::DamageEncryptionHandler,
    entity_tracker: &mut EntityTracker,
    bootstrap_active: bool,
) {
    let Some(connection_id) = connection_ids_by_port.get(&6020).copied() else {
        return;
    };

    let now = Utc::now().timestamp_millis();
    if bootstrap_active {
        for name in entity_tracker.take_timed_out_bootstrap_inspects(now) {
            damage_handler.cancel_inspect_request(&name);
            warn!("bootstrap inspect timed out: name={name}");
        }
    }

    let mut names = entity_tracker.collect_missing_party_inspects(bootstrap_active);
    if bootstrap_active {
        names.extend(entity_tracker.collect_missing_visible_player_fallback_inspects());
        if !entity_tracker.can_send_bootstrap_inspect(now) {
            for name in names {
                entity_tracker.clear_inspect_request(&name);
            }
            return;
        }
        if names.len() > 1 {
            for name in names.iter().skip(1) {
                entity_tracker.clear_inspect_request(name);
            }
            names.truncate(1);
        }
    }

    for name in names {
        if DEBUG_TRACE_INSPECT_PACKETS {
            info!(
                "inspect request queued: name={name}, bootstrap={bootstrap_active}, connection_id={connection_id:?}"
            );
        }
        if sender
            .send(damage_handler.request_inspect(connection_id, name.clone()))
            .is_ok()
        {
            let sent_at = Utc::now();
            // Reply consumption reads this registration, so it precedes even a fast reply.
            entity_tracker.begin_inspect_request(&name, sent_at);
            if bootstrap_active {
                entity_tracker.note_bootstrap_inspect_sent(&name, sent_at.timestamp_millis());
            }
            continue;
        }

        if DEBUG_TRACE_INSPECT_PACKETS {
            warn!(
                "inspect request send failed: name={name}, bootstrap={bootstrap_active}, connection_id={connection_id:?}"
            );
        }
        damage_handler.cancel_inspect_request(&name);
        entity_tracker.clear_inspect_request(&name);
    }
}

fn raid_difficulty_from_zone(zone_id: u32, zone_level: u32) -> Option<(&'static str, u32)> {
    if matches!(zone_id, 37561 | 37562) {
        // horizon cathedral
        return match zone_level {
            0 => Some(("Level 1", 9)),
            1 => Some(("Level 2", 10)),
            2 => Some(("Level 3", 11)),
            _ => None,
        };
    }

    match zone_level {
        0 => Some(("Normal", 0)),
        1 => Some(("Hard", 1)),
        2 => Some(("Nightmare", 2)),
        3 => Some(("Challenge", 3)),
        4 => match zone_id {
            37551 | 37571 | 37572 => Some(("Matching", 4)),
            _ => Some(("Solo", 4)),
        },
        5 => Some(("Extreme", 5)),
        _ => None,
    }
}

fn get_and_set_region(app: &AppHandle, state: &mut EncounterState, ban_list: &mut BanList) {
    let ctx = app.state::<AppContext>();
    if let Ok(region) = ctx.region.read() {
        state.region = region.clone();
        state.encounter.region = region.clone();
        ban_list.set_region(region.clone());
    }
}

fn exceed_process_duration(opcode: impl std::fmt::Debug, step: &str, elapsed: Duration) {
    if elapsed >= LIVE_DURATION_EXCEED {
        warn!(
            "took too long to process packet step {} for opcode {:?}: {:?}",
            step, opcode, elapsed
        );
    }
}

pub(crate) fn write_debug_json_dump<T: Serialize>(category: &str, label: &str, value: &T) {
    static DEBUG_DUMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(|parent| parent.to_path_buf()))
        .unwrap_or_else(|| ".".into());
    let output_dir = exe_dir.join("debug-dumps").join(category);
    if let Err(error) = std::fs::create_dir_all(&output_dir) {
        warn!(
            "failed to create debug dump directory {}: {error}",
            output_dir.display()
        );
        return;
    }

    let timestamp = Utc::now().format("%Y-%m-%d-%H-%M-%S%.3f");
    let sanitized_label = label
        .chars()
        .map(|ch| match ch {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '-' | '_' => ch,
            _ => '_',
        })
        .collect::<String>()
        .trim_matches('_')
        .to_string();
    let fallback_label = if sanitized_label.is_empty() {
        "dump".to_string()
    } else {
        sanitized_label
    };
    let sequence = DEBUG_DUMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let path = output_dir.join(format!("{timestamp}-{sequence:08}-{fallback_label}.json"));
    match serde_json::to_vec_pretty(value) {
        Ok(bytes) => {
            if let Err(error) = std::fs::write(&path, bytes) {
                warn!("failed to write debug dump {}: {error}", path.display());
            }
        }
        Err(error) => warn!("failed to serialize debug dump {}: {error}", path.display()),
    }
}

#[test]
fn death_notifications_distinguish_player_recovery_from_death() {
    let mut entities = HashMap::new();
    for (id, entity_type) in [(1, EntityType::Player), (2, EntityType::Boss)] {
        entities.insert(
            id,
            Entity {
                id,
                entity_type,
                ..Default::default()
            },
        );
        let body = PKTDeathNotify {
            target_id: id,
            effect_id: 430_003_703,
            ..Default::default()
        }
        .to_bytes()
        .unwrap();
        assert!(matches!(
            death_event(PKTDeathNotify::OPCODE, &body, &mut entities),
            Some(DeathEvent::Died(entity)) if entity.id == id
        ));
    }

    let pc_body = |target_id, life_state| {
        PKTPCDeathNotify {
            target_id,
            life_state,
            has_death_type: u8::from(life_state == 0),
            death_type: (life_state == 0).then_some(65),
            ..Default::default()
        }
        .to_bytes()
        .unwrap()
    };
    let opcode = PKTPCDeathNotify::OPCODE;
    assert!(matches!(
        death_event(opcode, &pc_body(1, 1), &mut entities),
        Some(DeathEvent::Died(entity)) if entity.id == 1
    ));
    assert!(matches!(
        death_event(opcode, &pc_body(1, 0), &mut entities),
        Some(DeathEvent::Recovered(entity)) if entity.id == 1
    ));
    assert!(death_event(opcode, &pc_body(2, 1), &mut entities).is_none());
    assert!(death_event(opcode, &pc_body(1, 255), &mut entities).is_none());
}
