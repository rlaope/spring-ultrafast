package io.github.raeperd.realworld.application.article;

import io.github.raeperd.realworld.application.user.JacksonGolden;
import io.github.raeperd.realworld.application.user.ProfileModel.ProfileModelNested;
import java.time.Instant;
import java.time.ZoneId;
import java.util.List;
import java.util.Set;
import tools.jackson.databind.ObjectMapper;

public class ArticleGolden {
    public static void run(ObjectMapper mapper) {
        JacksonGolden.roundTrip(mapper, new ArticlePutRequestDTO("a", null, "b"), ArticlePutRequestDTO.class);
        var input = mapper.readValue("{\"article\":{\"title\":\"a\",\"body\":\"b\",\"description\":\"d\",\"tagList\":[\"java\",\"rust\",\"java\"]}}", ArticlePostRequestDTO.class);
        System.out.println(input.tagList().size());
        System.out.println(input.tagList().contains(new io.github.raeperd.realworld.domain.article.tag.Tag("rust")));
        System.out.println(mapper.writeValueAsString(input));
        System.out.println(mapper.writeValueAsString(mapper.readValue("{\"article\":{\"title\":\"a\",\"tagList\":[]}}", ArticlePostRequestDTO.class)));
        var time = Instant.ofEpochSecond(1760000000L, 0L).atZone(ZoneId.of("Asia/Seoul"));
        var author = new ProfileModelNested("alice", "", "", true);
        Set<String> tags = new java.util.HashSet<>();
        tags.add("rust");
        var article = new ArticleModel.ArticleModelNested("a", "A", "d", "b", tags, time, time, true, 2, author);
        JacksonGolden.roundTrip(mapper, new ArticleModel(article), ArticleModel.class);
        JacksonGolden.roundTrip(mapper, new MultipleArticleModel(List.of(article, article), 2), MultipleArticleModel.class);
    }
}
