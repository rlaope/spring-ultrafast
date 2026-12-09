import com.fasterxml.jackson.core.JsonParseException;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

public class Jackson2TreeProbe {
    public static void main(String[] args) throws Exception {
        ObjectMapper mapper = new ObjectMapper();
        JsonNode root = mapper.readTree("{\"s\":\"hello \\u2603\",\"b\":true,\"n\":9223372036854775808,\"a\":[3,\"a\",null],\"replace\":1,\"replace\":2}");
        System.out.println(root.isObject() + ":" + root.size());
        System.out.println(root.get("s").isTextual() + ":" + root.get("s").textValue());
        System.out.println(root.get("s") == root.path("s"));
        System.out.println(root.get("b").booleanValue());
        System.out.println(root.get("b") == mapper.readTree("true"));
        System.out.println(root.get("n").longValue());
        JsonNode array = root.get("a");
        System.out.println(array.isArray() + ":" + array.size());
        System.out.println(array.get(0).intValue() + ":" + array.path(1).textValue());
        System.out.println(array.get(2).isNull());
        System.out.println(array.get(2) == mapper.readTree("null"));
        System.out.println(array.get(-1) == null);
        System.out.println(array.path(3).isMissingNode());
        System.out.println(root.get("missing") == null);
        System.out.println(root.path("missing") == array.path(-1));
        System.out.println(root.path("missing") == mapper.readTree(" \t\n"));
        System.out.println(root.get("replace").intValue());
        System.out.println(mapper.readTree("19.75").intValue());
        System.out.println(mapper.readTree("-0").longValue());
        System.out.println(mapper.readTree("{} []").isObject());
        System.out.println(mapper.readTree("{\"\\ud800\":\"\\ud800\"}").get("\ud800").textValue().charAt(0) == '\ud800');
        try {
            mapper.readTree("{broken}");
        } catch (JsonParseException e) {
            System.out.println(((Throwable) e).getMessage());
        }
        try {
            mapper.readTree((String) null);
        } catch (IllegalArgumentException e) {
            System.out.println("null input rejected");
        }
    }
}
