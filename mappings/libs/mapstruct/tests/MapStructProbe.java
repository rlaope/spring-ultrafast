import org.mapstruct.Mapper;
import org.mapstruct.Mapping;
import org.mapstruct.factory.Mappers;

public class MapStructProbe {
    public record Person(String name, int age) {}
    public record View(String title, int years) {}

    @Mapper(componentModel = "default")
    public interface PersonMapper {
        @Mapping(target = "title", source = "name")
        @Mapping(target = "years", source = "age")
        View make(Person person);
    }

    public static void main(String[] args) {
        PersonMapper mapper = Mappers.getMapper(PersonMapper.class);
        View view = mapper.make(new Person("Ada", 27));
        System.out.println(view.title() + ":" + view.years());
        System.out.println(mapper.make(null) == null);
        System.out.println(mapper != Mappers.getMapper(PersonMapper.class));
        System.out.println(mapper.make(new Person(null, 0)).title() == null);
    }
}
