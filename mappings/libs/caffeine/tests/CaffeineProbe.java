import com.github.benmanes.caffeine.cache.Cache;
import com.github.benmanes.caffeine.cache.Caffeine;

public class CaffeineProbe {
    static class Key {
        int id;
        Key(int id) { this.id = id; }
        @Override public int hashCode() { return 7; }
        @Override public boolean equals(Object other) {
            return other instanceof Key && id == ((Key) other).id;
        }
    }

    public static void main(String[] args) {
        Cache<Key, Object> cache = Caffeine.newBuilder().build();
        Cache<Key, Object> separate = Caffeine.newBuilder().build();
        Key original = new Key(1);
        Key equal = new Key(1);
        Key collision = new Key(2);
        Object token = new Object();
        cache.put(original, token);
        System.out.println(cache.getIfPresent(equal) == token);
        System.out.println(cache.getIfPresent(collision) == null);
        System.out.println(separate.getIfPresent(original) == null);
        System.out.println(cache.get(equal, k -> new Object()) == token);
        System.out.println(cache.get(collision, k -> k) == collision);
        System.out.println(cache.estimatedSize());
        cache.invalidate(equal);
        System.out.println(cache.getIfPresent(original) == null);
        System.out.println(cache.get(original, k -> null) == null);
        System.out.println(cache.getIfPresent(original) == null);
        IllegalStateException error = new IllegalStateException();
        try {
            cache.get(original, k -> { throw error; });
        } catch (IllegalStateException e) {
            System.out.println(e == error);
        }
        System.out.println(cache.get(original, k -> token) == token);
        cache.invalidateAll();
        try {
            cache.get(original, k -> cache.get(k, nested -> token));
        } catch (IllegalStateException e) {
            System.out.println(((Throwable) e).getMessage());
        }
        System.out.println(cache.getIfPresent(original) == null);
        System.out.println(cache.get(original, k -> token) == token);
        try {
            cache.put(null, token);
        } catch (NullPointerException e) {
            System.out.println("null key rejected");
        }
        try {
            cache.put(original, null);
        } catch (NullPointerException e) {
            System.out.println("null put rejected");
        }
        try {
            cache.get(original, null);
        } catch (NullPointerException e) {
            System.out.println("null function rejected even on a hit");
        }
        cache.invalidateAll();
        cache.cleanUp();
        System.out.println(cache.estimatedSize());
    }
}
