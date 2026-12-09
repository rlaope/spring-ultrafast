import java.nio.charset.StandardCharsets;
import java.security.InvalidKeyException;
import java.security.MessageDigest;
import java.util.Base64;
import javax.crypto.Mac;
import javax.crypto.spec.SecretKeySpec;

public class CryptoProbe {
    static void print(byte[] bytes) {
        System.out.println(Base64.getUrlEncoder().withoutPadding().encodeToString(bytes));
    }

    public static void main(String[] args) throws Exception {
        byte[] key = new byte[20];
        for (int i = 0; i < key.length; i++) key[i] = 11;
        byte[] message = "Hi There".getBytes(StandardCharsets.UTF_8);
        Mac mac = Mac.getInstance("Hmac" + "SHA256");
        try {
            mac.doFinal(message);
        } catch (IllegalStateException ex) {
            System.out.println(ex.getMessage());
        }
        SecretKeySpec spec = new SecretKeySpec(key, "HmacSHA256");
        key[0] = 0;
        mac.init(spec);
        byte[] tag = mac.doFinal(message);
        String encoded = Base64.getUrlEncoder().withoutPadding().encodeToString(tag);
        // RFC 4231, case 1, represented as unpadded base64url.
        System.out.println(encoded.equals("sDRMYdjbOFNcqK_OrwvxK4gdwgDJgz2nJuk3bC4yz_c"));
        print(mac.doFinal(message));
        mac.init(new SecretKeySpec("Jefe".getBytes(StandardCharsets.UTF_8), "HmacSHA256"));
        // RFC 4231, case 2, represented as unpadded base64url.
        byte[] second = mac.doFinal("what do ya want for nothing?".getBytes(StandardCharsets.UTF_8));
        print(second);
        System.out.println(Base64.getUrlEncoder().withoutPadding().encodeToString(second)
                .equals("W9zBRr9gdU5qBCQmCJV1x1oAPwidJzmDnexYuWTsOEM"));
        print(mac.doFinal((byte[]) null));
        try {
            Mac.getInstance("HmacSHA256").init(null);
        } catch (InvalidKeyException ex) {
            System.out.println(ex.getMessage());
        }
        try {
            mac.init(null);
        } catch (InvalidKeyException ex) {
            System.out.println(ex.getMessage());
        }
        try {
            new SecretKeySpec(new byte[0], "HmacSHA256");
        } catch (IllegalArgumentException ex) {
            System.out.println(ex.getMessage());
        }
        try {
            new SecretKeySpec(null, "HmacSHA256");
        } catch (IllegalArgumentException ex) {
            System.out.println(ex.getMessage());
        }
        MessageDigest sha = MessageDigest.getInstance("SHA-256");
        sha.update((byte) 97);
        sha.update("bc".getBytes(StandardCharsets.UTF_8));
        print(sha.digest());
        print(sha.digest());
        sha.update("ignored".getBytes(StandardCharsets.UTF_8));
        sha.reset();
        print(sha.digest("abc".getBytes(StandardCharsets.UTF_8)));
        MessageDigest md5 = MessageDigest.getInstance("MD5");
        md5.update("abc".getBytes(StandardCharsets.UTF_8));
        print(md5.digest());
        print(md5.digest("".getBytes(StandardCharsets.UTF_8)));
        try {
            md5.update((byte[]) null);
        } catch (NullPointerException ex) {
            System.out.println(((Throwable) ex).getMessage());
        }
    }
}
