import java.net.URI;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.HexFormat;
import org.springframework.data.web.PageableHandlerMethodArgumentResolver;
import org.springframework.http.HttpMethod;
import org.springframework.http.converter.StringHttpMessageConverter;
import org.springframework.test.web.servlet.request.MockMvcRequestBuilders;
import org.springframework.test.web.servlet.setup.MockMvcBuilders;
import org.springframework.web.bind.annotation.RestController;

public class RequestOracle {
    @RestController
    public static class Controller extends RequestProbe {}

    public static void main(String[] args) throws Exception {
        var controller = new Controller();
        var resolver = new PageableHandlerMethodArgumentResolver();
        controller.pageNames().customize(resolver);
        var mvc = MockMvcBuilders.standaloneSetup(controller)
                .setCustomArgumentResolvers(resolver)
                .setMessageConverters(new StringHttpMessageConverter(StandardCharsets.UTF_8))
                .build();
        for (String line : Files.readAllLines(Path.of(args[0]))) {
            String[] parts = line.split("\t", -1);
            var request = MockMvcRequestBuilders.request(HttpMethod.valueOf(parts[0]), URI.create(parts[1]));
            if (!parts[2].equals("-")) request.contentType(parts[2]);
            if (!parts[3].equals("-")) request.content(HexFormat.of().parseHex(parts[3]));
            var response = mvc.perform(request).andReturn().getResponse();
            System.out.println(response.getStatus() + "\t" + (response.getStatus() < 400
                    ? response.getContentAsString(StandardCharsets.UTF_8) : ""));
        }
    }
}
