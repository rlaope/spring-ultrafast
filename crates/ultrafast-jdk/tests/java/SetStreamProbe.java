import java.util.ArrayList;
import java.util.Collection;
import java.util.Set;
import java.util.stream.Collectors;

public class SetStreamProbe {
    public static void main(String[] args) {
        Collection<Integer> source = new ArrayList<>();
        for (int i = 0; i < 30; i++) {
            source.add(i % 2 == 0 ? 37 - i : null);
        }
        Set<Integer> set = source.stream().map(x -> x).collect(Collectors.toSet());
        System.out.println(set.size());
        System.out.println(set.contains(null));
        System.out.println(set.contains(37));
        System.out.println(!set.add(37));
        System.out.println(set.add(99));
        System.out.println((Object) set);
        Set<Integer> empty = source.stream().filter(x -> false).collect(Collectors.toSet());
        System.out.println(empty.size());
        System.out.println(empty.add(null));
    }
}
