package cubit.tools;

import static cubit.tools.Game.*;

import java.io.PrintStream;
import java.util.Collection;

/**
 * Prints, for every state of every block, what the game's own code makes of
 * it when a structure is turned or mirrored: BlockState.rotate with each
 * Rotation, and BlockState.mirror with each Mirror. Run like CreativeTabs:
 *
 *   java -cp <client.jar>;<libraries> cubit.tools.Transforms <client.jar> [client_mappings.txt]
 *
 * One line per state, tab-separated: the state, then clockwise 90, 180,
 * counterclockwise 90 (seen from above), then mirrored left-right (north
 * and south swap) and front-back (east and west swap). States are written
 * as the game's BlockState.toString does: Block{id}[key=value,...].
 */
public final class Transforms {
    public static void main(String[] args) throws Exception {
        if (args.length > 1) readMappings(args[1]);
        PrintStream out = gameOutput();
        bootstrap();
        Class<?> rotation = cls("net.minecraft.world.level.block.Rotation");
        Class<?> mirror = cls("net.minecraft.world.level.block.Mirror");
        Object[] turns = {staticField(rotation, "CLOCKWISE_90"), staticField(rotation, "CLOCKWISE_180"), staticField(rotation, "COUNTERCLOCKWISE_90")};
        Object[] flips = {staticField(mirror, "LEFT_RIGHT"), staticField(mirror, "FRONT_BACK")};
        Object registry = blockRegistry();
        java.util.Iterator<?> blocks = ((Iterable<?>) registry).iterator();
        int states = 0;
        while (blocks.hasNext()) {
            Object block = blocks.next();
            Object definition = call(block.getClass(), block, "getStateDefinition");
            for (Object state : (Collection<?>) call(definition.getClass(), definition, "getPossibleStates")) {
                StringBuilder line = new StringBuilder(String.valueOf(state));
                for (Object turn : turns) line.append('\t').append(call(state.getClass(), state, "rotate", turn));
                for (Object flip : flips) line.append('\t').append(call(state.getClass(), state, "mirror", flip));
                out.println(line);
                states++;
            }
        }
        System.err.println(states + " states");
        out.flush();
        System.exit(0);
    }
}
