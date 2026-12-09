// Classpath inspection only: never define classes, run static initializers, or read method Code.
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import java.util.jar.JarFile;
import java.util.zip.ZipFile;

class UltrafastClassfile {
    private static final int MAX_BYTES = 64 * 1024 * 1024;
    private static final int ACC_ANNOTATION = 0x2000;

    public static void main(String[] args) throws IOException {
        String[] paths = Files.readString(Path.of(args[0]), StandardCharsets.UTF_8).split("\0");
        Runtime.Version release = Runtime.Version.parse(args[2]);
        if (args[1].equals("--application-inputs")) {
            var output = new BufferedWriter(new OutputStreamWriter(System.out, StandardCharsets.UTF_8));
            json(output, applicationInputs(paths, release));
            output.flush();
            return;
        }
        String entry = args[1].replace('.', '/') + ".class";
        Map<String, Object> info = null;
        for (String path : paths) {
            if (path.isEmpty()) continue;
            Path file = Path.of(path);
            if (Files.isDirectory(file)) {
                Path candidate = file.resolve(entry);
                if (!Files.isRegularFile(candidate)) continue;
                try (var stream = Files.newInputStream(candidate)) { info = read(stream, path); }
            } else if (Files.isRegularFile(file)) {
                try (var jar = new JarFile(file.toFile(), false, ZipFile.OPEN_READ, release)) {
                    var candidate = jar.getJarEntry(entry);
                    if (candidate == null) continue;
                    try (var stream = jar.getInputStream(candidate)) { info = read(stream, path); }
                }
            } else continue;
            if (!args[1].equals(info.get("binary_name"))) throw new IOException("Class name does not match " + entry);
            break;
        }
        var output = new BufferedWriter(new OutputStreamWriter(System.out, StandardCharsets.UTF_8));
        json(output, info);
        output.flush();
    }

    private static final String WEBJARS = "META-INF/resources/webjars/";
    private static final Set<String> LOGGING_RESOURCES = Set.of(
            "META-INF/services/org.slf4j.spi.SLF4JServiceProvider",
            "META-INF/services/ch.qos.logback.classic.spi.Configurator",
            "logback-test.xml", "logback.xml", "logback-spring.xml",
            "logback-test.scmo", "logback.scmo", "logback.groovy");

    private static String resourceKey(String name, int entry) {
        if (name.startsWith(WEBJARS)) return name;
        // Provider discovery enumerates resources, unlike a first-match class lookup.
        if (LOGGING_RESOURCES.contains(name)) return "META-INF/ultrafast/logging/" + entry + "/" + name;
        return null;
    }

    /** Build-only inventory. First classpath entry wins; no classes are loaded. */
    private static Map<String, Object> applicationInputs(String[] paths, Runtime.Version release) throws IOException {
        var classes = new TreeMap<String, String>();
        var resources = new TreeMap<String, Map<String, Object>>();
        for (int index = 0; index < paths.length; index++) {
            String entry = paths[index];
            if (entry.isEmpty()) continue;
            Path input = Path.of(entry);
            if (Files.isDirectory(input)) {
                try (var files = Files.walk(input)) {
                    var it = files.filter(path -> Files.isRegularFile(path, LinkOption.NOFOLLOW_LINKS)).iterator();
                    while (it.hasNext()) {
                        Path file = it.next();
                        String name = input.relativize(file).toString().replace(File.separatorChar, '/');
                        recordClass(classes, entry, name);
                        String key = resourceKey(name, index);
                        if (key != null && !resources.containsKey(key)) {
                            try (var stream = Files.newInputStream(file)) { resources.put(key, resource(key, file.toString(), stream)); }
                        }
                    }
                }
            } else if (Files.isRegularFile(input)) {
                try (var jar = new JarFile(input.toFile(), false, ZipFile.OPEN_READ, release)) {
                    var it = jar.versionedStream().filter(file -> !file.isDirectory()).iterator();
                    while (it.hasNext()) {
                        var file = it.next();
                        String name = file.getName();
                        recordClass(classes, entry, name);
                        String key = resourceKey(name, index);
                        if (key != null && !resources.containsKey(key)) {
                            try (var stream = jar.getInputStream(file)) {
                                resources.put(key, resource(key, entry + "!/" + name, stream));
                            }
                        }
                    }
                }
            }
        }
        return obj("classes", classes, "resources", new ArrayList<>(resources.values()));
    }

    private static void recordClass(Map<String, String> classes, String entry, String name) {
        if (name.endsWith(".class") && !name.startsWith("META-INF/")
                && !name.endsWith("module-info.class") && !name.endsWith("package-info.class")) {
            classes.putIfAbsent(name.substring(0, name.length() - 6).replace('/', '.'), entry);
        }
    }

    private static Map<String, Object> resource(String name, String origin, InputStream stream) throws IOException {
        byte[] bytes = stream.readNBytes(MAX_BYTES + 1);
        if (bytes.length > MAX_BYTES) throw new IOException("resource exceeds " + MAX_BYTES + " bytes at " + origin);
        return obj("path", name, "origin", origin, "hex", HexFormat.of().formatHex(bytes));
    }

    private static Map<String, Object> read(InputStream stream, String origin) throws IOException {
        byte[] bytes = stream.readNBytes(MAX_BYTES + 1);
        if (bytes.length > MAX_BYTES) throw new IOException("Class file exceeds " + MAX_BYTES + " bytes");
        try {
            return new Reader(new DataInputStream(new ByteArrayInputStream(bytes))).read(origin);
        } catch (IOException error) {
            throw new IOException("Class file in " + origin + ": " + error.getMessage(), error);
        }
    }

    private record Entry(int tag, Object value) {}
    private static final class Reader {
        final DataInputStream data;
        Entry[] pool;

        Reader(DataInputStream data) { this.data = data; }

        Map<String, Object> read(String origin) throws IOException {
            if (data.readInt() != 0xcafebabe) throw new IOException("wrong magic");
            int minor = u2(data), major = u2(data);
            pool = new Entry[u2(data)];
            for (int i = 1; i < pool.length; i++) {
                int tag = data.readUnsignedByte();
                Object value = switch (tag) {
                    case 1 -> data.readUTF();
                    case 3 -> data.readInt();
                    case 4 -> data.readFloat();
                    case 5 -> data.readLong();
                    case 6 -> data.readDouble();
                    case 7, 8, 16, 19, 20 -> u2(data);
                    case 9, 10, 11, 12, 17, 18 -> { data.skipNBytes(4); yield null; }
                    case 15 -> { data.skipNBytes(3); yield null; }
                    default -> throw new IOException("unknown constant pool tag " + tag);
                };
                pool[i] = new Entry(tag, value);
                if (tag == 5 || tag == 6) {
                    if (++i >= pool.length) throw new IOException("wide constant lacks its second pool entry");
                }
            }
            int flags = u2(data);
            String name = className(u2(data));
            int superIndex = u2(data);
            String superclass = superIndex == 0 ? null : className(superIndex);
            var interfaces = classList(data);
            var fields = members(data, false);
            var methods = members(data, false);
            var metadata = attributes(data);
            if (data.available() != 0) throw new IOException("trailing bytes");
            return obj("origin", origin, "binary_name", name, "major_version", major, "minor_version", minor,
                    "flags", flags, "superclass", superclass, "interfaces", interfaces,
                    "fields", fields, "methods", methods, "metadata", metadata,
                    "retention", (flags & ACC_ANNOTATION) != 0 ? retention(metadata) : null);
        }

        Entry cp(int index) throws IOException {
            if (index <= 0 || index >= pool.length || pool[index] == null) throw new IOException("invalid constant pool index " + index);
            return pool[index];
        }

        Object cp(int index, int tag) throws IOException {
            var entry = cp(index);
            if (entry.tag != tag) throw new IOException("expected constant pool tag " + tag + ", got " + entry.tag);
            return entry.value;
        }

        String utf(int index) throws IOException { return (String) cp(index, 1); }
        String className(int index) throws IOException { return utf((Integer) cp(index, 7)).replace('/', '.'); }

        List<String> classList(DataInputStream in) throws IOException {
            var result = new ArrayList<String>();
            for (int n = u2(in); n > 0; n--) result.add(className(u2(in)));
            return result;
        }

        List<Map<String, Object>> members(DataInputStream in, boolean record) throws IOException {
            var result = new ArrayList<Map<String, Object>>();
            for (int n = u2(in); n > 0; n--) {
                int flags = record ? 0 : u2(in);
                String name = utf(u2(in)), descriptor = utf(u2(in));
                result.add(obj("flags", flags, "name", name, "descriptor", descriptor, "metadata", attributes(in)));
            }
            return result;
        }

        Map<String, Object> attributes(DataInputStream in) throws IOException {
            var result = obj();
            var annotations = new ArrayList<Map<String, Object>>();
            for (int n = u2(in); n > 0; n--) {
                String name = utf(u2(in));
                int length = in.readInt();
                if (length < 0 || length > in.available()) throw new IOException("invalid length of attribute " + name);
                boolean known = switch (name) {
                    case "Signature", "Exceptions", "PermittedSubclasses", "Record", "ConstantValue", "AnnotationDefault",
                         "RuntimeVisibleAnnotations", "RuntimeInvisibleAnnotations",
                         "RuntimeVisibleParameterAnnotations", "RuntimeInvisibleParameterAnnotations",
                         "RuntimeVisibleTypeAnnotations", "RuntimeInvisibleTypeAnnotations" -> true;
                    default -> false;
                };
                if (!known) { in.skipNBytes(length); continue; }
                var attr = new DataInputStream(new ByteArrayInputStream(in.readNBytes(length)));
                switch (name) {
                    case "Signature" -> result.put("signature", utf(u2(attr)));
                    case "Exceptions" -> result.put("exceptions", classList(attr));
                    case "PermittedSubclasses" -> result.put("permitted_subclasses", classList(attr));
                    case "Record" -> result.put("record_components", members(attr, true));
                    case "ConstantValue" -> {
                        int index = u2(attr);
                        var constant = cp(index);
                        result.put("constant_value", constant.tag == 8 ? utf((Integer) constant.value) : String.valueOf(constant.value));
                    }
                    case "AnnotationDefault" -> result.put("annotation_default", value(attr, 0));
                    default -> {
                        boolean visible = name.startsWith("RuntimeVisible");
                        if (name.endsWith("ParameterAnnotations")) {
                            int params = attr.readUnsignedByte();
                            for (int p = 0; p < params; p++) {
                                for (int a = u2(attr); a > 0; a--) {
                                    annotations.add(annotation(attr, visible, p, null, 0));
                                }
                            }
                        } else {
                            for (int a = u2(attr); a > 0; a--) {
                                var target = name.endsWith("TypeAnnotations") ? target(attr) : null;
                                annotations.add(annotation(attr, visible, null, target, 0));
                            }
                        }
                    }
                }
                if (attr.available() != 0) throw new IOException("trailing bytes in " + name);
            }
            if (!annotations.isEmpty()) result.put("annotations", annotations);
            return result;
        }

        Map<String, Object> annotation(DataInputStream in, boolean visible, Integer parameter,
                                       Map<String, Object> target, int depth) throws IOException {
            String descriptor = utf(u2(in));
            var values = obj();
            for (int pairs = u2(in); pairs > 0; pairs--) {
                String name = utf(u2(in));
                if (values.put(name, value(in, depth)) != null) throw new IOException("duplicate annotation element " + name);
            }
            return obj("descriptor", descriptor, "runtime_visible", visible, "parameter", parameter, "target", target, "values", values);
        }

        Map<String, Object> value(DataInputStream in, int depth) throws IOException {
            if (depth > 64) throw new IOException("annotation nesting exceeds 64 levels");
            char tag = (char) in.readUnsignedByte();
            String text = String.valueOf(tag);
            return switch (tag) {
                case 'B', 'C', 'I', 'S', 'Z' -> obj("tag", text, "value", cp(u2(in), 3).toString());
                case 'F' -> obj("tag", text, "value", cp(u2(in), 4).toString());
                case 'J' -> obj("tag", text, "value", cp(u2(in), 5).toString());
                case 'D' -> obj("tag", text, "value", cp(u2(in), 6).toString());
                case 's', 'c' -> obj("tag", text, "value", utf(u2(in)));
                case 'e' -> obj("tag", text, "type", utf(u2(in)), "value", utf(u2(in)));
                case '@' -> obj("tag", text, "annotation", annotation(in, false, null, null, depth + 1));
                case '[' -> {
                    var values = new ArrayList<Map<String, Object>>();
                    for (int n = u2(in); n > 0; n--) values.add(value(in, depth + 1));
                    yield obj("tag", text, "values", values);
                }
                default -> throw new IOException("unknown annotation element tag " + tag);
            };
        }
    }

    private static Map<String, Object> target(DataInputStream in) throws IOException {
        int kind = in.readUnsignedByte();
        var info = new ArrayList<Integer>();
        int bytes = switch (kind) {
            case 0x00, 0x01, 0x16 -> 1;
            case 0x10, 0x11, 0x12, 0x17, 0x42, 0x43, 0x44, 0x45, 0x46 -> 2;
            case 0x13, 0x14, 0x15 -> 0;
            case 0x40, 0x41 -> {
                int count = u2(in);
                info.add(count >> 8); info.add(count & 255);
                yield 6 * count;
            }
            case 0x47, 0x48, 0x49, 0x4a, 0x4b -> 3;
            default -> throw new IOException("unknown type annotation target " + kind);
        };
        for (int n = 0; n < bytes; n++) info.add(in.readUnsignedByte());
        var path = new ArrayList<List<Integer>>();
        for (int n = in.readUnsignedByte(); n > 0; n--) path.add(List.of(in.readUnsignedByte(), in.readUnsignedByte()));
        return obj("kind", kind, "info", info, "path", path);
    }

    // Read retention from the annotation declaration itself; visible/invisible alone
    // cannot distinguish annotation declarations whose use has SOURCE retention.
    private static String retention(Map<String, Object> metadata) throws IOException {
        if (metadata.get("annotations") instanceof List<?> list) {
            for (var item : list) {
                if (item instanceof Map<?, ?> anno && "Ljava/lang/annotation/Retention;".equals(anno.get("descriptor"))) {
                    if (anno.get("values") instanceof Map<?, ?> pairs && pairs.get("value") instanceof Map<?, ?> value &&
                            "Ljava/lang/annotation/RetentionPolicy;".equals(value.get("type")) && value.get("value") instanceof String policy &&
                            Set.of("SOURCE", "CLASS", "RUNTIME").contains(policy)) return policy;
                    throw new IOException("invalid Retention annotation");
                }
            }
        }
        return "CLASS";
    }

    private static int u2(DataInputStream in) throws IOException { return in.readUnsignedShort(); }

    private static Map<String, Object> obj(Object... entries) {
        Map<String, Object> map = new LinkedHashMap<>();
        for (int i = 0; i < entries.length; i += 2) {
            if (entries[i + 1] != null) map.put((String) entries[i], entries[i + 1]);
        }
        return map;
    }

    private static void json(Writer out, Object value) throws IOException {
        if (value instanceof Map<?, ?> map) {
            out.write('{');
            boolean first = true;
            for (var entry : map.entrySet()) {
                if (!first) out.write(',');
                first = false;
                json(out, entry.getKey()); out.write(':'); json(out, entry.getValue());
            }
            out.write('}');
        } else if (value instanceof List<?> list) {
            out.write('[');
            boolean first = true;
            for (Object element : list) {
                if (!first) out.write(',');
                first = false;
                json(out, element);
            }
            out.write(']');
        } else if (value instanceof String text) {
            out.write('"');
            for (int i = 0; i < text.length(); i++) {
                char c = text.charAt(i);
                if (c == '"' || c == '\\') { out.write('\\'); out.write(c); }
                else if (c < 0x20 || Character.isSurrogate(c)) out.write(String.format("\\u%04x", (int) c));
                else out.write(c);
            }
            out.write('"');
        } else out.write(String.valueOf(value));
    }
}
