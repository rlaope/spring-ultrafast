public class CaseProbe {
    public static void main(String[] args) {
        System.out.println("PetClinic".equalsIgnoreCase("pETCLINIC"));
        System.out.println("Σ".equalsIgnoreCase("ς"));
        System.out.println("i".equalsIgnoreCase("İ"));
        System.out.println("I".equalsIgnoreCase("ı"));
        System.out.println("K".equalsIgnoreCase("K"));
        System.out.println("ß".equalsIgnoreCase("SS"));
        System.out.println("𐐀".equalsIgnoreCase("𐐨"));
        System.out.println("𐐀".equalsIgnoreCase("𐐩"));
        System.out.println("\u1c89".equalsIgnoreCase("\u1c8a"));
        System.out.println("𐐀".substring(1).equalsIgnoreCase("𐐨".substring(1)));
        System.out.println("𐐀".substring(1).equalsIgnoreCase("𐐀".substring(1)));
        System.out.println("".equalsIgnoreCase(""));
        System.out.println("x".equalsIgnoreCase(null));
    }
}
