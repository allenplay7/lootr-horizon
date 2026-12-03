package test.lootrfixture;

import java.util.UUID;
import net.fabricmc.fabric.api.gametest.v1.FabricGameTest;
import net.minecraft.class_1799;
import net.minecraft.class_1802;
import net.minecraft.class_1890;
import net.minecraft.class_1893;
import net.minecraft.class_2246;
import net.minecraft.class_2338;
import net.minecraft.class_2595;
import net.minecraft.class_2960;
import net.minecraft.class_4516;
import net.minecraft.class_5321;
import net.minecraft.class_6302;
import net.minecraft.class_7924;
import net.minecraft.class_9304;
import noobanidus.mods.lootr.common.api.LootrAPI;
import noobanidus.mods.lootr.common.api.data.NewTickingData;
import noobanidus.mods.lootr.common.api.registry.LootrRegistry;
import noobanidus.mods.lootr.common.block.entity.LootrChestBlockEntity;

/**
 * Compiled against Fabric's 1.21.1 intermediary names, so no Gradle workspace
 * or developer mapping build is required. Writes a disposable GameTest world.
 */
public final class JavaLootrFixture implements FabricGameTest {
    @class_6302(method_35936 = FabricGameTest.EMPTY_STRUCTURE)
    public void claims(class_4516 test) {
        var pos = new class_2338(1, 2, 1);
        test.method_35984(pos, LootrRegistry.getChestBlock());
        var chest = (LootrChestBlockEntity)test.method_36014(pos);
        chest.method_54867(class_5321.method_29179(class_7924.field_50079,
            class_2960.method_60654("minecraft:chests/simple_dungeon")), -4000000000L);
        var data = LootrAPI.getData(chest);
        var emptyOwner = UUID.fromString(System.getProperty("lootr.fixture.empty"));
        var stockedOwner = UUID.fromString(System.getProperty("lootr.fixture.stocked"));
        if (emptyOwner.equals(stockedOwner)) throw new IllegalArgumentException("fixture owners must differ");
        var emptied = data.createInventory(chest, emptyOwner, (holder, player, inventory) ->
            inventory.method_5447(0, new class_1799(class_1802.field_8620)));
        emptied.method_5434(0, 1); // Remove the only item through the Lootr inventory API.
        data.createInventory(chest, stockedOwner, (holder, player, inventory) -> {
            var stack = new class_1799(class_1802.field_8377);
            stack.method_7974(37);
            inventory.method_5447(7, stack);
            inventory.method_5447(8, new class_1799(class_1802.field_8550, 16));
            var book = new class_1799(class_1802.field_8598);
            var efficiency = test.method_35943().method_30349().method_46762(class_7924.field_41265)
                .method_46747(class_1893.field_9131);
            var enchantments = new class_9304.class_9305(class_9304.field_49385);
            enchantments.method_57547(efficiency, 3);
            class_1890.method_57530(book, enchantments.method_57549().method_58449(false));
            inventory.method_5447(9, book);
        });
        var saved = test.method_36052(pos);
        // The next cell must be in the same chunk even at an arbitrary test origin.
        var neighbor = new class_2338((saved.method_10263() & 15) == 15 ? 0 : 2, 2, 1);
        test.method_35984(neighbor, class_2246.field_10034);
        var ordinary = (class_2595)test.method_36014(neighbor);
        ordinary.method_5447(3, new class_1799(class_1802.field_8620, 2));
        var server = test.method_35943().method_8503();
        if (Boolean.getBoolean("lootr.fixture.timers")) {
            // Write the real upstream bucket format against the Overworld clock.
            // A zero delay is a due record, not the -1 cleared-timer marker.
            NewTickingData.getRefreshData().setCompletesIn(server, chest.getInfoUUID(), 1200);
            NewTickingData.getDecayData().setCompletesIn(server, chest.getInfoUUID(), 0);
        }
        server.method_39218(true, true, true);
        System.out.printf("LOOTR_FIXTURE_POS=%d,%d,%d%n",
            saved.method_10263(), saved.method_10264(), saved.method_10260());
        test.method_36036();
    }
}
