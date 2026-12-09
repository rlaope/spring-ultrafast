package io.github.rlaope.ultrafast.starter;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.nio.charset.StandardCharsets;
import java.time.Duration;
import java.util.List;
import java.util.stream.IntStream;

import jakarta.servlet.http.HttpServletRequest;
import jakarta.servlet.http.HttpServletResponse;
import org.junit.jupiter.api.Test;
import org.springframework.boot.SpringApplication;
import org.springframework.boot.autoconfigure.EnableAutoConfiguration;
import org.springframework.boot.tomcat.TomcatWebServer;
import org.springframework.boot.web.server.servlet.context.ServletWebServerApplicationContext;
import org.springframework.context.annotation.Configuration;
import org.springframework.context.annotation.Import;
import org.springframework.web.bind.annotation.PostMapping;
import org.springframework.web.bind.annotation.RequestParam;
import org.springframework.web.bind.annotation.RestController;

class StarterTest {
    @Test
    void hyperDispatchesConcurrentFormRequestsThroughSpringMvc() throws Exception {
        try (var context = (ServletWebServerApplicationContext) SpringApplication.run(TestApp.class,
                "--server.port=0", "--server.address=127.0.0.1", "--server.servlet.context-path=/test")) {
            var server = (TomcatWebServer) context.getWebServer();
            assertEquals("io.github.rlaope.ultrafast.starter.HyperProtocol",
                    server.getTomcat().getConnector().getProtocolHandler().getClass().getName());
            assertTrue(server.getPort() > 0);
            var uri = URI.create("http://127.0.0.1:" + server.getPort() + "/test/echo?q=%C3%A9");
            try (var client = HttpClient.newBuilder().version(HttpClient.Version.HTTP_1_1).build()) {
                var requests = IntStream.range(0, 24).mapToObj(i -> client.sendAsync(HttpRequest.newBuilder(uri)
                                .timeout(Duration.ofSeconds(10))
                                .header("Content-Type", "application/x-www-form-urlencoded; charset=UTF-8")
                                .POST(HttpRequest.BodyPublishers.ofString("value=" + i)).build(),
                        HttpResponse.BodyHandlers.ofString(StandardCharsets.UTF_8))).toList();
                for (int i = 0; i < requests.size(); i++) {
                    var response = requests.get(i).get();
                    assertEquals(200, response.statusCode());
                    assertEquals(i + ":é:127.0.0.1:" + server.getPort(), response.body());
                    assertEquals(List.of("one", "two"), response.headers().allValues("X-Result"));
                }
            }
        }
    }

    @Configuration(proxyBeanMethods = false)
    @EnableAutoConfiguration
    @Import(EchoController.class)
    static class TestApp { }

    @RestController
    static class EchoController {
        @PostMapping("/echo")
        String echo(@RequestParam String value, @RequestParam String q,
                HttpServletRequest request, HttpServletResponse response) {
            response.addHeader("X-Result", "one");
            response.addHeader("X-Result", "two");
            return value + ":" + q + ":" + request.getRemoteAddr() + ":" + request.getLocalPort();
        }
    }
}
