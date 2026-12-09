import jakarta.persistence.CascadeType;
import jakarta.persistence.FetchType;
import jakarta.persistence.GenerationType;

public class JpaEnumsProbe {
    static void show(Enum<?> value) {
        System.out.println(value.name() + ":" + value.ordinal() + ":" + value);
    }
    public static void main(String[] args) {
        for (CascadeType value : CascadeType.values()) show(value);
        for (FetchType value : FetchType.values()) show(value);
        for (GenerationType value : GenerationType.values()) show(value);
        System.out.println(CascadeType.ALL == CascadeType.valueOf("ALL"));
        System.out.println(CascadeType.PERSIST == CascadeType.valueOf("PERSIST"));
        System.out.println(CascadeType.MERGE == CascadeType.valueOf("MERGE"));
        System.out.println(CascadeType.REMOVE == CascadeType.valueOf("REMOVE"));
        System.out.println(CascadeType.REFRESH == CascadeType.valueOf("REFRESH"));
        System.out.println(CascadeType.DETACH == CascadeType.valueOf("DETACH"));
        System.out.println(FetchType.LAZY == FetchType.valueOf("LAZY"));
        System.out.println(FetchType.EAGER == FetchType.valueOf("EAGER"));
        System.out.println(GenerationType.TABLE == GenerationType.valueOf("TABLE"));
        System.out.println(GenerationType.SEQUENCE == GenerationType.valueOf("SEQUENCE"));
        System.out.println(GenerationType.IDENTITY == GenerationType.valueOf("IDENTITY"));
        System.out.println(GenerationType.UUID == GenerationType.valueOf("UUID"));
        System.out.println(GenerationType.AUTO == GenerationType.valueOf("AUTO"));
        CascadeType[] first = CascadeType.values();
        first[0] = null;
        System.out.println(CascadeType.values()[0] == CascadeType.ALL);
        try {
            GenerationType.valueOf("bogus");
        } catch (IllegalArgumentException e) {
            System.out.println(e.getMessage());
        }
        try {
            FetchType.valueOf(null);
        } catch (NullPointerException e) {
            System.out.println(((Throwable) e).getMessage());
        }
    }
}
