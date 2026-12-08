use std::{fs, io::Write as _, path::Path, process::Command};

mod support;

fn migrate(scratch: &Path, java: &str, portable: bool) -> std::path::PathBuf {
    let input = scratch.join("java");
    let generated = scratch.join("converted");
    fs::create_dir(&input).unwrap();
    fs::write(input.join("Review.java"), java).unwrap();
    let result = if portable {
        Command::new(env!("CARGO_BIN_EXE_ultrafast"))
            .arg("migrate")
            .arg(input)
            .arg("--out")
            .arg(&generated)
            .output()
            .unwrap()
    } else {
        support::migrate(&input, &generated)
    };
    support::assert_success(&result);
    generated
}

#[test]
fn unknown_type_annotations_do_not_broaden_routes() {
    let scratch = tempfile::tempdir().unwrap();
    let generated = migrate(
        scratch.path(),
        r#"package review;
import org.springframework.web.bind.annotation.*;
import org.springframework.transaction.annotation.Transactional;
import example.external.Getter;

@RequestMapping("/private")
@interface InternalApi {}

@RequestMapping("/private")
@interface Data {}

@Data
@RestController
class LocalShadowController {
    @GetMapping("/local-shadow-leak") String secret() { return "no"; }
}

@InternalApi
@RestController
class InternalController {
    @GetMapping("/internal-leak") String secret() { return "no"; }
}

@external.DeploymentOnly
@RestController
@RequestMapping("/outer")
class ExternalController {
    @GetMapping("/external-leak") String secret() { return "no"; }
}

@Getter
@RestController
class ShadowedController {
    @GetMapping("/shadow-leak") String secret() { return "no"; }
}

@RestController
@Transactional(readOnly = true)
@RequestMapping("/public")
class PublicController {
    @GetMapping("/ready") String ready() { return "yes"; }
}
"#,
        false,
    );
    let rust = fs::read_to_string(generated.join("src/lib.rs")).unwrap();
    let report = fs::read_to_string(generated.join("MIGRATION_TODO.md")).unwrap();
    for dropped in [
        "/internal-leak",
        "/external-leak",
        "/shadow-leak",
        "/local-shadow-leak",
    ] {
        assert!(
            !rust.contains(dropped),
            "registered broader route: {dropped}"
        );
        assert!(report.contains(dropped), "unreported route: {dropped}");
    }
    for annotation in [
        "@InternalApi",
        "@external.DeploymentOnly",
        "@Getter",
        "@Data",
    ] {
        assert!(
            report.contains(annotation),
            "unreported annotation: {annotation}"
        );
    }
    assert!(rust.contains("#[ultrafast::webmvc::request_mapping(path = [\"/public\"])]"));
    assert!(rust.contains("#[ultrafast::webmvc::get_mapping(path = [\"/ready\"])]"));
    support::cargo(&generated, "check");
}

#[test]
fn unsupported_version_metadata_stubs_writes_without_disabling_reads() {
    let scratch = tempfile::tempdir().unwrap();
    let generated = migrate(
        scratch.path(),
        r#"package review;
import jakarta.persistence.*;
import java.util.List;
import org.springframework.data.jpa.repository.*;
import org.springframework.transaction.annotation.Transactional;

@MappedSuperclass
class VersionedBase {
    @Id int id;
    @Version @Column(name = "revision_no") int revision;
}

@Entity
class Document extends VersionedBase { String title; }

@Transactional
interface Documents extends JpaRepository<Document, Integer> {
    List<Document> findByTitle(String title);
    @Modifying
    @Query(value = "UPDATE document SET title = :title", nativeQuery = true)
    int renameAll(String title);
}

@Entity
class Note {
    @Id int id;
    int revision;
    @jakarta.persistence.Version int getRevision() { return revision; }
}

interface Notes extends JpaRepository<Note, Integer> {
    @Override void deleteById(Integer id);
}
"#,
        false,
    );
    let rust = fs::read_to_string(generated.join("src/lib.rs")).unwrap();
    let report = fs::read_to_string(generated.join("MIGRATION_TODO.md")).unwrap();
    assert!(
        !rust.contains("self.queries.save(entity)"),
        "versioned save reaches ORM"
    );
    assert!(
        !rust.contains("self.queries.delete(id)"),
        "versioned delete reaches ORM"
    );
    assert!(rust.contains("GeneratedQueries::find_by_title(&self.queries, title)"));
    assert!(rust.contains("Ok(self.queries.find_by_id(id).await?)"));
    assert!(rust.contains("#[column(\"revision_no\")]"));
    assert!(report.contains("## Review.java:10"));
    assert!(report.contains("## Review.java:28"));

    let tests = generated.join("tests");
    fs::create_dir(&tests).unwrap();
    fs::write(
        tests.join("version_writes.rs"),
        r#"use migrated_app::{Document, Documents, DocumentsImpl, MigrationError, Notes, NotesImpl};
use ultrafast::{core::env::StandardEnvironment, orm::jdbc::{DataSource, JdbcTemplate}};

#[tokio::test]
async fn writes_return_located_errors_without_transaction_manager() {
    let env = StandardEnvironment::builder().ignore_system_environment()
        .default_property("spring.datasource.url", "postgresql://localhost/test")
        .build().unwrap();
    let jdbc = JdbcTemplate::new(DataSource::from_environment(&env).unwrap());
    let docs = DocumentsImpl::new(jdbc.clone()).unwrap();
    let notes = NotesImpl::new(jdbc).unwrap();
    let mut doc = Document { id: 1, revision: 5, title: "title".into() };
    assert!(matches!(docs.save(&mut doc).await, Err(MigrationError::Unported { location: "Review.java:17" })));
    assert!(matches!(docs.delete_by_id(1).await, Err(MigrationError::Unported { location: "Review.java:17" })));
    assert!(matches!(docs.rename_all("other".into()).await, Err(MigrationError::Unported { location: "Review.java:19" })));
    assert!(matches!(notes.delete_by_id(1).await, Err(MigrationError::Unported { location: "Review.java:32" })));
    assert_eq!(doc.revision, 5);
}
"#,
    )
    .unwrap();
    let mut manifest = fs::OpenOptions::new()
        .append(true)
        .open(generated.join("Cargo.toml"))
        .unwrap();
    writeln!(
        manifest,
        "\n[dev-dependencies]\ntokio = {{ version = \"1\", features = [\"macros\", \"rt\"] }}"
    )
    .unwrap();
    support::cargo(&generated, "test");
}

#[test]
fn paged_derived_queries_compile_with_published_macro_and_keep_named_bindings() {
    let scratch = tempfile::tempdir().unwrap();
    let generated = migrate(
        scratch.path(),
        r#"package review;
import jakarta.persistence.*;
import java.util.Optional;
import org.springframework.data.domain.Page;
import org.springframework.data.domain.Pageable;
import org.springframework.data.jpa.repository.*;
import org.springframework.data.repository.query.Param;

@Entity
class Widget { @Id int id; String label; }

interface Widgets extends JpaRepository<Widget, Integer> {
    Page<Widget> findByLabel(String filtersPage, Pageable filters);
    @Query(value = "SELECT id, label FROM widget WHERE label = :filters OR label = :params", nativeQuery = true)
    Optional<Widget> exact(@Param("filters") String filters, @Param("params") String params);
}
"#,
        true,
    );
    let rust = fs::read_to_string(generated.join("src/lib.rs")).unwrap();
    assert!(rust.contains("GeneratedQueries::find_by_label(&self.queries, filters_page, filters)"));
    assert!(rust.contains(
        "#[query(\"SELECT id, label FROM widget WHERE label = :filters OR label = :params\")]"
    ));
    assert!(rust.contains("async fn exact(&self, filters: String, params: String)"));
    support::cargo(&generated, "check");
}

#[test]
fn java_name_trivia_preserves_framework_identity_and_original_review_text() {
    let scratch = tempfile::tempdir().unwrap();
    let generated = migrate(
        scratch.path(),
        r#"package review /* package trivia */ . samples;
import org.springframework.web.bind.annotation.*;
import example.external. /* import trivia */ Getter;
import jakarta /* JPA import trivia */ . persistence.MappedSuperclass;
import jakarta.persistence.Id;
import jakarta.persistence.Entity;
import org.springframework.data.jpa.repository.JpaRepository;

@RestController
@Getter
class CustomGetter {
    @GetMapping("/custom-getter") String read() { return "custom"; }
}

@org /* annotation trivia */ . springframework.web.bind.annotation. RestController
class QualifiedController {
    @org.springframework.web.bind.annotation. /* mapping trivia */ GetMapping("/qualified")
    java /* type trivia */ . lang. String read() { return "qualified"; }
}

@MappedSuperclass
class BaseDocument {
    @Id int id;
    @jakarta.persistence. /* version trivia */ Version int revision;
}

@Entity
class Document extends review. /* parent trivia */ samples.BaseDocument { String title; }
interface Documents extends org.springframework.data.jpa.repository. /* repo trivia */ JpaRepository<review.samples. /* entity trivia */ Document, java.lang. Integer> {
    java.util. /* collection trivia */ List<Document> findByTitle(java.lang. /* parameter trivia */ String title);
}

@RestController
class CustomMappingController {
    @example.external. /* method trivia */ GetMapping("/custom-mapping")
    String read() { return "custom"; }
}

@Entity
class CustomColumn {
    @Id int id;
    @example.external. /* column trivia */ Column(name = "elsewhere") String label;
}
"#,
        false,
    );
    let rust = fs::read_to_string(generated.join("src/lib.rs")).unwrap();
    let report = fs::read_to_string(generated.join("MIGRATION_TODO.md")).unwrap();
    assert!(rust.contains("#[ultrafast::webmvc::get_mapping(path = [\"/qualified\"])]"));
    assert!(rust.contains("Ok(\"qualified\".to_owned())"));
    assert!(!rust.contains("/custom-getter"));
    assert!(!rust.contains("/custom-mapping"));
    assert!(
        rust.contains("#[ultrafast::webmvc::rest_controller]\nimpl CustomMappingController {\n}")
    );
    assert!(!rust.contains("#[ultrafast::webmvc::rest_controller]\npub struct CustomGetter"));
    assert!(!rust.contains("#[ultrafast::webmvc::rest_controller]\nimpl CustomGetter"));
    assert!(!rust.contains("entity(table = \"custom_column\")"));
    assert!(report.contains("@example.external. /* column trivia */ Column"));
    assert!(rust.contains("GeneratedQueries::find_by_title(&self.queries, title)"));
    assert!(rust.contains("pub revision: i32"));
    assert!(!rust.contains("self.queries.save(entity)"));
    assert!(!rust.contains("self.queries.delete(id)"));
    assert!(report.contains("## Review.java:24"));
    assert!(report.contains("@jakarta.persistence. /* version trivia */ Version"));
    assert!(report.contains("Optimistic version metadata is not migrated"));
    support::cargo(&generated, "check");
}

#[test]
fn controller_routes_require_inspectable_unannotated_ancestry() {
    let scratch = tempfile::tempdir().unwrap();
    let generated = migrate(
        scratch.path(),
        r#"package review;
import org.springframework.web.bind.annotation.*;

@RequestMapping(path = "/catalog", headers = "X-Catalog=preview")
interface CatalogRoot {}
interface CatalogContract extends CatalogRoot {}
@RestController
class CatalogController implements review. /* link trivia */ CatalogContract {
    @GetMapping("/entries") String entries() { return "entries"; }
}

interface FormatContract {
    @GetMapping(path = "/items", params = "format=short") String items();
}
@RestController
class FormatController implements FormatContract {
    @GetMapping("/items") public String items() { return "items"; }
}

@RestController
class UnresolvedController implements dep. /* link trivia */ ExternalContract {
    @GetMapping("/external") String external() { return "external"; }
}

interface PlainRoot { String ready(); }
interface PlainLeft extends PlainRoot {}
interface PlainRight extends PlainRoot {}
@RestController
class PlainController implements PlainLeft, PlainRight {
    @GetMapping("/plain") public String ready() { return "plain"; }
}

interface ParameterContract { String search(@RequestParam("q") String q); }
@RestController
class ParameterController implements ParameterContract {
    @GetMapping("/search") public String search(String q) { return q; }
}
"#,
        false,
    );
    let rust = fs::read_to_string(generated.join("src/lib.rs")).unwrap();
    let report = fs::read_to_string(generated.join("MIGRATION_TODO.md")).unwrap();
    for path in ["/entries", "/items", "/external", "/search"] {
        assert!(!rust.contains(path), "unexpected mapping for {path}");
        assert!(report.contains(path), "missing review item for {path}");
    }
    assert!(rust.contains("#[ultrafast::webmvc::get_mapping(path = [\"/plain\"])]"));
    assert!(report.contains("## Review.java:4"));
    assert!(report.contains("## Review.java:13"));
    assert!(report.contains("## Review.java:21"));
    assert!(report.contains("dep. /* link trivia */ ExternalContract"));
    assert!(report.contains("Controller registration withheld: inherited annotation"));
}

#[test]
fn record_varargs_are_reported_and_do_not_get_a_lossy_constructor() {
    let scratch = tempfile::tempdir().unwrap();
    let generated = migrate(
        scratch.path(),
        "record Batch(\n    String label,\n    String... values\n) {}\nrecord Plain(String label) {}\n",
        false,
    );
    let rust = fs::read_to_string(generated.join("src/lib.rs")).unwrap();
    let report = fs::read_to_string(generated.join("MIGRATION_TODO.md")).unwrap();
    assert!(
        report.contains("## Review.java:3"),
        "missing varargs source location"
    );
    assert!(report.contains("String... values"));
    assert!(rust.contains("pub fn new() -> Result<Self, MigrationError> { Err(MigrationError::Unported { location: \"Review.java:1\" }) }"));
    assert!(rust.contains("pub fn new(label: String) -> Self { Self { label } }"));
    support::cargo(&generated, "check");
}
