import module java.base;

sealed interface Shape permits Circle, Point {
    String name();
}

record Circle(int r) implements Shape {
    public String name() { return "circle"; }
}

final class Point implements Shape {
    public String name() { return "point"; }
}

class ModernProbe {
    static List<String> labels() { return List.of("shape"); }

    static String render(Shape shape) {
        return switch (shape) {
            case Circle(int radius) when radius > 0 -> """
                big
                """ + radius;
            case Circle c -> c.name();
            case Point _ -> "small";
        };
    }
}
