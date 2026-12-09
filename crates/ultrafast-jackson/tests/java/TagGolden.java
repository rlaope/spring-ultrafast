package io.github.raeperd.realworld.application.tag;

import io.github.raeperd.realworld.application.user.JacksonGolden;
import java.util.Set;
import tools.jackson.databind.ObjectMapper;

public class TagGolden {
    public static void run(ObjectMapper mapper) {
        Set<String> tags = new java.util.HashSet<>();
        tags.add("rust");
        JacksonGolden.roundTrip(mapper, new TagsModel(tags), TagsModel.class);
    }
}
