package cubit.tools;

import static cubit.tools.Game.bootstrap;
import static cubit.tools.Game.call;
import static cubit.tools.Game.cls;
import static cubit.tools.Game.gameOutput;
import static cubit.tools.Game.readMappings;
import static cubit.tools.Game.staticField;
import static cubit.tools.Game.tryCls;

import java.io.PrintStream;

/**
 * Prints the game's entity types, one a line: the id, a tab, whether it is
 * a living entity (one with default attributes: DefaultAttributes.hasSupplier,
 * 1.16 on), a tab, its most health by default (the max_health base value of
 * those attributes; - for one not living), a tab, whether /summon makes it
 * (EntityType.canSummon), a tab, its key in the game's language files.
 *
 *   java -cp tools:client.jar:libs cubit.tools.Entities client.jar [mappings.txt]
 */
public final class Entities {
    private Entities() {}

    public static void main(String[] args) throws Exception {
        if (args.length > 1) readMappings(args[1]);
        PrintStream out = gameOutput();
        bootstrap();
        Class<?> builtIn = tryCls("net.minecraft.core.registries.BuiltInRegistries");
        Object registry = builtIn != null ? staticField(builtIn, "ENTITY_TYPE") : staticField(cls("net.minecraft.core.Registry"), "ENTITY_TYPE");
        Class<?> defaults = cls("net.minecraft.world.entity.ai.attributes.DefaultAttributes");
        Object maxHealth = staticField(cls("net.minecraft.world.entity.ai.attributes.Attributes"), "MAX_HEALTH");
        int n = 0;
        for (Object type : (Iterable<?>) registry) {
            Object key = call(registry.getClass(), registry, "getKey", type);
            boolean living = (Boolean) call(defaults, null, "hasSupplier", type);
            String health = "-";
            if (living) {
                Object supplier = call(defaults, null, "getSupplier", type);
                health = String.valueOf(call(supplier.getClass(), supplier, "getBaseValue", maxHealth));
            }
            Object summon = call(type.getClass(), type, "canSummon");
            Object lang = call(type.getClass(), type, "getDescriptionId");
            out.println(key + "\t" + (living ? 1 : 0) + "\t" + health + "\t" + (Boolean.TRUE.equals(summon) ? 1 : 0) + "\t" + lang);
            n++;
        }
        System.err.println(n + " entity types");
        out.flush();
        System.exit(0);
    }
}
