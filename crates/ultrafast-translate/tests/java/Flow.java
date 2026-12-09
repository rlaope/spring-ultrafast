class Flow {
    static int sum(int limit) {
        int total = 0;
        for (int i = 0; i < limit; i++) {
            if (i == 3) continue;
            if (i == 7) break;
            total += i;
        }
        return total;
    }
    static int lateReturn() {
        try { return 1; }
        finally { System.out.println("finally"); }
    }
    public static void main(String[] args) {
        int n = 2;
        do { n--; } while (n > 0);
        System.out.println(n);
        System.out.println(sum(9));
        System.out.println(lateReturn());
    }
}
