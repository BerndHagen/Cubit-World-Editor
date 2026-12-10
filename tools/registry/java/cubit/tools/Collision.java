package cubit.tools;

import static cubit.tools.Game.blockRegistry;
import static cubit.tools.Game.bootstrap;
import static cubit.tools.Game.call;
import static cubit.tools.Game.cls;
import static cubit.tools.Game.gameOutput;
import static cubit.tools.Game.readMappings;
import static cubit.tools.Game.staticField;

import java.io.PrintStream;

/**
 * Prints every block state's collision as the game's own code computes it:
 * the state's collision shape at the origin of an empty level, with no
 * entity, as blocks are walked into. One state a line:
 *
 *   minecraft:oak_fence_gate[facing=north,in_wall=false,open=true,powered=false] none 0
 *
 * "none" when nothing stops movement, "full" for a whole cube, "partial"
 * for anything else, then the shape's top in sixteenths (16 for a full
 * block, 8 for a bottom slab, 24 for a fence).
 *
 *   java -cp tools:client.jar:libs cubit.tools.Collision client.jar [mappings.txt]
 */
public final class Collision {
    private Collision() {}

    public static void main(String[] args) throws Exception {
        if (args.length > 1) readMappings(args[1]);
        PrintStream out = gameOutput();
        bootstrap();
        Object level = staticField(cls("net.minecraft.world.level.EmptyBlockGetter"), "INSTANCE");
        Object origin = staticField(cls("net.minecraft.core.BlockPos"), "ZERO");
        Class<?> blockClass = cls("net.minecraft.world.level.block.Block");
        Object yAxis = staticField(cls("net.minecraft.core.Direction$Axis"), "Y");
        int states = 0;
        for (Object block : (Iterable<?>) blockRegistry()) {
            Object definition = call(block.getClass(), block, "getStateDefinition");
            for (Object state : (Iterable<?>) call(definition.getClass(), definition, "getPossibleStates")) {
                Object shape = call(state.getClass(), state, "getCollisionShape", level, origin);
                boolean empty = (Boolean) call(shape.getClass(), shape, "isEmpty");
                String kind;
                long top = 0;
                if (empty) {
                    kind = "none";
                } else {
                    boolean full = (Boolean) call(blockClass, null, "isShapeFullBlock", shape);
                    kind = full ? "full" : "partial";
                    top = Math.round((Double) call(shape.getClass(), shape, "max", yAxis) * 16);
                }
                out.println(name(state) + " " + kind + " " + top);
                states++;
            }
        }
        System.err.println(states + " states");
        out.flush();
        System.exit(0);
    }

    /** "Block{minecraft:oak_door}[facing=north,...]" as "minecraft:oak_door[facing=north,...]". */
    static String name(Object state) {
        String s = state.toString();
        int open = s.indexOf('{');
        int close = s.indexOf('}');
        return s.substring(open + 1, close) + s.substring(close + 1);
    }
}
