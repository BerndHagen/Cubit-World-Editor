package cubit.tools;

import static cubit.tools.Game.bootstrap;
import static cubit.tools.Game.call;
import static cubit.tools.Game.cls;
import static cubit.tools.Game.gameOutput;
import static cubit.tools.Game.readMappings;
import static cubit.tools.Game.staticField;
import static cubit.tools.Game.tryCls;

import java.io.PrintStream;
import java.util.ArrayList;
import java.util.List;

/**
 * Prints the game's enchantments as its code has them, before 1.21 made
 * them data: one a line, the id, a tab, the highest level the game gives
 * (Enchantment.getMaxLevel), a tab, its key in the game's language files, a
 * tab, the enchantments it cannot be combined with (isCompatibleWith, asked
 * both ways), comma separated, a tab, the items it can be put on
 * (canEnchant of a new stack of each item, which is what /enchant and the
 * anvil ask), comma separated. In 1.20.5 and 1.20.6 an enchantment names
 * its items by a tag (getSupportedItems), bound only when the game loads its data:
 * that column is then the tag, `#minecraft:enchantable/...`, for
 * enchantments.mjs to resolve from the jar.
 *
 *   java -cp tools:client.jar:libs cubit.tools.Enchantments client.jar [mappings.txt]
 */
public final class Enchantments {
    private Enchantments() {}

    public static void main(String[] args) throws Exception {
        if (args.length > 1) readMappings(args[1]);
        PrintStream out = gameOutput();
        bootstrap();
        Class<?> builtIn = tryCls("net.minecraft.core.registries.BuiltInRegistries");
        Class<?> registries = builtIn != null ? builtIn : cls("net.minecraft.core.Registry");
        Object enchantmentRegistry = staticField(registries, "ENCHANTMENT");
        Object itemRegistry = staticField(registries, "ITEM");
        Class<?> stackClass = cls("net.minecraft.world.item.ItemStack");
        Class<?> enchantmentClass = cls("net.minecraft.world.item.enchantment.Enchantment");

        List<Object> enchantments = new ArrayList<>();
        for (Object e : (Iterable<?>) enchantmentRegistry) enchantments.add(e);
        List<Object> itemKeys = new ArrayList<>();
        List<Object> stacks = new ArrayList<>();
        for (Object item : (Iterable<?>) itemRegistry) {
            Object key = call(itemRegistry.getClass(), itemRegistry, "getKey", item);
            if ("minecraft:air".equals(String.valueOf(key))) continue;
            itemKeys.add(key);
            stacks.add(Items.newStack(stackClass, item));
        }

        for (Object e : enchantments) {
            Object key = call(enchantmentRegistry.getClass(), enchantmentRegistry, "getKey", e);
            Object max = call(enchantmentClass, e, "getMaxLevel");
            Object lang = call(enchantmentClass, e, "getDescriptionId");
            StringBuilder exclusive = new StringBuilder();
            for (Object other : enchantments) {
                if (other == e) continue;
                boolean one = (Boolean) call(enchantmentClass, e, "isCompatibleWith", other);
                boolean two = (Boolean) call(enchantmentClass, other, "isCompatibleWith", e);
                if (one && two) continue;
                if (exclusive.length() > 0) exclusive.append(',');
                exclusive.append(call(enchantmentRegistry.getClass(), enchantmentRegistry, "getKey", other));
            }
            StringBuilder items = new StringBuilder();
            Object tag = supportedTag(enchantmentClass, e);
            if (tag != null) items.append('#').append(tag);
            for (int i = 0; tag == null && i < stacks.size(); i++) {
                if (!(Boolean) call(enchantmentClass, e, "canEnchant", stacks.get(i))) continue;
                if (items.length() > 0) items.append(',');
                items.append(itemKeys.get(i));
            }
            out.println(key + "\t" + max + "\t" + lang + "\t" + exclusive + "\t" + items);
        }
        System.err.println(enchantments.size() + " enchantments");
        out.flush();
        System.exit(0);
    }

    /** The tag naming the items of an enchantment of 1.20.5 or 1.20.6 (getSupportedItems), else null. */
    static Object supportedTag(Class<?> enchantmentClass, Object e) throws Exception {
        Object tagKey;
        try {
            tagKey = call(enchantmentClass, e, "getSupportedItems");
        } catch (NoSuchMethodException none) {
            return null;
        }
        return call(tagKey.getClass(), tagKey, "location");
    }
}
