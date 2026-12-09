package io.github.raeperd.realworld.domain.article;

import io.github.raeperd.realworld.domain.article.comment.Comment;
import io.github.raeperd.realworld.domain.article.comment.CommentService;
import io.github.raeperd.realworld.domain.article.tag.TagService;
import io.github.raeperd.realworld.domain.user.ProfileService;
import io.github.raeperd.realworld.domain.user.UserFindService;
import io.github.raeperd.realworld.domain.user.UserName;
import io.github.raeperd.realworld.domain.user.UserRemoval;
import org.springframework.data.domain.Page;
import org.springframework.data.domain.Pageable;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.PathVariable;
import org.springframework.web.bind.annotation.RestController;

@RestController
public class Probe {
    private final JpaWitnesses jpa;
    private final CommentService comments;
    private final UserRemoval removal;
    private final AuditPrecision audit;

    Probe(JpaWitnesses jpa, CommentService comments, UserRemoval removal, AuditPrecision audit) {
        this.jpa = jpa;
        this.comments = comments;
        this.removal = removal;
        this.audit = audit;
    }

    @GetMapping("/articles/__jpa/{operation}")
    public String probe(@PathVariable("operation") String operation, Pageable pageable) {
        try {
            if (operation.equals("detached")) {
                return "" + comments.getComments("jpa-first").size();
            }
            if (operation.equals("insert-comment")) {
                Comment comment = comments.createComment(7001L, "jpa-first", "fresh comment");
                return (comment.getId() != null) + ":" + (comment.getCreatedAt() != null);
            }
            if (operation.equals("cascade-remove-followees")) {
                removal.deleteFollowingGraph();
                return removal.followingGraphIsGone();
            }
            if (operation.equals("audit-storage-precision")) {
                audit.write(0L, 123456499L);
                String below = audit.read();
                audit.write(0L, 123456500L);
                String half = audit.read();
                audit.write(-1L, 999999500L);
                return below + "/" + half + "/" + audit.read();
            }
            return jpa.observe(operation, pageable);
        } catch (Throwable error) {
            if (operation.equals("detached")) {
                return error.getClass().getName();
            }
            return error.getClass().getName() + ": " + error.getMessage();
        }
    }
}

@Service
class JpaWitnesses {
    private final ArticleRepository articles;
    private final UserFindService users;
    private final ProfileService profiles;
    private final TagService tags;

    JpaWitnesses(ArticleRepository articles, UserFindService users, ProfileService profiles, TagService tags) {
        this.articles = articles;
        this.users = users;
        this.profiles = profiles;
        this.tags = tags;
    }

    @Transactional
    public String observe(String operation, Pageable page) {
        if (operation.equals("delete")) {
            articles.deleteArticleByAuthorAndContentsTitleSlug(users.findById(7000L).orElseThrow(), "jpa-first");
            return "deleted";
        }
        if (operation.equals("missing")) {
            return "" + articles.findFirstByContentsTitleSlug("jpa-first").isEmpty();
        }
        var article = articles.findFirstByContentsTitleSlug("jpa-first").orElseThrow();
        var author = users.findById(7000L).orElseThrow();
        var reader = users.findByUsername(new UserName("Reader")).orElseThrow();
        if (operation.equals("identity")) {
            Comment comment = article.getComments().iterator().next();
            return (article == articles.findFirstByContentsTitleSlug("jpa-first").orElseThrow()) + ":"
                    + (article.getAuthor() == author) + ":" + (comment.getAuthor() == reader) + ":"
                    + article.updateFavoriteByUser(reader).isFavorited() + ":"
                    + article.getContents().getTags().iterator().next().toString() + ":"
                    + profiles.viewProfile(7000L, new UserName("Reader")).isFollowing();
        }
        if (operation.equals("pages")) {
            return describe(articles.findAll(page)) + ":"
                    + describe(articles.findAllByAuthorProfileUserName(new UserName("Author"), page)) + ":"
                    + describe(articles.findAllByUserFavoritedContains(reader, page)) + ":"
                    + describe(articles.findAllByContentsTagsContains(tags.findByValue("jpa-tag").orElseThrow(), page));
        }
        if (operation.equals("unfollow")) {
            return "" + profiles.unfollowAndViewProfile(7000L, new UserName("Reader")).isFollowing();
        }
        if (operation.equals("unfavorite")) {
            return "" + reader.unfavoriteArticle(article).getFavoritedCount();
        }
        return article.getFavoritedCount() + ":" + article.getComments().size() + ":"
                + profiles.viewProfile(7000L, new UserName("Reader")).isFollowing();
    }

    private static String describe(Page<Article> page) {
        return page.getTotalElements() + "/" + page.getTotalPages() + "/"
                + page.getContent().get(0).getContents().getTitle().getSlug();
    }
}
