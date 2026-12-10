package cubit.tools;

import static cubit.tools.Game.bootstrap;
import static cubit.tools.Game.call;
import static cubit.tools.Game.cls;
import static cubit.tools.Game.gameOutput;
import static cubit.tools.Game.readMappings;
import static cubit.tools.Game.staticField;
import static cubit.tools.Game.tryCls;

import java.io.PrintStream;
import java.lang.reflect.Constructor;

/**
 * Prints the game's items, one a line: the id, a tab, the most a stack of
 * it holds as the game's code says (ItemStack.getMaxStackSize of a new
 * stack, which every version has: the item's own before 1.20.5, its
 * max_stack_size component since), a tab, how much damage it takes
 * before it breaks (getMaxDamage of a new stack: 0 for an item that does
 * not wear), a tab, its key in the game's language files.
 *
 *   java -cp tools:client.jar:libs cubit.tools.Items client.jar [mappings.txt]
 */
public final class Items {
    private Items() {}

    public static void main(String[] args) throws Exception {
        if (args.length > 1) readMappings(args[1]);
        PrintStream out = gameOutput();
        bootstrap();
        Class<?> builtIn = tryCls("net.minecraft.core.registries.BuiltInRegistries");
        Object registry = builtIn != null ? staticField(builtIn, "ITEM") : staticField(cls("net.minecraft.core.Registry"), "ITEM");
        Class<?> stackClass = cls("net.minecraft.world.item.ItemStack");
        int n = 0;
        for (Object item : (Iterable<?>) registry) {
            Object key = call(registry.getClass(), registry, "getKey", item);
            Object stack = newStack(stackClass, item);
            Object max = call(stackClass, stack, "getMaxStackSize");
            Object damage = call(stackClass, stack, "getMaxDamage");
            Object lang = call(item.getClass(), item, "getDescriptionId");
            out.println(key + "\t" + max + "\t" + damage + "\t" + lang);
            n++;
        }
        System.err.println(n + " items");
        out.flush();
        System.exit(0);
    }

    /** A stack of one of `item`: the constructor taking the item (ItemLike since 1.13). */
    static Object newStack(Class<?> stackClass, Object item) throws Exception {
        for (Constructor<?> c : stackClass.getConstructors()) {
            Class<?>[] types = c.getParameterTypes();
            if (types.length == 1 && types[0].isInstance(item)) return c.newInstance(item);
        }
        throw new NoSuchMethodException("ItemStack(" + item.getClass() + ")");
    }
}
