package io.github.raeperd.realworld.infrastructure.jwt;

import tools.jackson.databind.ObjectMapper;
import io.github.raeperd.realworld.application.user.JacksonGolden;

public class JwtGolden {
    public static void run(ObjectMapper mapper) {
        var payload = mapper.readValue("{\"name\":\"jwt@example.test\",\"iat\":4102444800,\"sub\":\"9223372036854775807\"}", UserJWTPayload.class);
        System.out.println(payload.toString());
        System.out.println(payload.getUserId());
        System.out.println(mapper.writeValueAsString(payload));
        JacksonGolden.rejects(mapper, "{\"sub\":null,\"iat\":1}", UserJWTPayload.class);
        JacksonGolden.rejects(mapper, "{\"iat\":1}", UserJWTPayload.class);
    }
}
