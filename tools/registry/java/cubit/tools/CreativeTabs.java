package cubit.tools;

import static cubit.tools.Game.*;

import java.io.BufferedReader;
import java.io.FileInputStream;
import java.io.InputStreamReader;
import java.io.PrintStream;
import java.lang.reflect.Array;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Collection;
import java.util.HashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * Prints the blocks of the creative inventory's tabs, in the order the game
 * shows them, by running the game's own code that fills the tabs. Run with
 * the client jar and its libraries on the class path:
 *
 *   java -cp <client.jar>;<libraries> cubit.tools.CreativeTabs <client.jar> [client_mappings.txt]
 *
 * Without a mappings file the jar must be unobfuscated (26.1 on). Names are
 * Mojang's official ones; the mappings turn them into the jar's.
 *
 * Output, on standard output: "tab <id> <name>" for each tab, then one
 * block id per line. Only items that place a block are listed, each block
 * once per tab. Since 1.19.3 the tabs come from CreativeModeTabs, with every
 * feature flag on and operator items shown; before, from CreativeModeTab.TABS
 * and each tab's fillItemList, leaving out search, hotbar and inventory.
 */
public final class CreativeTabs {
    public static void main(String[] args) throws Exception {
        String clientJar = args[0];
        if (args.length > 1) readMappings(args[1]);
        // Log4j and the game print to standard output; keep it for the table.
        PrintStream out = gameOutput();
        bootstrap();

        Class<?> blockItem = cls("net.minecraft.world.item.BlockItem");
        Object blockRegistry = blockRegistry();
        Class<?> tabsClass = tryCls("net.minecraft.world.item.CreativeModeTabs");
        List<Object[]> tabs = new ArrayList<>();
        if (tabsClass != null) {
            Object flags = allFlags();
            Object lookup = null;
            Class<?> vanilla = tryCls("net.minecraft.data.registries.VanillaRegistries");
            for (String name : new String[] {"createWorldLookup", "createLookup"}) {
                if (lookup == null && vanilla != null && findStatic(vanilla, name) != null) lookup = call(vanilla, null, name);
            }
            // Tags, as the game's data pack gives them: the paintings shown use one.
            bindTags(lookup, clientJar);
            if (lookup != null) lookup = tagAware(lookup);
            // Since 26.1 items get their components from the registries, as the
            // game's component report binds them.
            Object initializers = tryStaticField(cls("net.minecraft.core.registries.BuiltInRegistries"), "DATA_COMPONENT_INITIALIZERS");
            if (initializers != null) {
                for (Object pending : (List<?>) call(initializers.getClass(), initializers, "build", lookup)) {
                    call(pending.getClass(), pending, "apply");
                }
            }
            Method rebuild = findStatic(tabsClass, "tryRebuildTabContents");
            if (rebuild.getParameterCount() == 3) rebuild.invoke(null, flags, true, lookup);
            else rebuild.invoke(null, flags, true);
            Class<?> type = cls("net.minecraft.world.item.CreativeModeTab$Type");
            Object category = staticField(type, "CATEGORY");
            Object tabRegistry = tryStaticField(cls("net.minecraft.core.registries.BuiltInRegistries"), "CREATIVE_MODE_TAB");
            for (Object tab : (List<?>) call(tabsClass, null, "allTabs")) {
                if (call(tab.getClass(), tab, "getType") != category) continue;
                String id = tabRegistry != null ? String.valueOf(call(tabRegistry.getClass(), tabRegistry, "getKey", tab)) : null;
                String name = string(call(tab.getClass(), tab, "getDisplayName"));
                tabs.add(new Object[] {id != null ? id : "minecraft:" + slug(name), name, call(tab.getClass(), tab, "getDisplayItems")});
            }
        } else {
            Class<?> tabClass = cls("net.minecraft.world.item.CreativeModeTab");
            Object all = staticField(tabClass, "TABS");
            Set<Object> skip = new java.util.HashSet<>();
            for (String name : new String[] {"TAB_SEARCH", "TAB_HOTBAR", "TAB_INVENTORY"}) skip.add(staticField(tabClass, name));
            Class<?> listClass = cls("net.minecraft.core.NonNullList");
            for (int i = 0; i < Array.getLength(all); i++) {
                Object tab = Array.get(all, i);
                if (tab == null || skip.contains(tab)) continue;
                Object list = call(listClass, null, "create");
                call(tabClass, tab, "fillItemList", list);
                String folder = String.valueOf(call(tabClass, tab, "getRecipeFolderName"));
                String name;
                try {
                    name = string(call(tabClass, tab, "getDisplayName"));
                } catch (NoSuchMethodException e) {
                    // Before 1.16 a tab has its language key only.
                    name = english(clientJar, "itemGroup." + call(tabClass, tab, "getLangId"));
                }
                tabs.add(new Object[] {"minecraft:" + snake(folder), name, list});
            }
        }
        for (Object[] tab : tabs) {
            out.println("tab " + tab[0] + " " + tab[1]);
            Set<String> seen = new LinkedHashSet<>();
            for (Object stack : (Collection<?>) tab[2]) {
                Object item = call(stack.getClass(), stack, "getItem");
                if (!blockItem.isInstance(item)) continue;
                Object block = call(blockItem, item, "getBlock");
                seen.add(String.valueOf(call(blockRegistry.getClass(), blockRegistry, "getKey", block)));
            }
            for (String id : seen) out.println(id);
        }
        out.flush();
        System.exit(0);
    }

    /**
     * Binds every tag of the jar's data pack to the elements of each
     * registry, in the lookup and the built-in registries, as a server's
     * reload does: tag files list ids and other tags (#id), resolved here.
     */
    private static void bindTags(Object lookup, String clientJar) throws Exception {
        // tags/<dir> -> tag id -> raw values
        Map<String, Map<String, List<String>>> files = new HashMap<>();
        java.util.regex.Pattern path = java.util.regex.Pattern.compile("data/([^/]+)/tags/(.+)/([^/]+)\\.json");
        try (java.util.zip.ZipFile zip = new java.util.zip.ZipFile(clientJar)) {
            for (java.util.Enumeration<? extends java.util.zip.ZipEntry> e = zip.entries(); e.hasMoreElements();) {
                java.util.zip.ZipEntry entry = e.nextElement();
                java.util.regex.Matcher m = path.matcher(entry.getName());
                if (!m.matches()) continue;
                // A tag in a subfolder keeps it: tags/block/mineable/axe.json is mineable/axe.
                String rest = m.group(2);
                String dir = rest.contains("/") ? rest.substring(0, rest.indexOf('/')) : rest;
                String sub = rest.contains("/") ? rest.substring(rest.indexOf('/') + 1) + "/" : "";
                byte[] bytes = readAll(zip.getInputStream(entry));
                files.computeIfAbsent(dir, k -> new HashMap<>()).put(m.group(1) + ":" + sub + m.group(3), tagValues(new String(bytes, StandardCharsets.UTF_8)));
            }
        }
        Class<?> registries = cls("net.minecraft.core.registries.Registries");
        Object builtIn = staticField(cls("net.minecraft.core.registries.BuiltInRegistries"), "REGISTRY");
        Class<?> resourceKey = cls("net.minecraft.resources.ResourceKey");
        for (Field f : registries.getDeclaredFields()) {
            if (!Modifier.isStatic(f.getModifiers()) || !resourceKey.isAssignableFrom(f.getType())) continue;
            f.setAccessible(true);
            Object key = f.get(null);
            String registryPath = String.valueOf(key).replaceFirst("^.* / [^:]+:", "").replaceFirst("]$", "");
            Map<String, List<String>> tags = files.get(registryPath);
            if (tags == null) tags = files.get(registryPath + "s");
            if (tags == null) tags = new HashMap<>();
            List<Object> sources = new ArrayList<>();
            if (lookup != null) {
                Object found = call(lookup.getClass(), lookup, "lookup", key);
                if (found instanceof java.util.Optional && ((java.util.Optional<?>) found).isPresent()) sources.add(((java.util.Optional<?>) found).get());
            }
            Object registry = getRegistry(builtIn, key);
            if (registry != null) sources.add(registry);
            for (Object source : sources) bindAll(source, key, tags);
        }
    }

    /**
     * The lookup, answering tag queries with the elements whose bound tags
     * hold the tag. A lookup built from the game's registry bootstrap, as
     * the data generator makes, refuses them; a server's has them from its
     * data pack, which is what bindTags reads.
     */
    private static Object tagAware(Object target) throws Exception {
        Class<?> tagKey = cls("net.minecraft.tags.TagKey");
        Class<?> named = cls("net.minecraft.core.HolderSet$Named");
        Class<?> registryLookup = cls("net.minecraft.core.HolderLookup$RegistryLookup");
        List<Class<?>> faces = new ArrayList<>(new LinkedHashSet<>(allInterfaces(target.getClass())));
        return java.lang.reflect.Proxy.newProxyInstance(CreativeTabs.class.getClassLoader(), faces.toArray(new Class<?>[0]), (proxy, method, args) -> {
            if (args != null && args.length == 1 && tagKey.isInstance(args[0]) && registryLookup.isInstance(target)) {
                Object set = tagSet(target, args[0], named);
                return method.getReturnType() == java.util.Optional.class ? java.util.Optional.of(set) : set;
            }
            Object result;
            try {
                method.setAccessible(true);
                result = method.invoke(target, args);
            } catch (java.lang.reflect.InvocationTargetException e) {
                throw e.getCause();
            }
            if (result instanceof java.util.Optional && ((java.util.Optional<?>) result).isPresent() && registryLookup.isInstance(((java.util.Optional<?>) result).get())) {
                return java.util.Optional.of(tagAware(((java.util.Optional<?>) result).get()));
            }
            if (registryLookup.isInstance(result) && result != target) return tagAware(result);
            return result;
        });
    }

    /** A registry's or registry lookup's holders: listElements, or before 1.21 a registry's holders. */
    private static java.util.Iterator<?> elements(Object source) throws Exception {
        try {
            return ((java.util.stream.Stream<?>) call(source.getClass(), source, "listElements")).iterator();
        } catch (NoSuchMethodException e) {
            return ((java.util.stream.Stream<?>) call(source.getClass(), source, "holders")).iterator();
        }
    }

    /** The registry's elements that hold the tag, as the game's named holder set. */
    private static Object tagSet(Object registry, Object tag, Class<?> named) throws Exception {
        List<Object> holders = new ArrayList<>();
        java.util.Iterator<?> it = elements(registry);
        while (it.hasNext()) {
            Object holder = it.next();
            if (Boolean.TRUE.equals(call(holder.getClass(), holder, "is", tag))) holders.add(holder);
        }
        java.lang.reflect.Constructor<?> make = named.getDeclaredConstructors()[0];
        make.setAccessible(true);
        Object set = make.newInstance(registry, tag);
        call(named, set, "bind", holders);
        return set;
    }

    private static Object getRegistry(Object builtIn, Object key) throws Exception {
        for (String name : new String[] {"getValue", "get"}) {
            try {
                Object v = call(builtIn.getClass(), builtIn, name, key);
                if (v instanceof java.util.Optional) v = ((java.util.Optional<?>) v).orElse(null);
                if (v != null && !(v instanceof java.util.Optional)) return v;
            } catch (NoSuchMethodException e) {
                // the next name
            }
        }
        return null;
    }

    private static void bindAll(Object source, Object registryKey, Map<String, List<String>> tags) throws Exception {
        // Element id -> the tags that hold it, resolving nested tags.
        Map<String, Set<String>> holding = new HashMap<>();
        for (String tag : tags.keySet()) {
            for (String id : resolve(tag, tags, new java.util.HashSet<>())) holding.computeIfAbsent(id, k -> new LinkedHashSet<>()).add(tag);
        }
        Class<?> tagKey = cls("net.minecraft.tags.TagKey");
        java.util.Iterator<?> it = elements(source);
        while (it.hasNext()) {
            Object holder = it.next();
            String id = String.valueOf(call(holder.getClass(), holder, "key")).replaceFirst("^.* / ", "").replaceFirst("]$", "");
            List<Object> keys = new ArrayList<>();
            for (String tag : holding.getOrDefault(id, new LinkedHashSet<>())) keys.add(call(tagKey, null, "create", registryKey, identifier(tag)));
            call(holder.getClass(), holder, "bindTags", keys);
        }
    }

    private static Set<String> resolve(String tag, Map<String, List<String>> tags, Set<String> visiting) {
        Set<String> out = new LinkedHashSet<>();
        if (!visiting.add(tag)) return out;
        for (String v : tags.getOrDefault(tag, new ArrayList<>())) {
            if (v.startsWith("#")) out.addAll(resolve(v.substring(1), tags, visiting));
            else out.add(v);
        }
        return out;
    }

    /** The values of a tag file: ids and #tags, with or without namespace, plain or as {"id": ...}. */
    private static List<String> tagValues(String json) {
        List<String> out = new ArrayList<>();
        java.util.regex.Matcher array = java.util.regex.Pattern.compile("\"values\"\\s*:\\s*\\[(.*?)\\]", java.util.regex.Pattern.DOTALL).matcher(json);
        if (!array.find()) return out;
        String body = array.group(1).replaceAll("\\{[^}]*\"id\"\\s*:\\s*\"([^\"]+)\"[^}]*\\}", "\"$1\"");
        java.util.regex.Matcher str = java.util.regex.Pattern.compile("\"([^\"]+)\"").matcher(body);
        while (str.find()) {
            String v = str.group(1);
            boolean isTag = v.startsWith("#");
            String id = isTag ? v.substring(1) : v;
            if (!id.contains(":")) id = "minecraft:" + id;
            out.add(isTag ? "#" + id : id);
        }
        return out;
    }

    private static Object identifier(String id) throws Exception {
        Class<?> c = tryCls("net.minecraft.resources.Identifier");
        if (c == null) c = cls("net.minecraft.resources.ResourceLocation");
        if (findStatic(c, "parse") != null) return call(c, null, "parse", id);
        return c.getConstructor(String.class).newInstance(id);
    }

    /** A text of the game's English language file in the jar. */
    private static String english(String clientJar, String key) throws Exception {
        try (java.util.zip.ZipFile zip = new java.util.zip.ZipFile(clientJar)) {
            java.util.zip.ZipEntry entry = zip.getEntry("assets/minecraft/lang/en_us.json");
            String json = new String(readAll(zip.getInputStream(entry)), StandardCharsets.UTF_8);
            java.util.regex.Matcher m = java.util.regex.Pattern.compile("\"" + java.util.regex.Pattern.quote(key) + "\"\\s*:\\s*\"([^\"]*)\"").matcher(json);
            if (!m.find()) throw new IllegalStateException("no " + key + " in en_us.json");
            return m.group(1);
        }
    }

    private static Object allFlags() throws Exception {
        Object registry = staticField(cls("net.minecraft.world.flag.FeatureFlags"), "REGISTRY");
        return call(registry.getClass(), registry, "allFlags");
    }

    /** A chat component as English text: the game's language is English after bootstrap. */
    private static String string(Object component) throws Exception {
        Class<?> c = cls("net.minecraft.network.chat.Component");
        return String.valueOf(call(c, component, "getString"));
    }

    private static String slug(String name) {
        return name.toLowerCase().replaceAll("[^a-z0-9]+", "_").replaceAll("^_|_$", "");
    }

    /** buildingBlocks -> building_blocks. */
    private static String snake(String camel) {
        return camel.replaceAll("([a-z])([A-Z])", "$1_$2").toLowerCase();
    }

}
