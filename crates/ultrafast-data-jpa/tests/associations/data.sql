INSERT INTO owners (name) VALUES ('Owner');
INSERT INTO types (name) VALUES ('cat');
INSERT INTO pets (name, owner_id, type_id) VALUES ('Zed', 1, NULL), ('Alpha', 1, 1);
INSERT INTO visits (description, visit_date, pet_id) VALUES ('z-last', '2026-02-03', 2), ('a-first', '2026-02-01', 2);
INSERT INTO vets (name) VALUES ('With'), ('Without');
INSERT INTO specialties (name) VALUES ('dentistry'), ('surgery');
INSERT INTO vet_specialties (vet_id, specialty_id) VALUES (1, 2), (1, 1);
