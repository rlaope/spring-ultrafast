package labels;

class Labels {
    int next(int n) {
        outer: while (n < 10) {
            inner: for (int i = 0; i < n; i++) {
                if (i == 5) break outer;
                if (i == 4) continue inner;
            }
            n++;
        }
        return n;
    }
}
