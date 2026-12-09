package io.github.raeperd.realworld.application.article.comment;

import io.github.raeperd.realworld.application.user.JacksonGolden;
import io.github.raeperd.realworld.application.user.ProfileModel.ProfileModelNested;
import java.time.Instant;
import java.time.ZoneId;
import java.util.List;
import tools.jackson.databind.ObjectMapper;

public class CommentGolden {
    public static void run(ObjectMapper mapper) {
        JacksonGolden.roundTrip(mapper, new CommentPostRequestDTO("a\r\t\u001f💬"), CommentPostRequestDTO.class);
        var time = Instant.ofEpochSecond(1760000000L, 120000000L).atZone(ZoneId.of("Asia/Seoul"));
        var author = new ProfileModelNested("alice", "", "", false);
        var comment = new CommentModel.CommentModelNested(9, "body", time, time, author);
        JacksonGolden.roundTrip(mapper, new CommentModel(comment), CommentModel.class);
        JacksonGolden.roundTrip(mapper, new MultipleCommentModel(List.of(comment, comment)), MultipleCommentModel.class);
    }
}
