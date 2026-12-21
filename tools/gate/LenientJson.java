import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonParseException;
import com.google.gson.JsonParser;
import com.google.gson.JsonPrimitive;
import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.util.HexFormat;

/** What crates/cubit-json/examples/lenient.rs prints, from the game's Gson. */
public class LenientJson {
    static String hex(String s) {
        // A half of a character alone is what Rust writes for one.
        StringBuilder b = new StringBuilder();
        s.codePoints().forEach(c -> b.appendCodePoint(c >= 0xD800 && c < 0xE000 ? 0xFFFD : c));
        return HexFormat.of().formatHex(b.toString().getBytes(StandardCharsets.UTF_8));
    }

    static void show(JsonElement e, StringBuilder out) {
        if (e.isJsonNull()) {
            out.append('z');
        } else if (e instanceof JsonPrimitive p) {
            if (p.isBoolean()) out.append(p.getAsBoolean() ? 't' : 'f');
            else if (p.isNumber()) out.append('n').append(String.format("%016x", Double.doubleToLongBits(Double.parseDouble(p.getAsString()))));
            else out.append('s').append(hex(p.getAsString()));
        } else if (e instanceof JsonArray a) {
            out.append('[');
            for (JsonElement i : a) {
                show(i, out);
                out.append(',');
            }
            out.append(']');
        } else {
            out.append('{');
            for (var i : e.getAsJsonObject().entrySet()) {
                out.append(hex(i.getKey())).append(':');
                show(i.getValue(), out);
                out.append(',');
            }
            out.append('}');
        }
    }

    public static void main(String[] args) throws Exception {
        var in = new BufferedReader(new InputStreamReader(System.in, StandardCharsets.UTF_8));
        StringBuilder out = new StringBuilder();
        for (String line; (line = in.readLine()) != null; ) {
            try {
                StringBuilder one = new StringBuilder();
                show(JsonParser.parseString(new String(HexFormat.of().parseHex(line), StandardCharsets.UTF_8)), one);
                out.append(one);
            } catch (JsonParseException e) {
                out.append("refused");
            }
            out.append('\n');
        }
        System.out.print(out);
    }
}
