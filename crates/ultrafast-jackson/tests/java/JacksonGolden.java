package io.github.raeperd.realworld.application.user;

import io.github.raeperd.realworld.application.article.comment.CommentGolden;
import io.github.raeperd.realworld.application.article.ArticleGolden;
import io.github.raeperd.realworld.application.tag.TagGolden;
import io.github.raeperd.realworld.infrastructure.jwt.JwtGolden;
import tools.jackson.databind.ObjectMapper;

import static com.fasterxml.jackson.annotation.JsonTypeInfo.As.WRAPPER_OBJECT;
import static com.fasterxml.jackson.annotation.JsonTypeInfo.Id.NAME;

public class JacksonGolden {
    public static void main(String[] args) {
        var mapper = new ObjectMapper();
        roundTrip(mapper, new UserLoginRequestDTO("a@example.test", "a\"ß한\n"), UserLoginRequestDTO.class);
        roundTrip(mapper, new UserPostRequestDTO("a@example.test", "alice", "secret"), UserPostRequestDTO.class);
        roundTrip(mapper, new UserPutRequestDTO(null, null, "p", "", null), UserPutRequestDTO.class);
        roundTrip(mapper, new UserModel("a@example.test", "alice", "token", "", ""), UserModel.class);
        roundTrip(mapper, new ProfileModel(new ProfileModel.ProfileModelNested("alice", null, "", false)), ProfileModel.class);
        System.out.println(mapper.writeValueAsString(mapper.readValue("{\"user\":{\"password\":7,\"spare\":true}}", UserLoginRequestDTO.class)));
        rejects(mapper, "{\"other\":{}}", UserLoginRequestDTO.class);
        rejects(mapper, "{\"user\":{},\"other\":{}}", UserLoginRequestDTO.class);
        rejects(mapper, "{\"user\":{},\"user\":{}}", UserLoginRequestDTO.class);
        System.out.println(NAME.ordinal());
        System.out.println(WRAPPER_OBJECT.name());
        rejects(mapper, "{\"user\":{}}{}", UserLoginRequestDTO.class);
        rejects(mapper, "{\"user\":[]}", UserLoginRequestDTO.class);
        rejects(mapper, "{\"user\":null}", UserLoginRequestDTO.class);
        System.out.println(mapper.writeValueAsString(mapper.readValue("null", UserLoginRequestDTO.class)));
        CommentGolden.run(mapper);
        ArticleGolden.run(mapper);
        TagGolden.run(mapper);
        JwtGolden.run(mapper);
    }

    public static <T> void roundTrip(ObjectMapper mapper, T value, Class<T> type) {
        String json = mapper.writeValueAsString(value);
        System.out.println(json);
        System.out.println(mapper.writeValueAsString(mapper.readValue(json, type)));
    }

    public static void rejects(ObjectMapper mapper, String json, Class<?> type) {
        try {
            mapper.readValue(json, type);
            System.out.println("accepted");
        } catch (RuntimeException ex) {
            System.out.println(ex.getClass().getName());
        }
    }
}
