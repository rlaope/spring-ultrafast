//! Recursive-descent parser.
//!
//! Spring: `org.springframework.expression.spel.standard.InternalSpelExpressionParser`
//! (grammar, precedence and error codes/positions are kept identical).

use crate::ast::{Node, NodeKind, Operator, SelectionKind};
use crate::error::{ExpressionException, Insert, SpelMessage, SpelResult};
use crate::tokenizer::{Token, TokenKind, Tokenizer};

/// Maximum nesting depth of a parsed expression (parentheses, unary chains and AST depth).
///
/// ultrafast-only guard (Spring relies on the JVM stack): deeper input fails with
/// [`SpelMessage::MAX_NESTING_DEPTH_EXCEEDED`] instead of overflowing the native stack.
pub const MAX_NESTING_DEPTH: usize = 256;

pub(crate) struct Parser<'a> {
    expression: &'a str,
    expression_len: i32,
    tokens: Vec<Token>,
    ptr: usize,
    depth: usize,
}

type PResult = SpelResult<Option<Node>>;

impl<'a> Parser<'a> {
    pub(crate) fn parse(expression: &'a str) -> SpelResult<Node> {
        let tokens = Tokenizer::new(expression).process()?;
        let mut p = Parser {
            expression,
            expression_len: expression.chars().count() as i32,
            tokens,
            ptr: 0,
            depth: 0,
        };
        let Some(ast) = p.eat_expression()? else {
            return Err(p.err(0, SpelMessage::OOD, vec![]));
        };
        if let Some(t) = p.peek().cloned() {
            let s = p.token_string(Some(&t));
            return Err(p.err(t.start_pos, SpelMessage::MORE_INPUT, vec![s.into()]));
        }
        if tree_depth(&ast) > MAX_NESTING_DEPTH {
            return Err(p.err(
                0,
                SpelMessage::MAX_NESTING_DEPTH_EXCEEDED,
                vec![Insert::from(MAX_NESTING_DEPTH)],
            ));
        }
        Ok(ast)
    }

    fn err(&self, pos: i32, msg: SpelMessage, inserts: Vec<Insert>) -> ExpressionException {
        ExpressionException::parse(self.expression, pos, msg, inserts)
    }

    fn enter(&mut self) -> SpelResult<()> {
        self.depth += 1;
        if self.depth > MAX_NESTING_DEPTH {
            let pos = self.peek().map_or(self.expression_len, |t| t.start_pos);
            return Err(self.err(
                pos,
                SpelMessage::MAX_NESTING_DEPTH_EXCEEDED,
                vec![Insert::from(MAX_NESTING_DEPTH)],
            ));
        }
        Ok(())
    }

    fn require(&self, node: Option<Node>, pos: i32, msg: SpelMessage) -> SpelResult<Node> {
        node.ok_or_else(|| self.err(pos, msg, vec![]))
    }

    fn eat_expression(&mut self) -> PResult {
        self.enter()?;
        let r = stacker::maybe_grow(64 * 1024, 1024 * 1024, || self.eat_expression_inner());
        self.depth -= 1;
        r
    }

    fn eat_expression_inner(&mut self) -> PResult {
        let expr = self.eat_logical_or()?;
        let Some(t) = self.peek().cloned() else {
            return Ok(expr);
        };
        match t.kind {
            TokenKind::ASSIGN => {
                let expr = expr.unwrap_or_else(|| {
                    Node::new(
                        NodeKind::NullLiteral,
                        t.start_pos - 1,
                        t.end_pos - 1,
                        vec![],
                    )
                });
                self.next();
                let value = self.eat_logical_or()?;
                let value = self.require(value, t.start_pos, SpelMessage::RIGHT_OPERAND_PROBLEM)?;
                Ok(Some(Node::new(
                    NodeKind::Assign,
                    t.start_pos,
                    t.end_pos,
                    vec![expr, value],
                )))
            }
            TokenKind::ELVIS => {
                let expr = expr.unwrap_or_else(|| {
                    Node::new(
                        NodeKind::NullLiteral,
                        t.start_pos - 1,
                        t.end_pos - 2,
                        vec![],
                    )
                });
                self.next();
                let if_null = self.eat_expression()?.unwrap_or_else(|| {
                    Node::new(
                        NodeKind::NullLiteral,
                        t.start_pos + 1,
                        t.end_pos + 1,
                        vec![],
                    )
                });
                Ok(Some(Node::new(
                    NodeKind::Elvis,
                    t.start_pos,
                    t.end_pos,
                    vec![expr, if_null],
                )))
            }
            TokenKind::QMARK => {
                let expr = expr.unwrap_or_else(|| {
                    Node::new(
                        NodeKind::NullLiteral,
                        t.start_pos - 1,
                        t.end_pos - 1,
                        vec![],
                    )
                });
                self.next();
                let if_true = self.eat_expression()?;
                let if_true = self.require(if_true, t.start_pos, SpelMessage::OOD)?;
                self.eat_token(TokenKind::COLON)?;
                let if_false = self.eat_expression()?;
                let if_false = self.require(if_false, t.start_pos, SpelMessage::OOD)?;
                Ok(Some(Node::new(
                    NodeKind::Ternary,
                    t.start_pos,
                    t.end_pos,
                    vec![expr, if_true, if_false],
                )))
            }
            _ => Ok(expr),
        }
    }

    fn binary(
        &self,
        op: Operator,
        t: &Token,
        l: Option<Node>,
        r: Option<Node>,
    ) -> SpelResult<Node> {
        let l = self.require(l, t.start_pos, SpelMessage::LEFT_OPERAND_PROBLEM)?;
        let r = self.require(r, t.start_pos, SpelMessage::RIGHT_OPERAND_PROBLEM)?;
        Ok(Node::new(
            NodeKind::Op(op),
            t.start_pos,
            t.end_pos,
            vec![l, r],
        ))
    }

    fn check_operands(&self, t: &Token, l: &Option<Node>, r: &Option<Node>) -> SpelResult<()> {
        if l.is_none() {
            return Err(self.err(t.start_pos, SpelMessage::LEFT_OPERAND_PROBLEM, vec![]));
        }
        if r.is_none() {
            return Err(self.err(t.start_pos, SpelMessage::RIGHT_OPERAND_PROBLEM, vec![]));
        }
        Ok(())
    }

    fn eat_logical_or(&mut self) -> PResult {
        let mut expr = self.eat_logical_and()?;
        while self.peek_identifier("or") || self.peek_kind(TokenKind::SYMBOLIC_OR) {
            let t = self.take();
            let rh = self.eat_logical_and()?;
            self.check_operands(&t, &expr, &rh)?;
            expr = Some(self.binary(Operator::Or, &t, expr, rh)?);
        }
        Ok(expr)
    }

    fn eat_logical_and(&mut self) -> PResult {
        let mut expr = self.eat_relational()?;
        while self.peek_identifier("and") || self.peek_kind(TokenKind::SYMBOLIC_AND) {
            let t = self.take();
            let rh = self.eat_relational()?;
            self.check_operands(&t, &expr, &rh)?;
            expr = Some(self.binary(Operator::And, &t, expr, rh)?);
        }
        Ok(expr)
    }

    fn eat_relational(&mut self) -> PResult {
        let expr = self.eat_sum()?;
        if let Some(rel) = self.maybe_eat_relational_operator() {
            let t = self.take();
            let rh = self.eat_sum()?;
            self.check_operands(&t, &expr, &rh)?;
            let op = match rel.kind {
                TokenKind::GT => Operator::Gt,
                TokenKind::LT => Operator::Lt,
                TokenKind::LE => Operator::Le,
                TokenKind::GE => Operator::Ge,
                TokenKind::EQ => Operator::Eq,
                TokenKind::NE => Operator::Ne,
                TokenKind::INSTANCEOF => Operator::Instanceof,
                TokenKind::MATCHES => Operator::Matches,
                _ => Operator::Between,
            };
            return Ok(Some(self.binary(op, &t, expr, rh)?));
        }
        Ok(expr)
    }

    fn eat_sum(&mut self) -> PResult {
        let mut expr = self.eat_product()?;
        while self.peek_any(&[TokenKind::PLUS, TokenKind::MINUS, TokenKind::INC]) {
            let t = self.take();
            let rh = self.eat_product()?;
            if rh.is_none() {
                return Err(self.err(t.start_pos, SpelMessage::RIGHT_OPERAND_PROBLEM, vec![]));
            }
            match t.kind {
                TokenKind::PLUS => expr = Some(self.binary(Operator::Plus, &t, expr, rh)?),
                TokenKind::MINUS => expr = Some(self.binary(Operator::Minus, &t, expr, rh)?),
                _ => {}
            }
        }
        Ok(expr)
    }

    fn eat_product(&mut self) -> PResult {
        let mut expr = self.eat_power_inc_dec()?;
        while self.peek_any(&[TokenKind::STAR, TokenKind::DIV, TokenKind::MOD]) {
            let t = self.take();
            let rh = self.eat_power_inc_dec()?;
            self.check_operands(&t, &expr, &rh)?;
            let op = match t.kind {
                TokenKind::STAR => Operator::Multiply,
                TokenKind::DIV => Operator::Divide,
                _ => Operator::Modulus,
            };
            expr = Some(self.binary(op, &t, expr, rh)?);
        }
        Ok(expr)
    }

    fn eat_power_inc_dec(&mut self) -> PResult {
        let expr = self.eat_unary()?;
        if self.peek_kind(TokenKind::POWER) {
            let t = self.take();
            let rh = self.eat_unary()?;
            if rh.is_none() {
                return Err(self.err(t.start_pos, SpelMessage::RIGHT_OPERAND_PROBLEM, vec![]));
            }
            return Ok(Some(self.binary(Operator::Power, &t, expr, rh)?));
        }
        if let Some(e) = expr {
            if self.peek_any(&[TokenKind::INC, TokenKind::DEC]) {
                let t = self.take();
                let op = if t.kind == TokenKind::INC {
                    Operator::Inc { postfix: true }
                } else {
                    Operator::Dec { postfix: true }
                };
                return Ok(Some(Node::new(
                    NodeKind::Op(op),
                    t.start_pos,
                    t.end_pos,
                    vec![e],
                )));
            }
            return Ok(Some(e));
        }
        Ok(None)
    }

    fn eat_unary(&mut self) -> PResult {
        self.enter()?;
        let r = stacker::maybe_grow(64 * 1024, 1024 * 1024, || self.eat_unary_inner());
        self.depth -= 1;
        r
    }

    fn eat_unary_inner(&mut self) -> PResult {
        if self.peek_any(&[TokenKind::NOT, TokenKind::PLUS, TokenKind::MINUS]) {
            let t = self.take();
            let expr = self.eat_unary()?;
            let expr = self.require(expr, t.start_pos, SpelMessage::OOD)?;
            let kind = match t.kind {
                TokenKind::NOT => NodeKind::Not,
                TokenKind::PLUS => NodeKind::Op(Operator::Plus),
                _ => NodeKind::Op(Operator::Minus),
            };
            return Ok(Some(Node::new(kind, t.start_pos, t.end_pos, vec![expr])));
        }
        if self.peek_any(&[TokenKind::INC, TokenKind::DEC]) {
            let t = self.take();
            let expr = self.eat_unary()?;
            let expr = self.require(expr, t.start_pos, SpelMessage::OOD)?;
            let op = if t.kind == TokenKind::INC {
                Operator::Inc { postfix: false }
            } else {
                Operator::Dec { postfix: false }
            };
            return Ok(Some(Node::new(
                NodeKind::Op(op),
                t.start_pos,
                t.end_pos,
                vec![expr],
            )));
        }
        self.eat_primary()
    }

    fn eat_primary(&mut self) -> PResult {
        let start = self.eat_start_node()?;
        let mut nodes: Vec<Node> = Vec::new();
        while let Some(n) = self.eat_node()? {
            nodes.push(n);
        }
        let Some(start) = start else {
            return Ok(None);
        };
        if nodes.is_empty() {
            return Ok(Some(start));
        }
        let s = start.start;
        let e = nodes.last().map_or(start.end, |n| n.end);
        nodes.insert(0, start);
        Ok(Some(Node::new(NodeKind::Compound, s, e, nodes)))
    }

    fn eat_node(&mut self) -> PResult {
        if self.peek_any(&[TokenKind::DOT, TokenKind::SAFE_NAVI]) {
            return self.eat_dotted_node().map(Some);
        }
        if self.peek_kind(TokenKind::LSQUARE) {
            return self.maybe_eat_indexer(false);
        }
        Ok(None)
    }

    fn eat_dotted_node(&mut self) -> SpelResult<Node> {
        let t = self.take();
        let ns = t.kind == TokenKind::SAFE_NAVI;
        if let Some(n) = self.maybe_eat_method_or_property(ns)? {
            return Ok(n);
        }
        if let Some(n) = self.maybe_eat_function_or_var()? {
            return Ok(n);
        }
        if let Some(n) = self.maybe_eat_projection(ns)? {
            return Ok(n);
        }
        if let Some(n) = self.maybe_eat_selection(ns)? {
            return Ok(n);
        }
        if let Some(n) = self.maybe_eat_indexer(ns)? {
            return Ok(n);
        }
        match self.peek().cloned() {
            None => Err(self.err(t.start_pos, SpelMessage::OOD, vec![])),
            Some(p) => {
                let s = self.token_string(Some(&p));
                Err(self.err(
                    t.start_pos,
                    SpelMessage::UNEXPECTED_DATA_AFTER_DOT,
                    vec![s.into()],
                ))
            }
        }
    }

    fn maybe_eat_function_or_var(&mut self) -> PResult {
        if !self.peek_kind(TokenKind::HASH) {
            return Ok(None);
        }
        let t = self.take();
        let name = self.eat_token(TokenKind::IDENTIFIER)?;
        match self.maybe_eat_method_args()? {
            None => Ok(Some(Node::new(
                NodeKind::Variable(name.string_value().to_string()),
                t.start_pos,
                name.end_pos,
                vec![],
            ))),
            Some(args) => Ok(Some(Node::new(
                NodeKind::Function(name.string_value().to_string()),
                t.start_pos,
                name.end_pos,
                args,
            ))),
        }
    }

    fn maybe_eat_method_args(&mut self) -> SpelResult<Option<Vec<Node>>> {
        if !self.peek_kind(TokenKind::LPAREN) {
            return Ok(None);
        }
        let mut args = Vec::new();
        self.consume_arguments(&mut args)?;
        self.eat_token(TokenKind::RPAREN)?;
        Ok(Some(args))
    }

    fn consume_arguments(&mut self, args: &mut Vec<Node>) -> SpelResult<()> {
        let Some(t) = self.peek() else {
            return Ok(());
        };
        let pos = t.start_pos;
        loop {
            self.next();
            let Some(t) = self.peek().cloned() else {
                return Err(self.err(pos, SpelMessage::RUN_OUT_OF_ARGUMENTS, vec![]));
            };
            if t.kind != TokenKind::RPAREN {
                let arg = self.eat_expression()?;
                args.push(self.require(arg, t.start_pos, SpelMessage::OOD)?);
            }
            match self.peek() {
                Some(n) if n.kind == TokenKind::COMMA => continue,
                Some(_) => return Ok(()),
                None => return Err(self.err(pos, SpelMessage::RUN_OUT_OF_ARGUMENTS, vec![])),
            }
        }
    }

    fn eat_start_node(&mut self) -> PResult {
        if let Some(n) = self.maybe_eat_literal()? {
            return Ok(Some(n));
        }
        if let Some(n) = self.maybe_eat_paren_expression()? {
            return Ok(Some(n));
        }
        if let Some(n) = self.maybe_eat_type_reference()? {
            return Ok(Some(n));
        }
        if let Some(n) = self.maybe_eat_null_reference() {
            return Ok(Some(n));
        }
        if let Some(n) = self.maybe_eat_constructor_reference()? {
            return Ok(Some(n));
        }
        if let Some(n) = self.maybe_eat_method_or_property(false)? {
            return Ok(Some(n));
        }
        if let Some(n) = self.maybe_eat_function_or_var()? {
            return Ok(Some(n));
        }
        if let Some(n) = self.maybe_eat_bean_reference()? {
            return Ok(Some(n));
        }
        if let Some(n) = self.maybe_eat_projection(false)? {
            return Ok(Some(n));
        }
        if let Some(n) = self.maybe_eat_selection(false)? {
            return Ok(Some(n));
        }
        if let Some(n) = self.maybe_eat_indexer(false)? {
            return Ok(Some(n));
        }
        self.maybe_eat_inline_list_or_map()
    }

    fn maybe_eat_bean_reference(&mut self) -> PResult {
        if !(self.peek_kind(TokenKind::BEAN_REF) || self.peek_kind(TokenKind::FACTORY_BEAN_REF)) {
            return Ok(None);
        }
        let bean_ref = self.take();
        let (name_tok, name) = if self.peek_kind(TokenKind::IDENTIFIER) {
            let t = self.eat_token(TokenKind::IDENTIFIER)?;
            let n = t.string_value().to_string();
            (t, n)
        } else if self.peek_kind(TokenKind::LITERAL_STRING) {
            let t = self.eat_token(TokenKind::LITERAL_STRING)?;
            let raw: Vec<char> = t.string_value().chars().collect();
            let n: String = raw[1..raw.len().saturating_sub(1).max(1)].iter().collect();
            (t, n)
        } else {
            return Err(self.err(
                bean_ref.start_pos,
                SpelMessage::INVALID_BEAN_REFERENCE,
                vec![],
            ));
        };
        Ok(Some(if bean_ref.kind == TokenKind::FACTORY_BEAN_REF {
            Node::new(
                NodeKind::BeanReference(format!("&{name}")),
                bean_ref.start_pos,
                name_tok.end_pos,
                vec![],
            )
        } else {
            Node::new(
                NodeKind::BeanReference(name),
                name_tok.start_pos,
                name_tok.end_pos,
                vec![],
            )
        }))
    }

    fn maybe_eat_type_reference(&mut self) -> PResult {
        if !self.peek_kind(TokenKind::IDENTIFIER) {
            return Ok(None);
        }
        let Some(type_name) = self.peek().cloned() else {
            return Ok(None);
        };
        if type_name.string_value() != "T" {
            return Ok(None);
        }
        let t = self.take();
        if self.peek_kind(TokenKind::RSQUARE) {
            return Ok(Some(Node::new(
                NodeKind::Property {
                    null_safe: false,
                    name: t.string_value().to_string(),
                },
                t.start_pos,
                t.end_pos,
                vec![],
            )));
        }
        self.eat_token(TokenKind::LPAREN)?;
        let node = self.eat_possibly_qualified_id()?;
        let mut dims = 0;
        while self.peek_consume(TokenKind::LSQUARE) {
            self.eat_token(TokenKind::RSQUARE)?;
            dims += 1;
        }
        self.eat_token(TokenKind::RPAREN)?;
        Ok(Some(Node::new(
            NodeKind::TypeReference { dims },
            type_name.start_pos,
            type_name.end_pos,
            vec![node],
        )))
    }

    fn maybe_eat_null_reference(&mut self) -> Option<Node> {
        if !self.peek_kind(TokenKind::IDENTIFIER) {
            return None;
        }
        let t = self.peek()?.clone();
        if !t.string_value().eq_ignore_ascii_case("null") {
            return None;
        }
        self.next();
        Some(Node::new(
            NodeKind::NullLiteral,
            t.start_pos,
            t.end_pos,
            vec![],
        ))
    }

    fn maybe_eat_projection(&mut self, ns: bool) -> PResult {
        let Some(t) = self.peek().cloned() else {
            return Ok(None);
        };
        if !self.peek_consume(TokenKind::PROJECT) {
            return Ok(None);
        }
        let expr = self.eat_expression()?;
        let expr = self.require(expr, t.start_pos, SpelMessage::OOD)?;
        self.eat_token(TokenKind::RSQUARE)?;
        Ok(Some(Node::new(
            NodeKind::Projection { null_safe: ns },
            t.start_pos,
            t.end_pos,
            vec![expr],
        )))
    }

    fn maybe_eat_inline_list_or_map(&mut self) -> PResult {
        let Some(t) = self.peek().cloned() else {
            return Ok(None);
        };
        if !self.peek_consume(TokenKind::LCURLY) {
            return Ok(None);
        }
        let closing = self.peek().cloned();
        if closing.is_some() && self.peek_consume(TokenKind::RCURLY) {
            let end = closing.map_or(t.end_pos, |c| c.end_pos);
            return Ok(Some(inline_list(t.start_pos, end, vec![])));
        }
        if self.peek_consume(TokenKind::COLON) {
            let c = self.eat_token(TokenKind::RCURLY)?;
            return Ok(Some(inline_map(t.start_pos, c.end_pos, vec![])));
        }
        let first = self.eat_expression()?;
        if self.peek_kind(TokenKind::RCURLY) {
            let first = self.require(first, t.start_pos, SpelMessage::OOD)?;
            let c = self.eat_token(TokenKind::RCURLY)?;
            return Ok(Some(inline_list(t.start_pos, c.end_pos, vec![first])));
        }
        if self.peek_consume(TokenKind::COMMA) {
            let mut elements = vec![self.require(first, t.start_pos, SpelMessage::OOD)?];
            loop {
                let e = self.eat_expression()?;
                elements.push(self.require(e, t.start_pos, SpelMessage::OOD)?);
                if !self.peek_consume(TokenKind::COMMA) {
                    break;
                }
            }
            let c = self.eat_token(TokenKind::RCURLY)?;
            return Ok(Some(inline_list(t.start_pos, c.end_pos, elements)));
        }
        if self.peek_consume(TokenKind::COLON) {
            let mut elements = vec![self.require(first, t.start_pos, SpelMessage::OOD)?];
            let v = self.eat_expression()?;
            elements.push(self.require(v, t.start_pos, SpelMessage::OOD)?);
            while self.peek_consume(TokenKind::COMMA) {
                let k = self.eat_expression()?;
                elements.push(self.require(k, t.start_pos, SpelMessage::OOD)?);
                self.eat_token(TokenKind::COLON)?;
                let v = self.eat_expression()?;
                elements.push(self.require(v, t.start_pos, SpelMessage::OOD)?);
            }
            let c = self.eat_token(TokenKind::RCURLY)?;
            return Ok(Some(inline_map(t.start_pos, c.end_pos, elements)));
        }
        Err(self.err(t.start_pos, SpelMessage::OOD, vec![]))
    }

    fn maybe_eat_indexer(&mut self, ns: bool) -> PResult {
        let Some(t) = self.peek().cloned() else {
            return Ok(None);
        };
        if !self.peek_consume(TokenKind::LSQUARE) {
            return Ok(None);
        }
        let expr = self.eat_expression()?;
        let expr = self.require(expr, t.start_pos, SpelMessage::MISSING_SELECTION_EXPRESSION)?;
        self.eat_token(TokenKind::RSQUARE)?;
        Ok(Some(Node::new(
            NodeKind::Indexer { null_safe: ns },
            t.start_pos,
            t.end_pos,
            vec![expr],
        )))
    }

    fn maybe_eat_selection(&mut self, ns: bool) -> PResult {
        let Some(t) = self.peek().cloned() else {
            return Ok(None);
        };
        let kind = match t.kind {
            TokenKind::SELECT => SelectionKind::All,
            TokenKind::SELECT_FIRST => SelectionKind::First,
            TokenKind::SELECT_LAST => SelectionKind::Last,
            _ => return Ok(None),
        };
        self.next();
        let expr = self.eat_expression()?;
        let expr = self.require(expr, t.start_pos, SpelMessage::MISSING_SELECTION_EXPRESSION)?;
        self.eat_token(TokenKind::RSQUARE)?;
        Ok(Some(Node::new(
            NodeKind::Selection {
                null_safe: ns,
                kind,
            },
            t.start_pos,
            t.end_pos,
            vec![expr],
        )))
    }

    fn eat_possibly_qualified_id(&mut self) -> SpelResult<Node> {
        let mut pieces: Vec<Node> = Vec::new();
        let mut node = self.peek().cloned();
        while let Some(n) = node.as_ref().filter(|n| is_valid_qualified_id(n)) {
            let n = n.clone();
            self.next();
            if n.kind != TokenKind::DOT {
                pieces.push(Node::new(
                    NodeKind::Identifier(n.string_value().to_string()),
                    n.start_pos,
                    n.end_pos,
                    vec![],
                ));
            }
            node = self.peek().cloned();
        }
        if pieces.is_empty() {
            return Err(match node {
                None => self.err(self.expression_len, SpelMessage::OOD, vec![]),
                Some(n) => self.err(
                    n.start_pos,
                    SpelMessage::NOT_EXPECTED_TOKEN,
                    vec![
                        "qualified ID".into(),
                        n.kind.to_string().to_lowercase().into(),
                    ],
                ),
            });
        }
        let s = pieces[0].start;
        let e = pieces.last().map_or(s, |p| p.end);
        Ok(Node::new(NodeKind::QualifiedIdentifier, s, e, pieces))
    }

    fn maybe_eat_method_or_property(&mut self, ns: bool) -> PResult {
        if !self.peek_kind(TokenKind::IDENTIFIER) {
            return Ok(None);
        }
        let t = self.take();
        let name = t.string_value().to_string();
        Ok(Some(match self.maybe_eat_method_args()? {
            None => Node::new(
                NodeKind::Property {
                    null_safe: ns,
                    name,
                },
                t.start_pos,
                t.end_pos,
                vec![],
            ),
            Some(args) => Node::new(
                NodeKind::Method {
                    null_safe: ns,
                    name,
                },
                t.start_pos,
                t.end_pos,
                args,
            ),
        }))
    }

    fn maybe_eat_constructor_reference(&mut self) -> PResult {
        if !self.peek_identifier("new") {
            return Ok(None);
        }
        let new_tok = self.take();
        if self.peek_kind(TokenKind::RSQUARE) {
            return Ok(Some(Node::new(
                NodeKind::Property {
                    null_safe: false,
                    name: new_tok.string_value().to_string(),
                },
                new_tok.start_pos,
                new_tok.end_pos,
                vec![],
            )));
        }
        let type_name = self.eat_possibly_qualified_id()?;
        let mut nodes = vec![type_name];
        if self.peek_kind(TokenKind::LSQUARE) {
            let mut dims: Vec<Option<Box<Node>>> = Vec::new();
            while self.peek_consume(TokenKind::LSQUARE) {
                if !self.peek_kind(TokenKind::RSQUARE) {
                    let d = self.eat_expression()?;
                    let d = self.require(d, new_tok.start_pos, SpelMessage::OOD)?;
                    dims.push(Some(Box::new(d)));
                } else {
                    dims.push(None);
                }
                self.eat_token(TokenKind::RSQUARE)?;
            }
            let mut has_initializer = false;
            if let Some(init) = self.maybe_eat_inline_list_or_map()? {
                nodes.push(init);
                has_initializer = true;
            }
            return Ok(Some(Node::new(
                NodeKind::Constructor {
                    array_dims: Some(dims),
                    has_initializer,
                },
                new_tok.start_pos,
                new_tok.end_pos,
                nodes,
            )));
        }
        if !self.peek_kind(TokenKind::LPAREN) {
            let pos = self.peek().map_or(self.expression_len, |t| t.start_pos);
            return Err(self.err(pos, SpelMessage::MISSING_CONSTRUCTOR_ARGS, vec![]));
        }
        self.consume_arguments(&mut nodes)?;
        self.eat_token(TokenKind::RPAREN)?;
        Ok(Some(Node::new(
            NodeKind::Constructor {
                array_dims: None,
                has_initializer: false,
            },
            new_tok.start_pos,
            new_tok.end_pos,
            nodes,
        )))
    }

    fn maybe_eat_literal(&mut self) -> PResult {
        let Some(t) = self.peek().cloned() else {
            return Ok(None);
        };
        let s = t.string_value();
        let (sp, ep) = (t.start_pos, t.end_pos);
        let kind = match t.kind {
            TokenKind::LITERAL_INT => NodeKind::IntLiteral(self.int_literal(s, sp, 10)?),
            TokenKind::LITERAL_LONG => NodeKind::LongLiteral(self.long_literal(s, sp, 10)?),
            TokenKind::LITERAL_HEXINT => NodeKind::IntLiteral(self.int_literal(s, sp, 16)?),
            TokenKind::LITERAL_HEXLONG => NodeKind::LongLiteral(self.long_literal(s, sp, 16)?),
            TokenKind::LITERAL_REAL => {
                let v = strip_suffix(s)
                    .parse::<f64>()
                    .map_err(|_| self.err(sp, SpelMessage::NOT_A_REAL, vec![s.into()]))?;
                NodeKind::RealLiteral(v)
            }
            TokenKind::LITERAL_REAL_FLOAT => {
                let v = strip_suffix(s)
                    .parse::<f32>()
                    .map_err(|_| self.err(sp, SpelMessage::NOT_A_REAL, vec![s.into()]))?;
                NodeKind::FloatLiteral(v)
            }
            TokenKind::IDENTIFIER if s.eq_ignore_ascii_case("true") => {
                NodeKind::BooleanLiteral(true)
            }
            TokenKind::IDENTIFIER if s.eq_ignore_ascii_case("false") => {
                NodeKind::BooleanLiteral(false)
            }
            TokenKind::LITERAL_STRING => NodeKind::StringLiteral(unquote(s)),
            _ => return Ok(None),
        };
        self.next();
        Ok(Some(Node::new(kind, sp, ep, vec![])))
    }

    fn int_literal(&self, s: &str, pos: i32, radix: u32) -> SpelResult<i32> {
        i32::from_str_radix(s, radix)
            .map_err(|_| self.err(pos, SpelMessage::NOT_AN_INTEGER, vec![s.into()]))
    }

    fn long_literal(&self, s: &str, pos: i32, radix: u32) -> SpelResult<i64> {
        i64::from_str_radix(s, radix)
            .map_err(|_| self.err(pos, SpelMessage::NOT_A_LONG, vec![s.into()]))
    }

    fn maybe_eat_paren_expression(&mut self) -> PResult {
        if !self.peek_kind(TokenKind::LPAREN) {
            return Ok(None);
        }
        let t = self.take();
        let expr = self.eat_expression()?;
        let expr = self.require(expr, t.start_pos, SpelMessage::OOD)?;
        self.eat_token(TokenKind::RPAREN)?;
        Ok(Some(expr))
    }

    fn maybe_eat_relational_operator(&self) -> Option<Token> {
        let t = self.peek()?;
        if t.is_numeric_relational_operator() {
            return Some(t.clone());
        }
        if t.is_identifier() {
            let s = t.string_value();
            if s.eq_ignore_ascii_case("instanceof") {
                return Some(t.as_kind(TokenKind::INSTANCEOF));
            }
            if s.eq_ignore_ascii_case("matches") {
                return Some(t.as_kind(TokenKind::MATCHES));
            }
            if s.eq_ignore_ascii_case("between") {
                return Some(t.as_kind(TokenKind::BETWEEN));
            }
        }
        None
    }

    fn eat_token(&mut self, expected: TokenKind) -> SpelResult<Token> {
        let Some(t) = self.next() else {
            return Err(self.err(self.expression_len, SpelMessage::OOD, vec![]));
        };
        if t.kind != expected {
            return Err(self.err(
                t.start_pos,
                SpelMessage::NOT_EXPECTED_TOKEN,
                vec![
                    expected.to_string().to_lowercase().into(),
                    t.kind.to_string().to_lowercase().into(),
                ],
            ));
        }
        Ok(t)
    }

    fn peek_kind(&self, desired: TokenKind) -> bool {
        let Some(t) = self.peek() else {
            return false;
        };
        if t.kind == desired {
            return true;
        }
        desired == TokenKind::IDENTIFIER
            && t.kind >= TokenKind::DIV
            && t.kind <= TokenKind::NOT
            && t.data.is_some()
    }

    fn peek_consume(&mut self, desired: TokenKind) -> bool {
        match self.peek() {
            Some(t) if t.kind == desired => {
                self.ptr += 1;
                true
            }
            _ => false,
        }
    }

    fn peek_any(&self, kinds: &[TokenKind]) -> bool {
        self.peek().is_some_and(|t| kinds.contains(&t.kind))
    }

    fn peek_identifier(&self, s: &str) -> bool {
        self.peek().is_some_and(|t| {
            t.kind == TokenKind::IDENTIFIER && t.string_value().eq_ignore_ascii_case(s)
        })
    }

    fn take(&mut self) -> Token {
        let t = self.tokens[self.ptr].clone();
        self.ptr += 1;
        t
    }

    fn next(&mut self) -> Option<Token> {
        let t = self.tokens.get(self.ptr).cloned();
        if t.is_some() {
            self.ptr += 1;
        }
        t
    }

    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.ptr)
    }

    fn token_string(&self, t: Option<&Token>) -> String {
        match t {
            None => String::new(),
            Some(t) if t.kind.has_payload() => t.string_value().to_string(),
            Some(t) => t.kind.to_string().to_lowercase(),
        }
    }
}

fn strip_suffix(s: &str) -> &str {
    s.strip_suffix(['d', 'D', 'f', 'F']).unwrap_or(s)
}

fn unquote(raw: &str) -> String {
    let chars: Vec<char> = raw.chars().collect();
    if chars.len() < 2 {
        return String::new();
    }
    let quote = chars[0];
    let inner: String = chars[1..chars.len() - 1].iter().collect();
    if quote == '\'' {
        inner.replace("''", "'")
    } else {
        inner.replace("\"\"", "\"")
    }
}

fn is_valid_qualified_id(t: &Token) -> bool {
    if t.kind == TokenKind::LITERAL_STRING {
        return false;
    }
    if t.kind == TokenKind::DOT || t.kind == TokenKind::IDENTIFIER {
        return true;
    }
    let v = t.string_value();
    !v.is_empty()
        && v.chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '$')
}

fn inline_list(start: i32, end: i32, children: Vec<Node>) -> Node {
    let constant = children.iter().all(|c| {
        c.is_literal()
            || matches!(c.kind, NodeKind::InlineList { constant: true })
            || c.is_negative_number_literal()
    });
    Node::new(NodeKind::InlineList { constant }, start, end, children)
}

fn inline_map(start: i32, end: i32, children: Vec<Node>) -> Node {
    let constant = children.iter().enumerate().all(|(i, c)| {
        c.is_literal()
            || c.is_constant()
            || (i % 2 == 0 && matches!(c.kind, NodeKind::Property { .. }))
            || c.is_negative_number_literal()
    });
    Node::new(NodeKind::InlineMap { constant }, start, end, children)
}

fn tree_depth(root: &Node) -> usize {
    let mut max = 0;
    let mut stack = vec![(root, 1usize)];
    while let Some((n, d)) = stack.pop() {
        max = max.max(d);
        if d > MAX_NESTING_DEPTH {
            return d;
        }
        for c in &n.children {
            stack.push((c, d + 1));
        }
        if let NodeKind::Constructor {
            array_dims: Some(dims),
            ..
        } = &n.kind
        {
            for c in dims.iter().flatten() {
                stack.push((c, d + 1));
            }
        }
    }
    max
}
