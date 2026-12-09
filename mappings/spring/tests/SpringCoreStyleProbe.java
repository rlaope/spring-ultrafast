import org.springframework.core.style.ToStringCreator;
import org.springframework.util.Assert;

public class SpringCoreStyleProbe {
    static class Owner {
        @Override public String toString() { return "owner callback"; }
    }

    static class Key {
        int hashes;
        @Override public int hashCode() { ++hashes; return 19; }
        @Override public String toString() { return "custom key"; }
    }

    static class Broken {
        final IllegalStateException failure = new IllegalStateException("broken");
        @Override public String toString() { throw failure; }
    }

    public static void main(String[] args) {
        Owner owner = new Owner();
        ToStringCreator creator = new ToStringCreator(owner);
        Integer id = 7;
        System.out.println(creator.append("id", id) == creator);
        creator.append("name", "Milo\uD83D\uDC31").append("active", true)
            .append("count", -11).append("absent", null).append("owner", owner)
            .append("pets", new String[] {"Milo", null})
            .append("class", Owner.class).append("list", java.util.List.of("a", "b"));
        System.out.println(creator.toString());
        System.out.println(creator.toString());
        System.out.println(new ToStringCreator(new int[] {1, 2}).toString());
        System.out.println(new ToStringCreator(owner).append(null, new int[0]).toString());
        Key key = new Key();
        java.util.Map<Object, Object> map = new java.util.LinkedHashMap<>();
        System.out.println(new ToStringCreator(owner).append("empty", map).toString());
        map.put(key, "first");
        map.put(null, null);
        System.out.println(new ToStringCreator(owner).append("map", map).toString());
        System.out.println(key.hashes);
        Broken broken = new Broken();
        ToStringCreator failed = new ToStringCreator(owner);
        try { failed.append("bad", broken); }
        catch (IllegalStateException e) { System.out.println(e == broken.failure); }
        System.out.println(failed.append("next", true).toString());
        try { new ToStringCreator(null); }
        catch (IllegalArgumentException e) { System.out.println(e.getMessage()); }
        Assert.notNull(owner, "unused");
        Assert.state(true, "unused");
        try { Assert.notNull(null, "missing \uD800\u00E9"); }
        catch (IllegalArgumentException e) { System.out.println(e.getMessage()); }
        try { Assert.state(false, "why"); }
        catch (IllegalStateException e) { System.out.println(e.getMessage()); }
        try { Assert.state(false, (String) null); }
        catch (IllegalStateException e) { System.out.println(e.getMessage() == null); }
    }
}
