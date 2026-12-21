import com.mojang.datafixers.DSL;
import com.mojang.serialization.Dynamic;
import java.io.BufferedReader;
import java.io.FileOutputStream;
import java.io.FileDescriptor;
import java.io.InputStreamReader;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;
import java.util.HexFormat;
import java.util.TreeSet;
import net.minecraft.SharedConstants;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.ListTag;
import net.minecraft.nbt.NbtOps;
import net.minecraft.nbt.StringTag;
import net.minecraft.nbt.Tag;
import net.minecraft.nbt.TagParser;
import net.minecraft.util.datafix.DataFixers;
import net.minecraft.util.datafix.fixes.References;

/** What crates/cubit-datafix/examples/fix.rs prints, from the game's own DataFixer. */
public class DataFix {
    static void show(Tag t, StringBuilder out) {
        if (t instanceof CompoundTag c) {
            out.append('{');
            for (String k : new TreeSet<>(c.keySet())) {
                text(k, out);
                out.append(':');
                show(c.get(k), out);
                out.append(',');
            }
            out.append('}');
        } else if (t instanceof ListTag l) {
            out.append('[');
            for (int i = 0; i < l.size(); i++) {
                show(l.get(i), out);
                out.append(',');
            }
            out.append(']');
        } else if (t instanceof StringTag s) {
            text(s.value(), out);
        } else {
            out.append(t.getType().getName()).append(t);
        }
    }

    static void text(String s, StringBuilder out) {
        out.append('"');
        s.codePoints().forEach(c -> {
            if (c < 0x20 || c == '"' || c == '\\' || c > 0x7e) out.append("\\u{").append(Integer.toHexString(c)).append('}');
            else out.append((char) c);
        });
        out.append('"');
    }

    public static void main(String[] args) throws Exception {
        // The game's log goes to standard output; what this prints must stay apart from it.
        PrintStream answers = new PrintStream(new FileOutputStream(FileDescriptor.out), false, StandardCharsets.UTF_8);
        System.setOut(new PrintStream(System.err));
        SharedConstants.tryDetectVersion();
        SharedConstants.CHECK_DATA_FIXER_SCHEMA = false;
        var fixer = DataFixers.getDataFixer();
        int to = SharedConstants.getCurrentVersion().dataVersion().version();
        var in = new BufferedReader(new InputStreamReader(System.in, StandardCharsets.UTF_8));
        StringBuilder out = new StringBuilder();
        for (String line; (line = in.readLine()) != null; ) {
            String[] parts = line.split(" ");
            DSL.TypeReference type = parts[0].equals("item") ? References.ITEM_STACK : References.BLOCK_ENTITY;
            CompoundTag tag = TagParser.parseCompoundFully(new String(HexFormat.of().parseHex(parts[2]), StandardCharsets.UTF_8));
            try {
                show(fixer.update(type, new Dynamic<>(NbtOps.INSTANCE, tag), Integer.parseInt(parts[1]), to).getValue(), out);
            } catch (RuntimeException e) {
                out.append("refused");
            }
            out.append('\n');
        }
        answers.print(out);
        answers.flush();
        System.exit(0);
    }
}
