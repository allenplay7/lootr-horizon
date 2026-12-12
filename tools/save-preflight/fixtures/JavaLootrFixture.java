package test.lootrfixture;

import java.util.List;
import java.util.UUID;
import net.fabricmc.fabric.api.gametest.v1.FabricGameTest;
import net.minecraft.class_1694;
import net.minecraft.class_1275;
import net.minecraft.class_1294;
import net.minecraft.class_1767;
import net.minecraft.class_1799;
import net.minecraft.class_1802;
import net.minecraft.class_1806;
import net.minecraft.class_21;
import net.minecraft.class_22;
import net.minecraft.class_1844;
import net.minecraft.class_1847;
import net.minecraft.class_1890;
import net.minecraft.class_1893;
import net.minecraft.class_1937;
import net.minecraft.class_2246;
import net.minecraft.class_2350;
import net.minecraft.class_2338;
import net.minecraft.class_2561;
import net.minecraft.class_2595;
import net.minecraft.class_2741;
import net.minecraft.class_2960;
import net.minecraft.class_3218;
import net.minecraft.class_3902;
import net.minecraft.class_4208;
import net.minecraft.class_4516;
import net.minecraft.class_5321;
import net.minecraft.class_6302;
import net.minecraft.class_7430;
import net.minecraft.class_7445;
import net.minecraft.class_7924;
import net.minecraft.class_7923;
import net.minecraft.class_8053;
import net.minecraft.class_8934;
import net.minecraft.class_9278;
import net.minecraft.class_9262;
import net.minecraft.class_9288;
import net.minecraft.class_9282;
import net.minecraft.class_9283;
import net.minecraft.class_9284;
import it.unimi.dsi.fastutil.ints.IntList;
import net.minecraft.class_9298;
import net.minecraft.class_9291;
import net.minecraft.class_9304;
import net.minecraft.class_9302;
import net.minecraft.class_9307;
import net.minecraft.class_9334;
import noobanidus.mods.lootr.common.api.LootrAPI;
import noobanidus.mods.lootr.common.api.data.NewTickingData;
import noobanidus.mods.lootr.common.api.data.blockentity.ILootrBlockEntity;
import noobanidus.mods.lootr.common.api.registry.LootrRegistry;
import noobanidus.mods.lootr.common.entity.LootrChestMinecartEntity;
import noobanidus.mods.lootr.common.command.CommandLootr;

/**
 * Compiled against Fabric's 1.21.1 intermediary names, so no Gradle workspace
 * or developer mapping build is required. Writes a disposable GameTest world.
 */
public final class JavaLootrFixture implements FabricGameTest {
    private static void armorTrim(class_3218 world, class_1799 stack, String material,
                                  String pattern, boolean visible) {
        var registries = world.method_30349();
        var materials = registries.method_46762(class_7924.field_42083);
        var patterns = registries.method_46762(class_7924.field_42082);
        var materialEntry = materials.method_46747(class_5321.method_29179(class_7924.field_42083,
            class_2960.method_60654("minecraft:" + material)));
        var patternEntry = patterns.method_46747(class_5321.method_29179(class_7924.field_42082,
            class_2960.method_60654("minecraft:" + pattern)));
        stack.method_57379(class_9334.field_49607, new class_8053(materialEntry, patternEntry, visible));
    }

    @class_6302(method_35936 = FabricGameTest.EMPTY_STRUCTURE)
    public void claims(class_4516 test) {
        var pos = new class_2338(1, 2, 1);
        var overworld = test.method_35943();
        var server = overworld.method_8503();
        var dimension = System.getProperty("lootr.fixture.dimension", "overworld");
        var world = switch (dimension) {
            case "overworld" -> overworld;
            case "nether" -> server.method_3847(class_1937.field_25180);
            case "end" -> server.method_3847(class_1937.field_25181);
            default -> throw new IllegalArgumentException("unknown fixture dimension");
        };
        if (world == null) throw new IllegalStateException("fixture dimension was not loaded");
        var saved = world == overworld ? test.method_36052(pos) : new class_2338(-273, 82, 291);
        var neighbor = ((saved.method_10263() & 15) == 15) ? saved.method_10067() : saved.method_10078();
        var state = switch (System.getProperty("lootr.fixture.container", "chest")) {
            case "chest" -> LootrRegistry.getChestBlock().method_9564();
            case "trapped-chest" -> LootrRegistry.getTrappedChestBlock().method_9564()
                .method_11657(class_2741.field_12481, class_2350.field_11034)
                .method_11657(class_2741.field_12508, true);
            case "barrel" -> LootrRegistry.getBarrelBlock().method_9564()
                .method_11657(class_2741.field_12525, class_2350.field_11036)
                .method_11657(class_2741.field_12537, true);
            case "shulker" -> LootrRegistry.getShulkerBlock().method_9564()
                .method_11657(class_2741.field_12525, class_2350.field_11034);
            default -> throw new IllegalArgumentException("unknown fixture container kind");
        };
        if (world == overworld) {
            test.method_35986(pos, state);
        } else {
            // A generated Nether column or an End void chunk are both valid.
            // Give the two saved containers solid support and clear headroom.
            var floor = class_2246.field_10445.method_9564();
            var air = class_2246.field_10124.method_9564();
            for (var site : List.of(saved, neighbor)) {
                world.method_8501(site.method_10074(), floor);
                world.method_8501(site.method_10084(), air);
            }
            if (!world.method_8501(saved, state)) {
                throw new IllegalStateException("could not place the Lootr block in the selected dimension");
            }
        }
        var blockEntity = world.method_8321(saved);
        var holder = (ILootrBlockEntity)blockEntity;
        var table = System.getProperty("lootr.fixture.table", "simple_dungeon");
        boolean boundCompass = Boolean.getBoolean("lootr.fixture.lodestone_compass");
        var lodestone = saved.method_10069((saved.method_10263() & 15) > 10 ? -5 : 5, 0, 0);
        if (boundCompass && !world.method_8501(lodestone, class_2246.field_23261.method_9564())) {
            throw new IllegalStateException("could not place the disposable vanilla lodestone");
        }
        var extras = switch (table) {
            case "simple_dungeon" -> new String[0];
            case "ancient_city" -> new String[]{"amethyst_shard", "candle", "disc_fragment_5",
                "echo_shard", "lead", "sculk", "sculk_catalyst", "sculk_sensor",
                "silence_armor_trim_smithing_template", "soul_torch", "ward_armor_trim_smithing_template",
                "potion", "diamond_hoe", "diamond_leggings"};
            case "ruined_portal" -> new String[]{"golden_sword", "golden_axe", "golden_hoe",
                "golden_shovel", "golden_pickaxe", "golden_boots", "golden_chestplate",
                "golden_helmet", "golden_leggings", "bell", "fire_charge", "flint",
                "glistering_melon_slice", "gold_block", "golden_carrot", "iron_nugget",
                "light_weighted_pressure_plate"};
            case "end_city_treasure" -> new String[]{"diamond_sword", "diamond_helmet",
                "diamond_chestplate", "diamond_leggings", "diamond_boots", "diamond_shovel",
                "iron_sword", "iron_helmet", "iron_chestplate", "iron_leggings", "iron_boots",
                "iron_shovel", "spire_armor_trim_smithing_template", "diamond_horse_armor",
                "iron_horse_armor", "golden_horse_armor", "beetroot_seeds"};
            case "abandoned_mineshaft" -> new String[]{"activator_rail", "detector_rail",
                "glow_berries", "iron_pickaxe", "lapis_lazuli", "powered_rail", "rail", "torch"};
            case "desert_pyramid" -> new String[]{"dune_armor_trim_smithing_template", "sand", "spider_eye"};
            case "jungle_temple" -> new String[]{"wild_armor_trim_smithing_template", "bamboo",
                "gold_ingot", "iron_ingot", "bone", "rotten_flesh", "emerald", "saddle",
                "iron_horse_armor", "golden_horse_armor", "diamond_horse_armor"};
            case "buried_treasure" -> new String[]{"cooked_cod", "cooked_salmon", "heart_of_the_sea",
                "iron_sword", "leather_chestplate", "potion", "prismarine_crystals", "tnt"};
            case "nether_bridge" -> new String[]{"flint_and_steel", "golden_chestplate", "golden_sword",
                "nether_wart", "rib_armor_trim_smithing_template"};
            case "bastion_other" -> new String[]{"crossbow", "ancient_debris", "netherite_scrap",
                "spectral_arrow", "piglin_banner_pattern", "music_disc_pigstep", "gilded_blackstone",
                "crying_obsidian", "magma_cream", "iron_block", "bone_block", "chain", "cooked_porkchop"};
            case "stronghold_library" -> new String[]{"book", "paper", "map", "compass",
                "eye_armor_trim_smithing_template"};
            case "bastion_treasure" -> new String[]{"netherite_upgrade_smithing_template",
                "snout_armor_trim_smithing_template", "netherite_ingot", "quartz", "diamond",
                "ancient_debris", "netherite_scrap", "diamond_sword", "spectral_arrow",
                "gilded_blackstone", "magma_cream"};
            case "bastion_hoglin_stable" -> new String[]{"glowstone", "soul_sand", "crimson_nylium",
                "crimson_fungus", "crimson_roots", "leather", "snout_armor_trim_smithing_template",
                "netherite_upgrade_smithing_template", "golden_axe", "saddle", "golden_carrot",
                "cooked_porkchop", "gold_nugget"};
            case "stronghold_corridor" -> new String[]{"ender_pearl", "eye_armor_trim_smithing_template"};
            case "trial_chambers/entrance" -> new String[]{"trial_key", "stick", "wooden_axe",
                "honeycomb", "arrow"};
            case "trial_chambers/intersection" -> new String[]{"diamond_block", "emerald_block",
                "diamond_axe", "diamond_pickaxe", "diamond", "cake", "cake", "cake", "cake",
                "amethyst_shard", "iron_block"};
            case "trial_chambers/intersection_barrel" -> new String[]{"diamond_axe", "diamond_pickaxe",
                "diamond", "compass", "bucket", "golden_axe", "golden_pickaxe", "bamboo_planks", "baked_potato"};
            case "trial_chambers/corridor" -> new String[]{"iron_axe", "honeycomb", "stone_axe",
                "stone_pickaxe", "ender_pearl", "bamboo_hanging_sign", "bamboo_planks",
                "scaffolding", "torch", "tuff"};
            case "trial_chambers/supply" -> new String[]{"arrow", "tipped_arrow", "tipped_arrow",
                "baked_potato", "glow_berries", "acacia_planks", "moss_block", "bone_meal", "tuff",
                "torch", "potion", "potion", "stone_pickaxe", "milk_bucket"};
            case "pillager_outpost" -> new String[]{"arrow", "crossbow", "dark_oak_log", "experience_bottle",
                "goat_horn", "sentry_armor_trim_smithing_template", "tripwire_hook"};
            case "shipwreck_map" -> new String[]{"compass", "map", "clock", "paper",
                "feather", "book", "coast_armor_trim_smithing_template"};
            case "shipwreck_supply" -> new String[]{"bamboo", "carrot", "coast_armor_trim_smithing_template",
                "moss_block", "paper", "poisonous_potato", "potato", "pumpkin", "suspicious_stew",
                "leather_helmet", "leather_chestplate", "leather_leggings", "leather_boots"};
            case "underwater_ruin_big" -> new String[]{"gold_nugget", "golden_helmet", "fishing_rod"};
            case "underwater_ruin_small" -> new String[]{"stone_axe", "golden_helmet", "fishing_rod"};
            case "village/village_weaponsmith" -> new String[]{"apple", "iron_boots", "iron_chestplate",
                "iron_helmet", "iron_leggings", "oak_sapling", "obsidian"};
            case "village/village_fisher" -> new String[]{"emerald", "cod", "salmon", "water_bucket",
                "water_bucket", "water_bucket", "barrel", "wheat_seeds", "coal"};
            case "village/village_snowy_house" -> new String[]{"beetroot_soup", "blue_ice", "snow_block",
                "furnace", "snowball", "potato", "bread", "beetroot_seeds", "emerald", "coal"};
            case "village/village_shepherd" -> new String[]{"shears", "white_wool", "black_wool",
                "gray_wool", "brown_wool", "light_gray_wool", "emerald", "wheat"};
            case "village/village_mason" -> new String[]{"flower_pot", "clay_ball", "stone",
                "stone_bricks", "bread", "yellow_dye", "smooth_stone", "emerald"};
            case "village/village_butcher" -> new String[]{"emerald", "porkchop", "wheat", "beef",
                "mutton", "coal"};
            case "woodland_mansion" -> new String[]{"chainmail_chestplate",
                "vex_armor_trim_smithing_template", "lead", "enchanted_golden_apple",
                "music_disc_13", "music_disc_cat", "name_tag", "diamond_hoe", "diamond_chestplate",
                "melon_seeds", "pumpkin_seeds", "beetroot_seeds", "gunpowder", "rotten_flesh",
                "string", "coal"};
            default -> throw new IllegalArgumentException("unknown fixture loot table");
        };
        ((class_8934)blockEntity).method_54867(class_5321.method_29179(class_7924.field_50079,
            class_2960.method_60654("minecraft:chests/" + table)), -4000000000L);
        if (table.equals("abandoned_mineshaft")) {
            var registry = world.method_30349();
            var named = blockEntity.method_38244(registry);
            named.method_10582("CustomName", "{\"text\":\"Supply cache — Δ\"}");
            blockEntity.method_58690(named, registry);
            blockEntity.method_5431();
            if (!"Supply cache — Δ".equals(((class_1275)blockEntity).method_5477().getString())) {
                throw new IllegalStateException("Java Lootr container title was not set");
            }
        }
        var data = LootrAPI.getData(holder);
        var emptyOwner = UUID.fromString(System.getProperty("lootr.fixture.empty"));
        var stockedOwner = UUID.fromString(System.getProperty("lootr.fixture.stocked"));
        if (emptyOwner.equals(stockedOwner)) throw new IllegalArgumentException("fixture owners must differ");
        var previousOpener = UUID.fromString(System.getProperty("lootr.fixture.historic"));
        var visualOnly = UUID.fromString(System.getProperty("lootr.fixture.visual"));
        if (emptyOwner.equals(previousOpener) || stockedOwner.equals(previousOpener)
            || emptyOwner.equals(visualOnly) || stockedOwner.equals(visualOnly)) {
            throw new IllegalArgumentException("fixture owners collide with history controls");
        }
        // Use Java Lootr to refresh a historical claim before seeding the
        // two current ones. Only actual openers count for statistics.
        data.createInventory(holder, previousOpener, (container, player, inventory) ->
            inventory.method_5447(0, new class_1799(class_1802.field_8620)));
        data.getActualOpeners().add(previousOpener);
        data.refresh();
        data.getVisualOpeners().add(visualOnly);
        data.markChanged();
        var emptied = data.createInventory(holder, emptyOwner, (container, player, inventory) ->
            inventory.method_5447(0, new class_1799(class_1802.field_8620)));
        emptied.method_5434(0, 1); // Remove the only item through the Lootr inventory API.
        data.createInventory(holder, stockedOwner, (container, player, inventory) -> {
            var efficiency = world.method_30349().method_46762(class_7924.field_41265)
                .method_46747(class_1893.field_9131);
            var stack = new class_1799(class_1802.field_8377);
            stack.method_7974(37);
            var pickaxeEnchantments = new class_9304.class_9305(class_9304.field_49385);
            pickaxeEnchantments.method_57547(efficiency, 4);
            class_1890.method_57530(stack, pickaxeEnchantments.method_57549().method_58449(false));
            inventory.method_5447(7, stack);
            inventory.method_5447(8, new class_1799(class_1802.field_8550, 16));
            var book = new class_1799(class_1802.field_8598);
            var enchantments = new class_9304.class_9305(class_9304.field_49385);
            var bookEnchant = table.equals("ancient_city")
                ? world.method_30349().method_46762(class_7924.field_41265)
                    .method_46747(class_5321.method_29179(class_7924.field_41265,
                        class_2960.method_60654("minecraft:swift_sneak")))
                : efficiency;
            enchantments.method_57547(bookEnchant, 3);
            class_1890.method_57530(book, enchantments.method_57549().method_58449(false));
            inventory.method_5447(9, book);
            if (Boolean.getBoolean("lootr.fixture.drink_and_arrows")) {
                var drink = class_1844.method_57400(class_7923.field_41178.method_10223(
                    class_2960.method_60654("minecraft:potion")), class_1847.field_9001);
                var arrows = class_1844.method_57400(class_7923.field_41178.method_10223(
                    class_2960.method_60654("minecraft:tipped_arrow")), class_1847.field_8970);
                if (drink.method_7914() != 1 || arrows.method_7914() != 64) {
                    throw new IllegalStateException("unexpected potion or arrow stack limit");
                }
                arrows.method_7939(3);
                inventory.method_5447(17, drink);
                inventory.method_5447(18, arrows);
            }
            if (Boolean.getBoolean("lootr.fixture.throwable_potions")) {
                var splash = class_1844.method_57400(class_7923.field_41178.method_10223(
                    class_2960.method_60654("minecraft:splash_potion")), class_1847.field_8970);
                var lingering = class_1844.method_57400(class_7923.field_41178.method_10223(
                    class_2960.method_60654("minecraft:lingering_potion")), class_1847.field_8974);
                if (splash.method_7914() != 1 || lingering.method_7914() != 1) {
                    throw new IllegalStateException("unexpected throwable potion stack limit");
                }
                inventory.method_5447(17, splash);
                inventory.method_5447(18, lingering);
            }
            if (Boolean.getBoolean("lootr.fixture.dyed_leather")) {
                var armor = new class_1799(class_7923.field_41178.method_10223(
                    class_2960.method_60654("minecraft:leather_chestplate")), 1);
                if (armor.method_7914() != 1 || armor.method_7936() != 80) {
                    throw new IllegalStateException("unexpected leather chestplate limits");
                }
                armor.method_7974(37);
                armor.method_57379(class_9334.field_49644, new class_9282(0x336699, false));
                var protection = world.method_30349().method_46762(class_7924.field_41265)
                    .method_46747(class_5321.method_29179(class_7924.field_41265,
                        class_2960.method_60654("minecraft:protection")));
                var armorEnchants = new class_9304.class_9305(class_9304.field_49385);
                armorEnchants.method_57547(protection, 2);
                class_1890.method_57530(armor, armorEnchants.method_57549().method_58449(false));
                inventory.method_5447(19, armor);
            }
            if (Boolean.getBoolean("lootr.fixture.patterned_shield")) {
                var shield = new class_1799(class_7923.field_41178.method_10223(
                    class_2960.method_60654("minecraft:shield")), 1);
                if (shield.method_7914() != 1 || shield.method_7936() != 336) {
                    throw new IllegalStateException("unexpected shield stack or durability limit");
                }
                shield.method_7974(37);
                shield.method_57379(class_9334.field_49620, class_1767.field_7966);
                shield.method_57379(class_9334.field_49619, patternedLayers(world));
                inventory.method_5447(21, shield);
            }
            if (Boolean.getBoolean("lootr.fixture.firework_star")) {
                var star = new class_1799(class_7923.field_41178.method_10223(
                    class_2960.method_60654("minecraft:firework_star")), 2);
                if (star.method_7914() != 64) {
                    throw new IllegalStateException("unexpected firework star stack limit");
                }
                star.method_57379(class_9334.field_49615,
                    new class_9283(class_9283.class_1782.field_7973,
                        IntList.of(11743532, 2437522), IntList.of(15790320), true, true));
                inventory.method_5447(5, star);
            }
            if (Boolean.getBoolean("lootr.fixture.firework_rocket")) {
                var rocket = new class_1799(class_7923.field_41178.method_10223(
                    class_2960.method_60654("minecraft:firework_rocket")), 2);
                var defaultRocket = rocket.method_57824(class_9334.field_49616);
                if (rocket.method_7914() != 64 || defaultRocket == null
                    || defaultRocket.comp_2391() != 1 || !defaultRocket.comp_2392().isEmpty()) {
                    throw new IllegalStateException("unexpected rocket defaults");
                }
                rocket.method_57379(class_9334.field_49616, new class_9284(2, List.of(
                    new class_9283(class_9283.class_1782.field_7973,
                        IntList.of(11743532, 2437522), IntList.of(15790320), true, false),
                    new class_9283(class_9283.class_1782.field_7970,
                        IntList.of(14602026), IntList.of(), false, true))));
                inventory.method_5447(22, rocket);
            }
            if (Boolean.getBoolean("lootr.fixture.patterned_banner")) {
                var banner = new class_1799(class_7923.field_41178.method_10223(
                    class_2960.method_60654("minecraft:blue_banner")), 1);
                if (banner.method_7914() != 16) {
                    throw new IllegalStateException("unexpected banner stack limit");
                }
                banner.method_57379(class_9334.field_49619, patternedLayers(world));
                inventory.method_5447(23, banner);
            }
            if (Boolean.getBoolean("lootr.fixture.signed_book")) {
                var signed = new class_1799(class_7923.field_41178.method_10223(
                    class_2960.method_60654("minecraft:written_book")), 1);
                if (signed.method_7914() != 16) {
                    throw new IllegalStateException("unexpected signed book stack limit");
                }
                signed.method_57379(class_9334.field_49606, new class_9302(
                    class_9262.method_57137("Field Notes Δ"), "LootrFixture",
                    1, List.of(
                        class_9262.method_57137(class_2561.method_43470("Route \"A\"\n南 → north")),
                        class_9262.method_57137(class_2561.method_43470("Counted 16 — finished."))
                    ), true));
                inventory.method_5447(24, signed);
            }
            if (Boolean.getBoolean("lootr.fixture.packed_shulker")) {
                inventory.method_5447(25, packedShulker("minecraft:shulker_box"));
            }
            if (Boolean.getBoolean("lootr.fixture.dyed_shulker")) {
                inventory.method_5447(20, packedShulker("minecraft:light_blue_shulker_box"));
            }
            var treasureMap = Boolean.getBoolean("lootr.fixture.treasure_map");
            if (treasureMap || Boolean.getBoolean("lootr.fixture.filled_map")) {
                var map = class_1806.method_8005(world, 96, -160, (byte) 1, true, treasureMap);
                var mapData = class_1806.method_8001(map, world);
                if (mapData == null) throw new IllegalStateException("vanilla failed to create map data");
                mapData.method_32370(72, 5, (byte) 31);
                if (treasureMap) {
                    // Same decoration and name as vanilla's buried-treasure loot function.
                    class_22.method_110(map, new class_2338(96, 64, -160), "+", class_21.field_110);
                    map.method_57379(class_9334.field_50239, class_2561.method_43471("filled_map.buried_treasure"));
                }
                inventory.method_5447(26, map);
            }
            if (table.equals("pillager_outpost")) {
                var horn = class_7923.field_41178.method_10223(class_2960.method_60654("minecraft:goat_horn"));
                var seek = world.method_30349().method_46762(class_7924.field_41275)
                    .method_46747(class_7445.field_39128);
                inventory.method_5447(24, class_7430.method_43558(horn, seek));
            }
            for (int i = 0; i < extras.length; i++) {
                var id = class_2960.method_60654("minecraft:" + extras[i]);
                var item = class_7923.field_41178.method_10223(id);
                var count = switch (extras[i]) {
                    case "iron_pickaxe", "iron_sword", "leather_helmet", "leather_chestplate",
                         "leather_leggings", "leather_boots", "potion", "suspicious_stew",
                         "stone_axe", "golden_helmet", "fishing_rod", "iron_boots",
                         "iron_chestplate", "iron_helmet", "iron_leggings", "crossbow", "goat_horn",
                         "flint_and_steel", "golden_chestplate", "golden_sword", "iron_axe",
                         "stone_pickaxe", "milk_bucket", "diamond_sword", "diamond_helmet",
                         "diamond_chestplate", "diamond_leggings", "diamond_boots",
                         "diamond_shovel", "iron_shovel", "iron_horse_armor", "diamond_horse_armor",
                         "golden_horse_armor", "golden_axe", "golden_hoe", "golden_shovel",
                         "golden_pickaxe", "golden_boots", "golden_leggings", "piglin_banner_pattern",
                         "music_disc_pigstep" -> 1;
                    case "tipped_arrow" -> 8;
                    case "ender_pearl", "bamboo_hanging_sign" -> 16;
                    case "compass" -> boundCompass ? 1 : 64;
                    default -> 64;
                };
                if (table.equals("trial_chambers/entrance")) {
                    count = switch (extras[i]) {
                        case "stick" -> 5;
                        case "honeycomb" -> 8;
                        case "arrow" -> 10;
                        default -> 1;
                    };
                }
                if (table.equals("jungle_temple")) {
                    count = switch (extras[i]) {
                        case "wild_armor_trim_smithing_template", "emerald" -> 2;
                        case "bamboo" -> 7;
                        case "gold_ingot" -> 5;
                        case "iron_ingot" -> 4;
                        case "bone" -> 6;
                        case "rotten_flesh" -> 3;
                        default -> 1;
                    };
                }
                if (table.equals("village/village_fisher")) {
                    count = switch (extras[i]) {
                        // The loot table's three unstackable buckets occupy three slots.
                        case "emerald", "water_bucket" -> 1;
                        default -> 3;
                    };
                }
                if (table.equals("village/village_snowy_house")) {
                    count = switch (extras[i]) {
                        case "snowball", "potato" -> 7;
                        case "beetroot_seeds" -> 5;
                        case "bread", "emerald", "coal" -> 4;
                        default -> 1;
                    };
                }
                if (table.equals("village/village_shepherd")) {
                    count = switch (extras[i]) {
                        case "white_wool" -> 8;
                        case "black_wool", "gray_wool", "brown_wool", "light_gray_wool" -> 3;
                        case "wheat" -> 6;
                        default -> 1;
                    };
                }
                if (table.equals("village/village_mason")) {
                    count = switch (extras[i]) {
                        case "clay_ball" -> 3;
                        case "bread" -> 4;
                        default -> 1;
                    };
                }
                if (table.equals("village/village_butcher")) {
                    count = extras[i].equals("emerald") ? 1 : 3;
                }
                if (table.equals("bastion_treasure")) {
                    count = switch (extras[i]) {
                        case "quartz" -> 23;
                        case "diamond" -> 6;
                        case "ancient_debris" -> 2;
                        case "spectral_arrow" -> 25;
                        case "gilded_blackstone" -> 15;
                        case "magma_cream" -> 8;
                        default -> 1;
                    };
                }
                if (table.equals("bastion_hoglin_stable")) {
                    count = switch (extras[i]) {
                        case "glowstone" -> 6;
                        case "soul_sand", "crimson_nylium", "crimson_fungus", "crimson_roots" -> 7;
                        case "leather" -> 3;
                        case "golden_carrot" -> 17;
                        case "cooked_porkchop" -> 5;
                        case "gold_nugget" -> 8;
                        default -> 1;
                    };
                }
                if (table.equals("trial_chambers/intersection")) {
                    count = switch (extras[i]) {
                        case "emerald_block" -> 3;
                        case "diamond", "iron_block" -> 2;
                        case "amethyst_shard" -> 20;
                        default -> 1;
                    };
                }
                if (table.equals("trial_chambers/intersection_barrel")) {
                    count = switch (extras[i]) {
                        case "diamond" -> 3;
                        case "bucket" -> 2;
                        case "bamboo_planks" -> 15;
                        case "baked_potato" -> 10;
                        default -> 1;
                    };
                }
                if (table.equals("woodland_mansion")) {
                    count = switch (extras[i]) {
                        case "melon_seeds", "pumpkin_seeds", "beetroot_seeds", "coal" -> 4;
                        case "gunpowder", "rotten_flesh", "string" -> 8;
                        default -> 1;
                    };
                }
                var sample = extras[i].equals("potion")
                    ? class_1844.method_57400(item, class_1847.field_8994)
                    : new class_1799(item, count);
                if (boundCompass && extras[i].equals("compass")) {
                    sample.method_57379(class_9334.field_49614, new class_9291(
                        java.util.Optional.of(class_4208.method_19443(world.method_27983(), lodestone)), true));
                }
                if (table.equals("bastion_other")) {
                    if (sample.method_7914() != count) {
                        throw new IllegalStateException("unexpected Bastion stack limit for " + id);
                    }
                    if (extras[i].equals("crossbow")) {
                        if (sample.method_7936() != 465) {
                            throw new IllegalStateException("unexpected Bastion crossbow durability");
                        }
                        sample.method_7974(173);
                        var registry = world.method_30349().method_46762(class_7924.field_41265);
                        boolean multishot = Boolean.getBoolean("lootr.fixture.multishot_crossbow");
                        var enchantment = registry.method_46747(class_5321.method_29179(
                            class_7924.field_41265, class_2960.method_60654(
                                multishot ? "minecraft:multishot" : "minecraft:piercing")));
                        var applied = new class_9304.class_9305(class_9304.field_49385);
                        applied.method_57547(enchantment, multishot ? 1 : 4);
                        class_1890.method_57530(sample, applied.method_57549().method_58449(false));
                        if (multishot || Boolean.getBoolean("lootr.fixture.loaded_crossbow")) {
                            var arrow = class_7923.field_41178.method_10223(
                                class_2960.method_60654("minecraft:arrow"));
                            var paid = new class_1799(arrow, 1);
                            if (multishot) {
                                var left = new class_1799(arrow, 1);
                                var right = new class_1799(arrow, 1);
                                left.method_57379(class_9334.field_49642, class_3902.field_17274);
                                right.method_57379(class_9334.field_49642, class_3902.field_17274);
                                sample.method_57379(class_9334.field_49649,
                                    class_9278.method_57441(List.of(paid, left, right)));
                            } else {
                                sample.method_57379(class_9334.field_49649, class_9278.method_57439(paid));
                            }
                        }
                    }
                }
                if (table.equals("trial_chambers/supply")) {
                    if (extras[i].equals("tipped_arrow") || extras[i].equals("potion")) {
                        var potion = switch (i) {
                            case 1 -> class_1847.field_8982; // Poison
                            case 2 -> class_1847.field_8996; // Slowness
                            case 10 -> class_1847.field_8986; // Regeneration
                            case 11 -> class_1847.field_8978; // Strength
                            default -> throw new IllegalStateException("unexpected trial supply potion slot");
                        };
                        sample = class_1844.method_57400(item, potion);
                        sample.method_7939(count);
                    } else if (extras[i].equals("stone_pickaxe")) {
                        sample.method_7974(77);
                    }
                }
                if (table.equals("ancient_city")) {
                    count = switch (extras[i]) {
                        case "amethyst_shard", "soul_torch" -> 15;
                        case "candle" -> 4;
                        case "disc_fragment_5", "echo_shard", "sculk_sensor" -> 3;
                        case "sculk_catalyst" -> 2;
                        case "sculk" -> 10;
                        default -> 1;
                    };
                    sample = extras[i].equals("potion")
                        ? class_1844.method_57400(item, class_1847.field_8992) // Strong Regeneration
                        : new class_1799(item, count);
                }
                boolean ancientEquipment = table.equals("ancient_city")
                    && (extras[i].equals("diamond_hoe") || extras[i].equals("diamond_leggings"));
                if (ancientEquipment) {
                    boolean hoe = extras[i].equals("diamond_hoe");
                    if (sample.method_7936() != (hoe ? 1561 : 495)) {
                        throw new IllegalStateException("unexpected Ancient City equipment durability");
                    }
                    if (hoe) sample.method_7974(241);
                    var registry = world.method_30349().method_46762(class_7924.field_41265);
                    var first = registry.method_46747(class_5321.method_29179(class_7924.field_41265,
                        class_2960.method_60654(hoe ? "minecraft:efficiency" : "minecraft:protection")));
                    var second = registry.method_46747(class_5321.method_29179(class_7924.field_41265,
                        class_2960.method_60654(hoe ? "minecraft:fortune" : "minecraft:unbreaking")));
                    var applied = new class_9304.class_9305(class_9304.field_49385);
                    applied.method_57547(first, hoe ? 5 : 4);
                    applied.method_57547(second, 3);
                    class_1890.method_57530(sample, applied.method_57549().method_58449(!hoe));
                }
                if (table.equals("end_city_treasure") && i < 12) {
                    var durability = switch (extras[i]) {
                        case "diamond_sword", "diamond_shovel" -> 1561;
                        case "diamond_helmet" -> 363;
                        case "diamond_chestplate" -> 528;
                        case "diamond_leggings" -> 495;
                        case "diamond_boots" -> 429;
                        case "iron_sword", "iron_shovel" -> 250;
                        case "iron_helmet" -> 165;
                        case "iron_chestplate" -> 240;
                        case "iron_leggings" -> 225;
                        case "iron_boots" -> 195;
                        default -> throw new IllegalStateException("unexpected End City equipment");
                    };
                    if (sample.method_7936() != durability) {
                        throw new IllegalStateException("unexpected End City durability for " + id);
                    }
                    sample.method_7974(durability - 11);
                    var group = i % 6;
                    var names = new String[][]{
                        {"sharpness", "looting"}, {"aqua_affinity", "respiration"},
                        {"protection", "unbreaking"}, {"fire_protection", "mending"},
                        {"feather_falling", "depth_strider"}, {"efficiency", "silk_touch"}
                    };
                    var levels = new int[][]{{4, 3}, {1, 3}, {4, 3}, {3, 1}, {4, 3}, {5, 1}};
                    var registry = world.method_30349().method_46762(class_7924.field_41265);
                    var applied = new class_9304.class_9305(class_9304.field_49385);
                    for (int enchant = 0; enchant < 2; enchant++) {
                        var entry = registry.method_46747(class_5321.method_29179(class_7924.field_41265,
                            class_2960.method_60654("minecraft:" + names[group][enchant])));
                        applied.method_57547(entry, levels[group][enchant]);
                    }
                    class_1890.method_57530(sample, applied.method_57549().method_58449(i >= 6));
                    if (Boolean.getBoolean("lootr.fixture.armor_trims")) {
                        switch (i) {
                            case 1 -> armorTrim(world, sample, "quartz", "spire", true);
                            case 2 -> armorTrim(world, sample, "diamond", "ward", false);
                            case 7 -> armorTrim(world, sample, "gold", "coast", false);
                            case 8 -> armorTrim(world, sample, "emerald", "silence", true);
                        }
                    }
                }
                if (table.equals("ruined_portal") && i < 9) {
                    var durability = new int[]{32, 32, 32, 32, 32, 91, 112, 77, 105}[i];
                    if (sample.method_7936() != durability) {
                        throw new IllegalStateException("unexpected ruined portal durability for " + id);
                    }
                    sample.method_7974(durability - 3);
                    var names = new String[][]{
                        {"sharpness", "looting"}, {"smite", "efficiency"}, {"efficiency", "fortune"},
                        {"efficiency", "silk_touch"}, {"mending", "unbreaking"},
                        {"feather_falling", "frost_walker"}, {"protection", "thorns"},
                        {"aqua_affinity", "respiration"}, {"fire_protection", "mending"}
                    };
                    var levels = new int[][]{
                        {4, 3}, {5, 4}, {5, 3}, {5, 1}, {1, 3}, {4, 2}, {4, 3}, {1, 3}, {3, 1}
                    };
                    var registry = world.method_30349().method_46762(class_7924.field_41265);
                    var applied = new class_9304.class_9305(class_9304.field_49385);
                    for (int enchant = 0; enchant < 2; enchant++) {
                        var entry = registry.method_46747(class_5321.method_29179(class_7924.field_41265,
                            class_2960.method_60654("minecraft:" + names[i][enchant])));
                        applied.method_57547(entry, levels[i][enchant]);
                    }
                    class_1890.method_57530(sample, applied.method_57549().method_58449(i % 2 != 0));
                }
                var stackCap = (table.equals("ancient_city") && !extras[i].equals("potion") && !ancientEquipment)
                    || (table.equals("trial_chambers/entrance") && !extras[i].equals("wooden_axe"))
                    || (table.equals("village/village_fisher") && !extras[i].equals("water_bucket"))
                    || extras[i].equals("tipped_arrow")
                    || (boundCompass && extras[i].equals("compass")) ? 64 : count;
                if (table.equals("village/village_snowy_house")) {
                    stackCap = switch (extras[i]) {
                        case "beetroot_soup" -> 1;
                        case "snowball" -> 16;
                        default -> 64;
                    };
                }
                if (table.equals("village/village_shepherd")) {
                    stackCap = extras[i].equals("shears") ? 1 : 64;
                    if (extras[i].equals("shears")) {
                        if (sample.method_7936() != 238) {
                            throw new IllegalStateException("unexpected source shears durability");
                        }
                        sample.method_7974(97);
                    }
                }
                if (table.equals("village/village_mason") || table.equals("village/village_butcher")) {
                    stackCap = 64;
                }
                if (table.equals("jungle_temple")) {
                    stackCap = extras[i].equals("saddle") || extras[i].endsWith("_horse_armor") ? 1 : 64;
                }
                if (table.equals("bastion_treasure") || table.equals("bastion_hoglin_stable")) {
                    var sword = extras[i].equals("diamond_sword");
                    var axe = extras[i].equals("golden_axe");
                    stackCap = sword || axe || extras[i].equals("saddle") ? 1 : 64;
                    if (sword || axe) {
                        if (sample.method_7936() != (sword ? 1561 : 32)) {
                            throw new IllegalStateException("unexpected Bastion weapon durability: " + id);
                        }
                        if (sword) sample.method_7974(125);
                        var enchantment = world.method_30349().method_46762(class_7924.field_41265)
                            .method_46747(class_5321.method_29179(class_7924.field_41265,
                                class_2960.method_60654(sword ? "minecraft:sharpness" : "minecraft:efficiency")));
                        var gearEnchantments = new class_9304.class_9305(class_9304.field_49385);
                        gearEnchantments.method_57547(enchantment, 4);
                        class_1890.method_57530(sample, gearEnchantments.method_57549());
                    }
                }
                if (table.equals("trial_chambers/intersection")) {
                    stackCap = switch (extras[i]) {
                        case "cake", "diamond_axe", "diamond_pickaxe" -> 1;
                        default -> 64;
                    };
                    if (extras[i].equals("diamond_axe") || extras[i].equals("diamond_pickaxe")) {
                        if (sample.method_7936() != 1561) {
                            throw new IllegalStateException("unexpected Trial Intersection durability: " + id);
                        }
                        sample.method_7974(extras[i].equals("diamond_axe") ? 1000 : 900);
                    }
                }
                if (table.equals("trial_chambers/intersection_barrel")) {
                    stackCap = switch (extras[i]) {
                        case "bucket" -> 16;
                        case "diamond", "compass", "bamboo_planks", "baked_potato" -> 64;
                        default -> 1;
                    };
                    var damage = switch (extras[i]) {
                        case "diamond_axe" -> 1000;
                        case "diamond_pickaxe" -> 900;
                        case "golden_axe" -> 19;
                        case "golden_pickaxe" -> 18;
                        default -> 0;
                    };
                    if (damage != 0) {
                        var durability = extras[i].startsWith("diamond_") ? 1561 : 32;
                        if (sample.method_7936() != durability) {
                            throw new IllegalStateException("unexpected Trial Intersection durability: " + id);
                        }
                        sample.method_7974(damage);
                    }
                    if (extras[i].equals("diamond_axe")) {
                        var sharpness = world.method_30349().method_46762(class_7924.field_41265)
                            .method_46747(class_5321.method_29179(class_7924.field_41265,
                                class_2960.method_60654("minecraft:sharpness")));
                        var axe = new class_9304.class_9305(class_9304.field_49385);
                        axe.method_57547(sharpness, 5);
                        class_1890.method_57530(sample, axe.method_57549());
                    }
                }
                if (table.equals("woodland_mansion")) {
                    stackCap = switch (extras[i]) {
                        case "chainmail_chestplate", "diamond_chestplate", "diamond_hoe",
                            "music_disc_13", "music_disc_cat" -> 1;
                        default -> 64;
                    };
                    if (extras[i].equals("chainmail_chestplate")) {
                        if (sample.method_7936() != 240) {
                            throw new IllegalStateException("unexpected chainmail chestplate durability");
                        }
                        sample.method_7974(97);
                        var protection = world.method_30349().method_46762(class_7924.field_41265)
                            .method_46747(class_5321.method_29179(class_7924.field_41265,
                                class_2960.method_60654("minecraft:protection")));
                        var chestplateEnchantments = new class_9304.class_9305(class_9304.field_49385);
                        chestplateEnchantments.method_57547(protection, 4);
                        class_1890.method_57530(sample, chestplateEnchantments.method_57549());
                        armorTrim(world, sample, "copper", "vex", true);
                    }
                }
                if (sample.method_7960() || sample.method_7914() != stackCap
                    || sample.method_7947() != count) {
                    throw new IllegalStateException("unexpected source item or stack cap: " + id);
                }
                if (table.equals("trial_chambers/corridor")) {
                    var damage = switch (extras[i]) {
                        case "iron_axe" -> 124;
                        case "stone_axe" -> 88;
                        case "stone_pickaxe" -> 109;
                        default -> 0;
                    };
                    if (damage != 0) {
                        var expectedDurability = extras[i].equals("iron_axe") ? 250 : 131;
                        if (sample.method_7936() != expectedDurability) {
                            throw new IllegalStateException("unexpected source durability: " + id);
                        }
                        sample.method_7974(damage);
                    }
                    if (extras[i].equals("iron_axe")) {
                        var sharpness = world.method_30349().method_46762(class_7924.field_41265)
                            .method_46747(class_5321.method_29179(class_7924.field_41265,
                                class_2960.method_60654("minecraft:sharpness")));
                        var axe = new class_9304.class_9305(class_9304.field_49385);
                        axe.method_57547(sharpness, 4);
                        class_1890.method_57530(sample, axe.method_57549().method_58449(false));
                    }
                }
                if (extras[i].equals("suspicious_stew")) {
                    sample.method_57379(class_9334.field_49652, new class_9298(List.of(
                        new class_9298.class_8751(class_1294.field_5899, 240))));
                }
                if (table.equals("shipwreck_supply") && extras[i].startsWith("leather_")) {
                    var name = switch (extras[i]) {
                        case "leather_helmet" -> "aqua_affinity";
                        case "leather_chestplate" -> "thorns";
                        case "leather_leggings" -> "projectile_protection";
                        case "leather_boots" -> "feather_falling";
                        default -> throw new IllegalArgumentException("not a supported fixture armor item");
                    };
                    var level = switch (name) {
                        case "aqua_affinity" -> 1;
                        case "thorns" -> 3;
                        default -> 4;
                    };
                    var enchantment = world.method_30349().method_46762(class_7924.field_41265)
                        .method_46747(class_5321.method_29179(class_7924.field_41265,
                            class_2960.method_60654("minecraft:" + name)));
                    var armor = new class_9304.class_9305(class_9304.field_49385);
                    armor.method_57547(enchantment, level);
                    class_1890.method_57530(sample, armor.method_57549().method_58449(!name.equals("thorns")));
                }
                if (extras[i].equals("fishing_rod")) {
                    var bigRuin = table.equals("underwater_ruin_big");
                    var enchantment = world.method_30349().method_46762(class_7924.field_41265)
                        .method_46747(class_5321.method_29179(class_7924.field_41265,
                            class_2960.method_60654(bigRuin ? "minecraft:luck_of_the_sea" : "minecraft:lure")));
                    var rod = new class_9304.class_9305(class_9304.field_49385);
                    rod.method_57547(enchantment, bigRuin ? 3 : 2);
                    class_1890.method_57530(sample, rod.method_57549().method_58449(!bigRuin));
                }
                if (extras[i].equals("iron_pickaxe")) {
                    if (sample.method_7936() != 250) {
                        throw new IllegalStateException("unexpected source iron pickaxe durability");
                    }
                    sample.method_7974(249);
                    sample.method_57379(class_9334.field_49631, class_2561.method_43470("Rail survey — Δ"));
                    var wornEnchantments = new class_9304.class_9305(class_9304.field_49385);
                    wornEnchantments.method_57547(efficiency, 2);
                    class_1890.method_57530(sample, wornEnchantments.method_57549().method_58449(false));
                }
                inventory.method_5447(10 + i, sample);
            }
        });
        var withUnclaimedEntity = Boolean.getBoolean("lootr.fixture.unclaimed_entity");
        if (withUnclaimedEntity) {
            // Keep both carts in the loaded chunk but above the GameTest structure,
            // whose entities are removed when Java shuts down the test.
            var cart = new LootrChestMinecartEntity(world,
                saved.method_10263() + 0.5, saved.method_10264() + 16.0, saved.method_10260() + 0.5);
            var ordinary = new class_1694(world,
                saved.method_10263() + 0.5, saved.method_10264() + 18.0, saved.method_10260() + 0.5);
            cart.method_5875(true);
            ordinary.method_5875(true);
            ordinary.method_5447(0, new class_1799(class_1802.field_8620, 2));
            cart.method_7562(class_5321.method_29179(class_7924.field_50079,
                class_2960.method_60654("minecraft:chests/" + table)), -4000000000L);
            if (!world.method_8649(cart) || !world.method_8649(ordinary)) {
                throw new IllegalStateException("could not add both disposable minecarts");
            }
            // Deliberately do not create a claim or call the personal inventory API on this entity.
        }
        // The next cell must be in the same chunk even at an arbitrary test origin.
        if (world == overworld) {
            var relative = new class_2338((saved.method_10263() & 15) == 15 ? 0 : 2, 2, 1);
            test.method_35984(relative, class_2246.field_10034);
        } else {
            world.method_8501(neighbor, class_2246.field_10034.method_9564());
        }
        var ordinary = (class_2595)world.method_8321(neighbor);
        ordinary.method_5447(3, new class_1799(class_1802.field_8620, 2));
        if (Boolean.getBoolean("lootr.fixture.reference_inventory")) {
            // Use the real custom-chest implementation on stocked vanilla
            // storage. Keep the table-backed holder beside it as a control.
            if (!CommandLootr.convertToCustom(neighbor, world, System.out::println,
                    world.method_30349())) {
                throw new IllegalStateException("Java custom-chest did not convert fixture");
            }
            var reference = (ILootrBlockEntity)world.method_8321(neighbor);
            if (!reference.isInfoReferenceInventory()
                || reference.getInfoReferenceInventory().get(3).method_7947() != 2
                || reference.getInfoUUID().equals(holder.getInfoUUID())) {
                throw new IllegalStateException("Java custom-chest did not preserve the reference");
            }
            LootrAPI.getData(reference).markChanged();
            // Exercise one spent owner's Java claim without changing the
            // source template. Refusing must not depend on every claim being absent.
            var claim = LootrAPI.getData(reference).createInventory(reference, emptyOwner,
                (container, player, inventory) ->
                    inventory.method_5447(3, new class_1799(class_1802.field_8620, 2)));
            claim.method_5434(3, 2);
        }

        if (Boolean.getBoolean("lootr.fixture.timers")) {
            // Write the real upstream bucket format against the Overworld clock.
            // A zero delay is a due record, not the -1 cleared-timer marker.
            NewTickingData.getRefreshData().setCompletesIn(server, holder.getInfoUUID(), 1200);
            NewTickingData.getDecayData().setCompletesIn(server, holder.getInfoUUID(), 0);
        }
        Runnable complete = () -> {
            server.method_39218(true, true, true);
            System.out.printf("LOOTR_FIXTURE_POS=%d,%d,%d%n",
                saved.method_10263(), saved.method_10264(), saved.method_10260());
            System.out.printf("LOOTR_FIXTURE_DIMENSION=%s%n", holder.getInfoDimension().method_29177());
            test.method_36036();
        };
        // Let the entity chunk finish its asynchronous load before asking Java to save it.
        if (withUnclaimedEntity) test.method_36003(20, complete);
        else complete.run();
    }
    private static class_9307 patternedLayers(class_3218 world) {
        var patterns = world.method_30349().method_46762(class_7924.field_41252);
        var stripe = patterns.method_46747(class_5321.method_29179(
            class_7924.field_41252, class_2960.method_60654("minecraft:stripe_middle")));
        var guster = patterns.method_46747(class_5321.method_29179(
            class_7924.field_41252, class_2960.method_60654("minecraft:guster")));
        return new class_9307.class_3750()
            .method_16376(stripe, class_1767.field_7952)
            .method_16376(guster, class_1767.field_7964)
            .method_16376(stripe, class_1767.field_7966)
            .method_57573();
    }

    private static class_1799 packedShulker(String boxId) {
        var packed = new class_1799(class_7923.field_41178.method_10223(
            class_2960.method_60654(boxId)), 1);
        var payload = new java.util.ArrayList<>(java.util.Collections.nCopies(27,
            class_1799.field_8037));
        payload.set(0, new class_1799(class_7923.field_41178.method_10223(
            class_2960.method_60654("minecraft:emerald")), 13));
        payload.set(8, new class_1799(class_7923.field_41178.method_10223(
            class_2960.method_60654("minecraft:ender_pearl")), 16));
        payload.set(26, new class_1799(class_7923.field_41178.method_10223(
            class_2960.method_60654("minecraft:apple")), 1));
        packed.method_57379(class_9334.field_49622, class_9288.method_57493(payload));
        if (packed.method_7914() != 1) {
            throw new IllegalStateException("unexpected shulker stack limit");
        }
        return packed;
    }

}
