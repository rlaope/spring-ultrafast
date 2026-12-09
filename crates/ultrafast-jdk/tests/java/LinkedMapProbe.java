import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Set;

public class LinkedMapProbe {
    public static void main(String[] args) {
        Map<String, Integer> map = new LinkedHashMap<>();
        Set<String> keys = map.keySet();
        map.put("Aa", 4);
        map.put("BB", 2);
        map.put("Z", 1);
        System.out.println(map.put("Aa", 3));
        System.out.println(map.get("BB"));
        System.out.println((Object) map);
        System.out.println(keys == map.keySet());
        System.out.println((Object) keys);
        System.out.println(keys.remove("BB"));
        System.out.println(map.get("BB") == null);
        map.put("BB", 9);
        map.put(null, 8);
        for (String key : keys) System.out.println(key);
        System.out.println(map.remove("Aa"));
        System.out.println(map.size());
        System.out.println((Object) map);
    }
}
