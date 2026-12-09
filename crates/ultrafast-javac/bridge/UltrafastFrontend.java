// OpenJDK's recursive-descent Java parser and JLS attribution, without code generation.
// Compiled by the source launcher on the user's build JDK; keep this file Java 17 source compatible.
import com.sun.source.tree.*;
import com.sun.source.util.*;
import com.sun.tools.javac.code.Flags;
import com.sun.tools.javac.code.Symbol;
import com.sun.tools.javac.tree.JCTree;
import java.io.*;
import java.lang.reflect.Method;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import javax.lang.model.element.*;
import javax.lang.model.type.*;
import javax.lang.model.util.*;
import javax.tools.*;

class UltrafastFrontend {
    private static final String ATTRIBUTION = "UF0101";
    private static final String BINDING = "UF0102";

    private static Map<String, Object> obj(Object... entries) {
        Map<String, Object> map = new LinkedHashMap<>();
        for (int i = 0; i < entries.length; i += 2) {
            if (entries[i + 1] != null) map.put((String) entries[i], entries[i + 1]);
        }
        return map;
    }

    // Parse the NUL-separated paths supplied by Rust, not tool command-line fragments.
    private static List<Path> paths(String input) throws IOException {
        return Arrays.stream(Files.readString(Path.of(input), StandardCharsets.UTF_8).split("\0"))
                .filter(x -> !x.isEmpty()).map(Path::of).toList();
    }

    private record Result(List<Map<String, Object>> units, List<Map<String, Object>> declarations) {}

    public static void main(String[] args) throws Exception {
        var errors = new ArrayList<Map<String, Object>>();
        var result = analyze(Path.of(args[1]), paths(args[2]), paths(args[3]), args[0],
                Path.of(args[2]).resolveSibling("delombok"), null, false, errors);
        errors.forEach(error -> error.put("release", Integer.parseInt(args[0])));
        var output = new BufferedWriter(new OutputStreamWriter(System.out, StandardCharsets.UTF_8));
        json(output, errors.isEmpty() ? obj("program", obj("units", result.units, "declarations", result.declarations)) : obj("diagnostics", errors));
        output.flush();
    }

    private static Result analyze(Path root, List<Path> inputs, List<Path> classpath,
                                  String release, Path expandedRoot, Map<String, Snapshot> originals,
                                  boolean generatedPass, List<Map<String, Object>> errors) throws IOException {
        Path generatedRoot = expandedRoot.resolveSibling("mapstruct");
        JavaCompiler compiler = ToolProvider.getSystemJavaCompiler();
        DiagnosticCollector<JavaFileObject> diagnostics = new DiagnosticCollector<>();
        List<Map<String, Object>> units = new ArrayList<>();
        List<Map<String, Object>> declarations = List.of();
        try (var files = compiler.getStandardFileManager(diagnostics, Locale.ROOT, StandardCharsets.UTF_8)) {
            files.setLocationFromPaths(StandardLocation.CLASS_PATH, classpath);
            files.setLocationFromPaths(StandardLocation.SOURCE_PATH, List.of());
            var task = (JavacTask) compiler.getTask(null, files, diagnostics,
                    List.of("--release", release, "-proc:none", "-implicit:none", "-parameters", "-Xmaxerrs", "1000"),
                    null, files.getJavaFileObjectsFromPaths(inputs));
            List<Snapshot> sources = new ArrayList<>();
            Map<java.net.URI, Snapshot> snapshots = new HashMap<>();
            Trees trees = Trees.instance(task);
            for (var unit : task.parse()) {
                var file = unit.getSourceFile();
                var input = Path.of(file.toUri());
                boolean expanded = originals != null && input.startsWith(expandedRoot);
                var path = input.startsWith(generatedRoot) ? "generated/mapstruct/" + relative(generatedRoot, file)
                        : relative(expanded ? expandedRoot : root, file);
                var source = new Snapshot(path, unit, trees.getSourcePositions(), expanded ? originals.get(path) : null);
                sources.add(source);
                snapshots.put(file.toUri(), source);
            }
            var lombokUse = !generatedPass && originals == null && !classpath.isEmpty() && !hasErrors(diagnostics) ? Lombok.firstUse(sources) : null;
            if (lombokUse != null) {
                Path jar = null;
                try {
                    jar = Lombok.jar(classpath);
                    if (jar != null) {
                        var expansionDiagnostics = new DiagnosticCollector<JavaFileObject>();
                        var expanded = Lombok.expand(jar, root, inputs, classpath, expandedRoot, expansionDiagnostics);
                        collectDiagnostics(root, Map.of(), expansionDiagnostics, errors);
                        if (expanded == null && errors.isEmpty()) throw new IOException("Delombok returned failure");
                        if (expanded != null && errors.isEmpty() && !expanded.equals(inputs)) {
                            var before = new HashMap<String, Snapshot>();
                            sources.forEach(source -> before.put(source.path, source));
                            return analyze(root, expanded, classpath, release, expandedRoot, before, false, errors);
                        }
                    }
                } catch (ReflectiveOperationException | IOException | LinkageError failure) {
                    var cause = failure instanceof java.lang.reflect.InvocationTargetException target ? target.getCause() : failure;
                    errors.add(obj("code", ATTRIBUTION, "what", "Lombok expansion" +
                            (jar == null ? "" : " (" + jar.getFileName() + ")") + ": " + cause,
                            "file", lombokUse.file, "line", lombokUse.line, "column", lombokUse.column));
                }
            }
            if (!generatedPass && errors.isEmpty() && !hasErrors(diagnostics)) {
                var mappers = MapStruct.uses(sources);
                if (!mappers.isEmpty()) {
                    var site = mappers.get(0).position;
                    try {
                        var processor = MapStruct.processor(classpath);
                        if (processor == null) {
                            expansionError(errors, site, "MapStruct requires its annotation processor on the supplied classpath");
                        } else {
                            for (var mapper : mappers) {
                                if (!mapper.explicitComponentModel) expansionError(errors, mapper.position,
                                        "MapStruct without explicit componentModel=\"default\"");
                            }
                            if (errors.isEmpty()) {
                                var processing = new DiagnosticCollector<JavaFileObject>();
                                var generated = MapStruct.generate(compiler, processor, generatedRoot, inputs, classpath, release, processing);
                                collectDiagnostics(root, snapshots, processing, errors);
                                if (errors.isEmpty() && generated.isEmpty()) {
                                    expansionError(errors, site, "MapStruct processor produced no mapper source");
                                } else if (errors.isEmpty()) {
                                    var combined = new ArrayList<>(inputs);
                                    combined.addAll(generated);
                                    return analyze(root, combined, classpath, release, expandedRoot, originals, true, errors);
                                }
                            }
                        }
                    } catch (IOException | RuntimeException | LinkageError failure) {
                        expansionError(errors, site, "MapStruct source generation: " + failure);
                    }
                }
            }
            if (errors.isEmpty() && !hasErrors(diagnostics)) {
                for (var ignored : task.analyze()) { /* force all attribution */ }
            }
            collectDiagnostics(root, snapshots, diagnostics, errors);
            if (errors.isEmpty() && !classpath.isEmpty()) MapStruct.checkFactories(sources, trees, errors);
            if (errors.isEmpty()) {
                var hir = new Hir(trees, task.getTypes(), task.getElements(), errors, snapshots);
                for (var source : sources) {
                    units.add(obj("path", source.path, "package", source.unit.getPackageName() == null ? "" :
                            source.unit.getPackageName().toString(), "tree", hir.unit(source)));
                }
                if (errors.isEmpty()) {
                    declarations = new Metadata(root, hir).collect();
                }
            }
        } catch (IllegalArgumentException error) {
            errors.add(obj("code", ATTRIBUTION, "what", error.getMessage(), "file", "<javac>", "line", 1, "column", 1));
        }
        return new Result(units, declarations);
    }

    private static boolean hasErrors(DiagnosticCollector<JavaFileObject> diagnostics) {
        return diagnostics.getDiagnostics().stream().anyMatch(d -> d.getKind() == Diagnostic.Kind.ERROR);
    }

    private static void collectDiagnostics(Path root, Map<java.net.URI, Snapshot> sources,
                                           DiagnosticCollector<JavaFileObject> diagnostics,
                                           List<Map<String, Object>> errors) {
        for (var diagnostic : diagnostics.getDiagnostics()) {
            if (diagnostic.getKind() != Diagnostic.Kind.ERROR) continue;
            var file = diagnostic.getSource();
            var source = file == null ? null : sources.get(file.toUri());
            var position = source != null && source.original != null ? source.position(diagnostic.getPosition()) : null;
            errors.add(obj("code", ATTRIBUTION, "what", diagnostic.getMessage(Locale.ROOT),
                    "file", source != null ? source.path : file == null ? "<javac>" : relative(root, file),
                    "line", position != null ? position.line : Math.max(1, diagnostic.getLineNumber()),
                    "column", position != null ? position.column : Math.max(1, diagnostic.getColumnNumber())));
        }
    }

    private static void expansionError(List<Map<String, Object>> errors, Position site, String what) {
        errors.add(obj("code", ATTRIBUTION, "what", what, "file", site.file, "line", site.line, "column", site.column));
    }

    /* ULTRAFAST_LOMBOK */

    /* ULTRAFAST_MAPSTRUCT */

    private static String relative(Path root, JavaFileObject file) {
        return root.relativize(Path.of(file.toUri())).toString().replace(File.separatorChar, '/');
    }

    private record Edge(String role, Ast child) {}
    private record Ast(Tree tree, TreePath path, int start, int end, List<Edge> children,
                       Map<String, String> properties) {}
    private record Position(String file, int start, int end, long line, long column) {}

    /** Preserve source syntax before javac inserts implicit constructors, casts and var trees. */
    private static final class Snapshot {
        final String path;
        final CompilationUnitTree unit;
        final Ast ast;
        final int[] utf8;
        final SourcePositions positions;
        final Snapshot original;
        final Map<Tree, Ast> origins = new IdentityHashMap<>();

        Snapshot(String path, CompilationUnitTree unit, SourcePositions positions, Snapshot original) throws IOException {
            this.unit = unit;
            this.positions = positions;
            this.path = path;
            this.original = original;
            CharSequence source = unit.getSourceFile().getCharContent(false);
            utf8 = new int[source.length() + 1];
            for (int i = 0, bytes = 0; i < source.length();) {
                int code = Character.codePointAt(source, i);
                int count = Character.charCount(code);
                utf8[i] = bytes;
                if (count == 2) utf8[i + 1] = bytes;
                bytes += code < 0x80 ? 1 : code < 0x800 ? 2 : code < 0x10000 ? 3 : 4;
                i += count;
                utf8[i] = bytes;
            }
            ast = snapshot(new TreePath(unit));
            if (original != null) match(ast, original.ast, original.ast);
        }

        private record ChildKey(String role, Tree.Kind kind, String name) {
            ChildKey(Edge edge) { this(edge.role, edge.child.tree.getKind(), key(edge.child.tree)); }

            private static String key(Tree tree) {
                if (tree instanceof ClassTree cls) return cls.getSimpleName().toString();
                if (tree instanceof MethodTree method) {
                    return method.getName() + "(" + String.join(",", method.getParameters().stream()
                            .map(parameter -> String.valueOf(parameter.getType())).toList()) + ")";
                }
                if (tree instanceof VariableTree variable) return variable.getName().toString();
                if (tree instanceof BlockTree) return "";
                if (tree instanceof ModifiersTree) return "";
                if (tree instanceof TryTree) return "";
                if (tree instanceof CatchTree catcher) return catcher.getParameter().getName().toString();
                return tree.toString();
            }
        }

        // Delombok reformats changed units. Match syntax within the same source declaration,
        // not by text or a fixed line offset across the file. New syntax points at its nearest
        // surviving ancestor (typically the annotated class, field, or method).
        private void match(Ast expanded, Ast before, Ast anchor) {
            var origin = before == null ? anchor : before;
            origins.put(expanded.tree, origin);
            var candidates = new HashMap<ChildKey, ArrayDeque<Ast>>();
            if (before != null) {
                for (var edge : before.children) {
                    candidates.computeIfAbsent(new ChildKey(edge), unused -> new ArrayDeque<>()).add(edge.child);
                }
            }
            for (var edge : expanded.children) {
                var queue = before == null ? null : candidates.get(new ChildKey(edge));
                match(edge.child, queue == null ? null : queue.pollFirst(), origin);
            }
        }

        Position position(Ast node) {
            var source = original == null ? this : original;
            var origin = origins.getOrDefault(node.tree, node);
            var map = source.unit.getLineMap();
            return new Position(path, source.utf8[origin.start], source.utf8[origin.end],
                    map.getLineNumber(origin.start), map.getColumnNumber(origin.start));
        }

        Position position(long offset) {
            var node = ast;
            if (offset >= 0) {
                outer: while (true) {
                    for (var edge : node.children) {
                        if (edge.child.start <= offset && offset < edge.child.end) {
                            node = edge.child;
                            continue outer;
                        }
                    }
                    break;
                }
            }
            return position(node);
        }

        private Ast snapshot(TreePath path) {
            Tree tree = path.getLeaf();
            long start = positions.getStartPosition(unit, tree);
            long end = positions.getEndPosition(unit, tree);
            if (tree == unit) { start = 0; end = utf8.length - 1; }
            if (start < 0 || end < start) return null; // compiler-only tree, not source syntax
            var members = new TreeMap<String, String>();
            var children = new ArrayList<Edge>();
            var seen = Collections.newSetFromMap(new IdentityHashMap<Tree, Boolean>());
            for (Method getter : ACCESSORS.get(tree.getKind())) {
                String role = getter.getName().startsWith("is") ? getter.getName().substring(2) : getter.getName().substring(3);
                try {
                    Object value = getter.invoke(tree);
                    add(value, role, path, children, seen);
                    if (value instanceof Enum<?> || Boolean.TRUE.equals(value)) {
                        members.put(role, value.toString());
                    } else if (value instanceof Set<?> flags && !flags.isEmpty()) {
                        members.put(role, flags.stream().map(Object::toString).sorted().reduce((a, b) -> a + "," + b).orElseThrow());
                    }
                } catch (ReflectiveOperationException error) {
                    throw new IllegalStateException("Cannot read source tree " + tree.getKind() + "." + role, error);
                }
            }
            children.sort(Comparator.comparingInt(edge -> edge.child.start));
            return new Ast(tree, path, (int) start, (int) end, children, members);
        }

        private void add(Object value, String role, TreePath path, List<Edge> children, Set<Tree> seen) {
            if (value instanceof Tree tree && seen.add(tree)) {
                Ast child = snapshot(new TreePath(path, tree));
                if (child != null) children.add(new Edge(role, child));
            } else if (value instanceof List<?> list) {
                for (Object item : list) add(item, role, path, children, seen);
            }
        }
    }

    /** Access the public tree interfaces of the running JDK, including post-17 tree kinds. */
    private static final Map<Tree.Kind, List<Method>> ACCESSORS = new EnumMap<>(Tree.Kind.class);
    static {
        for (var kind : Tree.Kind.values()) {
            Class<?> iface = kind.asInterface();
            // Ignore compatibility accessors that flatten or duplicate the actual source tree.
            var methods = iface == null ? List.<Method>of() : Arrays.stream(iface.getMethods())
                    .filter(m -> m.getParameterCount() == 0 && (m.getName().startsWith("get") ||
                            (m.getName().startsWith("is") && m.getReturnType() == boolean.class)))
                    .filter(m -> !Set.of("getKind", "getLineMap", "getSourceFile", "getValue").contains(m.getName())
                            || (m.getName().equals("getValue") && !LiteralTree.class.isAssignableFrom(iface)))
                    .filter(m -> kind != Tree.Kind.COMPILATION_UNIT || !Set.of("getPackageName", "getPackageAnnotations").contains(m.getName()))
                    .filter(m -> kind != Tree.Kind.CASE || !Set.of("getExpression", "getExpressions").contains(m.getName()))
                    .sorted(Comparator.comparing(Method::getName)).toList();
            ACCESSORS.put(kind, methods);
        }
    }

    private static final class Hir {
        final Trees trees;
        final Types types;
        final Elements elements;
        final List<Map<String, Object>> errors;
        final Map<String, TypeElement> observed = new TreeMap<>();
        final Map<java.net.URI, Snapshot> sources;

        Hir(Trees trees, Types types, Elements elements, List<Map<String, Object>> errors,
            Map<java.net.URI, Snapshot> sources) {
            this.trees = trees;
            this.types = types;
            this.elements = elements;
            this.errors = errors;
            this.sources = sources;
        }

        Map<String, Object> unit(Snapshot source) { return node(source, source.ast, false); }

        private Map<String, Object> node(Snapshot source, Ast ast, boolean inImport) {
            Tree tree = ast.tree;
            if (tree instanceof ImportTree) inImport = true;
            String name = name(tree);
            TypeMirror type = trees.getTypeMirror(ast.path);
            Element element = denotation(ast.path);
            String kind = tree.getKind().name();
            boolean label = name != null && (tree instanceof BreakTree || tree instanceof ContinueTree);
            boolean reference = label || tree instanceof IdentifierTree || tree instanceof MemberSelectTree ||
                    tree instanceof MethodInvocationTree || tree instanceof MemberReferenceTree ||
                    tree instanceof NewClassTree || tree instanceof AnnotationTree;
            Map<String, Object> symbol = label || tree instanceof LabeledStatementTree ? label(source, ast, name) : null;
            List<Map<String, Object>> alternatives = List.of();
            if (tree instanceof MemberSelectTree select && inImport && name.equals("*")) {
                // Wildcard means a package/type scope, not a declaration named '*'.
                element = lookupScope(new TreePath(ast.path, select.getExpression()));
            } else if (tree instanceof MemberSelectTree select && inImport && element == null) {
                Element scope = lookupScope(new TreePath(ast.path, select.getExpression()));
                if (scope instanceof TypeElement owner) {
                    alternatives = elements.getAllMembers(owner).stream()
                            .filter(e -> e.getSimpleName().contentEquals(name) && e.getModifiers().contains(Modifier.STATIC))
                            .map(this::symbol).sorted(Comparator.comparing(x -> (String) x.get("id"))).toList();
                }
            }
            if (element == null && (inImport || insidePackage(ast.path)) &&
                    (tree instanceof IdentifierTree || tree instanceof MemberSelectTree)) {
                element = lookupScope(ast.path);
            }
            if (symbol == null && element != null) {
                symbol = symbol(element);
            } else if (symbol == null && inImport && isScopePrefix(ast.path, true)) {
                symbol = obj("id", tree.toString(), "kind", "MODULE", "name", name);
            } else if (symbol == null && (inImport || insidePackage(ast.path)) && isScopePrefix(ast.path, false)) {
                String qualified = tree.toString();
                symbol = obj("id", qualified, "kind", "PACKAGE", "name", name);
            } else if (tree instanceof MemberSelectTree select && (name.equals("class") || name.equals("length"))) {
                var owner = trees.getTypeMirror(new TreePath(ast.path, select.getExpression()));
                if (usable(owner) && (name.equals("class") || owner.getKind() == TypeKind.ARRAY)) {
                    symbol = obj("id", owner + "#" + name, "kind", "FIELD", "name", name,
                            "owner", owner.toString(), "declaration_type", type == null ? null : type.toString());
                }
            }
            var position = source.position(ast);
            long line = position.line;
            long column = position.column;
            if (reference && symbol == null && alternatives.isEmpty()) {
                errors.add(obj("code", BINDING, "what", "unbound Java " + kind + " " + tree,
                        "file", source.path, "line", line, "column", column));
            }
            var children = new ArrayList<Map<String, Object>>();
            for (var edge : ast.children) {
                children.add(obj("role", edge.role, "node", node(source, edge.child, inImport)));
            }
            return obj("kind", kind, "span", obj("start", position.start, "end", position.end,
                            "line", line, "column", column), "name", name,
                    "ty", usable(type) ? type.toString() : null, "erased_type", erased(type),
                    "symbol", symbol, "alternatives", alternatives.isEmpty() ? null : alternatives,
                    "constant", constant(tree, element, type), "reference", reference,
                    "properties", ast.properties.isEmpty() ? null : ast.properties,
                    "children", children.isEmpty() ? null : children);
        }

        private static boolean insidePackage(TreePath path) {
            TreePath p = path.getParentPath();
            while (p != null) {
                if (p.getLeaf() instanceof PackageTree) return true;
                if (!(p.getLeaf() instanceof MemberSelectTree)) return false;
                p = p.getParentPath();
            }
            return false;
        }

        private Map<String, Object> label(Snapshot source, Ast ast, String name) {
            for (TreePath path = ast.path; path != null; path = path.getParentPath()) {
                if (path.getLeaf() instanceof LabeledStatementTree labeled && labeled.getLabel().contentEquals(name)) {
                    long offset = source.positions.getStartPosition(source.unit, labeled);
                    return obj("id", source.path + "#" + name + "@" + offset, "kind", "LABEL", "name", name);
                }
            }
            return null; // javac has already checked the label is in scope
        }

        private Element lookupScope(TreePath path) {
            Element direct = trees.getElement(path);
            if (direct != null) return direct;
            String name = path.getLeaf().toString();
            Element type = elements.getTypeElement(name);
            if (type != null) return type;
            Element pkg = elements.getPackageElement(name);
            return pkg != null ? pkg : elements.getModuleElement(name);
        }

        private boolean isScopePrefix(TreePath path, boolean module) {
            // A qualified prefix need not itself denote an importable module/package.
            String name = path.getLeaf().toString();
            TreePath parent = path.getParentPath();
            while (parent != null && parent.getLeaf() instanceof MemberSelectTree select) {
                String next = select.toString();
                if (!next.startsWith(name + ".")) break;
                if (module ? elements.getModuleElement(next) != null :
                        elements.getPackageElement(next) != null || elements.getTypeElement(next) != null) return true;
                parent = parent.getParentPath();
            }
            return false;
        }

        private Element denotation(TreePath path) {
            if (path.getLeaf() instanceof AnnotationTree annotation) {
                return trees.getElement(new TreePath(path, annotation.getAnnotationType()));
            }
            if (path.getLeaf() instanceof MethodInvocationTree call) {
                return trees.getElement(new TreePath(path, call.getMethodSelect()));
            }
            return trees.getElement(path);
        }

        private Map<String, Object> symbol(Element element) {
            for (var owner = element; owner != null; owner = owner.getEnclosingElement()) {
                if (owner instanceof TypeElement type) {
                    observed.putIfAbsent(id(type), type);
                    break;
                }
            }
            String desc = null;
            Element parent = element.getEnclosingElement();
            if (element instanceof ExecutableElement executable) desc = descriptor(executable);
            else if (element.getKind().isField() || element.getKind().name().equals("RECORD_COMPONENT")) {
                desc = descriptor(element.asType());
            }
            return obj("id", id(element), "kind", element.getKind().name(), "name", element.getSimpleName().toString(),
                    "owner", parent == null ? null : id(parent), "descriptor", desc,
                    "declaration_type", usable(element.asType()) ? element.asType().toString() : null,
                    "binary_name", element instanceof TypeElement type ? elements.getBinaryName(type).toString() : null);
        }

        private String id(Element element) {
            if (element instanceof QualifiedNameable qualified && qualified.getQualifiedName().length() > 0) {
                return qualified.getQualifiedName().toString();
            }
            if (element instanceof TypeElement type) {
                // javac's assigned binary name preserves identity for local and anonymous classes.
                return elements.getBinaryName(type).toString();
            }
            Element enclosing = element.getEnclosingElement();
            String owner = enclosing == null ? "" : id(enclosing);
            String name = element.getSimpleName().toString();
            if (element instanceof ExecutableElement executable) {
                return owner + "#" + name + "(" + String.join(",", executable.getParameters().stream()
                        .map(param -> sourceType(types.erasure(param.asType()))).toList()) + ")";
            }
            if (element.getKind().isField() || element.getKind().name().equals("RECORD_COMPONENT")) return owner + "#" + name;
            if (element instanceof TypeParameterElement) return owner + "<" + name + ">";
            TreePath path = trees.getPath(element);
            long offset = path == null ? -1 : trees.getSourcePositions().getStartPosition(path.getCompilationUnit(), path.getLeaf());
            return owner + "#" + name + (offset < 0 ? "" : "@" + offset);
        }

        private static String sourceType(TypeMirror mirror) {
            if (mirror instanceof DeclaredType declared && declared.asElement() instanceof TypeElement type) {
                return type.getQualifiedName().length() == 0 ? mirror.toString() : type.getQualifiedName().toString();
            }
            if (mirror instanceof ArrayType array) return sourceType(array.getComponentType()) + "[]";
            if (mirror.getKind().isPrimitive() || mirror.getKind() == TypeKind.VOID) {
                return mirror.getKind().name().toLowerCase(java.util.Locale.ROOT);
            }
            return mirror.toString();
        }

        private String descriptor(ExecutableElement method) {
            StringBuilder desc = new StringBuilder("(");
            for (var parameter : method.getParameters()) desc.append(descriptor(parameter.asType()));
            return desc.append(')').append(descriptor(method.getReturnType())).toString();
        }

        private String descriptor(TypeMirror type) {
            return switch (type.getKind()) {
                case BOOLEAN -> "Z"; case BYTE -> "B"; case SHORT -> "S"; case INT -> "I";
                case CHAR -> "C"; case LONG -> "J"; case FLOAT -> "F"; case DOUBLE -> "D";
                case VOID -> "V";
                case ARRAY -> "[" + descriptor(((ArrayType) type).getComponentType());
                // A classpath member that the application never calls can refer
                // to an absent optional library. javac retains its class symbol
                // as an ErrorType; erasure does not turn it into DECLARED.
                case DECLARED, ERROR -> {
                    var declared = (DeclaredType) type;
                    var element = (TypeElement) declared.asElement();
                    yield "L" + elements.getBinaryName(element).toString().replace('.', '/') + ";";
                }
                case TYPEVAR, INTERSECTION, WILDCARD -> descriptor(types.erasure(type));
                default -> throw new IllegalArgumentException("no JVM descriptor for " + type.getKind() + " " + type);
            };
        }

        private static boolean usable(TypeMirror type) {
            return type != null && type.getKind() != TypeKind.NONE && type.getKind() != TypeKind.PACKAGE &&
                    type.getKind() != TypeKind.MODULE && type.getKind() != TypeKind.OTHER;
        }

        private String erased(TypeMirror type) {
            if (!usable(type) || type.getKind() == TypeKind.ERROR) return null;
            if (type instanceof javax.lang.model.type.ExecutableType method) {
                // Retain javac's resolved specialization, not the declaration's
                // type variables or the type-use annotations from toString().
                return "(" + String.join(",", method.getParameterTypes().stream()
                        .map(parameter -> sourceType(types.erasure(parameter))).toList()) + ")"
                        + sourceType(types.erasure(method.getReturnType()));
            }
            return sourceType(types.erasure(type));
        }

        private static Map<String, Object> constant(Tree tree, Element element, TypeMirror type) {
            Object value = tree instanceof LiteralTree literal ? literal.getValue() : null;
            if (value == null && tree instanceof VariableTree && element instanceof VariableElement variable) {
                value = variable.getConstantValue();
            }
            if (value == null && tree instanceof JCTree jc && jc.type != null) {
                value = jc.type.constValue();  // JLS constant expressions, using javac's own folding.
            }
            if (tree.getKind() == Tree.Kind.NULL_LITERAL) return obj("kind", "NULL", "value", "null");
            if (value == null) return null;
            String kind = value instanceof String ? "STRING" : type == null ? value.getClass().getSimpleName() : type.getKind().name();
            if (value instanceof Integer integer && kind.equals("BOOLEAN")) value = integer != 0;
            // JSON strings are decoded as Unicode scalars by the Rust side.
            // Only strings with lone surrogate code units need the numeric arm.
            if (value instanceof String text && text.codePoints().anyMatch(c -> c >= 0xd800 && c <= 0xdfff)) {
                return obj("kind", kind, "value", "", "utf16", text.chars().boxed().toList());
            }
            // Preserve even an isolated Java UTF-16 code unit in a char literal.
            if (kind.equals("CHAR") && value instanceof Character character) value = (int) character;
            return obj("kind", kind, "value", value.toString());
        }

        private static String name(Tree tree) {
            if (tree instanceof IdentifierTree id) return id.getName().toString();
            if (tree instanceof MemberSelectTree select) return select.getIdentifier().toString();
            if (tree instanceof ClassTree klass) return klass.getSimpleName().toString();
            if (tree instanceof MethodTree method) return method.getName().toString();
            if (tree instanceof VariableTree var) return var.getName().toString();
            if (tree instanceof TypeParameterTree param) return param.getName().toString();
            if (tree instanceof MemberReferenceTree ref) return ref.getName().toString();
            if (tree instanceof LabeledStatementTree label) return label.getLabel().toString();
            if (tree instanceof BreakTree jump && jump.getLabel() != null) return jump.getLabel().toString();
            if (tree instanceof ContinueTree jump && jump.getLabel() != null) return jump.getLabel().toString();
            return null;
        }
    }

    /* ULTRAFAST_METADATA */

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
