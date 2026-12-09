public class Launch {
    private final String prefix;
    Launch(String prefix) { this.prefix = prefix; }

    class Writer {
        String render(Payload payload) { return prefix + ":" + payload; }
    }

    public static void main(String[] args) {
        Launch outer = new Launch(args[0]);
        Writer writer = outer.new Writer();
        Transform<String, Payload> make = text -> new Payload(Status.QUEUED, text);
        System.out.println(writer.render(make.apply("job")));
        System.out.println(Status.values()[0].ordinal());
        System.out.println(Math.max(-17, args[0].length()));
    }
}
