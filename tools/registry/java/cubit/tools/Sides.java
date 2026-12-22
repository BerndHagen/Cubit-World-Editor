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
 * Prints what each block state is to the blocks beside it that join, as the
 * game's own code computes it at the origin of an empty level: a number in
 * hexadecimal, its bits from the lowest
 *
 *   0-4   a sturdy face to the north, east, south, west, up
 *   5-9   as the block above a wall: its underside covers the wall's post,
 *         and its arm to the north, east, south, west
 *   10    redstone passes into it (a conductor)
 *   11    it gives a redstone signal
 *   12    nothing joins it, however sturdy (leaves, pumpkins, shulker boxes)
 *   13    fire catches on it
 *
 *   java -cp tools:client.jar:libs cubit.tools.Sides client.jar [mappings.txt]
 */
public final class Sides {
    private Sides() {}

    public static void main(String[] args) throws Exception {
        if (args.length > 1) readMappings(args[1]);
        PrintStream out = gameOutput();
        bootstrap();
        Object level = staticField(cls("net.minecraft.world.level.EmptyBlockGetter"), "INSTANCE");
        Object origin = staticField(cls("net.minecraft.core.BlockPos"), "ZERO");
        Class<?> blockClass = cls("net.minecraft.world.level.block.Block");
        Object fire = staticField(cls("net.minecraft.world.level.block.Blocks"), "FIRE");
        Class<?> directions = cls("net.minecraft.core.Direction");
        Object[] faces = {
            staticField(directions, "NORTH"), staticField(directions, "EAST"), staticField(directions, "SOUTH"),
            staticField(directions, "WEST"), staticField(directions, "UP")
        };
        Object down = staticField(directions, "DOWN");
        Object onlySecond = staticField(cls("net.minecraft.world.phys.shapes.BooleanOp"), "ONLY_SECOND");
        Class<?> shapes = cls("net.minecraft.world.phys.shapes.Shapes");
        // WallBlock's own test shapes, in sixteenths: the post, then each arm.
        double[][] tests = {{7, 7, 9, 9}, {7, 0, 9, 9}, {7, 7, 16, 9}, {7, 7, 9, 16}, {0, 7, 9, 9}};
        Object[] covers = new Object[tests.length];
        for (int i = 0; i < tests.length; i++) {
            double[] t = tests[i];
            covers[i] = call(shapes, null, "box", t[0] / 16, 0.0, t[1] / 16, t[2] / 16, 1.0, t[3] / 16);
        }
        for (Object block : (Iterable<?>) blockRegistry()) {
            Object definition = call(block.getClass(), block, "getStateDefinition");
            for (Object state : (Iterable<?>) call(definition.getClass(), definition, "getPossibleStates")) {
                int bits = 0;
                for (int i = 0; i < faces.length; i++) {
                    if ((Boolean) call(state.getClass(), state, "isFaceSturdy", level, origin, faces[i])) bits |= 1 << i;
                }
                Object shape = call(state.getClass(), state, "getCollisionShape", level, origin);
                Object under = call(shape.getClass(), shape, "getFaceShape", down);
                for (int i = 0; i < covers.length; i++) {
                    if (!(Boolean) call(shapes, null, "joinIsNotEmpty", under, covers[i], onlySecond)) bits |= 1 << (5 + i);
                }
                if ((Boolean) call(state.getClass(), state, "isRedstoneConductor", level, origin)) bits |= 1 << 10;
                if ((Boolean) call(state.getClass(), state, "isSignalSource")) bits |= 1 << 11;
                if ((Boolean) call(blockClass, null, "isExceptionForConnection", state)) bits |= 1 << 12;
                if ((Boolean) call(fire.getClass(), fire, "canBurn", state)) bits |= 1 << 13;
                out.println(Collision.name(state) + " " + Integer.toHexString(bits));
            }
        }
        out.flush();
        System.exit(0);
    }
}
