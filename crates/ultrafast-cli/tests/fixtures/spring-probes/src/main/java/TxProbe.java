class TxProbe {
    @org.springframework.transaction.annotation.Transactional
    public void mutate() { throw new RuntimeException(); }
}
