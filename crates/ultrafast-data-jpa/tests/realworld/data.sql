INSERT INTO users (id, name, email, password) VALUES
    (7000, 'Author', 'author@oracle.test', 'seed'),
    (7001, 'Reader', 'reader@oracle.test', 'seed'),
    (7002, 'Cascade Owner', 'owner@oracle.test', 'seed'),
    (7003, 'Cascade Target', 'target@oracle.test', 'seed');
INSERT INTO user_followings (follower_id, followee_id) VALUES (7000, 7001), (7001, 7000), (7002, 7003), (7003, 7002);
INSERT INTO articles (id, author_id, title, slug, description, body) VALUES
    (7100, 7000, 'Jpa First', 'jpa-first', 'first', 'first'),
    (7101, 7000, 'Jpa Second', 'jpa-second', 'second', 'second');
INSERT INTO tags (id, tag_value) VALUES (7200, 'jpa-tag');
INSERT INTO articles_tags (article_id, tag_id) VALUES (7100, 7200), (7101, 7200);
INSERT INTO article_favorites (article_id, user_id) VALUES (7100, 7001), (7101, 7001);
INSERT INTO comments (id, author_id, article_id, body) VALUES (7300, 7001, 7100, 'seed comment');
