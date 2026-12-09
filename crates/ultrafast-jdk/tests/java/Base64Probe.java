import java.util.Base64;

public class Base64Probe {
    public static void main(String[] args) {
        Base64.Encoder padded = Base64.getUrlEncoder();
        Base64.Encoder unpadded = padded.withoutPadding();
        Base64.Decoder decoder = Base64.getUrlDecoder();
        System.out.println(padded == Base64.getUrlEncoder());
        System.out.println(decoder == Base64.getUrlDecoder());
        System.out.println(unpadded == unpadded.withoutPadding());
        byte[] sample = {(byte) 251, (byte) 255};
        System.out.println(padded.encodeToString(sample));
        System.out.println(unpadded.encodeToString(sample));
        System.out.println(padded.encodeToString(new byte[0]));
        byte[] output = decoder.decode("-_8=");
        System.out.println(output[0] + ":" + output[1]);
        System.out.println(decoder.decode("-_8")[1]);
        System.out.println(decoder.decode("-___")[2]);
        System.out.println(decoder.decode("_x==")[0]);
        System.out.println(decoder.decode("").length);
        for (String bad : new String[] {"+w==", "QQ=", "QQ===", "Q", "QQ\n", "=AAA", "éééé", "AAA=A"}) {
            try {
                decoder.decode(bad);
                System.out.println("unexpected success: " + bad);
            } catch (IllegalArgumentException expected) {
                System.out.println("invalid encoding");
            }
        }
        try {
            decoder.decode((String) null);
            System.out.println("unexpected success");
        } catch (NullPointerException expected) {
            System.out.println("null decode");
        }
        try {
            padded.encodeToString(null);
            System.out.println("unexpected success");
        } catch (NullPointerException expected) {
            System.out.println("null encode");
        }
    }
}
