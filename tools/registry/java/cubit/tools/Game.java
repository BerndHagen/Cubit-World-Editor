package cubit.tools;

import java.io.BufferedReader;
import java.io.FileInputStream;
import java.io.InputStreamReader;
import java.io.PrintStream;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * Calls the game's code by its official (Mojang) names: on an obfuscated
 * jar through the version's client mappings (readMappings), on an
 * unobfuscated one (26.1 on) directly. Shared by the registry tools.
 */
final class Game {
    private Game() {}

    /** Official class name -> jar class name; and per official class, member name+descriptor -> jar name. */
    static final Map<String, String> classes = new HashMap<>();
    static final Map<String, Map<String, String>> members = new HashMap<>();
    /** Jar class name -> official name. */
    static final Map<String, String> official = new HashMap<>();
    /** Resolved methods by class, official name and argument classes. */
    static final Map<String, Method> methodCache = new HashMap<>();
    static boolean mapped;

    /** Standard output as it was at start, before the game's logging takes it over. */
    static final class FileOutputStreamHolder {
        final java.io.OutputStream out = new java.io.FileOutputStream(java.io.FileDescriptor.out);
    }

    static byte[] readAll(java.io.InputStream in) throws java.io.IOException {
        java.io.ByteArrayOutputStream out = new java.io.ByteArrayOutputStream();
        byte[] buf = new byte[8192];
        int n;
        while ((n = in.read(buf)) > 0) out.write(buf, 0, n);
        in.close();
        return out.toByteArray();
    }

    static Object blockRegistry() throws Exception {
        Class<?> builtIn = tryCls("net.minecraft.core.registries.BuiltInRegistries");
        if (builtIn != null) return staticField(builtIn, "BLOCK");
        return staticField(cls("net.minecraft.core.Registry"), "BLOCK");
    }

    // ----- names

    static void readMappings(String file) throws Exception {
        mapped = true;
        try (BufferedReader in = new BufferedReader(new InputStreamReader(new FileInputStream(file), StandardCharsets.UTF_8))) {
            String line;
            Map<String, String> current = null;
            while ((line = in.readLine()) != null) {
                if (line.startsWith("#") || line.isEmpty()) continue;
                if (!line.startsWith(" ")) {
                    // net.minecraft.Foo -> a:
                    String[] parts = line.substring(0, line.length() - 1).split(" -> ");
                    classes.put(parts[0], parts[1]);
                    official.put(parts[1], parts[0]);
                    current = new HashMap<>();
                    members.put(parts[0], current);
                } else if (current != null) {
                    // [1:2:]type name[(args)][:1:2] -> obf
                    String[] parts = line.trim().split(" -> ");
                    String left = parts[0].replaceFirst("^\\d+:\\d+:", "");
                    String sig = left.substring(left.indexOf(' ') + 1).replaceFirst(":\\d+:\\d+$", "");
                    current.put(sig, parts[1]);
                }
            }
        }
    }

    static String jarName(String official) {
        if (!mapped) return official;
        String n = classes.get(official);
        return n != null ? n : official;
    }

    /** The official name of a jar class, for looking up its members. */
    static String officialName(Class<?> c) {
        if (!mapped) return c.getName();
        String n = official.get(c.getName());
        return n != null ? n : c.getName();
    }

    static Class<?> cls(String official) throws ClassNotFoundException {
        return Class.forName(jarName(official));
    }

    static Class<?> tryCls(String official) {
        if (mapped && !classes.containsKey(official)) return null;
        try {
            return cls(official);
        } catch (ClassNotFoundException e) {
            return null;
        }
    }

    /** The jar names a member of class `c` or its supertypes has under the official `name`; fields match "name", methods "name(". */
    static Set<String> memberNames(Class<?> c, String name, boolean method) {
        Set<String> out = new LinkedHashSet<>();
        if (!mapped) {
            out.add(name);
            return out;
        }
        for (Class<?> k = c; k != null; k = k.getSuperclass()) collect(k, name, method, out);
        for (Class<?> i : allInterfaces(c)) collect(i, name, method, out);
        return out;
    }

    static void collect(Class<?> k, String name, boolean method, Set<String> out) {
        Map<String, String> m = members.get(officialName(k));
        if (m == null) return;
        for (Map.Entry<String, String> e : m.entrySet()) {
            String sig = e.getKey();
            if (method ? sig.startsWith(name + "(") : sig.equals(name)) out.add(e.getValue());
        }
    }

    static List<Class<?>> allInterfaces(Class<?> c) {
        List<Class<?>> out = new ArrayList<>();
        for (Class<?> k = c; k != null; k = k.getSuperclass()) {
            for (Class<?> i : k.getInterfaces()) {
                out.add(i);
                out.addAll(allInterfaces(i));
            }
        }
        return out;
    }

    static Method findStatic(Class<?> c, String name) {
        for (String jar : memberNames(c, name, true)) {
            for (Method m : c.getDeclaredMethods()) {
                if (m.getName().equals(jar) && Modifier.isStatic(m.getModifiers()) && sameMember(c, m, name)) {
                    m.setAccessible(true);
                    return m;
                }
            }
        }
        return null;
    }

    /** With mappings, whether method `m` of `c` really is the official `name` (obfuscated names repeat). */
    static boolean sameMember(Class<?> c, Method m, String name) {
        if (!mapped) return true;
        Map<String, String> ms = members.get(officialName(c));
        if (ms == null) return false;
        for (Map.Entry<String, String> e : ms.entrySet()) {
            String sig = e.getKey();
            if (!sig.startsWith(name + "(") || !e.getValue().equals(m.getName())) continue;
            String args = sig.substring(name.length() + 1, sig.length() - 1);
            String[] types = args.isEmpty() ? new String[0] : args.split(",");
            if (types.length != m.getParameterCount()) continue;
            boolean all = true;
            for (int i = 0; i < types.length; i++) all &= typeName(types[i]).equals(m.getParameterTypes()[i].getTypeName());
            if (all) return true;
        }
        return false;
    }

    static String typeName(String official) {
        String array = "";
        while (official.endsWith("[]")) {
            array += "[]";
            official = official.substring(0, official.length() - 2);
        }
        return jarName(official) + array;
    }

    /** Calls the method of `target` (or static, when null) with this official name and argument count. */
    static Object call(Class<?> c, Object target, String name, Object... args) throws Exception {
        StringBuilder key = new StringBuilder(c.getName()).append('#').append(name);
        for (Object a : args) key.append(',').append(a == null ? "null" : a.getClass().getName());
        Method cached = methodCache.get(key.toString());
        if (cached != null) {
            try {
                return cached.invoke(target, args);
            } catch (java.lang.reflect.InvocationTargetException e) {
                throw e;
            }
        }
        Object result = callUncached(c, target, name, key.toString(), args);
        return result;
    }

    private static Object callUncached(Class<?> c, Object target, String name, String key, Object... args) throws Exception {
        for (Class<?> k = c; k != null; k = k.getSuperclass()) {
            Object[] found = tryCall(k, target, name, key, args);
            if (found != null) return found[0];
        }
        for (Class<?> i : allInterfaces(c)) {
            Object[] found = tryCall(i, target, name, key, args);
            if (found != null) return found[0];
        }
        throw new NoSuchMethodException(c.getName() + " (" + officialName(c) + ")." + name + " with " + args.length + " arguments");
    }

    static Object[] tryCall(Class<?> k, Object target, String name, String key, Object[] args) throws Exception {
        Set<String> jar = mapped ? new LinkedHashSet<>() : memberNames(k, name, true);
        if (mapped) collect(k, name, true, jar);
        for (Method m : k.getDeclaredMethods()) {
            if (!jar.contains(m.getName()) || m.getParameterCount() != args.length) continue;
            if (mapped && !sameMember(k, m, name)) continue;
            if (!accepts(m.getParameterTypes(), args)) continue;
            m.setAccessible(true);
            methodCache.put(key, m);
            return new Object[] {m.invoke(target, args)};
        }
        return null;
    }

    static boolean accepts(Class<?>[] types, Object[] args) {
        for (int i = 0; i < types.length; i++) {
            if (args[i] == null) continue;
            Class<?> t = types[i].isPrimitive() ? box(types[i]) : types[i];
            if (!t.isInstance(args[i])) return false;
        }
        return true;
    }

    static Class<?> box(Class<?> p) {
        if (p == boolean.class) return Boolean.class;
        if (p == int.class) return Integer.class;
        return Object.class;
    }

    static Object staticField(Class<?> c, String name) throws Exception {
        Object v = tryStaticField(c, name);
        if (v == null) throw new NoSuchFieldException(c.getName() + " (" + officialName(c) + ")." + name);
        return v;
    }

    static Object tryStaticField(Class<?> c, String name) throws Exception {
        if (c == null) return null;
        for (String jar : memberNames(c, name, false)) {
            try {
                Field f = c.getDeclaredField(jar);
                if (!Modifier.isStatic(f.getModifiers())) continue;
                f.setAccessible(true);
                return f.get(null);
            } catch (NoSuchFieldException e) {
                // the next candidate
            }
        }
        return null;
    }

    /** Standard output, kept before the game's logging takes it over; the game's own output goes to standard error. */
    static PrintStream gameOutput() throws Exception {
        PrintStream out = new PrintStream(new FileOutputStreamHolder().out, true, "UTF-8");
        System.setOut(System.err);
        return out;
    }

    /** Detects the version and bootstraps the game's registries, as its own entry points do. */
    static void bootstrap() throws Exception {
        Method detect = findStatic(cls("net.minecraft.SharedConstants"), "tryDetectVersion");
        if (detect != null) detect.invoke(null);
        call(cls("net.minecraft.server.Bootstrap"), null, "bootStrap");
    }
}
