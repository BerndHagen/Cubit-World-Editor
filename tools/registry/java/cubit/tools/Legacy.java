package cubit.tools;

import static cubit.tools.Game.bootstrap;
import static cubit.tools.Game.call;
import static cubit.tools.Game.cls;
import static cubit.tools.Game.gameOutput;
import static cubit.tools.Game.readMappings;
import static cubit.tools.Game.staticField;

import java.io.PrintStream;
import java.util.BitSet;
import java.util.Collection;
import java.util.Map;
import java.util.TreeMap;

/**
 * Prints the tables the game's DataFixer flattens pre-1.13 data with, as its
 * own classes hold them, one entry a line, tab-separated:
 *
 *   block    <id * 16 + meta>  <state>          BlockStateData.getTag, all 4096
 *   fix      <block id>                          ChunkPalettedStorageFix: ids fixed by block entity or neighbour
 *   virtual  <block id>                          ids whose shape follows the neighbours
 *   single   <field>  <state>                    PUMPKIN, SNOWY_GRASS, UPPER_SUNFLOWER, ...
 *   map      <field>  <key>  <state>             FLOWER_POT_MAP, SKULL_MAP, DOOR_MAP, NOTE_BLOCK_MAP, BED_BLOCK_MAP, BANNER_BLOCK_MAP
 *   dye      <number>  <name>
 *   item     <number>  <name>                    ItemIdFix
 *   flatten  <name.damage>  <name>               ItemStackTheFlatteningFix.MAP
 *   ids      <name>                              ItemStackTheFlatteningFix.IDS (items it renames by damage)
 *   damage   <name>                              ItemStackTheFlatteningFix.DAMAGE_IDS (damage moves into the tag)
 *   entity   <old>  <new>                        EntityIdFix (1.11)
 *   blockentity  <old>  <new>                    BlockEntityIdFix (1.11)
 *   spawnegg <entity>  <item>                   ItemStackSpawnEggFix (1.13)
 *   enchantment  <number>  <name>                ItemStackEnchantmentNamesFix (1.13)
 *   painting <old>  <new>                        EntityPaintingMotiveFix (1.13)
 *   fallingblock <name>  <number>                EntityBlockStateFix (1.13): block names by old number
 *   shulkercolor <number>  <item>                ItemShulkerBoxColorFix
 *   nameable <block entity>                      BlockEntityCustomNameToComponentFix (1.13)
 *   renameentity|renameblock|renameitem <old> <new>  EntityTheRenameningFix (1.13, 1510)
 *
 * A state is the Dynamic's value as the game prints it.
 *
 *   java -cp tools:client.jar:libs cubit.tools.Legacy client.jar [mappings.txt]
 */
public final class Legacy {
    private Legacy() {}

    private static final String FIXES = "net.minecraft.util.datafix.fixes.";

    private static String value(Object dynamic) throws Exception {
        return String.valueOf(call(dynamic.getClass(), dynamic, "getValue"));
    }

    private static void pairs(PrintStream out, String kind, Object map) {
        for (Map.Entry<?, ?> e : new TreeMap<>((Map<?, ?>) map).entrySet()) out.println(kind + "\t" + e.getKey() + "\t" + e.getValue());
    }

    public static void main(String[] args) throws Exception {
        if (args.length > 1) readMappings(args[1]);
        PrintStream out = gameOutput();
        bootstrap();
        Class<?> data = cls(FIXES + "BlockStateData");
        for (int id = 0; id < 4096; id++) {
            out.println("block\t" + id + "\t" + value(call(data, null, "getTag", id)));
        }
        Class<?> constants = cls(FIXES + "ChunkPalettedStorageFix$MappingConstants");
        BitSet fix = (BitSet) staticField(constants, "FIX");
        for (int i = fix.nextSetBit(0); i >= 0; i = fix.nextSetBit(i + 1)) out.println("fix\t" + i);
        BitSet virtual = (BitSet) staticField(constants, "VIRTUAL");
        for (int i = virtual.nextSetBit(0); i >= 0; i = virtual.nextSetBit(i + 1)) out.println("virtual\t" + i);
        for (String f : new String[] {"PUMPKIN", "SNOWY_PODZOL", "SNOWY_GRASS", "SNOWY_MYCELIUM", "UPPER_SUNFLOWER", "UPPER_LILAC",
                "UPPER_TALL_GRASS", "UPPER_LARGE_FERN", "UPPER_ROSE_BUSH", "UPPER_PEONY", "AIR"}) {
            out.println("single\t" + f + "\t" + value(staticField(constants, f)));
        }
        for (String f : new String[] {"FLOWER_POT_MAP", "SKULL_MAP", "DOOR_MAP", "NOTE_BLOCK_MAP", "BED_BLOCK_MAP", "BANNER_BLOCK_MAP"}) {
            for (Map.Entry<?, ?> e : new TreeMap<>((Map<?, ?>) staticField(constants, f)).entrySet()) {
                out.println("map\t" + f + "\t" + e.getKey() + "\t" + value(e.getValue()));
            }
        }
        for (Map.Entry<?, ?> e : new TreeMap<>((Map<?, ?>) staticField(constants, "DYE_COLOR_MAP")).entrySet()) {
            out.println("dye\t" + e.getKey() + "\t" + e.getValue());
        }
        for (Map.Entry<?, ?> e : new TreeMap<>((Map<?, ?>) staticField(cls(FIXES + "ItemIdFix"), "ITEM_NAMES")).entrySet()) {
            out.println("item\t" + e.getKey() + "\t" + e.getValue());
        }
        Class<?> flattening = cls(FIXES + "ItemStackTheFlatteningFix");
        for (Map.Entry<?, ?> e : new TreeMap<>((Map<?, ?>) staticField(flattening, "MAP")).entrySet()) {
            out.println("flatten\t" + e.getKey() + "\t" + e.getValue());
        }
        for (Object id : new java.util.TreeSet<>((Collection<?>) staticField(flattening, "IDS"))) out.println("ids\t" + id);
        for (Object id : new java.util.TreeSet<>((Collection<?>) staticField(flattening, "DAMAGE_IDS"))) out.println("damage\t" + id);
        for (Map.Entry<?, ?> e : new TreeMap<>((Map<?, ?>) staticField(cls(FIXES + "EntityIdFix"), "ID_MAP")).entrySet()) {
            out.println("entity\t" + e.getKey() + "\t" + e.getValue());
        }
        for (Map.Entry<?, ?> e : new TreeMap<>((Map<?, ?>) staticField(cls(FIXES + "BlockEntityIdFix"), "ID_MAP")).entrySet()) {
            out.println("blockentity\t" + e.getKey() + "\t" + e.getValue());
        }
        pairs(out, "spawnegg", staticField(cls(FIXES + "ItemStackSpawnEggFix"), "MAP"));
        pairs(out, "enchantment", staticField(cls(FIXES + "ItemStackEnchantmentNamesFix"), "MAP"));
        pairs(out, "painting", staticField(cls(FIXES + "EntityPaintingMotiveFix"), "MAP"));
        pairs(out, "fallingblock", staticField(cls(FIXES + "EntityBlockStateFix"), "MAP"));
        String[] colors = (String[]) staticField(cls(FIXES + "ItemShulkerBoxColorFix"), "NAMES_BY_COLOR");
        for (int i = 0; i < colors.length; i++) out.println("shulkercolor\t" + i + "\t" + colors[i]);
        for (Object id : new java.util.TreeSet<>((Collection<?>) staticField(cls(FIXES + "BlockEntityCustomNameToComponentFix"), "NAMEABLE_BLOCK_ENTITIES"))) {
            out.println("nameable\t" + id);
        }
        Class<?> renames = cls(FIXES + "EntityTheRenameningFix");
        pairs(out, "renameentity", staticField(renames, "RENAMED_IDS"));
        pairs(out, "renameblock", staticField(renames, "RENAMED_BLOCKS"));
        pairs(out, "renameitem", staticField(renames, "RENAMED_ITEMS"));
        out.flush();
    }
}
