import java.math.BigDecimal;
import java.math.BigInteger;

public class MathProbe {
    public static void main(String[] args) {
        BigInteger a = BigInteger.valueOf(9223372036854775807L);
        BigInteger b = BigInteger.valueOf(-9223372036854775807L - 1L);
        BigInteger zero = BigInteger.valueOf(0L);
        BigInteger result = a.multiply(b).add(a).subtract(b);
        System.out.println(result.toString());
        System.out.println(result.signum());
        System.out.println(a.compareTo(b));
        System.out.println(a.compareTo(BigInteger.valueOf(9223372036854775807L)));
        System.out.println(a.add(zero) == a);
        System.out.println(zero.add(a) == a);
        System.out.println(a.subtract(zero) == a);
        System.out.println(a.multiply(zero) == zero);
        System.out.println(BigInteger.valueOf(-16L) == BigInteger.valueOf(-16L));
        System.out.println(BigInteger.valueOf(-17L) == BigInteger.valueOf(-17L));
        Object erasedInteger = result;
        System.out.println(erasedInteger.hashCode());
        System.out.println(erasedInteger.equals(a.multiply(b).add(a).subtract(b)));
        System.out.println(erasedInteger.toString());
        BigDecimal d = BigDecimal.valueOf(100L, 2);
        BigDecimal e = BigDecimal.valueOf(1L);
        System.out.println(d.scale());
        System.out.println(d.unscaledValue().toString());
        System.out.println(d.compareTo(e));
        System.out.println(d.equals(e));
        System.out.println(d.equals(BigDecimal.valueOf(100L, 2)));
        System.out.println(BigDecimal.valueOf(10L) == BigDecimal.valueOf(10L, 0));
        System.out.println(BigDecimal.valueOf(0L, 15) == BigDecimal.valueOf(0L, 15));
        System.out.println(BigDecimal.valueOf(0L, 16) == BigDecimal.valueOf(0L, 16));
        System.out.println(BigDecimal.valueOf(100L, 8).toString());
        System.out.println(BigDecimal.valueOf(100L, 9).toString());
        System.out.println(BigDecimal.valueOf(-78273L, -21).toString());
        System.out.println(BigDecimal.valueOf(0L, 2147483647).toString());
        System.out.println(BigDecimal.valueOf(1L, -2147483648).toString());
        System.out.println(BigDecimal.valueOf(-9223372036854775807L - 1L, 2).toString());
        Object erasedDecimal = d;
        System.out.println(erasedDecimal.toString());
        System.out.println(erasedDecimal.hashCode());
        System.out.println(erasedDecimal.equals(BigDecimal.valueOf(100L, 2)));
        try { a.add(null); } catch (NullPointerException error) { System.out.println("null integer"); }
        try { d.compareTo(null); } catch (NullPointerException error) { System.out.println("null decimal"); }
    }
}
