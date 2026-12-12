//! Build inert Horizon block-entity payloads. This never rewrites a chunk.
use super::{
    Claim, LIMIT, Result, VERSION, int, io_err, list, output_inside_world, string, timers::Kind,
    uuid,
};
use horizon_core::nbt::{Compound, Limits, NamedTag, Tag, write_named};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

const HORIZON: &str = "0b14f8acfd97fa2c750e42795249dcc981178ca4";
const FORMAT: i32 = 1;
const MAX_CONTAINERS: usize = 2048;
const MAX_OWNERS: usize = 4096;
const MAX_STACKS: usize = 16384;
const MAX_OPEN_HISTORY: usize = 4096;

// Plain simple_dungeon, abandoned_mineshaft, desert_pyramid,
// buried_treasure, shipwreck supply and map, ocean ruin, village weaponsmith and fisher,
// pillager outpost, Nether fortress, stronghold, trial entrance and corridor, and the verified
// Ancient City, End City, ruined portal and bastion subsets plus fixture items.
// The pinned DataFixer fixture checks their destination IDs and unchanged counts.
pub(super) const PORTABLE_STACK_LIMITS: &[(&str, i32)] = &[
    ("minecraft:acacia_planks", 64),
    ("minecraft:amethyst_shard", 64),
    ("minecraft:ancient_debris", 64),
    ("minecraft:bone_block", 64),
    (JAVA_CHAIN, 64),
    ("minecraft:cooked_porkchop", 64),
    ("minecraft:crying_obsidian", 64),
    ("minecraft:crimson_fungus", 64),
    ("minecraft:crimson_nylium", 64),
    ("minecraft:crimson_roots", 64),
    ("minecraft:gilded_blackstone", 64),
    ("minecraft:iron_block", 64),
    ("minecraft:magma_cream", 64),
    ("minecraft:music_disc_pigstep", 1),
    ("minecraft:netherite_scrap", 64),
    ("minecraft:netherite_ingot", 64),
    ("minecraft:netherite_upgrade_smithing_template", 64),
    ("minecraft:piglin_banner_pattern", 1),
    ("minecraft:spectral_arrow", 64),
    ("minecraft:candle", 64),
    ("minecraft:disc_fragment_5", 64),
    ("minecraft:echo_shard", 64),
    ("minecraft:lead", 64),
    ("minecraft:sculk", 64),
    ("minecraft:sculk_catalyst", 64),
    ("minecraft:sculk_sensor", 64),
    ("minecraft:silence_armor_trim_smithing_template", 64),
    ("minecraft:soul_torch", 64),
    ("minecraft:ward_armor_trim_smithing_template", 64),
    ("minecraft:activator_rail", 64),
    ("minecraft:apple", 64),
    ("minecraft:arrow", 64),
    ("minecraft:baked_potato", 64),
    ("minecraft:bamboo", 64),
    ("minecraft:bamboo_hanging_sign", 16),
    ("minecraft:bamboo_planks", 64),
    ("minecraft:barrel", 64),
    ("minecraft:bell", 64),
    ("minecraft:beetroot_seeds", 64),
    ("minecraft:beetroot_soup", 1),
    ("minecraft:beef", 64),
    ("minecraft:black_wool", 64),
    ("minecraft:blue_ice", 64),
    ("minecraft:bone", 64),
    ("minecraft:bone_meal", 64),
    ("minecraft:book", 64),
    ("minecraft:bread", 64),
    ("minecraft:brown_wool", 64),
    ("minecraft:bucket", 16),
    ("minecraft:cake", 1),
    ("minecraft:carrot", 64),
    ("minecraft:chainmail_chestplate", 1),
    ("minecraft:clay_ball", 64),
    ("minecraft:clock", 64),
    ("minecraft:coal", 64),
    ("minecraft:cod", 64),
    ("minecraft:coast_armor_trim_smithing_template", 64),
    ("minecraft:compass", 64),
    ("minecraft:cooked_cod", 64),
    ("minecraft:cooked_salmon", 64),
    (CROSSBOW, 1),
    ("minecraft:dark_oak_log", 64),
    ("minecraft:detector_rail", 64),
    ("minecraft:diamond", 64),
    ("minecraft:diamond_axe", 1),
    ("minecraft:diamond_block", 64),
    ("minecraft:diamond_boots", 1),
    ("minecraft:diamond_chestplate", 1),
    ("minecraft:diamond_helmet", 1),
    ("minecraft:diamond_horse_armor", 1),
    (DIAMOND_HOE, 1),
    (DIAMOND_LEGGINGS, 1),
    ("minecraft:diamond_pickaxe", 1),
    ("minecraft:diamond_shovel", 1),
    ("minecraft:diamond_sword", 1),
    ("minecraft:dune_armor_trim_smithing_template", 64),
    ("minecraft:feather", 64),
    ("minecraft:fire_charge", 64),
    ("minecraft:flint", 64),
    (FISHING_ROD, 1),
    ("minecraft:flint_and_steel", 1),
    ("minecraft:flower_pot", 64),
    ("minecraft:furnace", 64),
    ("minecraft:emerald", 64),
    ("minecraft:emerald_block", 64),
    ("minecraft:enchanted_golden_apple", 64),
    ("minecraft:ender_pearl", 16),
    ("minecraft:experience_bottle", 64),
    ("minecraft:eye_armor_trim_smithing_template", 64),
    ("minecraft:glow_berries", 64),
    ("minecraft:glowstone", 64),
    (GOAT_HORN, 1),
    ("minecraft:gold_ingot", 64),
    ("minecraft:gold_block", 64),
    ("minecraft:glistering_melon_slice", 64),
    ("minecraft:gold_nugget", 64),
    ("minecraft:golden_apple", 64),
    ("minecraft:golden_axe", 1),
    ("minecraft:golden_boots", 1),
    ("minecraft:golden_carrot", 64),
    ("minecraft:golden_chestplate", 1),
    ("minecraft:golden_helmet", 1),
    ("minecraft:golden_horse_armor", 1),
    ("minecraft:golden_hoe", 1),
    ("minecraft:golden_leggings", 1),
    ("minecraft:golden_pickaxe", 1),
    ("minecraft:golden_shovel", 1),
    ("minecraft:golden_sword", 1),
    ("minecraft:gray_wool", 64),
    ("minecraft:gunpowder", 64),
    ("minecraft:heart_of_the_sea", 64),
    ("minecraft:honeycomb", 64),
    (IRON_AXE, 1),
    ("minecraft:iron_boots", 1),
    ("minecraft:iron_chestplate", 1),
    ("minecraft:iron_helmet", 1),
    ("minecraft:iron_horse_armor", 1),
    ("minecraft:iron_ingot", 64),
    ("minecraft:iron_nugget", 64),
    ("minecraft:iron_leggings", 1),
    ("minecraft:iron_pickaxe", 1),
    ("minecraft:iron_sword", 1),
    ("minecraft:iron_shovel", 1),
    ("minecraft:lapis_lazuli", 64),
    ("minecraft:light_weighted_pressure_plate", 64),
    ("minecraft:light_gray_wool", 64),
    ("minecraft:leather_boots", 1),
    ("minecraft:leather", 64),
    ("minecraft:leather_chestplate", 1),
    ("minecraft:leather_helmet", 1),
    ("minecraft:leather_leggings", 1),
    ("minecraft:map", 64),
    ("minecraft:melon_seeds", 64),
    ("minecraft:milk_bucket", 1),
    ("minecraft:moss_block", 64),
    ("minecraft:mutton", 64),
    ("minecraft:music_disc_13", 1),
    ("minecraft:music_disc_cat", 1),
    ("minecraft:music_disc_otherside", 1),
    ("minecraft:name_tag", 64),
    ("minecraft:nether_wart", 64),
    ("minecraft:oak_sapling", 64),
    ("minecraft:obsidian", 64),
    (OMINOUS_BOTTLE, 64),
    ("minecraft:paper", 64),
    ("minecraft:poisonous_potato", 64),
    ("minecraft:porkchop", 64),
    ("minecraft:potato", 64),
    ("minecraft:powered_rail", 64),
    ("minecraft:prismarine_crystals", 64),
    ("minecraft:pumpkin", 64),
    ("minecraft:pumpkin_seeds", 64),
    ("minecraft:quartz", 64),
    ("minecraft:rail", 64),
    ("minecraft:redstone", 64),
    ("minecraft:rib_armor_trim_smithing_template", 64),
    ("minecraft:rotten_flesh", 64),
    ("minecraft:saddle", 1),
    ("minecraft:salmon", 64),
    ("minecraft:sand", 64),
    ("minecraft:scaffolding", 64),
    ("minecraft:sentry_armor_trim_smithing_template", 64),
    ("minecraft:shears", 1),
    ("minecraft:snow_block", 64),
    ("minecraft:snowball", 16),
    ("minecraft:snout_armor_trim_smithing_template", 64),
    ("minecraft:soul_sand", 64),
    ("minecraft:smooth_stone", 64),
    ("minecraft:spider_eye", 64),
    ("minecraft:spire_armor_trim_smithing_template", 64),
    ("minecraft:stick", 64),
    (STONE_AXE, 1),
    (STONE_PICKAXE, 1),
    ("minecraft:stone", 64),
    ("minecraft:stone_bricks", 64),
    ("minecraft:string", 64),
    ("minecraft:tnt", 64),
    ("minecraft:torch", 64),
    ("minecraft:trial_key", 64),
    ("minecraft:tripwire_hook", 64),
    ("minecraft:tuff", 64),
    ("minecraft:vex_armor_trim_smithing_template", 64),
    ("minecraft:water_bucket", 1),
    ("minecraft:wheat", 64),
    ("minecraft:wheat_seeds", 64),
    ("minecraft:white_wool", 64),
    ("minecraft:wild_armor_trim_smithing_template", 64),
    ("minecraft:wooden_axe", 1),
    ("minecraft:yellow_dye", 64),
];

const ENCHANTED_BOOK: &str = "minecraft:enchanted_book";
const WRITTEN_BOOK: &str = "minecraft:written_book";
const WRITTEN_BOOK_CONTENT: &str = "minecraft:written_book_content";
const OMINOUS_BOTTLE: &str = "minecraft:ominous_bottle";
const OMINOUS_AMPLIFIER: &str = "minecraft:ominous_bottle_amplifier";
const FIREWORK_ROCKET: &str = "minecraft:firework_rocket";
const FIREWORK_STAR: &str = "minecraft:firework_star";
const FIREWORK_EXPLOSION: &str = "minecraft:firework_explosion";
const FIREWORKS: &str = "minecraft:fireworks";
const SHIELD: &str = "minecraft:shield";
const DYED_COLOR: &str = "minecraft:dyed_color";
const BASE_COLOR: &str = "minecraft:base_color";
const BANNER_PATTERNS: &str = "minecraft:banner_patterns";
const DYE_COLORS: &[&str] = &[
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];
// Shared named entries in the vanilla 1.21.1 and pinned 26.3 banner_pattern
// registries. A datapack identifier or inline holder is not a portable layer.
const VANILLA_BANNER_PATTERNS: &[&str] = &[
    "base",
    "border",
    "bricks",
    "circle",
    "creeper",
    "cross",
    "curly_border",
    "diagonal_left",
    "diagonal_right",
    "diagonal_up_left",
    "diagonal_up_right",
    "flow",
    "flower",
    "globe",
    "gradient",
    "gradient_up",
    "guster",
    "half_horizontal",
    "half_horizontal_bottom",
    "half_vertical",
    "half_vertical_right",
    "mojang",
    "piglin",
    "rhombus",
    "skull",
    "small_stripes",
    "square_bottom_left",
    "square_bottom_right",
    "square_top_left",
    "square_top_right",
    "straight_cross",
    "stripe_bottom",
    "stripe_center",
    "stripe_downleft",
    "stripe_downright",
    "stripe_left",
    "stripe_middle",
    "stripe_right",
    "stripe_top",
    "triangle_bottom",
    "triangle_top",
    "triangles_bottom",
    "triangles_top",
];
const POTION: &str = "minecraft:potion";
const TIPPED_ARROW: &str = "minecraft:tipped_arrow";
const SPLASH_POTION: &str = "minecraft:splash_potion";
const LINGERING_POTION: &str = "minecraft:lingering_potion";
// Named Java 1.21.1 potions also registered by the pinned Horizon 26.3 host.
// Preserve the registry reference, never infer it from an effect or a color.
pub(super) const VANILLA_POTIONS: &[&str] = &[
    "awkward",
    "fire_resistance",
    "harming",
    "healing",
    "infested",
    "invisibility",
    "leaping",
    "long_fire_resistance",
    "long_invisibility",
    "long_leaping",
    "long_night_vision",
    "long_poison",
    "long_regeneration",
    "long_slow_falling",
    "long_slowness",
    "long_strength",
    "long_swiftness",
    "long_turtle_master",
    "long_water_breathing",
    "long_weakness",
    "luck",
    "mundane",
    "night_vision",
    "oozing",
    "poison",
    "regeneration",
    "slow_falling",
    "slowness",
    "strength",
    "strong_harming",
    "strong_healing",
    "strong_leaping",
    "strong_poison",
    "strong_regeneration",
    "strong_slowness",
    "strong_strength",
    "strong_swiftness",
    "strong_turtle_master",
    "swiftness",
    "thick",
    "turtle_master",
    "water",
    "water_breathing",
    "weakness",
    "weaving",
    "wind_charged",
];
const POTION_CONTENTS: &str = "minecraft:potion_contents";
const SUSPICIOUS_STEW: &str = "minecraft:suspicious_stew";
const STEW_EFFECTS: &str = "minecraft:suspicious_stew_effects";
const STORED_ENCHANTMENTS: &str = "minecraft:stored_enchantments";
const CUSTOM_NAME: &str = "minecraft:custom_name";
const DIAMOND_PICKAXE: &str = "minecraft:diamond_pickaxe";
const DIAMOND_HOE: &str = "minecraft:diamond_hoe";
const DIAMOND_LEGGINGS: &str = "minecraft:diamond_leggings";
const IRON_PICKAXE: &str = "minecraft:iron_pickaxe";
const IRON_AXE: &str = "minecraft:iron_axe";
const STONE_AXE: &str = "minecraft:stone_axe";
const STONE_PICKAXE: &str = "minecraft:stone_pickaxe";
const FISHING_ROD: &str = "minecraft:fishing_rod";
const CROSSBOW: &str = "minecraft:crossbow";
const COMPASS: &str = "minecraft:compass";
const SHULKER_BOX: &str = "minecraft:shulker_box";
const CONTAINER_CONTENTS: &str = "minecraft:container";
const LODESTONE_TRACKER: &str = "minecraft:lodestone_tracker";
const CHARGED_PROJECTILES: &str = "minecraft:charged_projectiles";
const INTANGIBLE_PROJECTILE: &str = "minecraft:intangible_projectile";
const JAVA_CHAIN: &str = "minecraft:chain";
const GOAT_HORN: &str = "minecraft:goat_horn";
const INSTRUMENT: &str = "minecraft:instrument";
// The Java 1.21.1 goat_horns tag and the 26.3 registry agree on these
// eight references. Inline instruments and datapack IDs are not verified.
pub(super) const VANILLA_HORN_INSTRUMENTS: &[&str] = &[
    "minecraft:ponder_goat_horn",
    "minecraft:sing_goat_horn",
    "minecraft:seek_goat_horn",
    "minecraft:feel_goat_horn",
    "minecraft:admire_goat_horn",
    "minecraft:call_goat_horn",
    "minecraft:yearn_goat_horn",
    "minecraft:dream_goat_horn",
];
const APPLIED_ENCHANTMENTS: &str = "minecraft:enchantments";
const ARMOR_TRIM: &str = "minecraft:trim";
const TOOLTIP_DISPLAY: &str = "minecraft:tooltip_display";
// Intersection of Java 1.21.1 and Horizon 26.3 crossbow-compatible
// enchantments in the bastion's #minecraft:on_random_loot pool.
const CROSSBOW_LOOT_ENCHANTMENT_LIMITS: &[(&str, i32)] = &[
    ("mending", 1),
    ("multishot", 1),
    ("piercing", 4),
    ("quick_charge", 3),
    ("unbreaking", 3),
    ("vanishing_curse", 1),
];
// Registry intersection of vanilla Java 1.21.1 and the pinned Horizon 26.3.
const TRIM_MATERIALS: &[&str] = &[
    "amethyst",
    "copper",
    "diamond",
    "emerald",
    "gold",
    "iron",
    "lapis",
    "netherite",
    "quartz",
    "redstone",
];
const TRIM_PATTERNS: &[&str] = &[
    "bolt",
    "coast",
    "dune",
    "eye",
    "flow",
    "host",
    "raiser",
    "rib",
    "sentry",
    "shaper",
    "silence",
    "snout",
    "spire",
    "tide",
    "vex",
    "ward",
    "wayfinder",
    "wild",
];
const MINING_TOOL_ENCHANTMENT_LIMITS: &[(&str, i32)] = &[
    ("efficiency", 5),
    ("fortune", 3),
    ("mending", 1),
    ("silk_touch", 1),
    ("unbreaking", 3),
    ("vanishing_curse", 1),
];

// Intersection of the two vanilla supported-item and loot enchantment tags.
const ARMOR_LOOT_ENCHANTMENT_LIMITS: &[(&str, i32)] = &[
    ("binding_curse", 1),
    ("blast_protection", 4),
    ("fire_protection", 4),
    ("mending", 1),
    ("projectile_protection", 4),
    ("protection", 4),
    ("thorns", 3),
    ("unbreaking", 3),
    ("vanishing_curse", 1),
];
const PROTECTION_FAMILY: &[&str] = &[
    "minecraft:blast_protection",
    "minecraft:fire_protection",
    "minecraft:projectile_protection",
    "minecraft:protection",
];
const SWORD_LOOT_ENCHANTMENT_LIMITS: &[(&str, i32)] = &[
    ("bane_of_arthropods", 5),
    ("fire_aspect", 2),
    ("knockback", 2),
    ("looting", 3),
    ("mending", 1),
    ("sharpness", 5),
    ("smite", 5),
    ("sweeping_edge", 3),
    ("unbreaking", 3),
    ("vanishing_curse", 1),
];
const SWORD_DAMAGE_FAMILY: &[&str] = &[
    "minecraft:bane_of_arthropods",
    "minecraft:sharpness",
    "minecraft:smite",
];
const AXE_DAMAGE_ENCHANTMENTS: &[(&str, i32)] =
    &[("bane_of_arthropods", 5), ("sharpness", 5), ("smite", 5)];
const GOLD_TOOL_DURABILITY: i32 = 32;
const BOOT_MOVEMENT_FAMILY: &[&str] = &["minecraft:depth_strider", "minecraft:frost_walker"];
const HELMET_LOOT_EXTRAS: &[(&str, i32)] = &[("aqua_affinity", 1), ("respiration", 3)];
const BOOT_LOOT_EXTRAS: &[(&str, i32)] = &[
    ("depth_strider", 3),
    ("feather_falling", 4),
    ("frost_walker", 2),
];

// All built-in Java 1.21.1 enchantment IDs and max_level values agree with
// 26.3's data pack. Do not guess about custom IDs or command-created levels.
pub(super) const BOOK_ENCHANTMENT_LIMITS: &[(&str, i32)] = &[
    ("aqua_affinity", 1),
    ("bane_of_arthropods", 5),
    ("binding_curse", 1),
    ("blast_protection", 4),
    ("breach", 4),
    ("channeling", 1),
    ("density", 5),
    ("depth_strider", 3),
    ("efficiency", 5),
    ("feather_falling", 4),
    ("fire_aspect", 2),
    ("fire_protection", 4),
    ("flame", 1),
    ("fortune", 3),
    ("frost_walker", 2),
    ("impaling", 5),
    ("infinity", 1),
    ("knockback", 2),
    ("looting", 3),
    ("loyalty", 3),
    ("luck_of_the_sea", 3),
    ("lure", 3),
    ("mending", 1),
    ("multishot", 1),
    ("piercing", 4),
    ("power", 5),
    ("projectile_protection", 4),
    ("protection", 4),
    ("punch", 2),
    ("quick_charge", 3),
    ("respiration", 3),
    ("riptide", 3),
    ("sharpness", 5),
    ("silk_touch", 1),
    ("smite", 5),
    ("soul_speed", 3),
    ("sweeping_edge", 3),
    ("swift_sneak", 3),
    ("thorns", 3),
    ("unbreaking", 3),
    ("vanishing_curse", 1),
    ("wind_burst", 3),
];

const TITLE: &str = "lootr_title";
const MAX_TITLE_JSON_UNITS: usize = 4096;
const MAX_TITLE_UNITS: usize = 256;

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum LiteralTitle {
    String(String),
    Object(LiteralText),
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct LiteralText {
    text: String,
}

/// An unchecked display component must not collapse into plain text. The
/// pinned offline DataFixer preserves the Java JSON on the Lootr block ID.
fn java_literal(value: &Tag, error: &str) -> Result<LiteralTitle> {
    let refuse = || error.to_owned();
    let Tag::String(json) = value else {
        return Err(refuse());
    };
    if json.0.len() > MAX_TITLE_JSON_UNITS {
        return Err(refuse());
    }
    let json = json.to_string().map_err(|_| refuse())?;
    let literal = serde_json::from_str(&json).map_err(|_| refuse())?;
    let title = match &literal {
        LiteralTitle::String(title) | LiteralTitle::Object(LiteralText { text: title }) => title,
    };
    if title.encode_utf16().count() > MAX_TITLE_UNITS || title.chars().any(char::is_control) {
        return Err(refuse());
    }
    Ok(literal)
}

fn literal_title(value: &Tag) -> Result<String> {
    Ok(
        match java_literal(value, "container title is not a supported Java literal")? {
            LiteralTitle::String(title) | LiteralTitle::Object(LiteralText { text: title }) => {
                title
            }
        },
    )
}

pub(super) fn validate_block(block: &Tag) -> Result<Option<String>> {
    let Tag::Compound(fields) = block else {
        return Err("invalid source block entity".into());
    };
    let mut title = None;
    for (key, value) in fields {
        let accepted = match key.to_string_lossy().as_str() {
            "CustomName" => {
                title = Some(literal_title(value)?);
                true
            }
            "id" | "x" | "y" | "z" | "LootrId" | "LootTable" | "LootTableSeed" | "Items" => true,
            "keepPacked"
            | "LootrHasBeenOpened"
            | "LootrClientRefreshing"
            | "LootrClientDecaying" => matches!(value, Tag::Byte(0 | 1)),
            "LootrOpeners" => matches!(value, Tag::List(_)),
            "components" => matches!(value, Tag::Compound(parts) if parts.is_empty()),
            _ => false,
        };
        if !accepted {
            return Err("block metadata needs a destination mapping before staging".into());
        }
    }
    Ok(title)
}

pub(super) fn verify_title(payload: &Tag, title: Option<&str>) -> Result<()> {
    match (payload.get(TITLE), title) {
        (None, None) => Ok(()),
        (Some(Tag::String(staged)), Some(upgraded))
            if staged.0.iter().copied().eq(upgraded.encode_utf16()) =>
        {
            Ok(())
        }
        _ => Err("destination container title differs from the verified source".into()),
    }
}

#[derive(Default)]
pub(super) struct Stage {
    containers: Vec<Tag>,
    owners: usize,
    stacks: usize,
    open_history: usize,
}

impl Stage {
    pub(super) fn as_records(&self) -> &[Tag] {
        &self.containers
    }

    pub(super) fn records(self) -> Vec<Tag> {
        self.containers
    }

    pub(super) fn add(
        &mut self,
        root: &Tag,
        claim: &Claim,
        state: &str,
        title: Option<&str>,
        deadlines: &[(Kind, i64)],
    ) -> Result<()> {
        let [owners, _, stacks] = claim.counts;
        if self.containers.len() >= MAX_CONTAINERS
            || self.owners.saturating_add(owners) > MAX_OWNERS
            || self.stacks.saturating_add(stacks) > MAX_STACKS
        {
            return Err("staging limits exceeded; no bundle was written".into());
        }
        let data = root.get("data").ok_or("missing Java claim")?;
        let [x, y, z] = claim.pos;
        let mut payload = Compound::from([
            ("id".into(), Tag::String("lootr:personal_loot".into())),
            ("x".into(), Tag::Int(x)),
            ("y".into(), Tag::Int(y)),
            ("z".into(), Tag::Int(z)),
            (
                "lootr_table".into(),
                Tag::String(claim.table.as_str().into()),
            ),
            ("lootr_table_seed".into(), Tag::Long(claim.seed)),
        ]);
        if let Some(title) = title {
            payload.insert(TITLE.into(), Tag::String(title.into()));
        }
        // Java refresh clears inventories but keeps this historical statistic
        // set. Visual openers are separate and are not proof of a first open.
        let history = match data.get("actualOpeners") {
            None => &[][..],
            Some(Tag::List(openers)) => openers.as_slice(),
            Some(_) => return Err("invalid Java actual openers list".into()),
        };
        if history.len() > MAX_OPEN_HISTORY - self.open_history {
            return Err(
                "staging limits exceeded for Java opener history; no bundle was written".into(),
            );
        }
        for opener in history {
            let id = uuid(Some(opener))?;
            let key = format!("lootr_opened_{id:032x}");
            // The Horizon gameplay candidate interprets byte 1 as accounted.
            // Do not create a lootr_player_ inventory for a history-only UUID.
            if payload.insert(key.as_str().into(), Tag::Byte(1)).is_some() {
                return Err("duplicate Java actual opener UUID".into());
            }
        }
        for row in list(data, "inventories")? {
            let id = uuid(row.get("uuid"))?;
            let chest = row.get("chest").ok_or("missing Java inventory")?;
            let Tag::Compound(inventory) = chest else {
                return Err("not a plain Java inventory".into());
            };
            if inventory
                .keys()
                .any(|field| field.to_string_lossy() != "Items")
            {
                return Err("unknown private inventory field".into());
            }
            let mut slots = Compound::new();
            if chest.get("Items").is_some() {
                for item in list(chest, "Items")? {
                    let Some(Tag::Byte(slot @ 0..=26)) = item.get("Slot") else {
                        return Err("invalid Java slot".into());
                    };
                    let key = slot.to_string();
                    if slots
                        .insert(key.as_str().into(), portable_stack(item)?)
                        .is_some()
                    {
                        return Err("duplicate private slot while staging".into());
                    }
                }
            }
            let key = format!("lootr_player_{id:032x}");
            if payload
                .insert(key.as_str().into(), Tag::Compound(slots))
                .is_some()
            {
                return Err("duplicate private owner while staging".into());
            }
        }
        let mut record = Compound::from([
            (
                "dimension".into(),
                Tag::String(claim.dimension.as_str().into()),
            ),
            ("state".into(), Tag::String(state.into())),
            (
                "source_lootr_id".into(),
                data.get("uuid")
                    .ok_or("missing verified source UUID")?
                    .clone(),
            ),
            ("block_entity".into(), Tag::Compound(payload)),
        ]);
        // The writer must rebase these on the destination clock. A due timer
        // keeps zero, not the sentinel for a canceled timer.
        for &(kind, ticks) in deadlines {
            record.insert(kind.name().into(), Tag::Long(ticks));
        }
        self.containers.push(Tag::Compound(record));
        self.owners += owners;
        self.stacks += stacks;
        self.open_history += history.len();
        Ok(())
    }

    pub(super) fn finish(self, source_world: &Path, output: &Path) -> Result<()> {
        let tag = Tag::compound([
            ("format", Tag::Int(FORMAT)),
            ("source_data_version", Tag::Int(VERSION)),
            ("horizon_revision", Tag::String(HORIZON.into())),
            (
                "owner_keys",
                Tag::String("java_player_uuids_unverified".into()),
            ),
            ("containers", Tag::List(self.containers)),
        ]);
        let bytes = write_named(
            &NamedTag {
                name: "LootrStaging".into(),
                tag,
            },
            Limits {
                max_bytes: LIMIT,
                max_depth: 32,
                ..Limits::default()
            },
        )
        .map_err(|e| e.to_string())?;
        create_bundle(source_world, output, &bytes)
    }
}

/// Explicitly retain only independently verified vanilla shapes.
/// Everything else needs the pinned host's item DataFixer and registry check.
pub(super) fn portable_stack(item: &Tag) -> Result<Tag> {
    let Tag::Compound(fields) = item else {
        return Err("invalid scoped item stack".into());
    };
    if fields.keys().any(|k| {
        !matches!(
            k.to_string_lossy().as_str(),
            "Slot" | "id" | "count" | "components"
        )
    }) {
        return Err("unknown Java item field".into());
    }
    let id = string(item, "id")?;
    let count = int(item, "count")?;
    let limit = if matches!(
        id.as_str(),
        ENCHANTED_BOOK
            | POTION
            | SPLASH_POTION
            | LINGERING_POTION
            | SUSPICIOUS_STEW
            | SHIELD
            | super::map_refs::ITEM
    ) || is_shulker_box(&id)
    {
        1
    } else if id == WRITTEN_BOOK || is_colored_banner(&id) {
        16
    } else if matches!(id.as_str(), TIPPED_ARROW | FIREWORK_ROCKET | FIREWORK_STAR) {
        64
    } else {
        portable_stack_limit(&id).ok_or("item needs host data-fixing or registry resolution")?
    };
    if !(1..=limit).contains(&count) {
        return Err("item count exceeds the supported vanilla stack limit".into());
    }
    let mut stack = Compound::from([
        ("id".into(), Tag::String(id.as_str().into())),
        ("count".into(), Tag::Int(count)),
    ]);
    let mut patch = match item.get("components") {
        Some(Tag::Compound(patch)) => patch.clone(),
        Some(_) => return Err("invalid item component patch".into()),
        None => Compound::new(),
    };
    let name = patch.remove(&CUSTOM_NAME.into());
    let mut converted = match id.as_str() {
        ENCHANTED_BOOK => migrate_book_components(&patch)?,
        WRITTEN_BOOK => migrate_written_book(patch)?,
        super::map_refs::ITEM => {
            let (item, patch) = super::map_refs::portable_patch(patch)?;
            stack.insert("id".into(), Tag::String(item.into()));
            patch
        }
        GOAT_HORN => migrate_horn(patch)?,
        OMINOUS_BOTTLE => migrate_ominous_bottle(patch)?,
        FIREWORK_ROCKET => migrate_firework_rocket(patch)?,
        FIREWORK_STAR => migrate_firework_star(patch)?,
        CROSSBOW => migrate_crossbow(patch)?,
        COMPASS => migrate_compass(patch, count)?,
        _ if is_shulker_box(&id) => migrate_shulker_box(patch)?,
        SHIELD => migrate_shield(patch)?,
        JAVA_CHAIN if patch.is_empty() => {
            // The pinned DataFixer renames vanilla chain at data version 4541.
            stack.insert("id".into(), Tag::String("minecraft:iron_chain".into()));
            Compound::new()
        }
        POTION | TIPPED_ARROW | SPLASH_POTION | LINGERING_POTION => {
            migrate_standard_potion_contents(patch)?
        }
        SUSPICIOUS_STEW => migrate_shipwreck_stew(patch)?,
        DIAMOND_PICKAXE | DIAMOND_HOE | "minecraft:diamond_shovel" => {
            migrate_equipment_components(&patch, 1561, MINING_TOOL_ENCHANTMENT_LIMITS)?
        }
        IRON_PICKAXE | "minecraft:iron_shovel" => {
            migrate_equipment_components(&patch, 250, MINING_TOOL_ENCHANTMENT_LIMITS)?
        }
        "minecraft:golden_hoe" | "minecraft:golden_pickaxe" | "minecraft:golden_shovel" => {
            migrate_equipment_components(
                &patch,
                GOLD_TOOL_DURABILITY,
                MINING_TOOL_ENCHANTMENT_LIMITS,
            )?
        }
        id @ ("minecraft:diamond_axe" | "minecraft:golden_axe") => {
            let durability = if id == "minecraft:diamond_axe" {
                1561
            } else {
                GOLD_TOOL_DURABILITY
            };
            let limits: Vec<_> = MINING_TOOL_ENCHANTMENT_LIMITS
                .iter()
                .chain(AXE_DAMAGE_ENCHANTMENTS)
                .copied()
                .collect();
            let converted = migrate_equipment_components(&patch, durability, &limits)?;
            reject_enchantment_conflict(&converted, SWORD_DAMAGE_FAMILY)?;
            converted
        }
        id @ ("minecraft:iron_sword" | "minecraft:diamond_sword" | "minecraft:golden_sword") => {
            let durability = match id {
                "minecraft:iron_sword" => 250,
                "minecraft:golden_sword" => GOLD_TOOL_DURABILITY,
                _ => 1561,
            };
            let converted =
                migrate_equipment_components(&patch, durability, SWORD_LOOT_ENCHANTMENT_LIMITS)?;
            reject_enchantment_conflict(&converted, SWORD_DAMAGE_FAMILY)?;
            converted
        }
        IRON_AXE | STONE_AXE | STONE_PICKAXE => migrate_trial_tool(&id, patch)?,
        "minecraft:shears"
            if patch
                .keys()
                .all(|key| key.to_string_lossy() == "minecraft:damage") =>
        {
            migrate_equipment_components(&patch, 238, &[])?
        }
        FISHING_ROD => migrate_single_loot_enchantment(&id, &patch)?,
        _ if leather_durability(&id).is_some() => migrate_leather_armor(&id, patch)?,
        _ if armor_profile(&id).is_some() => migrate_loot_armor(&id, patch)?,
        _ if is_colored_banner(&id) => migrate_banner(patch)?,
        _ if patch.is_empty() => Compound::new(),
        _ => return Err("item components need host data-fixing".into()),
    };
    if let Some(name) = name {
        // The pinned DataFixer unflattens JSON text components without
        // normalizing a string into an object, or vice versa.
        let name = match java_literal(&name, "item name is not a supported Java literal")? {
            LiteralTitle::String(title) => Tag::String(title.as_str().into()),
            LiteralTitle::Object(LiteralText { text: title }) => {
                Tag::compound([("text", Tag::String(title.as_str().into()))])
            }
        };
        converted.insert(CUSTOM_NAME.into(), name);
    }
    if !converted.is_empty() {
        stack.insert("components".into(), Tag::Compound(converted));
    }
    Ok(Tag::Compound(stack))
}

// Exact 1.21.1/26.3 durability and built-in loot compatibility for the iron
// and diamond End City armor, golden ruined portal armor, and the mansion
// chainmail chestplate. No generic gear patches.
fn armor_profile(id: &str) -> Option<(i32, &'static [(&'static str, i32)])> {
    Some(match id {
        "minecraft:golden_helmet" => (77, HELMET_LOOT_EXTRAS),
        "minecraft:golden_chestplate" => (112, &[]),
        "minecraft:golden_leggings" => (105, &[]),
        "minecraft:golden_boots" => (91, BOOT_LOOT_EXTRAS),
        "minecraft:iron_helmet" => (165, HELMET_LOOT_EXTRAS),
        "minecraft:diamond_helmet" => (363, HELMET_LOOT_EXTRAS),
        "minecraft:iron_chestplate" => (240, &[]),
        "minecraft:chainmail_chestplate" => (240, &[]),
        "minecraft:diamond_chestplate" => (528, &[]),
        "minecraft:iron_leggings" => (225, &[]),
        DIAMOND_LEGGINGS => (495, &[]),
        "minecraft:iron_boots" => (195, BOOT_LOOT_EXTRAS),
        "minecraft:diamond_boots" => (429, BOOT_LOOT_EXTRAS),
        _ => return None,
    })
}

fn migrate_loot_armor(id: &str, mut patch: Compound) -> Result<Compound> {
    let (durability, extra) = armor_profile(id).ok_or("unsupported Java loot armor")?;
    let limits: Vec<_> = ARMOR_LOOT_ENCHANTMENT_LIMITS
        .iter()
        .chain(extra)
        .copied()
        .collect();
    let trim = patch.remove(&ARMOR_TRIM.into());
    let mut converted = migrate_equipment_components(&patch, durability, &limits)?;
    reject_enchantment_conflict(&converted, PROTECTION_FAMILY)?;
    reject_enchantment_conflict(&converted, BOOT_MOVEMENT_FAMILY)?;
    if let Some(trim) = trim {
        let (trim, hidden) = migrate_armor_trim(trim)?;
        converted.insert(ARMOR_TRIM.into(), trim);
        if hidden {
            // Here only the enchantments conversion can have produced a
            // tooltip patch. Its ID comes before trim in the pinned DataFixer's
            // two-entry Java HashSet order.
            let display = if converted.contains_key(&TOOLTIP_DISPLAY.into()) {
                tooltip_display(&[APPLIED_ENCHANTMENTS, ARMOR_TRIM])
            } else {
                tooltip_display(&[ARMOR_TRIM])
            };
            converted.insert(TOOLTIP_DISPLAY.into(), display);
        }
    }
    Ok(converted)
}

fn raw_book_text(value: &Tag) -> Option<(&Tag, bool)> {
    match value {
        Tag::String(_) => Some((value, false)),
        Tag::Compound(fields) if fields.len() == 1 => {
            let raw = value.get("raw")?;
            matches!(raw, Tag::String(_)).then_some((raw, true))
        }
        _ => None,
    }
}

fn migrate_written_book(patch: Compound) -> Result<Compound> {
    let unsupported = "unsupported Java signed book metadata or page";
    let Some(book @ Tag::Compound(fields)) = patch.get(&WRITTEN_BOOK_CONTENT.into()) else {
        return Err(unsupported.into());
    };
    let Some(Tag::List(pages)) = book.get("pages") else {
        return Err(unsupported.into());
    };
    let (title, _) = book
        .get("title")
        .and_then(raw_book_text)
        .ok_or(unsupported)?;
    let Tag::String(title) = title else {
        unreachable!();
    };
    let title = title.to_string().map_err(|_| unsupported)?;
    let author = string(book, "author")?;
    if patch.len() != 1
        || fields.keys().any(|key| {
            !matches!(
                key.to_string_lossy().as_str(),
                "title" | "author" | "generation" | "resolved" | "pages"
            )
        })
        || !(1..=32).contains(&title.encode_utf16().count())
        || title.chars().any(char::is_control)
        || !(1..=16).contains(&author.len())
        || !author
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_')
        || !matches!(book.get("generation"), None | Some(Tag::Int(0..=3)))
        || book.get("resolved") != Some(&Tag::Byte(1))
        || !(1..=100).contains(&pages.len())
    {
        return Err(unsupported.into());
    }

    let mut converted = fields.clone();
    let pages = pages
        .iter()
        .map(|page| {
            let (Tag::String(raw), wrapped) = raw_book_text(page).ok_or(unsupported)? else {
                return Err(unsupported);
            };
            // This verified profile is the raw literal string written by a
            // resolved Java book. Do not flatten styled or filtered text.
            if raw.0.len() > 6 * 1024 + 2 {
                return Err(unsupported);
            }
            let raw = raw.to_string().map_err(|_| unsupported)?;
            let plain: String = serde_json::from_str(&raw).map_err(|_| unsupported)?;
            if plain.encode_utf16().count() > 1024
                || plain.chars().any(|c| c.is_control() && c != '\n')
            {
                return Err(unsupported);
            }
            let text = Tag::String(plain.as_str().into());
            Ok(if wrapped {
                Tag::compound([("raw", text)])
            } else {
                text
            })
        })
        .collect::<std::result::Result<Vec<_>, _>>()?;
    converted.insert("pages".into(), Tag::List(pages));
    Ok(Compound::from([(
        WRITTEN_BOOK_CONTENT.into(),
        Tag::Compound(converted),
    )]))
}

fn portable_stack_limit(id: &str) -> Option<i32> {
    PORTABLE_STACK_LIMITS
        .iter()
        .find_map(|&(name, limit)| (id == name).then_some(limit))
}

fn is_colored_banner(id: &str) -> bool {
    is_dyed_item(id, "_banner")
}

fn is_shulker_box(id: &str) -> bool {
    id == SHULKER_BOX || is_dyed_item(id, "_shulker_box")
}

fn is_dyed_item(id: &str, suffix: &str) -> bool {
    id.strip_prefix("minecraft:")
        .and_then(|item| item.strip_suffix(suffix))
        .is_some_and(|dye| DYE_COLORS.contains(&dye))
}

fn migrate_ominous_bottle(patch: Compound) -> Result<Compound> {
    // Both the Java 1.21.1 item codec and the pinned Horizon registry use a
    // canonical integer amplifier, where 0 is the implicit level-I default.
    // Never clamp malformed input or silently strip a different component.
    if patch.is_empty()
        || (patch.len() == 1
            && matches!(patch.get(&OMINOUS_AMPLIFIER.into()), Some(Tag::Int(0..=4))))
    {
        return Ok(patch);
    }
    Err("unsupported Java ominous bottle amplifier or component".into())
}

fn migrate_firework_rocket(patch: Compound) -> Result<Compound> {
    if patch.is_empty() {
        return Ok(patch);
    }
    let unsupported = "unsupported Java firework rocket";
    let Some(fireworks @ Tag::Compound(fields)) = patch.get(&FIREWORKS.into()) else {
        return Err(unsupported.into());
    };
    let Some(Tag::Byte(flight @ 1..=3)) = fireworks.get("flight_duration") else {
        return Err(unsupported.into());
    };
    if patch.len() != 1
        || fields.keys().any(|key| {
            !matches!(
                key.to_string_lossy().as_str(),
                "flight_duration" | "explosions"
            )
        })
    {
        return Err(unsupported.into());
    }
    let Some(explosions) = fireworks.get("explosions") else {
        return Ok(patch);
    };
    let Tag::List(explosions) = explosions else {
        return Err(unsupported.into());
    };
    // The crafting grid holds one paper, one powder per flight level,
    // and at most one star in each remaining slot.
    if !(1..=8 - *flight as usize).contains(&explosions.len()) {
        return Err(unsupported.into());
    }
    if !explosions.iter().all(is_portable_firework_explosion) {
        return Err(unsupported.into());
    }
    Ok(patch)
}

fn migrate_firework_star(patch: Compound) -> Result<Compound> {
    if patch.len() != 1
        || !patch
            .get(&FIREWORK_EXPLOSION.into())
            .is_some_and(is_portable_firework_explosion)
    {
        return Err("unsupported Java firework star".into());
    }
    Ok(patch)
}

fn is_portable_firework_explosion(explosion: &Tag) -> bool {
    let Tag::Compound(fields) = explosion else {
        return false;
    };
    let colors = |tag: Option<&Tag>| {
        matches!(tag, Some(Tag::IntArray(rgb)) if (1..=8).contains(&rgb.len())
            && rgb.iter().all(|value| (0..=0x00ff_ffff).contains(value)))
    };
    string(explosion, "shape").is_ok_and(|shape| {
        matches!(
            shape.as_str(),
            "small_ball" | "large_ball" | "star" | "creeper" | "burst"
        )
    }) && colors(explosion.get("colors"))
        && explosion
            .get("fade_colors")
            .is_none_or(|fade| colors(Some(fade)))
        && ["has_trail", "has_twinkle"]
            .into_iter()
            .all(|key| matches!(explosion.get(key), None | Some(Tag::Byte(1))))
        && fields.keys().all(|key| {
            matches!(
                key.to_string_lossy().as_str(),
                "shape" | "colors" | "fade_colors" | "has_trail" | "has_twinkle"
            )
        })
}

fn migrate_banner(patch: Compound) -> Result<Compound> {
    if patch.is_empty() {
        return Ok(patch);
    }
    let layers = patch
        .get(&BANNER_PATTERNS.into())
        .ok_or("unsupported Java banner patterns")?;
    if patch.len() != 1 {
        return Err("unsupported Java banner patterns".into());
    }
    validate_banner_patterns(layers)?;
    Ok(patch)
}

fn migrate_shield(patch: Compound) -> Result<Compound> {
    let unsupported = "unsupported Java shield decoration or damage";
    let base = patch.get(&BASE_COLOR.into());
    if !matches!(base, None | Some(Tag::String(_)))
        || base.is_some_and(|tag| match tag {
            Tag::String(dye) => !dye
                .to_string()
                .is_ok_and(|s| DYE_COLORS.contains(&s.as_str())),
            _ => true,
        })
        || !matches!(
            patch.get(&"minecraft:damage".into()),
            None | Some(Tag::Int(0..=335))
        )
        || patch.keys().any(|key| {
            !matches!(
                key.to_string_lossy().as_str(),
                BASE_COLOR | BANNER_PATTERNS | "minecraft:damage"
            )
        })
    {
        return Err(unsupported.into());
    }
    if let Some(layers) = patch.get(&BANNER_PATTERNS.into()) {
        if base.is_none() {
            return Err(unsupported.into());
        }
        validate_banner_patterns(layers)?;
    }
    Ok(patch)
}

fn validate_banner_patterns(layers: &Tag) -> Result<()> {
    let unsupported = "unsupported Java banner patterns";
    let Tag::List(layers) = layers else {
        return Err(unsupported.into());
    };
    // The ordinary loom profile allows at most six layers. In particular
    // this does not accept the special eight-layer ominous banner.
    if !(1..=6).contains(&layers.len()) {
        return Err(unsupported.into());
    }
    for layer in layers {
        let Tag::Compound(fields) = layer else {
            return Err(unsupported.into());
        };
        if fields.len() != 2
            || !string(layer, "pattern")?
                .strip_prefix("minecraft:")
                .is_some_and(|pattern| VANILLA_BANNER_PATTERNS.contains(&pattern))
            || !DYE_COLORS.contains(&string(layer, "color")?.as_str())
        {
            return Err(unsupported.into());
        }
    }
    // Validate without normalizing the order or removing repeated patterns.
    Ok(())
}

fn migrate_shulker_box(patch: Compound) -> Result<Compound> {
    if patch.is_empty() {
        return Ok(patch);
    }
    let unsupported = "unsupported Java packed shulker box";
    let Some(Tag::List(contents)) = patch.get(&CONTAINER_CONTENTS.into()) else {
        return Err(unsupported.into());
    };
    if patch.len() != 1 || !(1..=27).contains(&contents.len()) {
        return Err(unsupported.into());
    }
    let mut occupied = [false; 27];
    for pair in contents {
        let Tag::Compound(fields) = pair else {
            return Err(unsupported.into());
        };
        let Some(item @ Tag::Compound(item_fields)) = pair.get("item") else {
            return Err(unsupported.into());
        };
        let slot = usize::try_from(int(pair, "slot")?).map_err(|_| unsupported)?;
        let id = string(item, "id")?;
        let count = int(item, "count")?;
        // This is a leaf-only inventory. No components, nested boxes, or
        // source IDs that require a rename are allowed inside the box.
        if fields.len() != 2
            || item_fields.len() != 2
            || id == JAVA_CHAIN
            || !portable_stack_limit(&id).is_some_and(|max| (1..=max).contains(&count))
        {
            return Err(unsupported.into());
        }
        let cell = occupied.get_mut(slot).ok_or(unsupported)?;
        if std::mem::replace(cell, true) {
            return Err("Java packed shulker box repeats an inventory slot".into());
        }
    }
    Ok(patch)
}

fn migrate_compass(patch: Compound, count: i32) -> Result<Compound> {
    if patch.is_empty() {
        return Ok(patch);
    }
    let unsupported = "unsupported Java lodestone compass tracker";
    let Some(tracker @ Tag::Compound(fields)) = patch.get(&LODESTONE_TRACKER.into()) else {
        return Err(unsupported.into());
    };
    let Some(target @ Tag::Compound(target_fields)) = tracker.get("target") else {
        return Err(unsupported.into());
    };
    if count != 1
        || patch.len() != 1
        || fields
            .keys()
            .any(|key| !matches!(key.to_string_lossy().as_str(), "target" | "tracked"))
        || !matches!(tracker.get("tracked"), None | Some(Tag::Byte(1)))
        || target_fields.len() != 2
        || !matches!(
            string(target, "dimension").as_deref(),
            Ok("minecraft:overworld" | "minecraft:the_nether" | "minecraft:the_end")
        )
        || !matches!(target.get("pos"), Some(Tag::IntArray(pos)) if pos.len() == 3)
    {
        return Err(unsupported.into());
    }
    Ok(patch)
}

fn migrate_armor_trim(mut trim: Tag) -> Result<(Tag, bool)> {
    let Tag::Compound(fields) = &mut trim else {
        return Err("unsupported Java armor trim".into());
    };
    let hidden = match fields.remove(&"show_in_tooltip".into()) {
        None | Some(Tag::Byte(1)) => false,
        Some(Tag::Byte(0)) => true,
        _ => return Err("invalid Java armor trim tooltip flag".into()),
    };
    let is_named = |field: &str, ids: &[&str]| {
        matches!(fields.get(&field.into()), Some(Tag::String(value))
        if value.to_string().is_ok_and(|name| {
            name.strip_prefix("minecraft:").is_some_and(|id| ids.contains(&id))
        }))
    };
    if fields.len() != 2
        || !is_named("material", TRIM_MATERIALS)
        || !is_named("pattern", TRIM_PATTERNS)
    {
        return Err("unsupported Java armor trim fields or registry ID".into());
    }
    Ok((trim, hidden))
}

fn reject_enchantment_conflict(data: &Compound, family: &[&str]) -> Result<()> {
    if let Some(Tag::Compound(levels)) = data.get(&APPLIED_ENCHANTMENTS.into())
        && family
            .iter()
            .filter(|&&id| levels.contains_key(&id.into()))
            .count()
            > 1
    {
        return Err("equipment cannot combine mutually exclusive enchantments".into());
    }
    Ok(())
}

fn migrate_horn(patch: Compound) -> Result<Compound> {
    match patch.get(&INSTRUMENT.into()) {
        None if patch.is_empty() => Ok(patch),
        Some(Tag::String(id))
            if patch.len() == 1
                && id
                    .to_string()
                    .is_ok_and(|name| VANILLA_HORN_INSTRUMENTS.contains(&name.as_str())) =>
        {
            Ok(patch)
        }
        _ => Err("unsupported Java goat horn instrument or component".into()),
    }
}

fn migrate_standard_potion_contents(patch: Compound) -> Result<Compound> {
    let unsupported = "unsupported Java potion contents";
    let Some(Tag::Compound(contents)) = patch.get(&POTION_CONTENTS.into()) else {
        return Err(unsupported.into());
    };
    let Some(Tag::String(potion)) = contents.get(&"potion".into()) else {
        return Err(unsupported.into());
    };
    let potion = potion.to_string().map_err(|_| unsupported)?;
    let supported = potion
        .strip_prefix("minecraft:")
        .is_some_and(|name| VANILLA_POTIONS.contains(&name));
    if patch.len() != 1 || contents.len() != 1 || !supported {
        return Err(unsupported.into());
    }
    // The pinned DataFixer preserves this exact vanilla component.
    Ok(patch)
}

fn migrate_shipwreck_stew(patch: Compound) -> Result<Compound> {
    let unsupported = "unsupported Java shipwreck stew effects";
    let Some(Tag::List(effects)) = patch.get(&STEW_EFFECTS.into()) else {
        return Err(unsupported.into());
    };
    let [effect @ Tag::Compound(fields)] = effects.as_slice() else {
        return Err(unsupported.into());
    };
    if patch.len() != 1
        || fields
            .keys()
            .any(|key| !matches!(key.to_string().as_deref(), Ok("id" | "duration")))
    {
        return Err(unsupported.into());
    }
    // Both codecs default an omitted duration to 160 ticks. Shipwreck
    // loot samples an integer number of seconds for non-instant effects.
    let duration = match effect.get("duration") {
        None => 160,
        Some(Tag::Int(duration)) => *duration,
        _ => return Err(unsupported.into()),
    };
    let valid = match string(effect, "id")?.as_str() {
        "minecraft:night_vision" | "minecraft:jump_boost" => (140..=200).contains(&duration),
        "minecraft:weakness" => (120..=160).contains(&duration),
        "minecraft:blindness" => (100..=140).contains(&duration),
        "minecraft:poison" => (200..=400).contains(&duration),
        // Saturation is instantaneous and saved in raw ticks.
        "minecraft:saturation" if (7..=10).contains(&duration) => return Ok(patch),
        _ => false,
    };
    if !valid || duration % 20 != 0 {
        return Err(unsupported.into());
    }
    Ok(patch)
}

fn migrate_book_components(patch: &Compound) -> Result<Compound> {
    let Some(stored) = patch.get(&STORED_ENCHANTMENTS.into()) else {
        return Err("an enchanted book needs its Java stored enchantments".into());
    };
    if patch.len() != 1 {
        return Err("unsupported Java enchanted-book fields".into());
    }
    migrate_enchantments(stored, STORED_ENCHANTMENTS, BOOK_ENCHANTMENT_LIMITS)
}

fn migrate_single_loot_enchantment(id: &str, patch: &Compound) -> Result<Compound> {
    if patch.is_empty() {
        return Ok(Compound::new());
    }
    let unsupported = "unsupported Java single loot enchantment";
    let Some(applied) = patch.get(&APPLIED_ENCHANTMENTS.into()) else {
        return Err(unsupported.into());
    };
    let Some(Tag::Compound(levels)) = applied.get("levels") else {
        return Err(unsupported.into());
    };
    if patch.len() != 1 || levels.len() != 1 {
        return Err(unsupported.into());
    }
    let (key, _) = levels.iter().next().ok_or(unsupported)?;
    let key = key.to_string().map_err(|_| unsupported)?;
    let enchantment = key.strip_prefix("minecraft:").ok_or(unsupported)?;
    // Java 1.21.1 shipwreck supply leather and ocean ruin rods each
    // roll one enchantment from #minecraft:on_random_loot that fits the item.
    let max = if id == FISHING_ROD {
        match enchantment {
            "luck_of_the_sea" | "lure" | "unbreaking" => 3,
            "vanishing_curse" | "mending" => 1,
            _ => return Err(unsupported.into()),
        }
    } else if id == IRON_AXE {
        // The 1.21.1 trial corridor rolls one compatible #on_random_loot
        // enchantment on the iron axe. Allow only those built-in profiles.
        match enchantment {
            "bane_of_arthropods" | "efficiency" | "sharpness" | "smite" => 5,
            "fortune" | "unbreaking" => 3,
            "mending" | "silk_touch" | "vanishing_curse" => 1,
            _ => return Err(unsupported.into()),
        }
    } else {
        match enchantment {
            "protection" | "fire_protection" | "blast_protection" | "projectile_protection" => 4,
            "unbreaking" | "thorns" => 3,
            "binding_curse" | "vanishing_curse" | "mending" => 1,
            "aqua_affinity" if id == "minecraft:leather_helmet" => 1,
            "respiration" if id == "minecraft:leather_helmet" => 3,
            "feather_falling" if id == "minecraft:leather_boots" => 4,
            "depth_strider" if id == "minecraft:leather_boots" => 3,
            "frost_walker" if id == "minecraft:leather_boots" => 2,
            _ => return Err(unsupported.into()),
        }
    };
    migrate_enchantments(applied, APPLIED_ENCHANTMENTS, &[(enchantment, max)])
}

fn leather_durability(id: &str) -> Option<i32> {
    Some(match id {
        "minecraft:leather_boots" => 65,
        "minecraft:leather_chestplate" => 80,
        "minecraft:leather_helmet" => 55,
        "minecraft:leather_leggings" => 75,
        _ => return None,
    })
}

fn migrate_leather_armor(id: &str, mut patch: Compound) -> Result<Compound> {
    let unsupported = "unsupported Java leather armor dye or damage";
    let durability = leather_durability(id).ok_or(unsupported)?;
    let damage = patch.remove(&"minecraft:damage".into());
    if damage
        .as_ref()
        .is_some_and(|tag| !matches!(tag, Tag::Int(n) if (0..durability).contains(n)))
    {
        return Err(unsupported.into());
    }
    let dye = patch.remove(&DYED_COLOR.into());
    // Keep the existing single compatible enchantment profile.
    let mut converted = migrate_single_loot_enchantment(id, &patch)?;
    if let Some(damage) = damage {
        converted.insert("minecraft:damage".into(), damage);
    }
    if let Some(dye) = dye {
        let (rgb, hidden) = match dye {
            Tag::Int(rgb) => (rgb, false),
            Tag::Compound(mut fields) => {
                let hidden = match fields.remove(&"show_in_tooltip".into()) {
                    None | Some(Tag::Byte(1)) => false,
                    Some(Tag::Byte(0)) => true,
                    _ => return Err(unsupported.into()),
                };
                let Some(Tag::Int(rgb)) = fields.remove(&"rgb".into()) else {
                    return Err(unsupported.into());
                };
                if !fields.is_empty() {
                    return Err(unsupported.into());
                }
                (rgb, hidden)
            }
            _ => return Err(unsupported.into()),
        };
        if !(0..=0x00ff_ffff).contains(&rgb) {
            return Err(unsupported.into());
        }
        converted.insert(DYED_COLOR.into(), Tag::Int(rgb));
        if hidden {
            // The pinned DataFixer's two-entry Java HashSet puts
            // enchantments before dyed_color when both are hidden.
            let display = if converted.contains_key(&TOOLTIP_DISPLAY.into()) {
                tooltip_display(&[APPLIED_ENCHANTMENTS, DYED_COLOR])
            } else {
                tooltip_display(&[DYED_COLOR])
            };
            converted.insert(TOOLTIP_DISPLAY.into(), display);
        }
    }
    Ok(converted)
}

fn migrate_trial_tool(id: &str, mut patch: Compound) -> Result<Compound> {
    let damage = patch.remove(&"minecraft:damage".into());
    let durability = if id == IRON_AXE { 250 } else { 131 };
    if damage
        .as_ref()
        .is_some_and(|tag| !matches!(tag, Tag::Int(n) if (0..durability).contains(n)))
    {
        return Err("unsupported Java trial corridor tool damage".into());
    }
    let mut converted = if id == IRON_AXE {
        migrate_single_loot_enchantment(id, &patch)?
    } else if patch.is_empty() {
        Compound::new()
    } else {
        return Err("unsupported Java stone tool components".into());
    };
    if let Some(damage) = damage {
        converted.insert("minecraft:damage".into(), damage);
    }
    Ok(converted)
}

fn migrate_equipment_components(
    patch: &Compound,
    durability: i32,
    limits: &[(&str, i32)],
) -> Result<Compound> {
    let mut converted = Compound::new();
    for (key, value) in patch {
        match key.to_string_lossy().as_str() {
            // At or beyond the vanilla durability would describe a broken tool.
            "minecraft:damage" if matches!(value, Tag::Int(damage) if (0..durability).contains(damage)) =>
            {
                converted.insert(key.clone(), value.clone());
            }
            APPLIED_ENCHANTMENTS => {
                converted.extend(migrate_enchantments(value, APPLIED_ENCHANTMENTS, limits)?);
            }
            _ => return Err("unsupported Java equipment component".into()),
        }
    }
    Ok(converted)
}

fn migrate_crossbow(mut patch: Compound) -> Result<Compound> {
    let projectiles = patch.remove(&CHARGED_PROJECTILES.into());
    let mut converted =
        migrate_equipment_components(&patch, 465, CROSSBOW_LOOT_ENCHANTMENT_LIMITS)?;
    if let Some(Tag::Compound(levels)) = converted.get(&APPLIED_ENCHANTMENTS.into())
        && levels.len() != 1
    {
        return Err("Java crossbow has more than one supported loot enchantment".into());
    }
    if let Some(projectiles) = projectiles {
        let multishot = converted
            .get(&APPLIED_ENCHANTMENTS.into())
            .and_then(|levels| levels.get("minecraft:multishot"))
            .is_some();
        let valid = match (&projectiles, multishot) {
            (Tag::List(list), false) => {
                matches!(list.as_slice(), [arrow] if plain_charged_arrow(arrow, false))
            }
            // Survival Multishot consumes one arrow. The two copies must
            // retain the exact vanilla unit marker so they cannot be reclaimed.
            (Tag::List(list), true) => matches!(list.as_slice(), [paid, left, right]
                if plain_charged_arrow(paid, false)
                    && plain_charged_arrow(left, true)
                    && plain_charged_arrow(right, true)),
            _ => false,
        };
        if !valid {
            return Err("unsupported Java crossbow charge or projectile pickup flags".into());
        }
        converted.insert(CHARGED_PROJECTILES.into(), projectiles);
    }
    Ok(converted)
}

fn plain_charged_arrow(arrow: &Tag, intangible: bool) -> bool {
    let Tag::Compound(fields) = arrow else {
        return false;
    };
    string(arrow, "id").is_ok_and(|id| id == "minecraft:arrow")
        && matches!(arrow.get("count"), None | Some(Tag::Int(1)))
        && fields.keys().all(|key| {
            matches!(
                key.to_string_lossy().as_str(),
                "id" | "count" | "components"
            )
        })
        && match arrow.get("components") {
            None => !intangible,
            Some(Tag::Compound(components)) if intangible && components.len() == 1 => {
                matches!(components.get(&INTANGIBLE_PROJECTILE.into()), Some(Tag::Compound(flag)) if flag.is_empty())
            }
            _ => false,
        }
}

fn migrate_enchantments(source: &Tag, component: &str, limits: &[(&str, i32)]) -> Result<Compound> {
    let (Tag::Compound(fields), Some(Tag::Compound(levels))) = (source, source.get("levels"))
    else {
        return Err("invalid Java enchantment levels".into());
    };
    if levels.is_empty()
        || fields
            .keys()
            .any(|key| !matches!(key.to_string_lossy().as_str(), "levels" | "show_in_tooltip"))
    {
        return Err("unsupported Java enchantment fields".into());
    }
    for (name, level) in levels {
        let name = name.to_string_lossy();
        let max = name.strip_prefix("minecraft:").and_then(|id| {
            limits
                .iter()
                .find_map(|&(key, max)| (key == id).then_some(max))
        });
        if !matches!((level, max), (Tag::Int(level), Some(max)) if (1..=max).contains(level)) {
            return Err("enchantment is not a supported vanilla ID and level for this item".into());
        }
    }
    if component == APPLIED_ENCHANTMENTS
        && levels.contains_key(&"minecraft:fortune".into())
        && levels.contains_key(&"minecraft:silk_touch".into())
    {
        return Err("tool cannot combine fortune and silk touch".into());
    }
    let mut converted = Compound::from([(component.into(), Tag::Compound(levels.clone()))]);
    match source.get("show_in_tooltip") {
        None | Some(Tag::Byte(1)) => {}
        Some(Tag::Byte(0)) => {
            converted.insert(TOOLTIP_DISPLAY.into(), tooltip_display(&[component]));
        }
        _ => return Err("invalid Java enchantment tooltip flag".into()),
    }
    Ok(converted)
}

fn tooltip_display(hidden: &[&str]) -> Tag {
    Tag::compound([
        ("hide_tooltip", Tag::Byte(0)),
        (
            "hidden_components",
            Tag::List(hidden.iter().map(|&id| Tag::String(id.into())).collect()),
        ),
    ])
}

fn create_bundle(source: &Path, output: &Path, bytes: &[u8]) -> Result<()> {
    if output.extension().and_then(|s| s.to_str()) != Some("lootr-stage") {
        return Err("choose a new output ending in .lootr-stage".into());
    }
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let parent = parent.canonicalize().map_err(io_err)?;
    if parent.starts_with(source.canonicalize().map_err(io_err)?) || output_inside_world(&parent) {
        return Err("staging output must be outside all world directories".into());
    }
    let name = output
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.contains(':'))
        .ok_or("invalid output file name")?;
    let output = parent.join(name);
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&output).map_err(io_err)?;
    if let Err(reason) = file.write_all(bytes).and_then(|()| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(output);
        return Err(io_err(reason));
    }
    Ok(())
}
