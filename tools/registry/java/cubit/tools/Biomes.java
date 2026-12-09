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
 * Prints the game's biomes, one a line: the numeric id the chunks of that
 * version store, a tab, the name. Before 1.16 the biomes are in
 * Registry.BIOME, from 1.16 in BuiltinRegistries.BIOME; from 1.18 chunks
 * store names, and the ids printed are only the registry's order.
 *
 *   java -cp tools:client.jar:server-libs cubit.tools.Biomes client.jar [mappings.txt]
 */
public final class Biomes {
    private Biomes() {}

    public static void main(String[] args) throws Exception {
        if (args.length > 1) readMappings(args[1]);
        PrintStream out = gameOutput();
        bootstrap();
        Class<?> builtin = tryCls("net.minecraft.data.BuiltinRegistries");
        Object registry = builtin != null ? staticField(builtin, "BIOME") : staticField(cls("net.minecraft.core.Registry"), "BIOME");
        List<String> lines = new ArrayList<>();
        for (Object biome : (Iterable<?>) registry) {
            Object id = call(registry.getClass(), registry, "getId", biome);
            Object key = call(registry.getClass(), registry, "getKey", biome);
            lines.add(id + "\t" + key);
        }
        for (String line : lines) out.println(line);
        System.err.println(lines.size() + " biomes");
        out.flush();
        System.exit(0);
    }
}
