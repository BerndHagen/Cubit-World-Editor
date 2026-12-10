package cubit.tools;

import static cubit.tools.Game.bootstrap;
import static cubit.tools.Game.call;
import static cubit.tools.Game.cls;
import static cubit.tools.Game.gameOutput;
import static cubit.tools.Game.readMappings;
import static cubit.tools.Game.staticField;
import static cubit.tools.Game.tryCls;
import static cubit.tools.Game.tryStaticField;

import java.io.PrintStream;
import java.util.Map;

/**
 * Prints the game's rules with the group the game's Edit Game Rules screen
 * puts each in, one a line: the id as the world stores it, a tab, the
 * group's name (none when the version has no groups), a tab, the default
 * as the rule writes it (empty where the game's code would not say), a tab,
 * its key in the game's language files.
 *
 * Since 1.21.11 rules are a registry (BuiltInRegistries.GAME_RULE) whose
 * entries know their category; before, GameRules.GAME_RULE_TYPES maps each
 * key, which knows its id and category, to its type.
 *
 *   java -cp tools:client.jar:libs cubit.tools.GameRules client.jar [mappings.txt]
 */
public final class GameRules {
    private GameRules() {}

    public static void main(String[] args) throws Exception {
        if (args.length > 1) readMappings(args[1]);
        PrintStream out = gameOutput();
        bootstrap();
        int n = 0;
        Class<?> builtIn = tryCls("net.minecraft.core.registries.BuiltInRegistries");
        Object registry = builtIn == null ? null : tryStaticField(builtIn, "GAME_RULE");
        if (registry != null) {
            for (Object rule : (Iterable<?>) registry) {
                Object key = call(registry.getClass(), registry, "getKey", rule);
                Object dflt = null;
                try {
                    dflt = call(rule.getClass(), rule, "defaultValue");
                } catch (NoSuchMethodException e) {
                    // left to the world's own value
                }
                // The language key; the rule names in the game's language files keep the names before 1.21.11.
                String lang = "";
                for (String getter : new String[] {"getDescriptionId", "descriptionId"}) {
                    try {
                        lang = String.valueOf(call(rule.getClass(), rule, getter));
                        break;
                    } catch (NoSuchMethodException e) {
                        // the next
                    }
                }
                out.println(key + "\t" + group(call(rule.getClass(), rule, "category")) + "\t" + (dflt == null ? "" : dflt) + "\t" + lang);
                n++;
            }
        } else {
            Class<?> rules = tryCls("net.minecraft.world.level.GameRules");
            Map<?, ?> types = (Map<?, ?>) staticField(rules, "GAME_RULE_TYPES");
            for (Map.Entry<?, ?> entry : types.entrySet()) {
                Object key = entry.getKey();
                Object id = call(key.getClass(), key, "getId");
                String dflt = "";
                try {
                    Object type = entry.getValue();
                    Object value = call(type.getClass(), type, "createRule");
                    dflt = String.valueOf(call(value.getClass(), value, "serialize"));
                } catch (Exception e) {
                    // left to the world's own value
                }
                Object category = null;
                try {
                    category = call(key.getClass(), key, "getCategory");
                } catch (NoSuchMethodException e) {
                    // Versions before rule groups.
                }
                out.println(id + "\t" + group(category) + "\t" + dflt + "\tgamerule." + id);
                n++;
            }
        }
        System.err.println(n + " rules");
        out.flush();
        System.exit(0);
    }

    /** A category's name: an enum constant's, or the key a record or class gives. */
    static String group(Object category) throws Exception {
        if (category == null) return "";
        if (category instanceof Enum) return ((Enum<?>) category).name().toLowerCase();
        for (String getter : new String[] {"getDescriptionId", "id", "getId"}) {
            try {
                return String.valueOf(call(category.getClass(), category, getter));
            } catch (NoSuchMethodException e) {
                // the next
            }
        }
        return category.toString();
    }
}
