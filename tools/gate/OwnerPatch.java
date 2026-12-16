// Copies a server jar with one change: the server takes whoever joins for
// the owner of its world, as the game does in a world played alone. So the
// game's own code loads the host's data, which a dedicated server never asks
// for. Used by convert-players.mjs; the jar stays in the gate's folder.
//
//   java OwnerPatch.java <server jar> <class> <method> <argument> <new jar>
//
// The class and the method's one argument with `/` between packages. Needs Java 24 on.
import java.io.FileOutputStream;
import java.lang.classfile.ClassFile;
import java.lang.classfile.ClassTransform;
import java.lang.classfile.CodeModel;
import java.lang.classfile.MethodModel;
import java.nio.file.Path;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;
import java.util.zip.ZipOutputStream;

public class OwnerPatch {
    public static void main(String[] args) throws Exception {
        String type = args[1], name = args[2], descriptor = "(L" + args[3] + ";)Z";
        int[] changed = {0};
        try (ZipFile in = new ZipFile(Path.of(args[0]).toFile());
                ZipOutputStream out = new ZipOutputStream(new FileOutputStream(args[4]))) {
            for (var entries = in.entries(); entries.hasMoreElements();) {
                ZipEntry entry = entries.nextElement();
                // The jar's signature, which a changed class breaks.
                if (entry.getName().matches("META-INF/[^/]*\\.(SF|RSA|DSA|EC)")) continue;
                byte[] bytes = in.getInputStream(entry).readAllBytes();
                if (entry.getName().equals(type + ".class")) {
                    ClassFile file = ClassFile.of();
                    bytes = file.transformClass(file.parse(bytes), (builder, element) -> {
                        if (element instanceof MethodModel m && m.methodName().equalsString(name) && m.methodType().equalsString(descriptor)) {
                            changed[0]++;
                            builder.withMethod(m.methodName(), m.methodType(), m.flags().flagsMask(), method ->
                                m.forEach(part -> {
                                    if (part instanceof CodeModel) method.withCode(code -> code.iconst_1().ireturn());
                                    else method.with(part);
                                }));
                        } else {
                            builder.with(element);
                        }
                    });
                }
                out.putNextEntry(new ZipEntry(entry.getName()));
                out.write(bytes);
                out.closeEntry();
            }
        }
        if (changed[0] != 1) {
            System.err.println(type + "." + name + descriptor + " found " + changed[0] + " times");
            System.exit(1);
        }
    }
}
