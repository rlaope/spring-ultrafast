//! Error codes and exception types.
//!
//! Spring: `org.springframework.expression.spel.SpelMessage`,
//! `org.springframework.expression.ExpressionException`, `ParseException`,
//! `EvaluationException`, `SpelParseException`, `SpelEvaluationException`.

use std::fmt;

macro_rules! spel_messages {
    ($( $name:ident = $code:literal, $text:literal; )*) => {
        /// Spring: `org.springframework.expression.spel.SpelMessage` (message codes `EL1001E`..).
        #[allow(non_camel_case_types)]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum SpelMessage {
            $( #[doc = $text] $name, )*
        }

        impl SpelMessage {
            /// The numeric code (Spring: `getCode`-style `EL<code>E` prefix).
            pub fn code(self) -> u32 {
                match self { $( SpelMessage::$name => $code, )* }
            }

            /// The raw `java.text.MessageFormat` pattern.
            pub fn pattern(self) -> &'static str {
                match self { $( SpelMessage::$name => $text, )* }
            }
        }
    };
}

spel_messages! {
    TYPE_CONVERSION_ERROR = 1001, "Type conversion problem, cannot convert from {0} to {1}";
    CONSTRUCTOR_NOT_FOUND = 1002, "Constructor call: No suitable constructor found on type {0} for arguments {1}";
    CONSTRUCTOR_INVOCATION_PROBLEM = 1003, "A problem occurred whilst attempting to construct an object of type ''{0}'' using arguments ''{1}''";
    METHOD_NOT_FOUND = 1004, "Method call: Method {0} cannot be found on type {1}";
    TYPE_NOT_FOUND = 1005, "Type cannot be found ''{0}''";
    FUNCTION_NOT_DEFINED = 1006, "Function ''{0}'' could not be found";
    PROPERTY_OR_FIELD_NOT_READABLE_ON_NULL = 1007, "Property or field ''{0}'' cannot be found on null";
    PROPERTY_OR_FIELD_NOT_READABLE = 1008, "Property or field ''{0}'' cannot be found on object of type ''{1}'' - maybe not public or not valid?";
    PROPERTY_OR_FIELD_NOT_WRITABLE_ON_NULL = 1009, "Property or field ''{0}'' cannot be set on null";
    PROPERTY_OR_FIELD_NOT_WRITABLE = 1010, "Property or field ''{0}'' cannot be set on object of type ''{1}'' - maybe not public or not writable?";
    METHOD_CALL_ON_NULL_OBJECT_NOT_ALLOWED = 1011, "Method call: Attempted to call method {0} on null context object";
    CANNOT_INDEX_INTO_NULL_VALUE = 1012, "Cannot index into a null value";
    NOT_COMPARABLE = 1013, "Cannot compare instances of {0} and {1}";
    INCORRECT_NUMBER_OF_ARGUMENTS_TO_FUNCTION = 1014, "Incorrect number of arguments for function ''{0}'': {1} supplied but function takes {2}";
    INVALID_TYPE_FOR_SELECTION = 1015, "Cannot perform selection on input data of type ''{0}''";
    RESULT_OF_SELECTION_CRITERIA_IS_NOT_BOOLEAN = 1016, "Result of selection criteria is not boolean";
    BETWEEN_RIGHT_OPERAND_MUST_BE_TWO_ELEMENT_LIST = 1017, "Right operand for the 'between' operator has to be a two-element list";
    INVALID_PATTERN = 1018, "Pattern is not valid ''{0}''";
    PROJECTION_NOT_SUPPORTED_ON_TYPE = 1019, "Projection is not supported on the type ''{0}''";
    ARGLIST_SHOULD_NOT_BE_EVALUATED = 1020, "The argument list of a lambda expression should never have getValue() called upon it";
    EXCEPTION_DURING_PROPERTY_READ = 1021, "A problem occurred whilst attempting to access the property ''{0}'': ''{1}''";
    FUNCTION_REFERENCE_CANNOT_BE_INVOKED = 1022, "The function ''{0}'' mapped to an object of type ''{1}'' cannot be invoked";
    EXCEPTION_DURING_FUNCTION_CALL = 1023, "A problem occurred whilst attempting to invoke the function ''{0}'': ''{1}''";
    ARRAY_INDEX_OUT_OF_BOUNDS = 1024, "The array has ''{0}'' elements, index ''{1}'' is invalid";
    COLLECTION_INDEX_OUT_OF_BOUNDS = 1025, "The collection has ''{0}'' elements, index ''{1}'' is invalid";
    STRING_INDEX_OUT_OF_BOUNDS = 1026, "The string has ''{0}'' characters, index ''{1}'' is invalid";
    INDEXING_NOT_SUPPORTED_FOR_TYPE = 1027, "Indexing into type ''{0}'' is not supported";
    INSTANCEOF_OPERATOR_NEEDS_CLASS_OPERAND = 1028, "The operator 'instanceof' needs the right operand to be a class, not a ''{0}''";
    EXCEPTION_DURING_METHOD_INVOCATION = 1029, "A problem occurred when trying to execute method ''{0}'' on object of type ''{1}'': ''{2}''";
    OPERATOR_NOT_SUPPORTED_BETWEEN_TYPES = 1030, "The operator ''{0}'' is not supported between objects of type ''{1}'' and ''{2}''";
    PROBLEM_LOCATING_METHOD = 1031, "Problem locating method {0} on type {1}";
    SETVALUE_NOT_SUPPORTED = 1032, "setValue(ExpressionState, Object) not supported for ''{0}''";
    MULTIPLE_POSSIBLE_METHODS = 1033, "Method call of ''{0}'' is ambiguous, supported type conversions allow multiple variants to match";
    EXCEPTION_DURING_PROPERTY_WRITE = 1034, "A problem occurred whilst attempting to set the property ''{0}'': {1}";
    NOT_AN_INTEGER = 1035, "The value ''{0}'' cannot be parsed as an int";
    NOT_A_LONG = 1036, "The value ''{0}'' cannot be parsed as a long";
    INVALID_FIRST_OPERAND_FOR_MATCHES_OPERATOR = 1037, "First operand to matches operator must be a string. ''{0}'' is not";
    INVALID_SECOND_OPERAND_FOR_MATCHES_OPERATOR = 1038, "Second operand to matches operator must be a string. ''{0}'' is not";
    FUNCTION_MUST_BE_STATIC = 1039, "Only static methods can be called via function references. The method ''{0}'' referred to by name ''{1}'' is not static.";
    NOT_A_REAL = 1040, "The value ''{0}'' cannot be parsed as a double";
    MORE_INPUT = 1041, "After parsing a valid expression, there is still more data in the expression: ''{0}''";
    RIGHT_OPERAND_PROBLEM = 1042, "Problem parsing right operand";
    NOT_EXPECTED_TOKEN = 1043, "Unexpected token. Expected ''{0}'' but was ''{1}''";
    OOD = 1044, "Unexpectedly ran out of input";
    NON_TERMINATING_DOUBLE_QUOTED_STRING = 1045, "Cannot find terminating \" for string";
    NON_TERMINATING_QUOTED_STRING = 1046, "Cannot find terminating '' for string";
    MISSING_LEADING_ZERO_FOR_NUMBER = 1047, "A real number must be prefixed by zero, it cannot start with just ''.''";
    REAL_CANNOT_BE_LONG = 1048, "Real number cannot be suffixed with a long (L or l) suffix";
    UNEXPECTED_DATA_AFTER_DOT = 1049, "Unexpected data after ''.'': ''{0}''";
    MISSING_CONSTRUCTOR_ARGS = 1050, "The arguments '(...)' for the constructor call are missing";
    RUN_OUT_OF_ARGUMENTS = 1051, "Unexpectedly ran out of arguments";
    UNABLE_TO_GROW_COLLECTION = 1052, "Unable to grow collection";
    UNABLE_TO_GROW_COLLECTION_UNKNOWN_ELEMENT_TYPE = 1053, "Unable to grow collection: unable to determine list element type";
    UNABLE_TO_CREATE_LIST_FOR_INDEXING = 1054, "Unable to dynamically create a List to replace a null value";
    UNABLE_TO_CREATE_MAP_FOR_INDEXING = 1055, "Unable to dynamically create a Map to replace a null value";
    UNABLE_TO_DYNAMICALLY_CREATE_OBJECT = 1056, "Unable to dynamically create instance of ''{0}'' to replace a null value";
    NO_BEAN_RESOLVER_REGISTERED = 1057, "No bean resolver registered in the context to resolve access to bean ''{0}''";
    EXCEPTION_DURING_BEAN_RESOLUTION = 1058, "A problem occurred when trying to resolve bean ''{0}'': ''{1}''";
    INVALID_BEAN_REFERENCE = 1059, "@ or & can only be followed by an identifier or a quoted name";
    TYPE_NAME_EXPECTED_FOR_ARRAY_CONSTRUCTION = 1060, "Expected the type of the new array to be specified as a String but found ''{0}''";
    INCORRECT_ELEMENT_TYPE_FOR_ARRAY = 1061, "The array of type ''{0}'' cannot have an element of type ''{1}'' inserted";
    MULTIDIM_ARRAY_INITIALIZER_NOT_SUPPORTED = 1062, "Using an initializer to build a multi-dimensional array is not currently supported";
    MISSING_ARRAY_DIMENSION = 1063, "A required array dimension has not been specified";
    INITIALIZER_LENGTH_INCORRECT = 1064, "Array initializer size does not match array dimensions";
    UNEXPECTED_ESCAPE_CHAR = 1065, "Unexpected escape character";
    OPERAND_NOT_INCREMENTABLE = 1066, "The expression component ''{0}'' does not support increment";
    OPERAND_NOT_DECREMENTABLE = 1067, "The expression component ''{0}'' does not support decrement";
    NOT_ASSIGNABLE = 1068, "The expression component ''{0}'' is not assignable";
    MISSING_CHARACTER = 1069, "Missing expected character ''{0}''";
    LEFT_OPERAND_PROBLEM = 1070, "Problem parsing left operand";
    MISSING_SELECTION_EXPRESSION = 1071, "A required selection expression has not been specified";
    EXCEPTION_RUNNING_COMPILED_EXPRESSION = 1072, "An exception occurred whilst evaluating a compiled expression";
    FLAWED_PATTERN = 1073, "Failed to efficiently evaluate pattern ''{0}'': consider redesigning it";
    EXCEPTION_COMPILING_EXPRESSION = 1074, "An exception occurred while compiling an expression";
    MAX_ARRAY_ELEMENTS_THRESHOLD_EXCEEDED = 1075, "Array declares too many elements, exceeding the threshold of ''{0}''";
    MAX_REPEATED_TEXT_SIZE_EXCEEDED = 1076, "Repeated text is too long, exceeding the threshold of ''{0}'' characters";
    MAX_REGEX_LENGTH_EXCEEDED = 1077, "Regular expression is too long, exceeding the threshold of ''{0}'' characters";
    MAX_CONCATENATED_STRING_LENGTH_EXCEEDED = 1078, "Concatenated string is too long, exceeding the threshold of ''{0}'' characters";
    MAX_EXPRESSION_LENGTH_EXCEEDED = 1079, "SpEL expression is too long, exceeding the threshold of ''{0}'' characters";
    VARIABLE_ASSIGNMENT_NOT_SUPPORTED = 1080, "Assignment to variable ''{0}'' is not supported";
    NEGATIVE_REPEATED_TEXT_COUNT = 1081, "Repeat count ''{0}'' must not be negative";
    UNSUPPORTED_CHARACTER = 1082, "Unsupported character ''{0}'' ({1}) encountered in expression";
    EXCEPTION_DURING_INDEX_READ = 1083, "A problem occurred while attempting to read index ''{0}'' in ''{1}''";
    EXCEPTION_DURING_INDEX_WRITE = 1084, "A problem occurred while attempting to write index ''{0}'' in ''{1}''";
    MAX_OPERATIONS_EXCEEDED = 1085, "SpEL expression evaluation exceeded the threshold of ''{0}'' operations";
    MAX_BIG_POWER_RESULT_EXCEEDED = 1086, "BigDecimal/BigInteger power operation with base bit length ''{0}'' and exponent ''{1}'' would produce a result exceeding the configured maximum of ''{2}'' bits";
    MAX_NESTING_DEPTH_EXCEEDED = 1099, "SpEL expression is nested too deeply, exceeding the threshold of ''{0}'' levels";
}

impl SpelMessage {
    /// Spring: `SpelMessage#formatMessage` — `EL<code>E: <MessageFormat text>`.
    pub fn format_message(self, inserts: &[Insert]) -> String {
        format!(
            "EL{}E: {}",
            self.code(),
            message_format(self.pattern(), inserts)
        )
    }
}

/// One `MessageFormat` argument carried by an exception (Spring: the `Object... inserts`).
#[derive(Debug, Clone, PartialEq)]
pub enum Insert {
    /// A Java `null` insert.
    Null,
    /// An integral number.
    Int(i64),
    /// A string (also used for class names).
    Str(String),
    /// A `char`.
    Char(char),
}

impl fmt::Display for Insert {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Insert::Null => f.write_str("null"),
            Insert::Int(i) => f.write_str(&group_digits(*i)),
            Insert::Str(s) => f.write_str(s),
            Insert::Char(c) => write!(f, "{c}"),
        }
    }
}

impl From<&str> for Insert {
    fn from(s: &str) -> Self {
        Insert::Str(s.to_string())
    }
}
impl From<String> for Insert {
    fn from(s: String) -> Self {
        Insert::Str(s)
    }
}
impl From<i32> for Insert {
    fn from(i: i32) -> Self {
        Insert::Int(i64::from(i))
    }
}
impl From<i64> for Insert {
    fn from(i: i64) -> Self {
        Insert::Int(i)
    }
}
impl From<usize> for Insert {
    fn from(i: usize) -> Self {
        Insert::Int(i as i64)
    }
}
impl From<char> for Insert {
    fn from(c: char) -> Self {
        Insert::Char(c)
    }
}

fn group_digits(i: i64) -> String {
    let digits = i.unsigned_abs().to_string();
    let mut out = String::new();
    for (n, ch) in digits.chars().enumerate() {
        if n > 0 && (digits.len() - n).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if i < 0 { format!("-{out}") } else { out }
}

/// Minimal `java.text.MessageFormat#format`: `{n}` placeholders and `''` quoting.
fn message_format(pattern: &str, inserts: &[Insert]) -> String {
    let chars: Vec<char> = pattern.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    let mut quoted = false;
    while i < chars.len() {
        let c = chars[i];
        if c == '\'' {
            if chars.get(i + 1) == Some(&'\'') {
                out.push('\'');
                i += 2;
                continue;
            }
            quoted = !quoted;
            i += 1;
            continue;
        }
        if c == '{' && !quoted {
            let mut j = i + 1;
            let mut n = 0usize;
            let mut any = false;
            while let Some(d) = chars.get(j).and_then(|c| c.to_digit(10)) {
                n = n * 10 + d as usize;
                any = true;
                j += 1;
            }
            if any && chars.get(j) == Some(&'}') {
                match inserts.get(n) {
                    Some(ins) => out.push_str(&ins.to_string()),
                    None => out.push_str(&format!("{{{n}}}")),
                }
                i = j + 1;
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

/// What kind of exception an [`ExpressionException`] stands for.
#[derive(Debug, Clone, PartialEq)]
pub enum ExceptionKind {
    /// Spring: `SpelParseException` (has a [`SpelMessage`]).
    SpelParse(SpelMessage),
    /// Spring: `SpelEvaluationException` (has a [`SpelMessage`]).
    SpelEvaluation(SpelMessage),
    /// Spring: plain `ParseException` (template parsing).
    Parse,
    /// Spring: plain `EvaluationException`.
    Evaluation,
    /// Java `IllegalArgumentException` (for example a blank expression string).
    IllegalArgument,
    /// Java `UnsupportedOperationException` (writing into an unmodifiable collection).
    UnsupportedOperation,
    /// Java `ArithmeticException` (integer division by zero).
    Arithmetic,
    /// Java `IllegalStateException`.
    IllegalState,
}

/// Spring: `org.springframework.expression.ExpressionException` and its subclasses.
#[derive(Debug, Clone, PartialEq)]
pub struct ExpressionException {
    kind: ExceptionKind,
    expression_string: Option<String>,
    position: i32,
    inserts: Vec<Insert>,
    message: String,
}

/// Result alias used across the crate.
pub type SpelResult<T> = Result<T, ExpressionException>;

impl ExpressionException {
    /// Spring: `new ExpressionException(message)`.
    pub fn new(message: impl Into<String>) -> Self {
        Self::plain(ExceptionKind::Evaluation, None, 0, message)
    }

    /// Spring: `new ExpressionException(expressionString, message)` (position `-1`).
    pub fn with_expression(expression: impl Into<String>, message: impl Into<String>) -> Self {
        Self::plain(
            ExceptionKind::Evaluation,
            Some(expression.into()),
            -1,
            message,
        )
    }

    /// Spring: `new ExpressionException(expressionString, position, message)`.
    pub fn with_position(
        expression: impl Into<String>,
        position: i32,
        message: impl Into<String>,
    ) -> Self {
        Self::plain(
            ExceptionKind::Evaluation,
            Some(expression.into()),
            position,
            message,
        )
    }

    pub(crate) fn plain(
        kind: ExceptionKind,
        expression_string: Option<String>,
        position: i32,
        message: impl Into<String>,
    ) -> Self {
        ExpressionException {
            kind,
            expression_string,
            position,
            inserts: Vec::new(),
            message: message.into(),
        }
    }

    /// Spring: `new SpelEvaluationException(position, message, inserts)`.
    pub fn evaluation(position: i32, msg: SpelMessage, inserts: Vec<Insert>) -> Self {
        ExpressionException {
            kind: ExceptionKind::SpelEvaluation(msg),
            expression_string: None,
            position,
            message: msg.format_message(&inserts),
            inserts,
        }
    }

    /// Spring: `new SpelParseException(expressionString, position, message, inserts)`.
    pub fn parse(expression: &str, position: i32, msg: SpelMessage, inserts: Vec<Insert>) -> Self {
        ExpressionException {
            kind: ExceptionKind::SpelParse(msg),
            expression_string: Some(expression.to_string()),
            position,
            message: msg.format_message(&inserts),
            inserts,
        }
    }

    /// The exception kind.
    pub fn kind(&self) -> &ExceptionKind {
        &self.kind
    }

    /// Spring: `SpelEvaluationException#getMessageCode` / `SpelParseException#getMessageCode`.
    pub fn message_code(&self) -> Option<SpelMessage> {
        match self.kind {
            ExceptionKind::SpelParse(m) | ExceptionKind::SpelEvaluation(m) => Some(m),
            _ => None,
        }
    }

    /// True for `SpelParseException` and plain `ParseException`.
    pub fn is_parse_exception(&self) -> bool {
        matches!(
            self.kind,
            ExceptionKind::SpelParse(_) | ExceptionKind::Parse
        )
    }

    /// True for `SpelEvaluationException` and plain `EvaluationException`.
    pub fn is_evaluation_exception(&self) -> bool {
        matches!(
            self.kind,
            ExceptionKind::SpelEvaluation(_) | ExceptionKind::Evaluation
        )
    }

    /// Spring: `getPosition`.
    pub fn position(&self) -> i32 {
        self.position
    }

    /// Spring: `SpelEvaluationException#setPosition`.
    pub fn set_position(&mut self, position: i32) {
        self.position = position;
    }

    /// Spring: `getInserts`.
    pub fn inserts(&self) -> &[Insert] {
        &self.inserts
    }

    /// Spring: `getExpressionString`.
    pub fn expression_string(&self) -> Option<&str> {
        self.expression_string.as_deref()
    }

    pub(crate) fn set_expression_string(&mut self, s: &str) {
        if self.expression_string.is_none() {
            self.expression_string = Some(s.to_string());
        }
    }

    /// Spring: `getSimpleMessage`.
    pub fn simple_message(&self) -> &str {
        &self.message
    }

    /// Spring: `toDetailedString` (also `getMessage`).
    pub fn to_detailed_string(&self) -> String {
        match &self.expression_string {
            Some(expr) => {
                let mut out = format!("Expression [{expr}]");
                if self.position >= 0 {
                    out.push_str(&format!(" @{}", self.position));
                }
                out.push_str(": ");
                out.push_str(&self.message);
                out
            }
            None => self.message.clone(),
        }
    }
}

impl fmt::Display for ExpressionException {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_detailed_string())
    }
}

impl std::error::Error for ExpressionException {}

pub(crate) fn eval_err(
    position: i32,
    msg: SpelMessage,
    inserts: Vec<Insert>,
) -> ExpressionException {
    ExpressionException::evaluation(position, msg, inserts)
}
