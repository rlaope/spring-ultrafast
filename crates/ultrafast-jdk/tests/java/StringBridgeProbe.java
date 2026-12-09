public class StringBridgeProbe {
    static final RuntimeException failure = new RuntimeException();

    static class View implements CharSequence {
        final String value;
        View(String value) { this.value = value; }
        public int length() { throw failure; }
        public char charAt(int i) { throw failure; }
        public CharSequence subSequence(int from, int to) { throw failure; }
        public String toString() {
            if (value == null) throw failure;
            return value;
        }
    }

    public static void main(String[] args) {
        String text = "a😀b\ud800c";
        System.out.println(text.contains("😀"));
        System.out.println(text.contains("\ude00b"));
        System.out.println(text.contains(new View("\ud800c")));
        System.out.println(text.contains(new View("")));
        System.out.println(text.contains(new View("missing")));
        try { text.contains(null); } catch (NullPointerException e) { System.out.println("null sequence"); }
        try { text.contains(new View(null)); } catch (RuntimeException e) { System.out.println(e == failure); }
        byte[] utf8 = new byte[] {65, (byte) 0xf0, (byte) 0x9f, (byte) 0x98, (byte) 0x80, (byte) 0xed, (byte) 0xa0, (byte) 0x80};
        String decoded = new String(utf8);
        utf8[0] = 66;
        System.out.println(decoded);
        System.out.println(decoded.length());
        char[] chars = {'a', '\ud800', 'b'};
        String copy = new String(chars);
        chars[1] = 'x';
        System.out.println((int) copy.charAt(1));
        System.out.println(copy == new String(new char[] {'a', '\ud800', 'b'}));
        try { new String((byte[]) null); } catch (NullPointerException e) { System.out.println("null bytes"); }
        try { new String((char[]) null); } catch (NullPointerException e) { System.out.println("null chars"); }
    }
}
