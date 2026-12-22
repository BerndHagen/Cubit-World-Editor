import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.FileDescriptor;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.PrintStream;
import java.nio.ByteBuffer;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.ConcurrentLinkedQueue;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.stream.IntStream;
import java.util.zip.Deflater;
import java.util.zip.DeflaterOutputStream;
import java.util.zip.GZIPInputStream;
import java.util.zip.InflaterInputStream;
import net.minecraft.SharedConstants;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.NbtAccounter;
import net.minecraft.nbt.NbtIo;
import net.minecraft.util.datafix.DataFixTypes;
import net.minecraft.util.datafix.DataFixers;

/**
 * Upgrades every chunk of a world, and since 1.17 its entity files, with the game's own DataFixer, as
 * Optimize World does, and writes them as a world of their own. A chunk the DataFixer fails on, over which Optimize World gives up the
 * whole world, is named and left out.
 */
public class WorldFix {
    /** Optimize World takes a chunk of before it to this version first, to look for its structures. */
    static final int STRUCTURES = 1493;
    static final int NOW;

    static {
        SharedConstants.tryDetectVersion();
        NOW = SharedConstants.getCurrentVersion().dataVersion().version();
    }

    static byte[] upgraded(byte[] region, int at, String dimension, boolean entities) throws IOException {
        ByteBuffer b = ByteBuffer.wrap(region);
        InputStream in = new ByteArrayInputStream(region, at + 5, b.getInt(at) - 1);
        in = region[at + 4] == 1 ? new GZIPInputStream(in) : region[at + 4] == 2 ? new InflaterInputStream(in) : in;
        CompoundTag tag = NbtIo.read(new DataInputStream(new ByteArrayInputStream(in.readAllBytes())), NbtAccounter.unlimitedHeap());
        var fixer = DataFixers.getDataFixer();
        CompoundTag context = new CompoundTag();
        context.putString("dimension", dimension);
        int version = tag.getIntOr("DataVersion", -1);
        if (entities) {
            tag = DataFixTypes.ENTITY_CHUNK.update(fixer, tag, version, NOW);
        } else {
            if (version < STRUCTURES) {
                tag.put("__context", context.copy());
                tag = DataFixTypes.CHUNK.update(fixer, tag, version, STRUCTURES);
                version = STRUCTURES;
            }
            tag.put("__context", context);
            tag = DataFixTypes.CHUNK.update(fixer, tag, version, NOW);
            tag.remove("__context");
        }
        tag.putInt("DataVersion", NOW);
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        try (DataOutputStream data = new DataOutputStream(new DeflaterOutputStream(out, new Deflater(1)))) {
            NbtIo.write(tag, data);
        }
        return out.toByteArray();
    }

    public static void main(String[] args) throws Exception {
        PrintStream answers = new PrintStream(new FileOutputStream(FileDescriptor.out));
        System.setOut(System.err);
        Path from = Path.of(args[0]);
        Path to = Path.of(args[1]);
        Files.createDirectories(to);
        Files.copy(from.resolve("level.dat"), to.resolve("level.dat"));
        AtomicInteger done = new AtomicInteger();
        AtomicInteger living = new AtomicInteger();
        ConcurrentLinkedQueue<String> failed = new ConcurrentLinkedQueue<>();
        List<String[]> folders = new ArrayList<>();
        for (String[] d : List.of(
                new String[] {"", "overworld"}, new String[] {"DIM-1/", "the_nether"}, new String[] {"DIM1/", "the_end"})) {
            for (String kind : List.of("region", "entities")) {
                folders.add(new String[] {d[0] + kind, "minecraft:" + d[1], kind});
                // Where 26.1 and later keep it.
                folders.add(new String[] {"dimensions/minecraft/" + d[1] + "/" + kind, "minecraft:" + d[1], kind});
            }
        }
        for (String[] d : folders) {
            if (!Files.isDirectory(from.resolve(d[0]))) continue;
            Files.createDirectories(to.resolve(d[0]));
            List<Path> files;
            try (var list = Files.list(from.resolve(d[0]))) {
                files = list.filter(p -> p.toString().endsWith(".mca")).toList();
            }
            for (Path file : files) {
                byte[] region = Files.readAllBytes(file);
                if (region.length < 8192) continue;
                ByteBuffer header = ByteBuffer.wrap(region);
                String[] name = file.getFileName().toString().split("\\.");
                byte[][] made = new byte[1024][];
                IntStream.range(0, 1024).parallel().forEach(i -> {
                    int at = (header.getInt(4 * i) >>> 8) * 4096;
                    if (at == 0) return;
                    try {
                        made[i] = upgraded(region, at, d[1], d[2].equals("entities"));
                        (d[2].equals("entities") ? living : done).incrementAndGet();
                    } catch (Exception | StackOverflowError e) {
                        int x = Integer.parseInt(name[1]) * 32 + (i & 31);
                        int z = Integer.parseInt(name[2]) * 32 + (i >> 5);
                        String why = e.toString();
                        failed.add(d[1] + " " + x + " " + z + "\t" + why.substring(0, Math.min(160, why.length())));
                    }
                });
                ByteArrayOutputStream body = new ByteArrayOutputStream();
                ByteBuffer head = ByteBuffer.allocate(8192);
                for (int i = 0; i < 1024; i++) {
                    if (made[i] == null) continue;
                    int sectors = (made[i].length + 5 + 4095) / 4096;
                    if (sectors > 255) {
                        failed.add(d[1] + " chunk " + i + " of " + file.getFileName() + "\tbeyond a region file's 1 MB");
                        continue;
                    }
                    head.putInt(4 * i, (2 + body.size() / 4096) << 8 | sectors);
                    body.write(ByteBuffer.allocate(5).putInt(made[i].length + 1).put((byte) 2).array());
                    body.write(made[i]);
                    body.write(new byte[sectors * 4096 - made[i].length - 5]);
                }
                try (var out = Files.newOutputStream(to.resolve(d[0]).resolve(file.getFileName()))) {
                    out.write(head.array());
                    body.writeTo(out);
                }
            }
        }
        failed.stream().sorted().forEach(f -> answers.println("the game fails on " + f));
        answers.println(done + " chunks upgraded, " + living + " of entities, " + failed.size() + " the game fails on");
        answers.flush();
        System.exit(0);
    }
}
