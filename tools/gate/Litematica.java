// Has Litematica itself read .litematic files and compares what it holds
// with the game's own reading of the structure each was made from; run by
// litematica.mjs. A list has a line per structure, its paths parted by tabs:
// the game's .nbt, Cubit's .litematic of it, where Litematica is to save
// what it read; or with "back" the .nbt and Cubit's .nbt made
// from Litematica's file.
import fi.dy.masa.litematica.schematic.LitematicaSchematic;
import fi.dy.masa.litematica.util.FileType;
import fi.dy.masa.malilib.util.data.tag.converter.DataConverterNbt;
import java.lang.reflect.Field;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.HashMap;
import java.util.Map;
import java.util.TreeMap;
import net.minecraft.SharedConstants;
import net.minecraft.client.Minecraft;
import net.minecraft.core.BlockPos;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.ListTag;
import net.minecraft.nbt.NbtAccounter;
import net.minecraft.nbt.NbtIo;
import net.minecraft.nbt.NbtUtils;
import net.minecraft.server.Bootstrap;
import net.minecraft.util.datafix.DataFixTypes;
import net.minecraft.util.datafix.DataFixers;
import net.minecraft.world.level.block.state.BlockState;

public class Litematica {
  /** Block states by place, block data by place, entities by where they stand and what they are. */
  record Holds(Map<String, String> blocks, Map<String, CompoundTag> data, Map<String, CompoundTag> entities) {}

  public static void main(String[] args) throws Exception {
    SharedConstants.tryDetectVersion();
    Bootstrap.bootStrap();
    standIn();
    boolean back = args[0].equals("back");
    int same = 0, differ = 0;
    long blocks = 0, data = 0, entities = 0;
    for (String line : Files.readAllLines(Path.of(args[1]))) {
      String[] f = line.split("\t");
      String why;
      try {
        Holds game = game(Path.of(f[0]));
        LitematicaSchematic own = back ? null : read(f[1]);
        Holds ours = back ? game(Path.of(f[1])) : litematica(own);
        why = difference(game, ours);
        blocks += game.blocks.size();
        data += game.data.size();
        entities += game.entities.size();
        if (!back) {
          Path to = Path.of(f[2]);
          if (!own.writeToFile(to.getParent(), to.getFileName().toString(), true)) System.out.println("UNSAVED\t" + f[0]);
        }
      } catch (Exception e) {
        why = e.toString();
        if (differ == 0) e.printStackTrace();
      }
      if (why == null) same++;
      else {
        differ++;
        System.out.println("DIFFERS\t" + f[0] + "\t" + why);
      }
    }
    System.out.println("RESULT\t" + same + "\t" + differ + "\t" + blocks + "\t" + data + "\t" + entities);
    System.exit(0);
  }

  /** Litematica's settings ask the running game for its folder: a Minecraft never started that has one. */
  static void standIn() throws Exception {
    Field f = Class.forName("sun.misc.Unsafe").getDeclaredField("theUnsafe");
    f.setAccessible(true);
    sun.misc.Unsafe unsafe = (sun.misc.Unsafe) f.get(null);
    Object game = unsafe.allocateInstance(Minecraft.class);
    Field folder = Minecraft.class.getField("gameDirectory");
    unsafe.putObject(game, unsafe.objectFieldOffset(folder), Path.of("game").toAbsolutePath().toFile());
    // It says what is wrong with a file on the screen open, of which there is none, then in the game's log.
    Field gui = Minecraft.class.getField("gui");
    unsafe.putObject(game, unsafe.objectFieldOffset(gui), unsafe.allocateInstance(gui.getType()));
    Field instance = Minecraft.class.getDeclaredField("instance");
    unsafe.putObject(unsafe.staticFieldBase(instance), unsafe.staticFieldOffset(instance), game);
    // With no world open MaLiLib looks blocks up in the empty registries; here those are the game's own.
    Field none = RegistryAccess.class.getField("EMPTY");
    unsafe.putObject(unsafe.staticFieldBase(none), unsafe.staticFieldOffset(none), RegistryAccess.fromRegistryOfRegistries(BuiltInRegistries.REGISTRY).freeze());
  }

  /**
   * As its createFromFile reads a file, but for the catch around it that puts any error on the screen as "could not read".
   */
  static LitematicaSchematic read(String file) throws Exception {
    Path p = Path.of(file);
    var made = LitematicaSchematic.class.getDeclaredConstructor(Path.class, FileType.class);
    made.setAccessible(true);
    LitematicaSchematic s = made.newInstance(p, FileType.LITEMATICA_SCHEMATIC);
    var data = LitematicaSchematic.readDataFromFile(p);
    var read = LitematicaSchematic.class.getDeclaredMethod("readFromData", data.getClass());
    read.setAccessible(true);
    return (boolean) read.invoke(s, data) ? s : null;
  }

  /** A structure as the game loads it, upgraded to its version first. */
  static Holds game(Path file) throws Exception {
    CompoundTag t = NbtIo.readCompressed(file, NbtAccounter.unlimitedHeap());
    t = DataFixTypes.STRUCTURE.updateToCurrentVersion(DataFixers.getDataFixer(), t, t.getIntOr("DataVersion", 500));
    // Of a structure with several palettes, which the game picks from as it places it, the first.
    ListTag palette = t.getList("palette").orElse(null);
    if (palette == null) palette = t.getListOrEmpty("palettes").getListOrEmpty(0);
    Holds h = new Holds(new HashMap<>(), new TreeMap<>(), new TreeMap<>());
    BlockState[] states = new BlockState[palette.size()];
    for (int i = 0; i < states.length; i++) states[i] = NbtUtils.readBlockState(BuiltInRegistries.BLOCK, palette.getCompoundOrEmpty(i));
    for (var b : t.getListOrEmpty("blocks")) {
      CompoundTag c = (CompoundTag) b;
      ListTag p = c.getListOrEmpty("pos");
      String at = p.getIntOr(0, 0) + " " + p.getIntOr(1, 0) + " " + p.getIntOr(2, 0);
      BlockState s = states[c.getIntOr("state", 0)];
      h.blocks.put(at, s.toString());
      if (s.hasBlockEntity()) c.getCompound("nbt").ifPresent(n -> h.data.put(at, n));
    }
    for (var e : t.getListOrEmpty("entities")) {
      CompoundTag c = (CompoundTag) e;
      ListTag p = c.getListOrEmpty("pos");
      entity(h, p.getDoubleOr(0, 0), p.getDoubleOr(1, 0), p.getDoubleOr(2, 0), c.getCompoundOrEmpty("nbt"));
    }
    return h;
  }

  static void entity(Holds h, double x, double y, double z, CompoundTag nbt) {
    nbt = nbt.copy();
    nbt.remove("Pos");
    // Cubit saves none, so that a structure placed twice does not make the same entity twice.
    nbt.remove("UUID");
    h.entities.put(String.format("%.4f %.4f %.4f %s %d", x, y, z, nbt.getStringOr("id", ""), h.entities.size()), nbt);
  }

  static Holds litematica(LitematicaSchematic s) {
    if (s == null) throw new IllegalStateException("Litematica refuses the file");
    if (s.getAreas().size() != 1) throw new IllegalStateException(s.getAreas().size() + " regions");
    String r = s.getAreas().keySet().iterator().next();
    var c = s.getSubRegionContainer(r);
    Holds h = new Holds(new HashMap<>(), new TreeMap<>(), new TreeMap<>());
    var size = c.getSize();
    for (int y = 0; y < size.getY(); y++)
      for (int z = 0; z < size.getZ(); z++)
        for (int x = 0; x < size.getX(); x++) h.blocks.put(x + " " + y + " " + z, c.get(x, y, z).toString());
    for (var e : s.getBlockEntityMapForRegion(r).entrySet()) {
      BlockPos p = e.getKey();
      h.data.put(p.getX() + " " + p.getY() + " " + p.getZ(), DataConverterNbt.toVanillaCompound(e.getValue()));
    }
    for (var e : s.getEntityListForRegion(r)) entity(h, e.posVec().x, e.posVec().y, e.posVec().z, DataConverterNbt.toVanillaCompound(e.nbt()));
    return h;
  }

  /** What the game's reading has that the other has otherwise; a place the structure leaves alone must be air. */
  static String difference(Holds game, Holds other) {
    for (var e : game.blocks.entrySet())
      if (!e.getValue().equals(other.blocks.get(e.getKey()))) return e.getKey() + ": " + e.getValue() + " is " + other.blocks.get(e.getKey());
    for (var e : other.blocks.entrySet())
      if (!game.blocks.containsKey(e.getKey()) && !e.getValue().equals("Block{minecraft:air}")) return e.getKey() + ": nothing is " + e.getValue();
    if (!game.data.keySet().equals(other.data.keySet())) return "block data at " + game.data.keySet() + " is at " + other.data.keySet();
    for (var e : game.data.entrySet()) {
      CompoundTag a = plain(e.getValue()), b = plain(other.data.get(e.getKey()));
      // The game takes a block entity's id from its block where a file leaves it out.
      if (!a.contains("id")) b.remove("id");
      if (!a.equals(b)) return "block data at " + e.getKey() + ": " + tags(a, b);
    }
    if (!game.entities.keySet().equals(other.entities.keySet())) return "entities " + game.entities.keySet() + " are " + other.entities.keySet();
    for (var e : game.entities.entrySet())
      if (!e.getValue().equals(other.entities.get(e.getKey()))) return "entity " + e.getKey() + ": " + tags(e.getValue(), other.entities.get(e.getKey()));
    return null;
  }

  /** The tags that differ, each as the game has it and as the other has. */
  static String tags(CompoundTag a, CompoundTag b) {
    StringBuilder t = new StringBuilder();
    java.util.Set<String> keys = new java.util.TreeSet<>(a.keySet());
    keys.addAll(b.keySet());
    for (String k : keys) if (!java.util.Objects.equals(a.get(k), b.get(k))) t.append(k).append(" ").append(a.get(k)).append(" is ").append(b.get(k)).append("; ");
    return t.toString();
  }

  static CompoundTag plain(CompoundTag t) {
    t = t.copy();
    for (String k : new String[] {"x", "y", "z"}) t.remove(k);
    return t;
  }
}
