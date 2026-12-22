// Values of WorldEdit's own noise classes, for the tests of cubit-noise: the
// same calls its expression functions make.
//
//   java -cp <worldedit-bukkit.jar and its libraries> tools/noise/Judge.java > crates/cubit-noise/data/worldedit.tsv
import com.sk89q.worldedit.math.Vector3;
import com.sk89q.worldedit.math.noise.*;
import java.util.Random;

public class Judge {
    static String bits(double v) { return Long.toHexString(Double.doubleToLongBits(v)); }

    public static void main(String[] args) {
        StringBuilder out = new StringBuilder("# Made by tools/noise/Judge.java with WorldEdit 7.4.6: function, seed, x, y, z, frequency,\n"
            + "# octaves, persistence, result; doubles as their bits.\n");
        Random r = new Random(26);
        for (int i = 0; i < 1200; i++) {
            // Near, across the world, whole blocks, and beyond an integer's range.
            double span = new double[] {3, 200, 3e7, 5e9}[i / 3 % 4];
            double[] p = new double[3];
            for (int k = 0; k < 3; k++) {
                p[k] = (r.nextDouble() * 2 - 1) * span;
                if (i / 12 % 3 == 0) p[k] = Math.rint(p[k]);
            }
            int seed = i % 5 == 0 ? r.nextInt() : r.nextInt(2000) - 1000;
            double frequency = i % 7 == 0 ? 1 : i % 41 == 0 ? Double.POSITIVE_INFINITY : r.nextDouble() * 2 - 0.2;
            int octaves = i % 11 == 0 ? 30 : 1 + r.nextInt(8);
            double persistence = r.nextDouble() * 1.4;
            Vector3 at = Vector3.at(p[0], p[1], p[2]);
            String name;
            double v;
            switch (i % 3) {
                case 0 -> {
                    PerlinNoise n = new PerlinNoise();
                    n.setSeed(seed); n.setFrequency(frequency); n.setOctaveCount(octaves); n.setPersistence(persistence);
                    name = "perlin"; v = n.noise(at);
                }
                case 1 -> {
                    RidgedMultiFractalNoise n = new RidgedMultiFractalNoise();
                    n.setSeed(seed); n.setFrequency(frequency); n.setOctaveCount(octaves);
                    name = "ridgedmulti"; v = n.noise(at);
                }
                default -> {
                    VoronoiNoise n = new VoronoiNoise();
                    n.setSeed(seed); n.setFrequency(frequency);
                    name = "voronoi"; v = n.noise(at);
                }
            }
            out.append(String.join("\t", name, "" + seed, bits(p[0]), bits(p[1]), bits(p[2]), bits(frequency), "" + octaves, bits(persistence), bits(v))).append('\n');
        }
        System.out.print(out);
    }
}
