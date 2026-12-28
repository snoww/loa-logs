use anyhow::Context;
use error::*;
use log::*;
use tauri::ipc::Invoke;
use tauri::{AppHandle, Emitter, Manager, State, command, generate_handler};
use tauri_plugin_updater::UpdaterExt;
use window_vibrancy::{apply_blur, clear_blur};

use crate::app::autostart::{AutoLaunch, AutoLaunchManager};
use crate::constants::*;
use crate::database::models::GetEncounterPreviewArgs;
use crate::database::{Database, Repository};
use crate::models::*;
use crate::settings::{Settings, SettingsManager};
use crate::shell::ShellManager;
use crate::ui::{AppHandleExtensions, ensure_meter_window, layer_shell};

mod error;
mod models;
mod upload;

pub fn generate_handlers() -> Box<dyn Fn(Invoke) -> bool + Send + Sync> {
    Box::new(generate_handler![
        load_encounters_preview,
        load_encounter,
        get_encounter_count,
        get_last_encounter_version,
        open_most_recent_encounter,
        delete_encounter,
        delete_encounters,
        toggle_meter_window,
        show_meter_without_focus,
        meter_show_revision,
        auto_hide_meter,
        set_meter_mode,
        toggle_logs_window,
        open_url,
        save_settings,
        get_settings,
        open_db_path,
        delete_encounters_below_min_duration,
        delete_encounters_before,
        get_db_info,
        disable_blur,
        enable_blur,
        write_log,
        toggle_encounter_favorite,
        delete_all_encounters,
        delete_all_uncleared_encounters,
        enable_aot,
        disable_aot,
        set_clickthrough,
        is_mini_overlay_active,
        #[cfg(target_os = "linux")]
        configure_mini_overlay,
        optimize_database,
        check_start_on_boot,
        set_start_on_boot,
        check_loa_running,
        start_loa_process,
        check_nineveh_running,
        stop_nineveh,
        get_sync_candidates,
        upload::upload_log,
        upload::check_access_token,
        remove_driver,
        unload_driver,
        check_beta_update,
        install_beta_update,
        install_stable_update,
        get_local_characters,
        get_character_statistics,
        get_raid_progression_range,
        get_raid_progression_statistics,
        get_personal_best,
    ])
}

#[command]
pub fn load_encounters_preview(
    repository: State<Repository>,
    page: i32,
    page_size: i32,
    search: String,
    filter: SearchFilter,
) -> Result<EncountersOverview> {
    let args = GetEncounterPreviewArgs {
        page,
        page_size,
        search,
        filter,
    };

    let encounter = repository.get_encounter_preview(args)?;

    Ok(encounter)
}

#[command]
pub async fn get_local_characters(repository: State<'_, Repository>) -> Result<Vec<CharacterInfo>> {
    let repository = repository.inner().clone();
    let characters =
        tauri::async_runtime::spawn_blocking(move || repository.get_local_characters())
            .await
            .context("local character query task failed")??;
    Ok(characters)
}

#[command]
pub async fn get_character_statistics(
    repository: State<'_, Repository>,
    criteria: CharacterStatisticsCriteria,
) -> Result<CharacterStatistics> {
    let repository = repository.inner().clone();
    let statistics =
        tauri::async_runtime::spawn_blocking(move || repository.get_character_statistics(criteria))
            .await
            .context("character statistics query task failed")??;
    Ok(statistics)
}

#[command]
pub async fn get_raid_progression_statistics(
    repository: State<'_, Repository>,
    criteria: RaidProgressionCriteria,
) -> Result<RaidProgressionStatistics> {
    let repository = repository.inner().clone();
    let statistics = tauri::async_runtime::spawn_blocking(move || {
        repository.get_raid_progression_statistics(criteria)
    })
    .await
    .context("raid progression statistics query task failed")??;
    Ok(statistics)
}

#[command]
pub async fn get_raid_progression_range(
    repository: State<'_, Repository>,
    criteria: RaidProgressionRangeCriteria,
) -> Result<RaidProgressionRange> {
    let repository = repository.inner().clone();
    let range = tauri::async_runtime::spawn_blocking(move || {
        repository.get_raid_progression_range(criteria)
    })
    .await
    .context("raid progression range query task failed")??;
    Ok(range)
}

#[command]
pub async fn get_personal_best(
    repository: State<'_, Repository>,
    criteria: PersonalBestCriteria,
) -> Result<Option<PersonalBest>> {
    let repository = repository.inner().clone();
    let pb = tauri::async_runtime::spawn_blocking(move || repository.get_personal_best(criteria))
        .await
        .context("personal best query task failed")??;
    Ok(pb)
}

#[command]
pub async fn load_encounter(repository: State<'_, Repository>, id: String) -> Result<Encounter> {
    let encounter = repository
        .get_encounter(&id)
        .context(format!("could not get encounter by id {}", &id))?;
    Ok(encounter)
}

#[command]
pub fn get_sync_candidates(repository: State<Repository>, force_resync: bool) -> Result<Vec<i32>> {
    let ids = repository
        .get_sync_candidates(force_resync)
        .context("could not get sync candidates")?;

    Ok(ids)
}

#[command]
pub fn get_encounter_count(repository: State<Repository>) -> Result<i32> {
    let count = repository
        .get_encounter_count()
        .context("could not get encounter count")?;

    Ok(count)
}

#[command]
pub fn get_last_encounter_version(repository: State<Repository>) -> Result<Option<String>> {
    let version = repository
        .get_last_encounter_version()
        .context("could not get encounter version")?;

    Ok(version)
}

#[command]
pub fn open_most_recent_encounter(
    app_handle: AppHandle,
    repository: State<Repository>,
) -> Result<()> {
    let id = repository
        .get_last_encounter_id()
        .context("could not get last encounter")?;

    if let Some(logs) = app_handle.get_logs_window() {
        match id {
            Some(id) => {
                logs.emit("show-latest-encounter", id.to_string()).unwrap();
            }
            None => {
                logs.emit("redirect-url", "logs").unwrap();
            }
        }
    }

    Ok(())
}

#[command]
pub fn toggle_encounter_favorite(repository: State<Repository>, id: i32) -> Result<()> {
    repository
        .toggle_encounter_favorite(id)
        .context("could not update encounter")?;

    Ok(())
}

#[command]
pub fn delete_encounter(
    app_handle: AppHandle,
    repository: State<Repository>,
    id: String,
) -> Result<()> {
    repository
        .delete_encounter(id)
        .context("could not delete encounters")?;
    let _ = app_handle.emit("encounters-deleted", ());

    Ok(())
}

#[command]
pub fn delete_encounters(
    app_handle: AppHandle,
    repository: State<Repository>,
    ids: Vec<i32>,
) -> Result<()> {
    repository
        .delete_encounters(ids)
        .context("could not delete encounters")?;
    let _ = app_handle.emit("encounters-deleted", ());

    Ok(())
}

#[command]
pub fn toggle_meter_window(app: AppHandle, settings_manager: State<SettingsManager>) -> Result<()> {
    let settings = settings_manager
        .read()
        .ok()
        .flatten()
        .context("could not read settings")?;

    let label = if settings.general.mini {
        METER_MINI_WINDOW_LABEL
    } else {
        METER_WINDOW_LABEL
    };

    if let Some(meter) = app.get_webview_window(label) {
        if meter.is_visible().unwrap() {
            // workaround for tauri not handling minimized state for windows without decorations
            if meter.is_minimized().unwrap() {
                meter.unminimize().unwrap();
            }
            meter.hide().unwrap();
        } else {
            crate::ui::show_meter_manually(&meter)?;
        }
    }

    Ok(())
}

#[command]
pub fn show_meter_without_focus(
    window: tauri::WebviewWindow,
    updates: State<crate::ui::encounter_updates::EncounterUpdates>,
) -> Result<()> {
    if window.label() != updates.window_label() {
        return Ok(());
    }

    #[cfg(target_os = "windows")]
    crate::ui::show_without_activation(&window)?;
    #[cfg(not(target_os = "windows"))]
    window.show()?;

    Ok(())
}

#[command]
pub fn meter_show_revision() -> u32 {
    crate::ui::manual_show_revision()
}

#[command]
pub fn auto_hide_meter(
    window: tauri::WebviewWindow,
    updates: State<crate::ui::encounter_updates::EncounterUpdates>,
    revision: u32,
) -> Result<()> {
    if window.label() == updates.window_label() && revision == crate::ui::manual_show_revision() {
        window.hide()?;
    }
    Ok(())
}

#[command]
pub async fn set_meter_mode(app_handle: AppHandle, mini: bool) -> Result<()> {
    let window = ensure_meter_window(&app_handle, mini)?;
    app_handle
        .state::<crate::ui::encounter_updates::EncounterUpdates>()
        .set_mini(mini);
    if mini {
        if let Some(meter_window) = app_handle.get_meter_window() {
            meter_window.hide()?;
        }
    } else if let Some(mini_window) = app_handle.get_mini_window() {
        mini_window.hide()?;
    }
    window.show()?;

    Ok(())
}

#[command]
pub fn toggle_logs_window(app_handle: AppHandle) {
    if let Some(logs) = app_handle.get_logs_window() {
        if logs.is_visible().unwrap() {
            logs.hide().unwrap();
        } else {
            logs.emit("redirect-url", "logs").unwrap();
            logs.show().unwrap();
        }
    }
}

#[command]
pub fn open_url(app_handle: AppHandle, url: String) {
    if let Some(logs) = app_handle.get_logs_window() {
        logs.emit("redirect-url", url).unwrap();
    }
}

#[command]
pub fn save_settings(
    settings_manager: State<SettingsManager>,
    encounter_updates: State<crate::ui::encounter_updates::EncounterUpdates>,
    settings: Settings,
) -> Result<()> {
    settings_manager
        .save(&settings)
        .context("could not write to settings file")?;

    encounter_updates.set_mini(settings.general.mini);

    Ok(())
}

#[command]
pub fn get_settings(settings_manager: State<SettingsManager>) -> Result<Option<Settings>> {
    let settings = settings_manager.read().ok().flatten();

    Ok(settings)
}

#[command]
pub fn open_db_path(shell_manager: State<ShellManager>) {
    shell_manager.open_db_path();
}

#[command]
pub fn delete_encounters_below_min_duration(
    app_handle: AppHandle,
    repository: State<Repository>,
    min_duration: i64,
    keep_favorites: bool,
) -> Result<()> {
    repository
        .delete_encounters_below_min_duration(min_duration, keep_favorites)
        .context("could not delete encounters")?;
    let _ = app_handle.emit("encounters-deleted", ());

    Ok(())
}

#[command]
pub fn delete_encounters_before(
    app_handle: AppHandle,
    repository: State<Repository>,
    before: i64,
    keep_favorites: bool,
) -> Result<()> {
    repository
        .delete_encounters_before(before, keep_favorites)
        .context("could not delete encounters")?;
    let _ = app_handle.emit("encounters-deleted", ());

    Ok(())
}

#[command]
pub fn delete_all_uncleared_encounters(
    repository: State<Repository>,
    keep_favorites: bool,
) -> Result<()> {
    repository
        .delete_all_uncleared_encounters(keep_favorites)
        .context("could not delete encounters")?;

    Ok(())
}

#[command]
pub fn delete_all_encounters(
    app_handle: AppHandle,
    repository: State<Repository>,
    keep_favorites: bool,
) -> Result<()> {
    repository
        .delete_all_encounters(keep_favorites)
        .context("could not delete encounters")?;
    let _ = app_handle.emit("encounters-deleted", ());

    Ok(())
}

#[command]
pub fn get_db_info(
    database: State<Database>,
    repository: State<Repository>,
    min_duration: i64,
) -> Result<EncounterDbInfo> {
    let (total_encounters, total_encounters_filtered) = repository
        .get_db_stats(min_duration)
        .context("could not get db stats")?;

    let size = database
        .get_metadata()
        .context("could not get db metadata")?;

    let info = EncounterDbInfo {
        size,
        total_encounters,
        total_encounters_filtered,
    };

    Ok(info)
}

#[command]
pub fn optimize_database(repository: State<Repository>) -> Result<()> {
    repository.optimize()?;
    info!("optimized database");

    Ok(())
}

#[command]
pub fn disable_blur(app_handle: AppHandle) -> Result<()> {
    if let Some(meter_window) = app_handle.get_meter_window() {
        clear_blur(&*meter_window)?;
    }

    Ok(())
}

#[command]
pub fn enable_blur(app_handle: AppHandle) -> Result<()> {
    if let Some(meter_window) = app_handle.get_meter_window() {
        apply_blur(&*meter_window, Some(DEFAULT_BLUR))?;
    }

    Ok(())
}

#[command]
pub fn enable_aot(app_handle: AppHandle) -> Result<()> {
    if let Some(meter_window) = app_handle.get_meter_window() {
        meter_window.set_always_on_top(true)?;
    }

    if let Some(mini_window) = app_handle.get_mini_window() {
        mini_window.set_always_on_top(true)?;
    }

    Ok(())
}

#[command]
pub fn disable_aot(app_handle: AppHandle) -> Result<()> {
    if let Some(meter_window) = app_handle.get_meter_window() {
        meter_window.set_always_on_top(false)?;
    }

    if let Some(mini_window) = app_handle.get_mini_window() {
        mini_window.set_always_on_top(false)?;
    }

    Ok(())
}

#[command]
pub fn set_clickthrough(app_handle: AppHandle, set: bool) -> Result<()> {
    if let Some(meter_window) = app_handle.get_meter_window() {
        meter_window.set_ignore_cursor_events(set)?;
    }

    Ok(())
}

#[command]
pub fn is_mini_overlay_active() -> bool {
    layer_shell::is_active()
}

#[cfg(target_os = "linux")]
#[command]
pub fn configure_mini_overlay(
    window: tauri::WebviewWindow,
    edit: bool,
    geometry: layer_shell::OverlayGeometry,
) -> Result<()> {
    if window.label() == METER_MINI_WINDOW_LABEL && layer_shell::is_active() {
        let mini = window.clone();
        window.run_on_main_thread(move || {
            if let Ok(w) = mini.gtk_window() {
                layer_shell::set_input_region(&w, edit.then_some(geometry));
            }
        })?;
    }

    Ok(())
}

#[command]
pub async fn remove_driver(shell_manager: State<'_, ShellManager>) -> Result<()> {
    shell_manager.remove_driver().await;
    Ok(())
}

#[command]
pub async fn unload_driver(shell_manager: State<'_, ShellManager>) -> Result<()> {
    shell_manager.unload_driver().await;
    Ok(())
}

#[command]
pub fn check_start_on_boot(auto: State<AutoLaunchManager>) -> bool {
    auto.is_enabled().unwrap_or(false)
}

#[command]
pub fn set_start_on_boot(auto: State<AutoLaunchManager>, set: bool) {
    let _ = match set {
        true => auto.enable(),
        false => auto.disable(),
    };
}

#[command]
pub fn check_loa_running(shell_manager: State<ShellManager>) -> bool {
    shell_manager.check_loa_running()
}

#[command]
pub fn start_loa_process(shell_manager: State<ShellManager>) {
    shell_manager.start_loa_process();
}

#[command]
pub fn check_nineveh_running(shell_manager: State<ShellManager>) -> bool {
    shell_manager.check_nineveh_running()
}

#[command]
pub fn stop_nineveh(shell_manager: State<ShellManager>) {
    shell_manager.kill_nineveh_process();
}

#[command]
pub fn write_log(message: String) {
    info!("{}", message);
}

#[derive(serde::Serialize)]
pub struct UpdateManifest {
    version: String,
    body: Option<String>,
}

#[command]
pub async fn check_beta_update(app_handle: AppHandle) -> Result<Option<UpdateManifest>> {
    let beta_url = url::Url::parse(BETA_ENDPOINT).map_err(anyhow::Error::new)?;
    let updater = app_handle
        .updater_builder()
        .endpoints(vec![beta_url])
        .and_then(|b| b.build())
        .map_err(anyhow::Error::new)?;

    match updater.check().await.map_err(anyhow::Error::new)? {
        Some(update) => Ok(Some(UpdateManifest {
            version: update.version.clone(),
            body: update.body.clone(),
        })),
        None => Ok(None),
    }
}

#[command]
pub async fn install_beta_update(app_handle: AppHandle) -> Result<()> {
    let shell_manager = app_handle.state::<ShellManager>();
    let beta_url = url::Url::parse(BETA_ENDPOINT).map_err(anyhow::Error::new)?;
    let updater = app_handle
        .updater_builder()
        .endpoints(vec![beta_url])
        .and_then(|b| b.build())
        .map_err(anyhow::Error::new)?;

    #[cfg(not(debug_assertions))]
    if let Some(update) = updater.check().await.map_err(anyhow::Error::new)? {
        info!("installing beta update: v{}", update.version);
        shell_manager.unload_driver().await;
        shell_manager.remove_driver().await;
        update
            .download_and_install(|_, _| {}, || {})
            .await
            .map_err(anyhow::Error::new)?;
    }

    Ok(())
}

#[command]
pub async fn install_stable_update(app_handle: AppHandle) -> Result<()> {
    let shell_manager = app_handle.state::<ShellManager>();
    let updater = app_handle
        .updater_builder()
        .version_comparator(|_current, _remote| true)
        .build()
        .map_err(anyhow::Error::new)?;

    #[cfg(not(debug_assertions))]
    if let Some(update) = updater.check().await.map_err(anyhow::Error::new)? {
        info!("installing stable update: v{}", update.version);
        shell_manager.unload_driver().await;
        shell_manager.remove_driver().await;
        update
            .download_and_install(|_, _| {}, || {})
            .await
            .map_err(anyhow::Error::new)?;
    }

    Ok(())
}
