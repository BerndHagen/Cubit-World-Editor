package cubit.tools;

import static cubit.tools.Game.*;

import java.io.PrintStream;

/**
 * Prints each entity type's size as the game gives it, for the view's
 * outlines: "minecraft:zombie 0.6 1.95", width then height in blocks, from
 * EntityType.getDimensions() (fixed sizes; a slime's or a baby's change
 * with the entity, and the view scales those). Run as the other tools:
 *
 *   java -cp <client.jar>;<libraries> cubit.tools.EntitySizes <client.jar> [client_mappings.txt]
 */
public final class EntitySizes {
    public static void main(String[] args) throws Exception {
        if (args.length > 1) readMappings(args[1]);
        PrintStream out = gameOutput();
        bootstrap();
        Object registry = staticField(cls("net.minecraft.core.registries.BuiltInRegistries"), "ENTITY_TYPE");
        for (Object type : (Iterable<?>) registry) {
            Object key = call(registry.getClass(), registry, "getKey", type);
            Object dims = call(type.getClass(), type, "getDimensions");
            Object width = call(dims.getClass(), dims, "width");
            Object height = call(dims.getClass(), dims, "height");
            out.println(key + " " + width + " " + height);
        }
    }
}
