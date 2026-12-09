CREATE TEMP TABLE owners (id INT PRIMARY KEY, last_name TEXT NOT NULL);
CREATE TEMP TABLE pets (id INT PRIMARY KEY, name TEXT NOT NULL, owner_id INT NOT NULL REFERENCES owners(id));
CREATE TEMP TABLE media (id INT PRIMARY KEY, genre TEXT, user_id INT NOT NULL);
INSERT INTO owners VALUES (1, 'Harris'), (2, 'O''Neil'), (3, 'Smith'), (4, 'Zed');
INSERT INTO pets VALUES (1, 'Daisy', 1), (2, 'Milo', 1), (3, 'Milo', 2), (4, 'Daisy', 3);
INSERT INTO media VALUES (1, 'Drama', 1), (2, 'Drama', 1), (3, 'Comedy', 1), (4, NULL, 1), (5, 'Sports', 2);
