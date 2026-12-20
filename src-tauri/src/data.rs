use anyhow::{Context, Result, anyhow};
use hashbrown::{HashMap, HashSet};
use ipnet::Ipv4Net;
use serde::de::DeserializeOwned;
use std::net::Ipv4Addr;
use std::str::FromStr;
use std::{fs, ops::Deref, path::Path, sync::OnceLock};

use crate::models::*;

pub static COMBAT_EFFECT_DATA: OnceLockWrapper<HashMap<i32, CombatEffectData>> =
    OnceLockWrapper::new();
pub static ENGRAVING_DATA: OnceLockWrapper<HashMap<u32, EngravingData>> = OnceLockWrapper::new();
pub static SKILL_BUFF_DATA: OnceLockWrapper<HashMap<u32, SkillBuffData>> = OnceLockWrapper::new();
pub static SKILL_DATA: OnceLockWrapper<HashMap<u32, SkillData>> = OnceLockWrapper::new();
pub static SKILL_EFFECT_DATA: OnceLockWrapper<HashMap<u32, SkillEffectData>> =
    OnceLockWrapper::new();
pub static SUPPORT_AP_GROUP: OnceLockWrapper<HashSet<u32>> = OnceLockWrapper::new();
pub static SUPPORT_IDENTITY_GROUP: OnceLockWrapper<HashSet<u32>> = OnceLockWrapper::new();
pub static RDPS_ADDITIONAL_IDENTITY_GROUP: OnceLockWrapper<HashSet<u32>> = OnceLockWrapper::new();
pub static STAT_TYPE_MAP: OnceLockWrapper<HashMap<String, u32>> = OnceLockWrapper::new();
pub static STAT_TYPE_NAME_MAP: OnceLockWrapper<HashMap<u32, String>> = OnceLockWrapper::new();
pub static IDENTITY_CATEGORY_NAME_MAP: OnceLockWrapper<HashMap<u32, String>> =
    OnceLockWrapper::new();
pub static ESTHER_DATA: OnceLockWrapper<Vec<Esther>> = OnceLockWrapper::new();
pub static NPC_DATA: OnceLockWrapper<HashMap<u32, Npc>> = OnceLockWrapper::new();
#[cfg(feature = "meter-core")]
pub static NPC_WINDOW_DATA: OnceLockWrapper<crate::live::npc_windows::NpcWindowData> =
    OnceLockWrapper::new();
#[cfg(feature = "meter-core")]
pub static SKILL_WINDOW_DATA: OnceLockWrapper<crate::live::skill_windows::SkillWindowData> =
    OnceLockWrapper::new();
pub static GEM_SKILL_MAP: OnceLockWrapper<HashMap<u32, Vec<u32>>> = OnceLockWrapper::new();
pub static RAID_MAP: OnceLockWrapper<HashMap<String, String>> = OnceLockWrapper::new();
pub static IP_RANGES: OnceLockWrapper<Vec<IpRangeEntry>> = OnceLockWrapper::new();
pub static SUPPORT_MARKING_GROUP: OnceLockWrapper<HashSet<u32>> = OnceLockWrapper::new();
pub static EXTERNAL_ABILITY_DATA: OnceLockWrapper<HashMap<u32, ExternalAbilityData>> =
    OnceLockWrapper::new();
pub static EXTERNAL_ITEM_DATA: OnceLockWrapper<HashMap<u32, ExternalItemData>> =
    OnceLockWrapper::new();
pub static EXTERNAL_ITEM_LEVEL_OPTION_DATA: OnceLockWrapper<
    HashMap<u32, ExternalItemLevelOptionData>,
> = OnceLockWrapper::new();
pub static EXTERNAL_ITEM_AMPLIFICATION_BASE_DATA: OnceLockWrapper<
    HashMap<u32, ExternalItemAmplificationBaseData>,
> = OnceLockWrapper::new();
pub static EXTERNAL_ITEM_GRADE_STATIC_OPTION_DATA: OnceLockWrapper<
    HashMap<u32, ExternalItemGradeStaticOptionData>,
> = OnceLockWrapper::new();
pub static EXTERNAL_ARK_PASSIVE_DATA: OnceLockWrapper<HashMap<u32, ExternalArkPassiveData>> =
    OnceLockWrapper::new();
pub static EXTERNAL_ARK_PASSIVE_KARMA_DATA: OnceLockWrapper<
    HashMap<u32, ExternalArkPassiveKarmaData>,
> = OnceLockWrapper::new();
pub static EXTERNAL_CARD_BOOK_DATA: OnceLockWrapper<HashMap<u32, ExternalCardBookData>> =
    OnceLockWrapper::new();
pub static EXTERNAL_ARK_GRID_DATA: OnceLockWrapper<ExternalArkGridData> = OnceLockWrapper::new();
pub static EXTERNAL_ARK_GRID_CORE_CHOICES: OnceLockWrapper<
    HashMap<u32, ExternalArkGridCoreChoice>,
> = OnceLockWrapper::new();
pub static EXTERNAL_ARK_GRID_GEM_LEVELS_BY_OPTION_ID: OnceLockWrapper<
    HashMap<u32, Vec<ExternalArkGridGemLevel>>,
> = OnceLockWrapper::new();
pub static EXTERNAL_ADDON_SKILL_FEATURE_DATA: OnceLockWrapper<
    HashMap<u32, ExternalAddonSkillFeature>,
> = OnceLockWrapper::new();
pub static EXTERNAL_ITEM_CLASS_OPTION_DATA: OnceLockWrapper<
    HashMap<u32, ExternalItemClassOptionData>,
> = OnceLockWrapper::new();
pub static EXTERNAL_SKILL_FEATURE_DATA: OnceLockWrapper<HashMap<u32, ExternalSkillFeatureData>> =
    OnceLockWrapper::new();

pub struct OnceLockWrapper<T>(OnceLock<T>);

impl<T> OnceLockWrapper<T> {
    pub const fn new() -> Self {
        Self(OnceLock::new())
    }

    pub fn set(&self, value: T) -> Result<()> {
        self.0
            .set(value)
            .map_err(|_| anyhow!("OnceLockWrapper already initialized"))
    }

    /// The value when initialized; `Deref` panics instead.
    pub fn try_get(&self) -> Option<&T> {
        self.0.get()
    }
}

impl<T> Deref for OnceLockWrapper<T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        self.0.get().expect("OnceLockWrapper not initialized")
    }
}

pub struct AssetPreloader;

fn load<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let s = fs::read_to_string(path).with_context(|| anyhow!("Missing file at: {path:?}"))?;
    serde_json::from_str::<T>(&s).with_context(|| anyhow!("Error parsing JSON in {path:?}"))
}

fn load_meter_data<T: DeserializeOwned>(resource_dir: &Path, file_name: &str) -> Result<T> {
    load(&resource_dir.join("meter-data").join(file_name))
}

fn load_extra_meter_data<T: DeserializeOwned>(
    resource_dir: &Path,
    file_name: &str,
    dump_file_name: &str,
) -> Result<T> {
    let bundled = resource_dir.join("meter-data").join(file_name);
    if bundled.exists() {
        return load(&bundled);
    }

    let dump_path = Path::new(r"I:\Engine\honing\dump\External\Resources").join(dump_file_name);
    if dump_path.exists() {
        return load(&dump_path);
    }

    Err(anyhow!(
        "Missing extra meter-data file {:?}. Checked {:?} and dump fallback {:?}",
        file_name,
        bundled,
        dump_path
    ))
}

fn legacy_stat_alias(name: &str) -> Option<&'static str> {
    match name {
        "Crit" => Some("criticalhit"),
        "Specialization" => Some("specialty"),
        "Domination" => Some("oppression"),
        "Swiftness" => Some("rapidity"),
        "Expertise" => Some("mastery"),
        "CRITICALHIT_X" => Some("criticalhit_x"),
        "SPECIALTY_X" => Some("specialty_x"),
        "OPPRESSION_X" => Some("oppression_x"),
        "RAPIDITY_X" => Some("rapidity_x"),
        "MASTERY_X" => Some("mastery_x"),
        "OutgoingDamage" => Some("outgoing_damage"),
        "OutgoingDamage0" => Some("outgoing_damage0"),
        "OutgoingDamage1" => Some("outgoing_damage1"),
        "OutgoingDamage2" => Some("outgoing_damage2"),
        "SupportGauge" => Some("support_gauge"),
        "SupportGauge0" => Some("support_gauge0"),
        "SupportGauge1" => Some("support_gauge1"),
        "SupportGauge2" => Some("support_gauge2"),
        "AllyDamageEnhancementEffect" => Some("ally_damage_enhancement_effect"),
        "AllyAtkPowerEnhancementEffect" => Some("ally_atk_power_enhancement_effect"),
        "ShieldForPartyMembers" => Some("shield_for_party_members"),
        "RecoveryForPartyMembers" => Some("recovery_for_party_members"),
        "ArkPassivePoint" => Some("ark_passive_point"),
        _ => None,
    }
}

fn build_stat_type_map(mut canonical: HashMap<String, u32>) -> HashMap<String, u32> {
    let existing = canonical
        .iter()
        .map(|(name, value)| (name.clone(), *value))
        .collect::<Vec<_>>();
    for (name, value) in existing {
        canonical.entry(name.to_ascii_lowercase()).or_insert(value);
        if let Some(alias) = legacy_stat_alias(&name) {
            canonical.entry(alias.to_string()).or_insert(value);
        }
    }
    canonical
}

fn build_stat_type_name_map(canonical: &HashMap<String, u32>) -> HashMap<u32, String> {
    let mut names = HashMap::new();
    for (name, id) in canonical {
        let preferred_name = legacy_stat_alias(name)
            .map(str::to_string)
            .unwrap_or_else(|| name.to_ascii_lowercase());
        names.entry(*id).or_insert(preferred_name);
    }
    names
}

pub fn stat_type_name_from_id(stat_id: u32) -> Option<String> {
    STAT_TYPE_NAME_MAP.get(&stat_id).cloned()
}

#[cfg(test)]
pub(crate) fn initialize_test_stat_types(canonical: HashMap<String, u32>) {
    STAT_TYPE_NAME_MAP
        .set(build_stat_type_name_map(&canonical))
        .unwrap();
    STAT_TYPE_MAP.set(build_stat_type_map(canonical)).unwrap();
}

fn build_identity_category_name_map(
    enums: HashMap<String, HashMap<String, String>>,
) -> HashMap<u32, String> {
    let mut names = enums
        .get("identitycategory")
        .map(|identity_categories| {
            identity_categories
                .iter()
                .filter_map(|(id, name)| {
                    id.parse::<u32>()
                        .ok()
                        .map(|id| (id, name.to_ascii_lowercase()))
                })
                .collect::<HashMap<_, _>>()
        })
        .unwrap_or_default();

    // Some bundled enum dumps can lag newer meter data, while Skill.json already references
    // these names and skill features can emit their numeric ids.
    for (id, name) in [
        (64, "alchemist_i"),
        (65, "alchemist_b"),
        (66, "alchemist_f"),
        (67, "holyknight_female_justice"),
        (68, "holyknight_female_radiance"),
        (69, "holyknight_female_guardian"),
        (70, "holyknight_female_identity_z"),
        (71, "holyknight_female_identity_x"),
        (72, "dragon_knight_weapon"),
        (73, "dragon_knight_dragon"),
        (74, "dragon_knight_resonance"),
        (75, "scouter_zero_sync"),
    ] {
        names.entry(id).or_insert_with(|| name.to_string());
    }

    names
}

fn identity_category_name_from_str(category: &str) -> Option<&'static str> {
    category
        .parse::<u32>()
        .ok()
        .and_then(|id| IDENTITY_CATEGORY_NAME_MAP.get(&id).map(String::as_str))
}

pub fn identity_category_matches(category: &str, expected: &str) -> bool {
    if category == expected || category.eq_ignore_ascii_case(expected) {
        return true;
    }

    let category_name = identity_category_name_from_str(category);
    let expected_name = identity_category_name_from_str(expected);

    category_name.is_some_and(|name| name.eq_ignore_ascii_case(expected))
        || expected_name.is_some_and(|name| category.eq_ignore_ascii_case(name))
        || category_name
            .zip(expected_name)
            .is_some_and(|(category_name, expected_name)| {
                category_name.eq_ignore_ascii_case(expected_name)
            })
}

#[derive(serde::Deserialize)]
struct StatOrigins {
    buff_roots: HashMap<u32, Vec<usize>>,
    origins: Vec<StatOrigin>,
}

#[derive(serde::Deserialize)]
#[serde(tag = "t")]
enum StatOrigin {
    #[serde(rename = "s")]
    Skill { i: u32 },
    #[serde(other)]
    Other,
}

fn add_stat_origin_skills(buffs: &mut HashMap<u32, SkillBuffData>, data: StatOrigins) {
    for (buff_id, roots) in data.buff_roots {
        let Some(buff) = buffs.get_mut(&buff_id) else {
            continue;
        };
        for root in roots {
            let Some(StatOrigin::Skill { i: skill_id }) = data.origins.get(root) else {
                continue;
            };
            // Preserve SkillBuff's candidate order and append only additional skill origins.
            let source_skills = buff.source_skills.get_or_insert_with(Vec::new);
            if !source_skills.contains(skill_id) {
                source_skills.push(*skill_id);
            }
        }
    }
}

impl AssetPreloader {
    #[cfg(test)]
    pub(crate) fn initialize_database_test() {
        static INIT: std::sync::Once = std::sync::Once::new();
        INIT.call_once(|| {
            let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
            #[cfg(feature = "meter-core")]
            {
                crate::live::test_data::initialize();
                ENGRAVING_DATA
                    .set(load_meter_data(dir, "Ability.json").unwrap())
                    .unwrap();
                NPC_DATA
                    .set(load_meter_data(dir, "Npc.json").unwrap())
                    .unwrap();
                Self::load_encounter_maps(dir).unwrap();
            }
            #[cfg(not(feature = "meter-core"))]
            Self::new(dir).unwrap();
        });
    }

    fn load_encounter_maps(resource_dir: &Path) -> Result<()> {
        GEM_SKILL_MAP.set({
            let raw: HashMap<String, (String, String, Vec<u32>)> =
                load_meter_data(resource_dir, "GemSkillGroup.json")?;
            raw.into_iter()
                .filter_map(|(key, entry)| key.parse::<u32>().ok().map(|id| (id, entry.2)))
                .collect()
        })?;
        RAID_MAP.set({
            let encounters: HashMap<String, HashMap<String, Vec<String>>> =
                load_meter_data(resource_dir, "encounters.json")?;
            encounters
                .values()
                .flat_map(|raid| raid.iter())
                .flat_map(|(gate, bosses)| {
                    bosses.iter().map(move |boss| (boss.clone(), gate.clone()))
                })
                .collect()
        })
    }

    pub fn new(resource_dir: &Path) -> Result<Self> {
        COMBAT_EFFECT_DATA.set(load_meter_data(resource_dir, "CombatEffect.json")?)?;
        ENGRAVING_DATA.set(load_meter_data(resource_dir, "Ability.json")?)?;
        let mut skill_buffs = load_meter_data(resource_dir, "SkillBuff.json")?;
        let stat_origins = load_meter_data(resource_dir, "StatOrigin.json")?;
        add_stat_origin_skills(&mut skill_buffs, stat_origins);
        SKILL_BUFF_DATA.set(skill_buffs)?;
        SKILL_DATA.set(load_meter_data(resource_dir, "Skill.json")?)?;
        SKILL_EFFECT_DATA.set(load_meter_data(resource_dir, "SkillEffect.json")?)?;
        let stat_type_data: HashMap<String, u32> = load_meter_data(resource_dir, "StatType.json")?;
        STAT_TYPE_NAME_MAP.set(build_stat_type_name_map(&stat_type_data))?;
        STAT_TYPE_MAP.set(build_stat_type_map(stat_type_data))?;
        IDENTITY_CATEGORY_NAME_MAP.set(build_identity_category_name_map(load_meter_data(
            resource_dir,
            "Enums.json",
        )?))?;
        ESTHER_DATA.set(load_meter_data(resource_dir, "Esther.json")?)?;
        NPC_DATA.set(load_meter_data(resource_dir, "Npc.json")?)?;
        #[cfg(feature = "meter-core")]
        {
            let npc_windows: crate::live::npc_windows::NpcWindowData =
                load_meter_data(resource_dir, "NpcWindows.json")?;
            npc_windows.validate()?;
            NPC_WINDOW_DATA.set(npc_windows)?;

            let skill_windows: crate::live::skill_windows::SkillWindowData =
                load_extra_meter_data(resource_dir, "SkillWindows.json", "SkillWindows.json")?;
            skill_windows.validate()?;
            SKILL_WINDOW_DATA.set(skill_windows)?;
        }
        Self::load_encounter_maps(resource_dir)?;
        SUPPORT_AP_GROUP.set(HashSet::from([
            101204, // bard
            101105, // paladin
            314004, // artist
            480030, // valkyrie
        ]))?;
        SUPPORT_MARKING_GROUP.set(HashSet::from([
            210230, // shared support brand unique group
        ]))?;
        SUPPORT_IDENTITY_GROUP.set(HashSet::from([
            211400, // bard serenade of courage
            368000, // paladin holy aura
            310501, // artist moonfall
            480018, // valkyrie release light
        ]))?;
        RDPS_ADDITIONAL_IDENTITY_GROUP.set(HashSet::from([
            214020, // bard major chord
            360102, // paladin holy aura group
            480024, // valkyrie wings of freedom
        ]))?;
        IP_RANGES.set({
            const AWS_RANGES: &str = include_str!(concat!(env!("OUT_DIR"), "/ip-ranges.min.json"));
            let raw: AwsIpRanges =
                serde_json::from_str(AWS_RANGES).context("invalid embedded ip-ranges")?;
            raw.prefixes
                .into_iter()
                .filter_map(|p| {
                    Ipv4Net::from_str(&p.ip_prefix)
                        .ok()
                        .map(|net| IpRangeEntry {
                            net,
                            region: p.region,
                        })
                })
                .collect()
        })?;

        EXTERNAL_ABILITY_DATA.set(load_extra_meter_data(
            resource_dir,
            "Ability.json",
            "Ability_EnumStrings.json",
        )?)?;
        EXTERNAL_ITEM_DATA.set(load_extra_meter_data(
            resource_dir,
            "Item.json",
            "Item_EnumStrings.json",
        )?)?;
        EXTERNAL_ITEM_LEVEL_OPTION_DATA.set(load_extra_meter_data(
            resource_dir,
            "ItemLevelOption.json",
            "ItemLevelOption_EnumStrings.json",
        )?)?;
        EXTERNAL_ITEM_AMPLIFICATION_BASE_DATA.set(load_extra_meter_data(
            resource_dir,
            "ItemAmplificationBase.json",
            "ItemAmplificationBase_EnumStrings.json",
        )?)?;
        EXTERNAL_ITEM_GRADE_STATIC_OPTION_DATA.set(load_extra_meter_data(
            resource_dir,
            "ItemGradeStaticOption.json",
            "ItemGradeStaticOption_EnumStrings.json",
        )?)?;
        EXTERNAL_ARK_PASSIVE_DATA.set(load_extra_meter_data(
            resource_dir,
            "ArkPassive.json",
            "ArkPassive_EnumStrings.json",
        )?)?;
        EXTERNAL_ARK_PASSIVE_KARMA_DATA.set(load_extra_meter_data(
            resource_dir,
            "ArkPassiveKarma.json",
            "ArkPassiveKarma_EnumStrings.json",
        )?)?;
        EXTERNAL_CARD_BOOK_DATA.set(load_extra_meter_data(
            resource_dir,
            "CardBook.json",
            "CardBook_EnumStrings.json",
        )?)?;
        EXTERNAL_ARK_GRID_DATA.set(load_extra_meter_data(
            resource_dir,
            "ArkGrid.json",
            "ArkGrid_EnumStrings.json",
        )?)?;
        EXTERNAL_ARK_GRID_CORE_CHOICES.set(build_ark_grid_core_choices(&EXTERNAL_ARK_GRID_DATA))?;
        EXTERNAL_ADDON_SKILL_FEATURE_DATA.set(load_extra_meter_data(
            resource_dir,
            "AddonSkillFeature.json",
            "AddonSkillFeature_EnumStrings.json",
        )?)?;
        EXTERNAL_ITEM_CLASS_OPTION_DATA.set(load_extra_meter_data(
            resource_dir,
            "ItemClassOption.json",
            "ItemClassOption_EnumStrings.json",
        )?)?;
        EXTERNAL_SKILL_FEATURE_DATA.set(load_extra_meter_data(
            resource_dir,
            "SkillFeature.json",
            "SkillFeature_EnumStrings.json",
        )?)?;
        EXTERNAL_ARK_GRID_GEM_LEVELS_BY_OPTION_ID.set({
            let mut levels_by_option_id: HashMap<u32, Vec<ExternalArkGridGemLevel>> =
                HashMap::new();
            for gem in EXTERNAL_ARK_GRID_DATA.gems.values() {
                for option_group in &gem.option_groups {
                    levels_by_option_id
                        .entry(option_group.option_id)
                        .or_default()
                        .extend(option_group.levels.clone());
                }
            }
            levels_by_option_id
        })?;

        Ok(Self)
    }
}

fn build_ark_grid_core_choices(
    data: &ExternalArkGridData,
) -> HashMap<u32, ExternalArkGridCoreChoice> {
    let mut group_ids_by_family: HashMap<(u8, u8, u32), Vec<u32>> = HashMap::new();
    for core in data.cores.values().filter(|core| core.attr == 0) {
        group_ids_by_family
            .entry((core.attr, core.core_type, core.pc_class))
            .or_default()
            .push(core.group_id);
    }
    for group_ids in group_ids_by_family.values_mut() {
        group_ids.sort_unstable();
        group_ids.dedup();
    }

    data.cores
        .iter()
        .filter_map(|(&core_id, core)| {
            if core.attr != 0 {
                return None;
            }
            let group_ids = group_ids_by_family.get(&(core.attr, core.core_type, core.pc_class))?;
            let position = group_ids
                .iter()
                .position(|&group_id| group_id == core.group_id)?;
            Some((
                core_id,
                ExternalArkGridCoreChoice {
                    core_type: core.core_type,
                    choice: (position % 3 + 1) as u8,
                },
            ))
        })
        .collect()
}

#[derive(Debug, serde::Deserialize)]
struct AwsIpRanges {
    prefixes: Vec<AwsPrefix>,
}

#[derive(Debug, serde::Deserialize)]
struct AwsPrefix {
    ip_prefix: String,
    region: String,
}

pub struct IpRangeEntry {
    pub net: Ipv4Net,
    pub region: String,
}

pub fn get_region_from_ip(ip: Ipv4Addr) -> Option<String> {
    for entry in IP_RANGES.iter() {
        if entry.net.contains(&ip) {
            return match entry.region.as_str() {
                "us-east-1" | "us-west-2" => Some("NA".to_string()),
                "eu-central-1" => Some("EUC".to_string()),
                _ => None,
            };
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stat_origins_extend_skill_candidates_without_replacing_existing_sources() {
        let data = serde_json::from_str(
            r#"{
                "buff_roots": {"1": [0, 1, 1, 2], "2": [2], "3": [1], "4": [1]},
                "origins": [
                    {"t": "s", "i": 100},
                    {"t": "s", "i": 200},
                    {"t": "ap", "i": 300}
                ]
            }"#,
        )
        .unwrap();
        let mut buffs = HashMap::from([
            (
                1,
                SkillBuffData {
                    source_skills: Some(vec![100, 50]),
                    ..Default::default()
                },
            ),
            (2, SkillBuffData::default()),
            (3, SkillBuffData::default()),
        ]);

        add_stat_origin_skills(&mut buffs, data);

        assert_eq!(
            buffs[&1].source_skills.as_deref(),
            Some([100, 50, 200].as_slice())
        );
        assert!(buffs[&2].source_skills.is_none());
        assert_eq!(buffs[&3].source_skills.as_deref(), Some([200].as_slice()));
        assert!(!buffs.contains_key(&4));
    }

    #[test]
    fn stat_origins_supply_phantom_beast_spirit_source() {
        let data =
            load_meter_data(Path::new(env!("CARGO_MANIFEST_DIR")), "StatOrigin.json").unwrap();
        let mut buffs = HashMap::from([(2330601, SkillBuffData::default())]);

        add_stat_origin_skills(&mut buffs, data);

        assert_eq!(
            buffs[&2330601].source_skills.as_deref(),
            Some([33050].as_slice())
        );
    }

    #[test]
    fn ark_grid_choice_indices_repeat_for_each_set_of_three_groups() {
        let mut data = ExternalArkGridData::default();
        for (core_id, group_id) in [
            (10, 100),
            (11, 100),
            (20, 200),
            (30, 300),
            (40, 400),
            (50, 500),
            (60, 600),
        ] {
            data.cores.insert(
                core_id,
                ExternalArkGridCoreData {
                    attr: 0,
                    core_type: 0,
                    group_id,
                    pc_class: 102,
                    ..Default::default()
                },
            );
        }
        data.cores.insert(
            70,
            ExternalArkGridCoreData {
                attr: 1,
                core_type: 0,
                group_id: 700,
                pc_class: 0,
                ..Default::default()
            },
        );

        let choices = build_ark_grid_core_choices(&data);
        assert_eq!(choices[&10].choice, 1);
        assert_eq!(choices[&11].choice, 1);
        assert_eq!(choices[&20].choice, 2);
        assert_eq!(choices[&30].choice, 3);
        assert_eq!(choices[&40].choice, 1);
        assert_eq!(choices[&50].choice, 2);
        assert_eq!(choices[&60].choice, 3);
        assert!(!choices.contains_key(&70));
    }
}
