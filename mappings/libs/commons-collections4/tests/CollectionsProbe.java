import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Iterator;
import java.util.List;
import java.util.Map;
import java.util.Set;
import org.apache.commons.collections4.CollectionUtils;
import org.apache.commons.collections4.MapUtils;

public class CollectionsProbe {
    public static void main(String[] args) {
        List<String> source = new ArrayList<>();
        source.add("alpha");
        source.add("beta");
        source.add("alpha");
        Set<String> destination = new HashSet<>();
        System.out.println(CollectionUtils.addAll(destination, source.iterator()));
        System.out.println(CollectionUtils.addAll(destination, source.iterator()));
        System.out.println(destination.size());
        List<String> empty = new ArrayList<>();
        System.out.println(CollectionUtils.addAll(destination, empty.iterator()));
        try {
            CollectionUtils.addAll(null, source.iterator());
        } catch (NullPointerException e) {
            System.out.println(((Throwable) e).getMessage());
        }
        try {
            CollectionUtils.addAll(destination, (Iterator<String>) null);
        } catch (NullPointerException e) {
            System.out.println(((Throwable) e).getMessage());
        }

        Map<String, String> map = new HashMap<>();
        String original = "value";
        String fallback = "fallback";
        map.put("present", original);
        map.put("nil", null);
        map.put(null, "null-key");
        System.out.println(MapUtils.getObject(map, "present") == original);
        System.out.println(MapUtils.getObject(map, "present", fallback) == original);
        System.out.println(MapUtils.getObject(map, "missing") == null);
        System.out.println(MapUtils.getObject(map, "missing", fallback) == fallback);
        System.out.println(MapUtils.getObject(map, "nil", fallback) == fallback);
        System.out.println(MapUtils.getObject(map, null));
        System.out.println(MapUtils.getObject(null, "present") == null);
        System.out.println(MapUtils.getObject(null, "present", fallback) == fallback);
    }
}
