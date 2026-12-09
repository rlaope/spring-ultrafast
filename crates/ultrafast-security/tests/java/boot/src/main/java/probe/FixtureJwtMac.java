package probe;

import java.nio.charset.StandardCharsets;
import java.util.Base64;
import javax.crypto.Mac;
import javax.crypto.spec.SecretKeySpec;

/** HS256 verification for one known subject in this HTTP fixture only. */
final class FixtureJwtMac {
    private static final String ALGORITHM = "HmacSHA256";
    private static final byte[] TEST_KEY = "ultrafast-http-security-fixture-key".getBytes(StandardCharsets.UTF_8);
    private static final String HEADER = "eyJhbGciOiJIUzI1NiJ9";
    private static final String PAYLOAD = "eyJzdWIiOiJhbGljZSJ9";

    static boolean accepts(String authorization) {
        if (authorization == null || !authorization.startsWith("Bearer ")) {
            return false;
        }
        String[] parts = authorization.substring(7).split("\\.", -1);
        if (parts.length != 3 || !HEADER.equals(parts[0]) || !PAYLOAD.equals(parts[1])) {
            return false;
        }
        try {
            Mac verifier = Mac.getInstance("HmacSHA256");
            verifier.init(new SecretKeySpec(TEST_KEY, ALGORITHM));
            byte[] message = parts[0].concat(".").concat(parts[1]).getBytes(StandardCharsets.UTF_8);
            String expected = Base64.getUrlEncoder().withoutPadding().encodeToString(verifier.doFinal(message));
            String signature = parts[2];
            if (expected.length() != signature.length()) {
                return false;
            }
            int difference = 0;
            for (int i = 0; i < expected.length(); i++) {
                difference |= expected.charAt(i) ^ signature.charAt(i);
            }
            return difference == 0;
        } catch (Exception failure) {
            throw new IllegalStateException(failure);
        }
    }
}
