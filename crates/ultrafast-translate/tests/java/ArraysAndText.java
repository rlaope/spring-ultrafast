class ArraysAndText {
    static String dynamic(String s) { return s + ""; }
    static int side(int n) { System.out.print(n); return n; }
    public static void main(String[] args) {
        String text = "Caf\u00e9\ud83d\ude03";
        System.out.println(text.length());
        System.out.println((int) text.charAt(4));
        System.out.println(text == "Café😃");
        System.out.println(text == dynamic(text));
        System.out.println(text.equals(dynamic(text)));
        System.out.println(text.hashCode());
        char[] lone = {'\ud800', 'X', '\udc00'};
        System.out.println(lone);
        int[][] matrix = new int[side(2)][side(3)];
        System.out.println(matrix[1][2]);
        int[] row = matrix[1];
        row[2] = 42;
        for (int n : matrix[1]) System.out.print(n + " ");
        System.out.println();
        Object[] covariant = new String[1];
        try { covariant[0] = new Object(); }
        catch (ArrayStoreException e) { System.out.println(covariant[0]); }
        try { matrix[1][3] += side(1); }
        catch (ArrayIndexOutOfBoundsException e) { System.out.println("bounds before rhs"); }
        try { matrix[1][3] = side(1); }
        catch (ArrayIndexOutOfBoundsException e) { System.out.println("rhs before bounds"); }
        try { int[][] invalid = new int[side(0)][side(-1)]; }
        catch (NegativeArraySizeException e) { System.out.println("negative after dimensions"); }
    }
}
