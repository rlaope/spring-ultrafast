use std::collections::HashMap;
use std::fmt;

/// SQL resource with a stable source path for build diagnostics.
#[derive(Clone, Copy, Debug)]
pub struct ScriptSource<'a> {
    pub file: &'a str,
    pub sql: &'a str,
}

/// A script construct that cannot be represented faithfully by the supported subset.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct H2CompileError {
    pub file: String,
    pub line: usize,
    pub construct: &'static str,
}

impl fmt::Display for H2CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "UF0300 unsupported H2 {} at {}:{}\nhttps://github.com/rlaope/spring-ultrafast/issues/new?template=unsupported-api.yml&title=UF0300%20unsupported%20H2%20SQL&fqn=org.h2.Driver&uf-code=UF0300",
            self.construct, self.file, self.line
        )
    }
}

impl std::error::Error for H2CompileError {}

#[derive(Debug)]
pub(super) struct Statement {
    pub(super) file: String,
    pub(super) line: usize,
    pub(super) sql: String,
}

/// A validated, ordered SQLite initialization plan.
#[derive(Debug)]
pub struct H2Script {
    pub(super) statements: Vec<Statement>,
}

#[derive(Clone, Copy)]
struct Location<'a> {
    file: &'a str,
    line: usize,
}

impl Location<'_> {
    fn unsupported(self, construct: &'static str) -> H2CompileError {
        H2CompileError {
            file: self.file.into(),
            line: self.line,
            construct,
        }
    }

    fn statement(self, sql: String) -> Statement {
        Statement {
            file: self.file.into(),
            line: self.line,
            sql,
        }
    }
}

struct Table {
    statement: usize,
    columns: Vec<String>,
    identity: Option<String>,
}

impl H2Script {
    /// Compile the schema and data files, in their initialization order, without executing SQL.
    /// This grammar intentionally refuses unknown statements rather than forwarding them to SQLite.
    pub fn compile(sources: &[ScriptSource<'_>]) -> Result<Self, H2CompileError> {
        let mut statements = Vec::<Statement>::new();
        let mut tables = HashMap::<String, Table>::new();
        let mut saw_insert = false;
        for source in sources {
            for (location, tokens) in scan(*source)? {
                let mut c = Cursor {
                    tokens: &tokens,
                    position: 0,
                    location,
                };
                if c.take("CREATE") && c.take("TABLE") {
                    let conditional = c.if_clause("NOT")?;
                    let name = c.name()?;
                    let key = name.to_ascii_lowercase();
                    if tables.contains_key(&key) {
                        return Err(location.unsupported("duplicate CREATE TABLE"));
                    }
                    c.expect("(")?;
                    let mut parts = Vec::new();
                    let mut columns = Vec::new();
                    let mut identity = None;
                    let mut start = None;
                    loop {
                        if c.peek_any(&["CONSTRAINT", "PRIMARY", "FOREIGN", "UNIQUE"]) {
                            parts.push(c.table_constraint()?);
                        } else {
                            let (column, definition, identity_start) = c.column()?;
                            let col_key = column.to_ascii_lowercase();
                            if columns.contains(&col_key) {
                                return Err(location.unsupported("duplicate column"));
                            }
                            if let Some(n) = identity_start {
                                if identity.replace(col_key.clone()).is_some() {
                                    return Err(location.unsupported("multiple identity columns"));
                                }
                                start = Some(n);
                            }
                            columns.push(col_key);
                            parts.push(definition);
                        }
                        if !c.take(",") {
                            break;
                        }
                    }
                    c.expect(")")?;
                    c.end()?;
                    if columns.is_empty() {
                        return Err(location.unsupported("table without columns"));
                    }
                    tables.insert(
                        key,
                        Table {
                            statement: statements.len(),
                            columns,
                            identity,
                        },
                    );
                    let qualifier = if conditional { " IF NOT EXISTS" } else { "" };
                    statements.push(location.statement(format!(
                        "CREATE TABLE{qualifier} {name} ({})",
                        parts.join(", ")
                    )));
                    if let Some(start) = start.filter(|&v| v > 1) {
                        // sqlite_sequence has no UNIQUE constraint on `name`.
                        statements.push(location.statement(format!(
                            "INSERT INTO sqlite_sequence(name, seq) SELECT '{name}', {} WHERE NOT EXISTS (SELECT 1 FROM sqlite_sequence WHERE name = '{name}')",
                            start - 1
                        )));
                    }
                } else if c.position == 1 && c.take("INDEX") {
                    let name = c.name()?;
                    c.expect("ON")?;
                    let table = c.name()?;
                    let columns = c.names()?;
                    c.end()?;
                    statements.push(
                        location.statement(format!("CREATE INDEX {name} ON {table} {columns}")),
                    );
                } else if c.position != 0 {
                    return Err(location.unsupported("CREATE statement"));
                } else if c.take("DROP") {
                    c.expect("TABLE")?;
                    let before = c.if_clause("")?;
                    let name = c.name()?;
                    let after = c.if_clause("")?;
                    c.end()?;
                    if before && after {
                        return Err(location.unsupported("duplicate IF EXISTS"));
                    }
                    tables.remove(&name.to_ascii_lowercase());
                    let qualifier = if before || after { " IF EXISTS" } else { "" };
                    statements.push(location.statement(format!("DROP TABLE{qualifier} {name}")));
                } else if c.take("ALTER") {
                    c.expect("TABLE")?;
                    let table = c.name()?;
                    c.expect("ADD")?;
                    if saw_insert || !c.peek("CONSTRAINT") {
                        return Err(location.unsupported("ALTER outside schema constraints"));
                    }
                    let constraint = c.table_constraint()?;
                    c.end()?;
                    let target = tables
                        .get(&table.to_ascii_lowercase())
                        .ok_or_else(|| location.unsupported("ALTER of external table"))?;
                    let ddl = &mut statements[target.statement].sql;
                    ddl.pop(); // This statement is a CREATE TABLE compiled above.
                    ddl.push_str(&format!(", {constraint})"));
                } else if c.take("INSERT") {
                    saw_insert = true;
                    c.expect("INTO")?;
                    let name = c.name()?;
                    let table = tables
                        .get(&name.to_ascii_lowercase())
                        .ok_or_else(|| location.unsupported("INSERT into external table"))?;
                    let mut sql = format!("INSERT INTO {name}");
                    let columns = if c.peek("(") {
                        let list = c.name_list()?;
                        sql.push_str(&format!(" ({})", list.join(", ")));
                        let columns: Vec<_> =
                            list.iter().map(|name| name.to_ascii_lowercase()).collect();
                        if columns.iter().any(|key| !table.columns.contains(key)) {
                            return Err(location.unsupported("unknown INSERT column"));
                        }
                        columns
                    } else {
                        table.columns.clone()
                    };
                    c.expect("VALUES")?;
                    let mut rows = Vec::new();
                    loop {
                        c.expect("(")?;
                        let mut values = Vec::new();
                        for (index, column) in columns.iter().enumerate() {
                            if index != 0 {
                                c.expect(",")?;
                            }
                            if c.take("DEFAULT") {
                                if table.identity.as_ref() != Some(column) {
                                    return Err(
                                        location.unsupported("DEFAULT on a non-identity column")
                                    );
                                }
                                values.push("NULL");
                            } else {
                                values.push(c.literal()?);
                            }
                        }
                        c.expect(")")?;
                        rows.push(format!("({})", values.join(", ")));
                        if !c.take(",") {
                            break;
                        }
                    }
                    c.end()?;
                    statements
                        .push(location.statement(format!("{sql} VALUES {}", rows.join(", "))));
                } else {
                    return Err(location.unsupported("statement"));
                }
            }
        }
        Ok(Self { statements })
    }
}

struct Cursor<'a, 's> {
    tokens: &'a [&'s str],
    position: usize,
    location: Location<'s>,
}

impl<'s> Cursor<'_, 's> {
    fn peek(&self, expected: &str) -> bool {
        self.tokens
            .get(self.position)
            .is_some_and(|t| t.eq_ignore_ascii_case(expected))
    }
    fn peek_any(&self, expected: &[&str]) -> bool {
        expected.iter().any(|value| self.peek(value))
    }
    fn take(&mut self, expected: &str) -> bool {
        let found = self.peek(expected);
        self.position += usize::from(found);
        found
    }
    fn expect(&mut self, expected: &'static str) -> Result<(), H2CompileError> {
        if self.take(expected) {
            Ok(())
        } else {
            Err(self.location.unsupported(expected))
        }
    }
    fn end(&self) -> Result<(), H2CompileError> {
        if self.position == self.tokens.len() {
            Ok(())
        } else {
            Err(self.location.unsupported("trailing tokens"))
        }
    }
    fn next(&mut self, what: &'static str) -> Result<&'s str, H2CompileError> {
        let text = self
            .tokens
            .get(self.position)
            .copied()
            .ok_or_else(|| self.location.unsupported(what))?;
        self.position += 1;
        Ok(text)
    }
    fn name(&mut self) -> Result<&'s str, H2CompileError> {
        let text = self.next("identifier")?;
        if text
            .as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
            && !text.to_ascii_lowercase().starts_with("sqlite_")
        {
            Ok(text)
        } else {
            Err(self.location.unsupported("identifier"))
        }
    }
    fn positive(&mut self) -> Result<i64, H2CompileError> {
        self.next("positive integer")?
            .parse::<i64>()
            .ok()
            .filter(|n| *n > 0)
            .ok_or_else(|| self.location.unsupported("positive integer"))
    }
    fn literal(&mut self) -> Result<&'s str, H2CompileError> {
        let text = self.next("VALUES literal")?;
        if text.starts_with('\'')
            || text.parse::<i64>().is_ok()
            || ["TRUE", "FALSE", "NULL", "CURRENT_TIMESTAMP"]
                .iter()
                .any(|t| text.eq_ignore_ascii_case(t))
        {
            Ok(text)
        } else {
            Err(self.location.unsupported("VALUES expression"))
        }
    }
    fn if_clause(&mut self, not: &str) -> Result<bool, H2CompileError> {
        if !self.take("IF") {
            return Ok(false);
        }
        if !not.is_empty() {
            self.expect("NOT")?;
        }
        self.expect("EXISTS")?;
        Ok(true)
    }
    fn name_list(&mut self) -> Result<Vec<&'s str>, H2CompileError> {
        self.expect("(")?;
        let mut names = vec![self.name()?];
        while self.take(",") {
            names.push(self.name()?);
        }
        self.expect(")")?;
        Ok(names)
    }
    fn names(&mut self) -> Result<String, H2CompileError> {
        Ok(format!("({})", self.name_list()?.join(", ")))
    }
    fn table_constraint(&mut self) -> Result<String, H2CompileError> {
        let prefix = if self.take("CONSTRAINT") {
            format!("CONSTRAINT {} ", self.name()?)
        } else {
            String::new()
        };
        let kind = if self.take("FOREIGN") {
            self.expect("KEY")?;
            let from = self.names()?;
            self.expect("REFERENCES")?;
            let to = self.name()?;
            let cols = self.names()?;
            let suffix = if self.take("ON") {
                self.expect("DELETE")?;
                self.expect("CASCADE")?;
                " ON DELETE CASCADE"
            } else {
                ""
            };
            format!("FOREIGN KEY {from} REFERENCES {to} {cols}{suffix}")
        } else if self.take("UNIQUE") {
            format!("UNIQUE {}", self.names()?)
        } else {
            self.expect("PRIMARY")?;
            self.expect("KEY")?;
            format!("PRIMARY KEY {}", self.names()?)
        };
        Ok(format!("{prefix}{kind}"))
    }
    fn column(&mut self) -> Result<(&'s str, String, Option<i64>), H2CompileError> {
        let name = self.name()?;
        let data_type = self.next("column type")?.to_ascii_uppercase();
        let mut sql = format!("{name} {data_type}");
        if self.take("GENERATED") {
            if !matches!(data_type.as_str(), "BIGINT" | "INTEGER") {
                return Err(self.location.unsupported("identity column type"));
            }
            for word in ["BY", "DEFAULT", "AS", "IDENTITY"] {
                self.expect(word)?;
            }
            let start = if self.take("(") {
                self.expect("START")?;
                self.expect("WITH")?;
                let n = self.positive()?;
                self.expect(")")?;
                n
            } else {
                1
            };
            self.expect("PRIMARY")?;
            self.expect("KEY")?;
            return Ok((
                name,
                format!("{name} INTEGER PRIMARY KEY AUTOINCREMENT"),
                Some(start),
            ));
        }
        match data_type.as_str() {
            "VARCHAR" | "VARCHAR_IGNORECASE" => {
                sql = format!("{name} TEXT");
                if data_type == "VARCHAR_IGNORECASE" {
                    sql.push_str(" COLLATE NOCASE");
                }
                if self.take("(") {
                    let max = self.positive()?;
                    self.expect(")")?;
                    sql.push_str(&format!(" CHECK (length({name}) <= {max})"));
                }
            }
            "INTEGER" | "BIGINT" | "DATE" | "TIMESTAMP" | "BOOLEAN" => {}
            _ => return Err(self.location.unsupported("column type")),
        }
        while !self.peek_any(&[",", ")"]) && self.position < self.tokens.len() {
            if self.take("NOT") {
                self.expect("NULL")?;
                sql.push_str(" NOT NULL");
            } else if self.take("NULL") {
                sql.push_str(" NULL");
            } else if self.take("UNIQUE") {
                sql.push_str(" UNIQUE");
            } else if self.take("PRIMARY") {
                self.expect("KEY")?;
                sql.push_str(" PRIMARY KEY");
            } else if self.take("DEFAULT") {
                let literal = self.literal()?;
                sql.push_str(&format!(" DEFAULT {literal}"));
            } else {
                return Err(self.location.unsupported("column constraint"));
            }
        }
        Ok((name, sql, None))
    }
}

fn scan(source: ScriptSource<'_>) -> Result<Vec<(Location<'_>, Vec<&str>)>, H2CompileError> {
    let bytes = source.sql.as_bytes();
    let mut out = Vec::new();
    let mut tokens = Vec::new();
    let mut start_line = 1;
    let mut line = 1;
    let mut i = 0;
    while let Some(&first) = bytes.get(i) {
        let loc = Location {
            file: source.file,
            line,
        };
        if first.is_ascii_whitespace() {
            line += usize::from(first == b'\n');
            i += 1;
            continue;
        }
        if bytes[i..].starts_with(b"--") {
            while bytes.get(i).is_some_and(|b| *b != b'\n') {
                i += 1;
            }
            continue;
        }
        if bytes[i..].starts_with(b"/*") {
            i += 2;
            let mut depth = 1_u32;
            while depth != 0 {
                if i >= bytes.len() {
                    return Err(loc.unsupported("unterminated block comment"));
                }
                if bytes[i..].starts_with(b"*/") {
                    depth -= 1;
                    i += 2;
                } else if bytes[i..].starts_with(b"/*") {
                    depth += 1;
                    i += 2;
                } else {
                    line += usize::from(bytes[i] == b'\n');
                    i += 1;
                }
            }
            continue;
        }
        if first == b';' {
            if !tokens.is_empty() {
                out.push((
                    Location {
                        file: source.file,
                        line: start_line,
                    },
                    std::mem::take(&mut tokens),
                ));
            }
            i += 1;
            continue;
        }
        if tokens.is_empty() {
            start_line = line;
        }
        let start = i;
        i += 1;
        match first {
            b'\'' => loop {
                let b = *bytes
                    .get(i)
                    .ok_or_else(|| loc.unsupported("unterminated string literal"))?;
                if b == 0 {
                    return Err(loc.unsupported("NUL in string literal"));
                }
                line += usize::from(b == b'\n');
                i += 1;
                if b == b'\'' {
                    if bytes.get(i) == Some(&b'\'') {
                        i += 1;
                    } else {
                        break;
                    }
                }
            },
            b'(' | b')' | b',' => {}
            b'0'..=b'9' | b'-' => {
                while bytes.get(i).is_some_and(u8::is_ascii_digit) {
                    i += 1;
                }
            }
            b'A'..=b'Z' | b'a'..=b'z' | b'_' => {
                while bytes
                    .get(i)
                    .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
                {
                    i += 1;
                }
            }
            _ => return Err(loc.unsupported("token")),
        }
        tokens.push(&source.sql[start..i]);
    }
    if !tokens.is_empty() {
        out.push((
            Location {
                file: source.file,
                line: start_line,
            },
            tokens,
        ));
    }
    Ok(out)
}
